# lvgl-rust-sys: Rust FFI bindings for LVGL 9, compiled from source

[![crates.io](https://img.shields.io/crates/v/lvgl-rust-sys.svg)](https://crates.io/crates/lvgl-rust-sys)
[![docs.rs](https://img.shields.io/docsrs/lvgl-rust-sys)](https://docs.rs/lvgl-rust-sys)
[![CI](https://github.com/AlixANNERAUD/lvgl_rust/actions/workflows/ci.yml/badge.svg)](https://github.com/AlixANNERAUD/lvgl_rust/actions/workflows/ci.yml)
[![LVGL](https://img.shields.io/badge/LVGL-9.6.1-blue)](https://github.com/lvgl/lvgl)
[![no_std](https://img.shields.io/badge/no__std-yes-success)](https://docs.rs/lvgl-rust-sys)
[![MSRV 1.85](https://img.shields.io/badge/MSRV-1.85-informational)](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/Cargo.toml)
[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/LICENSE)

**Raw, `no_std` Rust bindings to [LVGL](https://lvgl.io) 9 (Light and
Versatile Graphics Library), the most widely used open-source embedded GUI
library.** Cargo compiles LVGL from source for your `lv_conf.h`. Then bindgen
generates the bindings for that exact configuration. With these bindings, you
can build user interfaces from Rust for microcontrollers (ESP32, STM32, nRF,
RP2040, RISC-V), embedded Linux, WebAssembly and desktop simulators.

- **`no_std` and allocator-agnostic.** The crate runs on bare-metal
  microcontrollers, Linux, WebAssembly (with or without a C library, or with
  Emscripten) and desktop hosts.
- **Your `lv_conf.h`, your bindings.** Cargo always builds the C library, the
  Rust bindings and dependent crates from the same include paths and
  definitions.
- **Color depth as a Cargo feature.** 1, 8, 16 (RGB565), 24 or 32 bits.
- **Incremental font builds.** Compile `lv_font_conv` fonts in their own
  crate. A change to a font never recompiles LVGL.
- **Optional shadcn/ui theme** (feature `shadcn-theme`).
- **LVGL 9.6.1**, vendored as a Git submodule.

> This is a `-sys` crate. It exposes the raw C API (`lv_obj_create`,
> `lv_label_set_text`, ...) as it is, with `unsafe` calls. For a safe API on top
> of it, with no allocator and no locking, use
> [`lvgl-rust`](https://crates.io/crates/lvgl-rust).

## Quick start

Add the crate:

```toml
[dependencies]
lvgl-rust-sys = "0.5"
# or, from the repository:
# lvgl-rust-sys = { git = "https://github.com/AlixANNERAUD/lvgl_rust" }
```

A Git dependency that kept the old key `lvgl_rust_sys` needs
`package = "lvgl-rust-sys"`.

Point the build at the directory that contains your `lv_conf.h`. For example,
set `DEP_LV_CONFIG_PATH` in `.cargo/config.toml`:

```toml
[env]
DEP_LV_CONFIG_PATH = { value = "lvgl-configuration", relative = true }
```

Then call LVGL as you would in C:

```rust
use lvgl_rust_sys::*;

unsafe {
    lv_init();
    let display = lv_display_create(320, 240);
    // lv_display_set_flush_cb(display, Some(flush)); lv_display_set_buffers(...)
    let label = lv_label_create(lv_display_get_screen_active(display));
    lv_label_set_text(label, c"Hello from Rust!".as_ptr());
    lv_obj_center(label);

    loop {
        lv_tick_inc(5);
        lv_timer_handler();
        // sleep 5 ms
    }
}
```

**Requirements:** You need a C compiler for your target and `libclang` (for
bindgen). When you build from a checkout, you also need the Git submodules
(`git submodule update --init --recursive`).

## Cargo features

| Feature | Default | Description |
| --- | :---: | --- |
| `build-lvgl` | yes | Compile and link the LVGL C library. Disable the feature to generate only the bindings (for example when LVGL is linked elsewhere). |
| `use-string-functions` | yes | Provide `strlen`, `strcmp`, `strcpy`, ... in Rust for targets without a libc. |
| `color_depth_1` ... `color_depth_32` | | Select the color depth (`1`, `8`, `16`, `24`, `32`). See [Color depth](#color-depth). |
| `shadcn-theme` | | Compile the [lvgl_theme_shadcn](https://github.com/AlixANNERAUD/lvgl_theme_shadcn) theme and its bindings. |
| `use-vendored-config` | | Fall back to the bundled `conf/lv_conf.h` when `DEP_LV_CONFIG_PATH` is unset. |
| `software-draw-rgb565`, `software-draw-rgb565-swapped`, `software-draw-rgb565a8`, `software-draw-rgb888`, `software-draw-xrgb8888`, `software-draw-argb8888`, `software-draw-argb8888-premultiplied`, `software-draw-l8`, `software-draw-al88`, `software-draw-a8`, `software-draw-i1` | | Compile the software renderer for that pixel format. See [Software draw formats](#software-draw-formats). |
| `software-draw-only-selected-formats` | | Leave out the software draw formats that no `software-draw-<format>` feature selects. |

## Configuration

| Environment variable | Description |
| --- | --- |
| `DEP_LV_CONFIG_PATH` | Directory containing `lv_conf.h`. Required unless `use-vendored-config` is enabled or the build runs on docs.rs. An empty value counts as unset. |
| `LVGL_CFLAGS` | Extra comma-separated `NAME` or `NAME=VALUE` definitions passed to the C compiler **and** bindgen. |
| `LVGL_FONTS_DIR` | Legacy in-crate fonts. See [Fonts](#fonts). |
| `EMSDK` | Emscripten SDK root. Required for `*-emscripten` targets. |
| `LVGL_SOFTWARE_BLEND_OPTIMIZATION_LEVEL` | Optimization level of the software blend files: `0`, `1`, `2`, `3`, `s` or `z`. See [Optimization level of the blend files](#optimization-level-of-the-blend-files). |

The build reruns when one of these variables, `lv_conf.h`, the LVGL sources
or the shims changes. The bundled `conf/lv_conf.h` is the LVGL template with
these changes: content enabled, NULL and malloc asserts on, an overridable
color format and overridable software draw formats. Use it as a
starting point for your own configuration. The
[build configuration reference](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/build-configuration.md)
lists every input and output of the build script.

### Cross-compiling

The C compiler comes from [`cc`](https://docs.rs/cc) (`CC_<target>`,
`CFLAGS_<target>`). bindgen picks the clang triple from the Cargo target. If
clang does not find the C library headers on its own, pass them with
`BINDGEN_EXTRA_CLANG_ARGS_<target>`. The next example is for
`riscv32imc-unknown-none-elf` (ESP32-C3) with picolibc from Debian:

```sh
export CC_riscv32imc_unknown_none_elf=riscv64-unknown-elf-gcc
export CFLAGS_riscv32imc_unknown_none_elf="-isystem /usr/lib/picolibc/riscv64-unknown-elf/include"
export BINDGEN_EXTRA_CLANG_ARGS_riscv32imc_unknown_none_elf="$CFLAGS_riscv32imc_unknown_none_elf"
```

`wasm32-unknown-unknown` has no C library. The crate provides the one header
that LVGL needs (`inttypes.h`), so you need only clang.

For `wasm32-wasip1`, use [wasi-sdk](https://github.com/WebAssembly/wasi-sdk).
Its `wasm32-wasip1-clang` finds the sysroot of the SDK. bindgen needs the
sysroot explicitly:

```sh
export CC_wasm32_wasip1=$WASI_SDK/bin/wasm32-wasip1-clang
export AR_wasm32_wasip1=$WASI_SDK/bin/llvm-ar
export BINDGEN_EXTRA_CLANG_ARGS_wasm32_wasip1="--sysroot=$WASI_SDK/share/wasi-sysroot"
```

[Build for embedded targets](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/how-to-guides/build-for-embedded-targets.md)
covers more targets (Cortex-M with newlib, Emscripten).

### Color depth

The `color_depth_*` features set both `LV_COLOR_FORMAT_DEFAULT` and
`LV_COLOR_DEPTH` for the native build, bindgen and dependent crates. Your
`lv_conf.h` must not hard-code them (guard them with `#ifndef`, like the bundled
configuration does). Without any of these features, `lv_conf.h` decides. If
several are enabled (for example `--all-features`), the smallest wins and the
build emits a warning.

### Software draw formats

LVGL's software renderer has blend functions for each pixel format that it
can draw into or read from (`LV_DRAW_SW_SUPPORT_<FORMAT>` in `lv_conf.h`).
They are a large part of the library: a format that the display, the layers
and the images never use only takes flash space.

- `software-draw-<format>` sets `LV_DRAW_SW_SUPPORT_<FORMAT>` to `1`.
- `software-draw-only-selected-formats` sets every other format to `0`.
- Without these features, `lv_conf.h` decides.

The values go to the C compiler, to bindgen and to
`DEP_LVGL_RUST_SYS_DEFINES`. Your `lv_conf.h` must not hard-code the options
that a feature sets (guard them with `#ifndef`, like the bundled configuration
does). If it does, the build fails and names the option, because the
preprocessor would keep the value of `lv_conf.h`.

Select formats in the crate that builds the firmware, not in a library. The
feature `software-draw-only-selected-formats` is not additive. It turns off
every format that no crate of the build selects.

Choose the set from what LVGL draws, not only from the display format. A
missing format draws nothing, and the build does not fail. For example, a
display of `LV_COLOR_FORMAT_RGB565_SWAPPED` needs these formats:

- the display format, `RGB565_SWAPPED`;
- `LV_COLOR_FORMAT_DEFAULT`, here `RGB565`, for the layers of objects without
  transparency (opacity layers, transforms, blend modes, bitmap masks);
- `ARGB8888` for the layers with transparency, `clip_corner`, bar indicators
  with a radius, scale labels, rotated glyphs drawn as images and
  `lv_snapshot_take` with that format;
- `RGB565A8` to transform an `RGB565` layer;
- `A8` for drop shadow layers and to transform `A8` images;
- the formats of your images and canvases.

Glyphs that are not rotated blend as masks and need no format of their own.

### Optimization level of the blend files

`LVGL_SOFTWARE_BLEND_OPTIMIZATION_LEVEL` compiles the files of
`lvgl/src/draw/sw/blend` (the pixel loops of the software renderer) at their
own optimization level. Every other file uses the level of the Cargo
profile. For example, a firmware can compile LVGL for size
(`[profile.release.package.lvgl-rust-sys] opt-level = "s"`) and keep the blend
loops fast with `LVGL_SOFTWARE_BLEND_OPTIMIZATION_LEVEL=2`. Both sets of
objects go into the one `liblvgl.a`. `CFLAGS_<target>` come after these
flags, so an `-O` flag there applies to every file.

### shadcn theme

Enable `shadcn-theme` to compile the pinned
[lvgl_theme_shadcn](https://github.com/AlixANNERAUD/lvgl_theme_shadcn) C theme
(v0.5.1) with the same headers, color depth, allocator and `lv_conf.h` as
LVGL. It does not build a second LVGL or add a Rust runtime dependency.

Initialize the theme with `lv_theme_shadcn_init`. Switch palettes with
`lv_theme_shadcn_set_palette`. Use the per-object helpers of the theme instead
of local color overrides: `lv_theme_shadcn_set_variant` (checkable outline and
ghost buttons act as toggles), `set_size`, `set_surface` (including
`LV_THEME_SHADCN_SURFACE_TRANSPARENT` for layout rows and columns),
`set_text_role` and `set_role` (badges, alerts, separators, skeletons, card
parts, and `LV_THEME_SHADCN_ROLE_RADIO` for checkboxes in a radio group).
The `medium` slot of `lv_theme_shadcn_fonts_t` gives button labels, the
checked tab button and card titles a medium weight. The theme releases its
state when its display is deleted, or explicitly with
`lv_theme_shadcn_deinit`. All calls follow the synchronization requirements of
LVGL.

## Using LVGL's configuration from another crate

The key `links = "lvgl_rust_sys"` lets dependent build scripts compile
ABI-compatible C code (fonts, drivers, custom widgets) with the same headers,
definitions and target compiler flags. These names and separators are a
public contract.

| Variable | Content |
| --- | --- |
| `DEP_LVGL_RUST_SYS_INCLUDE_PATHS` | `;`-separated include directories |
| `DEP_LVGL_RUST_SYS_DEFINES` | `;`-separated `NAME` / `NAME=VALUE` definitions (config, color depth, software draw formats) |
| `DEP_LVGL_RUST_SYS_CFLAGS` | `LVGL_CFLAGS` entries, `,`-separated |
| `DEP_LVGL_RUST_SYS_COMPILER_FLAGS` | Space-separated target defaults (`-march` and `-mabi` on supported RISC-V targets, `-mlongcalls` on Xtensa targets, empty elsewhere) |
| `DEP_LVGL_RUST_SYS_TARGET` | Cargo target triple of the native build |
| `DEP_LVGL_RUST_SYS_BINDINGS` | Absolute path to the generated `bindings.rs` |
| `DEP_LVGL_RUST_SYS_LINKED` | `1` when the `build-lvgl` feature compiled the C library, `0` otherwise |

Use the target-aware compiler from `cc` in the dependent build script. Pass
each compiler flag to `cc::Build::flag`. `cc` applies `CFLAGS_<target>`
afterward.
[`examples/external-fonts/build.rs`](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/lvgl-rust-sys/examples/external-fonts/build.rs)
shows a complete consumer.

## Helper functions

Besides the LVGL API, the bindings include a few C helpers from `shims/` for
state that LVGL keeps in private structures:

| Function | Purpose |
| --- | --- |
| `_LV_COLOR_MAKE`, `_LV_COLOR_GET_R`, `_LV_COLOR_GET_G`, `_LV_COLOR_GET_B`, `_LV_COLOR_GET_A` | Build and read an `lv_color_t` (RGB888 in LVGL 9, so `_LV_COLOR_GET_A` returns 0). |
| `lvgl_sys_obj_is_deleting` | Whether an object is being deleted. |
| `lvgl_sys_obj_events_traversing` | Whether LVGL is sending an event to an object right now (its event list is being traversed). |
| `lvgl_sys_obj_set_id_raw` | Store an object's id without running the OBJ_ID hooks (with `LV_USE_OBJ_ID`). |
| `lvgl_sys_hit_test_point`, `lvgl_sys_hit_test_result`, `lvgl_sys_hit_test_set_result` | Read and answer an `LV_EVENT_HIT_TEST` parameter, whose type LVGL declares in a private header. |
| `lvgl_sys_keyboard_forget_textarea` | Make a keyboard forget its textarea without touching it, for a textarea that LVGL is deleting (with `LV_USE_KEYBOARD`). |
| `lvgl_sys_display_reshape_buffers` | Give every draw buffer of a display the shape of the next refresh after a change of resolution, rotation, color format or render mode. It returns false if a buffer is too small. |
| `lvgl_sys_image_cache_drop` | Kept for compatibility. It forwards to `lv_image_cache_drop`, which LVGL 9.6.1 makes public. New code calls `lv_image_cache_drop`. |
| `lvgl_sys_obj_class_init`, `lvgl_sys_obj_class_descriptor_t` | Write a class descriptor (`lv_obj_class_t`, private, with bitfields) into caller storage from plain fields. It returns false and writes nothing if the storage is too small or misaligned, or if a value does not fit. |
| `lvgl_sys_obj_class_instance_size` | Return the instance size of a class: its own, or that of the nearest base class that sets one. |
| `lvgl_sys_menu_part` | Return the cached parts of a menu, without the deprecation log of the menu getters. Sidebar parts are NULL after the sidebar is removed (with `LV_USE_MENU`). |

## Fonts

**Recommended: a separate font crate.** Build the C sources generated by
`lv_font_conv --format lvgl` in their own crate, using the metadata above.
An edit to a font then rebuilds only that small archive and relinks. Cargo
does not recompile LVGL or rerun bindgen.

```sh
cargo run --manifest-path lvgl-rust-sys/examples/external-fonts/Cargo.toml -- --cjk
```

Give each font profile a unique `--lv-font-name` (for example
`font_montserrat_14_latin` and `font_montserrat_14_cjk`) so profiles can coexist
in one firmware. The Rust side exposes each descriptor as a `*const lv_font_t`
that the application can pass to LVGL, for example when it switches languages.

Generated descriptors and glyph/map/kerning tables are `const` data and
stay in Flash/ROM. The program loads no file during a redraw and copies no
glyph data into RAM. Position-independent host executables may place
pointer-bearing descriptors in `.data.rel.ro` (read-only after relocation).
On embedded targets, check the final placement in your ELF/map file.

**Legacy: `LVGL_FONTS_DIR`.** When you set it, the build compiles the `.c`
files of that directory into the LVGL archive and passes its top-level headers
to bindgen. Any font change rebuilds LVGL and regenerates the bindings. The
build no longer picks up a `fonts/` directory in the working directory
implicitly.

For the steps, see [use external fonts](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/how-to-guides/use-external-fonts.md).

## Development

The crate lives in the `lvgl-rust-sys/` directory of a Cargo workspace. Run
these commands from the repository root:

```sh
git submodule update --init --recursive
# Nested builds run offline.
cargo fetch --manifest-path lvgl-rust-sys/examples/external-fonts/Cargo.toml
cargo fetch --manifest-path lvgl-rust-sys/tests/fixtures/font_incremental/Cargo.toml
cargo test -p lvgl-rust-sys            # uses conf/ via the root .cargo/config.toml
cargo test -p lvgl-rust-sys --features shadcn-theme,color_depth_32
cargo clippy -p lvgl-rust-sys --all-targets --all-features
```

The repository also contains a [mise](https://mise.jdx.dev) configuration. It
installs the Rust toolchain with
[mr boxington](https://github.com/jdx/mr-boxington) (`mbx`), a build cache that
avoids recompiling LVGL. It also defines the CI checks as tasks. It needs mise
2026.9.2 or newer:

```sh
mise install
mise tasks             # list the tasks
mise run check         # fmt, clippy, the fast tests and the lvgl-rust tests, as before a push
mise run test          # full suite
mise run coverage      # lcov report of the three crates (coverage.lcov)
mise run package       # package and build the crates as crates.io would
```

- `build/main.rs` drives `cc`, bindgen and the exported metadata from a single
  `NativeConfig`, so all of them share the same include paths and definitions.
- `build/config.rs` holds the pure logic. `tests/build_config.rs` tests it.
- The other integration tests build fixture crates with a nested `cargo`. They
  need `nm` and `objdump` and take a few minutes, because each one compiles LVGL.

[Development tasks](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/development-tasks.md)
describes every task.

## License

MIT, see [LICENSE](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/LICENSE).
LVGL is distributed under its own
[MIT licence](https://github.com/lvgl/lvgl/blob/master/LICENCE.txt).
