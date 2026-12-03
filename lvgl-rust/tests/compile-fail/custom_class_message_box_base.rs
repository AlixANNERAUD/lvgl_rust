//! A message box is not a `CustomBase`: `lv_msgbox_create` makes its
//! content part, which the two calls of `CustomClass::create` would skip.

use lvgl_rust::{ClassOptions, custom_class, widgets::MsgBox};

custom_class! {
    struct Dialog: MsgBox = ClassOptions::new(c"dialog");
}

fn main() {}
