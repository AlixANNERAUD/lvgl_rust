//! Handlers never get a view of an object whose constructors still run
//! (issue #131). The text area constructor creates its label while
//! `ta->label` is NULL (`lv_textarea.c:848-851`), and the label's
//! `CHILD_CREATED` bubbles to the screen: every route from that handler to
//! the text area must give `None`. The tests run with handles and in
//! views-only mode, where the crate's OBJ_ID hook logs the constructions too.

use lvgl_rust::{
    Display, DisplayCell, DrawBuf, DrawBuffers, Event, Flush, FlushRequest, Lvgl, LvglAccess, Obj,
    RenderMode, Session,
    enums::EventCode,
    sys,
    widgets::{Button, TextArea},
};
#[cfg(not(lvgl_rust_views_only))]
use lvgl_rust::{WidgetExt, widgets::Keyboard};
use std::sync::{Mutex, MutexGuard};
#[cfg(not(lvgl_rust_views_only))]
use std::{
    ptr,
    sync::atomic::{AtomicPtr, Ordering},
};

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
    // `Lvgl::screen_active` reads the default display.
    display.set_default(lv);
    display
}

/// What a handler on the screen reached, as addresses (`None`: refused).
#[derive(Debug, PartialEq)]
struct Seen {
    param: Option<usize>,
    target: Option<usize>,
    /// The parent of the parameter.
    parent: Option<usize>,
    /// The parent of the parameter, through a handle resolved in the event.
    parent_by_handle: Option<usize>,
    /// The children of the active screen, by index.
    walk: Vec<Option<usize>>,
}

static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

fn address(object: &Obj) -> usize {
    object.as_ptr() as usize
}

/// Reads every text area it reaches, as the code of the issue does: a view
/// of an incomplete one would read its NULL label.
fn read(object: &Obj) -> usize {
    if let Some(area) = object.downcast::<TextArea>() {
        let _ = area.get_current_char();
    }
    address(object)
}

fn record(event: &Event<'_>) {
    let lv = event.lv();
    let param = event.param_obj();
    let screen = lv.screen_active().unwrap();
    // Without handles, the route does not exist: the same as `parent`.
    #[cfg(lvgl_rust_views_only)]
    let parent_by_handle = param.and_then(Obj::parent).map(read);
    #[cfg(not(lvgl_rust_views_only))]
    let parent_by_handle = param
        .and_then(|param| param.handle().ok())
        .and_then(|handle| handle.get(lv).ok())
        .and_then(Obj::parent)
        .map(read);
    let seen = Seen {
        param: param.map(read),
        target: event.target().map(read),
        parent: param.and_then(Obj::parent).map(read),
        parent_by_handle,
        walk: (0..screen.get_child_count() as i32)
            .map(|index| screen.child(index).map(read))
            .collect(),
    };
    SEEN.lock().unwrap().push(seen);
}

fn take_seen() -> Vec<Seen> {
    std::mem::take(&mut *SEEN.lock().unwrap())
}

#[test]
fn no_route_reaches_a_text_area_before_its_constructor_returns() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    take_seen();
    let display = display(&mut lv);
    let screen = lv.screen_active().unwrap();
    let screen_address = address(screen);
    screen.on_fn(EventCode::CHILD_CREATED, record).unwrap();

    let area = TextArea::create(&mut lv.screen_active_mut().unwrap())
        .unwrap()
        .as_ptr();
    // SAFETY: under the token, a live text area.
    let label = unsafe { sys::lv_textarea_get_label(area) } as usize;
    let area = area as usize;
    assert_eq!(
        take_seen(),
        [
            // The label is complete; its parent, the text area, is not.
            Seen {
                param: Some(label),
                target: None,
                parent: None,
                parent_by_handle: None,
                walk: vec![None],
            },
            // The constructors of the text area have returned.
            Seen {
                param: Some(area),
                target: Some(screen_address),
                parent: Some(screen_address),
                parent_by_handle: Some(screen_address),
                walk: vec![Some(area)],
            },
        ]
    );

    // A widget without parts: nothing is hidden, and the text area, now
    // complete, is visible again.
    let button = address(Button::create(&mut lv.screen_active_mut().unwrap()).unwrap());
    assert_eq!(
        take_seen(),
        [Seen {
            param: Some(button),
            target: Some(screen_address),
            parent: Some(screen_address),
            parent_by_handle: Some(screen_address),
            walk: vec![Some(area), Some(button)],
        }]
    );

    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

/// Reads the children of the screen a `CLICKED` event is sent to.
fn walk(event: &Event<'_>) {
    let screen = event.current_target().unwrap();
    let seen = Seen {
        param: None,
        target: event.target().map(read),
        parent: None,
        parent_by_handle: None,
        walk: (0..screen.get_child_count() as i32)
            .map(|index| screen.child(index).map(read))
            .collect(),
    };
    SEEN.lock().unwrap().push(seen);
}

#[test]
fn objects_raw_code_creates_are_hidden_until_safe_code_runs_at_depth_zero() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    take_seen();
    let display = display(&mut lv);
    let screen = lv.screen_active().unwrap();
    let screen_address = address(screen);
    screen.on_fn(EventCode::CLICKED, walk).unwrap();
    let screen = screen.as_ptr();
    let click = || {
        // SAFETY: under the token, a live screen.
        unsafe {
            sys::lv_obj_send_event(
                screen,
                sys::lv_event_code_t_LV_EVENT_CLICKED,
                std::ptr::null_mut(),
            )
        };
    };

    // SAFETY: under the token, a live screen.
    let area = unsafe { sys::lv_textarea_create(screen) } as usize;
    // No safe code ran at depth 0 since the construction started: the crate
    // cannot tell that it finished.
    click();
    assert_eq!(
        take_seen(),
        [Seen {
            param: None,
            target: Some(screen_address),
            parent: None,
            parent_by_handle: None,
            walk: vec![None],
        }]
    );
    // A view at depth 0 proves that no constructor runs.
    let _ = lv.screen_active();
    click();
    assert_eq!(
        take_seen(),
        [Seen {
            param: None,
            target: Some(screen_address),
            parent: None,
            parent_by_handle: None,
            walk: vec![Some(area)],
        }]
    );

    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

/// The text area a keyboard types into, deleted by [`delete_watched`].
#[cfg(not(lvgl_rust_views_only))]
static WATCHED: AtomicPtr<sys::lv_obj_t> = AtomicPtr::new(ptr::null_mut());

/// A raw handler that deletes [`WATCHED`] once. It runs at depth 0, inside
/// LVGL: the crate's `DELETE` handler of the keyboard's text area then runs
/// inside the construction of another text area.
#[cfg(not(lvgl_rust_views_only))]
unsafe extern "C" fn delete_watched(_: *mut sys::lv_event_t) {
    let watched = WATCHED.swap(ptr::null_mut(), Ordering::SeqCst);
    if !watched.is_null() {
        // SAFETY: under the token, a live text area that no view refers to.
        unsafe { sys::lv_obj_delete(watched) };
    }
}

#[cfg(not(lvgl_rust_views_only))]
#[test]
fn a_crate_callback_inside_a_construction_keeps_the_object_hidden() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    take_seen();
    let display = display(&mut lv);
    let keyboard = Keyboard::create(&mut lv.screen_active_mut().unwrap())
        .unwrap()
        .handle()
        .unwrap();
    let watched = TextArea::create(&mut lv.screen_active_mut().unwrap())
        .unwrap()
        .handle()
        .unwrap();
    keyboard
        .get_mut(&mut lv)
        .unwrap()
        .set_textarea(Some(watched))
        .unwrap();
    WATCHED.store(watched.get(&lv).unwrap().as_ptr(), Ordering::SeqCst);
    let keyboard = keyboard.get(&lv).unwrap().as_ptr();
    let screen = lv.screen_active().unwrap();
    let screen_address = address(screen);
    // The raw handler runs first: the crate's handler sees the text area
    // after the keyboard forgot the deleted one.
    // SAFETY: under the token, a live screen; the handler has no data.
    let dsc = unsafe {
        sys::lv_obj_add_event_cb(
            screen.as_ptr(),
            Some(delete_watched),
            sys::lv_event_code_t_LV_EVENT_CHILD_CREATED,
            ptr::null_mut(),
        )
    };
    assert!(!dsc.is_null());
    screen.on_fn(EventCode::CHILD_CREATED, record).unwrap();

    let area = TextArea::create(&mut lv.screen_active_mut().unwrap())
        .unwrap()
        .as_ptr();
    // SAFETY: under the token, live objects.
    let (label, typed_into) = unsafe {
        (
            sys::lv_textarea_get_label(area) as usize,
            sys::lv_keyboard_get_textarea(keyboard),
        )
    };
    let (area, keyboard) = (area as usize, keyboard as usize);
    assert!(WATCHED.load(Ordering::SeqCst).is_null());
    assert!(typed_into.is_null());
    assert_eq!(
        take_seen(),
        [
            // The deletion ran in the first event, before this handler: the
            // text area under construction stays hidden.
            Seen {
                param: Some(label),
                target: None,
                parent: None,
                parent_by_handle: None,
                walk: vec![Some(keyboard), None],
            },
            Seen {
                param: Some(area),
                target: Some(screen_address),
                parent: Some(screen_address),
                parent_by_handle: Some(screen_address),
                walk: vec![Some(keyboard), Some(area)],
            },
        ]
    );

    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}
