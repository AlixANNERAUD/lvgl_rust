//! The cost of the embedded-graphics adapter (feature `embedded-graphics`).
//! It times a display refresh whose flush goes through `DrawTargetFlush`
//! into a frame in memory against a hand-written `Flush` that copies the
//! same pixels into the same frame, in nanoseconds per refresh (median and
//! minimum of 21 samples, after a warm-up batch; the two paths' samples
//! alternate). It also checks the size of `DrawTargetFlush`.
//!
//! It is a benchmark of its own, not rows of `overhead.rs`: a build of
//! `overhead` with the feature moved the event rows by 1 to 2 ns, with the
//! same instructions at other addresses (code placement). Keeping the
//! adapter out of `overhead.rs` keeps those rows comparable between builds.
//!
//! Run with `mise run overhead`, which runs it after `overhead.rs`. With
//! `LVGL_RUST_OVERHEAD_OUTPUT` set to a directory, the tables are written
//! there as the Markdown fragments `adapter.md` and `adapter-types.md`.

mod support;

use crate::support::{Stats, Token, cell, enter, escape, pair};
use core::convert::Infallible;
use embedded_graphics_core::{
    Pixel,
    draw_target::DrawTarget,
    geometry::{OriginDimensions, Size},
    pixelcolor::Rgb565,
    prelude::IntoStorage,
    primitives::Rectangle,
};
use lvgl_rust::TargetError;
use lvgl_rust::{
    Display, DisplayCell, DrawBuf, DrawBuffers, DrawTargetFlush, Flush, FlushRequest, RenderMode,
    Rotation, sys,
};
use std::{fmt::Write as _, mem::size_of};

/// The panel: 128 × 64 pixels, 2 bytes a pixel (RGB565, the format
/// of `lvgl-rust/conf`). The draw buffer holds the whole screen, so
/// that one area is one flush.
const WIDTH: usize = 128;
const HEIGHT: usize = 64;
const BYTES: usize = WIDTH * HEIGHT * 2;

/// Refreshes per sample: the whole screen, and one small block.
const FULL: u32 = 3_000;
const SMALL: u32 = 30_000;

static ADAPTER_CELL: DisplayCell<DrawTargetFlush<Memory>> = DisplayCell::new();
static HAND_CELL: DisplayCell<HandWritten> = DisplayCell::new();
static ADAPTER_BUFFER: DrawBuf<BYTES> = DrawBuf::new();
static HAND_BUFFER: DrawBuf<BYTES> = DrawBuf::new();

/// An in-memory panel: the frame, in the byte order of LVGL's RGB565
/// (little endian), and the number of pixels it received.
struct Memory {
    frame: Vec<u8>,
    drawn: usize,
}

impl OriginDimensions for Memory {
    fn size(&self) -> Size {
        Size::new(WIDTH as u32, HEIGHT as u32)
    }
}

impl DrawTarget for Memory {
    type Color = Rgb565;
    type Error = Infallible;

    fn draw_iter<I: IntoIterator<Item = Pixel<Rgb565>>>(
        &mut self,
        pixels: I,
    ) -> Result<(), Infallible> {
        for Pixel(point, color) in pixels {
            let at = (point.y as usize * WIDTH + point.x as usize) * 2;
            self.frame[at..at + 2].copy_from_slice(&color.into_storage().to_le_bytes());
            self.drawn += 1;
        }
        Ok(())
    }

    fn fill_contiguous<I: IntoIterator<Item = Rgb565>>(
        &mut self,
        area: &Rectangle,
        colors: I,
    ) -> Result<(), Infallible> {
        let (x, y) = (area.top_left.x as usize, area.top_left.y as usize);
        let (width, height) = (area.size.width as usize, area.size.height as usize);
        let mut colors = colors.into_iter();
        for row in 0..height {
            let start = ((y + row) * WIDTH + x) * 2;
            for (bytes, color) in self.frame[start..start + width * 2]
                .chunks_exact_mut(2)
                .zip(&mut colors)
            {
                bytes.copy_from_slice(&color.into_storage().to_le_bytes());
            }
        }
        self.drawn += width * height;
        Ok(())
    }
}

/// A hand-written driver for the same panel: it copies the bytes of
/// the draw buffer into the frame, row by row, and turns them by
/// 90 degrees when the display is turned. The turned copy moves one pixel
/// at a time, so the row of the turned display compares the adapter with a
/// slow baseline.
struct HandWritten {
    frame: Vec<u8>,
    drawn: usize,
}

impl Flush for HandWritten {
    fn flush(&mut self, mut req: FlushRequest<'_>) {
        let area = req.area();
        let panel = req.rotated_area();
        let stride = req.stride();
        let rotation = req.rotation();
        let width = (area.x2 - area.x1 + 1) as usize;
        let height = (area.y2 - area.y1 + 1) as usize;
        let pixels = req.pixels();
        match rotation {
            Rotation::Degrees0 => {
                for row in 0..height {
                    let from = row * stride;
                    let to = ((area.y1 as usize + row) * WIDTH + area.x1 as usize) * 2;
                    self.frame[to..to + width * 2].copy_from_slice(&pixels[from..from + width * 2]);
                }
            }
            // The first row of the panel area is the last column
            // of the area, read from the top down.
            Rotation::Degrees90 => {
                for row in 0..width {
                    for column in 0..height {
                        let from = column * stride + (width - 1 - row) * 2;
                        let to =
                            ((panel.y1 as usize + row) * WIDTH + panel.x1 as usize + column) * 2;
                        self.frame[to..to + 2].copy_from_slice(&pixels[from..from + 2]);
                    }
                }
            }
            _ => unimplemented!("the benchmark turns by 90 degrees only"),
        }
        self.drawn += width * height;
    }
}

const BACKGROUND: (u8, u8, u8) = (0x10, 0x20, 0x30);
const ORANGE: (u8, u8, u8) = (0xF8, 0x84, 0x10);
const WHITE: (u8, u8, u8) = (0xFF, 0xFF, 0xFF);
/// The size of the small block, in pixels.
const BLOCK_PIXELS: usize = 24 * 12;

/// A display with a background and two blocks, so that a turned
/// frame differs from a plain one.
struct Scene {
    display: Display,
    /// The small block: the area of the partial refreshes.
    block: *mut sys::lv_obj_t,
}

impl Scene {
    fn new(display: Display) -> Self {
        let paint = |object: *mut sys::lv_obj_t, (r, g, b): (u8, u8, u8)| {
            // SAFETY: a live object, under the token.
            unsafe {
                sys::lv_obj_set_style_bg_color(object, sys::_LV_COLOR_MAKE(r, g, b), 0);
                sys::lv_obj_set_style_bg_opa(object, 255, 0);
            }
        };
        // SAFETY: a live display, under the token. Raw objects
        // without style.
        let (screen, block) = unsafe {
            let screen = sys::lv_display_get_screen_active(display.as_ptr());
            sys::lv_obj_remove_style_all(screen);
            sys::lv_obj_remove_flag(screen, sys::lv_obj_flag_t_LV_OBJ_FLAG_SCROLLABLE);
            let block = sys::lv_obj_create(screen);
            sys::lv_obj_remove_style_all(block);
            sys::lv_obj_set_pos(block, 8, 8);
            sys::lv_obj_set_size(block, 24, 12);
            let bar = sys::lv_obj_create(screen);
            sys::lv_obj_remove_style_all(bar);
            sys::lv_obj_set_pos(bar, 40, 20);
            sys::lv_obj_set_size(bar, 10, 30);
            paint(bar, WHITE);
            (screen, block)
        };
        paint(screen, BACKGROUND);
        paint(block, ORANGE);
        Self { display, block }
    }

    /// Redraws the whole screen now.
    fn refresh_screen(&self) {
        // SAFETY: a live display, under the token.
        unsafe {
            sys::lv_obj_invalidate(sys::lv_display_get_screen_active(self.display.as_ptr()));
            sys::lv_refr_now(self.display.as_ptr());
        }
    }

    /// Redraws the small block now.
    fn refresh_block(&self) {
        // SAFETY: a live display and its object, under the token.
        unsafe {
            sys::lv_obj_invalidate(self.block);
            sys::lv_refr_now(self.display.as_ptr());
        }
    }
}

struct Row {
    case: &'static str,
    pixels: usize,
    adapter: Stats,
    hand: Stats,
}

/// The frames and the pixel counts of both drivers.
fn state(token: &mut Token) -> (Vec<u8>, usize, Vec<u8>, usize) {
    let mut lv = enter(token);
    let adapter = ADAPTER_CELL.driver_mut(&mut lv).expect("adapter driver");
    let (adapter_frame, adapter_drawn) = (adapter.target().frame.clone(), adapter.target().drawn);
    let hand = HAND_CELL.driver_mut(&mut lv).expect("hand-written driver");
    (adapter_frame, adapter_drawn, hand.frame.clone(), hand.drawn)
}

/// Refreshes both displays once and checks what the drivers
/// received: the pixels of the area, and the same frame.
fn check(token: &mut Token, pixels: usize, refresh: fn(&Scene), adapter: &Scene, hand: &Scene) {
    let (_, adapter_before, _, hand_before) = state(token);
    {
        let _lv = enter(token);
        refresh(adapter);
        refresh(hand);
    }
    let (adapter_frame, adapter_after, hand_frame, hand_after) = state(token);
    assert_eq!(adapter_after - adapter_before, pixels, "adapter pixels");
    assert_eq!(hand_after - hand_before, pixels, "hand-written pixels");
    assert!(
        adapter_frame == hand_frame,
        "the adapter and the hand-written driver draw the same frame"
    );
    assert!(
        adapter_frame.iter().any(|&b| b != adapter_frame[0]),
        "the frame is not blank"
    );
}

fn rows(token: &mut Token) -> Vec<Row> {
    let (adapter, hand) = {
        let mut lv = enter(token);
        let adapter = Display::create(
            &mut lv,
            &ADAPTER_CELL,
            DrawTargetFlush::new(Memory {
                frame: vec![0; BYTES],
                drawn: 0,
            }),
            WIDTH as u32,
            HEIGHT as u32,
            DrawBuffers::single(&ADAPTER_BUFFER),
            RenderMode::Partial,
        )
        .expect("adapter display");
        let hand = Display::create(
            &mut lv,
            &HAND_CELL,
            HandWritten {
                frame: vec![0; BYTES],
                drawn: 0,
            },
            WIDTH as u32,
            HEIGHT as u32,
            DrawBuffers::single(&HAND_BUFFER),
            RenderMode::Partial,
        )
        .expect("hand-written display");
        (Scene::new(adapter), Scene::new(hand))
    };
    let mut rows = Vec::new();
    let mut run = |token: &mut Token,
                   case: &'static str,
                   pixels: usize,
                   iterations: u32,
                   refresh: fn(&Scene)| {
        check(token, pixels, refresh, &adapter, &hand);
        let (adapter_stats, hand_stats) = pair(
            token,
            iterations,
            |t, n| {
                let _lv = enter(t);
                for _ in 0..n {
                    refresh(&adapter);
                }
            },
            |t, n| {
                let _lv = enter(t);
                for _ in 0..n {
                    refresh(&hand);
                }
            },
        );
        rows.push(Row {
            case,
            pixels,
            adapter: adapter_stats,
            hand: hand_stats.expect("a second path"),
        });
    };
    run(
        token,
        "Whole screen, no rotation",
        WIDTH * HEIGHT,
        FULL,
        Scene::refresh_screen,
    );
    run(
        token,
        "One block of 24 × 12 pixels, no rotation",
        BLOCK_PIXELS,
        SMALL,
        Scene::refresh_block,
    );
    {
        let mut lv = enter(token);
        for scene in [&adapter, &hand] {
            scene
                .display
                .set_rotation(&mut lv, Rotation::Degrees90)
                .expect("rotation");
        }
    }
    run(
        token,
        "Whole screen, turned by 90 degrees",
        WIDTH * HEIGHT,
        FULL,
        Scene::refresh_screen,
    );
    rows
}

fn table(rows: &[Row]) -> String {
    let mut out = String::new();
    out.push_str(
        "| Refresh | Pixels | `DrawTargetFlush`, ns | Hand-written `Flush`, ns | Difference, ns | Difference per pixel, ns |\n",
    );
    out.push_str("| --- | ---: | ---: | ---: | ---: | ---: |\n");
    for r in rows {
        let difference = r.adapter.median - r.hand.median;
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {:+.0} | {:+.2} |",
            escape(r.case),
            r.pixels,
            cell(Some(r.adapter)),
            cell(Some(r.hand)),
            difference,
            difference / r.pixels as f64
        );
    }
    out
}

/// A target with no data that discards its pixels.
struct Discard;

impl OriginDimensions for Discard {
    fn size(&self) -> Size {
        Size::new(1, 1)
    }
}

impl DrawTarget for Discard {
    type Color = Rgb565;
    type Error = Infallible;

    fn draw_iter<I: IntoIterator<Item = Pixel<Rgb565>>>(
        &mut self,
        pixels: I,
    ) -> Result<(), Infallible> {
        pixels.into_iter().for_each(drop);
        Ok(())
    }
}

/// The size of `DrawTargetFlush<T>` for a target with no data, checked
/// against the layout that the documentation states for 32-bit targets.
fn types_table() -> String {
    let pointer = size_of::<usize>();
    // The frame end function (a pointer), the first error and the failure
    // count. The target's own size comes on top.
    let error = size_of::<Option<TargetError<Infallible>>>();
    let adapter = size_of::<DrawTargetFlush<Discard>>();
    assert_eq!(size_of::<Discard>(), 0);
    let layout = |pointer: usize| (pointer + error + 2).next_multiple_of(pointer);
    assert_eq!(adapter, layout(pointer));
    let mut out = String::new();
    let _ = writeln!(
        out,
        "| Type | Bytes on this host ({}-bit) | Bytes on 32-bit targets | Holds |",
        pointer * 8
    );
    out.push_str("| --- | ---: | ---: | --- |\n");
    let _ = writeln!(
        out,
        "| `DrawTargetFlush<T>`, `T` with no data | {adapter} | {} | a frame end function, the first error and a failure count; plus the size of `T` |",
        layout(4)
    );
    out
}

fn main() {
    let mut token = Token;
    // The first display that LVGL creates becomes the default one.
    drop(lvgl_rust::init(&mut token).expect("init"));
    let table = table(&rows(&mut token));
    let types = types_table();
    println!("{table}\n{types}");
    if let Some(dir) = std::env::var_os("LVGL_RUST_OVERHEAD_OUTPUT") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("output directory");
        std::fs::write(dir.join("adapter.md"), table).expect("adapter.md");
        std::fs::write(dir.join("adapter-types.md"), types).expect("adapter-types.md");
    }
}
