//! The event function of a custom class is a function pointer: a closure
//! that captures a value cannot be one, so the class keeps no state outside
//! its objects.

use lvgl_rust::{ClassEvent, ClassOptions, Obj, custom_class};

const fn options(level: u8) -> ClassOptions<Lamp> {
    ClassOptions::new(c"lamp").on_event(move |_: &ClassEvent<'_, Lamp>| {
        let _ = level;
    })
}

custom_class! {
    struct Lamp: Obj = options(3);
}

fn main() {}
