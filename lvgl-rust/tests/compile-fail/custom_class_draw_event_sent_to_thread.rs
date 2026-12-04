//! LVGL draws on the thread that holds the access: a draw event, and so its
//! layer and state, cannot reach another thread.

use lvgl_rust::{ClassOptions, DrawEvent, Obj, custom_class};

fn gauge_draw(event: &DrawEvent<'_, Gauge>) {
    std::thread::scope(|scope| {
        scope.spawn(|| event.code());
    });
}

custom_class! {
    struct Gauge: Obj = ClassOptions::new(c"gauge").on_draw(gauge_draw);
}

fn main() {}
