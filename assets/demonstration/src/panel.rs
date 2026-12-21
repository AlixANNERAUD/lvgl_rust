//! The smart-home panel of the demonstration, built with the safe API. The
//! program that renders the GIF file and the WebAssembly module of the web
//! page build the same panel with `build`.
//!
//! The panel shows a thermostat arc, a light switch, a brightness slider, a
//! scene button and a power bar. The handlers keep the labels in step with
//! the controls.

use lvgl_rust::{
    Error, Font, Handle, IsA, Lvgl, Obj, ObjMut, Selector, Widget, WidgetExt, color,
    enums::{Align, EventCode, Part, State},
    widgets::{Arc, Bar, Button, Label, Slider, Switch},
};
use std::sync::OnceLock;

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

pub const TEMPERATURE_MIN: i32 = 160;
pub const TEMPERATURE_MAX: i32 = 280;
const POWER_MAX: i32 = 300;
/// The values of the controls before the script touches them, and the values
/// that it sets.
pub const BRIGHTNESS_START: i32 = 30;
pub const BRIGHTNESS_END: i32 = 85;
pub const TEMPERATURE_START: i32 = 205;
pub const TEMPERATURE_END: i32 = 245;

/// Handlers run inside LVGL and cannot return an error, and a panic there
/// would unwind through C code. They report a failed call on the standard
/// error stream instead.
fn report(what: &str, result: Result<(), Error>) {
    if let Err(error) = result {
        eprintln!("demonstration: {what} failed: {error:?}");
    }
}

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
        report(
            "temperature text",
            label.set_text_fmt(format_args!("{}.{}°", temperature / 10, temperature % 10)),
        );
    }
    if let Ok(label) = ui.lights_label.get(lv) {
        report(
            "lights text",
            label.set_text_str(if lights_on {
                "Lights  on"
            } else {
                "Lights  off"
            }),
        );
    }
    if let Ok(label) = ui.brightness_label.get(lv) {
        report(
            "brightness text",
            label.set_text_fmt(format_args!("Brightness  {brightness}%")),
        );
    }
    if let Ok(label) = ui.power_label.get(lv) {
        report(
            "power text",
            label.set_text_fmt(format_args!("Power  {power} W")),
        );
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
        report("scene text", label.set_text_str("Scene: Evening"));
    }
    refresh(lv);
}

/// Exclusive setup of an object kept by handle.
pub fn edit<W: Widget + IsA<Obj>>(
    lv: &mut Lvgl,
    object: Handle<W>,
    f: impl FnOnce(&mut ObjMut<'_, Obj>),
) {
    f(&mut object
        .upcast::<Obj>()
        .get_mut(lv)
        .expect("the object is alive"));
}

/// The controls that the script touches, and the touch indicator.
pub struct Anchors {
    pub switch: Handle<Switch>,
    pub slider: Handle<Slider>,
    pub arc: Handle<Arc>,
    pub scenes: Handle<Button>,
    pub indicator: Handle<Obj>,
}

pub const ARC_SIZE: i32 = 180;
pub const ARC_WIDTH: i32 = 14;

/// Builds the panel on the active screen of the default display and returns
/// the controls that a script or a test needs.
pub fn build(lv: &mut Lvgl) -> Anchors {
    let mut screen = lv
        .screen_active_mut()
        .expect("the display has an active screen");
    screen.set_style_bg_color(color::hex(0x101418), Selector::DEFAULT);
    screen.view().set_scrollable(false);

    // Each widget is created through the screen's `ObjMut`, lent as a view
    // for its shared setup, then kept by handle for its exclusive setup.
    let title = Label::create(&mut screen).expect("create the title");
    title.set_text_str("Living room").expect("set the title");
    let title = title.handle().expect("take a handle of the title");
    let scene_label = Label::create(&mut screen).expect("create the scene label");
    scene_label
        .set_text_str("Scene: none")
        .expect("set the scene label");
    let scene_label = scene_label
        .handle()
        .expect("take a handle of the scene label");

    let arc = Arc::create(&mut screen).expect("create the arc");
    arc.set_range(TEMPERATURE_MIN, TEMPERATURE_MAX);
    arc.set_value(TEMPERATURE_START);
    arc.on(EventCode::VALUE_CHANGED, |e| refresh(e.lv()))
        .expect("add the arc handler");
    let arc = arc.handle().expect("take a handle of the arc");

    let lights_label = Label::create(&mut screen)
        .expect("create the lights label")
        .handle()
        .expect("take a handle of the lights label");
    let switch = Switch::create(&mut screen).expect("create the switch");
    switch
        .on(EventCode::VALUE_CHANGED, |e| refresh(e.lv()))
        .expect("add the switch handler");
    let switch = switch.handle().expect("take a handle of the switch");
    let brightness_label = Label::create(&mut screen)
        .expect("create the brightness label")
        .handle()
        .expect("take a handle of the brightness label");
    let slider = Slider::create(&mut screen).expect("create the slider");
    slider.set_value(BRIGHTNESS_START, false);
    slider
        .on(EventCode::VALUE_CHANGED, |e| refresh(e.lv()))
        .expect("add the slider handler");
    let slider = slider.handle().expect("take a handle of the slider");
    let scenes = Button::create(&mut screen).expect("create the scene button");
    scenes
        .on(EventCode::CLICKED, |e| {
            // Handlers get shared access: exclusive work is posted.
            report(
                "evening scene request",
                e.lv().post(start_evening_scene, ()),
            );
        })
        .expect("add the scene button handler");
    let scenes = scenes.handle().expect("take a handle of the scene button");

    let power_label = Label::create(&mut screen)
        .expect("create the power label")
        .handle()
        .expect("take a handle of the power label");
    let power_bar = Bar::create(&mut screen).expect("create the power bar");
    power_bar.set_range(0, POWER_MAX);
    let power_bar = power_bar.handle().expect("take a handle of the power bar");

    // The touch indicator: a translucent disc that follows the scripted
    // pointer. It is created last, so LVGL draws it above the widgets.
    let indicator = Obj::create(&mut screen)
        .expect("create the touch indicator")
        .handle()
        .expect("take a handle of the touch indicator");

    // Thermostat arc, with its value and caption centered inside.
    let mut temperature = None;
    edit(lv, arc, |o| {
        o.set_size(ARC_SIZE, ARC_SIZE);
        o.set_style_arc_width(ARC_WIDTH, Part::MAIN);
        o.set_style_arc_width(ARC_WIDTH, Part::INDICATOR);
        o.align(Align::TOP_LEFT, 24, 62);
        let value = Label::create(o).expect("create the temperature label");
        value
            .set_text_str("20.5°")
            .expect("set the temperature label");
        temperature = Some(
            value
                .handle()
                .expect("take a handle of the temperature label"),
        );
        Label::create(o)
            .expect("create the arc caption")
            .set_text_str("Heating")
            .expect("set the arc caption");
    });
    let temperature = temperature.expect("the arc setup created the temperature label");
    let caption = arc
        .get(lv)
        .expect("the arc is alive")
        .child(1)
        .expect("the arc has a caption")
        .handle()
        .expect("take a handle of the arc caption");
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
    .expect("the interface is built once");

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
            .expect("create the button label")
            .set_text_str("Evening scene")
            .expect("set the button label");
    });
    let scenes_label = scenes
        .get(lv)
        .expect("the scene button is alive")
        .child(0)
        .expect("the scene button has a label")
        .handle()
        .expect("take a handle of the button label");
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
