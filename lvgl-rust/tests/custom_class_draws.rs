//! Draw functions of custom classes (`ClassOptions::on_draw`) against
//! LVGL's refresh: the codes, the layer and the area they see, the state
//! of the object, raw drawing into the layer, the order against the base
//! class, a subclass and the handlers, events sent without a layer, and
//! the deletion of an ancestor. No test uses handles: everything also runs
//! in views-only mode.

use lvgl_rust::{
    ClassOptions, CustomClass, DrawEvent, Lvgl, LvglAccess, Obj, QueryEvent, Session, custom_class,
    enums::{EventCode, QueryCode, SafeEventCode},
    sys,
};
use std::{
    cell::Cell,
    mem::MaybeUninit,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
};

static LOCK: Mutex<bool> = Mutex::new(false);

struct Guard(MutexGuard<'static, bool>);

// SAFETY: a guard of the mutex serializing every test's LVGL calls.
unsafe impl LvglAccess for Guard {}

fn guard() -> Guard {
    Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()))
}

const WIDTH: usize = 240;
const HEIGHT: usize = 160;

/// A draw buffer for the whole screen, at up to 32 bits a pixel: LVGL
/// draws each object once per refresh.
#[repr(C, align(64))]
struct Buffer([u8; WIDTH * HEIGHT * 4]);
static mut BUFFER: Buffer = Buffer([0; WIDTH * HEIGHT * 4]);

/// The pixels LVGL flushed, at up to 4 bytes each.
static FRAME: Mutex<[u8; WIDTH * HEIGHT * 4]> = Mutex::new([0; WIDTH * HEIGHT * 4]);
static FLUSHES: AtomicU32 = AtomicU32::new(0);

/// The bytes of one pixel in the display's color format.
fn pixel_size() -> usize {
    // SAFETY: session held by the caller; the default display exists.
    unsafe {
        let format = sys::lv_display_get_color_format(sys::lv_display_get_default());
        sys::lv_color_format_get_size(format).into()
    }
}

/// Copies the area LVGL rendered into `FRAME`.
unsafe extern "C" fn flush(
    display: *mut sys::lv_display_t,
    area: *const sys::lv_area_t,
    pixels: *mut u8,
) {
    // SAFETY: called by LVGL for this display, with the rendered area and
    // its pixels.
    unsafe {
        let area = *area;
        let format = sys::lv_display_get_color_format(display);
        let size = usize::from(sys::lv_color_format_get_size(format));
        let width = (area.x2 - area.x1 + 1) as usize;
        let stride = sys::lv_draw_buf_width_to_stride(width as u32, format) as usize;
        let mut frame = FRAME.lock().unwrap();
        for y in area.y1..=area.y2 {
            let row = pixels.add((y - area.y1) as usize * stride);
            let start = (y as usize * WIDTH + area.x1 as usize) * size;
            let out = &mut frame[start..start + width * size];
            out.copy_from_slice(core::slice::from_raw_parts(row, width * size));
        }
        FLUSHES.fetch_add(1, Relaxed);
        sys::lv_display_flush_ready(display);
    }
}

fn session(guard: &mut Guard) -> Session<'_> {
    if !*guard.0 {
        *guard.0 = true;
        let lv = lvgl_rust::init(guard).unwrap();
        // SAFETY: session held; the buffer is static and only LVGL uses it.
        unsafe {
            let display = sys::lv_display_create(WIDTH as i32, HEIGHT as i32);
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

/// Redraws the whole active screen now.
fn render(_: &mut Lvgl) {
    let before = FLUSHES.load(Relaxed);
    // SAFETY: session held (the caller's `&mut Lvgl`).
    unsafe {
        sys::lv_obj_invalidate(sys::lv_screen_active());
        sys::lv_refr_now(core::ptr::null_mut());
    }
    assert!(FLUSHES.load(Relaxed) > before);
}

/// The color bytes of the pixel at (`x`, `y`) of the last frame (the
/// alpha or padding byte of a 32-bit format left out).
fn pixel(x: i32, y: i32) -> Vec<u8> {
    let size = pixel_size();
    let start = (y as usize * WIDTH + x as usize) * size;
    FRAME.lock().unwrap()[start..start + size.min(3)].to_vec()
}

/// The color bytes of `color` in the display's color format, as `pixel`
/// gives them.
fn bytes_of(color: sys::lv_color_t) -> Vec<u8> {
    // SAFETY: plain conversions.
    match pixel_size() {
        2 => unsafe { sys::lv_color_to_u16(color) }
            .to_le_bytes()
            .to_vec(),
        size => {
            let c = unsafe { sys::lv_color_to_32(color, 255) };
            [c.blue, c.green, c.red][..size.min(3)].to_vec()
        }
    }
}

/// The last child of the active screen.
fn last(lv: &Lvgl) -> Option<&Obj> {
    lv.screen_active()?.child(-1)
}

fn delete_last(lv: &mut Lvgl) {
    lv.edit(last).unwrap().delete().unwrap();
}

fn area(object: *mut sys::lv_obj_t) -> sys::lv_area_t {
    let mut area = MaybeUninit::uninit();
    // SAFETY: session held by the caller, a live object.
    unsafe {
        sys::lv_obj_get_coords(object, area.as_mut_ptr());
        area.assume_init()
    }
}

/// A counter of calls that also orders the calls of one test.
static STEP: AtomicU32 = AtomicU32::new(0);

fn step() -> u32 {
    STEP.fetch_add(1, Relaxed) + 1
}

/// Fills `area` with `color` in the layer of `e`: raw drawing, which the
/// crate does not wrap yet.
fn fill<C: CustomClass>(e: &DrawEvent<'_, C>, color: sys::lv_color_t, area: sys::lv_area_t) {
    let mut descriptor = MaybeUninit::<sys::lv_draw_fill_dsc_t>::uninit();
    // SAFETY: `lv_draw_fill_dsc_init` writes every field. The layer is live
    // during the event; the descriptor holds no pointer, and LVGL copies it
    // into the task (`lv_draw_rect.c:94-96`).
    unsafe {
        sys::lv_draw_fill_dsc_init(descriptor.as_mut_ptr());
        let mut descriptor = descriptor.assume_init();
        descriptor.color = color;
        descriptor.opa = 255;
        sys::lv_draw_fill(e.layer().as_ptr(), &descriptor, &area);
    }
}

mod drawing {
    use super::*;

    /// The state of a `Swatch`: its color and how often it was drawn.
    pub struct Paint {
        pub color: Cell<sys::lv_color_t>,
        pub draws: Cell<u32>,
    }

    pub const RED: sys::lv_color_t = sys::lv_color_t {
        red: 255,
        green: 0,
        blue: 0,
    };
    pub const BLUE: sys::lv_color_t = sys::lv_color_t {
        red: 0,
        green: 0,
        blue: 255,
    };

    /// The codes the function saw, in order.
    static CODES: Mutex<Vec<EventCode>> = Mutex::new(Vec::new());
    static COORDS: Mutex<Option<sys::lv_area_t>> = Mutex::new(None);
    static CLIP: Mutex<Option<sys::lv_area_t>> = Mutex::new(None);
    static BUFFER_AREA: Mutex<Option<sys::lv_area_t>> = Mutex::new(None);
    static DRAW_STEP: AtomicU32 = AtomicU32::new(0);

    fn swatch_draw(e: &DrawEvent<'_, Swatch>) {
        CODES.lock().unwrap().push(e.code());
        if e.code() != EventCode::DRAW_MAIN {
            return;
        }
        DRAW_STEP.store(step(), Relaxed);
        let coords = e.coords();
        *COORDS.lock().unwrap() = Some(coords);
        *CLIP.lock().unwrap() = Some(e.layer().clip_area());
        *BUFFER_AREA.lock().unwrap() = Some(e.layer().buffer_area());
        let paint = e.state();
        paint.draws.set(paint.draws.get() + 1);
        // Inside the border of the base object.
        let inner = sys::lv_area_t {
            x1: coords.x1 + 4,
            y1: coords.y1 + 4,
            x2: coords.x2 - 4,
            y2: coords.y2 - 4,
        };
        fill(e, paint.color.get(), inner);
    }

    custom_class! {
        /// A rectangle drawn in the color of its state.
        pub struct Swatch: Obj { state: Paint } = ClassOptions::new(c"swatch").on_draw(swatch_draw);
    }

    fn new_swatch(lv: &mut Lvgl, color: sys::lv_color_t) -> *mut sys::lv_obj_t {
        let mut screen = lv.screen_active_mut().unwrap();
        let swatch = Swatch::create(
            &mut screen,
            Paint {
                color: Cell::new(color),
                draws: Cell::new(0),
            },
        )
        .unwrap();
        let object = swatch.as_ptr();
        // SAFETY: session held, a live object.
        unsafe {
            sys::lv_obj_set_pos(object, 20, 30);
            sys::lv_obj_set_size(object, 60, 40);
        }
        object
    }

    /// The extra draw size the first test asks for.
    const EXTRA: i32 = 9;

    #[test]
    fn the_function_draws_the_state_in_the_area_of_the_object() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let object = new_swatch(&mut lv, RED);
        // An extra draw size, so that the clip area differs from the object.
        // SAFETY: session held, a live object.
        unsafe {
            sys::lv_obj_set_ext_draw_size(object, EXTRA);
            sys::lv_obj_refresh_ext_draw_size(object);
        }
        CODES.lock().unwrap().clear();
        render(&mut lv);
        let codes = CODES.lock().unwrap().clone();
        // The six codes, in the order `lv_obj_redraw` sends them
        // (`lv_refr.c:131-133, 165-167`): the object has no child.
        assert_eq!(
            codes,
            [
                EventCode::DRAW_MAIN_BEGIN,
                EventCode::DRAW_MAIN,
                EventCode::DRAW_MAIN_END,
                EventCode::DRAW_POST_BEGIN,
                EventCode::DRAW_POST,
                EventCode::DRAW_POST_END,
            ]
        );
        let coords = COORDS.lock().unwrap().unwrap();
        let expected = area(object);
        let corners = |a: sys::lv_area_t| (a.x1, a.y1, a.x2, a.y2);
        assert_eq!(corners(coords), corners(expected));
        assert_eq!(corners(coords), (20, 30, 79, 69));
        // `lv_obj_redraw` limits the clip area to the object extended by its
        // extra draw size (`lv_refr.c:118-129`). The whole screen is
        // invalid, so the clip area is that extended area (the object is
        // far from the screen edges).
        // SAFETY: session held, a live object.
        let style_size = unsafe { sys::lv_obj_calculate_ext_draw_size(object, 0) };
        let extra = EXTRA.max(style_size);
        let clip = CLIP.lock().unwrap().unwrap();
        assert_eq!(
            corners(clip),
            (
                coords.x1 - extra,
                coords.y1 - extra,
                coords.x2 + extra,
                coords.y2 + extra
            )
        );
        // The buffer of the layer holds everything drawn into it: the clip
        // area, and so the object. It lies on the screen.
        let buffer = BUFFER_AREA.lock().unwrap().unwrap();
        assert!(buffer.x1 <= clip.x1 && buffer.y1 <= clip.y1);
        assert!(buffer.x2 >= clip.x2 && buffer.y2 >= clip.y2);
        assert!(buffer.x1 >= 0 && buffer.y1 >= 0);
        assert!(buffer.x2 < WIDTH as i32 && buffer.y2 < HEIGHT as i32);
        // The fill is drawn over the background of the base object.
        assert_eq!(pixel(50, 50), bytes_of(RED));
        assert_ne!(pixel(10, 10), bytes_of(RED));
        let swatch = last(&lv).unwrap().downcast::<Swatch>().unwrap();
        assert_eq!(swatch.state().draws.get(), 1);
        // A change of the state shows at the next drawing.
        swatch.state().color.set(BLUE);
        render(&mut lv);
        assert_eq!(pixel(50, 50), bytes_of(BLUE));
        let swatch = last(&lv).unwrap().downcast::<Swatch>().unwrap();
        assert_eq!(swatch.state().draws.get(), 2);
        delete_last(&mut lv);
    }

    static HANDLER_STEP: AtomicU32 = AtomicU32::new(0);

    #[test]
    fn the_function_runs_before_the_restricted_handlers_of_the_object() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        new_swatch(&mut lv, RED);
        last(&lv)
            .unwrap()
            .on_query(QueryCode::DRAW_MAIN, |_: &QueryEvent<'_>| {
                HANDLER_STEP.store(step(), Relaxed);
            })
            .unwrap();
        render(&mut lv);
        // The base class draws first, inside `lv_obj_event_base`, then the
        // function, then the handlers (`lv_obj_event.c:364-370`).
        assert!(DRAW_STEP.load(Relaxed) < HANDLER_STEP.load(Relaxed));
        delete_last(&mut lv);
    }

    #[test]
    fn the_function_skips_draw_events_without_a_layer() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        new_swatch(&mut lv, RED);
        CODES.lock().unwrap().clear();
        // Safe code sends these codes with a NULL parameter.
        let swatch = last(&lv).unwrap();
        swatch.send_event(SafeEventCode::DRAW_MAIN_BEGIN).unwrap();
        swatch.send_event(SafeEventCode::DRAW_POST_END).unwrap();
        assert!(CODES.lock().unwrap().is_empty());
        delete_last(&mut lv);
    }

    /// What a `Both` object ran for `DRAW_MAIN`, in order, and the codes its
    /// restricted function saw.
    static ORDER: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    static QUERIED: Mutex<Vec<EventCode>> = Mutex::new(Vec::new());

    fn both_draw(e: &DrawEvent<'_, Both>) {
        if e.code() == EventCode::DRAW_MAIN {
            ORDER.lock().unwrap().push("draw function");
        }
    }

    fn both_query(e: &QueryEvent<'_>) {
        QUERIED.lock().unwrap().push(e.code());
        if e.code() == EventCode::DRAW_MAIN {
            ORDER.lock().unwrap().push("restricted function");
        }
    }

    custom_class! {
        /// A class with a draw function and a restricted function.
        pub struct Both: Obj = ClassOptions::new(c"both").on_draw(both_draw).on_query(both_query);
    }

    #[test]
    fn the_draw_function_runs_before_the_restricted_function_of_its_class() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let object = {
            let mut screen = lv.screen_active_mut().unwrap();
            let both = Both::create(&mut screen).unwrap();
            let object = both.as_ptr();
            // SAFETY: session held, a live object.
            unsafe { sys::lv_obj_set_size(object, 60, 40) };
            object
        };
        last(&lv)
            .unwrap()
            .on_query(QueryCode::DRAW_MAIN, |_: &QueryEvent<'_>| {
                ORDER.lock().unwrap().push("handler");
            })
            .unwrap();
        ORDER.lock().unwrap().clear();
        QUERIED.lock().unwrap().clear();
        render(&mut lv);
        // The draw function, then the restricted function of the class, then
        // the handlers of the object (`lv_obj_event.c:364-370`).
        assert_eq!(
            *ORDER.lock().unwrap(),
            ["draw function", "restricted function", "handler"]
        );
        // The restricted function still sees the six draw codes, once each.
        let queried = QUERIED.lock().unwrap().clone();
        for code in [
            EventCode::DRAW_MAIN_BEGIN,
            EventCode::DRAW_MAIN,
            EventCode::DRAW_MAIN_END,
            EventCode::DRAW_POST_BEGIN,
            EventCode::DRAW_POST,
            EventCode::DRAW_POST_END,
        ] {
            assert_eq!(queried.iter().filter(|c| **c == code).count(), 1);
        }
        // A restricted code that is not a draw code reaches the restricted
        // function and not the draw function.
        ORDER.lock().unwrap().clear();
        QUERIED.lock().unwrap().clear();
        // SAFETY: session held, a live object.
        unsafe { sys::lv_obj_refresh_ext_draw_size(object) };
        assert!(
            QUERIED
                .lock()
                .unwrap()
                .contains(&EventCode::REFR_EXT_DRAW_SIZE)
        );
        assert!(ORDER.lock().unwrap().is_empty());
        delete_last(&mut lv);
    }

    static CHIP_CALLS: AtomicU32 = AtomicU32::new(0);
    static CHIP_STEP: AtomicU32 = AtomicU32::new(0);

    fn chip_draw(e: &DrawEvent<'_, Chip>) {
        if e.code() == EventCode::DRAW_MAIN {
            CHIP_CALLS.fetch_add(1, Relaxed);
            CHIP_STEP.store(step(), Relaxed);
            let coords = e.coords();
            // A small square over the fill of the base class.
            let corner = sys::lv_area_t {
                x1: coords.x1 + 8,
                y1: coords.y1 + 8,
                x2: coords.x1 + 15,
                y2: coords.y1 + 15,
            };
            fill(e, BLUE, corner);
        }
    }

    custom_class! {
        /// A swatch with a corner mark: a class without state over a class
        /// with state.
        pub struct Chip: Swatch = ClassOptions::new(c"chip").on_draw(chip_draw);
    }

    #[test]
    fn a_subclass_runs_the_function_of_its_base_first() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        {
            let mut screen = lv.screen_active_mut().unwrap();
            let paint = Paint {
                color: Cell::new(RED),
                draws: Cell::new(0),
            };
            let object = Chip::create_with(&mut screen, paint).unwrap().as_ptr();
            // SAFETY: session held, a live object.
            unsafe {
                sys::lv_obj_set_pos(object, 20, 30);
                sys::lv_obj_set_size(object, 60, 40);
            }
        }
        let calls = CHIP_CALLS.load(Relaxed);
        render(&mut lv);
        assert_eq!(CHIP_CALLS.load(Relaxed), calls + 1);
        // The base function (the fill) ran first, with the state of the
        // base class, then the function of the subclass (the mark).
        assert!(DRAW_STEP.load(Relaxed) < CHIP_STEP.load(Relaxed));
        assert_eq!(pixel(50, 50), bytes_of(RED));
        assert_eq!(pixel(30, 40), bytes_of(BLUE));
        let chip = last(&lv).unwrap().downcast::<Chip>().unwrap();
        assert_eq!(chip.state().draws.get(), 1);
        delete_last(&mut lv);
    }

    /// Redraws the screen while LVGL sends `DELETE` to the object that has
    /// this handler.
    unsafe extern "C" fn redraw_in_delete(_: *mut sys::lv_event_t) {
        // SAFETY: inside the deletion that the test made, under its session.
        unsafe { sys::lv_refr_now(core::ptr::null_mut()) };
        FLUSHED_IN_DELETE.store(FLUSHES.load(Relaxed), Relaxed);
    }

    static FLUSHED_IN_DELETE: AtomicU32 = AtomicU32::new(0);

    /// A swatch in a parent. A raw handler redraws the screen while LVGL
    /// sends `DELETE` to the parent (`delete_parent`) or to the swatch.
    /// `lv_obj_delete` invalidates the object, then `obj_delete_core` marks
    /// it before it sends `DELETE` (`lv_obj_tree.c:60, 670-673`): the
    /// handler redraws the swatch while it, or its ancestor, is being
    /// deleted. The function must not run for any of those draws.
    fn redraw_during_deletion(delete_parent: bool) {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let parent = {
            let mut screen = lv.screen_active_mut().unwrap();
            Obj::create(&mut screen).unwrap().as_ptr()
        };
        {
            let mut parent = lv.edit(last).unwrap();
            Swatch::create(
                &mut parent,
                Paint {
                    color: Cell::new(RED),
                    draws: Cell::new(0),
                },
            )
            .unwrap();
        }
        let swatch = lv.screen_active().unwrap().child(-1).unwrap().child(-1);
        let swatch = swatch.unwrap().as_ptr();
        // SAFETY: session held, live objects; a raw handler.
        unsafe {
            sys::lv_obj_set_size(parent, 200, 120);
            sys::lv_obj_add_event_cb(
                if delete_parent { parent } else { swatch },
                Some(redraw_in_delete),
                sys::lv_event_code_t_LV_EVENT_DELETE,
                core::ptr::null_mut(),
            );
        }
        // The control: the same redraw outside a deletion calls the
        // function, so an empty list below proves the check.
        CODES.lock().unwrap().clear();
        render(&mut lv);
        assert!(!CODES.lock().unwrap().is_empty());
        CODES.lock().unwrap().clear();
        let flushes = FLUSHES.load(Relaxed);
        if delete_parent {
            delete_last(&mut lv);
        } else {
            lv.edit(|lv| last(lv)?.child(-1)).unwrap().delete().unwrap();
            delete_last(&mut lv);
        }
        assert!(FLUSHED_IN_DELETE.load(Relaxed) > flushes);
        assert!(CODES.lock().unwrap().is_empty());
    }

    #[test]
    fn the_function_does_not_run_while_an_ancestor_is_being_deleted() {
        redraw_during_deletion(true);
    }

    #[test]
    fn the_function_does_not_run_while_its_object_is_being_deleted() {
        redraw_during_deletion(false);
    }
}
