//! The state of a custom class is `Send`: a later session can run on
//! another thread and use or drop it there.

use lvgl_rust::{ClassOptions, Obj, custom_class};
use std::rc::Rc;

custom_class! {
    struct Shared: Obj { state: Rc<u8> } = ClassOptions::new(c"shared");
}

fn main() {}
