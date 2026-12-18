# Write a display driver

This guide connects a screen to LVGL. It covers a `Flush` driver that
sends rendered pixels, the draw buffers in `static`s, and the checks that
lvgl-rust makes when the geometry changes.

## What you need

- An initialised session (`lvgl_rust::init`). See the
  [first application tutorial](../tutorials/first-application.md).
- A way to send pixels to the panel: SPI, a parallel bus, a framebuffer.
- The color format the panel takes, matching `LV_COLOR_FORMAT_DEFAULT`
  or a `color_depth_*` feature ([Configure LVGL](configure-lvgl.md)).

## Steps

### 1. Implement `Flush`

LVGL gives each rendered area to `Flush::flush` in a `FlushRequest`:

```rust
use lvgl_rust::{Flush, FlushRequest};

struct Panel {
    // the SPI bus, the pins, ...
}

impl Flush for Panel {
    fn flush(&mut self, mut req: FlushRequest<'_>) {
        let area = req.area();     // lv_area_t: x1, y1, x2, y2, inclusive
        let stride = req.stride(); // bytes between the starts of two rows
        let width = (area.x2 - area.x1 + 1) as usize;
        let bytes_per_row = width * 2; // RGB565
        for (row, y) in req.pixels().chunks(stride).zip(area.y1..=area.y2) {
            // send &row[..bytes_per_row] for line `y`, columns x1..=x2
            let _ = (row, y, bytes_per_row);
        }
    } // returning tells LVGL the buffer is free again
}
```

- In partial mode, `pixels()` is `stride` × area height bytes, plus the
  palette for an indexed format (see below). In direct and full modes it is
  the whole buffer, rows of the screen.
- For an indexed color format (I1, I2, I4 and I8), `pixels()` starts with
  the palette that LVGL reserves. `req.palette_len()` gives its size: 8, 16,
  64 or 1024 bytes. For the other formats it is 0. The rows start after the
  palette. Read the length first, then skip the palette:

  ```rust
  let skip = req.palette_len();
  let rows = &mut req.pixels()[skip..];
  ```

  In partial mode the slice then ends with the last row of the area. In
  direct and full modes, row `y` of the screen starts at
  `palette_len + y * stride`.
- `pixels()` is `&mut [u8]`. You may convert in place (swap bytes, rotate)
  before you send.
- The driver must be `Send + 'static`. LVGL calls it from
  `Lvgl::timer_handler`, with the lock held.
- `flush` runs inside a callback level. `Lvgl::enter` always fails there
  with `Error::Reentrant`. This holds when the application runs the refresh
  with a session, and also when raw code runs it with no session
  (`lv_refr_now` or `lv_timer_handler`). LVGL renders while it calls
  `flush`, so no object call can be safe there.

A `FlushRequest` also describes the pixels, so that a driver does not read
this from the display with raw calls:

| Method | Value |
| --- | --- |
| `color_format()` | The color format of the pixels (`lv_color_format_t`). Compare it with the `sys::lv_color_format_t_LV_COLOR_FORMAT_*` constants. |
| `palette_len()` | The palette bytes at the start of `pixels()`: 8, 16, 64 or 1024 for I1, I2, I4 and I8, otherwise 0. |
| `is_last()` | `true` for the last area of the refresh. Send a frame end command to the panel, or swap a frame buffer, after that flush. |
| `rotation()` | The `Rotation` of the display (`Degrees0`, `Degrees90`, `Degrees180` or `Degrees270`). |
| `rotated_area()` | `area()` on the panel, after `lv_display_rotate_area`. The same as `area()` without rotation. |

LVGL renders in the coordinates of the rotated screen and does not rotate
the pixels, with one exception: when `LV_DRAW_TRANSFORM_USE_MATRIX` is 1 and
the application calls `lv_display_set_matrix_rotation`, LVGL rotates the
pixels with the matrix of the layer (`lv_refr.c:1002-1058`). In direct and
full modes the buffer then has the original resolution (`lv_refr.c:916-919`).
Without matrix rotation, and with `Display::set_rotation`, the driver sends
the pixels to `rotated_area()` in the order that the rotation needs. Setting the
orientation in the panel is simpler when the panel supports it: create the
display with the rotated resolution and keep `Rotation::Degrees0`.
`rotated_area()` rotates `area()` as it is, offset included.

To refuse the color formats that the driver cannot send, implement
`Flush::accepts_format`. It has no `self`. It returns `true` for every
format by default:

```rust
use lvgl_rust::{Flush, FlushRequest, sys};

impl Flush for Panel {
    fn flush(&mut self, req: FlushRequest<'_>) {
        // ...
    }

    fn accepts_format(format: sys::lv_color_format_t) -> bool {
        format == sys::lv_color_format_t_LV_COLOR_FORMAT_RGB565
    }
}
```

`Display::create`, `Display::create_boxed` and the geometry setters of
step 5 call it. See the errors in steps 3 and 5.

`lv_display_create` sets the color format of a new display to
`LV_COLOR_FORMAT_DEFAULT` (`lvgl-rust-sys/lvgl/src/display/lv_display.c:93`).
A driver that refuses this format (for example one that accepts only
`LV_COLOR_FORMAT_RGB565_SWAPPED`) can never create a display, unless
`lv_conf.h` or a `color_depth_*` feature sets a default format that the
driver accepts.

### 2. Declare the cell and the draw buffers as statics

```rust
use lvgl_rust::{DisplayCell, DrawBuf};

const WIDTH: usize = 320;
const HEIGHT: usize = 240;
const BYTES_PER_PIXEL: usize = 2; // RGB565

static PANEL: DisplayCell<Panel> = DisplayCell::new();
// A tenth of the screen each: 320 × 24 × 2 = 15 360 bytes.
static BUF_A: DrawBuf<{ WIDTH * BYTES_PER_PIXEL * 24 }> = DrawBuf::new();
static BUF_B: DrawBuf<{ WIDTH * BYTES_PER_PIXEL * 24 }> = DrawBuf::new();
```

`DisplayCell` holds the driver and the state of the display that the crate
keeps. `DrawBuf` is aligned to `LV_DRAW_BUF_ALIGN`. The display that uses
them claims both until the display is deleted. Both live in `.bss`, so no
heap is needed.

### 3. Create the display

```rust
use lvgl_rust::{Display, DrawBuffers, RenderMode};

let display = Display::create(
    &mut lv,
    &PANEL,
    Panel { /* ... */ },
    WIDTH as u32,
    HEIGHT as u32,
    DrawBuffers::double(&BUF_A, &BUF_B),
    RenderMode::Partial,
)?;
```

- `DrawBuffers::single(&BUF)` uses one buffer. LVGL waits for each flush
  before it renders the next area. `DrawBuffers::double(&A, &B)` renders
  into one buffer while the other buffer is sent. LVGL uses the size of the
  smaller buffer.
- `RenderMode::Partial` renders areas in turn into buffers of at least one
  row. `RenderMode::Direct` renders in place into screen-sized buffers.
  `RenderMode::Full` renders the whole screen into screen-sized buffers.
- The first display becomes the default display. `display.set_default(&mut
  lv)` changes it.

`Display::create` fails with:

| Error | When |
| --- | --- |
| `Error::AlreadyOwned` | The cell or a buffer is in use, or both buffers are the same `static`. |
| `Error::InvalidArg` | A size is 0 or above `LV_COORD_MAX`, a buffer is too small for `mode` (one row in partial mode, the screen otherwise), or `Flush::accepts_format` of the driver refuses the default color format of the display. In the last case the crate deletes the new display and drops the driver. |
| `Error::OutOfMemory` | LVGL could not allocate the display. |

The returned `Display` is two pointers (8 bytes on 32-bit targets). If you
drop it, the display stays (with the `debug-counters` feature,
`DebugCounters::read().leaked` counts it). Delete the display explicitly
with `display.try_delete(&mut lv)`. This call deletes the screens of the
display, drops the driver and releases the cell and the buffers. While a
flush is pending, it fails with `Error::Busy` and gives the display back.
The drop of the driver runs inside a callback level: `Lvgl::enter` fails
there with `Error::Reentrant`, also when raw code deletes the display with no
session.

To read or change the driver after the creation, call
`PANEL.driver_mut(&mut lv)`. It returns `Some(&mut Panel)` while the cell is
claimed, and `None` before `Display::create` and after `try_delete`. For
example, a driver can keep the first error of a transfer, and the
application can read it in its main loop:

```rust
if let Some(panel) = PANEL.driver_mut(&mut lv) {
    // read an error that `flush` stored, reset the panel, ...
    let _ = panel;
}
```

The reference borrows `lv`. While you keep it, you cannot call
`lv.timer_handler()`, any other method that needs `&mut Lvgl`, or a view or a
getter (shared calls need `&Lvgl`, and `lv` is borrowed exclusively). So no
flush can run meanwhile. A flush that you deferred does not prevent the call: the
completion (`FlushDone`) never touches the driver. Displays on LVGL's heap
(`Display::create_boxed`) have no cell and no accessor.

### 4. Complete flushes from DMA or an interrupt (optional)

To return from `flush` before the transfer ends, call
`FlushRequest::defer`. The buffer stays busy until you complete the
returned `FlushDone` with `ready()` or drop it:

```rust
use core::cell::RefCell;
use critical_section::Mutex;
use lvgl_rust::{Flush, FlushDone, FlushRequest};

static PENDING: Mutex<RefCell<Option<FlushDone>>> = Mutex::new(RefCell::new(None));

impl Flush for Panel {
    fn flush(&mut self, mut req: FlushRequest<'_>) {
        start_dma(req.pixels());
        let done = req.defer();
        critical_section::with(|cs| *PENDING.borrow_ref_mut(cs) = Some(done));
    }
}

// In the DMA-complete interrupt handler:
fn dma_complete() {
    if let Some(done) = critical_section::with(|cs| PENDING.borrow_ref_mut(cs).take()) {
        done.ready(); // one Release store
    }
}
```

`FlushDone` is `Send`. You can complete it safely from an interrupt.

### 5. Change the geometry at run time (optional)

These methods take `&mut Lvgl` and check that the draw buffers still hold
what LVGL will render:

| Method | Fails with |
| --- | --- |
| `set_resolution(&mut lv, width, height)` | `InvalidArg` for 0, a size above `LV_COORD_MAX` or one whose buffer sizes would wrap LVGL's 32-bit arithmetic, or a color format that `accepts_format` refuses (the same for every setter below); `TooSmall` if the buffers cannot hold a row of the new width (partial mode) or the new screen (full and direct modes). |
| `set_rotation(&mut lv, Rotation::Degrees90)` | `TooSmall` if the buffers cannot hold what LVGL renders once the resolutions are swapped. The driver rotates the pixels it sends. |
| `set_color_format(&mut lv, DisplayFormat::Rgb565Swapped)` | `InvalidArg` if `accepts_format` refuses the format (the display keeps its old format); `TooSmall` if the buffers cannot hold the screen or row in the new format. |
| `set_render_mode(&mut lv, RenderMode::Full)` | `TooSmall` unless the buffers hold the whole screen (partial mode always succeeds). |
| `set_tile_count(&mut lv, count)` | `InvalidArg` outside `1..=255` or above the buffer size in bytes. |

`DisplayFormat` has `Rgb565`, `Rgb565Swapped` (for SPI panels that take
the high byte first), `Rgb888`, `Xrgb8888`, `Argb8888`, `L8`, `Al88` and
`A8`. Each needs its `LV_DRAW_SW_SUPPORT_*` option in `lv_conf.h`.
`display.resolution(&lv)` returns the size after rotation.

### 6. Keep the driver on LVGL's heap instead (optional, feature `heap`)

`Display::create_boxed` takes the same arguments without the cell. The
driver and the state of the crate go in one block of the heap of LVGL. The
crate frees the block when the display is deleted:

```rust
let display = Display::create_boxed(
    &mut lv,
    Panel { /* ... */ },
    WIDTH as u32,
    HEIGHT as u32,
    DrawBuffers::single(&BUF_A),
    RenderMode::Partial,
)?;
```

It fails with `Error::OutOfMemory` if the block cannot be allocated. The
draw buffers stay `static`s.

### 7. Draw on an embedded-graphics target (optional, feature `embedded-graphics`)

Panel crates such as `mipidsi`, `st7735-lcd` and `ssd1306` implement the
`DrawTarget` trait of `embedded-graphics-core` 0.4. `DrawTargetFlush` is a
`Flush` driver that sends each flushed area to such a target. You do not
write `flush`:

```rust
use lvgl_rust::{Display, DisplayCell, DrawBuf, DrawBuffers, DrawTargetFlush, RenderMode};

static PANEL: DisplayCell<DrawTargetFlush<mipidsi::Display<..>>> = DisplayCell::new();
static BUF: DrawBuf<{ 240 * 32 * 2 }> = DrawBuf::new();

let display = Display::create(
    &mut lv,
    &PANEL,
    DrawTargetFlush::new(panel),
    240,
    320,
    DrawBuffers::single(&BUF),
    RenderMode::Partial,
)?;

// In the main loop, with `&mut Lvgl`:
if let Some(driver) = PANEL.driver_mut(&mut lv) {
    if let Some(error) = driver.take_error() {
        // Reset the panel with `driver.target_mut()`, then invalidate the screen.
    }
}
```

For a target that keeps a frame buffer and sends it on request, give a
function that runs after the last area of each refresh:
`DrawTargetFlush::new(oled).with_frame_end(|oled| oled.flush())`.

The color of the target decides the color format of the display
([`TargetColor`](../reference/api-overview.md) lists the pairs).
`Display::create` and the geometry setters of step 5 refuse another format
with `Error::InvalidArg`. The display starts in the format of
`LV_COLOR_FORMAT_DEFAULT` or of the `color_depth_*` feature: use the feature
that matches the target. For an `Rgb565` panel, render in `RGB565` and not
in `RGB565_SWAPPED`: the panel crates swap the bytes themselves.

What the adapter does not do:

- It makes one `fill_contiguous` call for each area, and the call returns
  only when the target has finished: no DMA, no overlap of rendering and
  transfer, so one draw buffer is enough. Write a `Flush` driver as in step 4
  when the panel needs that.
- It makes no second buffer for a rotation. See the next section.
- It stops no refresh on an error. It keeps the first `TargetError` and
  counts the failures (`failed_flushes`) until `take_error`.

#### Rotation with an embedded-graphics target

The best way to rotate is the panel. Set the orientation in the panel driver
(`mipidsi::options::Orientation`), create the LVGL display with the rotated
resolution and keep `Rotation::Degrees0`. This costs nothing for each pixel.

`Display::set_rotation` also works, as software rotation. LVGL renders in the
coordinates of the rotated screen. For each area, the adapter sends the pixels
to `FlushRequest::rotated_area()` (the panel in its own orientation) with one
`fill_contiguous` call, and reads the draw buffer in the order of the rows of
the panel. It needs no second buffer. Partial, direct and full modes all work,
for every color that the adapter accepts.

- Software rotation reads the buffer with one stride between two pixels for
  90 and 270 degrees. This is slow on a processor with a data cache. Use it
  when the panel cannot rotate.
- The adapter refuses matrix rotation (`lv_display_set_matrix_rotation`) and
  a rotation together with a display offset (`lv_display_set_offset`). It
  draws nothing and records `TargetError::Unsupported`. The reason for the
  offset: LVGL adds the offset to the area before the flush, and it does not
  say where the rotated area lies on the panel. Without rotation the offset
  works.

## Pitfalls

- **Complete deferred flushes elsewhere.** LVGL may need the buffer again
  before `timer_handler` returns (to flush the next area, or to render
  into it with a single buffer). Then it spins on the thread that runs
  `timer_handler` until the flush completes. Complete the flush from an
  interrupt or another thread. Never complete it later on that same
  thread, or LVGL waits forever.
- **Do not start a session in `flush`.** Keep the data that the driver
  needs in the driver, or send it from `flush` to the thread that holds
  access (for example through an atomic value or a queue). The next
  session can then act on it.
- **Size buffers for the mode.** Direct and full modes need buffers that
  hold the whole screen. Partial mode needs at least one row. More rows
  mean fewer flushes for each refresh.
- **Raw calls bypass the checks.** `display.as_ptr()` gives the
  `lv_display_t` for raw calls. LVGL itself checks buffer sizes only when
  they are set, and only with `LV_USE_CHECK_ARG`. A raw
  `lv_display_set_resolution` can make LVGL render past the buffers. A raw
  `lv_display_set_color_format` bypasses `Flush::accepts_format`: a driver
  that must not misread pixels checks the format of the data it gets. After
  such a call, every setter of step 5 fails while the format is refused. The
  general way out is a raw `lv_display_set_color_format` to an accepted
  format whose pixels the draw buffers hold: the raw call checks no size.
  `set_color_format` works only if `DisplayFormat` names that format
  and the draw buffers fit it.
- **Ticks and the timer handler still have to run.** LVGL draws nothing
  unless something calls `tick_inc` (or sets a tick callback) and
  `Lvgl::timer_handler` runs regularly.

## See also

- [Write an input driver](write-an-input-driver.md)
- [Use the heap](use-the-heap.md)
- [Errors reference](../reference/errors.md)
