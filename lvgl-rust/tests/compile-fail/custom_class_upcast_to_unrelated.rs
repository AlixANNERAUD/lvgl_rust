//! A custom class is its base classes and itself, nothing else.

use lvgl_rust::{ClassOptions, Handle, Obj, custom_class, widgets::Label};

custom_class! {
    struct Battery: Obj = ClassOptions::new(c"battery");
}

fn label(handle: Handle<Battery>) -> Handle<Label> {
    handle.upcast::<Label>()
}

fn main() {
    let _ = label;
}
