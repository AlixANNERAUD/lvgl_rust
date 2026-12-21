//! Renders the animated demonstration of the README: a smart-home panel,
//! built with the safe API and driven by a scripted pointer device, written
//! as a looping GIF file.
//!
//! Usage: `demonstration <output.gif> [<frame directory>]`. With a frame
//! directory, the program also writes each distinct frame as a PNG file.
//!
//! Every pixel of the GIF is LVGL output: the program only reads the
//! display buffer after each timer period.

mod encode;
mod panel;
mod script;

use lvgl_rust::{
    Display, DisplayCell, DrawBuf, DrawBuffers, Flush, FlushRequest, Handle, Indev, IndevCell,
    IndevData, IndevKind, IsA, Lvgl, LvglAccess, Obj, Read, RenderMode, Selector, tick_inc,
};
use panel::{
    ARC_SIZE, ARC_WIDTH, Anchors, BRIGHTNESS_END, BRIGHTNESS_START, TEMPERATURE_END,
    TEMPERATURE_MAX, TEMPERATURE_MIN, TEMPERATURE_START, build, edit,
};
use script::{Pointer, Script};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};

pub const WIDTH: usize = 480;
pub const HEIGHT: usize = 320;
/// Time between two frames: LVGL time advances by this much per frame.
pub const FRAME_MS: u32 = 40;

static LVGL: Mutex<()> = Mutex::new(());
struct Guard(#[allow(dead_code)] MutexGuard<'static, ()>);
// SAFETY: a guard of the mutex serializing every LVGL call of the program.
unsafe impl LvglAccess for Guard {}

/// The display buffer, as the last flush left it (32-bit pixels, B G R X).
static PIXELS: Mutex<Vec<u8>> = Mutex::new(Vec::new());

struct Framebuffer;

impl Flush for Framebuffer {
    fn flush(&mut self, mut req: FlushRequest<'_>) {
        let area = req.area();
        let stride = req.stride();
        let row_bytes = ((area.x2 - area.x1 + 1) as usize) * 4;
        for (y, row) in req.pixels().chunks(stride).enumerate() {
            let dst = (area.y1 as usize + y) * WIDTH * 4 + area.x1 as usize * 4;
            let n = row_bytes.min(row.len());
            // A panic here would unwind through C code, so take the pixels
            // even from a poisoned lock.
            if let Some(out) = PIXELS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get_mut(dst..dst + n)
            {
                out.copy_from_slice(&row[..n]);
            }
        }
    }
}

static PANEL: DisplayCell<Framebuffer> = DisplayCell::new();
static BUF: DrawBuf<{ WIDTH * HEIGHT * 4 }> = DrawBuf::new();

/// The scripted pointer: the program sets it before each frame, and LVGL
/// reads it when it polls the input device.
static POINTER_X: AtomicI32 = AtomicI32::new(0);
static POINTER_Y: AtomicI32 = AtomicI32::new(0);
static POINTER_DOWN: AtomicBool = AtomicBool::new(false);

struct ScriptedPointer;

impl Read for ScriptedPointer {
    fn read(&mut self, data: &mut IndevData<'_>) {
        data.set_point(POINTER_X.load(Relaxed), POINTER_Y.load(Relaxed));
        data.set_pressed(POINTER_DOWN.load(Relaxed));
    }
}

static POINTER: IndevCell<ScriptedPointer> = IndevCell::new();

/// Where the script finds the controls, in screen coordinates.
struct Targets {
    switch: (i32, i32),
    slider_left: i32,
    slider_right: i32,
    slider_y: i32,
    arc_center: (i32, i32),
    arc_radius: i32,
    button: (i32, i32),
}

/// The point of the arc ring that stands for `value`: the arc starts at 135
/// degrees and sweeps 270 degrees clockwise (the y axis points down).
fn arc_point(targets: &Targets, value: i32) -> (i32, i32) {
    let fraction = (value - TEMPERATURE_MIN) as f64 / (TEMPERATURE_MAX - TEMPERATURE_MIN) as f64;
    let angle = (135.0 + 270.0 * fraction).to_radians();
    let (cx, cy) = targets.arc_center;
    (
        cx + (targets.arc_radius as f64 * angle.cos()).round() as i32,
        cy + (targets.arc_radius as f64 * angle.sin()).round() as i32,
    )
}

fn slider_point(targets: &Targets, percent: i32) -> (i32, i32) {
    let span = targets.slider_right - targets.slider_left;
    (targets.slider_left + span * percent / 100, targets.slider_y)
}

fn center(lv: &mut Lvgl, object: Handle<impl IsA<Obj>>) -> (i32, i32) {
    let object = object.upcast::<Obj>().get(lv).expect("the object is alive");
    let area = object.get_coords();
    ((area.x1 + area.x2) / 2, (area.y1 + area.y2) / 2)
}

/// Reads where the controls are. LVGL computes the layout in the first
/// timer periods, so this runs after them.
fn measure(lv: &mut Lvgl, anchors: &Anchors) -> Targets {
    let slider = anchors
        .slider
        .upcast::<Obj>()
        .get(lv)
        .expect("the slider is alive")
        .get_coords();
    Targets {
        switch: center(lv, anchors.switch),
        // The knob of the slider is as wide as the slider is high: the
        // ends of the track are half a knob inside the object.
        slider_left: slider.x1 + 8,
        slider_right: slider.x2 - 8,
        slider_y: (slider.y1 + slider.y2) / 2,
        arc_center: center(lv, anchors.arc),
        arc_radius: ARC_SIZE / 2 - ARC_WIDTH / 2,
        button: center(lv, anchors.scenes),
    }
}

/// What the program shows at the pointer: nothing until the first move, a
/// small ring while the pointer is up, a bigger and brighter disc while it
/// is down.
fn place_indicator(lv: &mut Lvgl, indicator: Handle<Obj>, pointer: &Pointer) {
    edit(lv, indicator, |o| {
        let size = if pointer.down { 22 } else { 30 };
        o.set_size(size, size);
        o.set_style_radius(size / 2, Selector::DEFAULT);
        o.set_pos(pointer.x - size / 2, pointer.y - size / 2);
        o.set_style_opa(if pointer.visible { 255 } else { 0 }, Selector::DEFAULT);
        o.set_style_bg_opa(if pointer.down { 140 } else { 50 }, Selector::DEFAULT);
    });
}

fn main() {
    let output = std::env::args().nth(1).expect("output GIF path");
    let frames_directory = std::env::args().nth(2);

    let mut guard = Guard(LVGL.lock().expect("lock LVGL"));
    *PIXELS.lock().expect("lock the pixels") = vec![0; WIDTH * HEIGHT * 4];
    let mut lv = lvgl_rust::init(&mut guard).expect("initialize LVGL");
    let _display = Display::create(
        &mut lv,
        &PANEL,
        Framebuffer,
        WIDTH as u32,
        HEIGHT as u32,
        DrawBuffers::single(&BUF),
        RenderMode::Full,
    )
    .expect("create the display");
    let _pointer = Indev::create(&mut lv, &POINTER, ScriptedPointer, IndevKind::Pointer)
        .expect("create the pointer device");

    let anchors = build(&mut lv);
    let indicator = anchors.indicator;

    // Let the first frame settle: the theme and the layout need a few
    // timer periods.
    for _ in 0..5 {
        tick_inc(FRAME_MS);
        lv.timer_handler();
    }
    let targets = measure(&mut lv, &anchors);
    let pointer_steps = Script::demonstration(&targets_to_script(&targets));

    let mut frames: Vec<Vec<u8>> = Vec::new();
    let mut delays: Vec<u32> = Vec::new();
    for pointer in &pointer_steps {
        POINTER_X.store(pointer.x, Relaxed);
        POINTER_Y.store(pointer.y, Relaxed);
        POINTER_DOWN.store(pointer.down, Relaxed);
        place_indicator(&mut lv, indicator, pointer);
        tick_inc(FRAME_MS);
        lv.timer_handler();

        let pixels = PIXELS.lock().expect("lock the pixels").clone();
        match frames.last() {
            Some(last) if *last == pixels => {
                *delays.last_mut().expect("a frame has a delay") += FRAME_MS
            }
            _ => {
                frames.push(pixels);
                delays.push(FRAME_MS);
            }
        }
    }

    if let Some(directory) = frames_directory {
        encode::write_png_frames(&directory, &frames);
    }
    encode::write_gif(&output, &frames, &delays);
    let total: u32 = delays.iter().sum();
    println!(
        "wrote {output}: {} distinct frames over {total} ms",
        frames.len()
    );
}

fn targets_to_script(targets: &Targets) -> script::Controls {
    script::Controls {
        switch: targets.switch,
        slider_from: slider_point(targets, BRIGHTNESS_START),
        slider_to: slider_point(targets, BRIGHTNESS_END),
        arc_from: arc_point(targets, TEMPERATURE_START),
        arc_to: arc_point(targets, TEMPERATURE_END),
        arc_via: arc_point(targets, (TEMPERATURE_START + TEMPERATURE_END) / 2),
        button: targets.button,
    }
}
