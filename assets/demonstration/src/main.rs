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
mod script;

use lvgl_rust::{
    Display, DisplayCell, DrawBuf, DrawBuffers, Flush, FlushRequest, Font, Handle, Indev,
    IndevCell, IndevData, IndevKind, IsA, Lvgl, LvglAccess, Obj, ObjMut, Read, RenderMode,
    Selector, Widget, WidgetExt, color,
    enums::{Align, EventCode, Part, State},
    tick_inc,
    widgets::{Arc, Bar, Button, Label, Slider, Switch},
};
use script::{Pointer, Script};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};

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
            if let Some(out) = PIXELS.lock().unwrap().get_mut(dst..dst + n) {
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

/// The objects that the handlers and the script use.
struct Ui {
    temperature: Handle<Label>,
    arc: Handle<Arc>,
    lights_label: Handle<Label>,
    switch: Handle<Switch>,
    brightness_label: Handle<Label>,
    slider: Handle<Slider>,
    scene_label: Handle<Label>,
    power_label: Handle<Label>,
    power_bar: Handle<Bar>,
}

static UI: OnceLock<Ui> = OnceLock::new();

const TEMPERATURE_MIN: i32 = 160;
const TEMPERATURE_MAX: i32 = 280;
const POWER_MAX: i32 = 300;

/// Updates every label and the bar from the values of the controls.
/// Handlers call it with their shared access: it only sets text and a value.
fn refresh(lv: &Lvgl) {
    let Some(ui) = UI.get() else { return };
    let (Ok(arc), Ok(switch), Ok(slider)) = (ui.arc.get(lv), ui.switch.get(lv), ui.slider.get(lv))
    else {
        return;
    };
    let temperature = arc.get_value();
    let lights_on = switch.has_state(State::CHECKED);
    let brightness = slider.get_value();

    // The demonstration invents its power model: lights cost up to 80 W,
    // heating costs 10 W for each degree above 16.
    let lights = if lights_on { brightness * 80 / 100 } else { 0 };
    let heating = (temperature - TEMPERATURE_MIN) / 10 * 10;
    let power = (lights + heating).min(POWER_MAX);

    if let Ok(label) = ui.temperature.get(lv) {
        let _ = label.set_text_fmt(format_args!("{}.{}°", temperature / 10, temperature % 10));
    }
    if let Ok(label) = ui.lights_label.get(lv) {
        let _ = label.set_text_str(if lights_on {
            "Lights  on"
        } else {
            "Lights  off"
        });
    }
    if let Ok(label) = ui.brightness_label.get(lv) {
        let _ = label.set_text_fmt(format_args!("Brightness  {brightness}%"));
    }
    if let Ok(label) = ui.power_label.get(lv) {
        let _ = label.set_text_fmt(format_args!("Power  {power} W"));
    }
    if let Ok(bar) = ui.power_bar.get(lv) {
        bar.set_value(power, true);
    }
}

/// The button handler has shared access, so it posts this function: setting
/// a state needs exclusive access.
fn start_evening_scene(lv: &mut Lvgl, _: ()) {
    let Some(ui) = UI.get() else { return };
    if let Ok(mut switch) = ui.switch.upcast::<Obj>().get_mut(lv) {
        switch.add_state(State::CHECKED);
    }
    if let Ok(slider) = ui.slider.get(lv) {
        slider.set_value(40, true);
    }
    if let Ok(arc) = ui.arc.get(lv) {
        arc.set_value(220);
    }
    if let Ok(label) = ui.scene_label.get(lv) {
        let _ = label.set_text_str("Scene: Evening");
    }
    refresh(lv);
}

/// Exclusive setup of an object kept by handle.
fn edit<W: Widget + IsA<Obj>>(
    lv: &mut Lvgl,
    object: Handle<W>,
    f: impl FnOnce(&mut ObjMut<'_, Obj>),
) {
    f(&mut object.upcast::<Obj>().get_mut(lv).unwrap());
}

/// The controls that the script touches, and the touch indicator.
struct Anchors {
    switch: Handle<Switch>,
    slider: Handle<Slider>,
    arc: Handle<Arc>,
    scenes: Handle<Button>,
    indicator: Handle<Obj>,
}

const ARC_SIZE: i32 = 180;
const ARC_WIDTH: i32 = 14;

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
    let object = object.upcast::<Obj>().get(lv).unwrap();
    let area = object.get_coords();
    ((area.x1 + area.x2) / 2, (area.y1 + area.y2) / 2)
}

fn build(lv: &mut Lvgl) -> Anchors {
    let mut screen = lv.screen_active_mut().unwrap();
    screen.set_style_bg_color(color::hex(0x101418), Selector::DEFAULT);
    screen.view().set_scrollable(false);

    // Each widget is created through the screen's `ObjMut`, lent as a view
    // for its shared setup, then kept by handle for its exclusive setup.
    let title = Label::create(&mut screen).unwrap();
    title.set_text_str("Living room").unwrap();
    let title = title.handle().unwrap();
    let scene_label = Label::create(&mut screen).unwrap();
    scene_label.set_text_str("Scene: none").unwrap();
    let scene_label = scene_label.handle().unwrap();

    let arc = Arc::create(&mut screen).unwrap();
    arc.set_range(TEMPERATURE_MIN, TEMPERATURE_MAX);
    arc.set_value(205);
    arc.on(EventCode::VALUE_CHANGED, |e| refresh(e.lv()))
        .unwrap();
    let arc = arc.handle().unwrap();

    let lights_label = Label::create(&mut screen).unwrap().handle().unwrap();
    let switch = Switch::create(&mut screen).unwrap();
    switch
        .on(EventCode::VALUE_CHANGED, |e| refresh(e.lv()))
        .unwrap();
    let switch = switch.handle().unwrap();
    let brightness_label = Label::create(&mut screen).unwrap().handle().unwrap();
    let slider = Slider::create(&mut screen).unwrap();
    slider.set_value(30, false);
    slider
        .on(EventCode::VALUE_CHANGED, |e| refresh(e.lv()))
        .unwrap();
    let slider = slider.handle().unwrap();
    let scenes = Button::create(&mut screen).unwrap();
    scenes
        .on(EventCode::CLICKED, |e| {
            // Handlers get shared access: exclusive work is posted.
            let _ = e.lv().post(start_evening_scene, ());
        })
        .unwrap();
    let scenes = scenes.handle().unwrap();

    let power_label = Label::create(&mut screen).unwrap().handle().unwrap();
    let power_bar = Bar::create(&mut screen).unwrap();
    power_bar.set_range(0, POWER_MAX);
    let power_bar = power_bar.handle().unwrap();

    // The touch indicator: a translucent disc that follows the scripted
    // pointer. It is created last, so LVGL draws it above the widgets.
    let indicator = Obj::create(&mut screen).unwrap().handle().unwrap();

    // Thermostat arc, with its value and caption centered inside.
    let mut temperature = None;
    edit(lv, arc, |o| {
        o.set_size(ARC_SIZE, ARC_SIZE);
        o.set_style_arc_width(ARC_WIDTH, Part::MAIN);
        o.set_style_arc_width(ARC_WIDTH, Part::INDICATOR);
        o.align(Align::TOP_LEFT, 24, 62);
        let value = Label::create(o).unwrap();
        value.set_text_str("20.5°").unwrap();
        temperature = Some(value.handle().unwrap());
        Label::create(o).unwrap().set_text_str("Heating").unwrap();
    });
    let temperature = temperature.unwrap();
    let caption = arc.get(lv).unwrap().child(1).unwrap().handle().unwrap();
    edit(lv, temperature, |o| {
        o.set_style_text_font(Font::montserrat_40(), Selector::DEFAULT);
        o.align(Align::CENTER, 0, -6);
    });
    edit(lv, caption, |o| {
        o.set_style_text_color(color::hex(0x8b949e), Selector::DEFAULT);
        o.align(Align::CENTER, 0, 30);
    });

    UI.set(Ui {
        temperature,
        arc,
        lights_label,
        switch,
        brightness_label,
        slider,
        scene_label,
        power_label,
        power_bar,
    })
    .ok()
    .unwrap();

    // Title row.
    edit(lv, title, |o| {
        o.set_style_text_font(Font::montserrat_20(), Selector::DEFAULT);
        o.align(Align::TOP_LEFT, 20, 16);
    });
    edit(lv, scene_label, |o| {
        o.set_style_text_font(Font::montserrat_16(), Selector::DEFAULT);
        o.set_style_text_color(color::hex(0x8b949e), Selector::DEFAULT);
        o.align(Align::TOP_RIGHT, -20, 18);
    });

    // Controls column.
    edit(lv, lights_label, |o| {
        o.set_style_text_font(Font::montserrat_16(), Selector::DEFAULT);
        o.align(Align::TOP_LEFT, 250, 76);
    });
    edit(lv, switch, |o| o.align(Align::TOP_RIGHT, -22, 70));
    edit(lv, brightness_label, |o| {
        o.set_style_text_font(Font::montserrat_16(), Selector::DEFAULT);
        o.align(Align::TOP_LEFT, 250, 126);
    });
    edit(lv, slider, |o| {
        o.set_width(206);
        o.align(Align::TOP_LEFT, 252, 164);
    });
    edit(lv, scenes, |o| {
        o.set_size(206, 44);
        o.align(Align::TOP_LEFT, 250, 206);
        Label::create(o)
            .unwrap()
            .set_text_str("Evening scene")
            .unwrap();
    });
    let scenes_label = scenes.get(lv).unwrap().child(0).unwrap().handle().unwrap();
    edit(lv, scenes_label, |o| o.align(Align::CENTER, 0, 0));

    // Power row.
    edit(lv, power_label, |o| {
        o.set_style_text_font(Font::montserrat_16(), Selector::DEFAULT);
        o.align(Align::TOP_LEFT, 20, 274);
    });
    edit(lv, power_bar, |o| {
        o.set_size(286, 10);
        o.align(Align::TOP_RIGHT, -20, 279);
    });

    edit(lv, indicator, |o| {
        o.view().set_clickable(false);
        o.view().set_floating(true);
        o.set_size(28, 28);
        o.set_style_radius(14, Selector::DEFAULT);
        o.set_style_bg_color(color::hex(0xffffff), Selector::DEFAULT);
        o.set_style_bg_opa(70, Selector::DEFAULT);
        o.set_style_border_width(2, Selector::DEFAULT);
        o.set_style_border_color(color::hex(0xffffff), Selector::DEFAULT);
        o.set_style_pad_all(0, Selector::DEFAULT);
        o.set_style_opa(0, Selector::DEFAULT);
    });

    refresh(lv);
    Anchors {
        switch,
        slider,
        arc,
        scenes,
        indicator,
    }
}

/// Reads where the controls are. LVGL computes the layout in the first
/// timer periods, so this runs after them.
fn measure(lv: &mut Lvgl, anchors: &Anchors) -> Targets {
    let slider = anchors.slider.upcast::<Obj>().get(lv).unwrap().get_coords();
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

    let mut guard = Guard(LVGL.lock().unwrap());
    *PIXELS.lock().unwrap() = vec![0; WIDTH * HEIGHT * 4];
    let mut lv = lvgl_rust::init(&mut guard).unwrap();
    let _display = Display::create(
        &mut lv,
        &PANEL,
        Framebuffer,
        WIDTH as u32,
        HEIGHT as u32,
        DrawBuffers::single(&BUF),
        RenderMode::Full,
    )
    .unwrap();
    let _pointer = Indev::create(&mut lv, &POINTER, ScriptedPointer, IndevKind::Pointer).unwrap();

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

        let pixels = PIXELS.lock().unwrap().clone();
        match frames.last() {
            Some(last) if *last == pixels => *delays.last_mut().unwrap() += FRAME_MS,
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
    let start_brightness = 30;
    let end_brightness = 85;
    let start_temperature = 205;
    let end_temperature = 245;
    script::Controls {
        switch: targets.switch,
        slider_from: slider_point(targets, start_brightness),
        slider_to: slider_point(targets, end_brightness),
        arc_from: arc_point(targets, start_temperature),
        arc_to: arc_point(targets, end_temperature),
        arc_via: arc_point(targets, (start_temperature + end_temperature) / 2),
        button: targets.button,
    }
}
