//! `DrawTargetFlush` against LVGL (its own process: the tests create
//! displays). A host `DrawTarget` keeps a frame, and a scene that raw calls
//! build is checked in it, pixel by pixel, in every render mode and color
//! format. The driver of most tests (`Lenient`) accepts every format, so
//! that one process covers all colors whatever the color depth of the
//! build: a raw call sets the format of the display.

use embedded_graphics_core::{
    Pixel,
    draw_target::DrawTarget,
    geometry::{OriginDimensions, Size},
    pixelcolor::{BinaryColor, Gray8, PixelColor, Rgb565, Rgb666, Rgb888},
    prelude::PointsIter,
    primitives::Rectangle,
};
use lvgl_rust::{
    Display, DisplayCell, DisplayFormat, DrawBuf, DrawBuffers, DrawTargetFlush, Error, Flush,
    FlushRequest, Lvgl, LvglAccess, RenderMode, Rotation, TargetColor, TargetError, sys,
};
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
fn session(guard: &mut Guard) -> lvgl_rust::Session<'_> {
    if !*guard.0 {
        *guard.0 = true;
        lvgl_rust::init(guard).unwrap()
    } else {
        Lvgl::enter(guard).unwrap()
    }
}

/// The display, and the frame of the target: larger than the display, so
/// that a display offset has room.
const WIDTH: u32 = 64;
const HEIGHT: u32 = 40;
const FRAME_WIDTH: u32 = 80;
const FRAME_HEIGHT: u32 = 48;
/// The whole screen at 4 bytes a pixel, and a few rows of it.
static SCREEN: DrawBuf<10240> = DrawBuf::new();
static STRIP: DrawBuf<1024> = DrawBuf::new();

fn buffers(mode: RenderMode) -> DrawBuffers {
    match mode {
        RenderMode::Partial => DrawBuffers::single(&STRIP),
        _ => DrawBuffers::single(&SCREEN),
    }
}

/// An error of the target: the number of the call that failed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Fault(usize);

/// A target that keeps its pixels and every rectangle it was given.
struct Frame<C> {
    pixels: Vec<Option<C>>,
    rectangles: Vec<Rectangle>,
    /// The calls of `fill_contiguous` (counted from 0) that fail.
    fail: Vec<usize>,
    /// How many calls had run each time the frame end function ran.
    ends: Vec<usize>,
    end_fails: bool,
}

impl<C: PixelColor> Frame<C> {
    fn new() -> Self {
        Self {
            pixels: vec![None; (FRAME_WIDTH * FRAME_HEIGHT) as usize],
            rectangles: Vec::new(),
            fail: Vec::new(),
            ends: Vec::new(),
            end_fails: false,
        }
    }

    fn at(&self, x: u32, y: u32) -> Option<C> {
        self.pixels[(y * FRAME_WIDTH + x) as usize]
    }

    fn end(&mut self) -> Result<(), Fault> {
        self.ends.push(self.rectangles.len());
        if self.end_fails {
            Err(Fault(usize::MAX))
        } else {
            Ok(())
        }
    }

    fn drawn(&self) -> usize {
        self.pixels.iter().flatten().count()
    }
}

impl<C: PixelColor> OriginDimensions for Frame<C> {
    fn size(&self) -> Size {
        Size::new(FRAME_WIDTH, FRAME_HEIGHT)
    }
}

impl<C: PixelColor> DrawTarget for Frame<C> {
    type Color = C;
    type Error = Fault;

    fn draw_iter<I: IntoIterator<Item = Pixel<C>>>(&mut self, _: I) -> Result<(), Fault> {
        panic!("the adapter calls fill_contiguous only");
    }

    fn fill_contiguous<I: IntoIterator<Item = C>>(
        &mut self,
        area: &Rectangle,
        colors: I,
    ) -> Result<(), Fault> {
        let call = self.rectangles.len();
        self.rectangles.push(*area);
        if self.fail.contains(&call) {
            return Err(Fault(call));
        }
        let mut colors = colors.into_iter();
        for point in area.points() {
            let color = colors.next().expect("a color for each point");
            assert!(point.x >= 0 && point.y >= 0, "inside the target: {point:?}");
            self.pixels[point.y as usize * FRAME_WIDTH as usize + point.x as usize] = Some(color);
        }
        assert!(colors.next().is_none(), "no color past the area");
        Ok(())
    }
}

/// The adapter, accepting every format.
struct Lenient<C: TargetColor + Send + 'static>(DrawTargetFlush<Frame<C>>);

impl<C: TargetColor + Send + 'static> Flush for Lenient<C> {
    fn flush(&mut self, req: FlushRequest<'_>) {
        self.0.flush(req);
    }

    fn accepts_format(_: sys::lv_color_format_t) -> bool {
        true
    }
}

/// What a color of the target must be for a color of the scene.
trait Expect: TargetColor + Send + 'static {
    fn expected(r: u8, g: u8, b: u8) -> Self;
}

macro_rules! expect {
    ($color:ty, |$r:ident, $g:ident, $b:ident| $value:expr) => {
        impl Expect for $color {
            fn expected($r: u8, $g: u8, $b: u8) -> Self {
                $value
            }
        }
    };
}

expect!(Rgb565, |r, g, b| Rgb565::new(r >> 3, g >> 2, b >> 3));
expect!(Rgb888, |r, g, b| Rgb888::new(r, g, b));
expect!(Rgb666, |r, g, b| Rgb666::new(r >> 2, g >> 2, b >> 2));

/// LVGL's luminance (`lv_color_luminance`).
fn luminance(r: u8, g: u8, b: u8) -> u8 {
    ((77 * u16::from(r) + 151 * u16::from(g) + 28 * u16::from(b)) >> 8) as u8
}

expect!(Gray8, |r, g, b| Gray8::new(luminance(r, g, b)));
// `LV_DRAW_SW_I1_LUM_THRESHOLD` is 127.
expect!(BinaryColor, |r, g, b| BinaryColor::from(
    luminance(r, g, b) > 127
));

type Rgb = (u8, u8, u8);
/// A rectangle of the scene: position, size and color.
type Block = (i32, i32, i32, i32, Rgb);

const ORANGE: Rgb = (0xF8, 0x84, 0x10);
const WHITE: Rgb = (0xFF, 0xFF, 0xFF);
const BLACK: Rgb = (0, 0, 0);

/// The scene before and after the second refresh: the orange block moves.
/// The white block starts at a column that is not a multiple of 8, and is
/// drawn over the orange one.
fn scene(step: u32) -> [Block; 2] {
    let orange = if step == 0 { (8, 4) } else { (30, 26) };
    [(orange.0, orange.1, 16, 8, ORANGE), (37, 20, 21, 12, WHITE)]
}

/// The scene of a rotated display: it lies inside the 40 × 40 pixels that
/// the screen has at every rotation, with a block in the top left corner
/// and an asymmetric one, so that a wrong direction is seen.
fn rotated_scene(step: u32) -> [Block; 2] {
    let orange = if step == 0 { (2, 3) } else { (22, 32) };
    [(orange.0, orange.1, 14, 6, ORANGE), (25, 17, 13, 19, WHITE)]
}

type Scene = fn(u32) -> [Block; 2];

fn scene_color(scene: Scene, step: u32, x: i32, y: i32) -> Rgb {
    scene(step)
        .iter()
        .rev()
        .find(|&&(bx, by, w, h, _)| x >= bx && x < bx + w && y >= by && y < by + h)
        .map_or(BLACK, |block| block.4)
}

/// Creates the objects of the scene on the active screen of `display`.
fn build(display: &Display, scene: Scene) -> [*mut sys::lv_obj_t; 2] {
    // SAFETY: a live display, under the token. Raw objects, without style.
    unsafe {
        let screen = sys::lv_display_get_screen_active(display.as_ptr());
        sys::lv_obj_remove_style_all(screen);
        paint(screen, BLACK);
        let blocks = scene(0).map(|(x, y, w, h, color)| {
            let block = sys::lv_obj_create(screen);
            sys::lv_obj_remove_style_all(block);
            sys::lv_obj_set_pos(block, x, y);
            sys::lv_obj_set_size(block, w, h);
            paint(block, color);
            block
        });
        // The blocks have no style: the screen is not scrollable either.
        sys::lv_obj_remove_flag(screen, sys::lv_obj_flag_t_LV_OBJ_FLAG_SCROLLABLE);
        blocks
    }
}

/// # Safety
///
/// A live object, under the token.
unsafe fn paint(object: *mut sys::lv_obj_t, (r, g, b): Rgb) {
    // SAFETY: caller contract.
    unsafe {
        sys::lv_obj_set_style_bg_color(object, sys::_LV_COLOR_MAKE(r, g, b), 0);
        sys::lv_obj_set_style_bg_opa(object, 255, 0);
    }
}

/// Redraws the whole screen now.
fn refresh(display: &Display) {
    // SAFETY: a live display, under the token.
    unsafe {
        sys::lv_obj_invalidate(sys::lv_display_get_screen_active(display.as_ptr()));
        sys::lv_refr_now(display.as_ptr());
    }
}

fn delete(display: Display, lv: &mut Lvgl) {
    display.try_delete(lv).map_err(|(_, e)| e).unwrap();
}

fn target<'a, C: TargetColor + Send + 'static>(
    cell: &'a DisplayCell<Lenient<C>>,
    lv: &'a mut Lvgl,
) -> &'a mut DrawTargetFlush<Frame<C>> {
    &mut cell.driver_mut(lv).expect("a claimed cell").0
}

fn lenient<C: TargetColor + Send + 'static>(
    lv: &mut Lvgl,
    cell: &'static DisplayCell<Lenient<C>>,
    frame: Frame<C>,
    format: sys::lv_color_format_t,
    mode: RenderMode,
) -> Display {
    let driver = Lenient(DrawTargetFlush::new(frame));
    let display = Display::create(lv, cell, driver, WIDTH, HEIGHT, buffers(mode), mode).unwrap();
    // `DisplayFormat` has no indexed format, and `Lenient` accepts every
    // format: a raw call sets it, before the first refresh.
    // SAFETY: a live display, under the token.
    unsafe { sys::lv_display_set_color_format(display.as_ptr(), format) };
    display
}

/// Renders the scene, then moves a block and renders again, with the display
/// shifted by `offset` in the target, and compares the frame with the scene.
fn check_scene<C: Expect + std::fmt::Debug>(
    cell: &'static DisplayCell<Lenient<C>>,
    format: sys::lv_color_format_t,
    mode: RenderMode,
    offset: (i32, i32),
) {
    check_scene_rotated(cell, format, mode, offset, Rotation::Degrees0);
}

/// `check_scene` on a display turned by `rotation` (no offset then: the
/// adapter refuses both together). LVGL renders the scene in the
/// coordinates of the rotated screen. The pixel of the panel at `(x, y)`
/// must have the color of the scene at the point that
/// `lv_display_rotate_point` gives for `(x, y)`: it maps a point of the
/// panel to a point of the rotated screen.
fn check_scene_rotated<C: Expect + std::fmt::Debug>(
    cell: &'static DisplayCell<Lenient<C>>,
    format: sys::lv_color_format_t,
    mode: RenderMode,
    offset: (i32, i32),
    rotation: Rotation,
) {
    let rotated = rotation != Rotation::Degrees0;
    assert!(!rotated || offset == (0, 0));
    let scene: Scene = if rotated { rotated_scene } else { scene };
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let display = lenient(&mut lv, cell, Frame::new(), format, mode);
    display.set_rotation(&mut lv, rotation).unwrap();
    // SAFETY: a live display, under the token.
    unsafe { sys::lv_display_set_offset(display.as_ptr(), offset.0, offset.1) };
    let blocks = build(&display, scene);
    for step in 0..2 {
        if step == 1 {
            let (x, y, ..) = scene(1)[0];
            // SAFETY: a live object, under the token.
            unsafe { sys::lv_obj_set_pos(blocks[0], x, y) };
        }
        refresh(&display);
        let frame = target(cell, &mut lv).target();
        assert!(
            frame.drawn() >= (WIDTH * HEIGHT) as usize,
            "the first refresh draws the whole screen"
        );
        for y in 0..FRAME_HEIGHT as i32 {
            for x in 0..FRAME_WIDTH as i32 {
                let (sx, sy) = (x - offset.0, y - offset.1);
                let inside = (0..WIDTH as i32).contains(&sx) && (0..HEIGHT as i32).contains(&sy);
                let expected = inside.then(|| {
                    let mut point = sys::lv_point_t { x: sx, y: sy };
                    // SAFETY: a live display, under the token.
                    unsafe { sys::lv_display_rotate_point(display.as_ptr(), &mut point) };
                    let (r, g, b) = scene_color(scene, step, point.x, point.y);
                    C::expected(r, g, b)
                });
                assert_eq!(
                    frame.at(x as u32, y as u32),
                    expected,
                    "pixel ({x}, {y}), step {step}, format {format}, {mode:?}, {rotation:?}, offset {offset:?}"
                );
            }
        }
        // Every rectangle lies inside the display, shifted by the offset.
        for rectangle in &frame.rectangles {
            let right = rectangle.top_left.x + rectangle.size.width as i32;
            let bottom = rectangle.top_left.y + rectangle.size.height as i32;
            assert!(rectangle.top_left.x >= offset.0 && rectangle.top_left.y >= offset.1);
            assert!(right <= offset.0 + WIDTH as i32 && bottom <= offset.1 + HEIGHT as i32);
        }
    }
    delete(display, &mut lv);
}

static RGB565_CELL: DisplayCell<Lenient<Rgb565>> = DisplayCell::new();
static RGB888_CELL: DisplayCell<Lenient<Rgb888>> = DisplayCell::new();
static RGB666_CELL: DisplayCell<Lenient<Rgb666>> = DisplayCell::new();
static GRAY8_CELL: DisplayCell<Lenient<Gray8>> = DisplayCell::new();
static BINARY_CELL: DisplayCell<Lenient<BinaryColor>> = DisplayCell::new();

const MODES: [RenderMode; 3] = [RenderMode::Partial, RenderMode::Direct, RenderMode::Full];

fn check_every_mode<C: Expect + std::fmt::Debug>(
    cell: &'static DisplayCell<Lenient<C>>,
    format: sys::lv_color_format_t,
) {
    for mode in MODES {
        check_scene(cell, format, mode, (0, 0));
    }
}

#[test]
fn pixels_land_in_the_target_in_every_color_format_and_mode() {
    use sys::*;
    check_every_mode(&RGB565_CELL, lv_color_format_t_LV_COLOR_FORMAT_RGB565);
    check_every_mode(
        &RGB565_CELL,
        lv_color_format_t_LV_COLOR_FORMAT_RGB565_SWAPPED,
    );
    check_every_mode(&RGB888_CELL, lv_color_format_t_LV_COLOR_FORMAT_RGB888);
    check_every_mode(&RGB888_CELL, lv_color_format_t_LV_COLOR_FORMAT_XRGB8888);
    // `Rgb666` drops the two low bits of each channel.
    check_every_mode(&RGB666_CELL, lv_color_format_t_LV_COLOR_FORMAT_RGB888);
    check_every_mode(&RGB666_CELL, lv_color_format_t_LV_COLOR_FORMAT_XRGB8888);
    check_every_mode(&GRAY8_CELL, lv_color_format_t_LV_COLOR_FORMAT_L8);
    // I1: the 8 bytes of the palette come first in each buffer.
    check_every_mode(&BINARY_CELL, lv_color_format_t_LV_COLOR_FORMAT_I1);
}

#[test]
fn a_display_offset_moves_the_areas_in_the_target_and_not_in_the_buffer() {
    // Direct and full modes hold the whole screen: the position of an area in
    // the buffer is the area minus the offset. LVGL rounds I1 areas to byte
    // boundaries before the offset (`lv_refr.c:313-318`): it only moves the
    // rectangle in the target.
    let (rgb565, i1) = (
        sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565,
        sys::lv_color_format_t_LV_COLOR_FORMAT_I1,
    );
    for mode in MODES {
        check_scene(&RGB565_CELL, rgb565, mode, (6, 3));
        check_scene(&BINARY_CELL, i1, mode, (6, 3));
    }
}

#[test]
fn the_stored_offset_is_the_one_lvgl_adds_to_the_area_at_every_rotation() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let display = lenient(
        &mut lv,
        &RGB565_CELL,
        Frame::new(),
        sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565,
        RenderMode::Partial,
    );
    let disp = display.as_ptr();
    let raw = |disp| {
        let mut offset = (0, 0);
        // SAFETY: a live display, under the token.
        unsafe { sys::lvgl_sys_display_raw_offset(disp, &mut offset.0, &mut offset.1) };
        offset
    };
    // SAFETY: a live display, under the token.
    unsafe { sys::lv_display_set_offset(disp, 6, 3) };
    assert_eq!(raw(disp), (6, 3));
    display.set_rotation(&mut lv, Rotation::Degrees180).unwrap();
    assert_eq!(raw(disp), (6, 3));
    // LVGL's getters turn the offset with the rotation: the stored value is
    // what `call_flush_cb` adds.
    // SAFETY: as above.
    let getter = unsafe {
        (
            sys::lv_display_get_offset_x(disp),
            sys::lv_display_get_offset_y(disp),
        )
    };
    assert_eq!(getter, (WIDTH as i32 - 6, HEIGHT as i32 - 3));
    delete(display, &mut lv);
}

/// A driver per accepted color, to create a display with the format that the
/// build starts with.
static STRICT_RGB565: DisplayCell<DrawTargetFlush<Frame<Rgb565>>> = DisplayCell::new();
static STRICT_RGB888: DisplayCell<DrawTargetFlush<Frame<Rgb888>>> = DisplayCell::new();

fn strict<C: TargetColor + Send + 'static>(
    lv: &mut Lvgl,
    cell: &'static DisplayCell<DrawTargetFlush<Frame<C>>>,
) -> Result<Display, Error> {
    let driver = DrawTargetFlush::new(Frame::<C>::new());
    let mode = RenderMode::Full;
    Display::create(lv, cell, driver, WIDTH, HEIGHT, buffers(mode), mode)
}

fn format_of(display: &Display) -> sys::lv_color_format_t {
    // SAFETY: a live display, under the token.
    unsafe { sys::lv_display_get_color_format(display.as_ptr()) }
}

#[test]
fn a_format_that_the_color_does_not_accept_makes_create_fail() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    // 16-bit builds start in RGB565, 32-bit builds in XRGB8888: a target
    // of the other family is refused, and creation leaves the cell free.
    let result = if !cfg!(feature = "color_depth_32") {
        (
            strict::<Rgb888>(&mut lv, &STRICT_RGB888).err(),
            strict::<Rgb565>(&mut lv, &STRICT_RGB565),
        )
    } else {
        (
            strict::<Rgb565>(&mut lv, &STRICT_RGB565).err(),
            strict::<Rgb888>(&mut lv, &STRICT_RGB888),
        )
    };
    assert_eq!(result.0, Some(Error::InvalidArg));
    let display = result.1.unwrap();
    // The setters refuse a format of another family and keep the old one.
    let (other, same) = if !cfg!(feature = "color_depth_32") {
        (DisplayFormat::Rgb888, DisplayFormat::Rgb565Swapped)
    } else {
        (DisplayFormat::Rgb565, DisplayFormat::Xrgb8888)
    };
    let before = format_of(&display);
    assert_eq!(
        display.set_color_format(&mut lv, other),
        Err(Error::InvalidArg)
    );
    assert_eq!(format_of(&display), before);
    // The other format of the same family is accepted when the color has one.
    if !cfg!(feature = "color_depth_32") {
        display.set_color_format(&mut lv, same).unwrap();
        assert_ne!(format_of(&display), before);
    }
    delete(display, &mut lv);
}

#[test]
fn a_format_changed_by_a_raw_call_gives_a_format_error_and_draws_nothing() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    // A target for `Rgb565`, on a display that raw code turned to I1.
    let i1 = sys::lv_color_format_t_LV_COLOR_FORMAT_I1;
    let display = lenient(&mut lv, &RGB565_CELL, Frame::new(), i1, RenderMode::Partial);
    build(&display, scene);
    refresh(&display);
    let adapter = target(&RGB565_CELL, &mut lv);
    assert_eq!(adapter.target().drawn(), 0);
    assert!(adapter.target().rectangles.is_empty());
    assert!(adapter.failed_flushes() >= 1);
    assert_eq!(adapter.take_error(), Some(TargetError::Format(i1)));
    delete(display, &mut lv);
}

#[test]
fn a_target_error_is_kept_until_take_error_and_counted() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let mut frame = Frame::new();
    // The second and the fourth area fail.
    frame.fail = vec![1, 3];
    let format = sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565;
    let display = lenient(&mut lv, &RGB565_CELL, frame, format, RenderMode::Partial);
    build(&display, scene);
    refresh(&display);
    let adapter = target(&RGB565_CELL, &mut lv);
    let calls = adapter.target().rectangles.len();
    assert!(calls >= 5, "the strip holds a few rows: {calls} areas");
    // The failing areas drew nothing, and the refresh went on.
    assert_eq!(adapter.failed_flushes(), 2);
    let missing: usize = [1, 3]
        .iter()
        .map(|&i| {
            let size = adapter.target().rectangles[i].size;
            (size.width * size.height) as usize
        })
        .sum();
    assert_eq!(
        adapter.target().drawn(),
        (WIDTH * HEIGHT) as usize - missing
    );
    // The first error is kept, whatever came after.
    assert_eq!(adapter.take_error(), Some(TargetError::Target(Fault(1))));
    assert_eq!(adapter.failed_flushes(), 0);
    assert_eq!(adapter.take_error(), None);
    delete(display, &mut lv);
}

#[test]
fn the_frame_end_function_runs_once_after_the_last_area() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let format = sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565;
    let mode = RenderMode::Partial;
    let driver = Lenient(DrawTargetFlush::new(Frame::<Rgb565>::new()).with_frame_end(Frame::end));
    let display = Display::create(
        &mut lv,
        &RGB565_CELL,
        driver,
        WIDTH,
        HEIGHT,
        buffers(mode),
        mode,
    )
    .unwrap();
    // SAFETY: a live display, under the token.
    unsafe { sys::lv_display_set_color_format(display.as_ptr(), format) };
    build(&display, scene);
    refresh(&display);
    let adapter = target(&RGB565_CELL, &mut lv);
    let calls = adapter.target().rectangles.len();
    assert!(calls >= 3);
    // One call after all the areas of the refresh, none after an earlier one.
    assert_eq!(adapter.target().ends, [calls]);
    assert_eq!(adapter.take_error(), None);
    // A second refresh runs it once more.
    refresh(&display);
    let adapter = target(&RGB565_CELL, &mut lv);
    assert_eq!(adapter.target().ends.len(), 2);
    assert_eq!(adapter.target().ends[1], adapter.target().rectangles.len());
    // The frame end function runs after a failed last area too. Only the
    // first error is kept, so the error of the area is returned. The index of
    // the last area assumes that each refresh draws the same areas: the check
    // of `ends[2]` below proves it.
    let per_refresh = adapter.target().ends[1] - adapter.target().ends[0];
    adapter.target_mut().end_fails = true;
    let last = adapter.target().rectangles.len() + per_refresh - 1;
    adapter.target_mut().fail = vec![last];
    refresh(&display);
    let adapter = target(&RGB565_CELL, &mut lv);
    assert_eq!(adapter.target().ends.len(), 3);
    // The failed call was the last area of the refresh.
    assert_eq!(adapter.target().ends[2], last + 1);
    assert_eq!(adapter.failed_flushes(), 2);
    assert_eq!(adapter.take_error(), Some(TargetError::Target(Fault(last))));
    delete(display, &mut lv);
}

const TURNS: [Rotation; 3] = [
    Rotation::Degrees90,
    Rotation::Degrees180,
    Rotation::Degrees270,
];

#[test]
fn a_rotated_display_draws_the_rotated_scene_in_every_color_format_and_mode() {
    use sys::*;
    fn every_mode<C: Expect + std::fmt::Debug>(
        cell: &'static DisplayCell<Lenient<C>>,
        format: lv_color_format_t,
    ) {
        for rotation in TURNS {
            for mode in MODES {
                check_scene_rotated(cell, format, mode, (0, 0), rotation);
            }
        }
    }
    every_mode(&RGB565_CELL, lv_color_format_t_LV_COLOR_FORMAT_RGB565);
    every_mode(
        &RGB565_CELL,
        lv_color_format_t_LV_COLOR_FORMAT_RGB565_SWAPPED,
    );
    every_mode(&RGB888_CELL, lv_color_format_t_LV_COLOR_FORMAT_RGB888);
    every_mode(&RGB888_CELL, lv_color_format_t_LV_COLOR_FORMAT_XRGB8888);
    every_mode(&RGB666_CELL, lv_color_format_t_LV_COLOR_FORMAT_RGB888);
    every_mode(&GRAY8_CELL, lv_color_format_t_LV_COLOR_FORMAT_L8);
    every_mode(&BINARY_CELL, lv_color_format_t_LV_COLOR_FORMAT_I1);
}

#[test]
fn the_top_left_block_of_the_scene_lands_where_lvgl_turns_it() {
    // The block covers columns 2-15 and rows 3-8 of the rotated screen.
    // `lv_display_rotate_area` (`lv_display.c:1366-1399`) gives, for the
    // display of 64 × 40 pixels: at 90 degrees `(x, y) = (row, 39 - column)`,
    // at 180 `(63 - column, 39 - row)` and at 270 `(63 - row, column)`. The
    // expected places are computed by hand from those lines, not by LVGL's
    // functions: (left, top, right, bottom) of the block on the panel.
    let places = [
        (Rotation::Degrees90, (3, 24, 8, 37)),
        (Rotation::Degrees180, (48, 31, 61, 36)),
        (Rotation::Degrees270, (55, 2, 60, 15)),
    ];
    let format = sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565;
    for mode in MODES {
        for (rotation, (left, top, right, bottom)) in places {
            let mut guard = guard();
            let mut lv = session(&mut guard);
            let display = lenient(&mut lv, &RGB565_CELL, Frame::new(), format, mode);
            display.set_rotation(&mut lv, rotation).unwrap();
            build(&display, rotated_scene);
            refresh(&display);
            let frame = target(&RGB565_CELL, &mut lv).target();
            let (r, g, b) = ORANGE;
            let orange = Some(Rgb565::expected(r, g, b));
            for y in 0..HEIGHT {
                for x in 0..WIDTH {
                    let inside = (left..=right).contains(&x) && (top..=bottom).contains(&y);
                    // The white block covers the rest of the scene: only the
                    // orange one is looked at.
                    let color = frame.at(x, y);
                    assert_eq!(
                        color == orange,
                        inside,
                        "({x}, {y}), {rotation:?}, {mode:?}"
                    );
                }
            }
            delete(display, &mut lv);
        }
    }
}

#[test]
fn a_rotation_with_a_display_offset_gives_an_unsupported_error_and_draws_nothing() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let format = sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565;
    for rotation in TURNS {
        for mode in MODES {
            let display = lenient(&mut lv, &RGB565_CELL, Frame::new(), format, mode);
            display.set_rotation(&mut lv, rotation).unwrap();
            // SAFETY: a live display, under the token.
            unsafe { sys::lv_display_set_offset(display.as_ptr(), 6, 3) };
            build(&display, rotated_scene);
            refresh(&display);
            let adapter = target(&RGB565_CELL, &mut lv);
            assert_eq!(adapter.target().drawn(), 0, "{rotation:?}, {mode:?}");
            assert!(adapter.target().rectangles.is_empty());
            assert!(adapter.failed_flushes() >= 1);
            assert_eq!(adapter.take_error(), Some(TargetError::Unsupported));
            delete(display, &mut lv);
        }
    }
}

#[test]
fn a_display_turned_back_to_no_rotation_draws_again() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let format = sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565;
    let display = lenient(
        &mut lv,
        &RGB565_CELL,
        Frame::new(),
        format,
        RenderMode::Full,
    );
    // SAFETY: a live display, under the token.
    unsafe { sys::lv_display_set_offset(display.as_ptr(), 6, 3) };
    display.set_rotation(&mut lv, Rotation::Degrees90).unwrap();
    build(&display, scene);
    refresh(&display);
    let adapter = target(&RGB565_CELL, &mut lv);
    assert_eq!(adapter.target().drawn(), 0);
    assert_eq!(adapter.take_error(), Some(TargetError::Unsupported));
    // The refusal depends on the state of the display at each flush.
    display.set_rotation(&mut lv, Rotation::Degrees0).unwrap();
    refresh(&display);
    let adapter = target(&RGB565_CELL, &mut lv);
    assert!(adapter.target().drawn() >= (WIDTH * HEIGHT) as usize);
    assert_eq!(adapter.take_error(), None);
    delete(display, &mut lv);
}
