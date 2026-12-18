//! A session cannot start inside `Flush::flush` (their own process: they
//! create the display). LVGL calls the flush callback while it renders and
//! holds layers and draw tasks, so object calls from there are unsound. The
//! flush runs at callback depth 0 when raw code drives LVGL (no crate
//! session): the crate enters a callback level itself.

use lvgl_rust::{
    Display, DisplayCell, DrawBuf, DrawBuffers, Error, Flush, FlushRequest, Lvgl, LvglAccess,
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

/// What the flush of the driver meets when it tries to start a session.
struct Intruder;

// SAFETY: test only. The flush runs while the test holds the lock and,
// without the fix that this file checks, could then break the exclusion.
unsafe impl LvglAccess for Intruder {}

const WIDTH: u32 = 64;
const HEIGHT: u32 = 32;
// The whole screen at any color depth: each refresh is one flush.
static BUFFER: DrawBuf<{ WIDTH as usize * HEIGHT as usize * 4 }> = DrawBuf::new();
static CELL: DisplayCell<Probe> = DisplayCell::new();

static CALLS: AtomicU32 = AtomicU32::new(0);
static REENTRANT: AtomicU32 = AtomicU32::new(0);
static OTHER: AtomicU32 = AtomicU32::new(0);

/// Tries `Lvgl::enter` in every flush and counts the answers.
struct Probe;

impl Flush for Probe {
    fn flush(&mut self, req: FlushRequest<'_>) {
        CALLS.fetch_add(1, Relaxed);
        match Lvgl::enter(&mut Intruder) {
            Err(Error::Reentrant) => REENTRANT.fetch_add(1, Relaxed),
            _ => OTHER.fetch_add(1, Relaxed),
        };
        drop(req);
    }
}

fn reset() {
    CALLS.store(0, Relaxed);
    REENTRANT.store(0, Relaxed);
    OTHER.store(0, Relaxed);
}

fn invalidate_screen() {
    // SAFETY: LVGL is initialised and the caller holds access.
    unsafe { sys::lv_obj_invalidate(sys::lv_screen_active()) };
}

#[test]
fn a_session_cannot_start_inside_a_flush() {
    let mut guard = Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()));
    let mut lv = lvgl_rust::init(&mut guard).unwrap();
    let display = Display::create(
        &mut lv,
        &CELL,
        Probe,
        WIDTH,
        HEIGHT,
        DrawBuffers::single(&BUFFER),
        RenderMode::Partial,
    )
    .unwrap();

    // A refresh that the session holder runs.
    invalidate_screen();
    tick_inc(40);
    lv.timer_handler();
    assert!(CALLS.load(Relaxed) >= 1, "no flush ran");
    assert_eq!(OTHER.load(Relaxed), 0);
    assert_eq!(REENTRANT.load(Relaxed), CALLS.load(Relaxed));

    // A refresh that raw code runs, with no crate session: the flush runs
    // at callback depth 0 and the session of the caller is gone.
    drop(lv);
    reset();
    invalidate_screen();
    // SAFETY: LVGL is initialised; the test holds the lock and no session.
    unsafe { sys::lv_refr_now(display.as_ptr()) };
    assert!(CALLS.load(Relaxed) >= 1, "no flush ran");
    assert_eq!(OTHER.load(Relaxed), 0, "a session started inside a flush");
    assert_eq!(REENTRANT.load(Relaxed), CALLS.load(Relaxed));

    // The same through LVGL's timer handler.
    reset();
    invalidate_screen();
    tick_inc(40);
    // SAFETY: as above.
    unsafe { sys::lv_timer_handler() };
    assert!(CALLS.load(Relaxed) >= 1, "no flush ran");
    assert_eq!(OTHER.load(Relaxed), 0, "a session started inside a flush");
    assert_eq!(REENTRANT.load(Relaxed), CALLS.load(Relaxed));

    // The level ended with the flush: a session starts again, and a normal
    // refresh still works.
    let mut lv = Lvgl::enter(&mut guard).expect("the level must end with the flush");
    reset();
    invalidate_screen();
    tick_inc(40);
    lv.timer_handler();
    assert!(CALLS.load(Relaxed) >= 1, "no flush ran");
}
