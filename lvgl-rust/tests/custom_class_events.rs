//! Event functions of custom classes (`ClassOptions::on_event` and
//! `on_query`): the codes and objects they see, their order against the
//! base class and the handlers, subclasses of custom and raw classes, the
//! depth limit, and classes over `Arc`. No test uses handles: everything
//! also runs in views-only mode.

use lvgl_rust::{
    ClassEvent, ClassOptions, CustomClass, Lvgl, LvglAccess, Obj, QueryEvent, Session, Widget,
    custom_class,
    enums::{EventCode, SafeEventCode},
    sys,
    widgets::Arc,
};
use std::{
    cell::Cell,
    mem::MaybeUninit,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
};

static LOCK: Mutex<bool> = Mutex::new(false);

struct Guard(MutexGuard<'static, bool>);

// SAFETY: a guard of the mutex serializing every test's LVGL calls.
unsafe impl LvglAccess for Guard {}

fn guard() -> Guard {
    Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()))
}

fn session(guard: &mut Guard) -> Session<'_> {
    if !*guard.0 {
        *guard.0 = true;
        let lv = lvgl_rust::init(guard).unwrap();
        // SAFETY: session held.
        unsafe { sys::lv_display_create(240, 160) };
        lv
    } else {
        Lvgl::enter(guard).unwrap()
    }
}

/// The last child of the active screen.
fn last(lv: &Lvgl) -> Option<&Obj> {
    lv.screen_active()?.child(-1)
}

/// Deletes the last child of the active screen.
fn delete_last(lv: &mut Lvgl) {
    lv.edit(last).unwrap().delete().unwrap();
}

/// Sends `KEY` with `key` as its parameter, as an input device does.
fn send_key(object: *mut sys::lv_obj_t, key: u32) -> sys::lv_result_t {
    let mut key = key;
    // SAFETY: session held by the caller, a live object; `KEY` takes a
    // `uint32_t *`.
    unsafe {
        sys::lv_obj_send_event(
            object,
            sys::lv_event_code_t_LV_EVENT_KEY,
            (&raw mut key).cast(),
        )
    }
}

/// A counter of calls that also records the order of calls between the
/// counters of one test.
static STEP: AtomicU32 = AtomicU32::new(0);

fn step() -> u32 {
    STEP.fetch_add(1, Relaxed) + 1
}

mod shared_codes {
    use super::*;

    /// The state of a `Lamp`.
    pub struct Level(pub Cell<u8>);

    static CALLS: AtomicU32 = AtomicU32::new(0);
    static CLASS_STEP: AtomicU32 = AtomicU32::new(0);
    static OBJECT: AtomicUsize = AtomicUsize::new(0);
    static TARGET: AtomicUsize = AtomicUsize::new(0);
    static LEVEL: AtomicU32 = AtomicU32::new(0);
    static HANDLER_STEP: AtomicU32 = AtomicU32::new(0);

    fn lamp_event(e: &ClassEvent<'_, Lamp>) {
        if !matches!(e.code(), EventCode::REFRESH | EventCode::CANCEL) {
            return;
        }
        CALLS.fetch_add(1, Relaxed);
        CLASS_STEP.store(step(), Relaxed);
        OBJECT.store(e.object().as_ptr().addr(), Relaxed);
        TARGET.store(e.target().map_or(0, |t| t.as_ptr().addr()), Relaxed);
        LEVEL.store(e.object().state().0.get().into(), Relaxed);
        // The state is shared: change it through its `Cell`.
        e.object().state().0.set(9);
    }

    custom_class! {
        /// A class with state and an event function.
        struct Lamp: Obj { state: Level } = ClassOptions::new(c"lamp").on_event(lamp_event);
    }

    #[test]
    fn the_function_runs_with_its_object_and_state_before_the_handlers() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let lamp = {
            let mut screen = lv.screen_active_mut().unwrap();
            Lamp::create(&mut screen, Level(Cell::new(7)))
                .unwrap()
                .as_ptr()
        };
        let object = last(&lv).unwrap();
        object
            .on(EventCode::REFRESH, |_| {
                HANDLER_STEP.store(step(), Relaxed);
            })
            .unwrap();
        let calls = CALLS.load(Relaxed);
        object.send_event(SafeEventCode::REFRESH).unwrap();
        assert_eq!(CALLS.load(Relaxed), calls + 1);
        assert_eq!(OBJECT.load(Relaxed), lamp.addr());
        assert_eq!(TARGET.load(Relaxed), lamp.addr());
        assert_eq!(LEVEL.load(Relaxed), 7);
        let lamp_view = object.downcast::<Lamp>().unwrap();
        assert_eq!(lamp_view.state().0.get(), 9);
        // The class function runs before the handlers of the object
        // (`lv_obj_event.c:367-370`).
        assert!(CLASS_STEP.load(Relaxed) < HANDLER_STEP.load(Relaxed));
        delete_last(&mut lv);
    }

    #[test]
    fn the_function_runs_for_an_event_that_bubbles_from_a_child() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let (lamp, child) = {
            let mut screen = lv.screen_active_mut().unwrap();
            let lamp = Lamp::create(&mut screen, Level(Cell::new(3)))
                .unwrap()
                .as_ptr();
            // SAFETY: session held, a live parent.
            let child = unsafe { sys::lv_obj_create(lamp) };
            (lamp, child)
        };
        // SAFETY: session held, a live object.
        unsafe { sys::lv_obj_add_flag(child, sys::lv_obj_flag_t_LV_OBJ_FLAG_EVENT_BUBBLE) };
        let calls = CALLS.load(Relaxed);
        let child = last(&lv).unwrap().child(0).unwrap();
        // `CANCEL` bubbles (`REFRESH` does not, `lv_obj_event.c:419-441`).
        child.send_event(SafeEventCode::CANCEL).unwrap();
        // The function of the parent sees the parent as its object and the
        // child as the target.
        assert_eq!(CALLS.load(Relaxed), calls + 1);
        assert_eq!(OBJECT.load(Relaxed), lamp.addr());
        assert_eq!(TARGET.load(Relaxed), child.as_ptr().addr());
        delete_last(&mut lv);
    }
}

mod excluded_codes {
    use super::*;

    /// The codes below 64 that the function saw, one bit each.
    static CODES: AtomicU64 = AtomicU64::new(0);
    static CALLS: AtomicU32 = AtomicU32::new(0);
    static QUERIES: AtomicU32 = AtomicU32::new(0);

    fn watcher_event(e: &ClassEvent<'_, Watcher>) {
        CALLS.fetch_add(1, Relaxed);
        let bits = e.code().bits();
        if bits < 64 {
            CODES.fetch_or(1 << bits, Relaxed);
        }
    }

    fn watcher_query(_: &QueryEvent<'_>) {
        QUERIES.fetch_add(1, Relaxed);
    }

    custom_class! {
        /// A class that records what reaches its functions.
        struct Watcher: Obj = ClassOptions::new(c"watcher")
            .on_event(watcher_event)
            .on_query(watcher_query);
    }

    #[test]
    fn the_function_sees_no_object_under_construction_and_no_delete() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        Watcher::create(&mut lv.screen_active_mut().unwrap()).unwrap();
        // `lv_obj_class_init_obj` refreshes the style of the new object
        // (`STYLE_CHANGED`, `REFR_EXT_DRAW_SIZE`) after its constructors
        // (`lv_obj_class.c:117-120`, `lv_obj_style.c:286-312`). The callback
        // runs: the restricted function sees the query. The object is under
        // construction until the creation returns, so the event function
        // does not run.
        assert!(QUERIES.load(Relaxed) > 0);
        assert_eq!(CALLS.load(Relaxed), 0);
        last(&lv)
            .unwrap()
            .send_event(SafeEventCode::REFRESH)
            .unwrap();
        assert_eq!(CALLS.load(Relaxed), 1);
        delete_last(&mut lv);
        assert_eq!(CODES.load(Relaxed) & (1 << EventCode::DELETE.bits()), 0);
        // Restricted codes never reach the event function.
        assert_eq!(
            CODES.load(Relaxed) & (1 << EventCode::REFR_EXT_DRAW_SIZE.bits()),
            0
        );
    }
}

mod subclasses {
    use super::*;

    static INNER: AtomicU32 = AtomicU32::new(0);
    static INNER_STEP: AtomicU32 = AtomicU32::new(0);
    static OUTER: AtomicU32 = AtomicU32::new(0);
    static OUTER_STEP: AtomicU32 = AtomicU32::new(0);
    static RAW: AtomicU32 = AtomicU32::new(0);
    static RAW_STEP: AtomicU32 = AtomicU32::new(0);

    fn inner_event(e: &ClassEvent<'_, Inner>) {
        if e.code() == EventCode::REFRESH {
            INNER.fetch_add(1, Relaxed);
            INNER_STEP.store(step(), Relaxed);
        }
    }

    fn outer_event(e: &ClassEvent<'_, Outer>) {
        if e.code() == EventCode::REFRESH {
            OUTER.fetch_add(1, Relaxed);
            OUTER_STEP.store(step(), Relaxed);
        }
    }

    custom_class! {
        /// A base class with an event function.
        struct Inner: Obj = ClassOptions::new(c"inner").on_event(inner_event);
    }

    custom_class! {
        /// A subclass with its own event function.
        struct Outer: Inner = ClassOptions::new(c"outer").on_event(outer_event);
    }

    custom_class! {
        /// A subclass without an event function: it keeps no callback.
        struct Plain: Inner = ClassOptions::new(c"plain");
    }

    /// Storage for a class that raw code derives from `Inner`.
    static mut RAW_INNER: MaybeUninit<[usize; 16]> = MaybeUninit::uninit();

    /// The event callback of the raw class: the base processing first, as
    /// LVGL's widgets do.
    unsafe extern "C" fn raw_event(class: *const sys::lv_obj_class_t, e: *mut sys::lv_event_t) {
        // SAFETY: LVGL calls this callback with a live event of an object
        // of the raw class.
        if unsafe { sys::lv_obj_event_base(class, e) } != sys::lv_result_t_LV_RESULT_OK {
            return;
        }
        // SAFETY: as above.
        if unsafe { sys::lv_event_get_code(e) } == sys::lv_event_code_t_LV_EVENT_REFRESH {
            RAW.fetch_add(1, Relaxed);
            RAW_STEP.store(step(), Relaxed);
        }
    }

    #[test]
    fn a_subclass_runs_the_function_of_its_base_once_and_first() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        Outer::create(&mut lv.screen_active_mut().unwrap()).unwrap();
        let (inner, outer) = (INNER.load(Relaxed), OUTER.load(Relaxed));
        last(&lv)
            .unwrap()
            .send_event(SafeEventCode::REFRESH)
            .unwrap();
        assert_eq!(INNER.load(Relaxed), inner + 1);
        assert_eq!(OUTER.load(Relaxed), outer + 1);
        assert!(INNER_STEP.load(Relaxed) < OUTER_STEP.load(Relaxed));
        delete_last(&mut lv);

        // `Plain` has no callback: `lv_obj_event_base` skips it and calls the
        // callback of `Inner` (`lv_obj_event.c:85-96`).
        Plain::create(&mut lv.screen_active_mut().unwrap()).unwrap();
        last(&lv)
            .unwrap()
            .send_event(SafeEventCode::REFRESH)
            .unwrap();
        assert_eq!(INNER.load(Relaxed), inner + 2);
        assert_eq!(OUTER.load(Relaxed), outer + 1);
        delete_last(&mut lv);
    }

    #[test]
    fn a_raw_subclass_reaches_the_function_through_the_base_processing() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        // Writes the descriptor of `Inner`, the base of the raw class.
        Inner::create(&mut lv.screen_active_mut().unwrap()).unwrap();
        let class = (&raw mut RAW_INNER).cast::<sys::lv_obj_class_t>();
        // SAFETY: session held; no object uses the storage yet, and `Inner`
        // is written.
        let raw = unsafe {
            let descriptor = sys::lvgl_sys_obj_class_descriptor_t {
                base_class: Inner::class(),
                event_cb: Some(raw_event),
                name: c"raw inner".as_ptr(),
                theme_inheritable: 1,
                ..Default::default()
            };
            assert!(sys::lvgl_sys_obj_class_init(
                class,
                size_of::<[usize; 16]>(),
                &descriptor
            ));
            let raw = sys::lv_obj_class_create_obj(class, sys::lv_screen_active());
            sys::lv_obj_class_init_obj(raw);
            raw
        };
        let (inner, raw_calls) = (INNER.load(Relaxed), RAW.load(Relaxed));
        let object = last(&lv).unwrap();
        assert_eq!(object.as_ptr(), raw);
        // The object is an `Inner` for the class checks.
        assert!(object.downcast::<Inner>().is_some());
        object.send_event(SafeEventCode::REFRESH).unwrap();
        assert_eq!(INNER.load(Relaxed), inner + 1);
        assert_eq!(RAW.load(Relaxed), raw_calls + 1);
        assert!(INNER_STEP.load(Relaxed) < RAW_STEP.load(Relaxed));
        // SAFETY: session held, an object that raw code created.
        unsafe { sys::lv_obj_delete(raw) };
        delete_last(&mut lv);
    }
}

mod deletion {
    use super::*;

    static KEYS: AtomicU32 = AtomicU32::new(0);
    static CHANGES: AtomicU32 = AtomicU32::new(0);

    fn toggle_event(e: &ClassEvent<'_, Toggle>) {
        match e.code() {
            EventCode::KEY => {
                KEYS.fetch_add(1, Relaxed);
            }
            EventCode::VALUE_CHANGED => {
                CHANGES.fetch_add(1, Relaxed);
            }
            _ => {}
        }
    }

    custom_class! {
        /// A checkable object: `lv_obj_event` toggles it on arrow keys.
        struct Toggle: Obj = ClassOptions::new(c"toggle").on_event(toggle_event);
    }

    /// A raw handler that deletes its object.
    unsafe extern "C" fn delete_target(e: *mut sys::lv_event_t) {
        // SAFETY: a live event of a live object, inside a call made under
        // the session.
        unsafe { sys::lv_obj_delete(sys::lv_event_get_current_target_obj(e)) };
    }

    #[test]
    fn a_deletion_in_the_base_processing_stops_the_function() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let toggle = Toggle::create(&mut lv.screen_active_mut().unwrap())
            .unwrap()
            .as_ptr();
        let children = lv.screen_active().unwrap().get_child_count();
        // SAFETY: session held, a live object.
        unsafe {
            sys::lv_obj_add_flag(toggle, sys::lv_obj_flag_t_LV_OBJ_FLAG_CHECKABLE);
            sys::lv_obj_add_event_cb(
                toggle,
                Some(delete_target),
                sys::lv_event_code_t_LV_EVENT_VALUE_CHANGED,
                core::ptr::null_mut(),
            );
        }
        // `lv_obj_event` checks the object and sends `VALUE_CHANGED`
        // (`lv_obj.c:1860-1873`), whose raw handler deletes it. The function
        // sees `VALUE_CHANGED` before the handler, and `lv_obj_event_base`
        // then reports the `KEY` event deleted: the function does not run
        // for it.
        let result = send_key(toggle, sys::lv_key_t_LV_KEY_RIGHT);
        assert_eq!(result, sys::lv_result_t_LV_RESULT_INVALID);
        assert_eq!(CHANGES.load(Relaxed), 1);
        assert_eq!(KEYS.load(Relaxed), 0);
        assert_eq!(lv.screen_active().unwrap().get_child_count(), children - 1);
    }
}

mod depth {
    use super::*;

    static CALLS: AtomicU32 = AtomicU32::new(0);

    fn echo_event(e: &ClassEvent<'_, Echo>) {
        if e.code() == EventCode::REFRESH {
            CALLS.fetch_add(1, Relaxed);
            let _ = e.object().send_event(SafeEventCode::REFRESH);
        }
    }

    custom_class! {
        /// A class whose function sends the event again to its object.
        struct Echo: Obj = ClassOptions::new(c"echo").on_event(echo_event);
    }

    #[test]
    fn recursion_stops_at_the_depth_limit() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        Echo::create(&mut lv.screen_active_mut().unwrap()).unwrap();
        last(&lv)
            .unwrap()
            .send_event(SafeEventCode::REFRESH)
            .unwrap();
        // The limit of the build: `LVGL_RUST_MAX_CALLBACK_DEPTH`, 16 by
        // default. The build script of the crate reads the same variable.
        let limit =
            option_env!("LVGL_RUST_MAX_CALLBACK_DEPTH").map_or(16, |depth| depth.parse().unwrap());
        assert_eq!(CALLS.load(Relaxed), limit);
        delete_last(&mut lv);
    }
}

mod widgets {
    use super::*;

    static KEY_VALUE: AtomicU32 = AtomicU32::new(0);
    static CHANGES: AtomicU32 = AtomicU32::new(0);
    static SIZE_QUERIES: AtomicU32 = AtomicU32::new(0);

    fn meter_event(e: &ClassEvent<'_, Meter>) {
        match e.code() {
            // The arc handled the key first: the value is the new one.
            EventCode::KEY => KEY_VALUE.store(e.object().get_value() as u32, Relaxed),
            EventCode::VALUE_CHANGED => {
                CHANGES.fetch_add(1, Relaxed);
            }
            _ => {}
        }
    }

    custom_class! {
        /// An arc with an event function.
        struct Meter: Arc = ClassOptions::new(c"meter").on_event(meter_event);
    }

    fn block_query(e: &QueryEvent<'_>) {
        if let Some(size) = e.self_size() {
            SIZE_QUERIES.fetch_add(1, Relaxed);
            size.extend(120, 40);
        }
    }

    custom_class! {
        /// A class that answers the size of its content.
        struct Block: Obj = ClassOptions::new(c"block").on_query(block_query);
    }

    #[test]
    fn a_class_over_arc_keeps_the_arc_behaviour() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let meter = {
            let mut screen = lv.screen_active_mut().unwrap();
            let meter = Meter::create(&mut screen).unwrap();
            meter.set_value(10);
            meter.as_ptr()
        };
        // `lv_arc_event` increments the value and sends `VALUE_CHANGED`
        // (`lv_arc.c:750-764`).
        let result = send_key(meter, sys::lv_key_t_LV_KEY_RIGHT);
        assert_eq!(result, sys::lv_result_t_LV_RESULT_OK);
        let view = last(&lv).unwrap().downcast::<Meter>().unwrap();
        assert_eq!(view.get_value(), 11);
        assert_eq!(KEY_VALUE.load(Relaxed), 11);
        assert_eq!(CHANGES.load(Relaxed), 1);
        delete_last(&mut lv);
    }

    #[test]
    fn the_restricted_function_answers_queries() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let block = Block::create(&mut lv.screen_active_mut().unwrap())
            .unwrap()
            .as_ptr();
        // SAFETY: session held, a live object.
        let (width, height) = unsafe {
            (
                sys::lv_obj_get_self_width(block),
                sys::lv_obj_get_self_height(block),
            )
        };
        assert_eq!((width, height), (120, 40));
        assert!(SIZE_QUERIES.load(Relaxed) >= 2);
        delete_last(&mut lv);
    }
}
