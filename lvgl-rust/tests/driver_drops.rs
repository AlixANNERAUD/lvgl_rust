//! The drop of a display driver or of an input reader runs inside a
//! callback level (their own process: they create displays). Raw code can
//! delete a display or a device with no session, at callback depth 0. The
//! drop then must not start a session: `DisplayCell::driver_mut` would give
//! it a second `&mut` to the driver that is being dropped, since the cell is
//! released only after the drop.
//!
//! A drop that panics unwinds through `Display::try_delete` and
//! `Indev::delete`, where safe code can catch it. The cell must then be
//! released: it must not give a dropped driver to `driver_mut`, and a new
//! `create` must claim it.

use lvgl_rust::{
    Display, DisplayCell, DrawBuf, DrawBuffers, Error, Flush, FlushRequest, Indev, IndevCell,
    IndevData, IndevKind, Lvgl, LvglAccess, Read, RenderMode, init,
};
use std::panic::{AssertUnwindSafe, catch_unwind};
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

/// Initialises LVGL in the first test that runs, and enters it in the others.
fn start(guard: &mut Guard) -> lvgl_rust::Session<'_> {
    let initialised = Lvgl::enter(guard).is_ok();
    if initialised {
        Lvgl::enter(guard).unwrap()
    } else {
        init(guard).unwrap()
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
    let mut lv = start(&mut guard);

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

static PANIC_CELL: DisplayCell<PanickingPanel> = DisplayCell::new();
static PANIC_READER_CELL: IndevCell<PanickingReader> = IndevCell::new();
/// The next drop of a `PanickingPanel` or `PanickingReader` panics.
static PANIC_NEXT: AtomicU32 = AtomicU32::new(0);
static PANIC_DROPS: AtomicU32 = AtomicU32::new(0);

/// Panics in its drop when `PANIC_NEXT` is set. The vector is freed by the
/// unwind: a `driver_mut` that gave the driver back afterwards would read
/// freed memory.
struct PanickingPanel {
    _data: Vec<u8>,
}

impl PanickingPanel {
    fn new() -> Self {
        PanickingPanel { _data: vec![1; 16] }
    }
}

impl Flush for PanickingPanel {
    fn flush(&mut self, req: FlushRequest<'_>) {
        drop(req);
    }
}

impl Drop for PanickingPanel {
    fn drop(&mut self) {
        PANIC_DROPS.fetch_add(1, Relaxed);
        if PANIC_NEXT.swap(0, Relaxed) != 0 {
            panic!("the drop of the driver panics");
        }
    }
}

struct PanickingReader {
    _data: Vec<u8>,
}

impl PanickingReader {
    fn new() -> Self {
        PanickingReader { _data: vec![1; 16] }
    }
}

impl Read for PanickingReader {
    fn read(&mut self, _data: &mut IndevData<'_>) {}
}

impl Drop for PanickingReader {
    fn drop(&mut self) {
        PANIC_DROPS.fetch_add(1, Relaxed);
        if PANIC_NEXT.swap(0, Relaxed) != 0 {
            panic!("the drop of the reader panics");
        }
    }
}

fn panicking_display(lv: &mut Lvgl) -> Display {
    Display::create(
        lv,
        &PANIC_CELL,
        PanickingPanel::new(),
        WIDTH,
        HEIGHT,
        DrawBuffers::single(&BUFFER),
        RenderMode::Partial,
    )
    .unwrap()
}

#[test]
#[cfg_attr(panic = "abort", ignore)]
fn a_driver_whose_drop_panics_releases_its_cell() {
    let mut guard = Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()));
    let mut lv = start(&mut guard);
    PANIC_DROPS.store(0, Relaxed);

    let display = panicking_display(&mut lv);
    PANIC_NEXT.store(1, Relaxed);
    let result = catch_unwind(AssertUnwindSafe(|| display.try_delete(&mut lv)));
    assert!(result.is_err(), "the panic of the drop reaches the caller");
    assert_eq!(PANIC_DROPS.load(Relaxed), 1);
    assert!(
        PANIC_CELL.driver_mut(&mut lv).is_none(),
        "a driver that panicked in its drop is gone"
    );

    // The cell can be claimed again, and the new driver is dropped once.
    let display = panicking_display(&mut lv);
    assert!(PANIC_CELL.driver_mut(&mut lv).is_some());
    display.try_delete(&mut lv).map_err(|(_, e)| e).unwrap();
    assert_eq!(PANIC_DROPS.load(Relaxed), 2);
    assert!(PANIC_CELL.driver_mut(&mut lv).is_none());

    // The level ended with the unwind: a session starts after this one.
    drop(lv);
    Lvgl::enter(&mut guard).expect("the level must end with the unwind");
}

#[test]
#[cfg_attr(panic = "abort", ignore)]
fn a_reader_whose_drop_panics_releases_its_cell() {
    let mut guard = Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()));
    let mut lv = start(&mut guard);
    PANIC_DROPS.store(0, Relaxed);

    let device = Indev::create(
        &mut lv,
        &PANIC_READER_CELL,
        PanickingReader::new(),
        IndevKind::Pointer,
    )
    .unwrap();
    // A claimed cell refuses a second device.
    assert!(matches!(
        Indev::create(
            &mut lv,
            &PANIC_READER_CELL,
            PanickingReader::new(),
            IndevKind::Pointer
        ),
        Err(Error::AlreadyOwned)
    ));
    assert_eq!(
        PANIC_DROPS.load(Relaxed),
        1,
        "the refused reader is dropped"
    );
    PANIC_DROPS.store(0, Relaxed);

    PANIC_NEXT.store(1, Relaxed);
    let result = catch_unwind(AssertUnwindSafe(|| device.delete(&mut lv)));
    assert!(result.is_err(), "the panic of the drop reaches the caller");
    assert_eq!(PANIC_DROPS.load(Relaxed), 1);

    // The cell is released: a new device claims it.
    let device = Indev::create(
        &mut lv,
        &PANIC_READER_CELL,
        PanickingReader::new(),
        IndevKind::Pointer,
    )
    .expect("the cell must be released by the unwind");
    device.delete(&mut lv);
    assert_eq!(PANIC_DROPS.load(Relaxed), 2);

    drop(lv);
    Lvgl::enter(&mut guard).expect("the level must end with the unwind");
}

#[cfg(feature = "heap")]
#[test]
#[cfg_attr(panic = "abort", ignore)]
fn a_boxed_driver_whose_drop_panics_is_freed() {
    let mut guard = Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()));
    let mut lv = start(&mut guard);
    PANIC_DROPS.store(0, Relaxed);

    // `LvBox::free` frees the block during the unwind. This test checks
    // only the panic and the drop count: `mise run test-asan` does not
    // report leaks (`detect_leaks=0`), and Miri does not run this file.
    let display = Display::create_boxed(
        &mut lv,
        PanickingPanel::new(),
        WIDTH,
        HEIGHT,
        DrawBuffers::single(&BUFFER),
        RenderMode::Partial,
    )
    .unwrap();
    PANIC_NEXT.store(1, Relaxed);
    let result = catch_unwind(AssertUnwindSafe(|| display.try_delete(&mut lv)));
    assert!(result.is_err());
    assert_eq!(PANIC_DROPS.load(Relaxed), 1);

    let device = Indev::create_boxed(&mut lv, PanickingReader::new(), IndevKind::Pointer).unwrap();
    PANIC_NEXT.store(1, Relaxed);
    let result = catch_unwind(AssertUnwindSafe(|| device.delete(&mut lv)));
    assert!(result.is_err());
    assert_eq!(PANIC_DROPS.load(Relaxed), 2);

    drop(lv);
    Lvgl::enter(&mut guard).expect("the level must end with the unwind");
}
