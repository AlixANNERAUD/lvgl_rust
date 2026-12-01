//! Group views are `!Send`: another thread could use them without the lock.

use lvgl_rust::{Lvgl, LvglAccess};

struct Guard;
// SAFETY: never run; the case only has to compile or not.
unsafe impl LvglAccess for Guard {}

fn main() {
    let mut guard = Guard;
    let lv = Lvgl::enter(&mut guard).unwrap();
    let group = lv.default_group().unwrap();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let _ = group.obj_count();
        });
    });
}
