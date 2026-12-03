//! Display event handlers (`Display::on`, `on_with`, `on_boxed`): which
//! events reach them, what `screen` checks, and what happens when handlers
//! are removed or the display is deleted. Raw calls create and load the
//! screens, so the same file runs with and without handles.

use lvgl_rust::{
    Display, DisplayCell, DisplayEvent, DisplayEventCode as Code, DrawBuf, DrawBuffers, Error,
    Flush, FlushRequest, Lvgl, LvglAccess, RenderMode, Session, sys, tick_inc,
};
#[cfg(feature = "heap")]
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};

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
static BUFFER_A: DrawBuf<BYTES> = DrawBuf::new();
static BUFFER_B: DrawBuf<BYTES> = DrawBuf::new();
static CELL_A: DisplayCell<Panel> = DisplayCell::new();
static CELL_B: DisplayCell<Panel> = DisplayCell::new();

fn display(
    lv: &mut Lvgl,
    cell: &'static DisplayCell<Panel>,
    buffer: &'static DrawBuf<BYTES>,
) -> Display {
    let display = Display::create(
        lv,
        cell,
        Panel,
        32,
        32,
        DrawBuffers::single(buffer),
        RenderMode::Partial,
    )
    .unwrap();
    // New screens go to the default display.
    display.set_default(lv);
    display
}

/// What a handler saw: the tag, the code and the address of the screen
/// (`None` if `screen` refused or the code has none).
type Seen = (u32, Code, Option<usize>);

static LOG: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

fn log(tag: u32, event: &DisplayEvent<'_>) {
    // The handler has shared access: a view of the active screen is fine.
    let _ = event.lv().screen_active();
    let screen = event.screen().map(|s| s.as_ptr() as usize);
    LOG.lock().unwrap().push((tag, event.code(), screen));
}

fn untagged(event: &DisplayEvent<'_>) {
    log(0, event);
}

fn tagged(event: &DisplayEvent<'_>, tag: u32) {
    log(tag, event);
}

fn take_log() -> Vec<Seen> {
    std::mem::take(&mut *LOG.lock().unwrap())
}

/// Drops of the `Probe`s that the test closures capture.
#[cfg(feature = "heap")]
static DROPS: AtomicU32 = AtomicU32::new(0);

/// A closure value whose drop is counted.
#[cfg(feature = "heap")]
struct Probe(&'static AtomicU32);

#[cfg(feature = "heap")]
impl Drop for Probe {
    fn drop(&mut self) {
        self.0.fetch_add(1, Relaxed);
    }
}

fn screen_of(display: &Display) -> usize {
    // SAFETY: under the token, a live display.
    unsafe { sys::lv_display_get_screen_active(display.as_ptr()) as usize }
}

/// A new screen on the default display.
fn new_screen() -> *mut sys::lv_obj_t {
    // SAFETY: under the token.
    unsafe { sys::lv_obj_create(std::ptr::null_mut()) }
}

fn load(screen: *mut sys::lv_obj_t, anim: sys::lv_screen_load_anim_t, time: u32) {
    // SAFETY: under the token, a live screen.
    unsafe { sys::lv_screen_load_anim(screen, anim, time, 0, false) };
}

fn load_now(screen: *mut sys::lv_obj_t) {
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

#[test]
fn an_immediate_load_reaches_the_display_in_order() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    take_log();
    let display = display(&mut lv, &CELL_A, &BUFFER_A);
    let _sub = display.on(&mut lv, Code::ALL, untagged).unwrap();
    run(&mut lv, 3);

    let old = screen_of(&display);
    let new = new_screen();
    load_now(new);
    run(&mut lv, 3);
    let new = new as usize;
    // Refresh and rendering codes reach the display too: only the codes of
    // `display_handler_allowed` reach the handler.
    assert_eq!(
        take_log(),
        [
            (0, Code::SCREEN_UNLOAD_START, Some(old)),
            (0, Code::SCREEN_LOAD_START, Some(new)),
            (0, Code::SCREEN_LOADED, Some(new)),
            (0, Code::SCREEN_UNLOADED, Some(old)),
        ]
    );

    // An animated load sends the codes to the screens only.
    let slow = new_screen();
    load(
        slow,
        sys::lv_screen_load_anim_t_LV_SCREEN_LOAD_ANIM_MOVE_LEFT,
        100,
    );
    run(&mut lv, 6);
    assert_eq!(screen_of(&display), slow as usize);
    assert_eq!(take_log(), []);

    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

#[test]
fn removed_handlers_stop_and_boxed_closures_are_dropped() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    take_log();
    let display = display(&mut lv, &CELL_A, &BUFFER_A);
    let plain = display
        .on_with(&mut lv, Code::SCREEN_LOADED, 7, tagged)
        .unwrap();
    // The second handler is a boxed closure with `heap`, else a plain one.
    #[cfg(feature = "heap")]
    let other = {
        DROPS.store(0, Relaxed);
        let probe = Probe(&DROPS);
        display
            .on_boxed(&mut lv, Code::SCREEN_LOADED, move |event| {
                let _ = &probe;
                log(8, event);
            })
            .unwrap()
    };
    #[cfg(not(feature = "heap"))]
    let other = display
        .on_with(&mut lv, Code::SCREEN_LOADED, 8, tagged)
        .unwrap();

    let first = new_screen();
    load_now(first);
    let first = first as usize;
    assert_eq!(
        take_log(),
        [
            (7, Code::SCREEN_LOADED, Some(first)),
            (8, Code::SCREEN_LOADED, Some(first)),
        ]
    );

    plain.remove(&mut lv, &display).unwrap();
    let second = new_screen();
    load_now(second);
    assert_eq!(
        take_log(),
        [(8, Code::SCREEN_LOADED, Some(second as usize))]
    );

    // Removing a boxed handler drops its closure at once.
    #[cfg(feature = "heap")]
    assert_eq!(DROPS.load(Relaxed), 0);
    other.remove(&mut lv, &display).unwrap();
    #[cfg(feature = "heap")]
    assert_eq!(DROPS.load(Relaxed), 1);
    let third = new_screen();
    load_now(third);
    assert_eq!(take_log(), []);
    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();
    #[cfg(feature = "heap")]
    assert_eq!(DROPS.load(Relaxed), 1);
}

#[test]
fn deleting_the_display_sends_delete_once() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    take_log();
    let display = display(&mut lv, &CELL_A, &BUFFER_A);
    let plain = display.on(&mut lv, Code::DELETE, untagged).unwrap();
    // A boxed closure is dropped by that `DELETE`, once.
    #[cfg(feature = "heap")]
    let boxed = {
        DROPS.store(0, Relaxed);
        let probe = Probe(&DROPS);
        display
            .on_boxed(&mut lv, Code::DELETE, move |event| {
                let _ = &probe;
                log(8, event);
            })
            .unwrap()
    };
    // Screens and layers go after the display's own `DELETE`.
    new_screen();
    display.try_delete(&mut lv).map_err(|e| e.1).unwrap();

    // `DELETE` has no screen. The handlers see it once and are gone.
    #[cfg_attr(not(feature = "heap"), allow(unused_mut))]
    let mut expected = vec![(0, Code::DELETE, None)];
    #[cfg(feature = "heap")]
    expected.push((8, Code::DELETE, None));
    assert_eq!(take_log(), expected);
    #[cfg(feature = "heap")]
    assert_eq!(DROPS.load(Relaxed), 1);
    // The blocks are freed at the next drain.
    run(&mut lv, 1);

    // The subscriptions outlive the display: removing them reports it.
    let other = display_b(&mut lv);
    assert_eq!(plain.remove(&mut lv, &other).err(), Some(Error::Dead));
    #[cfg(feature = "heap")]
    {
        assert_eq!(boxed.remove(&mut lv, &other).err(), Some(Error::Dead));
        assert_eq!(DROPS.load(Relaxed), 1);
    }
    other.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

fn display_b(lv: &mut Lvgl) -> Display {
    display(lv, &CELL_B, &BUFFER_B)
}

#[test]
fn a_subscription_never_removes_a_handler_of_another_display() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    take_log();
    let old = display(&mut lv, &CELL_A, &BUFFER_A);
    let stale = old
        .on_with(&mut lv, Code::SCREEN_LOADED, 1, tagged)
        .unwrap();
    old.try_delete(&mut lv).map_err(|e| e.1).unwrap();

    // The same cell, most likely the same address for LVGL's display.
    let new = display(&mut lv, &CELL_A, &BUFFER_A);
    let current = new
        .on_with(&mut lv, Code::SCREEN_LOADED, 2, tagged)
        .unwrap();
    assert_eq!(stale.remove(&mut lv, &new).err(), Some(Error::Dead));

    // A live display that is not the subscription's.
    let third = display_b(&mut lv);
    assert_eq!(current.remove(&mut lv, &third).err(), Some(Error::Dead));
    new.set_default(&mut lv);

    // Neither refusal removed the handler of `new`.
    let screen = new_screen();
    load_now(screen);
    assert_eq!(
        take_log(),
        [(2, Code::SCREEN_LOADED, Some(screen as usize))]
    );

    third.try_delete(&mut lv).map_err(|e| e.1).unwrap();
    new.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

#[test]
fn screen_checks_the_parameter_a_raw_sender_passes() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    take_log();
    let first = display(&mut lv, &CELL_A, &BUFFER_A);
    let second = display(&mut lv, &CELL_B, &BUFFER_B);
    first.set_default(&mut lv);
    let _sub = first.on(&mut lv, Code::ALL, untagged).unwrap();

    let own = screen_of(&first);
    let foreign = screen_of(&second);
    let gone = new_screen();
    // SAFETY: under the token, live objects.
    unsafe { sys::lv_obj_delete(gone) };
    // SAFETY: under the token, a live display.
    let layer = unsafe { sys::lv_display_get_layer_top(first.as_ptr()) } as usize;

    let send = |code: sys::lv_event_code_t, param: usize| {
        // SAFETY: under the token. The parameter is never read by LVGL; the
        // handler under test must not read it before checking it.
        unsafe {
            sys::lv_display_send_event(
                first.as_ptr(),
                code,
                std::ptr::without_provenance_mut(param),
            )
        };
    };
    let loaded = sys::lv_event_code_t_LV_EVENT_SCREEN_LOADED;
    send(loaded, own);
    send(loaded, foreign);
    send(loaded, gone as usize);
    send(loaded, 0x1000);
    send(loaded, 0);
    send(loaded, layer);
    // The parameter of `DELETE` is no screen, and it is no object either.
    send(sys::lv_event_code_t_LV_EVENT_DELETE, own);
    // Codes outside the set never reach the handler.
    send(sys::lv_event_code_t_LV_EVENT_REFR_START, own);
    send(sys::lv_event_code_t_LV_EVENT_VSYNC, 0);

    assert_eq!(
        take_log(),
        [
            (0, Code::SCREEN_LOADED, Some(own)),
            (0, Code::SCREEN_LOADED, None),
            (0, Code::SCREEN_LOADED, None),
            (0, Code::SCREEN_LOADED, None),
            (0, Code::SCREEN_LOADED, None),
            // A layer is an object of the display without a parent.
            (0, Code::SCREEN_LOADED, Some(layer)),
            (0, Code::DELETE, None),
        ]
    );
    // The `DELETE` above was a fake: the display is intact.
    second.try_delete(&mut lv).map_err(|e| e.1).unwrap();
    first.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}

/// What a handler could do with the object it got as the screen: the result
/// of `clean_later` on it, and of `delete_later` on its first child.
#[cfg(not(lvgl_rust_views_only))]
type Refusals = (Result<(), Error>, Option<Result<(), Error>>);

#[cfg(not(lvgl_rust_views_only))]
static REFUSALS: Mutex<Vec<Refusals>> = Mutex::new(Vec::new());

#[cfg(not(lvgl_rust_views_only))]
fn try_to_delete_under_the_screen(event: &DisplayEvent<'_>) {
    if let Some(screen) = event.screen() {
        let child = screen.child(0).map(|child| child.delete_later());
        REFUSALS.lock().unwrap().push((screen.clean_later(), child));
    }
}

/// A raw sender can pass the system layer as the screen, since `disp->screens`
/// holds the layers (created at `lv_display.c:156-159`). The handler gets a view of it, and the
/// structural checks refuse to delete or clean what LVGL points to.
#[test]
#[cfg(not(lvgl_rust_views_only))]
fn the_system_layer_a_raw_sender_passes_cannot_be_cleaned_or_emptied() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let first = display(&mut lv, &CELL_A, &BUFFER_A);
    let _sub = first
        .on(&mut lv, Code::SCREEN_LOADED, try_to_delete_under_the_screen)
        .unwrap();
    // SAFETY: under the token, a live display. A label stands for a monitor
    // label (`lv_sysmon.c:107`): a child of the system layer.
    let (layer, label) = unsafe {
        let layer = sys::lv_display_get_layer_sys(first.as_ptr());
        (layer, sys::lv_label_create(layer))
    };
    // Outside handlers, lvgl-rust learns that the raw label is complete; a
    // handler would not see it as a child before.
    assert!(lv.layer_sys().is_some());
    // SAFETY: as above; the parameter is a live object of the display.
    unsafe {
        sys::lv_display_send_event(
            first.as_ptr(),
            sys::lv_event_code_t_LV_EVENT_SCREEN_LOADED,
            layer.cast(),
        )
    };
    assert_eq!(
        std::mem::take(&mut *REFUSALS.lock().unwrap()),
        [(Err(Error::Internal), Some(Err(Error::Internal)))]
    );
    // SAFETY: under the token, a live object.
    assert_eq!(unsafe { sys::lv_obj_get_child_count(layer) }, 1);
    unsafe { sys::lv_obj_delete(label) };
    first.try_delete(&mut lv).map_err(|e| e.1).unwrap();
}
