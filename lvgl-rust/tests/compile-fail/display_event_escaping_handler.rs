//! The screen of a display event borrows the handler's shared access: it
//! cannot escape the handler.

use lvgl_rust::{DisplayEvent, Obj};

fn escape(event: &DisplayEvent<'_>) -> &'static Obj {
    event.screen().unwrap()
}

fn main() {
    let _ = escape;
}
