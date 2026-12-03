//! The state of a custom class is `'static`: a borrowing state type has
//! no lifetime to borrow for.

use lvgl_rust::{ClassOptions, Obj, custom_class};

custom_class! {
    struct Caption: Obj { state: &'a str } = ClassOptions::new(c"caption");
}

fn main() {}
