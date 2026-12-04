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
    //! The counts show that the function does not run for a deleted
    //! object. They do not show which check stops it: without the
    //! `LV_RESULT_INVALID` check of `class_event`, the view check of
    //! `current_target` refuses too, after a read of the freed object.
    //! Only `mise run test-asan` sees that read.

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
        let (keys, changes) = (KEYS.load(Relaxed), CHANGES.load(Relaxed));
        let result = send_key(toggle, sys::lv_key_t_LV_KEY_RIGHT);
        assert_eq!(result, sys::lv_result_t_LV_RESULT_INVALID);
        assert_eq!(CHANGES.load(Relaxed), changes + 1);
        assert_eq!(KEYS.load(Relaxed), keys);
        assert_eq!(lv.screen_active().unwrap().get_child_count(), children - 1);
    }

    /// A raw handler that deletes the parent of its object.
    unsafe extern "C" fn delete_parent(e: *mut sys::lv_event_t) {
        // SAFETY: a live event of a live object with a parent, inside a call
        // made under the session.
        unsafe {
            sys::lv_obj_delete(sys::lv_obj_get_parent(
                sys::lv_event_get_current_target_obj(e),
            ))
        };
    }

    #[test]
    fn an_ancestor_deleted_in_the_base_processing_of_a_bubbled_event_stops_the_function() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        Obj::create(&mut lv.screen_active_mut().unwrap()).unwrap();
        let toggle = {
            let mut container = lv.edit(last).unwrap();
            Toggle::create(&mut container).unwrap().as_ptr()
        };
        // SAFETY: session held, a live parent.
        let child = unsafe { sys::lv_obj_create(toggle) };
        let children = lv.screen_active().unwrap().get_child_count();
        // SAFETY: session held, live objects.
        unsafe {
            sys::lv_obj_add_flag(toggle, sys::lv_obj_flag_t_LV_OBJ_FLAG_CHECKABLE);
            sys::lv_obj_add_flag(child, sys::lv_obj_flag_t_LV_OBJ_FLAG_EVENT_BUBBLE);
            sys::lv_obj_add_event_cb(
                toggle,
                Some(delete_parent),
                sys::lv_event_code_t_LV_EVENT_VALUE_CHANGED,
                core::ptr::null_mut(),
            );
        }
        let (keys, changes) = (KEYS.load(Relaxed), CHANGES.load(Relaxed));
        // `KEY` bubbles from the child to `Toggle`. The base processing of
        // `Toggle` checks it and sends `VALUE_CHANGED` (`lv_obj.c:1860-1873`),
        // whose raw handler deletes the container: `Toggle` and the target
        // are freed inside the base processing. `lv_obj_event_base` reports
        // the `KEY` event deleted, and the function does not run for it.
        let result = send_key(child, sys::lv_key_t_LV_KEY_RIGHT);
        assert_eq!(result, sys::lv_result_t_LV_RESULT_INVALID);
        assert_eq!(CHANGES.load(Relaxed), changes + 1);
        assert_eq!(KEYS.load(Relaxed), keys);
        assert_eq!(lv.screen_active().unwrap().get_child_count(), children - 1);
    }
}

mod state_deletion {
    //! The counts show that the function does not run for a deleted
    //! object. They do not show which check stops it: without the
    //! `LV_RESULT_INVALID` check of `class_event`, the view check of
    //! `current_target` refuses too, after a read of the freed object.
    //! Only `mise run test-asan` sees that read.

    use super::*;

    /// The state of a `Latch`: it counts its drops.
    pub struct Tally(pub Cell<u32>);

    impl Drop for Tally {
        fn drop(&mut self) {
            DROPS.fetch_add(1, Relaxed);
        }
    }

    static DROPS: AtomicU32 = AtomicU32::new(0);
    /// Calls of the function after the state was dropped.
    static LATE: AtomicU32 = AtomicU32::new(0);
    static KEYS: AtomicU32 = AtomicU32::new(0);
    static CHANGES: AtomicU32 = AtomicU32::new(0);
    /// The value of the state at the last call.
    static SEEN: AtomicU32 = AtomicU32::new(0);

    fn latch_event(e: &ClassEvent<'_, Latch>) {
        if !matches!(e.code(), EventCode::KEY | EventCode::VALUE_CHANGED) {
            return;
        }
        // The state must be alive here: it is dropped after the deletion,
        // and the function never runs for a deleted object.
        if DROPS.load(Relaxed) != 0 {
            LATE.fetch_add(1, Relaxed);
            return;
        }
        SEEN.store(e.object().state().0.get(), Relaxed);
        match e.code() {
            EventCode::KEY => KEYS.fetch_add(1, Relaxed),
            _ => CHANGES.fetch_add(1, Relaxed),
        };
    }

    custom_class! {
        /// A checkable class with state and an event function.
        struct Latch: Obj { state: Tally } = ClassOptions::new(c"latch").on_event(latch_event);
    }

    /// A raw handler that deletes its object.
    unsafe extern "C" fn delete_object(e: *mut sys::lv_event_t) {
        // SAFETY: a live event of a live object, inside a call made under
        // the session.
        unsafe { sys::lv_obj_delete(sys::lv_event_get_current_target_obj(e)) };
    }

    /// A raw handler that deletes the parent of its object.
    unsafe extern "C" fn delete_parent(e: *mut sys::lv_event_t) {
        // SAFETY: as above, and the object has a parent.
        unsafe {
            sys::lv_obj_delete(sys::lv_obj_get_parent(
                sys::lv_event_get_current_target_obj(e),
            ))
        };
    }

    fn reset() {
        DROPS.store(0, Relaxed);
        LATE.store(0, Relaxed);
        KEYS.store(0, Relaxed);
        CHANGES.store(0, Relaxed);
        SEEN.store(0, Relaxed);
    }

    fn add_value_changed_handler(
        object: *mut sys::lv_obj_t,
        handler: unsafe extern "C" fn(*mut sys::lv_event_t),
    ) {
        // SAFETY: session held, a live object.
        unsafe {
            sys::lv_obj_add_flag(object, sys::lv_obj_flag_t_LV_OBJ_FLAG_CHECKABLE);
            sys::lv_obj_add_event_cb(
                object,
                Some(handler),
                sys::lv_event_code_t_LV_EVENT_VALUE_CHANGED,
                core::ptr::null_mut(),
            );
        }
    }

    #[test]
    fn a_state_is_dropped_once_when_its_object_is_deleted_in_the_base_processing() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        reset();
        let latch = Latch::create(&mut lv.screen_active_mut().unwrap(), Tally(Cell::new(5)))
            .unwrap()
            .as_ptr();
        add_value_changed_handler(latch, delete_object);
        // The base processing of `KEY` checks the object and sends
        // `VALUE_CHANGED`, whose raw handler deletes it. The function sees
        // `VALUE_CHANGED` with the state alive. The destructor drops the
        // state once. `lv_obj_event_base` reports `KEY` deleted: the function
        // does not run for it, and does not read the dropped state.
        let result = send_key(latch, sys::lv_key_t_LV_KEY_RIGHT);
        assert_eq!(result, sys::lv_result_t_LV_RESULT_INVALID);
        assert_eq!(DROPS.load(Relaxed), 1);
        assert_eq!(CHANGES.load(Relaxed), 1);
        assert_eq!(SEEN.load(Relaxed), 5);
        assert_eq!(KEYS.load(Relaxed), 0);
        assert_eq!(LATE.load(Relaxed), 0);
    }

    #[test]
    fn a_state_is_dropped_once_when_an_ancestor_is_deleted_in_the_base_processing() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        reset();
        Obj::create(&mut lv.screen_active_mut().unwrap()).unwrap();
        let latch = {
            let mut container = lv.edit(last).unwrap();
            Latch::create(&mut container, Tally(Cell::new(6)))
                .unwrap()
                .as_ptr()
        };
        add_value_changed_handler(latch, delete_parent);
        let children = lv.screen_active().unwrap().get_child_count();
        let result = send_key(latch, sys::lv_key_t_LV_KEY_RIGHT);
        assert_eq!(result, sys::lv_result_t_LV_RESULT_INVALID);
        assert_eq!(DROPS.load(Relaxed), 1);
        assert_eq!(CHANGES.load(Relaxed), 1);
        assert_eq!(SEEN.load(Relaxed), 6);
        assert_eq!(KEYS.load(Relaxed), 0);
        assert_eq!(LATE.load(Relaxed), 0);
        assert_eq!(lv.screen_active().unwrap().get_child_count(), children - 1);
    }
}

mod bubbling_deletion {
    //! Raw handlers delete objects after the function of their object
    //! ran, not inside the base processing: these tests cover the
    //! bubbling. The `deletion` module covers a deletion inside the base
    //! processing of a bubbled event.

    use super::*;

    static OUTER: AtomicU32 = AtomicU32::new(0);
    static INNER: AtomicU32 = AtomicU32::new(0);
    /// The object that the function of `Inner` saw last.
    static INNER_OBJECT: AtomicUsize = AtomicUsize::new(0);

    fn outer_event(e: &ClassEvent<'_, Outer>) {
        if e.code() == EventCode::CANCEL {
            OUTER.fetch_add(1, Relaxed);
        }
    }

    fn inner_event(e: &ClassEvent<'_, Inner>) {
        if e.code() == EventCode::CANCEL {
            INNER.fetch_add(1, Relaxed);
            INNER_OBJECT.store(e.object().as_ptr().addr(), Relaxed);
        }
    }

    custom_class! {
        /// The outer ancestor, with an event function.
        struct Outer: Obj = ClassOptions::new(c"outer ancestor").on_event(outer_event);
    }

    custom_class! {
        /// The middle object, with an event function.
        struct Inner: Obj = ClassOptions::new(c"inner ancestor").on_event(inner_event);
    }

    /// A raw handler that deletes the parent of its object.
    unsafe extern "C" fn delete_parent(e: *mut sys::lv_event_t) {
        // SAFETY: a live event of a live object, inside a call made under
        // the session. The objects of these tests always have a parent.
        unsafe {
            sys::lv_obj_delete(sys::lv_obj_get_parent(
                sys::lv_event_get_current_target_obj(e),
            ))
        };
    }

    /// A raw handler that deletes its object.
    unsafe extern "C" fn delete_object(e: *mut sys::lv_event_t) {
        // SAFETY: as above.
        unsafe { sys::lv_obj_delete(sys::lv_event_get_current_target_obj(e)) };
    }

    /// Creates `Outer` on the active screen, `Inner` in it and a raw child
    /// in `Inner`. The three objects bubble events. Returns their pointers.
    fn build(lv: &mut Lvgl) -> (*mut sys::lv_obj_t, *mut sys::lv_obj_t, *mut sys::lv_obj_t) {
        let outer = Outer::create(&mut lv.screen_active_mut().unwrap())
            .unwrap()
            .as_ptr();
        let inner = {
            let mut outer_mut = lv.edit(last).unwrap();
            Inner::create(&mut outer_mut).unwrap().as_ptr()
        };
        // SAFETY: session held, live parents; the flag of a live object.
        let child = unsafe { sys::lv_obj_create(inner) };
        for object in [outer, inner, child] {
            // SAFETY: session held, live objects.
            unsafe { sys::lv_obj_add_flag(object, sys::lv_obj_flag_t_LV_OBJ_FLAG_EVENT_BUBBLE) };
        }
        (outer, inner, child)
    }

    /// Sends `CANCEL` to `object`, which bubbles.
    fn cancel(object: *mut sys::lv_obj_t) -> sys::lv_result_t {
        // SAFETY: session held by the caller, a live object; `CANCEL` takes
        // no parameter.
        unsafe {
            sys::lv_obj_send_event(
                object,
                sys::lv_event_code_t_LV_EVENT_CANCEL,
                core::ptr::null_mut(),
            )
        }
    }

    fn add_cancel_handler(
        object: *mut sys::lv_obj_t,
        handler: unsafe extern "C" fn(*mut sys::lv_event_t),
    ) {
        // SAFETY: session held, a live object.
        unsafe {
            sys::lv_obj_add_event_cb(
                object,
                Some(handler),
                sys::lv_event_code_t_LV_EVENT_CANCEL,
                core::ptr::null_mut(),
            )
        };
    }

    #[test]
    fn an_event_bubbles_through_both_functions_once_when_nothing_is_deleted() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let (_, inner, child) = build(&mut lv);
        let (outer_calls, inner_calls) = (OUTER.load(Relaxed), INNER.load(Relaxed));
        assert_eq!(cancel(child), sys::lv_result_t_LV_RESULT_OK);
        // The control of the tests below: both functions run, once each,
        // from the bubbling.
        assert_eq!(OUTER.load(Relaxed), outer_calls + 1);
        assert_eq!(INNER.load(Relaxed), inner_calls + 1);
        assert_eq!(INNER_OBJECT.load(Relaxed), inner.addr());
        delete_last(&mut lv);
    }

    #[test]
    fn a_handler_that_deletes_the_object_stops_the_bubbling() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let (_, inner, child) = build(&mut lv);
        let children = lv.screen_active().unwrap().get_child_count();
        add_cancel_handler(inner, delete_object);
        let (outer_calls, inner_calls) = (OUTER.load(Relaxed), INNER.load(Relaxed));
        // The function of `Inner` runs before the handler of its object. The
        // handler deletes `Inner` and its child, the target. The event is
        // marked deleted (`lv_event_mark_deleted`) and the bubbling stops:
        // the function of `Outer` does not run, and `Inner` does not run
        // again.
        assert_eq!(cancel(child), sys::lv_result_t_LV_RESULT_INVALID);
        assert_eq!(INNER.load(Relaxed), inner_calls + 1);
        assert_eq!(OUTER.load(Relaxed), outer_calls);
        assert_eq!(lv.screen_active().unwrap().get_child_count(), children);
        delete_last(&mut lv);
    }

    #[test]
    fn a_handler_that_deletes_an_ancestor_stops_the_bubbling() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let (_, inner, child) = build(&mut lv);
        let children = lv.screen_active().unwrap().get_child_count();
        // `Inner` deletes its parent `Outer`, so it and the target go too.
        add_cancel_handler(inner, delete_parent);
        let (outer_calls, inner_calls) = (OUTER.load(Relaxed), INNER.load(Relaxed));
        assert_eq!(cancel(child), sys::lv_result_t_LV_RESULT_INVALID);
        assert_eq!(INNER.load(Relaxed), inner_calls + 1);
        assert_eq!(OUTER.load(Relaxed), outer_calls);
        assert_eq!(lv.screen_active().unwrap().get_child_count(), children - 1);
    }

    #[test]
    fn a_handler_of_the_target_that_deletes_its_parent_stops_every_function() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let (_, _, child) = build(&mut lv);
        let children = lv.screen_active().unwrap().get_child_count();
        // The target deletes its parent `Inner` and so itself. `Outer`
        // stays. The event does not bubble, so no function runs.
        add_cancel_handler(child, delete_parent);
        let (outer_calls, inner_calls) = (OUTER.load(Relaxed), INNER.load(Relaxed));
        assert_eq!(cancel(child), sys::lv_result_t_LV_RESULT_INVALID);
        assert_eq!(INNER.load(Relaxed), inner_calls);
        assert_eq!(OUTER.load(Relaxed), outer_calls);
        assert_eq!(lv.screen_active().unwrap().get_child_count(), children);
        delete_last(&mut lv);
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
        // `LVGL_RUST_MAX_CALLBACK_DEPTH` of the build, 16 by default.
        let limit = option_env!("LVGL_RUST_MAX_CALLBACK_DEPTH")
            .map_or(16, |depth| depth.trim().parse().unwrap_or(16));
        assert_eq!(CALLS.load(Relaxed), limit);
        delete_last(&mut lv);
    }

    static PUMP_CALLS: AtomicU32 = AtomicU32::new(0);
    static RAW_KEYS: AtomicU32 = AtomicU32::new(0);

    /// The function sends `KEY` again to its object, as an input device
    /// would: nested sends, one level deeper each time.
    fn pump_event(e: &ClassEvent<'_, Pump>) {
        if e.code() == EventCode::KEY {
            PUMP_CALLS.fetch_add(1, Relaxed);
            send_key(e.object().as_ptr(), sys::lv_key_t_LV_KEY_RIGHT);
        }
    }

    custom_class! {
        /// An arc whose function sends `KEY` again to its object.
        struct Pump: Arc = ClassOptions::new(c"pump").on_event(pump_event);
    }

    /// A raw handler of `KEY`: LVGL runs it whatever the callback level.
    unsafe extern "C" fn count_key(_: *mut sys::lv_event_t) {
        RAW_KEYS.fetch_add(1, Relaxed);
    }

    #[test]
    fn the_base_processing_and_raw_handlers_run_past_the_depth_limit() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let pump = {
            let mut screen = lv.screen_active_mut().unwrap();
            let pump = Pump::create(&mut screen).unwrap();
            pump.set_value(0);
            pump.as_ptr()
        };
        // SAFETY: session held, a live object.
        unsafe {
            sys::lv_obj_add_event_cb(
                pump,
                Some(count_key),
                sys::lv_event_code_t_LV_EVENT_KEY,
                core::ptr::null_mut(),
            )
        };
        let limit: u32 = option_env!("LVGL_RUST_MAX_CALLBACK_DEPTH")
            .map_or(16, |depth| depth.trim().parse().unwrap_or(16));
        PUMP_CALLS.store(0, Relaxed);
        RAW_KEYS.store(0, Relaxed);
        assert_eq!(
            send_key(pump, sys::lv_key_t_LV_KEY_RIGHT),
            sys::lv_result_t_LV_RESULT_OK
        );
        // The function runs at each level up to the limit. The function of
        // the last level sends one more event: LVGL processes it, and the
        // function is skipped, since `dispatch` cannot enter another level.
        assert_eq!(PUMP_CALLS.load(Relaxed), limit);
        // `lv_arc_event`, the base processing, runs for every event, the
        // skipped one included (`lv_obj_event_base` runs it before the
        // function): each of the `limit + 1` events adds 1 to the value.
        let view = last(&lv).unwrap().downcast::<Pump>().unwrap();
        assert_eq!(view.get_value(), limit as i32 + 1);
        // A raw handler runs after the function, also for the skipped one.
        assert_eq!(RAW_KEYS.load(Relaxed), limit + 1);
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
