//! A view gives shared access to the state only: `state_mut` needs the
//! object's `ObjMut`.

use lvgl_rust::{ClassOptions, Obj, custom_class};

struct Level(u8);

custom_class! {
    struct Battery: Obj { state: Level } = ClassOptions::new(c"battery");
}

fn charge(battery: &Battery) {
    battery.state_mut().0 = 100;
}

fn main() {
    let _ = charge;
}
