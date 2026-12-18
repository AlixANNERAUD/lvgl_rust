//! `Flush::accepts_format` against LVGL (its own process: the tests create
//! displays). A driver that refuses a color format makes `Display::create`,
//! `create_boxed` and the geometry setters fail with `Error::InvalidArg`,
//! and every refusal leaves the display, the cell and the buffers as they
//! were.

use lvgl_rust::{
    Display, DisplayCell, DisplayFormat, DrawBuf, DrawBuffers, Error, Flush, FlushRequest, Lvgl,
    LvglAccess, RenderMode, Rotation, sys,
};
use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicU32, Ordering::Relaxed},
};

/// Whether LVGL is initialized, under the lock.
static LOCK: Mutex<bool> = Mutex::new(false);

struct Guard(MutexGuard<'static, bool>);

// SAFETY: a guard of the mutex serializing every LVGL call of this process.
unsafe impl LvglAccess for Guard {}

fn guard() -> Guard {
    Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()))
}

/// The first test initializes LVGL, the others enter it.
fn session(guard: &mut Guard) -> lvgl_rust::Session<'_> {
    if !*guard.0 {
        *guard.0 = true;
        lvgl_rust::init(guard).unwrap()
    } else {
        Lvgl::enter(guard).unwrap()
    }
}

/// The whole screen of the displays below at any color depth (4 bytes a
/// pixel), so that no change of the format needs more buffer.
const WIDTH: u32 = 48;
const HEIGHT: u32 = 32;
const SCREEN: usize = 48 * 4 * 32;
static BUFFER: DrawBuf<SCREEN> = DrawBuf::new();
static OTHER_BUFFER: DrawBuf<SCREEN> = DrawBuf::new();
static PICKY_CELL: DisplayCell<Picky> = DisplayCell::new();

const NONE: u32 = u32::MAX;
/// The two formats that `Picky` accepts: `NONE` accepts nothing.
static FIRST: AtomicU32 = AtomicU32::new(NONE);
static SECOND: AtomicU32 = AtomicU32::new(NONE);
static PICKY_DROPS: AtomicU32 = AtomicU32::new(0);

/// A driver that accepts the formats of `FIRST` and `SECOND` only.
struct Picky;

impl Flush for Picky {
    fn flush(&mut self, _req: FlushRequest<'_>) {}

    fn accepts_format(format: sys::lv_color_format_t) -> bool {
        format == FIRST.load(Relaxed) || format == SECOND.load(Relaxed)
    }
}

impl Drop for Picky {
    fn drop(&mut self) {
        PICKY_DROPS.fetch_add(1, Relaxed);
    }
}

/// A driver that keeps the default of `Flush`.
struct Everything;

impl Flush for Everything {
    fn flush(&mut self, _req: FlushRequest<'_>) {}
}

static EVERYTHING_CELL: DisplayCell<Everything> = DisplayCell::new();

const ALL: [DisplayFormat; 8] = [
    DisplayFormat::Rgb565,
    DisplayFormat::Rgb565Swapped,
    DisplayFormat::Rgb888,
    DisplayFormat::Xrgb8888,
    DisplayFormat::Argb8888,
    DisplayFormat::L8,
    DisplayFormat::Al88,
    DisplayFormat::A8,
];

/// The raw value of a format (the method of the crate is private).
fn raw(format: DisplayFormat) -> sys::lv_color_format_t {
    match format {
        DisplayFormat::Rgb565 => sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565,
        DisplayFormat::Rgb565Swapped => sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565_SWAPPED,
        DisplayFormat::Rgb888 => sys::lv_color_format_t_LV_COLOR_FORMAT_RGB888,
        DisplayFormat::Xrgb8888 => sys::lv_color_format_t_LV_COLOR_FORMAT_XRGB8888,
        DisplayFormat::Argb8888 => sys::lv_color_format_t_LV_COLOR_FORMAT_ARGB8888,
        DisplayFormat::L8 => sys::lv_color_format_t_LV_COLOR_FORMAT_L8,
        DisplayFormat::Al88 => sys::lv_color_format_t_LV_COLOR_FORMAT_AL88,
        DisplayFormat::A8 => sys::lv_color_format_t_LV_COLOR_FORMAT_A8,
    }
}

/// The displays LVGL knows.
fn display_count() -> usize {
    let mut count = 0;
    // SAFETY: under the token; the walk only reads the list.
    unsafe {
        let mut disp = sys::lv_display_get_next(core::ptr::null_mut());
        while !disp.is_null() {
            count += 1;
            disp = sys::lv_display_get_next(disp);
        }
    }
    count
}

fn format_of(display: &Display) -> sys::lv_color_format_t {
    // SAFETY: a live display, under the token.
    unsafe { sys::lv_display_get_color_format(display.as_ptr()) }
}

/// The color format of a new display (a color depth feature sets it), as a
/// raw value and as the `DisplayFormat` that names it.
fn default_format(lv: &mut Lvgl) -> (sys::lv_color_format_t, DisplayFormat) {
    let display = Display::create(
        lv,
        &EVERYTHING_CELL,
        Everything,
        WIDTH,
        HEIGHT,
        DrawBuffers::single(&OTHER_BUFFER),
        RenderMode::Partial,
    )
    .unwrap();
    let value = format_of(&display);
    display.try_delete(lv).map_err(|e| e.1).unwrap();
    let Some(named) = ALL.into_iter().find(|f| raw(*f) == value) else {
        panic!("the default format {value} has no DisplayFormat");
    };
    (value, named)
}

fn create_picky(lv: &mut Lvgl) -> Result<Display, Error> {
    Display::create(
        lv,
        &PICKY_CELL,
        Picky,
        WIDTH,
        HEIGHT,
        DrawBuffers::single(&BUFFER),
        RenderMode::Partial,
    )
}

#[test]
fn a_driver_accepts_every_format_by_default() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    for format in ALL {
        assert!(Everything::accepts_format(raw(format)));
    }
    assert!(Everything::accepts_format(
        sys::lv_color_format_t_LV_COLOR_FORMAT_I1
    ));

    let display = Display::create(
        &mut lv,
        &EVERYTHING_CELL,
        Everything,
        WIDTH,
        HEIGHT,
        DrawBuffers::single(&BUFFER),
        RenderMode::Partial,
    )
    .unwrap();
    for format in ALL {
        display.set_color_format(&mut lv, format).unwrap();
        assert_eq!(format_of(&display), raw(format));
    }
    display.set_rotation(&mut lv, Rotation::Degrees90).unwrap();
    display.set_resolution(&mut lv, 24, 16).unwrap();
    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

#[test]
fn create_refuses_a_default_format_the_driver_does_not_accept() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let (default, _) = default_format(&mut lv);
    // A8 is never the default format.
    assert_ne!(default, raw(DisplayFormat::A8));
    FIRST.store(raw(DisplayFormat::A8), Relaxed);
    SECOND.store(NONE, Relaxed);
    let displays = display_count();
    let drops = PICKY_DROPS.load(Relaxed);

    assert_eq!(create_picky(&mut lv).err(), Some(Error::InvalidArg));
    // LVGL deleted the new display, and the driver was dropped once.
    assert_eq!(display_count(), displays);
    assert_eq!(PICKY_DROPS.load(Relaxed), drops + 1);

    // The cell and the buffer are free: the same call works once the
    // driver accepts the default format.
    FIRST.store(default, Relaxed);
    let display = create_picky(&mut lv).unwrap();
    assert_eq!(display_count(), displays + 1);
    assert_eq!(format_of(&display), default);
    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
    assert_eq!(PICKY_DROPS.load(Relaxed), drops + 2);
    assert_eq!(display_count(), displays);
}

#[cfg(feature = "heap")]
#[test]
fn create_boxed_refuses_a_default_format_the_driver_does_not_accept() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let (default, _) = default_format(&mut lv);
    FIRST.store(raw(DisplayFormat::A8), Relaxed);
    SECOND.store(NONE, Relaxed);
    let displays = display_count();
    let drops = PICKY_DROPS.load(Relaxed);

    let boxed = |lv: &mut Lvgl| {
        Display::create_boxed(
            lv,
            Picky,
            WIDTH,
            HEIGHT,
            DrawBuffers::single(&BUFFER),
            RenderMode::Partial,
        )
    };
    assert_eq!(boxed(&mut lv).err(), Some(Error::InvalidArg));
    assert_eq!(display_count(), displays);
    assert_eq!(PICKY_DROPS.load(Relaxed), drops + 1);

    // The buffer was not claimed.
    FIRST.store(default, Relaxed);
    let display = boxed(&mut lv).unwrap();
    assert_eq!(format_of(&display), default);
    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
    assert_eq!(PICKY_DROPS.load(Relaxed), drops + 2);
    assert_eq!(display_count(), displays);
}

#[test]
fn a_change_to_a_refused_format_fails_and_keeps_the_old_format() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let (default, named) = default_format(&mut lv);
    FIRST.store(default, Relaxed);
    SECOND.store(NONE, Relaxed);
    let display = create_picky(&mut lv).unwrap();

    for refused in ALL.into_iter().filter(|f| raw(*f) != default) {
        assert_eq!(
            display.set_color_format(&mut lv, refused),
            Err(Error::InvalidArg)
        );
        assert_eq!(format_of(&display), default);
    }
    // The format that is accepted passes, and so do the other setters.
    display.set_color_format(&mut lv, named).unwrap();
    display.set_resolution(&mut lv, 24, 16).unwrap();
    display.set_rotation(&mut lv, Rotation::Degrees90).unwrap();
    display.set_render_mode(&mut lv, RenderMode::Full).unwrap();
    assert_eq!(format_of(&display), default);

    // The driver accepts one more format: the change now works.
    SECOND.store(raw(DisplayFormat::A8), Relaxed);
    display
        .set_color_format(&mut lv, DisplayFormat::A8)
        .unwrap();
    assert_eq!(format_of(&display), raw(DisplayFormat::A8));
    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

#[test]
fn a_display_that_raw_code_gave_a_refused_format_refuses_every_change() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let (default, named) = default_format(&mut lv);
    FIRST.store(default, Relaxed);
    SECOND.store(NONE, Relaxed);
    let display = create_picky(&mut lv).unwrap();

    // The raw call bypasses the check.
    // SAFETY: a live display, under the token.
    unsafe {
        sys::lv_display_set_color_format(display.as_ptr(), raw(DisplayFormat::A8));
    }
    assert_eq!(
        display.set_resolution(&mut lv, 24, 16),
        Err(Error::InvalidArg)
    );
    assert_eq!(
        display.set_rotation(&mut lv, Rotation::Degrees90),
        Err(Error::InvalidArg)
    );
    assert_eq!(
        display.set_render_mode(&mut lv, RenderMode::Full),
        Err(Error::InvalidArg)
    );
    assert_eq!(
        display.set_color_format(&mut lv, DisplayFormat::A8),
        Err(Error::InvalidArg)
    );
    assert_eq!(display.resolution(&lv), (WIDTH, HEIGHT));

    // An accepted format brings the display back.
    display.set_color_format(&mut lv, named).unwrap();
    display.set_resolution(&mut lv, 24, 16).unwrap();
    assert_eq!(display.resolution(&lv), (24, 16));
    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}
