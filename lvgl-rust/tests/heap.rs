//! Closures on LVGL's heap (`--features heap`).
#![cfg(all(feature = "heap", not(lvgl_rust_views_only)))]

use lvgl_rust::{Error, Lvgl, LvglAccess, Obj, Session, enums::EventCode, sys, tick_inc};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicU32, Ordering::Relaxed},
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

fn send(object: &Obj, code: EventCode) {
    // SAFETY: session held, live object; no param.
    unsafe { sys::lv_obj_send_event(object.as_ptr(), code.bits() as _, core::ptr::null_mut()) };
}

#[test]
fn boxed_handlers_live_until_their_object_is_deleted() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let counter = Arc::new(AtomicU32::new(0));
    let mut screen = lv.screen_active_mut().unwrap();
    let object = Obj::create(&mut screen).unwrap();
    let mine = counter.clone();
    object
        .on_boxed(EventCode::CLICKED, move |_| {
            mine.fetch_add(1, Relaxed);
        })
        .unwrap();
    // A more aligned capture than the heap guarantees.
    #[repr(align(32))]
    struct Aligned(u8);
    let aligned = Aligned(7);
    object
        .on_boxed(EventCode::CLICKED, move |_| {
            assert_eq!((&raw const aligned).addr() % 32, 0);
            assert_eq!(aligned.0, 7);
        })
        .unwrap();
    assert_eq!(Arc::strong_count(&counter), 2);
    send(object, EventCode::CLICKED);
    send(object, EventCode::PRESSED); // another code: not called
    assert_eq!(counter.load(Relaxed), 1);
    lv.edit(|lv| lv.screen_active()?.child(-1))
        .unwrap()
        .delete()
        .unwrap();
    // The closure was dropped with its object.
    assert_eq!(Arc::strong_count(&counter), 1);
}

#[test]
fn boxed_timers_drop_their_closure_with_the_timer() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let counter = Arc::new(AtomicU32::new(0));
    let mine = counter.clone();
    let timer = lv
        .timer_boxed(10, move |_| {
            mine.fetch_add(1, Relaxed);
        })
        .unwrap();
    tick_inc(10);
    lv.timer_handler();
    assert_eq!(counter.load(Relaxed), 1);
    assert_eq!(Arc::strong_count(&counter), 2);
    drop(timer);
    lv.timer_handler();
    assert_eq!(Arc::strong_count(&counter), 1);
}

/// A closure capture whose drop panics (once, so that the unwinding that
/// follows does not abort).
struct Bomb(Arc<AtomicU32>);

impl Drop for Bomb {
    fn drop(&mut self) {
        self.0.fetch_add(1, Relaxed);
        if !std::thread::panicking() {
            panic!("the drop of a boxed timer closure panics");
        }
    }
}

/// A boxed timer whose closure panics in its drop, deleted by the drain. The
/// panic reaches the caller of `timer_handler`, which catches it. The slot
/// of the timer must be settled by then: a slot that still pointed to the
/// deleted timer would make the next drain read its user data and delete it
/// again.
#[test]
#[cfg_attr(panic = "abort", ignore)]
fn a_boxed_timer_whose_closure_panics_in_drop_is_deleted_once() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let drops = Arc::new(AtomicU32::new(0));
    let bomb = Bomb(drops.clone());
    let timer = lv
        .timer_boxed(10, move |_| {
            let _ = &bomb;
        })
        .unwrap();
    let handle = timer.handle();
    drop(timer);
    let caught = catch_unwind(AssertUnwindSafe(|| lv.timer_handler()));
    assert!(caught.is_err());
    assert_eq!(drops.load(Relaxed), 1);
    // The closure is gone, the capture is released and the handle is dead.
    assert_eq!(Arc::strong_count(&drops), 1);
    assert_eq!(handle.pause(&lv), Err(Error::Dead));
    // The next drains neither read the freed timer nor delete it again.
    tick_inc(10);
    lv.timer_handler();
    tick_inc(10);
    lv.timer_handler();
    assert_eq!(drops.load(Relaxed), 1);
    // The slot is free: a new boxed timer works.
    let ticks = Arc::new(AtomicU32::new(0));
    let mine = ticks.clone();
    let timer = lv
        .timer_boxed(10, move |_| {
            mine.fetch_add(1, Relaxed);
        })
        .unwrap();
    tick_inc(10);
    lv.timer_handler();
    assert_eq!(ticks.load(Relaxed), 1);
    drop(timer);
    lv.timer_handler();
    assert_eq!(Arc::strong_count(&ticks), 1);
}

/// A boxed timer whose closure panics in its drop, dropped with no session.
/// The drain of `Lvgl::enter` deletes it, and safe code catches the panic
/// around `Lvgl::enter`. The call must leave no session marked as entered,
/// and the timer must be gone.
#[test]
#[cfg_attr(panic = "abort", ignore)]
fn a_panic_in_the_boxed_timer_drop_of_enter_leaves_no_session_marked_as_entered() {
    let mut guard = guard();
    let drops = Arc::new(AtomicU32::new(0));
    let (timer, handle) = {
        let lv = session(&mut guard);
        let bomb = Bomb(drops.clone());
        let timer = lv
            .timer_boxed(10, move |_| {
                let _ = &bomb;
            })
            .unwrap();
        let handle = timer.handle();
        (timer, handle)
    };
    drop(timer);
    let caught = catch_unwind(AssertUnwindSafe(|| Lvgl::enter(&mut guard).map(|_| ())));
    assert!(caught.is_err());
    assert_eq!(drops.load(Relaxed), 1);
    let mut lv = Lvgl::enter(&mut guard).expect("the panic left the session marked as entered");
    assert_eq!(handle.pause(&lv), Err(Error::Dead));
    assert_eq!(Arc::strong_count(&drops), 1);
    // Neither this drain nor the next one drops the closure again.
    tick_inc(10);
    lv.timer_handler();
    assert_eq!(drops.load(Relaxed), 1);
}

/// A panic that stops the drain in the middle of its scan must not hide the
/// requests that the scan did not reach. Two timers whose closures panic:
/// whatever the order of their slots, the second drain carries out the
/// request that the first one left.
#[test]
#[cfg_attr(panic = "abort", ignore)]
fn a_panic_in_the_drain_leaves_the_other_requests_for_the_next_drain() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let drops = Arc::new(AtomicU32::new(0));
    let mut timers = Vec::new();
    for _ in 0..2 {
        let bomb = Bomb(drops.clone());
        timers.push(
            lv.timer_boxed(10, move |_| {
                let _ = &bomb;
            })
            .unwrap(),
        );
    }
    drop(timers);
    assert!(catch_unwind(AssertUnwindSafe(|| lv.timer_handler())).is_err());
    assert_eq!(drops.load(Relaxed), 1);
    assert!(catch_unwind(AssertUnwindSafe(|| lv.timer_handler())).is_err());
    assert_eq!(drops.load(Relaxed), 2);
    assert_eq!(Arc::strong_count(&drops), 1);
    lv.timer_handler();
}

/// What the drop of a closure meets when it tries to start a session.
struct Intruder;

// SAFETY: test only. The drop runs while the test holds LVGL and, without
// the level that this test checks, could then start a second session.
unsafe impl LvglAccess for Intruder {}

static INTRUSIONS: AtomicU32 = AtomicU32::new(0);
static REFUSED: AtomicU32 = AtomicU32::new(0);

/// A closure capture that tries to start a session when it drops.
struct Probe;

impl Drop for Probe {
    fn drop(&mut self) {
        INTRUSIONS.fetch_add(1, Relaxed);
        if matches!(Lvgl::enter(&mut Intruder), Err(Error::Reentrant)) {
            REFUSED.fetch_add(1, Relaxed);
        }
    }
}

/// The closure of a boxed timer is application code. Raw code holds LVGL
/// without a session (`Lvgl::assume`), so only the callback level makes
/// `Lvgl::enter` fail in the drop.
#[test]
fn the_closure_of_a_boxed_timer_drops_inside_a_callback_level() {
    let mut guard = guard();
    let timer = {
        let lv = session(&mut guard);
        let probe = Probe;
        lv.timer_boxed(10, move |_| {
            let _ = &probe;
        })
        .unwrap()
    };
    drop(timer);
    // SAFETY: the guard serializes LVGL, no session is active and nothing
    // else touches LVGL meanwhile.
    unsafe { Lvgl::assume() }.timer_handler();
    assert_eq!(INTRUSIONS.load(Relaxed), 1);
    assert_eq!(REFUSED.load(Relaxed), 1);
    // The level was left: a session starts again.
    drop(Lvgl::enter(&mut guard).unwrap());
}

/// DELETE handler sending READY to the object's parent, which trickles it
/// back down to the object while LVGL still holds its handlers (safe code
/// can do the same: `set_event_trickle(true)` on the parent, then
/// `Obj::send_event(SafeEventCode::READY)` through a handle).
unsafe extern "C" fn send_to_parent(e: *mut sys::lv_event_t) {
    // SAFETY: a live event of a live object, under the session.
    unsafe {
        let object = sys::lv_event_get_current_target(e).cast::<sys::lv_obj_t>();
        let parent = sys::lv_obj_get_parent(object);
        sys::lv_obj_send_event(
            parent,
            sys::lv_event_code_t_LV_EVENT_READY,
            core::ptr::null_mut(),
        );
    }
}

#[test]
fn boxed_handlers_ignore_events_trickled_after_delete() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    Obj::create(&mut lv.screen_active_mut().unwrap()).unwrap();
    let mut parent = lv.edit(|lv| lv.screen_active()?.child(-1)).unwrap();
    parent.view().set_event_trickle(true);
    let child = Obj::create(&mut parent).unwrap();
    let counter = Arc::new(AtomicU32::new(0));
    let mine = counter.clone();
    child
        .on_boxed(EventCode::READY, move |_| {
            mine.fetch_add(1, Relaxed);
        })
        .unwrap();
    // SAFETY: session held, live object; the callback needs no data.
    unsafe {
        sys::lv_obj_add_event_cb(
            child.as_ptr(),
            Some(send_to_parent),
            sys::lv_event_code_t_LV_EVENT_DELETE,
            core::ptr::null_mut(),
        )
    };
    let parent = lv.screen_active().unwrap().child(-1).unwrap();
    send(parent, EventCode::READY);
    assert_eq!(counter.load(Relaxed), 1);
    lv.edit(|lv| lv.screen_active()?.child(-1)?.child(0))
        .unwrap()
        .delete()
        .unwrap();
    // The closure was dropped at DELETE and not called again; its block
    // waited for the drain (AddressSanitizer checks the order).
    assert_eq!(counter.load(Relaxed), 1);
    assert_eq!(Arc::strong_count(&counter), 1);
    lv.edit(|lv| lv.screen_active()?.child(-1))
        .unwrap()
        .delete()
        .unwrap();
}
