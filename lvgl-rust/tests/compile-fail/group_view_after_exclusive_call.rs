//! Adding an object to a group takes `&mut Lvgl`: it can move the focus
//! and run handlers. A view of the group cannot be used across it.

use lvgl_rust::{Lvgl, LvglAccess};

struct Guard;
// SAFETY: never run; the case only has to compile or not.
unsafe impl LvglAccess for Guard {}

fn main() {
    let mut guard = Guard;
    let mut lv = Lvgl::enter(&mut guard).unwrap();
    let group = lv.create_group().unwrap();
    let object = lv.create_screen().unwrap();
    let view = group.handle().get(&lv).unwrap();
    group.handle().add_obj(&mut lv, object.handle()).unwrap();
    let _ = view.obj_count();
}
