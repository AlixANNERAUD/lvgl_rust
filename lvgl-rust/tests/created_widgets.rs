//! Tracking the widgets created on a display, as in
//! `documentation/how-to-guides/track-created-widgets.md`: keep the guide's
//! code in step with the `tracker` module. Raw calls create the widgets and
//! load the screens, as other components of an application would.
#![cfg(not(lvgl_rust_views_only))]

use lvgl_rust::{
    Display, DisplayCell, DrawBuf, DrawBuffers, Flush, FlushRequest, Lvgl, LvglAccess, RenderMode,
    Session, sys, tick_inc,
};
use std::sync::{Mutex, MutexGuard};

/// The code of the guide.
mod tracker {
    use lvgl_rust::{
        Display, DisplayEventCode, DisplaySub, Error, Handle, Lvgl, Obj, WidgetExt,
        enums::EventCode,
    };

    /// What the application does with each widget. The constructors of
    /// `widget` have run, but its create function can still add parts: read
    /// those later (see the pitfalls).
    pub trait Report: 'static {
        fn created(lv: &Lvgl, widget: &Obj);
    }

    /// The user flag that marks the screens and layers that are observed.
    /// Use another bit if your application uses this one.
    const OBSERVED: u32 = 0;

    /// Reports the widgets under `top` now, and the ones created later.
    /// Does nothing if `top` is observed already. Fails with
    /// [`Error::Busy`] if LVGL is sending an event to `top`, or if it may still
    /// be building a widget under `top`.
    pub fn observe<R: Report>(lv: &Lvgl, top: &Obj) -> Result<(), Error> {
        if top.get_user_flag(OBSERVED)? {
            return Ok(());
        }
        // Inside a handler, lvgl-rust hides the widgets whose constructors may
        // still run: `report_existing` would skip them.
        if !all_visible(top) {
            return Err(Error::Busy);
        }
        // `CHILD_CREATED` bubbles: this handler also sees the descendants.
        // Pass on the parameter, the new widget: its constructors have run.
        top.on(EventCode::CHILD_CREATED, |event| {
            if let Some(widget) = event.param_obj() {
                R::created(event.lv(), widget);
            }
        })?;
        top.set_user_flag(OBSERVED, true)?;
        report_existing::<R>(lv, top);
        Ok(())
    }

    /// Whether every descendant of `parent` has a view.
    fn all_visible(parent: &Obj) -> bool {
        (0..parent.get_child_count() as i32)
            .all(|index| parent.child(index).is_some_and(all_visible))
    }

    /// Reports every descendant of `parent`, parents first.
    fn report_existing<R: Report>(lv: &Lvgl, parent: &Obj) {
        let mut index = 0;
        while let Some(widget) = parent.child(index) {
            R::created(lv, widget);
            report_existing::<R>(lv, widget);
            index += 1;
        }
    }

    /// Observes the active screen and the bottom and top layers of `display`.
    /// Call it again after a screen was loaded with an animation: it skips
    /// what is observed already.
    pub fn synchronize<R: Report>(lv: &Lvgl, display: &Display) -> Result<(), Error> {
        let tops = [
            display.screen_active(lv),
            display.layer_bottom(lv),
            display.layer_top(lv),
        ];
        for top in tops.into_iter().flatten() {
            observe::<R>(lv, top)?;
        }
        Ok(())
    }

    /// Starts to track `display`: its layers and screens now, every screen
    /// that is loaded without an animation later.
    pub fn start<R: Report>(lv: &mut Lvgl, display: &Display) -> Result<DisplaySub, Error> {
        let subscription = display.on(lv, DisplayEventCode::SCREEN_LOAD_START, |event| {
            let Some(screen) = event.screen() else { return };
            // LVGL is sending to the display, not to the screen: `observe`
            // fails only if raw code loads a screen from one of its own
            // handlers, or if a widget on the screen may still be under
            // construction. The retry runs at the next drain.
            if observe::<R>(event.lv(), screen) == Err(Error::Busy) {
                if let Ok(handle) = screen.handle() {
                    let _ = event.lv().post(retry::<R>, handle);
                }
            }
        })?;
        if let Err(error) = synchronize::<R>(lv, display) {
            // Do not leave a handler that nothing can remove.
            let _ = subscription.remove(lv, display);
            return Err(error);
        }
        Ok(subscription)
    }

    fn retry<R: Report>(lv: &mut Lvgl, screen: Handle<Obj>) {
        if let Ok(screen) = screen.get(lv) {
            let _ = observe::<R>(lv, screen);
        }
    }
}

use tracker::Report;

/// Whether LVGL is initialized, under the lock.
static LOCK: Mutex<bool> = Mutex::new(false);

struct Guard(MutexGuard<'static, bool>);

// SAFETY: a guard of the mutex serializing every LVGL call of this process.
unsafe impl LvglAccess for Guard {}

fn guard() -> Guard {
    Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()))
}

/// The first test initializes LVGL, the others enter it.
fn session(guard: &mut Guard) -> Session<'_> {
    if !*guard.0 {
        *guard.0 = true;
        lvgl_rust::init(guard).unwrap()
    } else {
        Lvgl::enter(guard).unwrap()
    }
}

struct Panel;

impl Flush for Panel {
    fn flush(&mut self, _req: FlushRequest<'_>) {}
}

const BYTES: usize = 1024;
static BUFFER: DrawBuf<BYTES> = DrawBuf::new();
static CELL: DisplayCell<Panel> = DisplayCell::new();

fn display(lv: &mut Lvgl) -> Display {
    let display = Display::create(
        lv,
        &CELL,
        Panel,
        32,
        32,
        DrawBuffers::single(&BUFFER),
        RenderMode::Partial,
    )
    .unwrap();
    // New screens go to the default display.
    display.set_default(lv);
    display
}

/// What the reporter saw: the widgets, as addresses.
static SEEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());

struct Record;

impl Report for Record {
    fn created(_lv: &Lvgl, widget: &lvgl_rust::Obj) {
        SEEN.lock().unwrap().push(widget.as_ptr() as usize);
    }
}

fn take_seen() -> Vec<usize> {
    std::mem::take(&mut *SEEN.lock().unwrap())
}

type Raw = *mut sys::lv_obj_t;

fn address(object: Raw) -> usize {
    object as usize
}

/// A widget that another component creates.
fn create_in(parent: Raw) -> Raw {
    // SAFETY: under the token, a live parent.
    unsafe { sys::lv_obj_create(parent) }
}

fn new_screen() -> Raw {
    create_in(std::ptr::null_mut())
}

fn active(display: &Display) -> Raw {
    // SAFETY: under the token, a live display.
    unsafe { sys::lv_display_get_screen_active(display.as_ptr()) }
}

fn layer_top(display: &Display) -> Raw {
    // SAFETY: as above.
    unsafe { sys::lv_display_get_layer_top(display.as_ptr()) }
}

fn layer_bottom(display: &Display) -> Raw {
    // SAFETY: as above.
    unsafe { sys::lv_display_get_layer_bottom(display.as_ptr()) }
}

fn load(screen: Raw, anim: sys::lv_screen_load_anim_t, time: u32) {
    // SAFETY: under the token, a live screen.
    unsafe { sys::lv_screen_load_anim(screen, anim, time, 0, false) };
}

fn load_now(screen: Raw) {
    load(
        screen,
        sys::lv_screen_load_anim_t_LV_SCREEN_LOAD_ANIM_NONE,
        0,
    );
}

fn run(lv: &mut Lvgl, frames: u32) {
    for _ in 0..frames {
        tick_inc(40);
        lv.timer_handler();
    }
}

/// How many handlers `object` has.
fn handler_count(object: Raw) -> u32 {
    // SAFETY: under the token, a live object.
    unsafe { sys::lv_obj_get_event_count(object) }
}

#[test]
fn widgets_on_screens_and_layers_are_reported_before_and_after_the_start() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    take_seen();
    let display = display(&mut lv);
    let (screen, top, bottom) = (
        active(&display),
        layer_top(&display),
        layer_bottom(&display),
    );

    // Created before the start: reported by the start.
    let on_screen = create_in(screen);
    let on_top = create_in(top);
    let subscription = tracker::start::<Record>(&mut lv, &display).unwrap();
    assert_eq!(take_seen(), [address(on_screen), address(on_top),]);

    // After the start: the screen and the layers see their direct children.
    let on_bottom = create_in(bottom);
    let second = create_in(screen);
    assert_eq!(take_seen(), [address(on_bottom), address(second),]);

    // `CHILD_CREATED` bubbles: widgets nested at any depth are reported
    // too.
    let nested = create_in(on_screen);
    let deeper = create_in(nested);
    let in_layer = create_in(on_top);
    assert_eq!(
        take_seen(),
        [address(nested), address(deeper), address(in_layer),]
    );

    subscription.remove(&mut lv, &display).unwrap();
    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

#[test]
fn nested_widgets_that_exist_at_the_start_are_reported_parents_first() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    take_seen();
    let display = display(&mut lv);
    let screen = active(&display);
    let outer = create_in(screen);
    let inner = create_in(outer);
    let innermost = create_in(inner);
    let _subscription = tracker::start::<Record>(&mut lv, &display).unwrap();
    assert_eq!(
        take_seen(),
        [address(outer), address(inner), address(innermost),]
    );
    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

#[test]
fn screens_loaded_later_are_observed_once() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    take_seen();
    let display = display(&mut lv);
    let first = active(&display);
    let _subscription = tracker::start::<Record>(&mut lv, &display).unwrap();
    assert_eq!(handler_count(first), 1);

    // A screen that has a widget before its first load: the load start
    // reports it, and later widgets follow.
    let second = new_screen();
    let existing = create_in(second);
    assert_eq!(handler_count(second), 0);
    load_now(second);
    run(&mut lv, 2);
    assert_eq!(take_seen(), [address(existing)]);
    assert_eq!(handler_count(second), 1);
    let later = create_in(second);
    assert_eq!(take_seen(), [address(later)]);

    // Loaded again: no second handler, so no widget is reported twice.
    load_now(first);
    load_now(second);
    run(&mut lv, 2);
    assert_eq!(take_seen(), []);
    assert_eq!(handler_count(first), 1);
    assert_eq!(handler_count(second), 1);
    let again = create_in(second);
    assert_eq!(take_seen(), [address(again)]);

    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

#[test]
fn an_animated_load_needs_the_screen_to_be_observed_by_the_application() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    take_seen();
    let display = display(&mut lv);
    let _subscription = tracker::start::<Record>(&mut lv, &display).unwrap();

    // The display handler does not see an animated load: the screen has no
    // handler, and its widgets are not reported.
    let slow = new_screen();
    let missed = create_in(slow);
    load(
        slow,
        sys::lv_screen_load_anim_t_LV_SCREEN_LOAD_ANIM_MOVE_LEFT,
        100,
    );
    run(&mut lv, 6);
    assert_eq!(active(&display), slow);
    let also_missed = create_in(slow);
    assert_eq!(handler_count(slow), 0);
    assert_eq!(take_seen(), []);

    // `synchronize` catches up: it reports the widgets that exist and
    // observes the screen from now on.
    tracker::synchronize::<Record>(&lv, &display).unwrap();
    assert_eq!(take_seen(), [address(missed), address(also_missed),]);
    let seen = create_in(slow);
    assert_eq!(take_seen(), [address(seen)]);
    tracker::synchronize::<Record>(&lv, &display).unwrap();
    assert_eq!(take_seen(), []);
    assert_eq!(handler_count(slow), 1);

    // Observed when the application creates it: nothing is missed, with
    // the animation or without it.
    let owned = lv.create_screen().unwrap();
    let fast = owned.get(&lv).unwrap();
    tracker::observe::<Record>(&lv, fast).unwrap();
    let fast = fast.as_ptr();
    let early = create_in(fast);
    assert_eq!(take_seen(), [address(early)]);
    load(
        fast,
        sys::lv_screen_load_anim_t_LV_SCREEN_LOAD_ANIM_FADE_IN,
        100,
    );
    run(&mut lv, 6);
    let during = create_in(fast);
    assert_eq!(take_seen(), [address(during)]);
    assert_eq!(handler_count(fast), 1);

    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
    drop(owned);
}

#[test]
fn a_display_without_an_active_screen_is_tracked_through_its_layers_and_later_screens() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    take_seen();
    let display = display(&mut lv);
    let (screen, top) = (active(&display), layer_top(&display));
    let on_top = create_in(top);

    // LVGL clears the pointer of the active screen when raw code deletes it
    // (`lv_obj_tree.c:82-85`): `screen_active` gives `None`. The layers stay.
    // SAFETY: under the token, a live screen that no safe value owns.
    unsafe { sys::lv_obj_delete(screen) };
    assert_eq!(active(&display), std::ptr::null_mut());
    assert!(display.screen_active(&lv).is_none());
    assert!(display.layer_top(&lv).is_some());
    assert!(display.layer_bottom(&lv).is_some());

    // `synchronize` skips the missing screen and observes the layers.
    let _subscription = tracker::start::<Record>(&mut lv, &display).unwrap();
    assert_eq!(take_seen(), [address(on_top)]);
    assert_eq!(handler_count(top), 1);
    let later_on_top = create_in(top);
    assert_eq!(take_seen(), [address(later_on_top)]);

    // The first screen that is loaded is observed by the display handler.
    let next = new_screen();
    let existing = create_in(next);
    load_now(next);
    run(&mut lv, 2);
    assert_eq!(active(&display), next);
    assert_eq!(take_seen(), [address(existing)]);
    assert_eq!(handler_count(next), 1);

    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

// The layers cannot be deleted while their display lives, so the getters of
// a display never see a deleted layer: safe code refuses (`check_delete`), and
// raw code that deletes a layer leaves LVGL's pointer to it dangling, which
// is undefined behaviour before any getter runs. No test reaches that state.

/// What `Probe` saw for each widget it was given, in order: its address and,
/// if its parent is a text area, whether the label pointer of that text
/// area was still NULL.
static PROBED: Mutex<Vec<(usize, Option<bool>)>> = Mutex::new(Vec::new());

/// Reads the parent of each widget with a raw call, to show what state the
/// parent is in. A real `Report` does not do this (see the guide).
struct Probe;

impl Report for Probe {
    fn created(_lv: &Lvgl, widget: &lvgl_rust::Obj) {
        // SAFETY: under the token, a live widget and its live parent.
        let label_missing = unsafe {
            let parent = sys::lv_obj_get_parent(widget.as_ptr());
            (!parent.is_null() && sys::lv_obj_has_class(parent, &raw const sys::lv_textarea_class))
                .then(|| sys::lv_textarea_get_label(parent).is_null())
        };
        PROBED
            .lock()
            .unwrap()
            .push((widget.as_ptr() as usize, label_missing));
    }
}

#[test]
fn a_part_created_by_a_constructor_is_reported_while_its_parent_is_incomplete() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    PROBED.lock().unwrap().clear();
    let display = display(&mut lv);
    let screen = active(&display);
    let _subscription = tracker::start::<Probe>(&mut lv, &display).unwrap();

    // SAFETY: under the token, a live screen.
    let area = unsafe { sys::lv_textarea_create(screen) };
    // SAFETY: under the token, a live text area.
    let label = unsafe { sys::lv_textarea_get_label(area) };
    assert!(!label.is_null());

    // The constructor of the text area created its label: LVGL reported the
    // label first, while `ta->label` was still NULL, and the text area when
    // the constructor ended. The tracker gave `created` the new widget
    // only, so it read nothing from the incomplete text area.
    let probed = std::mem::take(&mut *PROBED.lock().unwrap());
    assert_eq!(
        probed,
        [(address(label), Some(true)), (address(area), None)]
    );
    // Afterwards the text area is complete.
    // SAFETY: as above.
    assert_eq!(unsafe { sys::lv_textarea_get_label(area) }, label);

    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

/// Raw handler: loads the screen it was sent to, from inside the send.
unsafe extern "C" fn load_target(e: *mut sys::lv_event_t) {
    // SAFETY: a live event, during its dispatch.
    unsafe { sys::lv_screen_load(sys::lv_event_get_target_obj(e)) };
}

#[test]
fn a_screen_loaded_while_it_receives_an_event_is_observed_at_the_next_drain() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    take_seen();
    let display = display(&mut lv);
    let _subscription = tracker::start::<Record>(&mut lv, &display).unwrap();

    let screen = new_screen();
    let existing = create_in(screen);
    // SAFETY: under the token, a live screen.
    unsafe {
        sys::lv_obj_add_event_cb(
            screen,
            Some(load_target),
            sys::lv_event_code_t_LV_EVENT_CLICKED,
            std::ptr::null_mut(),
        );
        sys::lv_obj_send_event(
            screen,
            sys::lv_event_code_t_LV_EVENT_CLICKED,
            std::ptr::null_mut(),
        );
    }
    // LVGL is sending to the screen's handlers, so the display handler may
    // not add one: it asked for a retry.
    assert_eq!(active(&display), screen);
    assert_eq!(handler_count(screen), 1);
    assert_eq!(take_seen(), []);

    run(&mut lv, 1);
    assert_eq!(handler_count(screen), 2);
    assert_eq!(take_seen(), [address(existing)]);
    let later = create_in(screen);
    assert_eq!(take_seen(), [address(later)]);

    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

#[test]
fn a_screen_loaded_after_raw_code_created_a_widget_on_it_is_observed_at_the_next_drain() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    take_seen();
    let display = display(&mut lv);
    let _subscription = tracker::start::<Record>(&mut lv, &display).unwrap();
    take_seen();

    let screen = new_screen();
    // SAFETY: under the token, a live screen.
    let button = unsafe { sys::lv_button_create(screen) };
    // No lvgl-rust call ran outside a handler since the button's construction
    // started: the display handler cannot tell that it finished, so it sees
    // no view of the button and asks for a retry.
    load_now(screen);
    assert_eq!(active(&display), screen);
    assert_eq!(handler_count(screen), 0);
    assert_eq!(take_seen(), []);

    run(&mut lv, 1);
    assert_eq!(handler_count(screen), 1);
    assert_eq!(take_seen(), [address(button)]);
    let later = create_in(screen);
    assert_eq!(take_seen(), [address(later)]);

    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}
