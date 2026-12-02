//! Display handlers take a `DisplayEventCode`, which has no constructor
//! from an `EventCode`: a code that LVGL does not send to displays, or that
//! the audit keeps out of the shared tier, cannot be named.

use lvgl_rust::{Display, DisplayEvent, Lvgl, enums::EventCode};

fn subscribe(display: &Display, lv: &mut Lvgl) {
    let _ = display.on(lv, EventCode::REFR_START, |_: &DisplayEvent<'_>| {});
}

fn main() {
    let _ = subscribe;
}
