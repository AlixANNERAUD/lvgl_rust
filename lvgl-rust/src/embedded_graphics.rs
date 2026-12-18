//! [`DrawTargetFlush`]: a [`Flush`] driver that draws each flushed area on an
//! embedded-graphics [`DrawTarget`] (feature `embedded-graphics`).
//!
//! The adapter has no buffer and no `unsafe` code: it reads the pixels of the
//! draw buffer and gives them to the target as colors, one at a time. For a
//! display with software rotation it reads the buffer in the order of the
//! panel (see [`DrawTargetFlush`]).

use crate::{Flush, FlushRequest, Rotation, sys};
use core::marker::PhantomData;
use embedded_graphics_core::{
    draw_target::DrawTarget,
    geometry::{Point, Size},
    pixelcolor::{BinaryColor, Gray8, PixelColor, Rgb565, Rgb666, Rgb888, raw::RawU16},
    primitives::Rectangle,
};

/// Why a flush drew nothing or failed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum TargetError<E> {
    /// `fill_contiguous` or the frame end function returned an error.
    Target(E),
    /// The pixels are in a format that the color of the target does not
    /// accept. [`Flush::accepts_format`] checks the format when the display
    /// is created and when a setter of [`Display`](crate::Display) changes
    /// it, so only a raw call (`lv_display_set_color_format`) reaches this
    /// case.
    Format(sys::lv_color_format_t),
    /// The area does not fit in the pixel slice. LVGL does not produce
    /// this case: the check runs before any pixel is read.
    Geometry,
    /// The display uses matrix rotation (LVGL rotates the pixels itself),
    /// or it has software rotation and a display offset
    /// (`lv_display_set_offset`): LVGL does not say where the rotated area
    /// lies on the panel then. Nothing is drawn.
    Unsupported,
}

/// The colors that [`DrawTargetFlush`] makes from the pixels of LVGL. The
/// trait is sealed.
///
/// | Color | LVGL formats |
/// | --- | --- |
/// | [`Rgb565`] | `RGB565`, `RGB565_SWAPPED` |
/// | [`Rgb888`] | `RGB888`, `XRGB8888` |
/// | [`Rgb666`] | `RGB888`, `XRGB8888` (the two low bits of each channel are dropped) |
/// | [`Gray8`] | `L8` |
/// | [`BinaryColor`] | `I1` (a set bit is [`BinaryColor::On`]) |
///
/// Do not set `LV_COLOR_16_SWAP` to 1 in `lv_conf.h`: LVGL then swaps the
/// bytes of RGB565 pixels in place before the flush, and the `RGB565`
/// decoder reads swapped colors. Use the format `RGB565_SWAPPED` instead.
pub trait TargetColor: PixelColor + sealed::Sealed {
    /// Whether pixels of `format` can become this color.
    #[doc(hidden)]
    fn accepts(format: sys::lv_color_format_t) -> bool;

    /// Draws `source` on `target` in `rectangle`.
    #[doc(hidden)]
    fn fill<T: DrawTarget<Color = Self>>(
        target: &mut T,
        format: sys::lv_color_format_t,
        rectangle: &Rectangle,
        source: &walk::Source<'_>,
    ) -> Result<Result<(), T::Error>, walk::Refusal>;
}

mod sealed {
    pub trait Sealed {}
}

/// The reading of the draw buffer, public only because `TargetColor` names
/// it in a hidden function.
#[doc(hidden)]
pub mod walk {
    use super::*;

    /// Why the pixels cannot be read.
    pub enum Refusal {
        Format,
        Geometry,
    }

    /// The pixels of an area: `width` × `height` pixels whose first pixel
    /// is at column `x` of row `y` of `data`, with `stride` bytes between
    /// two rows. `data` starts at the first row (the palette is skipped).
    ///
    /// The area is in the coordinates that LVGL rendered in (the rotated
    /// screen). `rotation` is the rotation of the display: the colors come
    /// in the order of the panel, so the rectangle that receives them has
    /// `width` × `height` pixels for 0 and 180 degrees and `height` ×
    /// `width` pixels for 90 and 270 degrees.
    pub struct Source<'a> {
        pub data: &'a [u8],
        pub stride: usize,
        pub x: usize,
        pub y: usize,
        pub width: usize,
        pub height: usize,
        pub rotation: Rotation,
    }

    /// How to read one pixel from the bits of a row.
    pub trait Decode<C> {
        /// Bits for one pixel.
        const BITS: usize;
        /// The pixel that starts at bit `bit` of `data`. Reads past the end
        /// give 0: `Source::origin` checks the whole area first.
        fn decode(data: &[u8], bit: usize) -> C;
    }

    fn byte(data: &[u8], index: usize) -> u8 {
        data.get(index).copied().unwrap_or(0)
    }

    /// 16 bits, little endian (`RGB565`).
    pub struct Rgb565Little;
    /// 16 bits, big endian (`RGB565_SWAPPED`).
    pub struct Rgb565Big;
    /// Blue, green, red (`RGB888`).
    pub struct Bgr24;
    /// Blue, green, red, unused (`XRGB8888`).
    pub struct Bgr32;
    /// One byte of luminance (`L8`).
    pub struct Luminance;
    /// One bit, most significant bit first (`I1`).
    pub struct Bit;

    /// A color made from three 8-bit channels.
    pub trait FromChannels {
        fn from_channels(r: u8, g: u8, b: u8) -> Self;
    }

    impl FromChannels for Rgb888 {
        fn from_channels(r: u8, g: u8, b: u8) -> Self {
            Rgb888::new(r, g, b)
        }
    }

    impl FromChannels for Rgb666 {
        fn from_channels(r: u8, g: u8, b: u8) -> Self {
            Rgb666::new(r >> 2, g >> 2, b >> 2)
        }
    }

    fn channels<C: FromChannels>(data: &[u8], bit: usize) -> C {
        let i = bit / 8;
        C::from_channels(byte(data, i + 2), byte(data, i + 1), byte(data, i))
    }

    impl Decode<Rgb565> for Rgb565Little {
        const BITS: usize = 16;
        fn decode(data: &[u8], bit: usize) -> Rgb565 {
            let i = bit / 8;
            let value = u16::from_le_bytes([byte(data, i), byte(data, i + 1)]);
            Rgb565::from(RawU16::new(value))
        }
    }

    impl Decode<Rgb565> for Rgb565Big {
        const BITS: usize = 16;
        fn decode(data: &[u8], bit: usize) -> Rgb565 {
            let i = bit / 8;
            let value = u16::from_be_bytes([byte(data, i), byte(data, i + 1)]);
            Rgb565::from(RawU16::new(value))
        }
    }

    impl<C: FromChannels> Decode<C> for Bgr24 {
        const BITS: usize = 24;
        fn decode(data: &[u8], bit: usize) -> C {
            channels(data, bit)
        }
    }

    impl<C: FromChannels> Decode<C> for Bgr32 {
        const BITS: usize = 32;
        fn decode(data: &[u8], bit: usize) -> C {
            channels(data, bit)
        }
    }

    impl Decode<Gray8> for Luminance {
        const BITS: usize = 8;
        fn decode(data: &[u8], bit: usize) -> Gray8 {
            Gray8::new(byte(data, bit / 8))
        }
    }

    impl Decode<BinaryColor> for Bit {
        const BITS: usize = 1;
        fn decode(data: &[u8], bit: usize) -> BinaryColor {
            if (byte(data, bit / 8) >> (7 - bit % 8)) & 1 == 1 {
                BinaryColor::On
            } else {
                BinaryColor::Off
            }
        }
    }

    /// A move from one pixel to the next, in bits. The direction is a flag
    /// and not a sign: a stride that fits in `usize` may not fit in `isize`.
    #[derive(Clone, Copy)]
    struct Step {
        back: bool,
        bits: usize,
    }

    impl Step {
        /// The position after the step. `Pixels::next` applies a step only
        /// when another pixel follows, so every position lies inside the
        /// area, which `Source::walk` checked. The wrapping operations only
        /// guard against a panic.
        fn apply(self, bit: usize) -> usize {
            if self.back {
                bit.wrapping_sub(self.bits)
            } else {
                bit.wrapping_add(self.bits)
            }
        }
    }

    /// The order in which the colors of an area come: `outer_len` runs of
    /// `inner_len` pixels. A run starts `outer` after the start of the
    /// previous one, and each pixel of a run is `inner` after the previous
    /// one. The order is the one of the rows of the panel.
    ///
    /// The first pixel and the steps for a rotation (`(column, row)` in the
    /// area, `w` and `h` its width and height), from `lv_display_rotate_area`
    /// (`lv_display.c:1366-1399`):
    ///
    /// | Rotation | First pixel | `inner` | `outer` | `inner_len` × `outer_len` |
    /// | --- | --- | --- | --- | --- |
    /// | 0 | `(0, 0)` | `(+1, 0)` | `(0, +1)` | `w` × `h` |
    /// | 90 | `(w - 1, 0)` | `(0, +1)` | `(-1, 0)` | `h` × `w` |
    /// | 180 | `(w - 1, h - 1)` | `(-1, 0)` | `(0, -1)` | `w` × `h` |
    /// | 270 | `(0, h - 1)` | `(0, -1)` | `(+1, 0)` | `h` × `w` |
    struct Walk {
        first: usize,
        inner: Step,
        outer: Step,
        inner_len: usize,
        outer_len: usize,
    }

    impl Source<'_> {
        /// The bit of the first pixel in the buffer, if every pixel of the
        /// area, and every row of it, lies inside `data` for pixels of
        /// `bits` bits. An area with no pixel (width or height 0) is
        /// refused: it has no first pixel to check.
        ///
        /// The fields come from the state of the display and the draw
        /// buffer, which raw code can change, so no value is trusted: every
        /// product and sum is checked, and the last bit is checked against
        /// the length of `data` before any pixel is read. After this check
        /// every read of the walk lies inside `data`.
        fn origin(&self, bits: usize) -> Option<usize> {
            if self.width == 0 {
                return None;
            }
            let row_bits = self.stride.checked_mul(8)?;
            let first = self
                .y
                .checked_mul(row_bits)?
                .checked_add(self.x.checked_mul(bits)?)?;
            // The area must not cross the end of a row into the next one.
            let end_of_row = self.x.checked_add(self.width)?.checked_mul(bits)?;
            // The bit after the last pixel. `checked_sub(1)` refuses a
            // height of 0.
            let last = self
                .height
                .checked_sub(1)?
                .checked_mul(row_bits)?
                .checked_add(first)?
                .checked_add(self.width.checked_mul(bits)?)?;
            (end_of_row <= row_bits && last.div_ceil(8) <= self.data.len()).then_some(first)
        }

        /// The order of the colors for the rotation, if the area lies inside
        /// `data` (`origin`). Every sum is checked: the walk reads nothing
        /// outside the area.
        fn walk(&self, bits: usize) -> Option<Walk> {
            let corner = self.origin(bits)?;
            let row_bits = self.stride.checked_mul(8)?;
            // From the first column to the last, and from the first row to
            // the last. `corner + across`, `corner + down` and
            // `corner + across + down` are at most the end of the area that
            // `origin` checked, so these sums cannot overflow. They are
            // checked all the same.
            let across = self.width.checked_sub(1)?.checked_mul(bits)?;
            let down = self.height.checked_sub(1)?.checked_mul(row_bits)?;
            let forward = |bits| Step { back: false, bits };
            let backward = |bits| Step { back: true, bits };
            Some(match self.rotation {
                Rotation::Degrees0 => Walk {
                    first: corner,
                    inner: forward(bits),
                    outer: forward(row_bits),
                    inner_len: self.width,
                    outer_len: self.height,
                },
                Rotation::Degrees90 => Walk {
                    first: corner.checked_add(across)?,
                    inner: forward(row_bits),
                    outer: backward(bits),
                    inner_len: self.height,
                    outer_len: self.width,
                },
                Rotation::Degrees180 => Walk {
                    first: corner.checked_add(across)?.checked_add(down)?,
                    inner: backward(bits),
                    outer: backward(row_bits),
                    inner_len: self.width,
                    outer_len: self.height,
                },
                Rotation::Degrees270 => Walk {
                    first: corner.checked_add(down)?,
                    inner: backward(row_bits),
                    outer: forward(bits),
                    inner_len: self.height,
                    outer_len: self.width,
                },
            })
        }
    }

    /// The colors of an area, in the order of a `Walk`.
    ///
    /// `left` is the number of colors not yet given. It starts at
    /// `inner_len × outer_len`, falls by one for each color and ends the
    /// iterator at 0, so the iterator gives exactly that many colors and its
    /// size hint is exact. `column` is the index of the next color in its
    /// run, `run_start` the bit where the run began and `bit` the bit of the
    /// next color.
    struct Pixels<'a, C, D> {
        data: &'a [u8],
        walk: Walk,
        run_start: usize,
        bit: usize,
        column: usize,
        left: usize,
        marker: PhantomData<(C, D)>,
    }

    impl<C, D: Decode<C>> Iterator for Pixels<'_, C, D> {
        type Item = C;

        fn next(&mut self) -> Option<C> {
            if self.left == 0 {
                return None;
            }
            let color = D::decode(self.data, self.bit);
            self.left -= 1;
            self.column += 1;
            if self.column != self.walk.inner_len {
                self.bit = self.walk.inner.apply(self.bit);
            } else if self.left != 0 {
                // After the last run the next one does not exist: its
                // start could wrap, so the walk stops here.
                self.column = 0;
                self.run_start = self.walk.outer.apply(self.run_start);
                self.bit = self.run_start;
            }
            Some(color)
        }

        fn size_hint(&self) -> (usize, Option<usize>) {
            (self.left, Some(self.left))
        }
    }

    impl<C, D: Decode<C>> ExactSizeIterator for Pixels<'_, C, D> {}

    /// One `fill_contiguous` call with the pixels of `source`, decoded by
    /// `D`. One instantiation for each decoder: no test of the format and
    /// no test of the rotation for each pixel. `rectangle` is the area on
    /// the panel: its size must be the one of the rotated area.
    pub fn draw<T, D>(
        target: &mut T,
        rectangle: &Rectangle,
        source: &Source<'_>,
    ) -> Result<Result<(), T::Error>, Refusal>
    where
        T: DrawTarget,
        D: Decode<T::Color>,
    {
        let walk = source.walk(D::BITS).ok_or(Refusal::Geometry)?;
        let fits = u32::try_from(walk.inner_len).ok() == Some(rectangle.size.width)
            && u32::try_from(walk.outer_len).ok() == Some(rectangle.size.height);
        if !fits {
            return Err(Refusal::Geometry);
        }
        // The area lies inside `data`, so its pixel count fits in `usize`.
        let left = walk
            .inner_len
            .checked_mul(walk.outer_len)
            .ok_or(Refusal::Geometry)?;
        let pixels = Pixels::<T::Color, D> {
            data: source.data,
            run_start: walk.first,
            bit: walk.first,
            walk,
            column: 0,
            left,
            marker: PhantomData,
        };
        Ok(target.fill_contiguous(rectangle, pixels))
    }
}

use walk::{Bgr24, Bgr32, Bit, Luminance, Refusal, Rgb565Big, Rgb565Little, Source, draw};

const RGB565: sys::lv_color_format_t = sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565;
const RGB565_SWAPPED: sys::lv_color_format_t =
    sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565_SWAPPED;
const RGB888: sys::lv_color_format_t = sys::lv_color_format_t_LV_COLOR_FORMAT_RGB888;
const XRGB8888: sys::lv_color_format_t = sys::lv_color_format_t_LV_COLOR_FORMAT_XRGB8888;
const L8: sys::lv_color_format_t = sys::lv_color_format_t_LV_COLOR_FORMAT_L8;
const I1: sys::lv_color_format_t = sys::lv_color_format_t_LV_COLOR_FORMAT_I1;

impl sealed::Sealed for Rgb565 {}
impl sealed::Sealed for Rgb666 {}
impl sealed::Sealed for Rgb888 {}
impl sealed::Sealed for Gray8 {}
impl sealed::Sealed for BinaryColor {}

impl TargetColor for Rgb565 {
    fn accepts(format: sys::lv_color_format_t) -> bool {
        format == RGB565 || format == RGB565_SWAPPED
    }

    fn fill<T: DrawTarget<Color = Self>>(
        target: &mut T,
        format: sys::lv_color_format_t,
        rectangle: &Rectangle,
        source: &Source<'_>,
    ) -> Result<Result<(), T::Error>, Refusal> {
        match format {
            RGB565 => draw::<T, Rgb565Little>(target, rectangle, source),
            RGB565_SWAPPED => draw::<T, Rgb565Big>(target, rectangle, source),
            _ => Err(Refusal::Format),
        }
    }
}

/// `RGB888` and `XRGB8888` for a color made of three channels.
macro_rules! channels_color {
    ($color:ty) => {
        impl TargetColor for $color {
            fn accepts(format: sys::lv_color_format_t) -> bool {
                format == RGB888 || format == XRGB8888
            }

            fn fill<T: DrawTarget<Color = Self>>(
                target: &mut T,
                format: sys::lv_color_format_t,
                rectangle: &Rectangle,
                source: &Source<'_>,
            ) -> Result<Result<(), T::Error>, Refusal> {
                match format {
                    RGB888 => draw::<T, Bgr24>(target, rectangle, source),
                    XRGB8888 => draw::<T, Bgr32>(target, rectangle, source),
                    _ => Err(Refusal::Format),
                }
            }
        }
    };
}

channels_color!(Rgb888);
channels_color!(Rgb666);

impl TargetColor for Gray8 {
    fn accepts(format: sys::lv_color_format_t) -> bool {
        format == L8
    }

    fn fill<T: DrawTarget<Color = Self>>(
        target: &mut T,
        format: sys::lv_color_format_t,
        rectangle: &Rectangle,
        source: &Source<'_>,
    ) -> Result<Result<(), T::Error>, Refusal> {
        match format {
            L8 => draw::<T, Luminance>(target, rectangle, source),
            _ => Err(Refusal::Format),
        }
    }
}

impl TargetColor for BinaryColor {
    fn accepts(format: sys::lv_color_format_t) -> bool {
        format == I1
    }

    fn fill<T: DrawTarget<Color = Self>>(
        target: &mut T,
        format: sys::lv_color_format_t,
        rectangle: &Rectangle,
        source: &Source<'_>,
    ) -> Result<Result<(), T::Error>, Refusal> {
        match format {
            I1 => draw::<T, Bit>(target, rectangle, source),
            _ => Err(Refusal::Format),
        }
    }
}

/// The function that [`DrawTargetFlush::with_frame_end`] takes.
type FrameEnd<T> = fn(&mut T) -> Result<(), <T as DrawTarget>::Error>;

/// A [`Flush`] driver that draws each flushed area on an embedded-graphics
/// [`DrawTarget`] with one `fill_contiguous` call. The target can be a panel
/// driver (`mipidsi`, `st7735-lcd`), a buffered display (`ssd1306`) or the
/// simulator.
///
/// The adapter has no buffer. It reads the draw buffer of LVGL and gives
/// the pixels to the target as colors, so each pixel costs a decode and the
/// call of the target returns only when the target has finished: no overlap
/// of rendering and transfer (use a hand-written [`Flush`] with
/// [`FlushRequest::defer`] when a panel needs that).
///
/// The color of the target decides which formats the display can have
/// ([`TargetColor`]). [`Display::create`](crate::Display::create) and the
/// geometry setters refuse another format. Render in `RGB565` for a panel
/// driver that takes [`Rgb565`]: such drivers swap the bytes themselves.
///
/// # Rotation
///
/// With [`Display::set_rotation`](crate::Display::set_rotation), LVGL
/// renders in the coordinates of the rotated screen and does not rotate the
/// pixels. The adapter sends each area to
/// [`FlushRequest::rotated_area`] (the panel, in its own orientation) and
/// reads the draw buffer in the order of the rows of the panel. It makes no
/// second buffer and still makes one `fill_contiguous` call for each area.
/// Two cases give [`TargetError::Unsupported`] and draw nothing: matrix
/// rotation, and a rotation together with a display offset
/// (`lv_display_set_offset`), since LVGL does not define where the rotated
/// area lies on the panel then.
///
/// Software rotation costs more than none. For 90 and 270 degrees the walk
/// goes down a column of the buffer: each pixel is one stride after the
/// previous one, which is slow on a processor with a data cache. Rotation
/// by the panel (`mipidsi::options::Orientation`, with a display created at
/// the rotated resolution and `Rotation::Degrees0`) costs nothing for each
/// pixel and stays the recommended way.
///
/// # Errors
///
/// A target error does not stop the refresh: the adapter keeps the first
/// error, counts the failures and completes each flush. The
/// application reads them with [`take_error`](DrawTargetFlush::take_error),
/// through [`DisplayCell::driver_mut`](crate::DisplayCell::driver_mut).
pub struct DrawTargetFlush<T: DrawTarget> {
    target: T,
    frame_end: Option<FrameEnd<T>>,
    error: Option<TargetError<T::Error>>,
    failed: u16,
}

impl<T> DrawTargetFlush<T>
where
    T: DrawTarget + Send + 'static,
    T::Color: TargetColor,
    T::Error: Send + 'static,
{
    /// An adapter for `target`.
    pub const fn new(target: T) -> Self {
        Self {
            target,
            frame_end: None,
            error: None,
            failed: 0,
        }
    }

    /// Calls `f` after the last area of each refresh
    /// ([`FlushRequest::is_last`]), also when an area failed. For targets
    /// that keep a frame buffer and send it on request (`Ssd1306::flush`).
    /// An error of `f` is kept like any other.
    pub fn with_frame_end(mut self, f: FrameEnd<T>) -> Self {
        self.frame_end = Some(f);
        self
    }

    /// The target.
    pub fn target(&self) -> &T {
        &self.target
    }

    /// The target, for example to reset the panel after an error.
    pub fn target_mut(&mut self) -> &mut T {
        &mut self.target
    }

    /// The first error since the last call, and resets the count of
    /// [`failed_flushes`](DrawTargetFlush::failed_flushes). LVGL does not
    /// redraw what failed: invalidate the screen after an error.
    pub fn take_error(&mut self) -> Option<TargetError<T::Error>> {
        self.failed = 0;
        self.error.take()
    }

    /// The failures since the last [`take_error`](DrawTargetFlush::take_error).
    /// Each failed area counts 1, and each failed frame end function counts 1.
    /// So one flush can count 2: a failed last area and a failed frame end
    /// function. Saturates at `u16::MAX`.
    pub fn failed_flushes(&self) -> u16 {
        self.failed
    }

    fn fail(&mut self, error: TargetError<T::Error>) {
        self.failed = self.failed.saturating_add(1);
        if self.error.is_none() {
            self.error = Some(error);
        }
    }

    /// Draws the area of `req`.
    fn draw(&mut self, req: &mut FlushRequest<'_>) -> Result<(), TargetError<T::Error>> {
        let format = req.color_format();
        if !T::Color::accepts(format) {
            return Err(TargetError::Format(format));
        }
        let rotation = req.rotation();
        if req.matrix_rotation() || (rotation != Rotation::Degrees0 && req.has_offset()) {
            return Err(TargetError::Unsupported);
        }
        let area = req.area();
        // The area of the panel: `area` without rotation. Its size is the
        // one of `area` for 0 and 180 degrees and the swapped one for 90
        // and 270 degrees: `walk::draw` checks it.
        let panel = req.rotated_area();
        let (origin_x, origin_y) = req.origin();
        let palette = req.palette_len();
        let stride = req.stride();
        let size = |low: i32, high: i32| u32::try_from(i64::from(high) - i64::from(low) + 1).ok();
        let (Some(width), Some(height)) = (size(area.x1, area.x2), size(area.y1, area.y2)) else {
            return Err(TargetError::Geometry);
        };
        let (Some(panel_width), Some(panel_height)) =
            (size(panel.x1, panel.x2), size(panel.y1, panel.y2))
        else {
            return Err(TargetError::Geometry);
        };
        let (Ok(x), Ok(y)) = (usize::try_from(origin_x), usize::try_from(origin_y)) else {
            return Err(TargetError::Geometry);
        };
        let Some(data) = req.pixels().get(palette..) else {
            return Err(TargetError::Geometry);
        };
        let source = Source {
            data,
            stride,
            x,
            y,
            width: width as usize,
            height: height as usize,
            rotation,
        };
        let rectangle = Rectangle::new(
            Point::new(panel.x1, panel.y1),
            Size::new(panel_width, panel_height),
        );
        match T::Color::fill(&mut self.target, format, &rectangle, &source) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(TargetError::Target(error)),
            Err(Refusal::Format) => Err(TargetError::Format(format)),
            Err(Refusal::Geometry) => Err(TargetError::Geometry),
        }
    }
}

impl<T> Flush for DrawTargetFlush<T>
where
    T: DrawTarget + Send + 'static,
    T::Color: TargetColor,
    T::Error: Send + 'static,
{
    fn flush(&mut self, mut req: FlushRequest<'_>) {
        let last = req.is_last();
        if let Err(error) = self.draw(&mut req) {
            self.fail(error);
        }
        if let (true, Some(frame_end)) = (last, self.frame_end) {
            if let Err(error) = frame_end(&mut self.target) {
                self.fail(TargetError::Target(error));
            }
        }
    }

    fn accepts_format(format: sys::lv_color_format_t) -> bool {
        T::Color::accepts(format)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use embedded_graphics_core::pixelcolor::GrayColor;
    use embedded_graphics_core::{
        Pixel,
        geometry::{OriginDimensions, Point, Size},
        prelude::PointsIter,
    };
    use std::vec::Vec;
    use walk::Decode;

    /// A target that records every color with its position.
    struct Collect<C> {
        seen: Vec<(Point, C)>,
        calls: usize,
    }

    impl<C> Collect<C> {
        fn new() -> Self {
            Self {
                seen: Vec::new(),
                calls: 0,
            }
        }
    }

    impl<C: PixelColor> OriginDimensions for Collect<C> {
        fn size(&self) -> Size {
            Size::new(1000, 1000)
        }
    }

    impl<C: PixelColor> DrawTarget for Collect<C> {
        type Color = C;
        type Error = ();

        fn draw_iter<I: IntoIterator<Item = Pixel<C>>>(&mut self, _: I) -> Result<(), ()> {
            panic!("the adapter calls fill_contiguous");
        }

        fn fill_contiguous<I: IntoIterator<Item = C>>(
            &mut self,
            area: &Rectangle,
            colors: I,
        ) -> Result<(), ()> {
            self.calls += 1;
            self.seen.extend(area.points().zip(colors));
            Ok(())
        }
    }

    fn decode<C, D: Decode<C>>(bytes: &[u8], pixel: usize) -> C {
        D::decode(bytes, pixel * D::BITS)
    }

    #[test]
    fn every_decoder_gives_the_color_of_known_bytes() {
        // RGB565: little endian, red in the high bits.
        assert_eq!(
            decode::<Rgb565, Rgb565Little>(&[0x1F, 0xF8], 0),
            Rgb565::new(31, 0, 31)
        );
        assert_eq!(
            decode::<Rgb565, Rgb565Little>(&[0, 0, 0xE0, 0x07], 1),
            Rgb565::new(0, 63, 0)
        );
        // RGB565_SWAPPED: the same colors with the bytes in the other order.
        assert_eq!(
            decode::<Rgb565, Rgb565Big>(&[0xF8, 0x1F], 0),
            Rgb565::new(31, 0, 31)
        );
        // RGB888 and XRGB8888: blue first.
        assert_eq!(
            decode::<Rgb888, Bgr24>(&[0, 0, 0, 3, 2, 1], 1),
            Rgb888::new(1, 2, 3)
        );
        assert_eq!(
            decode::<Rgb888, Bgr32>(&[3, 2, 1, 0xFF], 0),
            Rgb888::new(1, 2, 3)
        );
        // Rgb666 drops the two low bits of each channel.
        assert_eq!(
            decode::<Rgb666, Bgr24>(&[0xFF, 0x80, 0x07], 0),
            Rgb666::new(1, 32, 63)
        );
        assert_eq!(decode::<Gray8, Luminance>(&[1, 2, 3], 2), Gray8::new(3));
        // I1: most significant bit first.
        let bits = [0b1010_0001, 0b0100_0000];
        let on: Vec<usize> = (0..16)
            .filter(|&i| decode::<BinaryColor, Bit>(&bits, i) == BinaryColor::On)
            .collect();
        assert_eq!(on, [0, 2, 7, 9]);
    }

    #[test]
    fn the_walk_follows_the_stride_and_the_origin() {
        // Three rows of 4 bytes, 2 pixels of 16 bits used in each; the area
        // starts at column 1 of row 1.
        let data: Vec<u8> = (0..12).collect();
        let source = Source {
            data: &data,
            stride: 4,
            x: 1,
            y: 1,
            width: 1,
            height: 2,
            rotation: Rotation::Degrees0,
        };
        let mut target = Collect::new();
        let rectangle = Rectangle::new(Point::new(5, 6), Size::new(1, 2));
        assert!(matches!(
            Rgb565::fill(
                &mut target,
                sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565,
                &rectangle,
                &source
            ),
            Ok(Ok(()))
        ));
        // Pixel (1, 1) holds bytes 6 and 7, pixel (1, 2) bytes 10 and 11.
        let expected = [
            (
                Point::new(5, 6),
                Rgb565::from(RawU16::new(u16::from_le_bytes([6, 7]))),
            ),
            (
                Point::new(5, 7),
                Rgb565::from(RawU16::new(u16::from_le_bytes([10, 11]))),
            ),
        ];
        assert_eq!(target.seen, expected);
    }

    #[test]
    fn an_indexed_area_that_starts_inside_a_byte_is_read_bit_by_bit() {
        // Rows of 2 bytes; the area is 4 pixels wide from column 6.
        let data = [0b0000_0011, 0b1100_0000, 0b0000_0001, 0b1000_0000];
        let source = Source {
            data: &data,
            stride: 2,
            x: 6,
            y: 0,
            width: 4,
            height: 2,
            rotation: Rotation::Degrees0,
        };
        let mut target = Collect::new();
        let rectangle = Rectangle::new(Point::new(0, 0), Size::new(4, 2));
        let format = sys::lv_color_format_t_LV_COLOR_FORMAT_I1;
        assert!(matches!(
            BinaryColor::fill(&mut target, format, &rectangle, &source),
            Ok(Ok(()))
        ));
        let colors: Vec<BinaryColor> = target.seen.iter().map(|&(_, c)| c).collect();
        use BinaryColor::{Off, On};
        assert_eq!(colors, [On, On, On, On, Off, On, On, Off]);
    }

    #[test]
    fn an_area_larger_than_the_slice_draws_nothing() {
        let data = [0u8; 16];
        let format = sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565;
        let rectangle = Rectangle::new(Point::new(0, 0), Size::new(4, 2));
        let area = |width, height, x, y, stride| Source {
            data: &data,
            stride,
            x,
            y,
            width,
            height,
            rotation: Rotation::Degrees0,
        };
        let mut target = Collect::<Rgb565>::new();
        // 4 × 2 pixels of 2 bytes in rows of 8 bytes fit exactly.
        assert!(matches!(
            Rgb565::fill(&mut target, format, &rectangle, &area(4, 2, 0, 0, 8)),
            Ok(Ok(()))
        ));
        let refused = [
            // One row too many.
            area(4, 3, 0, 0, 8),
            // A row that ends past its stride.
            area(4, 2, 1, 0, 8),
            // An origin past the slice.
            area(4, 2, 0, 2, 8),
            // A height of 0.
            area(4, 0, 0, 0, 8),
            // A width of 0: the walk would never end.
            area(0, 2, 0, 0, 8),
            // Products that overflow.
            area(4, 2, usize::MAX, 0, 8),
            area(4, usize::MAX, 0, 0, 8),
            area(4, 2, 0, usize::MAX, 8),
            area(4, 2, 0, 0, usize::MAX),
        ];
        let before = target.calls;
        for source in &refused {
            assert!(matches!(
                Rgb565::fill(&mut target, format, &rectangle, source),
                Err(Refusal::Geometry)
            ));
        }
        assert_eq!(target.calls, before);
    }

    /// A target that reads every color it is given and notes the size
    /// hint of the colors before the first one.
    struct ReadAll {
        count: usize,
        hint: (usize, Option<usize>),
    }

    impl OriginDimensions for ReadAll {
        fn size(&self) -> Size {
            Size::new(1000, 1000)
        }
    }

    impl DrawTarget for ReadAll {
        type Color = Rgb565;
        type Error = ();

        fn draw_iter<I: IntoIterator<Item = Pixel<Rgb565>>>(&mut self, _: I) -> Result<(), ()> {
            panic!("the adapter calls fill_contiguous");
        }

        fn fill_contiguous<I: IntoIterator<Item = Rgb565>>(
            &mut self,
            _: &Rectangle,
            colors: I,
        ) -> Result<(), ()> {
            let colors = colors.into_iter();
            self.hint = colors.size_hint();
            self.count = colors.count();
            Ok(())
        }
    }

    #[test]
    fn the_colors_end_after_the_last_pixel_with_an_exact_size_hint() {
        let data = [0u8; 16];
        let source = Source {
            data: &data,
            stride: 8,
            x: 0,
            y: 0,
            width: 3,
            height: 2,
            rotation: Rotation::Degrees0,
        };
        let rectangle = Rectangle::new(Point::new(0, 0), Size::new(3, 2));
        let mut target = ReadAll {
            count: 0,
            hint: (0, None),
        };
        let format = sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565;
        assert!(matches!(
            Rgb565::fill(&mut target, format, &rectangle, &source),
            Ok(Ok(()))
        ));
        assert_eq!(target.hint, (6, Some(6)));
        assert_eq!(target.count, 6);
    }

    #[test]
    fn a_huge_stride_does_not_overflow_after_the_last_row() {
        // The stride is the largest one whose bit count fits in `usize`.
        // The area is valid (one row, at column 1), but the start of the
        // row after it would overflow.
        let data = [0u8; 4];
        let source = Source {
            data: &data,
            stride: usize::MAX / 8,
            x: 1,
            y: 0,
            width: 1,
            height: 1,
            rotation: Rotation::Degrees0,
        };
        let rectangle = Rectangle::new(Point::new(0, 0), Size::new(1, 1));
        let mut target = ReadAll {
            count: 0,
            hint: (0, None),
        };
        let format = sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565;
        assert!(matches!(
            Rgb565::fill(&mut target, format, &rectangle, &source),
            Ok(Ok(()))
        ));
        assert_eq!(target.count, 1);
    }

    #[test]
    fn a_format_of_another_family_is_refused() {
        let data = [0u8; 16];
        let source = Source {
            data: &data,
            stride: 8,
            x: 0,
            y: 0,
            width: 1,
            height: 1,
            rotation: Rotation::Degrees0,
        };
        let rectangle = Rectangle::new(Point::new(0, 0), Size::new(1, 1));
        let mut target = Collect::<Rgb565>::new();
        assert!(matches!(
            Rgb565::fill(
                &mut target,
                sys::lv_color_format_t_LV_COLOR_FORMAT_XRGB8888,
                &rectangle,
                &source
            ),
            Err(Refusal::Format)
        ));
        assert!(target.seen.is_empty());
    }

    #[test]
    fn each_color_accepts_its_formats_only() {
        use sys::*;
        let all = [
            lv_color_format_t_LV_COLOR_FORMAT_RGB565,
            lv_color_format_t_LV_COLOR_FORMAT_RGB565_SWAPPED,
            lv_color_format_t_LV_COLOR_FORMAT_RGB888,
            lv_color_format_t_LV_COLOR_FORMAT_XRGB8888,
            lv_color_format_t_LV_COLOR_FORMAT_ARGB8888,
            lv_color_format_t_LV_COLOR_FORMAT_L8,
            lv_color_format_t_LV_COLOR_FORMAT_AL88,
            lv_color_format_t_LV_COLOR_FORMAT_A8,
            lv_color_format_t_LV_COLOR_FORMAT_I1,
            lv_color_format_t_LV_COLOR_FORMAT_RGB565A8,
        ];
        let accepted =
            |accepts: fn(lv_color_format_t) -> bool| all.iter().filter(|&&f| accepts(f)).count();
        assert_eq!(accepted(Rgb565::accepts), 2);
        assert_eq!(accepted(Rgb888::accepts), 2);
        assert_eq!(accepted(Rgb666::accepts), 2);
        assert_eq!(accepted(Gray8::accepts), 1);
        assert_eq!(accepted(BinaryColor::accepts), 1);
    }

    #[test]
    fn the_adapter_keeps_the_first_error_and_counts_every_failure() {
        let mut adapter = DrawTargetFlush::new(Collect::<Rgb565>::new());
        assert_eq!(adapter.failed_flushes(), 0);
        assert!(adapter.take_error().is_none());
        adapter.fail(TargetError::Geometry);
        adapter.fail(TargetError::Unsupported);
        assert_eq!(adapter.failed_flushes(), 2);
        assert_eq!(adapter.take_error(), Some(TargetError::Geometry));
        // The count restarts with the error.
        assert_eq!(adapter.failed_flushes(), 0);
        assert!(adapter.take_error().is_none());
        adapter.failed = u16::MAX - 1;
        adapter.fail(TargetError::Unsupported);
        adapter.fail(TargetError::Unsupported);
        adapter.fail(TargetError::Unsupported);
        assert_eq!(adapter.failed_flushes(), u16::MAX);
        assert_eq!(adapter.take_error(), Some(TargetError::Unsupported));
    }

    const L8_FORMAT: sys::lv_color_format_t = sys::lv_color_format_t_LV_COLOR_FORMAT_L8;
    const ROTATIONS: [Rotation; 4] = [
        Rotation::Degrees0,
        Rotation::Degrees90,
        Rotation::Degrees180,
        Rotation::Degrees270,
    ];

    /// The column and row of the area, as `(width, height)` pixels, that
    /// the pixel `(tx, ty)` of the rotated area shows. Written from the
    /// inverse of `lv_display_rotate_area`, not from the walk.
    fn shown(
        rotation: Rotation,
        (w, h): (usize, usize),
        (tx, ty): (usize, usize),
    ) -> (usize, usize) {
        match rotation {
            Rotation::Degrees0 => (tx, ty),
            Rotation::Degrees90 => (w - 1 - ty, tx),
            Rotation::Degrees180 => (w - 1 - tx, h - 1 - ty),
            Rotation::Degrees270 => (ty, h - 1 - tx),
        }
    }

    /// The size of the rotated area.
    fn rotated_size(rotation: Rotation, w: usize, h: usize) -> (u32, u32) {
        match rotation {
            Rotation::Degrees90 | Rotation::Degrees270 => (h as u32, w as u32),
            _ => (w as u32, h as u32),
        }
    }

    fn luminances(rotation: Rotation, source: &Source<'_>) -> Vec<u8> {
        let (width, height) = rotated_size(rotation, source.width, source.height);
        let rectangle = Rectangle::new(Point::new(0, 0), Size::new(width, height));
        let mut target = Collect::<Gray8>::new();
        assert!(matches!(
            Gray8::fill(&mut target, L8_FORMAT, &rectangle, source),
            Ok(Ok(()))
        ));
        assert_eq!(target.seen.len(), (width * height) as usize);
        target.seen.iter().map(|&(_, color)| color.luma()).collect()
    }

    #[test]
    fn each_rotation_reads_the_area_in_the_order_of_the_panel() {
        // Two rows of three pixels. The pixel at column c of row r is
        // 10 r + c, and the fourth byte of a row is padding.
        let data = [0, 1, 2, 99, 10, 11, 12, 99];
        let source = |rotation| Source {
            data: &data,
            stride: 4,
            x: 0,
            y: 0,
            width: 3,
            height: 2,
            rotation,
        };
        // A quarter turn (90): the right column of the area is the top row
        // of the panel. The second one (270): the left column is the top
        // row, from the bottom to the top.
        assert_eq!(
            luminances(Rotation::Degrees0, &source(Rotation::Degrees0)),
            [0, 1, 2, 10, 11, 12]
        );
        assert_eq!(
            luminances(Rotation::Degrees90, &source(Rotation::Degrees90)),
            [2, 12, 1, 11, 0, 10]
        );
        assert_eq!(
            luminances(Rotation::Degrees180, &source(Rotation::Degrees180)),
            [12, 11, 10, 2, 1, 0]
        );
        assert_eq!(
            luminances(Rotation::Degrees270, &source(Rotation::Degrees270)),
            [10, 0, 11, 1, 12, 2]
        );
    }

    #[test]
    fn a_rotated_area_follows_the_stride_and_the_origin_of_the_buffer() {
        // Five rows of 8 bytes; the area is 3 × 2 pixels from column 2 of
        // row 1. The value of a byte is its index.
        let data: Vec<u8> = (0..40).collect();
        for rotation in ROTATIONS {
            let source = Source {
                data: &data,
                stride: 8,
                x: 2,
                y: 1,
                width: 3,
                height: 2,
                rotation,
            };
            let (width, _) = rotated_size(rotation, 3, 2);
            let colors = luminances(rotation, &source);
            for (index, &luma) in colors.iter().enumerate() {
                let t = (index % width as usize, index / width as usize);
                let (column, row) = shown(rotation, (3, 2), t);
                assert_eq!(
                    usize::from(luma),
                    (1 + row) * 8 + 2 + column,
                    "{rotation:?} {t:?}"
                );
            }
        }
    }

    #[test]
    fn an_indexed_area_is_rotated_bit_by_bit() {
        // Seven pixels from column 3 of a row of 2 bytes: the area crosses
        // a byte boundary. Three rows.
        let data = [
            0b1011_0010,
            0b0110_1001,
            0b0001_1110,
            0b1100_0111,
            0b1010_1010,
            0b0101_0101,
        ];
        let bit = |column: usize, row: usize| {
            let position = 3 + column;
            (data[row * 2 + position / 8] >> (7 - position % 8)) & 1 == 1
        };
        for rotation in ROTATIONS {
            let source = Source {
                data: &data,
                stride: 2,
                x: 3,
                y: 0,
                width: 7,
                height: 3,
                rotation,
            };
            let (width, height) = rotated_size(rotation, 7, 3);
            let rectangle = Rectangle::new(Point::new(0, 0), Size::new(width, height));
            let mut target = Collect::<BinaryColor>::new();
            let format = sys::lv_color_format_t_LV_COLOR_FORMAT_I1;
            assert!(matches!(
                BinaryColor::fill(&mut target, format, &rectangle, &source),
                Ok(Ok(()))
            ));
            assert_eq!(target.seen.len(), 21);
            for (index, &(_, color)) in target.seen.iter().enumerate() {
                let t = (index % width as usize, index / width as usize);
                let (column, row) = shown(rotation, (7, 3), t);
                assert_eq!(
                    color == BinaryColor::On,
                    bit(column, row),
                    "{rotation:?} {t:?}"
                );
            }
        }
    }

    #[test]
    fn a_rotated_walk_refuses_what_a_plain_one_refuses() {
        let data = [0u8; 16];
        let format = sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565;
        for rotation in ROTATIONS {
            let area = |width, height, x, y, stride| Source {
                data: &data,
                stride,
                x,
                y,
                width,
                height,
                rotation,
            };
            let (width, height) = rotated_size(rotation, 4, 2);
            let rectangle = Rectangle::new(Point::new(0, 0), Size::new(width, height));
            let mut target = Collect::<Rgb565>::new();
            assert!(matches!(
                Rgb565::fill(&mut target, format, &rectangle, &area(4, 2, 0, 0, 8)),
                Ok(Ok(()))
            ));
            let refused = [
                area(4, 3, 0, 0, 8),
                area(4, 2, 1, 0, 8),
                area(4, 2, 0, 2, 8),
                area(4, 0, 0, 0, 8),
                area(0, 2, 0, 0, 8),
                area(4, 2, usize::MAX, 0, 8),
                area(4, usize::MAX, 0, 0, 8),
                area(usize::MAX, 2, 0, 0, 8),
                area(4, 2, 0, usize::MAX, 8),
                area(4, 2, 0, 0, usize::MAX),
            ];
            let before = target.calls;
            for source in &refused {
                assert!(
                    matches!(
                        Rgb565::fill(&mut target, format, &rectangle, source),
                        Err(Refusal::Geometry)
                    ),
                    "{rotation:?}"
                );
            }
            assert_eq!(target.calls, before);
        }
    }

    #[test]
    fn a_rectangle_of_the_wrong_size_draws_nothing() {
        let data = [0u8; 16];
        let format = sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565;
        for rotation in ROTATIONS {
            let source = Source {
                data: &data,
                stride: 8,
                x: 0,
                y: 0,
                width: 4,
                height: 2,
                rotation,
            };
            let (width, height) = rotated_size(rotation, 4, 2);
            let mut target = Collect::<Rgb565>::new();
            // The size of the area on the panel for the other quarter turn
            // of the same family, and the size of the unrotated area for a
            // quarter turn.
            for size in [
                Size::new(height, width),
                Size::new(width + 1, height),
                Size::new(width, height + 1),
            ] {
                let rectangle = Rectangle::new(Point::new(0, 0), size);
                assert!(matches!(
                    Rgb565::fill(&mut target, format, &rectangle, &source),
                    Err(Refusal::Geometry)
                ));
            }
            assert_eq!(target.calls, 0);
        }
    }

    #[test]
    fn a_rotated_walk_ends_after_the_last_pixel_with_an_exact_size_hint() {
        let data = [0u8; 4];
        let format = sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565;
        for rotation in ROTATIONS {
            // The stride is the largest one whose bit count fits in `usize`:
            // the start of a row before the first or after the last one
            // would wrap. The area is two pixels of one row.
            let source = Source {
                data: &data,
                stride: usize::MAX / 8,
                x: 0,
                y: 0,
                width: 2,
                height: 1,
                rotation,
            };
            let (width, height) = rotated_size(rotation, 2, 1);
            let rectangle = Rectangle::new(Point::new(0, 0), Size::new(width, height));
            let mut target = ReadAll {
                count: 0,
                hint: (0, None),
            };
            assert!(matches!(
                Rgb565::fill(&mut target, format, &rectangle, &source),
                Ok(Ok(()))
            ));
            assert_eq!(target.hint, (2, Some(2)), "{rotation:?}");
            assert_eq!(target.count, 2);
        }
    }

    /// A target that reads the colors one by one and notes the size hint
    /// before each `next` call and after the iterator ended.
    struct Stepwise {
        hints: Vec<(usize, Option<usize>)>,
    }

    impl OriginDimensions for Stepwise {
        fn size(&self) -> Size {
            Size::new(1000, 1000)
        }
    }

    impl DrawTarget for Stepwise {
        type Color = Rgb565;
        type Error = ();

        fn draw_iter<I: IntoIterator<Item = Pixel<Rgb565>>>(&mut self, _: I) -> Result<(), ()> {
            panic!("the adapter calls fill_contiguous");
        }

        fn fill_contiguous<I: IntoIterator<Item = Rgb565>>(
            &mut self,
            _: &Rectangle,
            colors: I,
        ) -> Result<(), ()> {
            let mut colors = colors.into_iter();
            loop {
                self.hints.push(colors.size_hint());
                if colors.next().is_none() {
                    break;
                }
            }
            // After the end, the iterator stays at its end.
            for _ in 0..2 {
                assert!(colors.next().is_none());
                self.hints.push(colors.size_hint());
            }
            Ok(())
        }
    }

    #[test]
    fn the_size_hint_counts_down_to_zero_for_every_rotation_and_shape() {
        let data = [0u8; 64];
        let format = sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565;
        // The first area has more columns than rows. The second has one
        // column: its runs are one pixel long at 0 and 180 degrees, and it is
        // one run of five pixels at 90 and 270 degrees. The third is one pixel.
        for (width, height) in [(3usize, 2usize), (1, 5), (1, 1)] {
            for rotation in ROTATIONS {
                let source = Source {
                    data: &data,
                    stride: 8,
                    x: 0,
                    y: 0,
                    width,
                    height,
                    rotation,
                };
                let (panel_width, panel_height) = rotated_size(rotation, width, height);
                let rectangle =
                    Rectangle::new(Point::new(0, 0), Size::new(panel_width, panel_height));
                let mut target = Stepwise { hints: Vec::new() };
                assert!(matches!(
                    Rgb565::fill(&mut target, format, &rectangle, &source),
                    Ok(Ok(()))
                ));
                let count = width * height;
                // One hint before each color, one before the `next` call
                // that ends the iterator, and two after the end.
                let expected: Vec<(usize, Option<usize>)> = (0..=count)
                    .rev()
                    .map(|left| (left, Some(left)))
                    .chain([(0, Some(0)); 2])
                    .collect();
                assert_eq!(target.hints, expected, "{rotation:?} {width}x{height}");
            }
        }
    }

    /// `lv_draw_rotate` is the helper that LVGL offers to drivers
    /// (`lv_draw_sw_rotate` is its old name); LVGL does not call it during a
    /// refresh. The walk must give the pixels of its result, row by row.
    #[test]
    #[cfg(not(miri))]
    fn the_walk_gives_the_pixels_that_lvgl_rotates() {
        fn check<C, D>(format: sys::lv_color_format_t)
        where
            C: TargetColor + core::fmt::Debug,
            D: Decode<C>,
        {
            let bytes = D::BITS / 8;
            let (width, height) = (5usize, 3usize);
            // LVGL divides the strides by the size of a pixel: 4 bytes cover
            // every format, and there is padding in each row.
            let stride = (width * bytes).next_multiple_of(4) + 4;
            // Distinct bytes, so that a pixel that moved is seen.
            let data: Vec<u8> = (0..stride * height).map(|i| (i * 7 + 3) as u8).collect();
            for rotation in &ROTATIONS[1..] {
                let rotation = *rotation;
                let (rotated_width, rotated_height) = rotated_size(rotation, width, height);
                let (rotated_width, rotated_height) =
                    (rotated_width as usize, rotated_height as usize);
                let rotated_stride = (rotated_width * bytes).next_multiple_of(4) + 4;
                let mut rotated = std::vec![0u8; rotated_stride * rotated_height];
                // SAFETY: both buffers hold the rows that LVGL reads and
                // writes for these sizes and strides.
                unsafe {
                    sys::lv_draw_rotate(
                        data.as_ptr().cast(),
                        rotated.as_mut_ptr().cast(),
                        width as i32,
                        height as i32,
                        stride as i32,
                        rotated_stride as i32,
                        match rotation {
                            Rotation::Degrees90 => {
                                sys::lv_display_rotation_t_LV_DISPLAY_ROTATION_90
                            }
                            Rotation::Degrees180 => {
                                sys::lv_display_rotation_t_LV_DISPLAY_ROTATION_180
                            }
                            _ => sys::lv_display_rotation_t_LV_DISPLAY_ROTATION_270,
                        },
                        format,
                    );
                }
                let source = Source {
                    data: &data,
                    stride,
                    x: 0,
                    y: 0,
                    width,
                    height,
                    rotation,
                };
                let rectangle = Rectangle::new(
                    Point::new(0, 0),
                    Size::new(rotated_width as u32, rotated_height as u32),
                );
                let mut target = Collect::<C>::new();
                assert!(matches!(
                    C::fill(&mut target, format, &rectangle, &source),
                    Ok(Ok(()))
                ));
                for (index, (_, color)) in target.seen.into_iter().enumerate() {
                    let (x, y) = (index % rotated_width, index / rotated_width);
                    let bit = (y * rotated_stride + x * bytes) * 8;
                    assert_eq!(color, D::decode(&rotated, bit), "{rotation:?} ({x}, {y})");
                }
            }
        }
        use sys::*;
        check::<Rgb565, Rgb565Little>(lv_color_format_t_LV_COLOR_FORMAT_RGB565);
        check::<Rgb888, Bgr24>(lv_color_format_t_LV_COLOR_FORMAT_RGB888);
        check::<Rgb888, Bgr32>(lv_color_format_t_LV_COLOR_FORMAT_XRGB8888);
        check::<Gray8, Luminance>(lv_color_format_t_LV_COLOR_FORMAT_L8);
    }
}
