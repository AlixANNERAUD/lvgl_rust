//! `DisplayCell::driver_mut` against LVGL (their own process: they create
//! displays): `None` while the cell is unclaimed, the live driver after
//! `Display::create`, `None` after `Display::try_delete` (the driver was
//! dropped once), and the new driver when a display claims the cell again.

use lvgl_rust::{
    Display, DisplayCell, DrawBuf, DrawBuffers, Flush, FlushDone, FlushRequest, Lvgl, LvglAccess,
    RenderMode, sys, tick_inc,
};
use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicU32, Ordering::Relaxed},
};

static LOCK: Mutex<()> = Mutex::new(());

struct Guard(#[allow(dead_code)] MutexGuard<'static, ()>);

// SAFETY: a guard of the mutex serializing every LVGL call of this process.
unsafe impl LvglAccess for Guard {}

const WIDTH: u32 = 64;
const HEIGHT: u32 = 32;
// The whole screen at any color depth: each refresh is one flush.
static BUFFER: DrawBuf<{ WIDTH as usize * HEIGHT as usize * 4 }> = DrawBuf::new();
static CELL: DisplayCell<Panel> = DisplayCell::new();
static IDLE: DisplayCell<Panel> = DisplayCell::new();

static DROPS: AtomicU32 = AtomicU32::new(0);
/// The `mark` of the driver that ran the last flush.
static LAST_MARK: AtomicU32 = AtomicU32::new(0);
static PENDING: Mutex<Option<FlushDone>> = Mutex::new(None);

struct Panel {
    mark: u32,
    flushes: u32,
    defer: bool,
}

impl Panel {
    fn new(mark: u32) -> Self {
        Self {
            mark,
            flushes: 0,
            defer: false,
        }
    }
}

impl Flush for Panel {
    fn flush(&mut self, req: FlushRequest<'_>) {
        self.flushes += 1;
        LAST_MARK.store(self.mark, Relaxed);
        if self.defer {
            *PENDING.lock().unwrap() = Some(req.defer());
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        DROPS.fetch_add(1, Relaxed);
    }
}

fn refresh(lv: &mut Lvgl) {
    // SAFETY: LVGL is initialised, under the exclusive access of `lv`.
    unsafe { sys::lv_obj_invalidate(sys::lv_screen_active()) };
    tick_inc(40);
    lv.timer_handler();
}

fn create(lv: &mut Lvgl, driver: Panel) -> Display {
    Display::create(
        lv,
        &CELL,
        driver,
        WIDTH,
        HEIGHT,
        DrawBuffers::single(&BUFFER),
        RenderMode::Partial,
    )
    .unwrap()
}

#[test]
fn the_driver_is_reachable_while_the_cell_is_claimed() {
    let mut guard = Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()));
    let mut lv = lvgl_rust::init(&mut guard).unwrap();

    // Unclaimed: nothing to reach.
    assert!(CELL.driver_mut(&mut lv).is_none());
    assert!(IDLE.driver_mut(&mut lv).is_none());

    // After `create` the driver is the one that was given.
    let display = create(&mut lv, Panel::new(1));
    let driver = CELL.driver_mut(&mut lv).expect("claimed cell");
    assert_eq!((driver.mark, driver.flushes), (1, 0));
    // Another cell stays unclaimed.
    assert!(IDLE.driver_mut(&mut lv).is_none());

    // A change made through the reference is seen by the next flush.
    CELL.driver_mut(&mut lv).unwrap().mark = 7;
    LAST_MARK.store(0, Relaxed);
    refresh(&mut lv);
    assert_eq!(LAST_MARK.load(Relaxed), 7);
    let flushes = CELL.driver_mut(&mut lv).unwrap().flushes;
    assert!(flushes >= 1);

    // The driver is reachable while a deferred flush is pending: the
    // completion touches only the flag of the display.
    CELL.driver_mut(&mut lv).unwrap().defer = true;
    refresh(&mut lv);
    let done = PENDING.lock().unwrap().take().expect("a deferred flush");
    let driver = CELL.driver_mut(&mut lv).expect("claimed cell");
    assert!(driver.flushes > flushes);
    driver.defer = false;
    done.ready();

    // After the deletion the driver was dropped, once, and the cell is free.
    assert_eq!(DROPS.load(Relaxed), 0);
    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
    assert_eq!(DROPS.load(Relaxed), 1);
    assert!(CELL.driver_mut(&mut lv).is_none());

    // A display that claims the cell again gives its own driver.
    let display = create(&mut lv, Panel::new(42));
    let driver = CELL.driver_mut(&mut lv).expect("claimed cell");
    assert_eq!((driver.mark, driver.flushes), (42, 0));
    LAST_MARK.store(0, Relaxed);
    refresh(&mut lv);
    assert_eq!(LAST_MARK.load(Relaxed), 42);
    assert!(CELL.driver_mut(&mut lv).unwrap().flushes >= 1);

    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
    assert_eq!(DROPS.load(Relaxed), 2);
    assert!(CELL.driver_mut(&mut lv).is_none());
}
