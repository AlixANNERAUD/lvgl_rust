//! Firmware for the size gate (`mise run size-gate`): uses the core API so
//! that the linked image contains what an application pays for. Built for
//! `thumbv6m-none-eabi` and `riscv32imc-unknown-none-elf`; on other targets
//! it is an empty program.

#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(target_os = "none")]
mod firmware {
    use lvgl_rust::{Lvgl, LvglAccess, Obj, ScreenAnim, init, tick_inc};

    struct Guard;

    // SAFETY: single-threaded firmware, one guard.
    unsafe impl LvglAccess for Guard {}

    /// A bump allocator over a static block, for `growable-registry`
    /// (chunks are never freed). Single-threaded firmware: plain cells.
    #[cfg(feature = "growable-registry")]
    mod allocator {
        use core::alloc::{GlobalAlloc, Layout};
        use core::cell::{Cell, UnsafeCell};

        struct Bump {
            block: UnsafeCell<[u8; 4096]>,
            used: Cell<usize>,
        }

        // SAFETY: single-threaded firmware.
        unsafe impl Sync for Bump {}

        unsafe impl GlobalAlloc for Bump {
            unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
                // Wrapping arithmetic: no panic path in the firmware.
                let base = self.block.get().cast::<u8>();
                let mask = layout.align().wrapping_sub(1);
                let start = ((base as usize)
                    .wrapping_add(self.used.get())
                    .wrapping_add(mask)
                    & !mask)
                    .wrapping_sub(base as usize);
                let end = start.wrapping_add(layout.size());
                if end > 4096 || end < start {
                    return core::ptr::null_mut();
                }
                self.used.set(end);
                // SAFETY: within the block.
                unsafe { base.add(start) }
            }

            unsafe fn dealloc(&self, _: *mut u8, _: Layout) {}
        }

        #[global_allocator]
        static ALLOCATOR: Bump = Bump {
            block: UnsafeCell::new([0; 4096]),
            used: Cell::new(0),
        };
    }

    /// The critical section of `deferred-delete`: this firmware has one
    /// thread and no interrupt handlers, so there is nothing to exclude.
    #[cfg(feature = "deferred-delete")]
    mod critical {
        struct Single;
        critical_section::set_impl!(Single);

        // SAFETY: single-threaded firmware without interrupt handlers.
        unsafe impl critical_section::Impl for Single {
            unsafe fn acquire() {}
            unsafe fn release(_: ()) {}
        }

        /// A host class with a link, never instantiated: the firmware
        /// links the request and forget paths an owner's `Drop` and a
        /// class destructor use, without running them.
        static HOST: lvgl_rust::DeferredClass =
            // SAFETY: never given an object (see `link_paths`).
            unsafe { lvgl_rust::DeferredClass::new(64) };

        pub(super) fn link_paths() {
            if core::hint::black_box(false) {
                let obj = core::hint::black_box(core::ptr::NonNull::dangling());
                // SAFETY: unreachable at run time (`black_box(false)`).
                unsafe {
                    HOST.request_delete(obj);
                    HOST.forget(obj);
                }
            }
        }
    }

    /// A display, for the features `display` and `embedded-graphics`: the
    /// size gate then links the display code and the driver. The cell and
    /// the draw buffer are the firmware's own statics, outside the crate's
    /// measured symbols.
    #[cfg(any(feature = "display", feature = "embedded-graphics"))]
    mod panel {
        use lvgl_rust::{Display, DisplayCell, DrawBuf, DrawBuffers, Error, Lvgl, RenderMode};

        /// Eight rows of 64 pixels at 2 bytes a pixel (RGB565).
        static BUFFER: DrawBuf<{ 64 * 8 * 2 }> = DrawBuf::new();

        /// The driver of the `display` baseline: sends nothing.
        #[cfg(not(feature = "embedded-graphics"))]
        pub struct Silent;

        #[cfg(not(feature = "embedded-graphics"))]
        impl lvgl_rust::Flush for Silent {
            fn flush(&mut self, _: lvgl_rust::FlushRequest<'_>) {}
        }

        /// A target that discards its pixels. It reads each color, as a
        /// panel driver does, so that the walk of the adapter stays linked.
        #[cfg(feature = "embedded-graphics")]
        pub struct Null;

        #[cfg(feature = "embedded-graphics")]
        mod null {
            use super::Null;
            use core::{convert::Infallible, hint::black_box};
            use lvgl_rust::embedded_graphics_core::{
                Pixel,
                draw_target::DrawTarget,
                geometry::{OriginDimensions, Size},
                pixelcolor::Rgb565,
                prelude::IntoStorage,
                primitives::Rectangle,
            };

            impl OriginDimensions for Null {
                fn size(&self) -> Size {
                    Size::new(64, 32)
                }
            }

            impl DrawTarget for Null {
                type Color = Rgb565;
                type Error = Infallible;

                fn draw_iter<I: IntoIterator<Item = Pixel<Rgb565>>>(
                    &mut self,
                    pixels: I,
                ) -> Result<(), Infallible> {
                    for Pixel(_, color) in pixels {
                        black_box(color.into_storage());
                    }
                    Ok(())
                }

                fn fill_contiguous<I: IntoIterator<Item = Rgb565>>(
                    &mut self,
                    _: &Rectangle,
                    colors: I,
                ) -> Result<(), Infallible> {
                    for color in colors {
                        black_box(color.into_storage());
                    }
                    Ok(())
                }
            }
        }

        #[cfg(feature = "embedded-graphics")]
        static CELL: DisplayCell<lvgl_rust::DrawTargetFlush<Null>> = DisplayCell::new();
        #[cfg(not(feature = "embedded-graphics"))]
        static CELL: DisplayCell<Silent> = DisplayCell::new();

        /// Creates the display: 64 × 32 pixels, partial rendering. Dropping
        /// the handle keeps the device.
        pub(super) fn create(lv: &mut Lvgl) -> Result<(), Error> {
            #[cfg(feature = "embedded-graphics")]
            let driver = lvgl_rust::DrawTargetFlush::new(Null);
            #[cfg(not(feature = "embedded-graphics"))]
            let driver = Silent;
            Display::create(
                lv,
                &CELL,
                driver,
                64,
                32,
                DrawBuffers::single(&BUFFER),
                RenderMode::Partial,
            )
            .map(drop)
        }
    }

    #[panic_handler]
    fn panic(_: &core::panic::PanicInfo) -> ! {
        loop {}
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn _start() -> ! {
        let mut guard = Guard;
        let _ = run(&mut guard);
        #[cfg(feature = "deferred-delete")]
        critical::link_paths();
        // What reading the counters costs (the static stays linked even
        // where nothing below counts).
        #[cfg(feature = "debug-counters")]
        core::hint::black_box(lvgl_rust::DebugCounters::read());
        loop {
            tick_inc(1);
            if let Ok(mut lv) = Lvgl::enter(&mut guard) {
                lv.timer_handler();
            }
        }
    }

    #[cfg(not(lvgl_rust_views_only))]
    fn run(guard: &mut Guard) -> Result<(), lvgl_rust::Error> {
        use lvgl_rust::WidgetExt;
        let mut lv = init(guard)?;
        #[cfg(any(feature = "display", feature = "embedded-graphics"))]
        panel::create(&mut lv)?;
        let screen = lv.create_screen()?;
        let panel = Obj::create(&mut screen.get_mut(&mut lv)?)?.handle()?;
        let child = Obj::create(&mut panel.get_mut(&mut lv)?)?.handle()?;
        panel.get(&lv)?.clean_later()?;
        let owned = Obj::create_owned(&mut screen.get_mut(&mut lv)?)?;
        lv.load_screen(screen.handle(), ScreenAnim::NONE)?;
        child.get_mut(&mut lv)?.delete()?;
        drop(owned);
        lv.timer_handler();
        core::mem::forget(screen);
        Ok(())
    }

    #[cfg(lvgl_rust_views_only)]
    fn run(guard: &mut Guard) -> Result<(), lvgl_rust::Error> {
        let mut lv = init(guard)?;
        #[cfg(any(feature = "display", feature = "embedded-graphics"))]
        panel::create(&mut lv)?;
        // A panel in a new screen and one in the active screen, created
        // through the screen's `ObjMut`, which then cleans and loads it.
        Obj::create(&mut lv.create_screen()?)?;
        let mut screen = lv.screen_active_mut().ok_or(lvgl_rust::Error::Dead)?;
        Obj::create(&mut screen)?;
        screen.clean()?;
        screen.load_screen(ScreenAnim::NONE)?;
        lv.timer_handler();
        Ok(())
    }
}

// Host builds (`mise run clippy-safe`) compile an empty program. The
// dependency stays in the manifest, since the build script needs the metadata
// of `lvgl-rust` and the firmware uses the crate. This line marks it as used
// so that Cargo's `unused_dependencies` lint does not warn on the host.
#[cfg(not(target_os = "none"))]
use lvgl_rust as _;

#[cfg(not(target_os = "none"))]
fn main() {}
