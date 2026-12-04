//! `state` borrows the view of an `ObjMut`, and `state_mut` borrows the
//! `ObjMut` itself: a reference to the state cannot live across a
//! `state_mut` call on the same object.

use lvgl_rust::{ClassOptions, Obj, ObjMut, custom_class};

struct Level(u8);

custom_class! {
    struct Battery: Obj { state: Level } = ClassOptions::new(c"battery");
}

fn charge(battery: &mut ObjMut<'_, Battery>) -> u8 {
    let before = battery.view().state();
    battery.state_mut().0 = 100;
    before.0
}

fn main() {
    let _ = charge;
}
