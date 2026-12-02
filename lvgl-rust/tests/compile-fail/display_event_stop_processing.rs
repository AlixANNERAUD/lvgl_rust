//! A display event cannot be stopped: at `DELETE`, a handler that stopped
//! the others would skip the one that drops a boxed closure.

use lvgl_rust::DisplayEvent;

fn handler(event: &DisplayEvent<'_>) {
    event.stop_processing();
}

fn main() {
    let _ = handler;
}
