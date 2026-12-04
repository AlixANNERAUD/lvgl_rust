//! The event function of a class receives the objects of that class: a
//! function written for another class, whose objects have another state,
//! is refused.

use lvgl_rust::{ClassEvent, ClassOptions, Obj, custom_class};

struct Level(u8);

fn gauge_event(event: &ClassEvent<'_, Gauge>) {
    let _ = event.object().state().0;
}

custom_class! {
    struct Gauge: Obj { state: Level } = ClassOptions::new(c"gauge").on_event(gauge_event);
}

custom_class! {
    struct Lamp: Obj = ClassOptions::new(c"lamp").on_event(gauge_event);
}

fn main() {}
