//! The smart-home panel of the README in a browser: the same interface as
//! `assets/demonstration`, built with the safe API and compiled to
//! WebAssembly (`wasm32-unknown-unknown`). The page forwards the pointer
//! of the visitor and draws the pixels that LVGL renders.
//!
//! The module exports six `demonstration_*` functions to the page. Its
//! `unsafe` items are the `no_mangle` attribute of these exports and
//! `unsafe impl LvglAccess for Guard`: the guard of the mutex that
//! serializes every LVGL call of the module.

// The panel is shared with the program that renders the GIF file, which
// uses items that this crate does not.
#[allow(dead_code)]
#[path = "../../demonstration/src/panel.rs"]
mod panel;

use lvgl_rust::{
    Display, DisplayCell, DrawBuf, DrawBuffers, Flush, FlushRequest, Indev, IndevCell, IndevData,
    IndevKind, Lvgl, LvglAccess, Read, RenderMode, tick_inc,
};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};

const WIDTH: usize = 480;
const HEIGHT: usize = 320;
/// Rows that LVGL renders at once: a partial render mode needs a buffer of
/// a few rows, not of the whole screen.
const BUFFER_ROWS: usize = 40;

static LVGL: Mutex<()> = Mutex::new(());
struct Guard(#[allow(dead_code)] MutexGuard<'static, ()>);
// SAFETY: a guard of the mutex serializing every LVGL call of the module.
unsafe impl LvglAccess for Guard {}

fn lock() -> Guard {
    // A panic aborts the module, so the lock is never poisoned in practice.
    Guard(LVGL.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The pixels that the page shows: RGBA, one row after the other.
static PIXELS: Mutex<Vec<u8>> = Mutex::new(Vec::new());
/// Counts the flushes, so that the page redraws only after a change.
static FLUSHES: AtomicU32 = AtomicU32::new(0);

struct Canvas;

impl Flush for Canvas {
    fn flush(&mut self, mut req: FlushRequest<'_>) {
        let area = req.area();
        let stride = req.stride();
        let width = (area.x2 - area.x1 + 1) as usize;
        let mut pixels = PIXELS.lock().unwrap_or_else(PoisonError::into_inner);
        for (y, row) in req.pixels().chunks(stride).enumerate() {
            let start = ((area.y1 as usize + y) * WIDTH + area.x1 as usize) * 4;
            let Some(out) = pixels.get_mut(start..start + width * 4) else {
                continue;
            };
            // LVGL writes B, G, R, X: the canvas wants R, G, B, A.
            for (out, source) in out.chunks_exact_mut(4).zip(row.chunks_exact(4)) {
                out.copy_from_slice(&[source[2], source[1], source[0], 255]);
            }
        }
        FLUSHES.fetch_add(1, Relaxed);
    }
}

static DISPLAY: DisplayCell<Canvas> = DisplayCell::new();
static BUFFER: DrawBuf<{ WIDTH * 4 * BUFFER_ROWS }> = DrawBuf::new();

/// The pointer of the visitor, as the page reports it.
static POINTER_X: AtomicI32 = AtomicI32::new(0);
static POINTER_Y: AtomicI32 = AtomicI32::new(0);
static POINTER_DOWN: AtomicBool = AtomicBool::new(false);
/// Set by a press and cleared by the next read: LVGL polls the pointer
/// once for each timer period, so a tap shorter than a period would pass
/// unseen without it.
static POINTER_TAP: AtomicBool = AtomicBool::new(false);

struct Pointer;

impl Read for Pointer {
    fn read(&mut self, data: &mut IndevData<'_>) {
        data.set_point(POINTER_X.load(Relaxed), POINTER_Y.load(Relaxed));
        // Always clear the tap latch, also while the pointer is held down.
        let tap = POINTER_TAP.swap(false, Relaxed);
        data.set_pressed(POINTER_DOWN.load(Relaxed) || tap);
    }
}

static POINTER: IndevCell<Pointer> = IndevCell::new();

fn start() -> Result<(), lvgl_rust::Error> {
    *PIXELS.lock().unwrap_or_else(PoisonError::into_inner) = vec![0; WIDTH * HEIGHT * 4];
    let mut guard = lock();
    let mut lv = lvgl_rust::init(&mut guard)?;
    let _display = Display::create(
        &mut lv,
        &DISPLAY,
        Canvas,
        WIDTH as u32,
        HEIGHT as u32,
        DrawBuffers::single(&BUFFER),
        RenderMode::Partial,
    )?;
    let _pointer = Indev::create(&mut lv, &POINTER, Pointer, IndevKind::Pointer)?;
    panel::build(&mut lv);
    Ok(())
}

/// Starts LVGL and builds the panel. Returns 0 on success, and 1 if LVGL
/// refuses to start or the module already started.
#[unsafe(no_mangle)]
pub extern "C" fn demonstration_start() -> u32 {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Relaxed) {
        return 1;
    }
    u32::from(start().is_err())
}

/// Advances the LVGL clock by `elapsed_ms` and runs its timers. Returns 1
/// if LVGL drew something, so that the page copies the pixels again.
#[unsafe(no_mangle)]
pub extern "C" fn demonstration_frame(elapsed_ms: u32) -> u32 {
    let before = FLUSHES.load(Relaxed);
    let mut guard = lock();
    tick_inc(elapsed_ms);
    if let Ok(mut lv) = Lvgl::enter(&mut guard) {
        lv.timer_handler();
    }
    u32::from(FLUSHES.load(Relaxed) != before)
}

/// Reports the pointer: a position in pixels of the display, and whether
/// the button is down.
#[unsafe(no_mangle)]
pub extern "C" fn demonstration_pointer(x: i32, y: i32, down: u32) {
    POINTER_X.store(x, Relaxed);
    POINTER_Y.store(y, Relaxed);
    if down != 0 {
        POINTER_TAP.store(true, Relaxed);
    }
    POINTER_DOWN.store(down != 0, Relaxed);
}

/// The address of the RGBA pixels in the memory of the module. The
/// address does not change after `demonstration_start`.
#[unsafe(no_mangle)]
pub extern "C" fn demonstration_pixels() -> *const u8 {
    PIXELS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ptr()
}

/// The width of the display, in pixels.
#[unsafe(no_mangle)]
pub extern "C" fn demonstration_width() -> u32 {
    WIDTH as u32
}

/// The height of the display, in pixels.
#[unsafe(no_mangle)]
pub extern "C" fn demonstration_height() -> u32 {
    HEIGHT as u32
}
