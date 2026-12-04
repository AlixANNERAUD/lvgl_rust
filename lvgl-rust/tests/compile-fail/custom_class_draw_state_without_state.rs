//! A class declared without state has no state to read: `state()` exists
//! only for a class with state.

use lvgl_rust::{ClassOptions, DrawEvent, Obj, custom_class};

fn lamp_draw(event: &DrawEvent<'_, Lamp>) {
    let _ = event.state();
}

custom_class! {
    struct Lamp: Obj = ClassOptions::new(c"lamp").on_draw(lamp_draw);
}

fn main() {}
