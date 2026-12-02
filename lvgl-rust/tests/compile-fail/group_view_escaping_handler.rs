//! The group views an event gives borrow the handler's shared access: they
//! cannot escape the handler.

use lvgl_rust::{Event, GroupView};

fn escape(event: &Event<'_>) -> GroupView<'static> {
    event.lv().default_group().unwrap()
}

fn main() {
    let _ = escape;
}
