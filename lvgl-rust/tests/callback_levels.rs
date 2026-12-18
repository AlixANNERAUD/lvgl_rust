//! Application code that LVGL or the crate runs during a call runs inside a
//! callback level, so that `Lvgl::enter` fails there. Raw code can call LVGL
//! with no crate session, at callback depth 0: without the level, the
//! application code could start a session while that raw code holds LVGL.
//!
//! Each test makes raw code run the code (a raw `lv_timer_handler`, a raw
//! `lv_obj_delete` or `Lvgl::assume`) and counts what `Lvgl::enter` answers.
//! The tests run in one process: they share the LVGL instance and a display.

use lvgl_rust::{
    Display, DisplayCell, DrawBuf, DrawBuffers, Error, Flush, FlushRequest, Indev, IndevCell,
    IndevData, IndevKind, Lvgl, LvglAccess, Read, RenderMode, Session, sys, tick_inc,
};
use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicU32, Ordering::Relaxed},
};

static LOCK: Mutex<bool> = Mutex::new(false);

struct Guard(MutexGuard<'static, bool>);

// SAFETY: a guard of the mutex serializing every LVGL call of this process.
unsafe impl LvglAccess for Guard {}

fn guard() -> Guard {
    Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()))
}

/// What the application code meets when it tries to start a session.
struct Intruder;

// SAFETY: test only. The code runs while the test holds the lock and,
// without the levels that this file checks, could then break the exclusion.
unsafe impl LvglAccess for Intruder {}

const WIDTH: u32 = 64;
const HEIGHT: u32 = 32;
static BUFFER: DrawBuf<{ WIDTH as usize * HEIGHT as usize * 4 }> = DrawBuf::new();
#[cfg(feature = "heap")]
static BOXED_BUFFER: DrawBuf<{ WIDTH as usize * HEIGHT as usize * 4 }> = DrawBuf::new();
static CELL: DisplayCell<Panel> = DisplayCell::new();
static READER_CELL: IndevCell<Reader> = IndevCell::new();

static ATTEMPTS: AtomicU32 = AtomicU32::new(0);
static REENTRANT: AtomicU32 = AtomicU32::new(0);
static OTHER: AtomicU32 = AtomicU32::new(0);

/// Tries to start a session and counts the answer.
fn intrude() {
    ATTEMPTS.fetch_add(1, Relaxed);
    match Lvgl::enter(&mut Intruder) {
        Err(Error::Reentrant) => REENTRANT.fetch_add(1, Relaxed),
        _ => OTHER.fetch_add(1, Relaxed),
    };
}

fn reset() {
    ATTEMPTS.store(0, Relaxed);
    REENTRANT.store(0, Relaxed);
    OTHER.store(0, Relaxed);
}

/// Expects `attempts` tries, all refused with `Reentrant`.
fn check(what: &str, attempts: u32) {
    assert_eq!(ATTEMPTS.load(Relaxed), attempts, "{what}: tries");
    assert_eq!(OTHER.load(Relaxed), 0, "{what}: a session started");
    assert_eq!(REENTRANT.load(Relaxed), attempts, "{what}: Reentrant");
    reset();
}

struct Panel;

impl Flush for Panel {
    fn flush(&mut self, req: FlushRequest<'_>) {
        drop(req);
    }
}

/// Initialises LVGL and its display in the first test that runs, and enters
/// LVGL in the others.
fn start(guard: &mut Guard) -> Session<'_> {
    if !*guard.0 {
        *guard.0 = true;
        let mut lv = lvgl_rust::init(guard).unwrap();
        let display = Display::create(
            &mut lv,
            &CELL,
            Panel,
            WIDTH,
            HEIGHT,
            DrawBuffers::single(&BUFFER),
            RenderMode::Partial,
        )
        .unwrap();
        // Dropping a `Display` keeps it: it lives as long as the process.
        let _ = display;
        lv
    } else {
        Lvgl::enter(guard).unwrap()
    }
}

/// An input reader that tries to start a session at every read.
struct Reader;

impl Read for Reader {
    fn read(&mut self, _data: &mut IndevData<'_>) {
        intrude();
    }
}

#[cfg(any(feature = "heap", not(lvgl_rust_views_only)))]
fn last(lv: &Lvgl) -> Option<&lvgl_rust::Obj> {
    lv.screen_active()?.child(-1)
}

#[test]
fn a_reader_cannot_start_a_session() {
    let mut guard = guard();
    let mut lv = start(&mut guard);
    reset();
    let device = Indev::create(&mut lv, &READER_CELL, Reader, IndevKind::Pointer).unwrap();

    // A read made by `timer_handler` of the session holder.
    tick_inc(100);
    lv.timer_handler();
    let reads = ATTEMPTS.load(Relaxed);
    assert!(reads >= 1, "no read ran");
    check("reader, session", reads);

    // A read made by raw code with no crate session: callback depth 0.
    drop(lv);
    tick_inc(100);
    // SAFETY: LVGL is initialised; the test holds the lock and no session.
    unsafe { sys::lv_timer_handler() };
    let reads = ATTEMPTS.load(Relaxed);
    assert!(reads >= 1, "no read ran");
    check("reader, raw code", reads);

    // The level ended with the read.
    let mut lv = Lvgl::enter(&mut guard).expect("the level must end with the read");
    device.delete(&mut lv);
}

#[cfg(all(
    not(lvgl_rust_views_only),
    any(lvgl_rust_free_observer, all(feature = "async", feature = "heap"))
))]
mod handles {
    use super::*;

    #[cfg(lvgl_rust_free_observer)]
    fn observe(_: lvgl_rust::Freed) {
        intrude();
    }

    #[cfg(lvgl_rust_free_observer)]
    #[test]
    fn the_free_observer_cannot_start_a_session() {
        use lvgl_rust::{Obj, WidgetExt};

        let mut guard = guard();
        let mut lv = start(&mut guard);
        reset();
        lv.set_free_observer(observe).unwrap();

        // A deletion made with the session held.
        Obj::create(&mut lv.screen_active_mut().unwrap()).unwrap();
        let object = last(&lv).unwrap();
        let handle = object.handle().unwrap();
        handle.get_mut(&mut lv).unwrap().delete().unwrap();
        check("free observer, session", 1);

        // A deletion made by raw code with no crate session: depth 0.
        Obj::create(&mut lv.screen_active_mut().unwrap()).unwrap();
        let object = last(&lv).unwrap();
        object.handle().unwrap();
        let pointer = object.as_ptr();
        drop(lv);
        // SAFETY: LVGL is initialised; the test holds the lock and no
        // session; a live object.
        unsafe { sys::lv_obj_delete(pointer) };
        check("free observer, raw code", 1);

        let mut lv = Lvgl::enter(&mut guard).expect("the level must end with the observer");
        assert!(lv.take_free_observer().is_some());
    }

    #[cfg(all(feature = "async", feature = "heap"))]
    mod wakers {
        use super::*;
        use lvgl_rust::{Receiver, StaticQueue, enums::EventCode};
        use std::{
            sync::Arc,
            task::{Wake, Waker},
        };

        /// A waker that tries to start a session when it wakes.
        struct Intrusive;

        impl Wake for Intrusive {
            fn wake(self: Arc<Self>) {
                intrude();
            }
        }

        fn capture(e: &lvgl_rust::Event<'_>) -> Option<u32> {
            Some(e.code().bits())
        }

        static QUEUE: StaticQueue<u32, 2> = StaticQueue::new(capture);

        #[test]
        fn a_waker_woken_by_a_deletion_cannot_start_a_session() {
            use lvgl_rust::Obj;

            let mut guard = guard();
            let mut lv = start(&mut guard);
            reset();

            // An owned queue closed by the deletion of its object.
            let waker = Waker::from(Arc::new(Intrusive));
            Obj::create(&mut lv.screen_active_mut().unwrap()).unwrap();
            let object = last(&lv).unwrap();
            let queue = object
                .subscribe_owned::<u32, 2>(EventCode::CLICKED, capture)
                .unwrap();
            queue.register(&lv, &waker);
            let pointer = object.as_ptr();
            drop(lv);
            // SAFETY: as in `the_free_observer_cannot_start_a_session`.
            unsafe { sys::lv_obj_delete(pointer) };
            check("owned queue, raw code", 1);

            // A static queue closed by the deletion of its object.
            let mut lv = Lvgl::enter(&mut guard).expect("the level must end with the wake");
            Obj::create(&mut lv.screen_active_mut().unwrap()).unwrap();
            let object = last(&lv).unwrap();
            object.subscribe(EventCode::CLICKED, &QUEUE).unwrap();
            let receiver = QUEUE.receiver(&lv).unwrap();
            receiver.register(&lv, &waker);
            let pointer = object.as_ptr();
            drop(lv);
            // SAFETY: as above.
            unsafe { sys::lv_obj_delete(pointer) };
            check("static queue, raw code", 1);
            Lvgl::enter(&mut guard).expect("the level must end with the wake");
        }
    }
}

#[cfg(feature = "heap")]
mod closures {
    use super::*;
    use lvgl_rust::{DisplayEventCode, Obj, enums::EventCode};

    /// A closure capture that tries to start a session when it drops.
    struct Probe;

    impl Drop for Probe {
        fn drop(&mut self) {
            intrude();
        }
    }

    #[test]
    fn a_boxed_handler_dropped_by_a_deletion_cannot_start_a_session() {
        let mut guard = guard();
        let mut lv = start(&mut guard);
        reset();

        // An object deleted with the session held.
        Obj::create(&mut lv.screen_active_mut().unwrap()).unwrap();
        let object = last(&lv).unwrap();
        let probe = Probe;
        object
            .on_boxed(EventCode::CLICKED, move |_| {
                let _ = &probe;
            })
            .unwrap();
        let pointer = object.as_ptr();
        // SAFETY: session held, live object.
        unsafe { sys::lv_obj_delete(pointer) };
        check("boxed handler, session", 1);

        // An object deleted by raw code with no crate session: depth 0.
        Obj::create(&mut lv.screen_active_mut().unwrap()).unwrap();
        let object = last(&lv).unwrap();
        let probe = Probe;
        object
            .on_boxed(EventCode::CLICKED, move |_| {
                let _ = &probe;
            })
            .unwrap();
        let pointer = object.as_ptr();
        drop(lv);
        // SAFETY: LVGL is initialised; the test holds the lock and no
        // session; a live object.
        unsafe { sys::lv_obj_delete(pointer) };
        check("boxed handler, raw code", 1);
        Lvgl::enter(&mut guard).expect("the level must end with the drop");
    }

    #[test]
    fn a_boxed_display_handler_cannot_start_a_session() {
        let mut guard = guard();
        let mut lv = start(&mut guard);
        reset();

        // The handler of a display that raw code deletes: `DELETE` drops it.
        let display = Display::create_boxed(
            &mut lv,
            Panel,
            WIDTH,
            HEIGHT,
            DrawBuffers::single(&BOXED_BUFFER),
            RenderMode::Partial,
        )
        .unwrap();
        let probe = Probe;
        let _ = display
            .on_boxed(&mut lv, DisplayEventCode::DELETE, move |_| {
                let _ = &probe;
            })
            .unwrap();
        drop(lv);
        // SAFETY: LVGL is initialised; the test holds the lock and no
        // session. `try_delete` runs `lv_display_delete`, which sends
        // `DELETE`.
        let raw = unsafe { Lvgl::assume() };
        display.try_delete(raw).map_err(|(_, e)| e).unwrap();
        check("boxed display handler, deletion", 1);

        // The handler of a display that stays, removed by the session holder
        // (`Lvgl::assume`: no crate session).
        let mut lv = Lvgl::enter(&mut guard).expect("the level must end with the drop");
        let display = Display::create_boxed(
            &mut lv,
            Panel,
            WIDTH,
            HEIGHT,
            DrawBuffers::single(&BOXED_BUFFER),
            RenderMode::Partial,
        )
        .unwrap();
        let probe = Probe;
        let sub = display
            .on_boxed(&mut lv, DisplayEventCode::DELETE, move |_| {
                let _ = &probe;
            })
            .unwrap();
        drop(lv);
        // SAFETY: as above.
        let raw = unsafe { Lvgl::assume() };
        sub.remove(raw, &display).unwrap();
        check("boxed display handler, removal", 1);
        // SAFETY: as above.
        let raw = unsafe { Lvgl::assume() };
        display.try_delete(raw).map_err(|(_, e)| e).unwrap();
        Lvgl::enter(&mut guard).expect("the level must end with the drop");
    }
}
