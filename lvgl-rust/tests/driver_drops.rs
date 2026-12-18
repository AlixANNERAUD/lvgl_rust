//! The drop of a display driver or of an input reader runs inside a
//! callback level (their own process: they create displays). Raw code can
//! delete a display or a device with no session, at callback depth 0. The
//! drop then must not start a session: `DisplayCell::driver_mut` would give
//! it a second `&mut` to the driver that is being dropped, since the cell is
//! released only after the drop.

use lvgl_rust::{
    Display, DisplayCell, DrawBuf, DrawBuffers, Error, Flush, FlushRequest, Indev, IndevCell,
    IndevData, IndevKind, Lvgl, LvglAccess, Read, RenderMode, init,
};
use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicU32, Ordering::Relaxed},
};

static LOCK: Mutex<()> = Mutex::new(());

struct Guard(#[allow(dead_code)] MutexGuard<'static, ()>);

// SAFETY: a guard of the mutex serializing every LVGL call of this process.
unsafe impl LvglAccess for Guard {}

/// What the drop of a driver meets when it tries to start a session.
struct Intruder;

// SAFETY: test only. The drop runs while the test holds the lock and,
// without the level that this file checks, could then break the exclusion.
unsafe impl LvglAccess for Intruder {}

const WIDTH: u32 = 64;
const HEIGHT: u32 = 32;
static BUFFER: DrawBuf<{ WIDTH as usize * HEIGHT as usize * 4 }> = DrawBuf::new();
static CELL: DisplayCell<Panel> = DisplayCell::new();
static READER_CELL: IndevCell<Reader> = IndevCell::new();

static DROPS: AtomicU32 = AtomicU32::new(0);
static REENTRANT: AtomicU32 = AtomicU32::new(0);
static OTHER: AtomicU32 = AtomicU32::new(0);
/// Drops that reached the driver of `CELL` through `driver_mut`.
static REACHED: AtomicU32 = AtomicU32::new(0);

/// Tries to start a session and to reach the driver of `CELL`.
fn intrude() {
    DROPS.fetch_add(1, Relaxed);
    match Lvgl::enter(&mut Intruder) {
        Err(Error::Reentrant) => {
            REENTRANT.fetch_add(1, Relaxed);
        }
        Ok(mut session) => {
            OTHER.fetch_add(1, Relaxed);
            // The reference is never used: in a failing run it would alias
            // the driver that is being dropped.
            if CELL.driver_mut(&mut session).is_some() {
                REACHED.fetch_add(1, Relaxed);
            }
        }
        Err(_) => {
            OTHER.fetch_add(1, Relaxed);
        }
    }
}

fn reset() {
    DROPS.store(0, Relaxed);
    REENTRANT.store(0, Relaxed);
    OTHER.store(0, Relaxed);
    REACHED.store(0, Relaxed);
}

fn check(what: &str) {
    assert_eq!(DROPS.load(Relaxed), 1, "{what}: dropped once");
    assert_eq!(
        REACHED.load(Relaxed),
        0,
        "{what}: the drop reached the driver being dropped"
    );
    assert_eq!(
        OTHER.load(Relaxed),
        0,
        "{what}: a session started in a drop"
    );
    assert_eq!(REENTRANT.load(Relaxed), 1, "{what}: Lvgl::enter must fail");
    reset();
}

struct Panel;

impl Flush for Panel {
    fn flush(&mut self, req: FlushRequest<'_>) {
        drop(req);
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        intrude();
    }
}

struct Reader;

impl Read for Reader {
    fn read(&mut self, _data: &mut IndevData<'_>) {}
}

impl Drop for Reader {
    fn drop(&mut self) {
        intrude();
    }
}

#[test]
fn a_driver_dropped_by_raw_code_cannot_start_a_session() {
    let mut guard = Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()));
    let mut lv = init(&mut guard).unwrap();

    // A display deleted with the session held.
    let display = Display::create(
        &mut lv,
        &CELL,
        Panel,
        WIDTH,
        HEIGHT,
        DrawBuffers::single(&BUFFER),
        RenderMode::Partial,
    )
    .unwrap();
    display.try_delete(&mut lv).map_err(|(_, e)| e).unwrap();
    check("display, session");
    assert!(CELL.driver_mut(&mut lv).is_none());

    // A display deleted by raw code with no session: callback depth 0.
    let display = Display::create(
        &mut lv,
        &CELL,
        Panel,
        WIDTH,
        HEIGHT,
        DrawBuffers::single(&BUFFER),
        RenderMode::Partial,
    )
    .unwrap();
    drop(lv);
    // SAFETY: LVGL is initialised; the test holds the lock and no session.
    let raw = unsafe { Lvgl::assume() };
    display.try_delete(raw).map_err(|(_, e)| e).unwrap();
    check("display, raw code");

    // The level ended with the drop: a session starts, and the cell is free.
    let mut lv = Lvgl::enter(&mut guard).expect("the level must end with the drop");
    assert!(CELL.driver_mut(&mut lv).is_none());

    // The same for an input reader.
    let device = Indev::create(&mut lv, &READER_CELL, Reader, IndevKind::Pointer).unwrap();
    device.delete(&mut lv);
    check("reader, session");
    let device = Indev::create(&mut lv, &READER_CELL, Reader, IndevKind::Pointer).unwrap();
    drop(lv);
    // SAFETY: as above.
    device.delete(unsafe { Lvgl::assume() });
    check("reader, raw code");

    #[cfg(feature = "heap")]
    {
        let mut lv = Lvgl::enter(&mut guard).expect("the level must end with the drop");
        let display = Display::create_boxed(
            &mut lv,
            Panel,
            WIDTH,
            HEIGHT,
            DrawBuffers::single(&BUFFER),
            RenderMode::Partial,
        )
        .unwrap();
        drop(lv);
        // SAFETY: as above.
        let raw = unsafe { Lvgl::assume() };
        display.try_delete(raw).map_err(|(_, e)| e).unwrap();
        check("boxed display, raw code");

        let mut lv = Lvgl::enter(&mut guard).expect("the level must end with the drop");
        let device = Indev::create_boxed(&mut lv, Reader, IndevKind::Pointer).unwrap();
        drop(lv);
        // SAFETY: as above.
        device.delete(unsafe { Lvgl::assume() });
        check("boxed reader, raw code");
    }

    Lvgl::enter(&mut guard).expect("the level must end with the drop");
}
