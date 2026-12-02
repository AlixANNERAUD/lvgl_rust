//! Deleting a device takes `&mut Lvgl`: the iterator over the devices
//! cannot be used afterwards.

use lvgl_rust::{Indev, IndevCell, IndevData, IndevKind, Lvgl, LvglAccess, Read};

struct Guard;
// SAFETY: never run; the case only has to compile or not.
unsafe impl LvglAccess for Guard {}

struct Keys;

impl Read for Keys {
    fn read(&mut self, _: &mut IndevData<'_>) {}
}

static KEYS: IndevCell<Keys> = IndevCell::new();

fn main() {
    let mut guard = Guard;
    let mut lv = Lvgl::enter(&mut guard).unwrap();
    let indev = Indev::create(&mut lv, &KEYS, Keys, IndevKind::Keypad).unwrap();
    let mut devices = lv.input_devices();
    indev.delete(&mut lv);
    let _ = devices.next();
}
