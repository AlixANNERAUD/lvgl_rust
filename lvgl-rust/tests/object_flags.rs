//! Object flags through the generated per-flag methods.
//!
//! LVGL 9.6 deprecates `lv_obj_add_flag`, `lv_obj_remove_flag`, `lv_obj_set_flag`,
//! `lv_obj_has_flag` and `lv_obj_has_flag_any`, so the safe layer has no
//! generic flag API. Each flag has a setter and a getter instead.

use lvgl_rust::{
    Lvgl, LvglAccess, Obj, Session,
    enums::{EventCode, SafeEventCode},
    sys,
};
use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicU32, Ordering::Relaxed},
};

static LOCK: Mutex<bool> = Mutex::new(false);

struct Guard(MutexGuard<'static, bool>);

// SAFETY: a guard of the mutex serializing every test's LVGL calls.
unsafe impl LvglAccess for Guard {}

fn guard() -> Guard {
    Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()))
}

#[repr(C, align(64))]
struct Buffer([u8; 240 * 20 * 4]);
static mut BUFFER: Buffer = Buffer([0; 240 * 20 * 4]);

unsafe extern "C" fn flush(display: *mut sys::lv_display_t, _: *const sys::lv_area_t, _: *mut u8) {
    // SAFETY: called by LVGL for this display.
    unsafe { sys::lv_display_flush_ready(display) };
}

fn session(guard: &mut Guard) -> Session<'_> {
    if !*guard.0 {
        *guard.0 = true;
        let lv = lvgl_rust::init(guard).unwrap();
        // SAFETY: session held; the buffer is static and only LVGL uses it.
        unsafe {
            let display = sys::lv_display_create(240, 160);
            sys::lv_display_set_flush_cb(display, Some(flush));
            sys::lv_display_set_buffers(
                display,
                core::ptr::addr_of_mut!(BUFFER).cast(),
                core::ptr::null_mut(),
                core::mem::size_of::<Buffer>() as u32,
                sys::lv_display_render_mode_t_LV_DISPLAY_RENDER_MODE_PARTIAL,
            );
        }
        lv
    } else {
        Lvgl::enter(guard).unwrap()
    }
}

fn last(lv: &Lvgl) -> Option<&Obj> {
    lv.screen_active()?.child(-1)
}

type Setter = fn(&Obj, bool);
type Getter = fn(&Obj) -> bool;

/// Every flag with a shared setter: its name, setter and getter.
const SHARED_FLAGS: &[(&str, Setter, Getter)] = &[
    ("ADV_HITTEST", Obj::set_adv_hittest, Obj::is_adv_hittest),
    ("CHECKABLE", Obj::set_checkable, Obj::is_checkable),
    (
        "CLICK_FOCUSABLE",
        Obj::set_click_focusable,
        Obj::is_click_focusable,
    ),
    ("CLICKABLE", Obj::set_clickable, Obj::is_clickable),
    ("EVENT_BUBBLE", Obj::set_event_bubble, Obj::is_event_bubble),
    (
        "EVENT_TRICKLE",
        Obj::set_event_trickle,
        Obj::is_event_trickle,
    ),
    (
        "FLEX_IN_NEW_TRACK",
        Obj::set_flex_in_new_track,
        Obj::is_flex_in_new_track,
    ),
    ("FLOATING", Obj::set_floating, Obj::is_floating),
    (
        "GESTURE_BUBBLE",
        Obj::set_gesture_bubble,
        Obj::is_gesture_bubble,
    ),
    (
        "IGNORE_LAYOUT",
        Obj::set_ignore_layout,
        Obj::is_ignore_layout,
    ),
    (
        "OVERFLOW_VISIBLE",
        Obj::set_overflow_visible,
        Obj::is_overflow_visible,
    ),
    ("PRESS_LOCK", Obj::set_press_lock, Obj::is_press_lock),
    (
        "SCROLL_CHAIN_HOR",
        Obj::set_scroll_chain_hor,
        Obj::is_scroll_chain_hor,
    ),
    (
        "SCROLL_CHAIN_VER",
        Obj::set_scroll_chain_ver,
        Obj::is_scroll_chain_ver,
    ),
    (
        "SCROLL_ELASTIC",
        Obj::set_scroll_elastic,
        Obj::is_scroll_elastic,
    ),
    (
        "SCROLL_MOMENTUM",
        Obj::set_scroll_momentum,
        Obj::is_scroll_momentum,
    ),
    (
        "SCROLL_ON_FOCUS",
        Obj::set_scroll_on_focus,
        Obj::is_scroll_on_focus,
    ),
    ("SCROLL_ONE", Obj::set_scroll_one, Obj::is_scroll_one),
    (
        "SCROLL_WITH_ARROW",
        Obj::set_scroll_with_arrow,
        Obj::is_scroll_with_arrow,
    ),
    ("SCROLLABLE", Obj::set_scrollable, Obj::is_scrollable),
    (
        "SEND_DRAW_TASK_EVENTS",
        Obj::set_send_draw_task_events,
        Obj::is_send_draw_task_events,
    ),
    ("SNAPPABLE", Obj::set_snappable, Obj::is_snappable),
    (
        "STATE_TRICKLE",
        Obj::set_state_trickle,
        Obj::is_state_trickle,
    ),
];

fn snapshot(object: &Obj) -> Vec<bool> {
    SHARED_FLAGS.iter().map(|(_, _, get)| get(object)).collect()
}

#[test]
fn every_shared_flag_sets_and_clears() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    Obj::create(&mut lv.screen_active_mut().unwrap()).unwrap();
    let object = last(&lv).unwrap();
    for (name, set, get) in SHARED_FLAGS {
        set(object, true);
        assert!(get(object), "{name} was not set");
        set(object, false);
        assert!(!get(object), "{name} was not cleared");
    }
    lv.edit(last).unwrap().delete().unwrap();
}

#[test]
fn a_flag_leaves_the_other_flags_alone() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    Obj::create(&mut lv.screen_active_mut().unwrap()).unwrap();
    let object = last(&lv).unwrap();
    let hidden = object.is_hidden();
    for (index, (name, set, get)) in SHARED_FLAGS.iter().enumerate() {
        let mut expected = snapshot(object);
        set(object, true);
        expected[index] = true;
        assert_eq!(snapshot(object), expected, "setting {name}");
        set(object, false);
        expected[index] = false;
        assert_eq!(snapshot(object), expected, "clearing {name}");
        assert!(!get(object));
    }
    assert_eq!(object.is_hidden(), hidden);
    lv.edit(last).unwrap().delete().unwrap();
}

#[test]
fn hidden_is_set_through_obj_mut() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    Obj::create(&mut lv.screen_active_mut().unwrap()).unwrap();
    assert!(!last(&lv).unwrap().is_hidden());
    // `set_hidden` can move the focus, so it is an `ObjMut` method.
    let mut object = lv.edit(last).unwrap();
    object.set_hidden(true);
    assert!(object.view().is_hidden());
    object.set_hidden(false);
    assert!(!object.view().is_hidden());
    object.delete().unwrap();
}

#[test]
fn user_flags_are_bits_of_their_own() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    Obj::create(&mut lv.screen_active_mut().unwrap()).unwrap();
    let object = last(&lv).unwrap();
    let before = snapshot(object);
    // LVGL has four user flags, numbered 0 to 3 (`LV_OBJ_FLAG_USER_1` to `_4`).
    assert!(!object.get_user_flag(1).unwrap());
    object.set_user_flag(1, true).unwrap();
    assert!(object.get_user_flag(1).unwrap());
    assert!(!object.get_user_flag(0).unwrap());
    assert!(!object.get_user_flag(2).unwrap());
    assert_eq!(snapshot(object), before);
    object.set_user_flag(1, false).unwrap();
    assert!(!object.get_user_flag(1).unwrap());
    lv.edit(last).unwrap().delete().unwrap();
}

static HANDLED: AtomicU32 = AtomicU32::new(0);

#[test]
fn shared_setters_run_in_event_handlers() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    Obj::create(&mut lv.screen_active_mut().unwrap()).unwrap();
    let object = last(&lv).unwrap();
    HANDLED.store(0, Relaxed);
    object.set_scroll_on_focus(true);
    object.set_scrollable(true);
    object
        .on(EventCode::READY, |e| {
            let target = e.target().unwrap();
            // The cases of the issue: a row that must not scroll its list,
            // an overlay, a spacer and a bar that ignores scrolling.
            target.set_scroll_on_focus(false);
            target.set_floating(true);
            target.set_event_bubble(true);
            target.set_scrollable(false);
            assert!(target.is_floating());
            assert!(!target.is_hidden());
            HANDLED.fetch_add(1, Relaxed);
        })
        .unwrap();
    assert!(!object.is_floating());
    assert_eq!(object.send_event(SafeEventCode::READY), Ok(()));
    assert_eq!(HANDLED.load(Relaxed), 1);
    assert!(!object.is_scroll_on_focus());
    assert!(object.is_floating());
    assert!(object.is_event_bubble());
    assert!(!object.is_scrollable());
    lv.edit(last).unwrap().delete().unwrap();
}
