//! What a `FlushRequest` says about its pixels: color format, palette
//! length, rotation, rotated area and last area of the refresh (their own
//! process: they create displays).

use lvgl_rust::{
    Display, DisplayCell, DisplayFormat, DrawBuf, DrawBuffers, Flush, FlushRequest, Lvgl,
    LvglAccess, RenderMode, Rotation, Session, sys, tick_inc,
};
use std::sync::{Mutex, MutexGuard};

/// Whether LVGL is initialized, under the lock.
static LOCK: Mutex<bool> = Mutex::new(false);

struct Guard(MutexGuard<'static, bool>);

// SAFETY: a guard of the mutex serializing every LVGL call of this process.
unsafe impl LvglAccess for Guard {}

fn guard() -> Guard {
    Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()))
}

/// The first test initializes LVGL, the others enter it.
fn session(guard: &mut Guard) -> Session<'_> {
    if !*guard.0 {
        *guard.0 = true;
        lvgl_rust::init(guard).unwrap()
    } else {
        Lvgl::enter(guard).unwrap()
    }
}

/// `FlushRequest` keeps its auto traits: a new field with a raw pointer
/// would remove them, which cargo-semver-checks reports as a breaking
/// change.
#[allow(dead_code)]
fn flush_request_is_send_and_sync() {
    fn check<T: Send + Sync>() {}
    check::<FlushRequest<'static>>();
}

type Rect = (i32, i32, i32, i32);

fn rect(area: sys::lv_area_t) -> Rect {
    (area.x1, area.y1, area.x2, area.y2)
}

/// What one flush said.
#[derive(Clone, Copy, Debug)]
struct Seen {
    area: Rect,
    rotated: Rect,
    format: sys::lv_color_format_t,
    rotation: Rotation,
    last: bool,
    palette: usize,
    stride: usize,
    len: usize,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

struct Recorder;

impl Flush for Recorder {
    fn flush(&mut self, mut req: FlushRequest<'_>) {
        let seen = Seen {
            area: rect(req.area()),
            rotated: rect(req.rotated_area()),
            format: req.color_format(),
            rotation: req.rotation(),
            last: req.is_last(),
            palette: req.palette_len(),
            stride: req.stride(),
            len: req.pixels().len(),
        };
        SEEN.lock().unwrap().push(seen);
    }
}

/// The screen is 64 × 40 pixels. The small buffer holds 6 rows at 32 bits,
/// 12 rows at 16 bits and 24 rows at 8 bits: each format of `DisplayFormat`
/// needs at least two flushes for the screen. With the indexed formats, I1,
/// I2 and I4 fit the whole screen in one flush, and I8 (the palette and 8
/// rows) needs several.
const WIDTH: u32 = 64;
const HEIGHT: u32 = 40;
const SMALL: usize = 1024 + 64 * 8;
const SCREEN: usize = 64 * 4 * 40;

static SMALL_BUFFER: DrawBuf<SMALL> = DrawBuf::new();
static SMALL_CELL: DisplayCell<Recorder> = DisplayCell::new();
static SCREEN_BUFFER: DrawBuf<SCREEN> = DrawBuf::new();
static SCREEN_CELL: DisplayCell<Recorder> = DisplayCell::new();

/// Redraws the whole screen once and returns what the flushes said.
fn refresh(lv: &mut Lvgl, display: &Display) -> Vec<Seen> {
    SEEN.lock().unwrap().clear();
    // SAFETY: under the token, a live display.
    unsafe {
        let screen = sys::lv_display_get_screen_active(display.as_ptr());
        sys::lv_obj_invalidate(screen);
    }
    for _ in 0..3 {
        tick_inc(40);
        lv.timer_handler();
    }
    std::mem::take(&mut *SEEN.lock().unwrap())
}

/// Exactly the last flush of a refresh says so.
fn assert_last_only_at_the_end(seen: &[Seen]) {
    assert!(!seen.is_empty());
    for (i, s) in seen.iter().enumerate() {
        assert_eq!(s.last, i + 1 == seen.len(), "flush {i} of {}", seen.len());
    }
}

/// The unrotated screen, as a rectangle.
fn panel() -> Rect {
    (0, 0, WIDTH as i32 - 1, HEIGHT as i32 - 1)
}

/// What `lv_display_rotate_area` makes of `area` on the 64 × 40 panel.
fn on_the_panel(rotation: Rotation, (x1, y1, x2, y2): Rect) -> Rect {
    let (w, h) = (WIDTH as i32, HEIGHT as i32);
    match rotation {
        Rotation::Degrees0 => (x1, y1, x2, y2),
        Rotation::Degrees90 => (y1, h - 1 - x2, y2, h - 1 - x1),
        Rotation::Degrees180 => (w - 1 - x2, h - 1 - y2, w - 1 - x1, h - 1 - y1),
        Rotation::Degrees270 => (w - 1 - y2, x1, w - 1 - y1, x2),
    }
}

fn pixel_count((x1, y1, x2, y2): Rect) -> i64 {
    i64::from(x2 - x1 + 1) * i64::from(y2 - y1 + 1)
}

#[test]
fn flushes_describe_format_rotation_and_last_area() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let display = Display::create(
        &mut lv,
        &SMALL_CELL,
        Recorder,
        WIDTH,
        HEIGHT,
        DrawBuffers::single(&SMALL_BUFFER),
        RenderMode::Partial,
    )
    .unwrap();

    // The formats of `DisplayFormat`: no palette, whatever the format.
    let formats = [
        (
            DisplayFormat::Rgb565,
            sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565,
        ),
        (
            DisplayFormat::Rgb565Swapped,
            sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565_SWAPPED,
        ),
        (
            DisplayFormat::Rgb888,
            sys::lv_color_format_t_LV_COLOR_FORMAT_RGB888,
        ),
        (
            DisplayFormat::Xrgb8888,
            sys::lv_color_format_t_LV_COLOR_FORMAT_XRGB8888,
        ),
        (DisplayFormat::L8, sys::lv_color_format_t_LV_COLOR_FORMAT_L8),
    ];
    for (format, raw) in formats {
        display.set_color_format(&mut lv, format).unwrap();
        let seen = refresh(&mut lv, &display);
        // The rows of the buffer are fewer than the 40 of the screen.
        assert!(seen.len() >= 2, "{format:?}: {} flushes", seen.len());
        assert_last_only_at_the_end(&seen);
        for s in &seen {
            assert_eq!(s.format, raw, "{format:?}");
            assert_eq!(s.palette, 0, "{format:?}");
            assert_eq!(s.rotation, Rotation::Degrees0);
            // Without rotation the area is on the panel as it is.
            assert_eq!(s.rotated, s.area);
            let rows = (s.area.3 - s.area.1 + 1) as usize;
            assert_eq!(s.len, s.stride * rows, "{format:?}");
        }
        let covered: i64 = seen.iter().map(|s| pixel_count(s.area)).sum();
        assert_eq!(covered, pixel_count(panel()), "{format:?}");
    }

    // The indexed formats have no `DisplayFormat`: raw code sets them. The
    // slice holds the palette, then the rows of the area.
    let indexed = [
        (sys::lv_color_format_t_LV_COLOR_FORMAT_I1, 8),
        (sys::lv_color_format_t_LV_COLOR_FORMAT_I2, 16),
        (sys::lv_color_format_t_LV_COLOR_FORMAT_I4, 64),
        (sys::lv_color_format_t_LV_COLOR_FORMAT_I8, 1024),
    ];
    for (raw, palette) in indexed {
        // SAFETY: under the token, a live display; no refresh in between.
        unsafe { sys::lv_display_set_color_format(display.as_ptr(), raw) };
        let seen = refresh(&mut lv, &display);
        assert_last_only_at_the_end(&seen);
        if raw == sys::lv_color_format_t_LV_COLOR_FORMAT_I8 {
            assert!(seen.len() >= 2, "I8: {} flushes", seen.len());
        }
        for s in &seen {
            assert_eq!(s.format, raw);
            assert_eq!(s.palette, palette, "format {raw}");
            let rows = (s.area.3 - s.area.1 + 1) as usize;
            assert_eq!(s.len, palette + s.stride * rows, "format {raw}");
        }
        let covered: i64 = seen.iter().map(|s| pixel_count(s.area)).sum();
        assert_eq!(covered, pixel_count(panel()), "format {raw}");
    }

    // Rotations: LVGL renders the rotated screen, `rotated_area` is on the
    // panel.
    display
        .set_color_format(&mut lv, DisplayFormat::Rgb565)
        .unwrap();
    for rotation in [
        Rotation::Degrees90,
        Rotation::Degrees180,
        Rotation::Degrees270,
        Rotation::Degrees0,
    ] {
        display.set_rotation(&mut lv, rotation).unwrap();
        let seen = refresh(&mut lv, &display);
        assert!(!seen.is_empty(), "{rotation:?}");
        assert_last_only_at_the_end(&seen);
        let turned = matches!(rotation, Rotation::Degrees90 | Rotation::Degrees270);
        for s in &seen {
            assert_eq!(s.rotation, rotation);
            assert_eq!(s.rotated, on_the_panel(rotation, s.area), "{rotation:?}");
            // The area is as wide as the screen LVGL renders.
            let (w, h) = if turned {
                (HEIGHT, WIDTH)
            } else {
                (WIDTH, HEIGHT)
            };
            assert_eq!(s.area.2 - s.area.0 + 1, w as i32);
            assert!(s.area.3 < h as i32);
            // The rotated area fits the panel and has the turned size.
            let (rx1, ry1, rx2, ry2) = s.rotated;
            assert!(rx1 >= 0 && ry1 >= 0 && rx2 < WIDTH as i32 && ry2 < HEIGHT as i32);
            let (aw, ah) = (s.area.2 - s.area.0 + 1, s.area.3 - s.area.1 + 1);
            let (rw, rh) = (rx2 - rx1 + 1, ry2 - ry1 + 1);
            assert_eq!((rw, rh), if turned { (ah, aw) } else { (aw, ah) });
        }
        // The flushes cover the panel once.
        let covered: i64 = seen.iter().map(|s| pixel_count(s.rotated)).sum();
        assert_eq!(covered, pixel_count(panel()), "{rotation:?}");
    }

    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

#[test]
fn full_and_direct_flushes_describe_the_screen() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    // Created in partial mode, which fits any default color depth.
    let display = Display::create(
        &mut lv,
        &SCREEN_CELL,
        Recorder,
        WIDTH,
        HEIGHT,
        DrawBuffers::single(&SCREEN_BUFFER),
        RenderMode::Partial,
    )
    .unwrap();
    display
        .set_color_format(&mut lv, DisplayFormat::Rgb565)
        .unwrap();

    for mode in [RenderMode::Full, RenderMode::Direct] {
        display.set_render_mode(&mut lv, mode).unwrap();
        for rotation in [Rotation::Degrees0, Rotation::Degrees90] {
            display.set_rotation(&mut lv, rotation).unwrap();
            let seen = refresh(&mut lv, &display);
            assert!(!seen.is_empty(), "{mode:?} {rotation:?}");
            assert_last_only_at_the_end(&seen);
            let screen_rows = if rotation == Rotation::Degrees0 {
                HEIGHT
            } else {
                WIDTH
            } as usize;
            for s in &seen {
                assert_eq!(s.rotation, rotation);
                assert_eq!(s.format, sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565);
                assert_eq!(s.palette, 0);
                assert_eq!(s.rotated, on_the_panel(rotation, s.area));
                // The slice holds the rows of the screen, down to the last
                // row of the area.
                assert!(s.len >= s.stride * (s.area.3 as usize + 1), "{mode:?}");
                assert!(s.area.3 < screen_rows as i32);
            }
            if mode == RenderMode::Full {
                // One flush: the whole screen.
                assert_eq!(seen.len(), 1);
                assert_eq!(seen[0].rotated, panel());
                assert_eq!(seen[0].len, SCREEN);
            }
        }
        display.set_rotation(&mut lv, Rotation::Degrees0).unwrap();
    }

    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

/// Two small areas far apart: LVGL keeps them apart (joining them would
/// cost more pixels than drawing both), so the refresh flushes two areas
/// and only the second is the last.
#[test]
fn only_the_last_of_two_separate_areas_is_last() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let display = Display::create(
        &mut lv,
        &SCREEN_CELL,
        Recorder,
        WIDTH,
        HEIGHT,
        DrawBuffers::single(&SCREEN_BUFFER),
        RenderMode::Partial,
    )
    .unwrap();
    display
        .set_color_format(&mut lv, DisplayFormat::Rgb565)
        .unwrap();
    display
        .set_render_mode(&mut lv, RenderMode::Direct)
        .unwrap();
    // The first refresh draws the whole screen.
    refresh(&mut lv, &display);

    let first = sys::lv_area_t {
        x1: 0,
        y1: 0,
        x2: 3,
        y2: 3,
    };
    let second = sys::lv_area_t {
        x1: WIDTH as i32 - 4,
        y1: HEIGHT as i32 - 4,
        x2: WIDTH as i32 - 1,
        y2: HEIGHT as i32 - 1,
    };
    SEEN.lock().unwrap().clear();
    // SAFETY: under the token, a live display and its screen; the areas
    // are in the coordinates of the screen, which starts at (0, 0).
    unsafe {
        let screen = sys::lv_display_get_screen_active(display.as_ptr());
        sys::lv_obj_invalidate_area(screen, &first);
        sys::lv_obj_invalidate_area(screen, &second);
    }
    for _ in 0..3 {
        tick_inc(40);
        lv.timer_handler();
    }
    let seen = std::mem::take(&mut *SEEN.lock().unwrap());
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].area, rect(first));
    assert_eq!(seen[1].area, rect(second));
    assert!(!seen[0].last);
    assert!(seen[1].last);

    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}
