//! Session lifecycle, in its own process because `deinit` is terminal.

use lvgl_rust::{
    ClassOptions, Display, DisplayCell, DisplayEvent, DisplayEventCode, DrawBuf, DrawBuffers,
    Error, Flush, FlushRequest, Lvgl, LvglAccess, Obj, RenderMode, custom_class, init, sys,
    tick_inc,
};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

struct Guard;

// SAFETY: this test is single-threaded and holds no other guard.
unsafe impl LvglAccess for Guard {}

#[test]
fn init_enter_deinit() {
    let mut guard = Guard;
    assert_eq!(Lvgl::enter(&mut guard).err(), Some(Error::NotInitialized));

    let mut lv = init(&mut guard).unwrap();
    // The crate's tick source feeds LVGL's clock.
    // SAFETY: session held.
    let start = unsafe { sys::lv_tick_get() };
    tick_inc(25);
    assert!(unsafe { sys::lv_tick_get() }.wrapping_sub(start) >= 25);

    // SAFETY: session held.
    unsafe { sys::lv_display_create(32, 32) };
    let mut screen = lv.screen_active_mut().unwrap();
    let object = Obj::create(&mut screen).unwrap();
    #[cfg(not(lvgl_rust_views_only))]
    let handle = {
        use lvgl_rust::WidgetExt;
        let handle = object.handle().unwrap();
        let mut buf = [0u8; 8];
        // SAFETY: live object, buffer of 8 bytes.
        let text = unsafe {
            let p = sys::lv_obj_stringify_id(object.as_ptr(), buf.as_mut_ptr().cast(), 8);
            core::ffi::CStr::from_ptr(p)
        };
        assert!(text.to_bytes().starts_with(b"#"));
        handle
    };
    let _ = object;
    // `lv_deinit` deletes the objects of a custom class with state: their
    // states are dropped there.
    Meter::create(&mut lv.screen_active_mut().unwrap(), Level).unwrap();
    // A state that is not zero-sized sits at an offset in the instance:
    // `deinit` reads it there.
    let mut screen = lv.screen_active_mut().unwrap();
    let counter = Counter::create(&mut screen, Stamp(0xCAFE)).unwrap();
    assert_eq!(counter.state().0, 0xCAFE);
    #[cfg(not(lvgl_rust_views_only))]
    let owned = lv.create_screen().unwrap();
    // Owned sources retired during `deinit` (after its last drain) are
    // freed at once, while LVGL's heap still exists.
    #[cfg(feature = "heap")]
    {
        use lvgl_rust::{ImageBuffer, PixelFormat, widgets::Image};
        let raw = Image::create(&mut lv.screen_active_mut().unwrap())
            .unwrap()
            .as_ptr();
        // Heap blocks in use around the handler retiring the source.
        // SAFETY: session held, live object; the callbacks need no data.
        unsafe { sys::lv_obj_add_event_cb(raw, Some(count_before), DELETE, core::ptr::null_mut()) };
        let mut image = lv
            .edit(|lv| screen_of(lv).child(-1)?.downcast::<Image>())
            .unwrap();
        let dot = ImageBuffer::new(PixelFormat::Argb8888, 1, 1, 0, [0xff; 4]).unwrap();
        image.set_src_owned(dot).unwrap();
        // SAFETY: as above.
        unsafe { sys::lv_obj_add_event_cb(raw, Some(count_after), DELETE, core::ptr::null_mut()) };
    }

    // `lv_deinit` deletes the displays: their `DELETE` handlers run inside
    // `deinit`, and a boxed closure is dropped there. Its block stays
    // allocated: the test below checks that a later event can read it.
    let display = Display::create(
        &mut lv,
        &DISPLAY_CELL,
        Panel,
        32,
        32,
        DrawBuffers::single(&DISPLAY_BUFFER),
        RenderMode::Partial,
    )
    .unwrap();
    let _ = display
        .on(&mut lv, DisplayEventCode::DELETE, count_display_delete)
        .unwrap();
    #[cfg(feature = "heap")]
    {
        let probe = Probe;
        let _ = display
            .on_boxed(&mut lv, DisplayEventCode::DELETE, move |event| {
                let _ = &probe;
                count_display_delete(event);
            })
            .unwrap();
    }
    // A handler added after the boxed one. `lv_display_delete` keeps the
    // descriptors in the display's list until `lv_event_remove_all`, so the
    // boxed handler gets the events that this handler causes. The object is
    // on a screen of the display, so invalidating it sends events to the
    // display: the block of the boxed handler must still be readable.
    #[cfg(all(feature = "heap", not(lvgl_rust_views_only)))]
    {
        display.set_default(&mut lv);
        let mut screen = lv.screen_active_mut().unwrap();
        let target = Obj::create(&mut screen).unwrap();
        let handle = lvgl_rust::WidgetExt::handle(target).unwrap();
        // LVGL invalidates only an object that has an area: compute the
        // layout, which no timer has done yet.
        // SAFETY: session held, live object.
        unsafe { sys::lv_obj_update_layout(target.as_ptr()) };
        let _ = display
            .on_with(
                &mut lv,
                DisplayEventCode::DELETE,
                handle,
                invalidate_at_delete,
            )
            .unwrap();
    }

    // Objects still tracked when LVGL shuts down reach the free observer.
    #[cfg(lvgl_rust_free_observer)]
    lv.set_free_observer(record).unwrap();

    Lvgl::deinit(lv).unwrap();
    assert_eq!(LEVEL_DROPS.load(Relaxed), 1);
    assert_eq!(STAMP_DROPS.load(Relaxed), 1);
    assert_eq!(STAMP_VALUE.load(Relaxed), 0xCAFE);
    let expected = if cfg!(feature = "heap") { 2 } else { 1 };
    assert_eq!(DISPLAY_DELETES.load(Relaxed), expected);
    #[cfg(feature = "heap")]
    assert_eq!(PROBE_DROPS.load(Relaxed), 1);
    #[cfg(all(feature = "heap", not(lvgl_rust_views_only)))]
    assert_eq!(INVALIDATIONS.load(Relaxed), 1);
    #[cfg(lvgl_rust_free_observer)]
    {
        let freed = FREED.lock().unwrap();
        assert!(freed.contains(&handle.into_raw()));
        assert!(freed.contains(&owned.handle().into_raw()));
    }
    // The block was freed during the deletion, not queued (the builtin
    // heap only: LVGL does not monitor the C library's `malloc`).
    #[cfg(feature = "heap")]
    {
        use std::sync::atomic::Ordering::Relaxed;
        let (before, after) = (BEFORE.load(Relaxed), AFTER.load(Relaxed));
        assert!(before != usize::MAX && after != usize::MAX);
        if before != 0 {
            assert_eq!(after, before - 1);
        }
    }
    assert_eq!(init(&mut guard).err(), Some(Error::NotInitialized));
    assert_eq!(Lvgl::enter(&mut guard).err(), Some(Error::NotInitialized));
    // Dropping an `Owned` after deinit only records a request.
    #[cfg(not(lvgl_rust_views_only))]
    {
        drop(owned);
        let _ = handle;
    }
}

/// The state of `Meter`, which counts its drops.
struct Level;

static LEVEL_DROPS: AtomicU32 = AtomicU32::new(0);

impl Drop for Level {
    fn drop(&mut self) {
        LEVEL_DROPS.fetch_add(1, Relaxed);
    }
}

custom_class! {
    /// A class with state.
    struct Meter: Obj { state: Level } = ClassOptions::new(c"meter");
}

/// A state with a value, so that it is not zero-sized: it lies at an offset
/// after the instance of `Obj`. Its drop records the value it reads there.
struct Stamp(u32);

static STAMP_DROPS: AtomicU32 = AtomicU32::new(0);
static STAMP_VALUE: AtomicU32 = AtomicU32::new(0);

impl Drop for Stamp {
    fn drop(&mut self) {
        STAMP_VALUE.store(self.0, Relaxed);
        STAMP_DROPS.fetch_add(1, Relaxed);
    }
}

custom_class! {
    /// A class whose state is not zero-sized.
    struct Counter: Obj { state: Stamp } = ClassOptions::new(c"counter");
}

struct Panel;

impl Flush for Panel {
    fn flush(&mut self, _req: FlushRequest<'_>) {}
}

static DISPLAY_CELL: DisplayCell<Panel> = DisplayCell::new();
static DISPLAY_BUFFER: DrawBuf<1024> = DrawBuf::new();
static DISPLAY_DELETES: AtomicU32 = AtomicU32::new(0);

fn count_display_delete(event: &DisplayEvent<'_>) {
    assert_eq!(event.code(), DisplayEventCode::DELETE);
    assert!(event.screen().is_none());
    DISPLAY_DELETES.fetch_add(1, Relaxed);
}

#[cfg(all(feature = "heap", not(lvgl_rust_views_only)))]
static INVALIDATIONS: AtomicU32 = AtomicU32::new(0);

/// Invalidates an object of the display at `DELETE`: LVGL sends an event to
/// the display from inside the call (`lv_inv_area`, `lv_refr.c:324-328`).
#[cfg(all(feature = "heap", not(lvgl_rust_views_only)))]
fn invalidate_at_delete(event: &DisplayEvent<'_>, handle: lvgl_rust::Handle<Obj>) {
    if let Ok(object) = handle.get(event.lv()) {
        object.invalidate();
        INVALIDATIONS.fetch_add(1, Relaxed);
    }
}

/// A captured value whose drop is counted.
#[cfg(feature = "heap")]
struct Probe;

#[cfg(feature = "heap")]
static PROBE_DROPS: AtomicU32 = AtomicU32::new(0);

#[cfg(feature = "heap")]
impl Drop for Probe {
    fn drop(&mut self) {
        PROBE_DROPS.fetch_add(1, Relaxed);
    }
}

#[cfg(lvgl_rust_free_observer)]
static FREED: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

#[cfg(lvgl_rust_free_observer)]
fn record(freed: lvgl_rust::Freed) {
    FREED.lock().unwrap().push(freed.handle().into_raw());
}

#[cfg(feature = "heap")]
fn screen_of(lv: &Lvgl) -> &Obj {
    lv.screen_active().unwrap()
}

#[cfg(feature = "heap")]
const DELETE: sys::lv_event_code_t = sys::lv_event_code_t_LV_EVENT_DELETE;

#[cfg(feature = "heap")]
static BEFORE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);
#[cfg(feature = "heap")]
static AFTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

/// Blocks in use on LVGL's builtin heap (0 with the C library's `malloc`).
#[cfg(feature = "heap")]
fn used_blocks() -> usize {
    let mut monitor = core::mem::MaybeUninit::<sys::lv_mem_monitor_t>::zeroed();
    // SAFETY: under the session; LVGL fills the whole struct.
    let monitor = unsafe {
        sys::lv_mem_monitor(monitor.as_mut_ptr());
        monitor.assume_init()
    };
    if monitor.total_size == 0 {
        0
    } else {
        monitor.used_cnt
    }
}

#[cfg(feature = "heap")]
unsafe extern "C" fn count_before(_: *mut sys::lv_event_t) {
    BEFORE.store(used_blocks(), std::sync::atomic::Ordering::Relaxed);
}

#[cfg(feature = "heap")]
unsafe extern "C" fn count_after(_: *mut sys::lv_event_t) {
    AFTER.store(used_blocks(), std::sync::atomic::Ordering::Relaxed);
}
