//! The event function of a custom class is a handler of each object of the
//! class: it has shared access only, so no exclusive call (here
//! `timer_handler`, which may delete objects) is possible from it.

use lvgl_rust::{ClassEvent, ClassOptions, Obj, custom_class};

fn lamp_event(event: &ClassEvent<'_, Lamp>) {
    event.lv().timer_handler();
}

custom_class! {
    struct Lamp: Obj = ClassOptions::new(c"lamp").on_event(lamp_event);
}

fn main() {}
