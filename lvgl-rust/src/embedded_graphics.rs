//! [`DrawTargetFlush`]: a [`Flush`] driver that draws each flushed area on an
//! embedded-graphics [`DrawTarget`] (feature `embedded-graphics`).
//!
//! The adapter makes one `fill_contiguous` call for each flushed area. It
//! has no buffer and no `unsafe` code: it reads the pixels of the draw
//! buffer and gives them to the target as colors, one at a time.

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
    /// The display is rotated (software rotation is not supported yet), or
    /// it uses matrix rotation.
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
    pub struct Source<'a> {
        pub data: &'a [u8],
        pub stride: usize,
        pub x: usize,
        pub y: usize,
        pub width: usize,
        pub height: usize,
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

    impl Source<'_> {
        /// The bit of the first pixel, if every pixel of the area, and
        /// every row of it, lies inside `data` for pixels of `bits` bits.
        /// An area with no pixel (width or height 0) is refused: `Pixels`
        /// would never end for a width of 0.
        fn origin(&self, bits: usize) -> Option<usize> {
            if self.width == 0 {
                return None;
            }
            let row_bits = self.stride.checked_mul(8)?;
            let first = self
                .y
                .checked_mul(row_bits)?
                .checked_add(self.x.checked_mul(bits)?)?;
            let end_of_row = self.x.checked_add(self.width)?.checked_mul(bits)?;
            let last = self
                .height
                .checked_sub(1)?
                .checked_mul(row_bits)?
                .checked_add(first)?
                .checked_add(self.width.checked_mul(bits)?)?;
            (end_of_row <= row_bits && last.div_ceil(8) <= self.data.len()).then_some(first)
        }
    }

    /// The colors of an area, row by row.
    struct Pixels<'a, C, D> {
        data: &'a [u8],
        stride_bits: usize,
        row_bit: usize,
        bit: usize,
        column: usize,
        width: usize,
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
            self.bit += D::BITS;
            self.column += 1;
            // After the last row the next row does not exist: its start
            // could overflow, so the walk stops here.
            if self.column == self.width && self.left != 0 {
                self.column = 0;
                self.row_bit += self.stride_bits;
                self.bit = self.row_bit;
            }
            Some(color)
        }

        fn size_hint(&self) -> (usize, Option<usize>) {
            (self.left, Some(self.left))
        }
    }

    impl<C, D: Decode<C>> ExactSizeIterator for Pixels<'_, C, D> {}

    /// One `fill_contiguous` call with the pixels of `source`, decoded by
    /// `D`. One instantiation for each decoder: no test of the format for
    /// each pixel.
    pub fn draw<T, D>(
        target: &mut T,
        rectangle: &Rectangle,
        source: &Source<'_>,
    ) -> Result<Result<(), T::Error>, Refusal>
    where
        T: DrawTarget,
        D: Decode<T::Color>,
    {
        let first = source.origin(D::BITS).ok_or(Refusal::Geometry)?;
        // The area lies inside `data`, so its pixel count fits in `usize`.
        let left = source
            .width
            .checked_mul(source.height)
            .ok_or(Refusal::Geometry)?;
        let pixels = Pixels::<T::Color, D> {
            data: source.data,
            stride_bits: source.stride * 8,
            row_bit: first,
            bit: first,
            column: 0,
            width: source.width,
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
/// A target error does not stop the refresh: the adapter keeps the first
/// error, counts the failed flushes and completes each flush. The
/// application reads them with [`take_error`](DrawTargetFlush::take_error),
/// through [`DisplayCell::driver_mut`](crate::DisplayCell::driver_mut).
///
/// Rotation is not supported yet: a rotated display gives
/// [`TargetError::Unsupported`]. Rotate in the panel driver and give LVGL
/// the rotated resolution.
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

    /// The flushes that drew nothing or failed since the last
    /// [`take_error`](DrawTargetFlush::take_error). Saturates at
    /// `u16::MAX`.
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
        if req.rotation() != Rotation::Degrees0 || req.matrix_rotation() {
            return Err(TargetError::Unsupported);
        }
        let area = req.area();
        let (origin_x, origin_y) = req.origin();
        let palette = req.palette_len();
        let stride = req.stride();
        let size = |low: i32, high: i32| u32::try_from(i64::from(high) - i64::from(low) + 1).ok();
        let (Some(width), Some(height)) = (size(area.x1, area.x2), size(area.y1, area.y2)) else {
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
        };
        let rectangle = Rectangle::new(Point::new(area.x1, area.y1), Size::new(width, height));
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
}
