//! The screen of the tutorial "Your first LVGL application in Rust"
//! (`documentation/tutorials/first-application.md`) drawn on an
//! embedded-graphics target with `DrawTargetFlush`. The target is a
//! `SimulatorDisplay<Rgb565>`, which a panel crate such as `mipidsi` replaces
//! on a board. The program clicks the button three times, checks a few pixels
//! of the target, and saves the target as a PNG file when it gets a path:
//!
//! ```sh
//! mise run example
//! DEP_LV_CONFIG_PATH="$PWD/lvgl-rust/conf" cargo run -p lvgl-rust \
//!     --features embedded-graphics --example embedded_graphics -- screen.png
//! ```
//!
//! Run both commands from the root of the repository: the build script reads
//! a relative `DEP_LV_CONFIG_PATH` from the directory of `lvgl-rust-sys`.
//!
//! It needs the feature `embedded-graphics` and the configuration with
//! OBJ_ID (`lvgl-rust/conf`). The simulator has no SDL here, so the program
//! needs no window: see `documentation/how-to-guides/draw-on-embedded-graphics-displays.md`
//! for the window.

// The program keeps handles: views-only builds (`LVGL_RUST_HANDLE_SLOTS=0`)
// have none.
#[cfg(lvgl_rust_views_only)]
fn main() {
    eprintln!("the example needs handles (LVGL_RUST_HANDLE_SLOTS > 0)");
}

#[cfg(not(lvgl_rust_views_only))]
fn main() -> Result<(), lvgl_rust::Error> {
    simulator::main()
}

#[cfg(not(lvgl_rust_views_only))]
mod simulator {
    use embedded_graphics_simulator::{OutputSettingsBuilder, SimulatorDisplay};
    use lvgl_rust::embedded_graphics_core::{
        geometry::{Point, Size},
        pixelcolor::{Rgb565, Rgb888},
    };
    use lvgl_rust::{
        Display, DisplayCell, DrawBuf, DrawBuffers, DrawTargetFlush, Error, Handle, Indev,
        IndevCell, IndevData, IndevKind, Lvgl, LvglAccess, Read, RenderMode, WidgetExt,
        enums::{Align, EventCode, Palette},
        tick_inc,
        widgets::{Button, Label},
    };
    use std::sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed},
    };

    /// The LVGL lock: every LVGL call happens while its guard is alive.
    static LVGL: Mutex<()> = Mutex::new(());

    /// Proof that the program holds the LVGL lock.
    struct Guard(#[allow(dead_code)] MutexGuard<'static, ()>);

    // SAFETY: a guard of the mutex that serializes every LVGL call of the
    // program.
    unsafe impl LvglAccess for Guard {}

    const WIDTH: u32 = 320;
    const HEIGHT: u32 = 240;
    /// `lv_conf.h` renders in RGB565: 2 bytes per pixel.
    const BYTES_PER_PIXEL: usize = 2;

    /// The driver of the display: the adapter over the simulator's target.
    type Panel = DrawTargetFlush<SimulatorDisplay<Rgb565>>;

    /// Where the driver lives while the display exists.
    static PANEL: DisplayCell<Panel> = DisplayCell::new();
    /// LVGL renders into this buffer: 24 rows of the screen at a time.
    static DRAW_BUFFER: DrawBuf<{ WIDTH as usize * BYTES_PER_PIXEL * 24 }> = DrawBuf::new();

    /// The position and state of a pretend mouse, moved by `click`.
    static POINTER_X: AtomicI32 = AtomicI32::new(0);
    static POINTER_Y: AtomicI32 = AtomicI32::new(0);
    static POINTER_DOWN: AtomicBool = AtomicBool::new(false);

    /// The input driver: reports the pretend mouse to LVGL.
    struct Pointer;

    impl Read for Pointer {
        fn read(&mut self, data: &mut IndevData<'_>) {
            data.set_point(POINTER_X.load(Relaxed), POINTER_Y.load(Relaxed));
            data.set_pressed(POINTER_DOWN.load(Relaxed));
        }
    }

    /// Where the input driver lives while the input device exists.
    static POINTER: IndevCell<Pointer> = IndevCell::new();

    /// The number of clicks so far.
    static CLICKS: AtomicU32 = AtomicU32::new(0);

    /// Counts a click and shows the new count in `label`. The button's
    /// handler posts it: it runs once the handler has returned, with
    /// exclusive access to LVGL.
    fn count_click(lv: &mut Lvgl, label: Handle<Label>) {
        let clicks = CLICKS.fetch_add(1, Relaxed) + 1;
        if let Ok(label) = label.get(lv) {
            label.set_text_u32(clicks);
        }
    }

    /// Builds the screen of the tutorial: a label showing the count, and a
    /// button below it.
    fn build(lv: &mut Lvgl) -> Result<(), Error> {
        let (count, button) = {
            let mut screen = lv.screen_active_mut().expect("the display has a screen");
            let count = Label::create(&mut screen)?;
            count.set_text_u32(0);
            let count = count.handle()?;
            let button = Button::create(&mut screen)?.handle()?;
            (count, button)
        };
        count.get_mut(lv)?.align(Align::TOP_MID, 0, 40);

        let mut button = button.get_mut(lv)?;
        button.set_size(120, 50);
        button.center();
        Label::create(&mut button)?.set_text_str("Click me")?;
        button
            .view()
            .on_with(EventCode::CLICKED, count, |event, count| {
                let _ = event.lv().post(count_click, count);
            })?;
        Ok(())
    }

    /// Lets `ms` milliseconds pass: LVGL reads the pointer, runs the
    /// handlers and the posted functions, and redraws what changed.
    fn frame(ms: u32) {
        let mut guard = Guard(LVGL.lock().unwrap());
        let mut lv = Lvgl::enter(&mut guard).unwrap();
        tick_inc(ms);
        lv.timer_handler();
    }

    /// The pixels of a box around the label, in the target. The box is
    /// larger than the text of any count the program shows.
    fn label_box() -> Vec<Rgb565> {
        let mut guard = Guard(LVGL.lock().unwrap());
        let mut lv = Lvgl::enter(&mut guard).unwrap();
        let driver = PANEL
            .driver_mut(&mut lv)
            .expect("the display owns the cell");
        let target = driver.target();
        (WIDTH as i32 / 2 - 12..WIDTH as i32 / 2 + 12)
            .flat_map(|x| (36..64).map(move |y| Point::new(x, y)))
            .map(|point| target.get_pixel(point))
            .collect()
    }

    /// Presses and releases the pretend mouse at (`x`, `y`).
    fn click(x: i32, y: i32) {
        POINTER_X.store(x, Relaxed);
        POINTER_Y.store(y, Relaxed);
        POINTER_DOWN.store(true, Relaxed);
        frame(40);
        POINTER_DOWN.store(false, Relaxed);
        frame(40);
    }

    pub fn main() -> Result<(), Error> {
        {
            let mut guard = Guard(LVGL.lock().unwrap());
            let mut lv = lvgl_rust::init(&mut guard)?;
            // The target is the whole panel: its size is the resolution.
            // `create` refuses a target whose color the display cannot
            // render in (`Error::InvalidArg`).
            let target = SimulatorDisplay::<Rgb565>::new(Size::new(WIDTH, HEIGHT));
            // Dropping a `Display` or an `Indev` keeps the device.
            let _display = Display::create(
                &mut lv,
                &PANEL,
                DrawTargetFlush::new(target),
                WIDTH,
                HEIGHT,
                DrawBuffers::single(&DRAW_BUFFER),
                RenderMode::Partial,
            )?;
            let _pointer = Indev::create(&mut lv, &POINTER, Pointer, IndevKind::Pointer)?;
            build(&mut lv)?;
        }

        // Draw the screen once, click the button three times, and let LVGL
        // draw the new count.
        frame(40);
        let label_before = label_box();
        for _ in 0..3 {
            click(WIDTH as i32 / 2, HEIGHT as i32 / 2);
        }
        for _ in 0..5 {
            frame(40);
        }

        let label_after = label_box();

        let mut guard = Guard(LVGL.lock().unwrap());
        let mut lv = Lvgl::enter(&mut guard)?;
        // The default theme fills a button with the main color of the blue
        // palette (`lv_theme_default_init(..., LV_PALETTE_BLUE, ...)` in
        // `lv_display.c`). The target is `Rgb565`: the renderer keeps the high
        // 5, 6 and 5 bits of the 8-bit channels, which is what the conversion
        // from `Rgb888` does. The value is 0x2196F3, which is
        // `Rgb565(4, 37, 30)`.
        let blue = lv.palette_main(Palette::BLUE)?;
        let button_color: Rgb565 = Rgb888::new(blue.red, blue.green, blue.blue).into();
        let driver = PANEL
            .driver_mut(&mut lv)
            .expect("the display owns the cell");
        let error = driver.take_error().map(|_| ());
        let failed = driver.failed_flushes();
        let target = driver.target();
        // Inside the button, left of its text, and the screen's corner.
        let button_pixel = target.get_pixel(Point::new(WIDTH as i32 / 2 - 50, HEIGHT as i32 / 2));
        let background_pixel = target.get_pixel(Point::new(4, HEIGHT as i32 - 4));
        // The text of the label is the pixels of its box that are not the
        // background.
        let label_pixels = label_after
            .iter()
            .filter(|&&pixel| pixel != background_pixel)
            .count();
        println!(
            "{} clicks, {} failed flushes, button pixel {:?}, background pixel {:?}, {} label pixels",
            CLICKS.load(Relaxed),
            failed,
            button_pixel,
            background_pixel,
            label_pixels
        );
        assert_eq!(CLICKS.load(Relaxed), 3, "three clicks");
        assert!(error.is_none() && failed == 0, "no flush failed");
        assert_eq!(button_pixel, button_color, "the button has its theme color");
        assert_ne!(button_pixel, background_pixel, "the button is drawn");
        assert!(label_pixels > 0, "the label is not blank");
        assert_ne!(
            label_before, label_after,
            "the label changed with the clicks"
        );

        // The path of the PNG file, if the program got one.
        if let Some(path) = std::env::args_os().nth(1) {
            let settings = OutputSettingsBuilder::new().scale(2).build();
            let image = target.to_rgb_output_image(&settings);
            image.save_png(&path).expect("the PNG file is written");
            println!("saved {}", path.to_string_lossy());
        }
        Ok(())
    }
}
