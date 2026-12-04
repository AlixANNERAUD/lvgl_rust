//! The draw function of a class receives the objects of that class: a
//! function written for another class, whose objects have another state,
//! is refused.

use lvgl_rust::{ClassOptions, DrawEvent, Obj, custom_class};

struct Level(u8);

fn gauge_draw(event: &DrawEvent<'_, Gauge>) {
    let _ = event.state().0;
}

custom_class! {
    struct Gauge: Obj { state: Level } = ClassOptions::new(c"gauge").on_draw(gauge_draw);
}

custom_class! {
    struct Lamp: Obj = ClassOptions::new(c"lamp").on_draw(gauge_draw);
}

fn main() {}
