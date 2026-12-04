//! The object of a class event borrows the handler's shared access: a
//! function cannot keep it past the call.

use lvgl_rust::{ClassEvent, ClassOptions, Obj, custom_class};
use std::cell::Cell;

thread_local! {
    static KEPT: Cell<Option<&'static Gauge>> = const { Cell::new(None) };
}

fn gauge_event(event: &ClassEvent<'_, Gauge>) {
    KEPT.set(Some(event.object()));
}

custom_class! {
    struct Gauge: Obj = ClassOptions::new(c"gauge").on_event(gauge_event);
}

fn main() {}
