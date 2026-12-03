//! A state is aligned at most to 4096 bytes: a state aligned beyond that
//! does not compile.

use lvgl_rust::{ClassOptions, Obj, custom_class};

#[repr(align(8192))]
struct Page([u8; 8192]);

custom_class! {
    struct Cached: Obj { state: Page } = ClassOptions::new(c"cached");
}

fn main() {}
