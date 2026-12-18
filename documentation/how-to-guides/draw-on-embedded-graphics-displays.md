# Draw on an embedded-graphics display

This guide shows LVGL on a panel whose driver crate implements the
`DrawTarget` trait of embedded-graphics. Such crates are `mipidsi`,
`st7735-lcd` and `ssd1306`. The `DrawTargetFlush` adapter of lvgl-rust is
the `Flush` driver of the display. You do not write `flush`.

## What you need

- A panel crate whose type implements `DrawTarget` of
  `embedded-graphics-core` 0.4. The type and its error must be `Send` and
  `'static`.
- An initialised session (`lvgl_rust::init`) and a tick. See the
  [first application tutorial](../tutorials/first-application.md).
- A `lv_conf.h` for lvgl-rust ([Configure LVGL](configure-lvgl.md)).

The snippets for `mipidsi`, `st7735-lcd`, `ssd1306` and the simulator
name the crate versions that they were checked against: `mipidsi` 0.10.0,
`st7735-lcd` 0.10.0, `ssd1306` 0.10.0 and `embedded-graphics-simulator`
0.8.0. They are illustrations: the workspace builds only the simulator
(the [example](../../lvgl-rust/examples/embedded_graphics.rs)), and not the
panel crates. The types of your board support crate (`Spi`, `Dc`, `Rst`,
`Delay`) replace the names in the snippets.

## Steps

### 1. Enable the feature

```toml
[dependencies]
lvgl-rust = { version = "0.4", features = ["embedded-graphics", "color_depth_16"] }
```

The feature adds the dependency `embedded-graphics-core` 0.4. The adapter has
no allocation and no `unsafe` code. Panel crates use the same crate, so Cargo
uses one copy. lvgl-rust re-exports it as `lvgl_rust::embedded_graphics_core`.

### 2. Choose the color and the LVGL format

The color of the target decides the formats that the display can have.
`Display::create` refuses a display whose default format the color does not
accept. The default format comes from the `color_depth_*` feature (or from
`LV_COLOR_FORMAT_DEFAULT` in `lv_conf.h`).

| Color of the target | Feature | LVGL format | Bytes per pixel in the draw buffer |
| --- | --- | --- | --- |
| `Rgb565` | `color_depth_16` | `RGB565` or `RGB565_SWAPPED` | 2 |
| `Rgb888` | `color_depth_24` or `color_depth_32` | `RGB888` or `XRGB8888` | 3 or 4 |
| `Rgb666` | `color_depth_24` or `color_depth_32` | `RGB888` or `XRGB8888` | 3 or 4 |
| `Gray8` | `color_depth_8` | `L8` | 1 |
| `BinaryColor` | `color_depth_1` | `I1` | 1 bit, plus an 8-byte palette |

- `Display::create` refuses a default format that the color does not accept.
  A display can change its format at run time with
  `display.set_color_format(&mut lv, DisplayFormat::Rgb565Swapped)`, but only
  to another format that the color accepts: `RGB565` and `RGB565_SWAPPED`, or
  `RGB888` and `XRGB8888`. The format needs its `LV_DRAW_SW_SUPPORT_*`
  option. `DisplayFormat` has no `I1`: use `color_depth_1` for a monochrome
  panel.
- The adapter accepts only the formats of the table. It refuses a format of
  another family (an `RGB888` buffer for an `Rgb565` target), and the
  formats with alpha (`ARGB8888`, `AL88`, `A8`).
- Render in `RGB565` for a panel crate that takes `Rgb565`. The panel crate
  swaps the bytes itself. `RGB565_SWAPPED` also works: the software renderer
  of LVGL blends directly into the swapped format, and the adapter decodes
  it. It gives no gain with this adapter, because the adapter converts each
  pixel to an `Rgb565` color in both formats. Do not set `LV_COLOR_16_SWAP`
  to 1: LVGL then swaps the bytes in place before the flush, and the adapter
  reads wrong colors.
- `Rgb666` takes the six high bits of each channel of the LVGL pixel.

When the default format is wrong, `Display::create` fails with
`Error::InvalidArg` at start-up. It deletes the new display and drops the
driver. See [Errors](../reference/errors.md#invalidarg).

### 3. Create the display (illustration: `mipidsi` 0.10.0)

`mipidsi` sends the pixels of one `fill_contiguous` call in one address
window. It copies them into the buffer that the application gives to
`SpiInterface`, then writes the buffer on the SPI bus. The buffer must be
`'static`, because the driver is in a `static`. This example uses
`StaticCell` of the `static_cell` crate:

```rust
use lvgl_rust::embedded_graphics_core::geometry::OriginDimensions;
use lvgl_rust::{Display, DisplayCell, DrawBuf, DrawBuffers, DrawTargetFlush, RenderMode};
use mipidsi::{Builder, interface::SpiInterface, models::ST7789};
use static_cell::StaticCell;

type Panel = mipidsi::Display<SpiInterface<'static, Spi, Dc>, ST7789, Rst>;

// The bytes of one SPI write. A larger buffer means fewer writes.
static SPI_BUFFER: StaticCell<[u8; 512]> = StaticCell::new();
static PANEL: DisplayCell<DrawTargetFlush<Panel>> = DisplayCell::new();
// 32 rows of 240 pixels, 2 bytes each: 15 360 bytes.
static DRAW_BUFFER: DrawBuf<{ 240 * 32 * 2 }> = DrawBuf::new();

// `spi` is an `embedded_hal::spi::SpiDevice` (for example an
// `embedded_hal_bus::spi::ExclusiveDevice`), `dc` and `rst` are output pins.
let interface = SpiInterface::new(spi, dc, SPI_BUFFER.init([0; 512]));
let panel = Builder::new(ST7789, interface)
    .reset_pin(rst)
    .display_size(240, 320)
    .init(&mut delay)
    .unwrap();
// The size of the target is the resolution of the display.
let size = panel.size();

let display = Display::create(
    &mut lv,
    &PANEL,
    DrawTargetFlush::new(panel),
    size.width,
    size.height,
    DrawBuffers::single(&DRAW_BUFFER),
    RenderMode::Partial,
)?;
```

- Use one draw buffer. The adapter returns from `flush` only when the target
  has taken the pixels, so LVGL never renders while a transfer runs. A second
  buffer costs memory and gives no gain.
- On an ESP32, build the `SpiDevice` from the SPI driver of `esp-hal` in the
  same way. The adapter code does not change.
- The tick and `Lvgl::timer_handler` still have to run. See the
  [tutorial](../tutorials/first-application.md).

Other panel crates follow the same steps:

- `st7735-lcd` 0.10.0: `ST7735::new(spi, dc, rst, rgb, inverted, width,
  height)`, then `init(&mut delay)`. Its target is `Rgb565` and its error is
  `()`.
- `ssd1306` 0.10.0: see step 6.
- `embedded-graphics-simulator` 0.8.0: `SimulatorDisplay::<Rgb565>::new(Size::new(w, h))`.
  See step 9 and the [example](../../lvgl-rust/examples/embedded_graphics.rs).

### 4. Send the frame end to targets that buffer

Some targets keep a frame buffer and send it on request. `ssd1306` in
buffered graphics mode is such a target. Nothing appears on the screen until
the application sends the frame. Give a function to `with_frame_end`. The adapter calls it after the last area of each refresh
(`FlushRequest::is_last`), also when an area failed:

```rust
let driver = DrawTargetFlush::new(oled).with_frame_end(|oled| oled.flush());
```

The function has the type `fn(&mut T) -> Result<(), T::Error>`. It cannot
capture a value. An error of the function is kept like any other error
(step 7).

The target and the frame end function run inside `flush`. They cannot start
a session: `Lvgl::enter` fails there with `Error::Reentrant`.

The simulator needs no frame end function. It shows its frame when the main
loop calls `Window::update` (step 9). A function pointer cannot capture the
`Window`, so `with_frame_end` cannot reach it.

### 5. Choose the render mode and the buffer size

| Mode | Draw buffer | How the adapter draws |
| --- | --- | --- |
| `RenderMode::Partial` | At least one row of the screen. More rows mean fewer `fill_contiguous` calls for each refresh. | One call for each area that LVGL renders. |
| `RenderMode::Direct` | The whole screen (240 × 320 × 2 = 153 600 bytes in the example). | One call for each changed area. The adapter reads the area at its position in the buffer. |
| `RenderMode::Full` | The whole screen. | One call for the whole screen of each refresh. |

- Use partial mode on a microcontroller. A refresh then needs only the
  memory of a few rows. Direct and full modes need the RAM of a whole screen,
  for example an external PSRAM.
- The size in bytes of a partial buffer is the width, times the number of
  rows, times the bytes per pixel of step 2. For rotation by 90 or 270
  degrees, the width is the height of the panel.
- A monochrome buffer has an 8-byte palette in front of the rows. For a
  128 × 64 display with 8 rows, the buffer needs 8 + 16 × 8 = 136 bytes. A
  row of 128 pixels has 16 bytes. LVGL rounds each area of an `I1` display
  to whole bytes, so on a panel whose width is not a multiple of 8, the last
  area can go past the panel. The target must clip it, as the `DrawTarget`
  contract requires.
- `Display::create` fails with `Error::InvalidArg` when a buffer is too
  small for the mode. [Write a display driver](write-a-display-driver.md#3-create-the-display)
  lists the other errors.

### 6. Draw on a monochrome panel (illustration: `ssd1306` 0.10.0)

Enable `color_depth_1`. The target color is `BinaryColor`, and a set bit of
the LVGL pixel is `On`. The adapter skips the 8-byte palette, because LVGL does not fill it for a
display:

```rust
use lvgl_rust::{Display, DisplayCell, DrawBuf, DrawBuffers, DrawTargetFlush, RenderMode};
use ssd1306::{I2CDisplayInterface, Ssd1306, mode::BufferedGraphicsMode, prelude::*};

type Oled = Ssd1306<I2CInterface<I2c>, DisplaySize128x64, BufferedGraphicsMode<DisplaySize128x64>>;

static OLED: DisplayCell<DrawTargetFlush<Oled>> = DisplayCell::new();
// The 8-byte palette, then 8 rows of 16 bytes.
static DRAW_BUFFER: DrawBuf<136> = DrawBuf::new();

let mut oled = Ssd1306::new(I2CDisplayInterface::new(i2c), DisplaySize128x64, DisplayRotation::Rotate0)
    .into_buffered_graphics_mode();
oled.init().unwrap();

let display = Display::create(
    &mut lv,
    &OLED,
    DrawTargetFlush::new(oled).with_frame_end(|oled| oled.flush()),
    128,
    64,
    DrawBuffers::single(&DRAW_BUFFER),
    RenderMode::Partial,
)?;
```

`ssd1306` draws with `draw_iter` into a frame buffer in RAM. The frame end
function sends the part of the frame that changed.

### 7. Read the errors

`Flush::flush` returns nothing, and LVGL cannot report a failed transfer.
The adapter keeps the first error since the last `take_error`, and counts
every failure. It does not stop: the next areas of the refresh are still
sent, and each flush completes, so LVGL never waits on a failed transfer.
LVGL does not draw a failed area again.

Read the driver in the main loop, where you hold `&mut Lvgl`:

```rust
use lvgl_rust::TargetError;

let mut failed = false;
if let Some(driver) = PANEL.driver_mut(&mut lv) {
    if let Some(error) = driver.take_error() {
        // `failed_flushes()` was reset by `take_error`.
        match error {
            TargetError::Target(_bus_error) => { /* log it */ }
            _ => { /* the display or the format is wrong */ }
        }
        // Reset the panel through the target.
        let _panel: &mut Panel = driver.target_mut();
        failed = true;
    }
}
// Draw the whole screen again.
if failed {
    if let Some(screen) = lv.screen_active() {
        let _ = screen.invalidate();
    }
}
```

- `TargetError` is `#[non_exhaustive]`. `Target(E)` holds an error of
  `fill_contiguous` or of the frame end function. `Format` means that raw
  code changed the color format to one that the target does not accept.
  `Geometry` is never expected. `Unsupported` means matrix rotation, or
  rotation together with a display offset (step 8). Nothing is drawn for the
  last three.
- `failed_flushes()` counts the failures since the last `take_error`, and
  saturates at `u16::MAX`. Each failed area counts 1, and each failed frame
  end function counts 1. So one flush can count 2: a failed last area and a
  failed frame end function. The feature `debug-counters` does not count them.
- `driver_mut` borrows `lv`. While you keep the reference, no LVGL call can
  run. Drop it before `lv.timer_handler()` or any view call.

### 8. Rotate the display

The best way is the panel. Set the orientation in the panel driver
(`mipidsi::options::Orientation` through `Builder::orientation`). Read the
size of the target afterwards, create the LVGL display with it, and keep
`Rotation::Degrees0`. This costs nothing for each pixel.

`display.set_rotation(&mut lv, Rotation::Degrees90)` also works, as software
rotation. LVGL renders in the coordinates of the rotated screen. For each
area, the adapter sends the pixels to `FlushRequest::rotated_area()` (the
panel, in its own orientation) with one `fill_contiguous` call. It reads the
draw buffer in the order of the rows of the panel and needs no second
buffer. All three render modes work, for every color that the adapter
accepts. The size of the target stays the size of the panel.

The adapter refuses two cases. It draws nothing for them and records
`TargetError::Unsupported`:

- matrix rotation (`lv_display_set_matrix_rotation`, only with raw calls and
  `LV_DRAW_TRANSFORM_USE_MATRIX 1`);
- software rotation together with a display offset
  (`lv_display_set_offset`, only with raw calls). LVGL adds the offset to the
  area before the flush and does not say where the rotated area lies on the
  panel. Without rotation the offset works.

Software rotation of 90 and 270 degrees reads the buffer with one stride
between two pixels. This is slow on a processor with a data cache. Use it
only when the panel cannot rotate.

### 9. Look at the result on a computer (optional)

The simulator is a `DrawTarget` that you run on a computer. The workspace
example draws the screen of the tutorial without a window, checks pixels, and
saves a PNG file:

```sh
mise run example
DEP_LV_CONFIG_PATH="$PWD/lvgl-rust/conf" cargo run -p lvgl-rust \
    --features embedded-graphics --example embedded_graphics -- screen.png
```

Run both commands from the root of the repository. The build script reads a
relative `DEP_LV_CONFIG_PATH` from the directory of `lvgl-rust-sys`, so the
path must be absolute.

The example uses `embedded-graphics-simulator` with `default-features =
false`. This needs no SDL, and so it runs in continuous integration.

To see a window in your own project, keep the default features of the
simulator. They need the SDL2 library on your computer:

```toml
[dependencies]
embedded-graphics-simulator = "0.8"
```

```rust
use embedded_graphics_simulator::{OutputSettingsBuilder, SimulatorEvent, Window};

let mut window = Window::new("LVGL", &OutputSettingsBuilder::new().scale(2).build());
'running: loop {
    {
        let mut guard = Guard(LVGL.lock().unwrap());
        let mut lv = Lvgl::enter(&mut guard)?;
        lvgl_rust::tick_inc(16);
        lv.timer_handler();
        if let Some(driver) = PANEL.driver_mut(&mut lv) {
            // Sleeps to keep 60 frames each second.
            window.update(driver.target());
        }
    }
    if window.events().any(|event| event == SimulatorEvent::Quit) {
        break 'running;
    }
}
```

`Guard` and `LVGL` are the lock and the guard of the
[tutorial](../tutorials/first-application.md). The window needs one
`update` before `events`. Send the mouse events of the window to your
[input driver](write-an-input-driver.md).

## Performance

[Overhead measurements](../reference/overhead.md#display-refresh-through-the-embedded-graphics-adapter)
give the cost of the adapter. They compare it with a hand-written `Flush`
that copies the bytes of the draw buffer into the same frame:

- The adapter reads each pixel, decodes it to a color and gives it to the
  target through an iterator. For a whole screen of 128 × 64 pixels without
  rotation, a refresh with the adapter takes 9729.5 ns and a refresh with
  the hand-written driver 2671.0 ns. Each figure is the whole refresh: the
  rendering of LVGL plus the flush. The adapter costs 0.86 ns more for each
  pixel. For a block of 24 × 12 pixels the
  difference is 1.22 ns for each pixel. A panel crate converts each color
  again and sends the bytes over the bus, which costs more.
- The adapter has no buffer. A `DrawTargetFlush<T>` holds a pointer (the
  frame end function), an `Option<TargetError<T::Error>>` and a 2-byte
  failure count, rounded up to the alignment of a pointer. That is 16 B on
  32-bit targets when `T::Error` has at most 4 bytes (`Infallible` included).
  A larger error type makes the option larger. The size of `T` comes on top. Its code, for a target that discards its
  pixels, is 1694 B on `thumbv6m-none-eabi` and 1712 B on
  `riscv32imc-unknown-none-elf`
  ([firmware measurements](../reference/overhead.md#cost-of-the-embedded-graphics-adapter)).
  The panel crate comes on top.

The figures are from one host and one run: read the
[measurements page](../reference/overhead.md) for the method and the
current values.

Write a hand-written `Flush` driver instead
([Write a display driver](write-a-display-driver.md)) when one of these is
true:

- The panel needs DMA, so that LVGL renders the next area while the bus
  sends the last one. Use two draw buffers and `FlushRequest::defer`
  ([step 4 of that guide](write-a-display-driver.md#4-complete-flushes-from-dma-or-an-interrupt-optional)).
  The adapter does not overlap rendering and transfer.
- The panel takes the bytes of the draw buffer as they are, so that no
  decode is necessary. The driver then sends the rows of `pixels()` without
  a conversion.
- The panel has a fast fill command. The adapter never calls `fill_solid`:
  a solid area also goes through `fill_contiguous` with one color for each
  pixel.

## Pitfalls

- **The target and its error must be `Send` and `'static`.** The driver lives
  in a `static`. A panel driver that borrows a buffer needs a `'static`
  buffer (`StaticCell`, or a `static`).
- **The size of the target is the resolution that the target reports.** Create
  the display with that size (`target.size()`). A target clips what
  does not fit, so a wrong size gives a cut or shifted picture and no error.
- **`RGB565` and `RGB565_SWAPPED`.** Render in `RGB565` for a panel crate. See
  step 2.
- **One draw buffer is enough.** There is no overlap of rendering and
  transfer. A second buffer wastes RAM.
- **A buffered target shows nothing without a frame end.** For `ssd1306`
  in buffered mode, give `with_frame_end`. For the simulator, call
  `Window::update` from the main loop through `driver_mut` (step 9). You can
  also send the frame of any buffered target from the main loop.
- **Do not change the color format with raw calls.** A raw
  `lv_display_set_color_format` bypasses the checks. The adapter then draws
  nothing and records `TargetError::Format`. The way out is a raw call back
  to an accepted format.
- **A refused format fails at start-up.** `Error::InvalidArg` from
  `Display::create` or `set_color_format` means that the color of the target
  and the format of LVGL do not match. Check the `color_depth_*` feature.
- **Do not call LVGL from the target.** The target and the frame end function
  run inside the flush. `Lvgl::enter` fails there.

## See also

- [Write a display driver](write-a-display-driver.md)
- [Write an input driver](write-an-input-driver.md)
- [Overhead measurements](../reference/overhead.md)
- [Cargo features](../reference/features.md)
- [Errors reference](../reference/errors.md)
