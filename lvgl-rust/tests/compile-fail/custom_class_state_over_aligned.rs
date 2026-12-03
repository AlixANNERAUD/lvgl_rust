//! LVGL's heap aligns objects to a pointer: a state aligned beyond it
//! does not compile.

use lvgl_rust::{ClassOptions, Obj, custom_class};

#[repr(align(64))]
struct Line([u8; 64]);

custom_class! {
    struct Cached: Obj { state: Line } = ClassOptions::new(c"cached");
}

fn main() {}
