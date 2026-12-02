//! `Display::on_boxed` keeps its closure until the handler is removed or
//! the display is deleted: the closure cannot borrow a local.

use lvgl_rust::{Display, DisplayEvent, DisplayEventCode, Lvgl};

fn subscribe(display: &Display, lv: &mut Lvgl) {
    let name = String::from("display");
    let _ = display.on_boxed(lv, DisplayEventCode::DELETE, |_: &DisplayEvent<'_>| {
        let _ = name.len();
    });
}

fn main() {
    let _: fn(&Display, &mut Lvgl) = subscribe;
}
