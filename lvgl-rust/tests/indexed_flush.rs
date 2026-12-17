//! The pixels a flush receives with an indexed color format (their own
//! process: they create displays). LVGL puts a palette before the pixels of
//! an indexed draw buffer and hands the start of the buffer to the flush
//! callback, so the slice holds the palette and all rows of the area.

use lvgl_rust::{
    Display, DisplayCell, DrawBuf, DrawBuffers, Flush, FlushRequest, LvglAccess, RenderMode, sys,
    tick_inc,
};
use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicU32, Ordering::Relaxed},
};

static LOCK: Mutex<()> = Mutex::new(());

struct Guard(#[allow(dead_code)] MutexGuard<'static, ()>);

// SAFETY: a guard of the mutex serializing every LVGL call of this process.
unsafe impl LvglAccess for Guard {}

/// The bytes before the pixels of an I1 buffer: two `lv_color32_t`.
const I1_PALETTE: usize = 2 * 4;

/// A 64-pixel wide I1 display (8 bytes a row). Creation checks the buffer
/// against the default color format, whose row takes 128 bytes (RGB565) or
/// 256 bytes (XRGB8888 with `color_depth_32`): the buffer holds one such
/// row, and 32 rows of I1 after the palette, so that a refresh of the whole
/// screen (40 rows) needs two flushes.
const WIDTH: u32 = 64;
const HEIGHT: u32 = 40;
const BUFFER: usize = 264;
static I1_BUFFER: DrawBuf<BUFFER> = DrawBuf::new();
static I1_CELL: DisplayCell<Check> = DisplayCell::new();
static FLUSHES: AtomicU32 = AtomicU32::new(0);
static ROWS: AtomicU32 = AtomicU32::new(0);

/// Checks the slice of each flush against the area.
struct Check {
    palette: usize,
}

impl Flush for Check {
    fn flush(&mut self, mut req: FlushRequest<'_>) {
        let area = req.area();
        let rows = (area.y2 - area.y1 + 1) as usize;
        let stride = req.stride();
        assert_eq!(stride, 8);
        let pixels = req.pixels();
        // The palette, then every row of the area: the last byte of the
        // last row is the last byte of the slice.
        assert_eq!(pixels.len(), self.palette + stride * rows);
        // A driver that skips the palette sees all the rows.
        assert_eq!(pixels[self.palette..].len(), stride * rows);
        // Every byte is readable and writable.
        for byte in pixels.iter_mut() {
            *byte = byte.wrapping_add(0);
        }
        FLUSHES.fetch_add(1, Relaxed);
        ROWS.fetch_add(rows as u32, Relaxed);
    }
}

#[test]
fn a_partial_flush_of_an_indexed_format_holds_the_palette_and_every_row() {
    let mut guard = Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()));
    let mut lv = lvgl_rust::init(&mut guard).unwrap();
    let display = Display::create(
        &mut lv,
        &I1_CELL,
        Check {
            palette: I1_PALETTE,
        },
        WIDTH,
        HEIGHT,
        DrawBuffers::single(&I1_BUFFER),
        RenderMode::Partial,
    )
    .unwrap();
    // `DisplayFormat` has no indexed format: raw code sets it, on a display
    // that no refresh has rendered yet.
    // SAFETY: a live display, under the token.
    unsafe {
        sys::lv_display_set_color_format(
            display.as_ptr(),
            sys::lv_color_format_t_LV_COLOR_FORMAT_I1,
        );
    }
    for _ in 0..4 {
        tick_inc(40);
        lv.timer_handler();
    }
    // The screen needs two flushes, and the area of the second one ends at
    // the last row of the screen.
    assert!(FLUSHES.load(Relaxed) >= 2);
    assert_eq!(ROWS.load(Relaxed) % HEIGHT, 0);
    assert!(ROWS.load(Relaxed) >= HEIGHT);
}
