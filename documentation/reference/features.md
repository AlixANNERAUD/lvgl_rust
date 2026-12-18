# Cargo features

This page lists every Cargo feature of the three crates. Memory costs come
from [Overhead measurements](overhead.md). [Build configuration](build-configuration.md)
lists the environment variables.

## lvgl-rust

| Feature | Default | Enables | Cost | LVGL configuration |
| --- | :---: | --- | --- | --- |
| `use-string-functions` | yes | `lvgl-rust-sys/use-string-functions`. | See [lvgl-rust-sys](#lvgl-rust-sys). | - |
| `async` | no | `StaticQueue`, `StaticRx`, `Receiver`, `Recv`, `Obj::subscribe`, `SubscribeOptions`, `next_event`. When `heap` is also enabled and handles are enabled, the feature adds `Obj::subscribe_owned` and `OwnedQueue`. It has no executor dependency and no atomics. | A queue lives in a `static` of the application. An owned queue is an LVGL heap block (4 B header, then the queue). Its `OwnedQueue` receiver is 8 B. | - |
| `heap` | no | Closures and owned values on LVGL's own heap: `Obj::on_boxed`, `Display::on_boxed`, `Lvgl::timer_boxed`, `ObjMut<Image>::set_src_owned`, `set_src_buffer`, `ImageBuffer`, `OwnedImageSource`, `Display::create_boxed`, `Indev::create_boxed`, `Indev::create_button_boxed`. | 4 B of `.bss` for the deferred-free list. Each block has a header of 8 B (`on_boxed`) or 4 B (`timer_boxed`, owned images, owned queues) on 32-bit targets, plus the allocator header of LVGL. | - |
| `allocator` | no | `LvglAllocator`, `SizedHeader`, `lvgl_allocator!`: LVGL allocates from a Rust `static`. | - | `#define LV_USE_STDLIB_MALLOC LV_STDLIB_CUSTOM`, checked by the build script (`compile_error!` otherwise). |
| `fmt` | no | `Label::set_text_fmt` (32-byte chunks), `impl Display for Error`, `impl core::error::Error for Error`. | Links `core::fmt`. Without it, `Label::set_text_i32` and `set_text_u32` format numbers without `core::fmt`. | - |
| `defmt` | no | `defmt::Format` for `Error`, `Handle`, `Owned`, the event codes and the other public enums and plain types. Adds the `defmt` 1.0 dependency. | Not measured on its own. The size gate firmware for thumbv6m with `defmt` and `debug-counters` has 68 B more crate code than without them (5250 B against 5182 B). It has its own budget of 5264 B (see [Overhead measurements](overhead.md#static-memory-in-firmware)). | - |
| `debug-counters` | no | `DebugCounters::read` and `DebugCounters::reset`: four 16-bit counters (`drained`, `refused`, `skipped`, `leaked`). | 8 B of `.bss`, plus code: +28 B on thumbv6m in views-only mode (3098 B against 3070 B), +130 B on riscv32imc with 16 slots (6608 B against 6478 B) ([Overhead measurements](overhead.md#static-memory-in-firmware)). | - |
| `growable-registry` | no | Handle slots beyond the `LVGL_RUST_HANDLE_SLOTS` static ones. When every slot is in use, the registry allocates a chunk from the global allocator (the `alloc` crate). The chunk is as large as the registry so far (N, 2N, 4N, ... slots), up to the 65,535 slots that raw handles address. `handle()`, `own()`, `create_owned`, `delete_later` and the other calls that take a slot then fail with `Error::OutOfMemory` when the allocator returns null. They fail with `Error::RegistryFull` only at 65,535 slots. The feature has no effect in views-only mode (`LVGL_RUST_HANDLE_SLOTS=0`). | The registry static grows by a pointer for each possible chunk (16 − log2 N) and an 8-byte sentinel slot: 52 B of `.bss` on 32-bit targets with the default 32 slots, 56 B with 16. Each chunk is 8 B for each slot on 32-bit targets (16 B on 64-bit ones), plus the header of the allocator. The crate never frees chunks, not even in `Lvgl::deinit`. At most (65,535 − N) × 8 B (524,024 B with N = 32) therefore stay allocated. The application must provide a `#[global_allocator]` that does not take its memory from the heap of LVGL. `Lvgl::deinit` releases that heap, and the chunks outlive it. Code: the firmware of the size gate with 16 slots has 5802 B of crate code on `thumbv6m-none-eabi` (5182 B without the feature) and 7708 B on `riscv32imc-unknown-none-elf` (6478 B without). `mise run size-gate` measures this with a bump allocator in the firmware. | - |
| `external-class-policy` | no | An embedding binary supplies the link-time `ExternalClassPolicy` hook to allow child edits on selected custom classes. | No runtime storage. | - |
| `free-observer` | no | `Lvgl::set_free_observer` and `Freed`: one function that the crate calls for every tracked object that LVGL frees. The call comes from the OBJ_ID free hook. A host can therefore drop what it keeps for each handle, without an event callback for each object ([Host several clients](../how-to-guides/host-several-clients.md)). The feature has no effect in views-only mode. | One function pointer: 4 B of `.bss` on 32-bit targets, and a test in the free hook. | - |
| `views-only` | no | Borrowed views only. It is the same as `LVGL_RUST_HANDLE_SLOTS=0` (cfg `lvgl_rust_views_only`), but you choose it in `Cargo.toml`, so a dependent crate does not depend on the environment of its build. The crate still needs the OBJ_ID hooks, as with handles, and defines them. Its `lv_obj_assign_id` logs the objects under construction, so that handlers never get a view of an object whose constructors still run ([Event handlers](../explanation/event-handlers.md#re-entrancy)). The crate never reads the `id` field of an object. Every object has id 0, so `lv_obj_dump_tree` prints `obj0` (the ids of LVGL itself are lost). A configuration without the hooks (`LV_USE_OBJ_ID 0`, `LV_USE_OBJ_ID_BUILTIN 1` or `LV_OBJ_ID_AUTO_ASSIGN 0`; `LV_USE_OBJ_ID 0` is the default configuration of `lvgl-rust-sys`) fails to build and says which lines to add. The feature is not additive: one dependent crate that enables it removes handles from the whole build. | 8 B of state, no registry; 36 B of `.bss` for the construction log; 4 B per LVGL object for the `id` field. | `LV_USE_OBJ_ID 1`, `LV_OBJ_ID_AUTO_ASSIGN 1`, `LV_USE_OBJ_ID_BUILTIN 0`, checked by the build script (`compile_error!` otherwise). |
| `host-object-ids` | no | It applies with `views-only`. The application defines four OBJ_ID hooks (`lv_obj_free_id`, `lv_obj_set_id`, `lv_obj_id_compare`, `lv_obj_stringify_id`) and `lvgl_rust_host_assign_id`, and owns the `id` field of the object. The crate keeps `lv_obj_assign_id`. It logs the construction, then calls `lvgl_rust_host_assign_id(*const lv_obj_class_t, *mut lv_obj_t)`, so the application cannot skip the log ([Host-owned object identity](../how-to-guides/host-owned-object-identity.md)). The feature has no effect with handles, because the crate then defines the hooks. | The crate defines no other hook. The cost is the hooks and the table of the application. | The same `lv_conf.h` lines as `views-only`. |
| `deferred-delete` | no | `DeferredClass` and `DeferredLink`: any thread can queue objects of host classes for deletion without a session (`request_delete`, no allocation, no LVGL call). The next drain deletes them. Call `forget` from the class destructor. `delete_now` needs exclusive access ([Delete host objects later](../how-to-guides/delete-host-objects-later.md)). The feature works with the registry and in views-only mode. It adds the `critical-section` 1.2 dependency, so the binary must link an implementation. | One pointer for each object of a participating class, four for each class (16 B on 32-bit targets, in the `static` of the host), and the chain head in `.bss`: a pointer and a flag, 5 B on 32-bit targets as LLVM splits it. Crate code, in the size gate firmware with and without the feature ([Overhead measurements](overhead.md#static-memory-in-firmware)): `thumbv6m-none-eabi` +504 B views-only (3574 B against 3070 B) and +442 B with 16 slots (5624 B against 5182 B); `riscv32imc-unknown-none-elf` +704 B (4460 B against 3756 B) and +626 B (7104 B against 6478 B). | - |
| `embedded-graphics` | no | `DrawTargetFlush`, `TargetColor`, `TargetError` and the re-export `embedded_graphics_core`: a `Flush` driver that draws each flushed area on an embedded-graphics `DrawTarget` ([Draw on an embedded-graphics display](../how-to-guides/draw-on-embedded-graphics-displays.md)). Adds the `embedded-graphics-core` 0.4 dependency (`no_std`, no allocation, minimum Rust version 1.71.1). | No `.bss` of its own, no buffer and no `unsafe` code. A `DrawTargetFlush<T>` is 16 B on 32-bit targets plus `T` when `T::Error` has at most 4 bytes (a pointer, an `Option<TargetError<T::Error>>` of 8 B and a 2-byte count, rounded up); a larger error type makes it larger. It lives in the `DisplayCell` of the application. The adapter is a generic type: the code of `DrawTargetFlush` exists only for the targets and colors that the application uses. The feature also adds a small fixed work to each flush of every display, whatever its driver: the flush trampoline reads the raw offset of the display and computes the position of the area in the buffer, and `FlushRequest` holds two more fields. The size gate includes this work, because its `display` baseline is built without the feature. Crate code, in the size gate firmware with a display whose driver sends nothing and with the adapter over a target that discards its pixels ([Overhead measurements](overhead.md#cost-of-the-embedded-graphics-adapter)): `thumbv6m-none-eabi` +1694 B (8918 B against 7224 B) and `riscv32imc-unknown-none-elf` +1712 B (10520 B against 8808 B). The firmware grows by 1840 B and 1900 B of text and by 16 B of `.bss`. Time on the host: 0.86 ns more for each pixel of a whole screen than a hand-written driver that copies the bytes, and 1.27 ns for a small area ([Overhead measurements](overhead.md#display-refresh-through-the-embedded-graphics-adapter)). The conversion of the panel driver and the transfer come on top. | - |
| `shadcn-theme` | no | `lvgl-rust-sys/shadcn-theme`. | See [lvgl-rust-sys](#lvgl-rust-sys). | - |
| `color_depth_1`, `color_depth_8`, `color_depth_16`, `color_depth_24`, `color_depth_32` | no | The matching `lvgl-rust-sys` feature. | - | `LV_COLOR_FORMAT_DEFAULT` guarded by `#ifndef`. |

`lvgl-rust` always enables `lvgl-rust-sys/build-lvgl` (the safe layer
calls into the linked C library) and turns off the other default features
of `lvgl-rust-sys`. It does not forward `use-vendored-config`. Set
`DEP_LV_CONFIG_PATH` to a configuration with the OBJ_ID settings
([Build configuration](build-configuration.md#lv_confh-requirements-of-lvgl-rust)).

The old option `LV_COLOR_16_SWAP 1` of `lv_conf.h` conflicts with
`embedded-graphics`. Before the flush, `lv_refr.c` swaps the bytes of every
RGB565 pixel in place (`call_flush_cb`, LVGL 9.6.1), so the `RGB565` decoder
reads swapped colors. Leave the option at 0 and create the display with the
format `RGB565_SWAPPED` (`DisplayFormat::Rgb565Swapped`) to get the bytes
that `LV_COLOR_16_SWAP 1` produced.

`mise run size-gate` checks that `async`, `heap`, `growable-registry` and
`embedded-graphics` compile together for `thumbv6m-none-eabi` and `riscv32imc-unknown-none-elf`.
The size gate firmware itself builds without `async` and `heap` (default
features, plus `defmt`, `debug-counters`, `growable-registry`,
`deferred-delete`, `display` or `embedded-graphics` in the runs that
measure them).

## Features built on docs.rs

docs.rs builds the pages with the features of `[package.metadata.docs.rs]`
in `Cargo.toml`, in docs.rs mode (`DOCS_RS`, see
[Build configuration](build-configuration.md)).

| Crate | Features |
| --- | --- |
| `lvgl-rust` | `async`, `heap`, `allocator`, `fmt`, `defmt`, `debug-counters`, `growable-registry`, `external-class-policy`, `free-observer`, `deferred-delete`, `embedded-graphics`, and the default features. |
| `lvgl-rust-sys` | `shadcn-theme`, and the default features. |

The pages do not use `views-only` and `host-object-ids`. `views-only`
removes handles, `Owned`, groups and components from the API, and
`host-object-ids` applies only with it. The `color_depth_*` features gate no
item of `lvgl-rust`, so the pages keep the color depth of the vendored
configuration.
`shadcn-theme` adds no item to `lvgl-rust`: the bindings of the theme are in
the pages of `lvgl-rust-sys`. The `software-draw-*` features change only what
LVGL compiles. `mise run doc` builds the same features, so keep the task and
the metadata in step.

The pages show items that the vendored configuration cannot run: `allocator`
needs `LV_STDLIB_CUSTOM` in `lv_conf.h`, and `deferred-delete` needs a
`critical-section` implementation in the binary. A documentation build
checks neither: docs.rs mode skips the `LV_STDLIB_CUSTOM` check, and no
binary is linked. The table above gives the requirements of each feature.

## lvgl-rust-sys

| Feature | Default | Enables | Cost | LVGL configuration |
| --- | :---: | --- | --- | --- |
| `build-lvgl` | yes | Compiles and links `liblvgl.a`: LVGL's sources, the `.c` files of the configuration directory, the shims and, when enabled, the shadcn theme and the `LVGL_FONTS_DIR` sources. Without it, the build generates only the bindings (`DEP_LVGL_RUST_SYS_LINKED=0`), for builds that link LVGL elsewhere. | LVGL itself. | - |
| `use-string-functions` | yes | `strchr`, `strcmp`, `strcoll`, `strcpy`, `strlen`, `strnlen`, `strnlen_s`, `strcat`, `strncat`, `strncmp`, `strncpy`, `strrchr` as `#[no_mangle] extern "C"` Rust functions, for targets without a C library. | Only what the linker keeps. | - |
| `use-vendored-config` | no | Falls back to the bundled `lvgl-rust-sys/conf/lv_conf.h` when `DEP_LV_CONFIG_PATH` is unset or empty. | - | The bundled configuration has OBJ_ID off: `lvgl-rust` refuses it, with or without handles. |
| `shadcn-theme` | no | Compiles the `lvgl_theme_shadcn` submodule with the same headers and definitions as LVGL, and binds `lv_theme_shadcn.h` (v0.5.1: `lv_theme_shadcn_init`, `lv_theme_shadcn_set_palette`, `lv_theme_shadcn_deinit`, the per-object `set_variant`, `set_size`, `set_surface`, `set_text_role` and `set_role` helpers, the `medium` font slot, the transparent surface and the radio role, ...). No second LVGL and no Rust runtime dependency. | Not measured. | - |
| `color_depth_1` | no | `LV_COLOR_FORMAT_DEFAULT=LV_COLOR_FORMAT_I1`, `LV_COLOR_DEPTH=1`. | - | `LV_COLOR_FORMAT_DEFAULT` and `LV_COLOR_DEPTH` not hard-coded (guard them with `#ifndef`). |
| `color_depth_8` | no | `LV_COLOR_FORMAT_L8`, `LV_COLOR_DEPTH=8`. | - | as above |
| `color_depth_16` | no | `LV_COLOR_FORMAT_RGB565`, `LV_COLOR_DEPTH=16`. | - | as above |
| `color_depth_24` | no | `LV_COLOR_FORMAT_RGB888`, `LV_COLOR_DEPTH=24`. | - | as above |
| `color_depth_32` | no | `LV_COLOR_FORMAT_XRGB8888`, `LV_COLOR_DEPTH=32`. | - | as above |
| `software-draw-rgb565`, `software-draw-rgb565-swapped`, `software-draw-rgb565a8`, `software-draw-rgb888`, `software-draw-xrgb8888`, `software-draw-argb8888`, `software-draw-argb8888-premultiplied`, `software-draw-l8`, `software-draw-al88`, `software-draw-a8`, `software-draw-i1` | no | `LV_DRAW_SW_SUPPORT_<FORMAT>=1` for that format: the software renderer compiles its blend functions. | The blend functions of the format. | `LV_DRAW_SW_SUPPORT_<FORMAT>` not hard-coded (guard it with `#ifndef`); a hard-coded option fails the build. |
| `software-draw-only-selected-formats` | no | `LV_DRAW_SW_SUPPORT_<FORMAT>=0` for every format whose `software-draw-<format>` feature is off. Not additive: enable it only in the crate that builds the firmware. With no format selected, the build script prints a warning (the renderer draws nothing). | Saves the blend functions of the formats left out. | as above |

The `color_depth_*` definitions go to the C compiler, to bindgen and to
`DEP_LVGL_RUST_SYS_DEFINES`. Without any of them, `lv_conf.h` decides.
With several (for example under `--all-features`), the smallest depth wins
and the build script prints a warning.

The `software-draw-*` definitions go to the same places. Without these
features, `lv_conf.h` decides. With them, the build compiles a generated
check (`$OUT_DIR/software_draw_formats_check.c`) that stops with an `#error`
when `lv_conf.h` sets one of the selected options itself. A missing format
draws nothing, with no build error. The README of `lvgl-rust-sys` lists what
LVGL draws in which format.

## lvgl-rust-gen

| Feature | Default | Enables | Needs |
| --- | :---: | --- | --- |
| `cli` | no | The `lvgl-rust-gen` binary: `lvgl-rust-gen audit [--check] [--verbose]` (rewrites or checks `access.toml` and `events.toml`) and `lvgl-rust-gen bump [--check] [--bindings <bindings.rs>]` (rewrites or checks `universe.txt`, reports hierarchy and stale table entries). It is a maintainer tool. `lvgl-rust` does not use it. | clang (`CLANG`, default `clang`; `mise run audit` pins clang 22.1.8). |

The library part has no feature. The build script of `lvgl-rust` uses it.
