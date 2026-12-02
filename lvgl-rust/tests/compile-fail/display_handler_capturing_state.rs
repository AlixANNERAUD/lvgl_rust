//! `Display::on` stores no closure state (the handler is the closure's
//! type): a closure capturing a value is refused when `on` is
//! instantiated, and `on_with` named instead.

use lvgl_rust::{Display, DisplayEventCode, Lvgl};

fn subscribe(display: &Display, lv: &mut Lvgl) {
    let count = 3u32;
    let _ = display.on(lv, DisplayEventCode::SCREEN_LOADED, move |_| {
        let _ = count + 1;
    });
}

fn main() {
    // A function pointer makes the compiler generate `subscribe`.
    let _: fn(&Display, &mut Lvgl) = subscribe;
}
