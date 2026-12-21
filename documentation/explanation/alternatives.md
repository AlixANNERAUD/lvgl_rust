# Choosing lvgl-rust or an alternative

This page compares lvgl-rust with the other ways to build a user interface
for an embedded device in Rust. It states facts that a reader can check in
the linked sources. It does not rank the projects: each one fits a different
need. The last section says when you should pick another crate.

The facts were checked on 2026-12-21. Release numbers, versions and dates
change. Follow the links to read the current state.

## What each project is

| Project | Kind |
| --- | --- |
| lvgl-rust | Safe, generated bindings to the C library LVGL 9 |
| [`lvgl`](https://github.com/lvgl/lv_binding_rust) (repository `lv_binding_rust`) | Bindings to the C library LVGL 8 |
| [`oxivgl`](https://github.com/emobotics-dev/oxivgl) | Safe bindings to the C library LVGL 9 |
| [`rlvgl`](https://github.com/softoboros/rlvgl) | A reimplementation of LVGL in Rust. It does not compile or link the C library |
| [Slint](https://github.com/slint-ui/slint) | A user interface toolkit with its own markup language, `.slint` |
| [embedded-graphics](https://github.com/embedded-graphics/embedded-graphics) | A 2D drawing library with no widgets and no events |

LVGL is a C library with a large set of widgets, styles, animations and
drivers. Three of the projects above bind it to Rust. The other three do
not use it.

## Facts that you can check

| Project | LVGL | `no_std` | Latest release | Last commit on the default branch | Licence |
| --- | --- | --- | --- | --- | --- |
| lvgl-rust | 9.6.1 on `main`. The published release 0.4.1 vendors 9.6.0 | Yes. No global allocator unless `growable-registry` is on. With `allocator`, LVGL takes its heap from a Rust allocator that you give | `lvgl-rust` 0.4.1, 2026-12-17 | See the commit history of this repository | MIT |
| `lvgl` | 8.3.7 on `master`. The published 0.6.2 vendors 8.3.5 | Yes, by default (its README says that LVGL is compatible with `#![no_std]` environments) | 0.6.2, 2023-04-02 | 2025-01-22 | MIT |
| `oxivgl` | 9.5 | Yes (its README) | 0.9.2, 2026-09-12 | 2026-12-06 | MIT OR Apache-2.0 |
| `rlvgl` | Not applicable | "This library is structured to support no_std environments" (its README) | 0.2.8, 2026-10-21 | 2026-10-21 | MIT |
| Slint | Not applicable | Yes, for microcontrollers (its embedded guide) | 1.19.1, 2026-11-24 | 2026-12-19 | GPL-3.0-only, or a royalty-free licence (embedded systems excluded), or a commercial licence |
| embedded-graphics | Not applicable | Yes. No allocator and no buffers (its README) | 0.8.2, 2026-02-15 | 2026-12-13 | MIT OR Apache-2.0 |

Sources:

- lvgl-rust: [README](https://github.com/AlixANNERAUD/lvgl_rust#readme), [versioning](../reference/versioning.md), [crates.io](https://crates.io/crates/lvgl-rust).
- `lvgl`: [README](https://github.com/lvgl/lv_binding_rust#readme), [`lv_conf_template.h` of the vendored LVGL commit](https://github.com/lvgl/lvgl/blob/2b56e04205481daa6575bd5f7ab5df59d11676eb/lv_conf_template.h) (its header says "v8.3.7"), [crates.io](https://crates.io/crates/lvgl). The commit is the one of `master`. In the package `lvgl-sys` 0.6.2, `lvgl.h` defines `LVGL_VERSION_PATCH` as 5. Two open issues ask for LVGL 9: [#121](https://github.com/lvgl/lv_binding_rust/issues/121) and [#195](https://github.com/lvgl/lv_binding_rust/issues/195).
- `oxivgl`: [README](https://github.com/emobotics-dev/oxivgl#readme), [crates.io](https://crates.io/crates/oxivgl).
- `rlvgl`: [README](https://github.com/softoboros/rlvgl#readme), [crates.io](https://crates.io/crates/rlvgl-core).
- Slint: [README](https://github.com/slint-ui/slint#license), [licence terms](https://github.com/slint-ui/slint/blob/master/LICENSE.md), [embedded guide](https://github.com/slint-ui/slint/blob/master/docs/astro/src/content/docs/guide/platforms/embedded.mdx), [crates.io](https://crates.io/crates/slint).
- embedded-graphics: [README](https://github.com/embedded-graphics/embedded-graphics#readme), [crates.io](https://crates.io/crates/embedded-graphics).

## Safety model

LVGL is written in C. A parent object owns its children, and deleting a
parent deletes them without notice. A Rust wrapper that stores a raw pointer
can hold a pointer to a deleted object.

- **lvgl-rust.** A view borrows the session, so it cannot outlive a call that
  may delete objects. Creating, deleting and moving objects needs exclusive
  access. A `Handle` to a deleted object returns `Error::Dead`. An audit of
  the call graph of LVGL decides which function needs which access. CI runs
  a compile-fail suite, Miri, loom and AddressSanitizer. See
  [the access model](access-model.md) and
  [object lifetime](object-lifetime.md).
- **`lvgl`.** An `Obj` holds a `NonNull<lv_obj_t>`. See
  [`obj.rs`](https://github.com/lvgl/lv_binding_rust/blob/master/lvgl/src/lv_core/obj.rs).
  `Obj<'a>` keeps its parent mutably borrowed while it exists. Nothing tracks
  a deletion that LVGL itself performs.
- **`oxivgl`.** Its README states that user code never touches `unsafe` or
  raw FFI. A widget owns its LVGL object, and its `Drop` calls
  `lv_obj_delete`. `Child<W>` is a non-owning wrapper that suppresses `Drop`,
  because the parent owns the object. `Anim<'w>` is tied to the lifetime of
  its widget through `PhantomData`. The README lists 70 leak tests. They
  check the Rust heap and the LVGL heap.
- **`rlvgl`.** It does not use the C library, so the problem of deleted C
  objects does not apply. Its README states that it removes C-style memory
  management and global state.
- **Slint and embedded-graphics.** They are not bindings to C code. This page
  does not assess their `unsafe` code. Slint publishes its own
  [safety documentation](https://github.com/slint-ui/slint/tree/master/docs/safety).

lvgl-rust cannot make the C code of LVGL itself safe. The rules above cover
the Rust side of the boundary. A bug inside LVGL stays a bug inside LVGL.

## Cost

Safety has a cost, and lvgl-rust measures it.
[The overhead measurements](../reference/overhead.md) report these figures.
The two timings come from a host build in the release profile. They are not
figures for a microcontroller. The size comes from the size gate.

- A setter through a view takes **1.6 ns**. The raw C call takes **1.7 ns**.
- An event reaches a Rust handler **2.0 to 2.6 ns** later than it reaches a
  raw C callback.
- The safe layer takes **5182 B** of code and **228 B** of `.bss` on a
  Cortex-M0 (`thumbv6m-none-eabi`) with 16 handle slots.

The other projects publish no measurement of this kind that this page can
reuse. This page does not compare the numbers. [Overhead](overhead.md)
explains where each cost comes from.

## Other differences

- **Toolchain.** lvgl-rust builds with stable Rust 1.85 or later. It needs a
  C compiler for the target and `libclang` for bindgen. `oxivgl` states in
  its README that it requires Rust nightly.
- **Configuration.** lvgl-rust generates the safe API from your own
  `lv_conf.h`. A widget that you disable has no Rust type.
- **Drawing on other display crates.** With feature `embedded-graphics`,
  lvgl-rust draws on any embedded-graphics `DrawTarget`. The two crates
  work together. See
  [Draw on an embedded-graphics display](../how-to-guides/draw-on-embedded-graphics-displays.md).
- **Targets checked in CI.** Cortex-M0 to M33, RISC-V and WebAssembly. Xtensa
  is not checked. See [Supported targets](../reference/supported-targets.md).
- **API stability.** The `oxivgl` README states that its API is not
  guaranteed to be stable yet.
- **Age.** lvgl-rust has a short track record. Its crate was first published
  on 2026-10-28 ([crates.io](https://crates.io/crates/lvgl-rust)).

## When to pick another crate

- **Slint**, if you want a markup language and its tooling for the interface,
  or one code base for desktop, mobile, web and microcontrollers. Read its
  licence terms first: the royalty-free licence excludes embedded systems.
- **embedded-graphics**, if you draw text, shapes and images on a small
  display and need no widgets or events. It needs no buffer. LVGL does.
- **`lvgl`**, if your code base already depends on LVGL 8.3 and cannot move
  to LVGL 9. Its last release is from 2023.
- **`oxivgl`**, if you target ESP32 on the nightly toolchain and want its
  application framework.
- **`rlvgl`**, if you want no C code in the build.
- **lvgl-rust**, if you want LVGL 9 on stable Rust, views that borrow the
  session and handles that return `Error::Dead` after LVGL deleted the
  object, no required allocator, and no lock inside the crate (except
  `deferred-delete`, which uses `critical-section`).
