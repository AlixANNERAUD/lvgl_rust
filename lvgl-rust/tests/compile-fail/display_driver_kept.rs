//! The reference that `DisplayCell::driver_mut` gives borrows the exclusive
//! access: an LVGL call (here `timer_handler`, which may flush) cannot run
//! while the application keeps the driver.

use lvgl_rust::{DisplayCell, Flush, FlushRequest, Lvgl};

struct Panel(u32);

impl Flush for Panel {
    fn flush(&mut self, _: FlushRequest<'_>) {}
}

static CELL: DisplayCell<Panel> = DisplayCell::new();

fn run(lv: &mut Lvgl) {
    let driver = CELL.driver_mut(lv);
    lv.timer_handler();
    let _ = driver;
}

fn main() {
    let _ = run;
}
