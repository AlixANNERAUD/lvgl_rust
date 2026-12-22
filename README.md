# lvgl-rust: safe Rust bindings for LVGL 9, the embedded GUI library

![lvgl-rust: safe, no_std Rust bindings for LVGL 9](assets/social-banner/social-banner.png)

[![CI](https://github.com/AlixANNERAUD/lvgl_rust/actions/workflows/ci.yml/badge.svg)](https://github.com/AlixANNERAUD/lvgl_rust/actions/workflows/ci.yml)
[![codecov](https://codecov.io/gh/AlixANNERAUD/lvgl_rust/graph/badge.svg)](https://codecov.io/gh/AlixANNERAUD/lvgl_rust)
[![vulnerabilities](https://vulnerabilites.anneraud.fr/badges/83721a0713f21663723008e4950186c7.svg)](https://vulnerabilites.anneraud.fr/organizations/alix_anneraud/projects/lvgl_rust)
[![crates.io: lvgl-rust](https://img.shields.io/crates/v/lvgl-rust.svg?label=lvgl-rust)](https://crates.io/crates/lvgl-rust)
[![docs.rs: lvgl-rust](https://img.shields.io/docsrs/lvgl-rust?label=docs%20lvgl-rust)](https://docs.rs/lvgl-rust)
[![crates.io: lvgl-rust-sys](https://img.shields.io/crates/v/lvgl-rust-sys.svg?label=lvgl-rust-sys)](https://crates.io/crates/lvgl-rust-sys)
[![docs.rs: lvgl-rust-sys](https://img.shields.io/docsrs/lvgl-rust-sys?label=docs%20lvgl-rust-sys)](https://docs.rs/lvgl-rust-sys)
[![LVGL](https://img.shields.io/badge/LVGL-9.6.1-blue)](https://github.com/lvgl/lvgl)
[![no_std](https://img.shields.io/badge/no__std-no%20alloc-success)](documentation/reference/features.md)
[![MSRV 1.85](https://img.shields.io/badge/MSRV-1.85-informational)](Cargo.toml)
[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)

**Build embedded user interfaces in safe Rust with [LVGL](https://lvgl.io) 9.**
One `unsafe impl` for your lock replaces `unsafe` on every call.
`lvgl-rust` gives you safe, `no_std` Rust bindings to LVGL, the
most widely used open-source embedded GUI library. LVGL provides widgets,
styles, events, timers, animations, and display and input drivers. It runs on
microcontrollers (ESP32, STM32, nRF, RP2040, RISC-V), embedded Linux,
WebAssembly and desktop simulators. The bindings are generated at build time
from your own `lv_conf.h`. `lvgl-rust` rules out dangling objects. A view
kept across a call that may delete objects is a compile error. A handle to a
deleted object returns `Error::Dead`.

![A smart-home panel built with lvgl-rust, driven by a scripted pointer](assets/demonstration/demonstration.gif)

This animation is real LVGL output, rendered by lvgl-rust on the host: see [its source](assets/demonstration/src/main.rs).
The same panel runs in your browser as WebAssembly, and you can touch it: [try the demonstration](https://alixanneraud.github.io/lvgl_rust/) ([how it works](documentation/how-to-guides/run-in-a-browser.md)).

| At a glance | |
| --- | --- |
| Safety | No dangling objects: views borrow the session, deletion needs exclusive access, handles report deleted objects. CI checks this with a compile-fail suite, Miri, loom and AddressSanitizer |
| Heap | **None required.** Without feature `heap`, lvgl-rust allocates nothing: drivers, styles and handlers live in `static`s. With it, closures and owned images go on LVGL's own heap |
| Locking | **None.** You supply the lock. The crate takes a proof that you hold it |
| Speed | A setter through a view costs about the same as the raw C call (**1.6 ns** against **1.7 ns**). An event reaches a Rust closure **2.0 to 2.6 ns** later than a raw C callback ([measured](documentation/reference/overhead.md) on the host) |
| Size | **5182 B** of code and **228 B** of `.bss` on a Cortex-M0 (`thumbv6m-none-eabi`) with 16 handle slots, 2.1 % of the test firmware's text ([measured](documentation/reference/overhead.md)) |
| LVGL | 9.6.1, compiled from source by Cargo for your configuration |
| Targets | Cortex-M0 to M33, RISC-V, WebAssembly and Linux, each built in CI (see [Supported platforms](#supported-platforms)) |

## Why lvgl-rust?

LVGL is a C library. Objects are raw pointers. Deleting a parent deletes its
children without notice. An event handler that deletes the object being
dispatched causes a use-after-free. A naive Rust wrapper keeps these bugs
and hides them behind methods that look safe. `lvgl-rust` makes the
compiler rule them out instead.

- **Sound by construction.** A view (`&Obj`, `&Label`) borrows the session,
  so it cannot outlive a call that may delete objects. To create, delete,
  clean or move objects, you need exclusive access (`&mut Lvgl` or an
  `ObjMut`). You can store a `Handle` (4 bytes) and send it between
  threads. A handle resolves to `Error::Dead` when the object is gone,
  whatever deleted it. An audit of the call graph of LVGL decides which LVGL
  function needs which access. Nobody decides it by hand. See
  [the access model](documentation/explanation/access-model.md).
- **No allocator required.** The core and the generated wrappers allocate
  nothing. Constant styles (`const_style!`), images, button maps and grid
  templates stay in flash. Closures and owned images go on LVGL's own heap
  only with feature `heap`.
- **No locking.** The crate never takes a lock. You implement `LvglAccess`
  on the guard of the lock that you already have (a `std` mutex, an RTOS
  mutex or a critical section). Then you get a `Session`. Event handlers
  run with shared access. To do work that needs exclusive access, defer it
  with `delete_later` or `lv.post(f, data)`.
- **Generated for your `lv_conf.h`.** `lvgl-rust-sys` compiles LVGL for your
  configuration. The build script of `lvgl-rust` generates the safe API from
  those exact bindings. Every enabled widget (29 with the vendored
  configuration) gets typed methods. Disabled widgets are absent. You can
  reach anything that is not wrapped yet through `lvgl_rust::sys`.
- **Small, measured overhead.** A shared setter is the raw call. Resolving a
  handle costs 2.3 ns on the reference machine. A session is zero-sized.
  `mise run overhead` regenerates every number.
  [The overhead reference](documentation/reference/overhead.md) publishes
  the numbers.

Other crates fit other needs. [Choosing lvgl-rust or an alternative](documentation/explanation/alternatives.md)
compares lvgl-rust with the `lvgl` crate (`lv_binding_rust`), `oxivgl`,
`rlvgl`, Slint and embedded-graphics. It gives the LVGL version, the safety
model, `no_std` support and the date of the last release of each, with
sources, and says when to pick another crate.

## Quick start

Add the safe crate:

```toml
[dependencies]
lvgl-rust = "0.4"
```

Point `DEP_LV_CONFIG_PATH` at the directory of your `lv_conf.h`, for example
in `.cargo/config.toml`. Then enable the OBJ_ID hooks that the handles need:

```toml
[env]
DEP_LV_CONFIG_PATH = { value = "lvgl-configuration", relative = true }
```

```c
#define LV_USE_OBJ_ID 1
#define LV_OBJ_ID_AUTO_ASSIGN 1
#define LV_USE_OBJ_ID_BUILTIN 0
```

The next program creates a display, a button and a label, and reacts to clicks:

```rust,ignore
use lvgl_rust::{
    Display, DisplayCell, DrawBuf, DrawBuffers, Error, Flush, FlushRequest, Lvgl, LvglAccess,
    RenderMode, WidgetExt,
    enums::EventCode,
    tick_inc,
    widgets::{Button, Label},
};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

/// The lock that serializes every LVGL call, and the proof of holding it.
static LVGL: Mutex<()> = Mutex::new(());
struct Guard(#[allow(dead_code)] MutexGuard<'static, ()>);
// SAFETY: every LVGL call of the program holds this mutex.
unsafe impl LvglAccess for Guard {}

/// The display driver: sends rendered areas to the panel.
struct Panel;
impl Flush for Panel {
    fn flush(&mut self, mut req: FlushRequest<'_>) {
        let area = req.area();
        let pixels = req.pixels();
        // Send `pixels` for `area` to the panel (SPI, DMA, a window, ...).
        // Returning tells LVGL the buffer is free again.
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

        // Creating needs exclusive access to the parent: the active screen.
        let mut screen = lv.screen_active_mut().expect("the display has a screen");
        let button = Button::create(&mut screen)?.handle()?; // Handle<Button>, storable
        let mut button = button.get_mut(&mut lv)?;           // ObjMut<Button>
        button.set_size(120, 50);
        button.center();
        let label = Label::create(&mut button)?;             // &Label, borrows `button`
        label.set_text_str("Press me")?;
        let label = label.handle()?;

        // Handlers get shared access: they can change text, not delete objects.
        button.view().on_with(EventCode::CLICKED, label, |e, label| {
            if let Ok(label) = label.get(e.lv()) {
                let _ = label.set_text_str("Clicked");
            }
        })?;
    }

    loop {
        let mut guard = Guard(LVGL.lock().unwrap());
        tick_inc(5);
        let mut lv = Lvgl::enter(&mut guard)?;
        let wait = lv.timer_handler();
        drop(lv);
        drop(guard);
        std::thread::sleep(Duration::from_millis(u64::from(wait.min(5))));
    }
}
```

The [first application tutorial](documentation/tutorials/first-application.md)
explains this program step by step. The desktop example
(`mise run example`, [`lvgl-rust/examples/desktop.rs`](lvgl-rust/examples/desktop.rs))
uses most of the API: drivers in statics, a clock bound to a
subject, windows with close buttons, a textarea and a keyboard, styles, a
timer and an animation.

## Crates

| Crate | What it is | Use it when |
| --- | --- | --- |
| [`lvgl-rust`](lvgl-rust) | Safe, `no_std` bindings, generated at build time for your `lv_conf.h` | You write an application or a driver in Rust |
| [`lvgl-rust-sys`](lvgl-rust-sys) | Raw `no_std` FFI bindings. It compiles LVGL from source with `cc`, binds it with bindgen and exports the build configuration to dependent crates | You need the C API as it is, or you compile C code (fonts, drivers) against the same headers |
| [`lvgl-rust-gen`](lvgl-rust-gen) | Host-only generator and access audit used by `lvgl-rust`'s build script | Never directly |

Raw and safe code can exist side by side. `lvgl_rust::sys` re-exports
`lvgl-rust-sys`, so you can move a code base to the safe API one module at a
time ([migration guide](documentation/how-to-guides/migrate-from-raw-bindings.md)).

## Supported platforms

| Target | Example hardware | Checked in CI |
| --- | --- | --- |
| `thumbv6m-none-eabi` | Cortex-M0/M0+: RP2040, STM32F0, nRF51 | `lvgl-rust` firmware, with its size budget |
| `thumbv7em-none-eabihf` | Cortex-M4F/M7: STM32F4, STM32H7, nRF52840 | `lvgl-rust` firmware, with handles and views only |
| `thumbv8m.main-none-eabihf` | Cortex-M33: nRF5340, STM32U5 | `lvgl-rust` firmware |
| `riscv32imc-unknown-none-elf` | ESP32-C3 and other RV32IMC cores | `lvgl-rust-sys` build and `lvgl-rust` firmware, with its size budget |
| `wasm32-unknown-unknown` | Browsers, without a C library | Build of both crates |
| `wasm32-wasip1` | WASI runtimes | Tests and the desktop example, run under wasmtime |
| Linux host (`x86_64`) | Desktop simulators, embedded Linux | Full test suite, ASan, Miri, loom |
| `*-emscripten` | Browsers, with Emscripten | Supported by the build script (`EMSDK`), not built in CI |
| Xtensa (ESP32, ESP32-S3) | ESP-IDF or bare metal | Not built in CI: the build script derives clang's triple from Cargo's target |

To configure the C toolchain for each target, read
[build for embedded targets](documentation/how-to-guides/build-for-embedded-targets.md)
and [supported targets](documentation/reference/supported-targets.md).

## Documentation

The [documentation](documentation/README.md) follows the
[Diátaxis](https://diataxis.fr) structure.

| | |
| --- | --- |
| **Tutorial** | [Your first application](documentation/tutorials/first-application.md) |
| **How-to guides** | [Configure LVGL](documentation/how-to-guides/configure-lvgl.md), [share LVGL between threads](documentation/how-to-guides/share-lvgl-between-threads.md), [write a display driver](documentation/how-to-guides/write-a-display-driver.md), [draw on an embedded-graphics display](documentation/how-to-guides/draw-on-embedded-graphics-displays.md), [write an input driver](documentation/how-to-guides/write-an-input-driver.md), [move input to a modal group](documentation/how-to-guides/move-input-to-a-modal-group.md), [handle events](documentation/how-to-guides/handle-events.md), [use the heap](documentation/how-to-guides/use-the-heap.md), [receive events asynchronously](documentation/how-to-guides/receive-events-asynchronously.md), [build for embedded targets](documentation/how-to-guides/build-for-embedded-targets.md), [reduce the footprint](documentation/how-to-guides/reduce-the-footprint.md), [migrate from raw bindings](documentation/how-to-guides/migrate-from-raw-bindings.md), [use external fonts](documentation/how-to-guides/use-external-fonts.md), [host several clients](documentation/how-to-guides/host-several-clients.md), [host-owned object identity](documentation/how-to-guides/host-owned-object-identity.md), [define a custom class](documentation/how-to-guides/define-a-custom-class.md), [delete host objects later](documentation/how-to-guides/delete-host-objects-later.md), [track the widgets created on a display](documentation/how-to-guides/track-created-widgets.md) |
| **Explanation** | [Access model](documentation/explanation/access-model.md), [object lifetime](documentation/explanation/object-lifetime.md), [event handlers](documentation/explanation/event-handlers.md), [generated bindings](documentation/explanation/generated-bindings.md), [overhead](documentation/explanation/overhead.md), [choosing lvgl-rust or an alternative](documentation/explanation/alternatives.md) |
| **Reference** | [API overview](documentation/reference/api-overview.md), [features](documentation/reference/features.md), [build configuration](documentation/reference/build-configuration.md), [errors](documentation/reference/errors.md), [supported targets](documentation/reference/supported-targets.md), [overhead measurements](documentation/reference/overhead.md), [development tasks](documentation/reference/development-tasks.md), [versioning](documentation/reference/versioning.md) |

The API documentation is on [docs.rs](https://docs.rs/lvgl-rust).

## Frequently asked questions

**How do I use LVGL from Rust?** Add `lvgl-rust`. Point `DEP_LV_CONFIG_PATH`
at your `lv_conf.h`. Then follow the [quick start](#quick-start). Cargo
compiles LVGL from source. You need a C compiler for your target and
`libclang` for bindgen.

**Does it work without `std` or an allocator?** Yes. Both crates are
`#![no_std]`, and `lvgl-rust` allocates nothing. LVGL itself uses the heap
that your `lv_conf.h` selects (its built-in heap by default). With feature
`allocator`, LVGL uses a Rust allocator.

**Can I keep my existing raw LVGL code?** Yes. The safe crate builds on
`lvgl-rust-sys` and does not change it. `as_ptr()` and `Obj::from_raw`
convert between the two layers while you migrate.

**What does the safety cost?** Each handle resolution or event costs a few
nanoseconds. A setter through a view costs nothing. The safe layer takes a
few kilobytes of flash. See
[the measurements](documentation/reference/overhead.md) and
[where the costs come from](documentation/explanation/overhead.md).

## Contributing

Issues and pull requests are welcome. The repository uses
[mise](https://mise.jdx.dev) for the toolchain and for tasks that mirror CI:

```sh
git submodule update --init --recursive
mise install
mise run check      # format, clippy, the fast tests and the lvgl-rust tests, as before a push
mise tasks          # every task: tests, cross builds, size gate, audit, ...
```

[Development tasks](documentation/reference/development-tasks.md) describes
each task. [`AGENTS.md`](AGENTS.md) describes the architecture and the rules
for changes. Commit messages follow `type: summary` (`feat:`, `fix:`,
`docs:`, ...).

## License

MIT, see [LICENSE](LICENSE). LVGL is distributed under its own
[MIT licence](https://github.com/lvgl/lvgl/blob/master/LICENCE.txt).

---

Developed by [Alix ANNERAUD](https://alix.anneraud.fr).
The [project page](https://alix.anneraud.fr/projects/lvgl-rust) explains the design choices.
