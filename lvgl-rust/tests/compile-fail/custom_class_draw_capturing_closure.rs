//! A draw function runs in the middle of rendering, with no access to
//! LVGL: it cannot capture a view, nor anything else.

use lvgl_rust::{ClassOptions, DrawEvent, Obj, custom_class};

custom_class! {
    struct Gauge: Obj = ClassOptions::new(c"gauge");
}

fn options(object: &Obj) -> ClassOptions<Gauge> {
    ClassOptions::new(c"gauge").on_draw(move |_: &DrawEvent<'_, Gauge>| {
        let _ = object.as_ptr();
    })
}

fn main() {
    let _ = options;
}
