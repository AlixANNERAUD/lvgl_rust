# lvgl-rust: safe, no_std Rust bindings for LVGL 9

[![crates.io](https://img.shields.io/crates/v/lvgl-rust.svg)](https://crates.io/crates/lvgl-rust)
[![docs.rs](https://img.shields.io/docsrs/lvgl-rust)](https://docs.rs/lvgl-rust)
[![CI](https://github.com/AlixANNERAUD/lvgl_rust/actions/workflows/ci.yml/badge.svg)](https://github.com/AlixANNERAUD/lvgl_rust/actions/workflows/ci.yml)
[![codecov](https://codecov.io/gh/AlixANNERAUD/lvgl_rust/graph/badge.svg)](https://codecov.io/gh/AlixANNERAUD/lvgl_rust)
[![LVGL](https://img.shields.io/badge/LVGL-9.6.1-blue)](https://github.com/lvgl/lvgl)
[![no_std](https://img.shields.io/badge/no__std-no%20alloc-success)](https://docs.rs/lvgl-rust)
[![MSRV 1.85](https://img.shields.io/badge/MSRV-1.85-informational)](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/Cargo.toml)
[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/LICENSE)

**Embedded GUIs in safe Rust, on top of [LVGL](https://lvgl.io) 9.** `lvgl-rust`
wraps LVGL's widgets, styles, events, timers, animations, subjects and
display and input drivers in a safe, `no_std` API. The API is generated at
build time for your `lv_conf.h`. It needs no allocator and takes no lock. It
runs on ESP32, STM32, nRF, RP2040 and other Cortex-M and RISC-V
microcontrollers, on embedded Linux, in WebAssembly and on desktop
simulators. You can reach the raw C API in `lvgl_rust::sys`.

| At a glance | |
| --- | --- |
| Safety | Views borrow the session, deletion needs exclusive access, handles report deleted objects (`Error::Dead`) |
| Heap | None required. With feature `heap`, closures and owned images go on LVGL's heap. With `growable-registry`, the registry grows from the global allocator |
| Locking | None: implement `LvglAccess` on the guard of your own lock |
| Speed | Setter through a view: **1.6 ns**, about the same as the raw call (1.7 ns). Event to a closure: **+2.0 to +2.6 ns** over a raw callback |
| Size | **5182 B** of code, **228 B** of `.bss` on `thumbv6m-none-eabi` with 16 handle slots; **3070 B** and **84 B** with views only |
| Handles | `Handle<W>` and `Owned<W>` are **4 bytes**, `Option` of either too |

The numbers come from the [overhead measurements](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/overhead.md).
`mise run overhead` regenerates them.

## Highlights

- **No dangling objects.** Shared access (`&Lvgl`) gives views (`&Obj`,
  `&Label`, ...). The calls of a view are plain FFI calls and cannot free
  anything. To create, delete, clean or move objects, you need exclusive
  access (`&mut Lvgl` or an `ObjMut`), so no view can exist across these
  calls. `Label::create(&mut parent)?` lends a view of the new object.
  `.handle()?` gives a 4-byte `Handle`. You can store the handle, send it to
  another thread and resolve it later with `get` or `get_mut`. `Owned`
  deletes its object when it is dropped, from any thread.
- **Access decided by an audit, not by hand.** An analysis of the call
  graph of LVGL classifies each generated function. A shared function is a
  view method. An exclusive function is an `ObjMut` method. The analysis
  compiles LVGL to LLVM IR. Any function that can reach a deletion is
  exclusive.
- **Generated for your configuration.** Every widget that your `lv_conf.h`
  enables gets typed methods (29 widget types with the vendored
  configuration). `$OUT_DIR/coverage.txt` lists what stays raw and why.
- **Event handlers without allocation.** Use `obj.on(code, |e| ...)` for a
  closure without captures, `on_with(code, data, ...)` for up to 4 bytes of
  data and `on_static` for a `static` context. Handlers get shared access.
  A handler defers exclusive work with `delete_later` or `lv.post(f, data)`.
  Query and draw codes go to restricted handlers (`on_query`).
- **Constant data in flash.** `const_style![...]` builds a `ConstStyle` in
  `.rodata`. Images (`ImageDsc`), button maps, keyboard layouts, grid
  templates, scale labels, gradients and transitions are `const` and
  `'static`. The compiler checks their shape.
- **Drivers in statics.** `Display::create` with a `Flush` driver and
  `Indev::create` with a `Read` driver keep their state in `static`s of the
  application (`DisplayCell`, `IndevCell`, `DrawBuf`). A flush can complete
  from an interrupt (`FlushRequest::defer`).
- **Timers, animations, subjects, focus groups and async event queues.** The
  crate wraps them, and also widgets that LVGL trusts blindly (charts,
  tables, tile views, calendars), with the checks that LVGL leaves out.

The [API overview](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/api-overview.md)
gives the full list, feature by feature.

## Quick start

```toml
[dependencies]
lvgl-rust = "0.4"
```

Point `DEP_LV_CONFIG_PATH` at the directory that holds your `lv_conf.h`.
For example, set it in `.cargo/config.toml`:
`[env] DEP_LV_CONFIG_PATH = { value =
"lvgl-configuration", relative = true }`.
Add the three OBJ_ID lines of [Configuration](#configuration) to
`lv_conf.h`. Then use this program:

```rust,ignore
use lvgl_rust::{
    Display, DisplayCell, DrawBuf, DrawBuffers, Error, Flush, FlushRequest, Lvgl, LvglAccess,
    RenderMode, WidgetExt,
    enums::EventCode,
    tick_inc,
    widgets::{Button, Label},
};
use std::sync::{Mutex, MutexGuard};

static LVGL: Mutex<()> = Mutex::new(());
struct Guard(#[allow(dead_code)] MutexGuard<'static, ()>);
// SAFETY: every LVGL call of the program holds this mutex.
unsafe impl LvglAccess for Guard {}

struct Panel;
impl Flush for Panel {
    fn flush(&mut self, mut req: FlushRequest<'_>) {
        let (area, pixels) = (req.area(), req.pixels());
        // Send `pixels` for `area` to the panel; returning frees the buffer.
        let _ = (area, pixels);
    }
}
static PANEL: DisplayCell<Panel> = DisplayCell::new();
static BUFFER: DrawBuf<{ 320 * 2 * 24 }> = DrawBuf::new(); // 24 rows of RGB565

fn main() -> Result<(), Error> {
    {
        let mut guard = Guard(LVGL.lock().unwrap());
        let mut lv = lvgl_rust::init(&mut guard)?;
        let _display = Display::create(
            &mut lv, &PANEL, Panel, 320, 240,
            DrawBuffers::single(&BUFFER), RenderMode::Partial,
        )?;

        let mut screen = lv.screen_active_mut().expect("the display has a screen");
        let button = Button::create(&mut screen)?.handle()?; // Handle<Button>
        let mut button = button.get_mut(&mut lv)?;           // ObjMut<Button>
        button.set_size(120, 50);
        button.center();
        let label = Label::create(&mut button)?;             // &Label
        label.set_text_str("Press me")?;
        let label = label.handle()?;
        button.view().on_with(EventCode::CLICKED, label, |e, label| {
            if let Ok(label) = label.get(e.lv()) {
                let _ = label.set_text_str("Clicked");
            }
        })?;
    }
    loop {
        let mut guard = Guard(LVGL.lock().unwrap());
        tick_inc(5);
        let wait = Lvgl::enter(&mut guard)?.timer_handler();
        drop(guard);
        std::thread::sleep(std::time::Duration::from_millis(u64::from(wait.min(5))));
    }
}
```

The [first application tutorial](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/tutorials/first-application.md)
explains each step. The desktop example (`mise run example`,
[`examples/desktop.rs`](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/lvgl-rust/examples/desktop.rs))
uses most of the API and also runs on `wasm32-wasip1`.

## Configuration

The crate relies on the OBJ_ID hooks of LVGL, which it defines. Handles find
objects through the hooks. In every mode (views-only mode too), the hooks
tell the crate which objects are under construction. Add these lines to your
`lv_conf.h`:

```c
#define LV_USE_OBJ_ID 1
#define LV_OBJ_ID_AUTO_ASSIGN 1
#define LV_USE_OBJ_ID_BUILTIN 0
```

Without these lines, the build stops with a `compile_error!` that says what
to add. The hooks cost 4 bytes for each LVGL object (`lv_obj_t::id`). With
the `views-only` feature or `LVGL_RUST_HANDLE_SLOTS=0`, the crate keeps only
views and needs the same three lines. To own the `id` field in that mode, an
application enables the `host-object-ids` feature and defines
`lvgl_rust_host_assign_id` and the four other hooks itself.
`conf/lv_conf.h` is the vendored configuration that the tests of this crate
use.

| Build variable | Default | Effect |
| --- | --- | --- |
| `LVGL_RUST_HANDLE_SLOTS` | 32 | Handle registry slots (8 bytes each on 32-bit targets, plus a 24-byte header), rounded up to a power of two, at most 32768; `0` for views only (8 bytes of state) |
| `LVGL_RUST_POST_SLOTS` | 4 | Entries of the `Lvgl::post` queue, 0 to 255 |
| `LVGL_RUST_MAX_CALLBACK_DEPTH` | 16 | Nested callback depth, 1 to 254; deeper callbacks are skipped |

`DEP_LV_CONFIG_PATH`, `LVGL_CFLAGS` and the other inputs of the LVGL build
are the same as those of [`lvgl-rust-sys`](https://crates.io/crates/lvgl-rust-sys).
See the [build configuration reference](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/build-configuration.md).

## Cargo features

| Feature | Default | Effect |
| --- | :---: | --- |
| `use-string-functions` | yes | C string functions (`strlen`, `strcmp`, ...) in Rust, for targets without a C library |
| `async` | | Event queues (`subscribe`, `StaticQueue`) and `next_event` for async code, no executor dependency |
| `heap` | | Closures and owned values on LVGL's heap: `on_boxed`, `timer_boxed`, `set_src_owned`, `set_src_buffer`, `create_boxed` drivers, and `subscribe_owned` with `async` |
| `allocator` | | LVGL's heap from a Rust allocator (`lvgl_allocator!`, with `LV_USE_STDLIB_MALLOC LV_STDLIB_CUSTOM`) |
| `fmt` | | `Label::set_text_fmt` and `Display for Error` (links `core::fmt`) |
| `defmt` | | `defmt::Format` for `Error`, handles, the event codes and the other public enums and plain types |
| `debug-counters` | | `DebugCounters::read()`: four 16-bit counters (8 bytes of `.bss`) that count what the crate did or refused without returning an error |
| `growable-registry` | | Handle slots beyond `LVGL_RUST_HANDLE_SLOTS`, in chunks from the global allocator (`alloc`) that double the capacity, up to 65,535 slots. The crate never frees chunks. The feature adds 52 B of `.bss` on 32-bit targets with the default 32 slots |
| `free-observer` | | `Lvgl::set_free_observer`: one function that the crate calls for every tracked object that LVGL frees (4 bytes of `.bss`). A host uses it to drop what it keeps for each handle |
| `views-only` | | Borrowed views only, the same as `LVGL_RUST_HANDLE_SLOTS=0`, chosen from `Cargo.toml`. The feature is not additive: one dependent crate that enables it removes handles from the whole build |
| `host-object-ids` | | In views-only mode, the application defines four OBJ_ID hooks and `lvgl_rust_host_assign_id`, and owns the `id` field of each object |
| `external-class-policy` | | The embedding binary defines `lvgl_rust_external_class_policy`, which returns an `ExternalClassPolicy` and can let safe code edit the children of selected classes defined outside the bindings |
| `deferred-delete` | | `DeferredClass`: any thread can queue objects of host classes for deletion, without a session. The next drain deletes them, with or without the registry. The cost is one pointer for each object, four for each class, 5 to 8 bytes of `.bss`. The feature needs a `critical-section` implementation |
| `embedded-graphics` | | `DrawTargetFlush`, a `Flush` driver that draws each flushed area on an embedded-graphics `DrawTarget`, and `TargetColor`, the colors that such a target can take from the pixels of LVGL. Adds the `embedded-graphics-core` dependency |
| `shadcn-theme` | | The shadcn theme of `lvgl-rust-sys` |
| `color_depth_1` ... `color_depth_32` | | LVGL's color depth (1, 8, 16, 24 or 32 bits), as in `lvgl-rust-sys` |

`defmt` and `debug-counters` cost nothing when they are off. The
[features reference](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/features.md)
gives details.

## Overhead

| Operation | lvgl-rust | Raw C call |
| --- | ---: | ---: |
| Shared setter through a view | 1.6 ns | 1.7 ns |
| Resolve a handle, then a shared setter | 3.6 ns | 1.7 ns |
| Event to a handler without captures | 18.6 ns | 16.3 ns |
| Create and delete an object | 1295.5 ns | 1131.6 ns |

The table shows host medians, release profile, on the machine that generated
the page (a virtualised aarch64 host). Compare the two columns. Do not
compare absolute times across machines. The
[overhead measurements](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/overhead.md)
give firmware sizes, per-item costs and the full table.
[Where the costs come from](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/explanation/overhead.md)
explains them.

## Tested refusals

Tests check what the compiler must refuse. Each program of
[`tests/compile-fail/`](https://github.com/AlixANNERAUD/lvgl_rust/tree/main/lvgl-rust/tests/compile-fail)
(a view used after `timer_handler`, two `ObjMut` at once, a view sent to
another thread, a capturing closure given to `on`, an exclusive call from a
handler, ...) must fail to build with the recorded error
(`mise run test-compile-fail`). CI also runs the core under Miri, loom and
AddressSanitizer.

## Documentation

- Tutorial: [your first application](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/tutorials/first-application.md)
- How-to guides: [configure LVGL](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/how-to-guides/configure-lvgl.md),
  [share LVGL between threads](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/how-to-guides/share-lvgl-between-threads.md),
  [write a display driver](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/how-to-guides/write-a-display-driver.md),
  [draw on an embedded-graphics display](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/how-to-guides/draw-on-embedded-graphics-displays.md),
  [write an input driver](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/how-to-guides/write-an-input-driver.md),
  [handle events](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/how-to-guides/handle-events.md),
  [use the heap](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/how-to-guides/use-the-heap.md),
  [receive events asynchronously](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/how-to-guides/receive-events-asynchronously.md),
  [build for embedded targets](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/how-to-guides/build-for-embedded-targets.md),
  [reduce the footprint](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/how-to-guides/reduce-the-footprint.md),
  [migrate from raw bindings](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/how-to-guides/migrate-from-raw-bindings.md),
  [use external fonts](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/how-to-guides/use-external-fonts.md)
- Explanation: [access model](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/explanation/access-model.md),
  [object lifetime](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/explanation/object-lifetime.md),
  [event handlers](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/explanation/event-handlers.md),
  [generated bindings](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/explanation/generated-bindings.md),
  [overhead](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/explanation/overhead.md)
- Reference: [API overview](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/api-overview.md),
  [features](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/features.md),
  [build configuration](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/build-configuration.md),
  [errors](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/errors.md),
  [supported targets](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/supported-targets.md),
  [overhead measurements](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/overhead.md),
  [development tasks](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/development-tasks.md),
  [versioning](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/versioning.md)
- API documentation: [docs.rs](https://docs.rs/lvgl-rust)

## License

MIT, see [LICENSE](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/LICENSE).
LVGL is distributed under its own
[MIT licence](https://github.com/lvgl/lvgl/blob/master/LICENCE.txt).
