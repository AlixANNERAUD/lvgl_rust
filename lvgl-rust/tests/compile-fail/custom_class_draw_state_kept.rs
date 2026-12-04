//! The state that a draw function reads is borrowed for the call: the
//! function cannot keep it, since the object may be deleted after the
//! drawing.

use lvgl_rust::{ClassOptions, DrawEvent, Obj, custom_class};
use std::cell::Cell;

struct Level(u8);

thread_local! {
    static KEPT: Cell<Option<&'static Level>> = const { Cell::new(None) };
}

fn gauge_draw(event: &DrawEvent<'_, Gauge>) {
    KEPT.set(Some(event.state()));
}

custom_class! {
    struct Gauge: Obj { state: Level } = ClassOptions::new(c"gauge").on_draw(gauge_draw);
}

fn main() {}
