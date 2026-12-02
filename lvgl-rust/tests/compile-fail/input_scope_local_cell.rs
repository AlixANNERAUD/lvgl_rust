//! The drain reads a scope's cell after the scope is dropped: the cell
//! must be `'static`, never a local.

use lvgl_rust::{InputScope, InputScopeCell, Lvgl, LvglAccess};

struct Guard;
// SAFETY: never run; the case only has to compile or not.
unsafe impl LvglAccess for Guard {}

fn main() {
    let mut guard = Guard;
    let lv = Lvgl::enter(&mut guard).unwrap();
    let group = lv.create_group().unwrap();
    let cell = InputScopeCell::<2>::new();
    let scope = InputScope::start(&lv, &cell, group.handle(), |_| true);
    drop(scope);
}
