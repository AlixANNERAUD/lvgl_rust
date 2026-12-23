# AGENTS.md

Guidance for coding agents working on this repository. `CLAUDE.md` and
`GEMINI.md` are symlinks to this file: edit `AGENTS.md` only.

## What this repository is

A Cargo workspace with three crates:

- `lvgl-rust-sys/` (package `lvgl-rust-sys`, crate `lvgl_rust_sys`): a `-sys` crate. It compiles
  [LVGL](https://github.com/lvgl/lvgl) from source with `cc`, generates raw
  `no_std` FFI bindings with bindgen, and exports the native build
  configuration to dependent build scripts. It exposes the C API as is.
- `lvgl-rust/`: the safe, `no_std` layer on top of it.
- `lvgl-rust-gen/`: the host-only generator used by `lvgl-rust`'s build
  script.

Downstream users run on microcontrollers (ESP32, ...) as well as native and
WebAssembly hosts. Existing users depend on `lvgl-rust-sys` through git (Cargo
finds the package by name inside the workspace; since the rename from
`lvgl_rust_sys`, such a dependency needs `package = "lvgl-rust-sys"` to keep
its key) and use `default-features = false`, `shadcn-theme`,
`color_depth_16`/`color_depth_32`, their own `lv_conf.h` and the legacy
`LVGL_FONTS_DIR` mode. Do not break these paths.

## Repository map

Paths in the following sections are relative to `lvgl-rust-sys/` unless they
start at the repository root (`mise.toml`, `.github/`, `.cargo/`).

| Path | Role |
| --- | --- |
| `Cargo.toml` (root) | Workspace manifest; shared `edition`, `rust-version`, licence. |
| `.cargo/config.toml` (root) | Default `DEP_LV_CONFIG_PATH` (`lvgl-rust-sys/conf`). |
| `lvgl-rust-sys/build/main.rs` | Build script entry: resolves the config, compiles LVGL, exports metadata, runs bindgen. |
| `lvgl-rust-sys/build/config.rs` | Pure, `std`-only logic (define parsing, color depth, config dir checks, file collection). |
| `lvgl-rust-sys/src/lib.rs` | Includes the generated bindings in a `bindings` module and re-exports them; library tests. |
| `lvgl-rust-sys/src/string_impl.rs` | C string functions (`strlen`, `strcmp`, ...) for libc-less targets. |
| `lvgl-rust-sys/shims/freestanding/` | Headers for targets without a C library (`inttypes.h`). |
| `lvgl-rust-sys/shims/` | Small C helpers bound alongside LVGL (`lvgl_sys.h` is bindgen's root header). `lvgl_sys.c` may include `lvgl_private.h` to reach private fields; keep private types out of `lvgl_sys.h`. |
| `lvgl-rust-sys/conf/lv_conf.h` | Vendored LVGL configuration (tests, docs.rs, `use-vendored-config`). |
| `lvgl-rust-sys/lvgl/` | LVGL submodule (do not edit; bump the pinned commit instead). |
| `lvgl-rust-sys/lvgl_theme_shadcn/` | shadcn theme submodule, compiled with `shadcn-theme`. |
| `lvgl-rust-sys/shadcn-theme/` | Symlinks to the theme's `src/`, `include/` and `LICENSE`: Cargo leaves the submodule (a workspace of its own) out of the package, so the package ships these instead, and the build script falls back to them when the submodule is absent. |
| `lvgl-rust-sys/examples/external-fonts/` | Separate package showing how to build fonts in their own crate. |
| `lvgl-rust-sys/tests/` | Unit tests for `build/config.rs` and integration tests driving nested `cargo` builds. |
| `lvgl-rust-sys/tests/common/mod.rs` | Shared helpers for the integration tests. |
| `lvgl-rust-sys/tests/fixtures/font_incremental/` | Package used by the incremental rebuild test. |
| `lvgl-rust/src/base/` | Safe core: session and token (`session.rs`), handle registry (`registry.rs`), OBJ_ID hooks (`hook.rs`), the log of objects under construction (`construction.rs`), deferred requests (`drain.rs`), the deferred-free list of the `heap` feature (`deferred.rs`), the host deletion queues of `deferred-delete` (`deferred_delete.rs`), structural checks (`structural.rs`), views and handles. |
| `lvgl-rust/src/custom_class.rs` | Custom classes: `custom_class!`, `ClassOptions`, `CustomClass` (typed `create`), `CustomBase`, the `ClassDescriptor` statics and the list of written descriptors that the structural checks read, and the class event callback (`class_event`, `ClassEvent`). |
| `lvgl-rust/src/draw.rs` | The draw function of custom classes: `DrawEvent` (code, layer, area of the object, state) and `run`, which `class_event` calls for the draw codes. |
| `lvgl-rust/src/display_event.rs` | Display handlers: `DisplayEventCode`, `DisplayEvent`, `DisplaySub`, `Display::on`, `on_with`, `on_boxed`. |
| `lvgl-rust/src/embedded_graphics.rs` | Feature `embedded-graphics`: `DrawTargetFlush` (a `Flush` driver for embedded-graphics `DrawTarget`s), `TargetError`, the sealed `TargetColor` and the `walk` module that reads the draw buffer (one decoder for each LVGL format). |
| `lvgl-rust/src/display.rs` | `Display`: creation, geometry, deletion and the views of its active screen and layers (`screen_active`, `layer_top`, `layer_bottom`). |
| `lvgl-rust/src/base/ffi.rs` | Every LVGL call the core makes; `ffi_stub.rs` is its Rust model for Miri and loom. |
| `lvgl-rust/conf/lv_conf.h` | Second vendored configuration, with the OBJ_ID hooks the crate needs (handles and the construction log). |
| `lvgl-rust/build.rs` | Checks the `-sys` build (linked, OBJ_ID config) and writes `config.rs` (`LVGL_RUST_HANDLE_SLOTS`, `LVGL_RUST_MAX_CALLBACK_DEPTH`). |
| `lvgl-rust/size-gate/` | Firmware and script (`gate.sh`) checking lvgl-rust's footprint on thumbv6m and riscv32imc. |
| `lvgl-rust/examples/` | `first_application.rs` (the program of the tutorial, with assertions on what LVGL drew), `desktop.rs` (a scripted desktop shell) and `embedded_graphics.rs` (feature `embedded-graphics`: the screen of the tutorial on a `SimulatorDisplay<Rgb565>` through `DrawTargetFlush`, with assertions on the pixels and an optional PNG file); `mise run example` runs all three. |
| `lvgl-rust/benches/overhead.rs` | Benchmark of lvgl-rust against the raw calls (`harness = false`), with assertions on type sizes; writes Markdown tables with `LVGL_RUST_OVERHEAD_OUTPUT=<dir>`. `overhead_adapter.rs` is the benchmark of the embedded-graphics adapter, and `support/mod.rs` holds what the two share. |
| `lvgl-rust/benches/overhead-report.sh` | Runs the benchmark and the size gate and writes `documentation/reference/overhead.md` (`mise run overhead`). |
| `lvgl-rust-gen/src/` | Generator: parses `bindings.rs` (`parse.rs`) and the headers (`headers.rs`), loads the tables (`tables.rs`), classifies every function (`classify.rs`) and emits `gen.rs` (`emit.rs`). |
| `lvgl-rust-gen/tables/lvgl-9.6/` | Reviewed tables: `access.toml` (what is wrapped, shared or exclusive) and `events.toml` (handler tier and sendability of each event code), both generated by the audit from `audit.toml`; `classes.toml` (hierarchy, names, crate-owned and hand-written functions, composite parts), `relations.toml`, `overrides/**/*.toml`, `universe.txt`. |
| `lvgl-rust-gen/tests/golden/` | Expected generator output for the synthetic input of `tests/generate.rs`. |
| `mise.toml` (root) | Toolchain (Rust + mbx build cache) and tasks mirroring CI. |
| `assets/social-banner/` (root) | GitHub social preview: `screen/` renders its panel with lvgl-rust, `layout.py` and resvg compose it (`mise run social-banner`). |
| `assets/demonstration/` (root) | Animated GIF at the top of `README.md`: a program (its own package) builds a panel with lvgl-rust (`src/panel.rs`, a module that other programs can include), moves a scripted pointer device over it and writes the display buffer after each timer period as a frame (`mise run demonstration`). The GIF is committed. The frames and the build output are not. |
| `assets/web-demonstration/` (root) | Browser demonstration: a `cdylib` package that includes `assets/demonstration/src/panel.rs` (the panel of the GIF) and exports `demonstration_*` functions for `index.html`, which draws the pixels on a canvas and forwards the pointer (`mise run web-demonstration`, workflow `pages.yml`). Nothing built is committed. Its LVGL configuration, like that of `assets/demonstration/render.sh` and `assets/social-banner/render.sh`, comes from `assets/configure-panel.sh`. |
| `documentation/` (root) | User documentation, in the Diátaxis layout (see Documentation below). |

## Build model

`NativeConfig` in `build/main.rs` is the single source of truth. The same
include paths, definitions and target compiler flags feed:

1. `cc` (the `liblvgl.a` archive, only with the `build-lvgl` feature);
2. bindgen (as `-I`, `-D` and target-specific clang arguments);
3. the metadata exported through `links = "lvgl_rust_sys"`:
   `DEP_LVGL_RUST_SYS_INCLUDE_PATHS` (`;`-separated), `DEP_LVGL_RUST_SYS_DEFINES`
   (`;`-separated), `DEP_LVGL_RUST_SYS_CFLAGS` (`,`-separated `LVGL_CFLAGS`),
   `DEP_LVGL_RUST_SYS_COMPILER_FLAGS` (space-separated target defaults), and
   `DEP_LVGL_RUST_SYS_TARGET`. Two keys describe the build itself:
   `DEP_LVGL_RUST_SYS_BINDINGS` (absolute path to `bindings.rs`, read by the
   safe crate's generator) and `DEP_LVGL_RUST_SYS_LINKED` (`1` with
   `build-lvgl`, `0` otherwise).

Never add an include path or define to only one of these: the bindings, the
library and downstream C code (fonts) must agree on the ABI. The metadata names
and separators are a public contract used by dependent crates; changing them is
a breaking change.

Inputs:

| Input | Effect |
| --- | --- |
| `DEP_LV_CONFIG_PATH` | Directory containing `lv_conf.h` (required, except with `use-vendored-config` or `DOCS_RS`). Empty means unset. |
| `LVGL_CFLAGS` | Extra `NAME` / `NAME=VALUE` definitions, comma-separated. |
| `LVGL_FONTS_DIR` | Legacy mode: compile that directory's `.c` files into LVGL and bind its top-level headers. |
| `LVGL_SOFTWARE_BLEND_OPTIMIZATION_LEVEL` | Optimization level (`0`-`3`, `s`, `z`) of `lvgl/src/draw/sw/blend`, compiled by a second `cc` build whose objects join `liblvgl.a`. |
| `EMSDK` | Required for `*-emscripten` targets. |
| `color_depth_{1,8,16,24,32}` | Defines `LV_COLOR_FORMAT_DEFAULT` and `LV_COLOR_DEPTH`. Several enabled: smallest wins, with a warning. |
| `software-draw-<format>` | Defines `LV_DRAW_SW_SUPPORT_<FORMAT>=1` (`SOFTWARE_DRAW_FORMATS` in `build/config.rs`). |
| `software-draw-only-selected-formats` | Defines the other `LV_DRAW_SW_SUPPORT_<FORMAT>` as `0`. With any of these features, the generated `software_draw_formats_check.c` fails the build if `lv_conf.h` overrides a value. |
| `shadcn-theme` | Compiles and binds `lvgl_theme_shadcn`. |
| `build-lvgl` (default) | Compile the native library. Without it, only bindings are generated. |
| `use-string-functions` (default) | Link the Rust C string functions. |

Read every environment variable through `env_var()` in `build/main.rs`: it
emits `cargo:rerun-if-env-changed`. Variables that Cargo always sets (`TARGET`,
`OUT_DIR`, ...) go through `cargo_env()`. Any new input file or directory needs a
`rerun-if-changed`, otherwise edits will not trigger a rebuild. Variables that
bindgen or clang-sys read themselves are declared too: bindgen's
`CargoCallbacks` reports its own (its build script tracks the per-target forms
only for the host), and `CLANG_PATH` is declared by hand
(`native_build_interface` checks both).

Keep `build/config.rs` free of `cc`, `bindgen` and Cargo I/O so that
`tests/build_config.rs` can include it with `#[path]`. Put new parsing or
selection logic there, with tests.

## LVGL version

The `lvgl` submodule is pinned to **LVGL v9.6.1** (commit `a57f5f688`), the
latest stable release at the time of writing.

`git submodule status` and plain `git describe` show it as
`v9.3.0-1854-ga57f5f688`. This does **not** mean the checkout is outdated: the
upstream `v9.6.1` tag is lightweight and these commands only consider annotated
tags. Read the real version with:

- `git -C lvgl describe --tags` (prints `v9.6.1`);
- `lvgl/include/lvgl/lv_version.h` (`LVGL_VERSION_MAJOR/MINOR/PATCH`);
- the header of `lvgl/lv_conf_template.h`.

If `lvgl/` looks older than the commit recorded by the superproject (a `+` in
`git submodule status`), run `git submodule update --init --recursive` before
building: compiling old sources against the 9.6 `lv_conf.h` fails.

### Bumping LVGL

1. Check out the new release tag in `lvgl/` and stage the submodule.
2. Regenerate `conf/lv_conf.h` from `lvgl/lv_conf_template.h`. It must differ
   from the template only by:
   - `#if 1` instead of `#if 0` to enable the content;
   - `LV_COLOR_FORMAT_DEFAULT` wrapped in `#ifndef LV_COLOR_FORMAT_DEFAULT`, so
     the `color_depth_*` features can override it;
   - each `LV_DRAW_SW_SUPPORT_<FORMAT>` wrapped in `#ifndef`, so the
     `software-draw-*` features can set it (checked by
     `shipped_configs_let_features_set_software_draw_formats`);
   - `LV_USE_ASSERT_NULL` and `LV_USE_ASSERT_MALLOC` set to `1`.

   Verify with `diff lvgl/lv_conf_template.h conf/lv_conf.h`. Then derive
   `lvgl-rust/conf/lv_conf.h` from it; the two differ only by
   `LV_USE_OBJ_ID 1`, `LV_USE_OBJ_ID_BUILTIN 0` and `LV_USE_PRIVATE_API`
   wrapped in `#ifndef`, so `mise run test-deferred-delete` can set it
   through `LVGL_CFLAGS` (check with
   `diff lvgl-rust-sys/conf/lv_conf.h lvgl-rust/conf/lv_conf.h`).
3. Build and look for new LVGL deprecation warnings (`#warning ... is
   deprecated`). The build is expected to be warning-free with `conf/`.
4. Check the shims in `shims/` and the shadcn theme still compile, then run
   the full test suite.
5. Update the version in the README badge and feature list, in this file, and
   in the `vendored_lvgl_version_matches_readme` test in `src/lib.rs`.
6. Set the build metadata of the `lvgl-rust-sys` and `lvgl-rust` versions
   to the new release (`+lvgl.9.7.0`; the `version_metadata_*` tests of
   both crates check it) and add a row to the compatibility table of
   `documentation/reference/versioning.md`. An LVGL major or minor bump is
   a breaking release of both crates: mark its commit and pull request
   title with `!` (`build!: bump LVGL to 9.7.0`) so release-plz raises the
   right component.

## Testing

```sh
git submodule update --init --recursive
# Nested builds run offline; their packages have their own lockfile.
cargo fetch --manifest-path lvgl-rust-sys/examples/external-fonts/Cargo.toml
cargo fetch --manifest-path lvgl-rust-sys/tests/fixtures/font_incremental/Cargo.toml
cargo test -p lvgl-rust-sys -p lvgl-rust-gen               # full suite, a few minutes
cargo test -p lvgl-rust-sys --lib --test build_config      # fast loop, seconds
cargo test -p lvgl-rust-sys --lib --features shadcn-theme,color_depth_32
```

With [mise](https://mise.jdx.dev) installed, `mise install` sets up the
toolchain and `mise run fetch`, `mise run test`, `mise run test-fast`,
`mise run clippy`, `mise run fmt` and `mise run doc` wrap the same commands.
Cargo then goes through mbx ([mr boxington](https://github.com/jdx/mr-boxington)),
which caches the LVGL C objects and build script output; `mbx explain --last`
says why something was rebuilt. Keep `mise.toml` tasks and CI in sync.

`DEP_LV_CONFIG_PATH` defaults to `lvgl-rust-sys/conf/` through the root
`.cargo/config.toml` (only for
cargo commands run in this checkout; an explicit value wins).

`lvgl-rust` needs a configuration with the OBJ_ID hooks, with handles and in
views-only mode: it fails to build against `lvgl-rust-sys/conf` (a
`compile_error!` that says what to add). Test
it in a separate cargo invocation with its own configuration and target
directory, as its mise tasks do: `mise run clippy-safe`, `test-safe`,
`test-views-only` (no handles, `lvgl-rust/conf`, also with `defmt` and
`debug-counters`; its last step, `refuse-views-only-without-hooks.sh`,
checks that `lvgl-rust-sys/conf` and configurations with LVGL's own ids or
without automatic assignment are refused), `test-allocator`
(the `allocator` feature on a copy of the configuration with
`LV_STDLIB_CUSTOM`), `test-asan` (LVGL under
AddressSanitizer, with C library malloc so freed objects are visible),
`miri`, `loom`, `size-gate` and `test-compile-fail`. Do
not use `--workspace` for cargo commands that build `lvgl-rust`.

What the suites cover:

- `src/lib.rs` tests: LVGL initialization, color shims, the configured color
  depth really reaching the C library, the pinned LVGL version. Tests that touch
  LVGL global state must hold `lvgl_lock()`; LVGL is not thread safe and the
  test harness is multithreaded.
- `src/string_impl.rs` tests: C semantics of the string functions.
- `tests/build_config.rs`: `build/config.rs` logic, no cargo involved.
- Integration tests (`font_build_modes`, `incremental_font_build`,
  `native_build_interface`, `external_font_example`,
  `software_draw_formats`): build fixture packages
  with a nested `cargo --offline` through `tests/common::cargo()`, then inspect
  `bindings.rs`, `liblvgl.a`, binaries (`nm`, `objdump`) or Cargo's
  `Fresh`/`Compiling` lines. Each compiles LVGL, so they are slow.

- `lvgl-rust/src/tests.rs`: the core (sessions, handles, ownership, deferred
  requests, structural checks). The same tests run against LVGL and, under
  Miri, against `ffi_stub.rs`; keep the stub's behaviour in line with LVGL's
  for every function `ffi.rs` exposes. Tests hold the `LOCK` guard.
- `mise run miri` runs the core tests three times: without features, with
  `heap` (the deferred-free list and `LvBox` against the stub's heap,
  `ffi::malloc`/`free`, where Miri's leak check catches a block never
  freed), and with `growable-registry` and `free-observer` (registry
  chunks from the global allocator, reachable from the static, so not
  reported as leaks; the free observer).
- `lvgl-rust/src/tests.rs` `protocol` module: loom models of `Owned::drop`
  racing the drain (`--cfg loom`), and with `growable-registry` racing the
  publication of a chunk (`mise run loom` runs both).
- `lvgl-rust/src/tests.rs` `growth` module (`growable-registry`): chunk
  arithmetic up to the 65,535-slot limit, then objects filling the static
  slots and several chunks. `test-safe` runs with and without the
  feature (`defmt` and `debug-counters` in both). Tests
  that fill the registry must stop at `reg().capacity()` with the
  feature (the 65,535-slot limit is out of reach of LVGL's heap).
- `lvgl-rust/src/tests.rs` `raw_handles` and `free_observer`
  (`free-observer`) modules: `find_handle`, `into_raw`/`from_raw`, and the
  observer seeing every tracked object freed. `test-safe` runs the
  observer with the fixed registry.
- `lvgl-rust/tests/custom_classes.rs`: `custom_class!` classes over `Obj`
  and over another custom class (created first, so `ready` writes the
  custom base first): the options reach LVGL (size, editable and group
  flags, instance size), class checks, theme inheritance on and off
  (the default theme's card style), the rules of `Obj` for their children,
  deletion, ownership and moves (also of `Charger` over `Gauge`), a raw
  subclass of a custom class (external: delete, own, move refused, its
  custom parent kept), `create` refused in a tile view and a roller,
  typed handles, and a component with a custom root. Classes over
  generated widgets: `Arc` (theme, default size, class checks, `Deref`
  and `into_base`, and a class over a custom class over it), `TextArea`
  (label part kept, no clean), `Roller` (closed), `TabView` (`add_tab`,
  indexed parts), `Keyboard` (`set_textarea` with a handle of a custom
  class) and `Table` (the constructor's cell). Handles and ownership do
  not run views-only. The `state` module: classes with state over
  `Obj` and over a class with state (both states, offsets, drop order),
  the state seen at `CHILD_CREATED`, `state_mut`, the drop on delete,
  clean, the deletion of an ancestor and a dropped `Owned`, and the drop
  of the states when `create` fails (an instance over 65,535 B, a
  closed parent). Over-aligned states (`#[repr(align(16))]` and a `u64`):
  `an_over_aligned_state_is_aligned_inside_the_instance` and
  `a_state_with_a_u64_is_aligned_on_every_target` (alignment, the state
  inside the instance, base bytes and slack untouched, one drop each),
  `two_over_aligned_states_in_a_chain_do_not_overlap`,
  `an_over_aligned_chain_drops_the_subclass_first`,
  `an_over_aligned_state_after_a_small_state_starts_at_a_rounded_offset`
  (an instance that is not a multiple of `HEAP_ALIGN`) and
  `an_over_aligned_state_over_arc_stays_clear_of_the_arc` (`lv_arc_*`
  calls leave the state alone). All but the two chain tests create other
  objects between the creations, which vary the address modulo the
  alignment, and call `check_paddings`: under LVGL's built-in heap
  (`sys::LV_USE_STDLIB_MALLOC == sys::LV_STDLIB_BUILTIN`) it asserts that
  at least one object has padding before its state. Under another heap
  (the C library `malloc` of `test-asan`, which usually aligns blocks to
  16, or `LV_STDLIB_CUSTOM` of `test-allocator`) that assertion is
  skipped, and it does not apply to a `u64` whose alignment is at most a
  pointer. Under every heap, `check_paddings` asserts that no padding is
  larger than the slack.

  Other state tests in the same module:
  `a_state_in_a_class_over_arc_sits_at_the_arc_size_rounded_up` (class
  `Spinner`, a state that is not over-aligned) checks that the state
  starts at the arc instance size rounded up to its alignment and that
  `lv_arc_*` calls leave it alone. The drop of a state calls
  `Lvgl::enter`: `a_drop_started_by_safe_code_cannot_enter_a_session` and
  `a_drop_started_by_raw_code_cannot_enter_a_session` record its result in
  a static and expect `Error::Reentrant`. The session of the caller
  already refuses in the safe case and in the raw case with the session
  held. The raw case after the session was dropped (raw code that holds
  LVGL under the lock, at depth 0) is the one that proves the callback
  level of `drop_state`: without the level, `enter` succeeds there. Both
  tests then end the session and check that a new one starts, so the
  level is left after the drop.
  `an_owned_dropped_by_a_state_is_deleted_at_the_next_drain` and
  `an_owned_dropped_by_a_state_in_a_raw_deletion_waits_for_the_drain` (not
  views-only) give the state an `Owned` of another object: right after
  the deletion the object is still a child but its handle is dead (the
  request is recorded), and the next drain (`timer_handler`, or
  `Lvgl::enter` after a raw deletion) deletes it. The drop at `lv_deinit`
  is in `lifecycle.rs`. `mise run test-asan` runs every `lvgl-rust` test,
  these two files included.
- `lvgl-rust/tests/custom_class_events.rs`: `ClassOptions::on_event`
  and `on_query` against LVGL, with no handles (also views-only): the
  function sees its object, its state and the target of a bubbled event,
  and runs before the handlers of the object; it never runs during the
  creation (the restricted function does: the style refresh of
  `lv_obj_class_init_obj` sends `REFR_EXT_DRAW_SIZE`) nor for `DELETE`;
  a subclass runs the function of its base once and first, also without
  a function of its own, and so does a raw subclass that calls
  `lv_obj_event_base`; a raw handler that deletes the object inside the
  base processing (`VALUE_CHANGED` of a checkable object) stops the
  function for the outer `KEY`. The same holds when an ancestor is
  deleted and the `KEY` bubbled from a child. In the `bubbling_deletion`
  module, raw handlers delete their object, its parent or the parent of
  the target after the functions of their objects ran (not in the base
  processing). The bubbling stops, each function runs at most once and
  none runs for a freed object. Its control test shows both functions
  running without a deletion. In the `state_deletion` module, an object
  or its ancestor is deleted in the base processing: the state is
  dropped exactly once, and the function never runs after the drop.
  Recursion stops at the depth limit. Past the limit, the base
  processing (an arc's value) and raw handlers still run for every
  event. A class over `Arc` sees the new value at `KEY`. A restricted
  function answers `GET_SELF_SIZE`. The counts of these tests do not
  show which check stops the function after a deletion: without the
  `LV_RESULT_INVALID` check, the view check refuses after a read of the
  freed object, which only `mise run test-asan` sees.
- `lvgl-rust/tests/custom_class_draws.rs`: `ClassOptions::on_draw`
  against LVGL's refresh, with no handles (also views-only), on a display
  whose buffer holds the whole screen: the six draw codes in order, the
  area of the object, the clip area (the area extended by an extra draw
  size) and the buffer area, the state read and changed through its
  `Cell`, a raw `lv_draw_fill` into the layer checked in the flushed
  pixels, the function before the restricted function of its class and the
  handlers of the object, no call for draw codes sent without a layer, a
  subclass without state over a class with state (the base function
  first), and no call while a raw `DELETE` handler redraws the screen
  during the deletion of the object or of its parent. Each deletion test
  has a control (a redraw outside a deletion calls the function) and fails
  without the check of `draw::run`.
- `lvgl-rust/tests/clients.rs`: the per-client handle table of
  `documentation/how-to-guides/host-several-clients.md` (its `host`
  module is the guide's code: keep the two in step).
- `lvgl-rust/src/tests.rs` `deferred_delete` module (`deferred-delete`):
  the queues on stand-in objects freed as LVGL would (also under Miri),
  and its `protocol` module under loom (requests on other threads
  against the drain). `lvgl-rust/tests/deferred_delete.rs` is a host
  class against LVGL, with the registry and in views-only mode, with
  `host-object-ids` (the test defines `lvgl_rust_host_assign_id` and the
  four other OBJ_ID hooks) and without (the crate defines them); it needs
  `LV_USE_PRIVATE_API=1` (`mise run test-deferred-delete`).
- `lvgl-rust/tests/input_groups.rs`: `GroupView` and `IndevView` over devices
  and groups that raw code created (no handle), an empty group, an index
  past the end, an object in no group, a device whose kind raw code
  changed, a handler that runs while the parent of the focused object is
  deleted, and (`growable-registry`) a group in a registry chunk. The
  device test also runs in views-only mode; the group tests do not. The
  tests never run LVGL's timers, since the raw devices have no reader.
- `lvgl-rust/tests/input_scopes.rs`: `InputScope` (`src/input_scope.rs`)
  with crate and raw devices, a subset, the refusals (cell in use, too
  many devices, a group raw code created, a dead group), a scope dropped
  on another thread (ignored on WASI) and restored by the drain with its
  owned group deleted, nested scopes ended in both orders or dropped
  before one drain, previous and scope groups deleted during the scope,
  and devices deleted, replaced or changed to another kind during the
  scope.
- `lvgl-rust/tests/display_events.rs`: `Display::on`, `on_with` and
  `on_boxed`: the order of the four codes of an immediate load and the
  silence of an animated one, removal (a boxed closure dropped at once),
  `DELETE` (seen once, a boxed closure dropped once), a stale subscription
  after the display was deleted, in another cell reuse and on another
  display (`Dead`), and `screen()` against parameters a raw sender passes
  (a screen of another display, a deleted screen, garbage, NULL, a layer).
  Raw calls create and load the screens, so it also runs views-only. A
  raw sender that passes the system layer gets a view of it, and a
  handler's `delete_later` and `clean_later` on it and its child are
  refused (not views-only: the checks need handles).
- `lvgl-rust/tests/indexed_flush.rs`: the slice a flush receives with an
  indexed color format (I1, set by a raw call, since `DisplayFormat` has no
  indexed format): in partial mode the palette (8 bytes) and every row of
  the area, the last one of the screen included. The configuration of
  `lvgl-rust` defines `LV_DRAW_SW_SUPPORT_I1` only, so the test covers I1
  only. Runs views-only too.
- `lvgl-rust/tests/flush_sessions.rs`: `Lvgl::enter` inside `Flush::flush`
  fails with `Error::Reentrant` for a refresh by the session holder and for
  raw `lv_refr_now` and `lv_timer_handler` with no session, and a session
  starts again after the flush. Fails without the level of
  `flush_trampoline`.
- `lvgl-rust/tests/callback_levels.rs`: application code that LVGL or the
  crate runs during a call calls `Lvgl::enter` and must get `Reentrant`,
  with the session held and with raw code at depth 0 (no session): the read
  function of an input device, the free observer (`free-observer`, not
  views-only), a waker woken by the deletion of an object with an owned or
  a static queue (`async`, `heap`), a boxed handler closure of an object and
  of a display dropped by a deletion, and `DisplaySub::remove`
  (`heap`). Each fails without its level. The `lvgl_rust_host_assign_id`
  case is in `host_object_ids.rs`.
- `lvgl-rust/tests/driver_drops.rs`: the drop of a display driver and of an
  input reader (cell and boxed) calls `Lvgl::enter` and `driver_mut`; with
  the session held and with raw code at depth 0 (`Lvgl::assume` after the
  session was dropped), `enter` fails with `Error::Reentrant` and
  `driver_mut` is never reached. Fails without the level in `try_delete`
  and `Indev::delete`. A driver and a reader whose `Drop` panics (cell and
  boxed, `cfg_attr(panic = "abort", ignore)`): `catch_unwind` around
  `try_delete` and `Indev::delete` catches the panic, `driver_mut` gives
  `None`, a new `create` claims the cell, and the level ends. The cell
  tests fail without the guard of `release_cell`. The boxed test checks
  only the panic and the drop count: no suite sees a leaked block there
  (`test-asan` sets `detect_leaks=0`, and Miri runs only the library
  tests).
- `lvgl-rust/tests/display_driver_access.rs`: `DisplayCell::driver_mut`:
  `None` while unclaimed, the driver after `create` (a change through it
  reaches the next flush, also with a deferred flush pending), `None` after
  `try_delete` (the driver dropped once), and the new driver in a reused
  cell. The compile-fail case `display_driver_kept` rejects a reference
  kept across `Lvgl::timer_handler`.
- `lvgl-rust/tests/display_accepted_formats.rs`: `Flush::accepts_format`
  against LVGL. The default accepts every format. A driver that refuses
  the default format of a new display makes `Display::create` and
  `create_boxed` fail with `InvalidArg`, deletes the display and drops the
  driver once, and leaves the cell and the buffer free. A change to a
  refused format fails and keeps the old one. A display whose format raw
  code set to a refused one refuses every geometry change. The way out is
  a raw `lv_display_set_color_format` to an accepted format whose pixels
  the draw buffers hold (`set_color_format` works only for a format that
  `DisplayFormat` names, with buffers that fit). Runs views-only too.
  The unit test `every_field_of_a_new_core_holds_its_zero_value`
  (`src/display.rs`) checks that `DisplayCore::new()` has no non-zero
  field: a `static` `DisplayCell` must stay in `.bss`, so a field that
  holds a function pointer starts as `None`.
- `lvgl-rust/src/embedded_graphics.rs` unit tests (feature
  `embedded-graphics`): the decoders on synthetic bytes, the walk (stride,
  origin inside a byte, overflow of every product), the walk of every
  rotation (known values, an expected order written from the inverse of
  `lv_display_rotate_area`, I1 across a byte boundary, the refusals of the
  plain walk, a rectangle of the wrong size, a huge stride), the refusal of
  another format family, the formats that each color accepts and the error
  policy of the adapter (first error kept, count saturates). They run under
  Miri (`mise run miri`). One test compares the walk with the result of
  `lv_draw_rotate` (L8, RGB565, RGB888, XRGB8888; not under Miri, which has
  no C code).
- `lvgl-rust/tests/embedded_graphics.rs` (feature `embedded-graphics`):
  `DrawTargetFlush` against LVGL with a host `DrawTarget` that keeps a frame
  (80 × 48, for a display of 64 × 40) and every rectangle it was given.
  `Lenient` wraps the adapter and accepts every format, so one process covers
  every color at any color depth: a raw `lv_display_set_color_format` sets
  the format. A scene of two blocks (one not on a byte boundary) is drawn, a
  block moves, and the whole frame is compared with the scene in partial,
  direct and full modes for every color and format. A display offset of
  (6, 3) moves the areas in the target; in direct and full modes the position
  in the buffer is the area minus the offset, which only
  `lvgl_sys_display_raw_offset` gives (the test also checks that at 180
  degrees). `create` and `set_color_format` refuse a format of another
  family, a raw format change gives `TargetError::Format` and draws nothing,
  a failing target is kept until `take_error` and counted while the refresh
  goes on, the frame end function runs once after the last area (also after a
  failed one). At rotations 90, 180 and 270, a second scene (inside the
  40 × 40 pixels that exist at every rotation) is drawn in every mode, color
  and format, and each pixel of the frame is compared with the scene at the
  point that `lv_display_rotate_point` gives for it. A test checks, with
  places computed by hand from `lv_display_rotate_area`, where the block in the
  top left corner of the scene lands (this fails when 90 and 270 degrees are
  swapped). A rotation with a display offset gives `Unsupported` and draws
  nothing, and the display draws again at rotation 0. Matrix rotation is not
  tested: the vendored configuration has
  `LV_DRAW_TRANSFORM_USE_MATRIX 0`, so with `LV_USE_CHECK_ARG 1`
  `lv_display_set_matrix_rotation` returns at once (`lv_display.c:1130`).
- `lvgl-rust/examples/embedded_graphics.rs` (feature `embedded-graphics`,
  `mise run example`): the program of the tutorial on a
  `SimulatorDisplay<Rgb565>` through `DrawTargetFlush`. It clicks the button
  three times and asserts that no flush failed, that the button has the main
  color of the blue palette (the theme color) and that the label box is not
  blank and differs from its state before the clicks. Given a path, it saves the target as a PNG
  file (`OutputImage::save_png`). The simulator is a dev-dependency with
  `default-features = false`: no SDL, so CI runs it. The SDL window is in
  `documentation/how-to-guides/draw-on-embedded-graphics-displays.md` only,
  as a snippet that no job builds. Keep the example and that guide in step.
- `lvgl-rust/tests/system_layer.rs`: the system layer (not views-only).
  The cursor of a raw pointer device (`lv_indev_set_cursor`) and a raw
  label standing for a monitor label (`LV_USE_SYSMON` is 0 in the vendored
  configuration) are children of the layer that safe code cannot delete,
  own, move or reorder; the layer cannot be cleaned, deleted, given a
  child or an object. Also through `get_screen` of a deeper object, whose
  own descendants stay editable, and the top and bottom layers stay open.
- `lvgl-rust/tests/created_widgets.rs`: the `tracker` module of
  `documentation/how-to-guides/track-created-widgets.md` (keep the two in
  step): `CHILD_CREATED` handlers on the active screen and the layers
  (`Display::screen_active`, `layer_top`, `layer_bottom`) and
  on the screens a `SCREEN_LOAD_START` display handler names. It checks
  widgets created before and after the start, nested widgets (the event
  bubbles, so the screen sees every depth), a screen loaded twice (one
  handler), an animated load (no display event: `synchronize` and `observe`
  at creation cover it) and a screen loaded from inside its own handler
  (`Obj::on` returns `Busy`, the retry runs at the next drain). A text area
  checks that the tracker reports its label (created by the constructor,
  while `ta->label` is NULL) from `param_obj()`, not from the target. A
  display whose active screen raw code deleted (`screen_active` gives
  `None`) is tracked through its layers and the next loaded screen. A
  screen loaded right after raw code created a widget on it is observed at
  the next drain (the display handler sees no view of the widget). No
  test deletes a layer: raw code that does leaves LVGL's pointer dangling.
  Not views-only (the retry needs a handle).
- `lvgl-rust/tests/objects_under_construction.rs`: the text area of issue
  #131 seen from a `CHILD_CREATED` handler (the target, the parent of the
  label, a handle resolved in the event and a walk from the screen all
  give `None` while the text area constructor runs), a widget without
  parts, and objects that raw code created (hidden until lvgl-rust runs at
  depth 0). It also runs in views-only mode (the handle route does not exist
  there). The core test `views_in_callbacks_refuse_objects_under_construction`
  (`src/tests.rs`, also under Miri) covers the full log.
- `lvgl-rust/tests/host_object_ids.rs` (`views-only` and `host-object-ids`):
  a host that defines `lvgl_rust_host_assign_id` and the four other OBJ_ID
  hooks and owns the `id` field. The crate's `lv_obj_assign_id` logs each
  construction before it calls the host.
- `lvgl-rust/tests/refuse-views-only-without-hooks.sh`: builds views-only
  mode on `lvgl-rust-sys/conf` (with and without `host-object-ids`) and on
  copies of `lvgl-rust/conf` with `LV_USE_OBJ_ID_BUILTIN 1` and with
  `LV_OBJ_ID_AUTO_ASSIGN 0`, and checks that each build fails and names the
  three lines for `lv_conf.h`. Each configuration compiles LVGL once.
- `lvgl-rust/tests/lifecycle.rs`: `init`, ticks, `deinit` (terminal, so in
  its own process), with display handlers: `DELETE` reaches them inside
  `deinit`, a boxed closure is dropped there, and a handler that
  invalidates an object at `DELETE` sends events to the display after the
  boxed closure is dropped (its block must stay readable: run under
  `mise run test-asan`). Two classes with state: one of size 0 and one
  with a `u32` (not zero-sized, so `deinit` finds it at the offset in the
  instance), which must be dropped once with its value.
- `lvgl-rust/tests/compile_fail.rs`: trybuild cases
  (`tests/compile-fail/**/*.rs`, with `async/` and `heap/` for those
  features) that must fail to build, each with its expected `.stderr`: views
  used across exclusive calls or past their session, two `ObjMut`, a
  created child used with exclusive calls or alongside its parent's
  `ObjMut`, an `ObjMut` kept after `into_base`, `!Send`
  values crossing threads or given to `on`/`timer`/`post`, capturing
  closures (post-monomorphization `const` asserts: trybuild builds to
  codegen, so they are caught), exclusive calls from handlers, event
  codes sent without the access they need, display handlers (a capturing
  closure, an event or screen kept past the handler, an exclusive call, a
  `stop_processing`, a `stop_bubbling`, an `EventCode` given for a
  `DisplayEventCode`, a boxed closure borrowing a local), `Owned`,
  `Handle` and `StaticRx` misuse, non-`'static` retained data, a custom
  class over a base that is not a `CustomBase` (`TileView`:
  `custom_class_unsupported_base`, `MsgBox`:
  `custom_class_message_box_base`) or upcast to a class that is not its
  base (`custom_class_upcast_to_unrelated`), `state_mut` called while a
  reference from `state()` is alive
  (`custom_class_state_borrowed_across_state_mut`, E0502), or on a view
  (`custom_class_state_mut_on_view`), and class event functions that make
  an exclusive call (`custom_class_event_exclusive_call`), capture a value
  (`custom_class_event_capturing_closure`), belong to another class
  (`custom_class_event_other_class`) or keep the object of the event past
  the call (`custom_class_event_object_kept`, E0521), and draw functions
  that keep the state past the call (`custom_class_draw_state_kept`,
  E0521), capture a value (`custom_class_draw_capturing_closure`), belong
  to another class (`custom_class_draw_other_class`), read the state of a
  class without state (`custom_class_draw_state_without_state`) or send
  the event to another thread (`custom_class_draw_event_sent_to_thread`).
  Ignored by plain
  `cargo test` (rustc's messages change between versions); `mise run
  test-compile-fail` runs it on a pinned compiler. When raising that
  version, or after changing a message the cases hit, refresh the snapshots
  with `TRYBUILD=overwrite mise run test-compile-fail` and check that every
  case still fails for its stated reason. A new soundness guarantee
  enforced by types gets a case here.
- `lvgl-rust/size-gate/gate.sh`: links firmware for thumbv6m and riscv32imc
  (16 slots and views-only) and checks the crate's symbols: registry size and
  `.bss` placement, the construction log (36 B, in every mode), the head
  of the custom class list (4 B, in every mode), no `.data`,
  no `core::fmt` or panic code, the OBJ_ID hooks (defined in every mode),
  and a code budget per target (set in the `size-gate` task). Raise a
  budget only in the change that needs it, and say why. The task also
  checks that `async`, `heap` and `growable-registry` compile together for
  both targets, and `test-views-only` runs with and without them. An
  optional fourth argument enables firmware features (`defmt`,
  `debug-counters`, `growable-registry`, `deferred-delete`, `display`,
  `embedded-graphics`); the gate then
  expects the 8 bytes of counters in `.bss`, and none without
  `debug-counters`, and with `growable-registry`
  `4·(16 − log2 N) + 8` more bytes of registry. That firmware brings a
  bump allocator over a 4 KiB static (its own symbols, not the crate's),
  and its runs have their own budgets. `display` creates a display with a
  driver that sends nothing, and `embedded-graphics` the same display with
  `DrawTargetFlush` over a target that discards its pixels (the cell and
  the draw buffer are firmware statics, outside the crate's `.bss`). The
  adapter costs the difference between the two runs; `overhead-report.sh`
  prints it. The gate counts as crate code the symbols named
  `lvgl_rust::...` or `<lvgl_rust::...`, and the trait impls of the crate on
  foreign types (`<Rgb565 as lvgl_rust::embedded_graphics::TargetColor>::fill`,
  instantiated for the firmware's target). It counts the default methods of
  crate traits instantiated for firmware types too
  (`<Silent as lvgl_rust::display::Flush>::accepts_format`), since the
  instantiation is the crate's cost. The methods that the firmware writes
  itself for a crate trait (`flush`) and its impls of foreign traits
  (`<Null as DrawTarget>::fill_contiguous`) are firmware code: a new method of
  that kind goes into `firmware_methods` in `gate.sh`.
- `lvgl-rust/tests/counters.rs`: the `debug-counters` values (drained and
  refused requests, skipped callbacks, leaked drivers) and, with `defmt`,
  which types implement `defmt::Format` (a host has no logger).
- `lvgl-rust/benches/overhead.rs` and `mise run overhead`: times each
  safe operation against the raw call it replaces (release profile,
  feature `heap`, `lvgl-rust/conf`, safe and raw samples alternating), then
  `lvgl-rust/benches/overhead_adapter.rs` (feature `embedded-graphics`)
  times a display refresh through `DrawTargetFlush` against a hand-written
  `Flush` (the same pixels, checked to give the same frame; whole screen,
  a small block and a screen turned by 90 degrees). The adapter has its
  own benchmark because a build of `overhead` with the feature moved the
  event rows by 1 to 2 ns, with the same instructions at other addresses
  (code placement). Both share `benches/support/mod.rs`. The task
  then runs the size gate and writes `documentation/reference/overhead.md`
  with the machine, compiler, LVGL version and commit. Not in CI: host
  times vary between machines. Without the thumbv6m or riscv32imc C
  toolchains the script takes the crate's sizes from the size-gate job of
  CI, and the page says so. That page is generated: never edit it by
  hand. Rerun the task, on a clean commit, when a change moves the
  numbers (the core, the trampolines, the registry, a size budget), and
  update the figures other pages quote from it (the Performance section of
  `how-to-guides/draw-on-embedded-graphics-displays.md` quotes the adapter
  rows).

Rules for integration tests:

- Always start nested builds with `common::cargo()`. It sets `--offline`,
  `CARGO_TERM_COLOR=never` (CI forces colors, which breaks matching on
  `Fresh lvgl-rust-sys`), the vendored config, and clears `LVGL_FONTS_DIR`,
  `LVGL_CFLAGS` and `LVGL_SOFTWARE_BLEND_OPTIMIZATION_LEVEL` inherited from
  the outer environment.
- Use `common::scratch_dir()` for fixtures and separate target directories, and
  remove them at the end of the test.
- A fixture with its own `Cargo.lock` needs an empty `[workspace]` table (so
  Cargo does not attach it to the root workspace) and a matching `cargo fetch` in the
  `fetch` task of `mise.toml` (which CI runs), otherwise CI fails with "no
  matching package".
- Restore any tracked file a test modifies, even on failure (see `RestoreFile`
  in `tests/incremental_font_build.rs`).

## CI

`.github/workflows/ci.yml` runs with `RUSTFLAGS=-D warnings`. Every job
installs the toolchain from `mise.toml` (`jdx/mise-action`); jobs that compile
use `jdx/mr-boxington-action` to persist the mbx cache and run Cargo
through `mise exec` (mise routes it through mbx, so builds never call `mbx` directly).
Caches are saved only on pushes to `main`; pull requests restore them. It
checks:

- `cargo fmt --check` for the workspace, the example and the fixture;
- clippy on `lvgl-rust-sys` (default, `--all-features`,
  `--no-default-features`) and `lvgl-rust-gen`;
- `lvgl-rust`: clippy, tests, views-only mode, ASan, Miri and loom, plus a
  `wasm32-unknown-unknown` build and the size gate;
- the full test suite with default features, plus library and build-config
  tests for `shadcn-theme`, `color_depth_32`, `color_depth_8` and without string
  functions;
- cross builds for `wasm32-unknown-unknown` and `riscv32imc-unknown-none-elf`,
  `wasm32-wasip1` (`mise run cross-wasip1`: wasi-sdk and wasmtime as task
  tools, then the `-sys` library tests, the `lvgl-rust` tests and the
  desktop example under wasmtime) and `lvgl-rust` firmware for Cortex-M4/M7
  and Cortex-M33 (`mise run cross-arm`: thumbv7em and thumbv8m.main, with
  handles and views only);
- `lvgl-rust` with 16-bit color, and with 32-bit color and the shadcn
  theme (`mise run test-matrix`);
- the compile-fail cases of `lvgl-rust` (`mise run test-compile-fail`, on
  the compiler version that task pins);
- `cargo check` of the three published libraries with the minimum Rust
  version and the latest dependency releases (`mise run msrv`) on the host
  and both cross targets; raise the version in the task and in the root
  `rust-version` together;
- `cargo doc` in docs.rs mode (`DOCS_RS=1`, empty `DEP_LV_CONFIG_PATH`);
- packaging (`mise run package`): the three crates packaged as crates.io
  would and each built from its package. `lvgl-rust-sys` ships only what the
  build script reads (its `include` list keeps it under crates.io's 10 MB
  limit); a new input directory of the build script must be added there.
  Cargo verifies `lvgl-rust` against the other two through a temporary
  registry with the same path and versions on every run, and never
  re-extracts or rebuilds a registry package it has seen: the task deletes
  `target/package` and the extracted `lvgl-rust-*` copies in
  `$CARGO_HOME/registry/src` (the mbx cache carries that directory between
  jobs) first. Anything else that runs `cargo package` needs the same.

Other workflows:

- `pages.yml`: builds the browser demonstration (`mise run web-demonstration`)
  when it, `lvgl-rust` or the workflow change, and uploads it as a Pages
  artifact. On `main` it publishes the page, but only when the repository
  variable `PAGES_ENABLED` is `true` (the owner also sets the Pages source to
  "GitHub Actions"): without the variable the job is skipped, not failed.
- `coverage.yml`: `mise run coverage` (cargo-llvm-cov over the three crates,
  integration tests excepted) uploaded to Codecov (`CODECOV_TOKEN`).
- `release.yml`, on pushes to `main`: release-plz (`release-plz.toml`)
  keeps a release PR up to date (versions and per-crate `CHANGELOG.md`
  from the commit messages) and, once it is merged, publishes the crates
  (`CARGO_REGISTRY_TOKEN`), tags them `<crate>-v<version>` and creates
  GitHub releases for `lvgl-rust-sys` and `lvgl-rust`. Path dependencies
  between the crates carry a version, which release-plz bumps.
  `lvgl-rust-sys` and `lvgl-rust` share one version (`version_group`),
  whose build metadata names the vendored LVGL (`+lvgl.9.6.1`), and
  release-plz keeps that metadata when it bumps; dependency requirements
  carry no metadata (Cargo ignores it). See
  `documentation/reference/versioning.md`. The dependency snippets of the
  READMEs and of `documentation/` name the current minor version
  (`lvgl-rust = "0.5"`): a release that raises the minor version updates
  them (`git grep -n '"0\.4"' -- '*.md'`).
  The release PR job runs cargo-semver-checks, which documents
  `lvgl-rust` with every feature at once; it runs in docs.rs mode
  (`DOCS_RS=1`), since some features need their own `lv_conf.h`. A new
  feature must keep that build working.
- `pr-title.yml`: pull request titles follow the commit convention below
  (squash merges become changelog entries).

Before pushing, run at least:

```sh
cargo fmt --all --check
RUSTFLAGS="-D warnings" cargo clippy -p lvgl-rust-sys -p lvgl-rust-gen --all-targets
RUSTFLAGS="-D warnings" cargo clippy -p lvgl-rust-sys --all-targets --all-features
RUSTFLAGS="-D warnings" cargo test -p lvgl-rust-sys --lib --test build_config
```

or `mise run check`, which runs the same checks plus clippy for every feature
set and the `lvgl-rust` clippy and tests.

## Generated wrappers

`lvgl-rust/build.rs` runs `lvgl-rust-gen` on the bindings of the current
build (`DEP_LVGL_RUST_SYS_BINDINGS`) and writes `$OUT_DIR/gen.rs`, included
as the `widgets`, `enums`, `functions` and `props` modules, plus `$OUT_DIR/coverage.txt`
listing what happened to every bound function. Disabled widgets are simply
absent from the bindings, so nothing is generated for them; `lv_use_<x>`
cfgs mirror the `LV_USE_*` values for hand-written code.

- **A function is wrapped only if `access.toml` lists it**, as `shared`
  (view method), `exclusive` (`ObjMut` method, or `&mut Lvgl`), `pure`/`isr`
  (free function) or `raw` (stays in `sys`). `access.toml` is generated by
  the audit (below): never edit it by hand.
- Pointer parameters are retained (raw) until `overrides/` classifies them
  (`copied_str`, `static_str`, `copied`, ...). `@nullable` in the header gives
  `Option`. Object returns are untyped (`&Obj`) unless an override certifies
  the class.
- Every constant of an enum type becomes a constant of its newtype, unless
  its `[type.<c_type>]` override lists it in `skip` (names without the
  type prefix, with a `why`). Skip a count that LVGL uses as an array
  length and that a wrapped function passes on as if it were a value
  (`LV_IMAGEBUTTON_STATE_NUM`: `lv_imagebutton.c:85-87` index three
  arrays with the state, unchecked). Before keeping a `*_LAST` or
  `*_NUM` constant, read what the wrapped functions do with it.
- Styles and fonts are typed by the generator, without overrides:
  `lv_style_<x>(lv_style_t *, ...)` becomes a `StyleMut` method (exclusive
  whatever the audit says, since objects may be reading the style),
  `const lv_style_t *` parameters take a `'static` `Style` or `ConstStyle`
  (`StyleRef`), `const lv_font_t *` ones a `&'static Font`, and
  `lv_style_selector_t` a `Selector`. `lv_font_t *` (writable) stays raw:
  fonts may sit in flash. Each `lv_style_set_<p>` whose value fits a
  constant also gets a `props::<p>` constructor for `const_style!`, and
  each `lv_font_t` static of the bindings a `const` `Font` constructor.
- Data LVGL keeps and reads later (image sources, button maps, gradients,
  transitions, color filters, color keys) is mapped with
  `kind = "retained", rust = "<Type>"` to a type of `lvgl-rust` that makes
  it `'static` and checks its layout (terminators, sizes, first bytes):
  `RETAINED_TYPES` in `tables.rs` lists them, each with a `const fn
  as_ptr`. Data LVGL writes stays raw. Retained data whose setter needs
  more than a type is wrapped by hand: keyboard layouts (`KeyboardMap`,
  global per mode, with `set_popovers` showing the mode's layout again
  before LVGL copies its control map), scale labels (`ScaleLabels`; the
  15-bit tick counts keep LVGL's `uint16_t` label index from wrapping) and
  grid templates (`grid.rs`: the grid layout is set only with both
  templates, in the local style, the other layout setters refuse
  `LV_LAYOUT_GRID` and `remove_local_style_prop` the templates, so LVGL's
  unchecked subgrid path, `lv_grid.c:321-325`, is unreachable; cell spans
  are bounded because LVGL's clamp overflows, `lv_grid.c:550-558`). The
  template style setters stay raw: they accept NULL, which would hide the
  local templates.
- A string getter that points into the object stays raw until an override
  says `returns = "borrowed_internal"` (after checking that the pointer is
  the object's own text, a literal or static text it was given, never
  something else such as an image source). It becomes a copy-out
  `x_into(&self, buf)` on the view, since a shared setter could free the
  string, and a borrowing `x(&mut self)` on `ObjMut`.
- `classes.toml` `crate_owned` functions can never be shared or exclusive;
  `manual` ones are wrapped by hand in `lvgl-rust/src/base/` or next to
  the types they need (`manual.rs`, `grid.rs`, `button_map.rs`;
  `chart.rs`: series tokens checked against the chart's list; `table.rs`:
  cell bounds and sizes; `tileview.rs`: tiles and a size check wrapped
  around LVGL's scroll handler by `create`; `calendar.rs`).
- `classes.toml` `[composite.<widget>]` tables drive the structural checks:
  `parts` are the objects LVGL holds pointers to (getters, `child:N`,
  `shim:`), `indexed` how many levels below a part LVGL finds objects by
  index, and `parts = []` declares a widget whose children are all the
  application's. `closed = true` marks a widget that finds or casts its
  children by position (a roller's label, a tile view's tiles): no child
  is created in it, moved into it or reordered within it except through
  its own API (`child:N` parts need it). `pinned = true` marks a widget
  whose handlers read its parent as the widget that created it (calendar
  headers): it never changes parent. Inside a widget class with no entry,
  nothing can be deleted, owned, moved, reordered or cleaned, and no child
  can be created. Subclasses inherit their base's entry
  (`lv_obj_has_class`). Add an entry only after reading the widget's
  sources (constructor, cached pointers, `lv_obj_get_child` uses, handlers
  that walk up to a parent).
- Pointer parameters stay raw, and index parameters (`idx`, `*_id`, `row`,
  `sel_opt`, ...) too, until an override gives their kind with a `why`
  citing the lines that copy, write or bounds-check them (a check under
  `LV_USE_CHECK_ARG` or `LV_ASSERT` does not count: configurations turn
  them off). Functions in `relations.toml` are raw unless wrapped by hand
  with a clear-on-delete watcher (`manual.rs`: the keyboard's textarea);
  `raw = true` marks those that cache another object and cannot be cleared.
- An exclusive call taking another object takes a `Handle` (resolved
  under the exclusive access) and returns a `Result`; one returning an
  object lends a view borrowing the `ObjMut`.
- `lv_<w>_create` follows its `access.toml` entry like any other call
  (every widget's is exclusive: creation adds the object to the default
  group, which can focus another object whose handler moves objects). An
  exclusive one becomes `W::create(&mut ObjMut<'_, P>) -> &W`, a view
  borrowing the parent's `ObjMut` (never an `ObjMut` of the child: its
  exclusive calls could delete the parent while the parent's `ObjMut` is
  in scope), and `create_owned` with the same parent; a shared one would
  take a parent view, and one that `consumes` (may delete its parent)
  stays raw. No API derives an `ObjMut` from another one by
  reborrowing (`into_base` takes `self`): a consuming call on the
  reborrow could delete the original's object. The hand-written
  `Obj::create` and `Lvgl::create_screen` follow `lv_obj_create`'s entry.
- `events.toml` (generated by the audit, below) gives `HANDLER_SHARED`,
  the bitmask `handler_allowed` (`event.rs`) tests, and the code types
  `SafeEventCode` (sendable with shared access: `Obj::send_event`) and
  `SendableEventCode` (deleting codes too: `ObjMut::send_event`, which
  consumes the access and returns it if the object survived), plus
  `HANDLER_RESTRICTED` (`query_handler_allowed`, `query.rs`) and
  `QueryCode`, the codes restricted handlers (`Obj::on_query`) take.
  None has a public constructor.
- A widget whose `lv_<w>_create` entry has `plain_create` (the audit's proof,
  below) gets `unsafe impl CustomBase` at the top level of `gen.rs`
  (`emit.rs`), unless `classes.toml` lists the function as `manual`. A marker
  other than `lv_<w>_class` fails the build (`Tables::validate`).
- Table errors always fail the build. Entries for functions missing from a
  build's bindings warn (they may be disabled by that `lv_conf.h`) unless
  `universe.txt` lists them; `LVGL_RUST_GEN_STRICT=1`, set for every mise
  task, turns those warnings into errors.
- After changing the generator, rerun `UPDATE_GOLDEN=1 cargo test -p
  lvgl-rust-gen` and review the diff of `tests/golden/`.
- On an LVGL bump, add `tables/lvgl-<major>.<minor>/`: the generator refuses
  bindings without matching tables. Then run `mise run bump`: it rewrites
  `universe.txt` from the bindings built with `lvgl-rust/conf` and lists
  `[hierarchy]` lines that disagree with the `.base_class` of the LVGL
  sources, and stale table entries (functions or parameters that no
  longer exist). Fix those by hand, then run `mise run audit`.
  `audit-check` runs `bump --check`.

## Access audit

`mise run audit` (`lvgl-rust-gen audit`, feature `cli`) compiles the vendored
LVGL with `lvgl-rust/conf` to LLVM IR (pinned clang from mise, fixed
`x86_64-unknown-none-elf` target, so the result does not depend on the
host), builds a call graph and rewrites `access.toml` and `events.toml`;
CI runs `mise run audit-check`. A function that can reach a sink (`sinks`
in `audit.toml`: deleting objects or displays, shrinking children arrays,
freeing group nodes) is exclusive, with the witness path as `why`; one that
schedules a deletion for later is raw; anything else is shared, unless the
held-region analysis (below) makes it exclusive.

The graph is conservative; `audit.toml` makes it precise without losing
soundness:

- callbacks are tracked per struct field (`_lv_obj_class_t.3`, ...), through
  setters' parameters; an indirect call reaches only what LVGL stores in
  that field, and an unresolved one every escaping function of its
  signature;
- event sends with constant codes reach only the handlers of that code, and
  `if (code == ...)` guards in handlers are followed;
- widget code reaches only handlers registered by core code, by itself, by
  widgets it creates or that create it, and by its `peers`;
- animation callbacks are attributed to whoever installs them
  (`caller_slots`);
- animations are told apart (`[animation]`, `identity.rs`): each local
  `lv_anim_t` a function fills through setters and starts is a profile
  (its callbacks per field, the struct type of its `var`, whether
  `early_apply` is off); a local whose address goes anywhere else matches
  everything. `lv_anim_delete(var, exec_cb)` and the replacement in
  `lv_anim_start` are specialised per key (a constant `exec_cb`, the type
  of `var`) and reach only the `deleted_cb`s of the animations the key can
  match. Pointer types come from uses (`getelementptr`, forwarding to a
  typed parameter), generalised to the root of the first-member chain
  (`_lv_label_t` is `_lv_obj_t`); two roots differ only if neither starts
  with a union or byte buffer. The held-region analysis uses the same keys:
  the animation `lv_anim_start` keeps across its callbacks is freed only by
  removals that match it, across the codes its callbacks send; the one
  `remove_concurrent_anims` compares against (`concurrent_removal`) only
  across the codes of the `deleted_cb`s of animations the removal matches
  (they share its `exec_cb` and `var`); and an animation the frame itself
  unlinked from the running list (`unlink`: a must analysis over the
  blocks, the local not written since and its address never stored or
  passed to a call) by no other removal, since every
  removal frees only what it finds in that list;
- object creation is specialised by class (`[construction]`): an
  `lv_obj_class_init_obj(obj)` call whose argument is a local holding only
  the result of `lv_obj_class_create_obj(&class, ...)`, with no call and
  no store through a pointer on any path between them, runs only the
  constructors of that class and its bases (read from the class globals'
  initializers);
- `[infeasible.<name>]` removes calls that cannot happen in one calling
  context (`context = "caller -> callee"`, `calls`), with the LVGL lines
  that prove it: the callee is specialised for that caller;
- `[own_deletions.<function>]` lists direct deleting calls that delete
  only an object the function just created (`lv_msgbox_create` deleting
  its new box when the content allocation fails), with the lines that
  prove it: `consumes` is computed without those edges, the function
  stays exclusive, and any other deleting path still makes it consume;
- `exceptions` holds hand decisions (pure functions), with a reason.

`plain_create = "<class global>"` marks an `lv_<widget>_create` function in
`access.toml` when `plain_creation` (`graph.rs`) proves from the LLVM IR
that it takes the parent as its only parameter and does only
`obj = lv_obj_class_create_obj(&class, parent); lv_obj_class_init_obj(obj);
return obj;`. The guarantee: exactly these two calls, in this order on the
single path from the entry block to the `ret`; no other call, no indirect
call, no store through a pointer, no atomic instruction, no fence, no inline
assembly and no `llvm.*` intrinsic with an effect (`Function::unmodelled`;
lifetime markers, debug information and `llvm.memcpy` and `llvm.memmove`
are allowed, and the copies count as stores); no block with two
successors (the empty blocks of the log macros are allowed); the parent
read from the local that holds the parameter; and the object returned
unchanged. The audit computes the marker on `lvgl-rust/conf` only. There
`LV_USE_LOG` is 0, so the blocks of the log macros are empty. With
`LV_USE_LOG 1` the C functions also log (`lv_log_add`, and
`LV_LOG_DEPRECATED`, which expands to `LV_LOG_WARN_ONCE`, in the menu, the
list and the window): a custom class skips that logging, which is
acceptable.

The marker is what `CustomClass::create` makes, so only a widget with this
marker can implement `CustomBase`. It says what the C function does, not
that the widget is a good base: the composite rules of `classes.toml` still
apply. A creation function that `classes.toml` lists as `manual` (the tile
view: `TileView::create` installs a wrapper around LVGL's scroll handler)
never implements `CustomBase`, even with the marker. The generator reads the
field (`Shape::Create { custom_base }` in `classify.rs`, the impl in
`emit.rs`) and implements `CustomBase` for the widget when the marker equals
`lv_<widget>_class`; `Tables::validate` fails the build when it names another
class. A function that the audit cannot prove stays without the marker; never
write the marker by hand.

### Event codes (`events.toml`)

One `[code.LV_EVENT_X]` per code of `lv_event_code_t` in this
configuration (names and values come from clang: an AST dump filtered on
`LV_EVENT_`, then a generated C file compiled to IR, so `#if` conditions
and implicit values are exactly LVGL's; custom codes, flags and sentinels
are left out):

- `deleting`: a handler of the code (or of every code), or a class event
  callback sending it runs, reaches a sink;
- `param`: the `param_getters` (`lv_event_get_param` and getters that
  return or dereference the parameter unchecked; `param_checked_getters`
  return 0 for NULL) that code running for it calls under a guard that
  admits it;
- `sendable`: `"no"` if `param` is not empty (safe code sends NULL),
  `"exclusive"` if `deleting` or if the send frees memory held across a
  shared code, else `"shared"`;
- `handler`: `[event_policy]` hand decisions first (`"none"` for the
  codes sent only to displays and `CREATE`, each with a `why` citing its
  send sites; `sendable = "no"` for `DELETE`), then
  `"restricted"` for `blockable_codes` (draw and query codes: handlers
  there would run in the middle of layout or rendering; their handlers
  get a `QueryEvent`, which reaches only the typed parameter), else
  `"shared"`. A shared code becomes restricted only if a hazard cannot be
  resolved by making its freer exclusive (a freer with a hand-fixed
  access): the audit warns. The tier holds for display handlers too: the
  held-region analysis counts the constant-code calls of every `[send]`
  function, `lv_display_send_event` included, as sends of that code;
- `display`: LVGL sends the code to displays (a call of `display_sender`,
  `lv_display_send_event`, with that constant code); `why` names the
  sending functions. The generator emits `HANDLER_DISPLAY` (shared and
  `display`), which `display_handler_allowed` (`event.rs`) tests.
  `DisplayEventCode` (`display_event.rs`) asserts it for each of its
  constants at build time.

### Held-region analysis (`held.rs`)

A handler runs inside the frame that sent its event, with shared access.
It is sound only if no frame keeps a pointer into memory a shared function
can free and uses it after the send. At `-O0` every C local is an
`alloca`, so a frame *holds* region R across call site C when a local that
received a pointer into R (or a struct copy, `llvm.memcpy`, containing
one) is read after C and C can send events. Regions are `Obj(T)` (an
object of struct type T, matched by type), `Buf(path)` (the buffer whose
pointer is at an embedded field path, matched by path suffix, so one
`lv_array_t` is not every `lv_array_t`) and `Copy(path/*)` (every buffer
under a copied struct). Per function the audit computes, to a fixpoint
over calls, indirect calls and sends (following the event code): the
regions `free_primitives` can release (instantiated with each call's
arguments), the codes each call site can send, and its holds (a callee's
holds of its parameters are charged to it with the caller's region). A
hazard is a hold of R across a code whose handlers would be shared, and a
shared function whose frees contain R. Each hazard is decided in order:

1. a `[guarded.<name>]` entry covers it (`regions`, `*` globbing, and at
   least one of `freers`, `holders` or `via`, a function the free's
   witness chain must name) with the runtime check and its reason: LVGL's
   own flags (`anim_list_changed`, `timer_deleted`, `is_traversing`) or
   the crate's (`lvgl_sys_obj_events_traversing` for H1);
2. every hazardous code is in `blockable_codes`: they stay restricted and
   the freer stays shared;
3. otherwise the freer becomes exclusive, with `why = "frees <R>, held by
   <frame> keeps <local> across <call> (... frees <R> in <primitive> for
   <callers>) (codes ...)"`.

Fresh memory (results of `alloc_primitives` and of functions returning
only such memory) freed before the function publishes it (stores it or
passes it to a callee that keeps it) is not a hazard; `[unpublished]`
lists functions whose frees happen only on paths where the publication
failed, with a reason.

`mise run audit -- --verbose` prints, besides the handlers and class
callbacks that reach a sink, every hazard (marked when guarded) and two
review lists that are never auto-decided: **aliases** (a field that stores
a pointer to a buffer owned by another field, `lv_dropdown_open`'s list
label, and the shared freers of that buffer that do not update it) and
**free without clear** (frees of memory a global names with no later
store to it; the audit fails if such a function is shared and not
crate-owned). It also prints where precision stops, never counted as
safe: unknown holds (pointers with no known origin or type: unresolved
call results, `phi`s, values that go through heap memory), shared freers
of memory of unknown origin. Limits of the model: holds are computed
without the code dispatched in the holding frame and per local (not per
path), stale indices (a table `row` after a send) and pointers two levels
inside a copied struct are not tracked, publication is ordered by
instruction, not by path, and only object events are modelled for
`sendable` (display and input-device events reach their own handlers).

Change `audit.toml` only with a source-backed reason in a comment, and
review the `access.toml` and `events.toml` diffs.

## Pitfalls

- **Shared versus exclusive in `lvgl-rust`.** A view (`&Obj`) borrows
  `&Lvgl`; any call that may free an object, start deleting one, shrink a
  children array or free memory LVGL objects point to must take `&mut Lvgl`
  or an `ObjMut`, never `&self` on a view. Deletions requested from shared
  code go through the registry (`delete_later`, `Owned::drop`) and run in the
  drain.
- **Event handlers.** Rust handlers run inside the LVGL frame that sent the
  event, with shared access. `handler_allowed` (`event.rs`) tests the
  generated `HANDLER_SHARED` mask (`events.toml`): only codes whose send
  sites hold no memory a shared call could free. In callbacks, registering
  on an object LVGL is sending to is refused
  (`lvgl_sys_obj_events_traversing`, the `[guarded.event_list_add_obj]`
  entry of `audit.toml`), and views and handles of objects under a
  deleting ancestor are refused (`in_deletion`). Views of objects whose
  constructors may still run are refused too (`construction.rs`): the
  OBJ_ID hook `lv_obj_assign_id` logs each construction that starts, and
  only code at depth 0 empties the log (`settle`), since LVGL calls
  nothing when the last constructor returns. Never call `settle` inside a
  callback. A crate callback that LVGL can run at depth 0 (the keyboard's
  `forget`) enters a level (`enter_callback`, `enter_crate_callback`)
  before it reaches `Handle::get`, `getter_view`, `ObjMut::new`,
  `created` or the drain, since these settle at depth 0. Application code
  that the crate or LVGL runs during a call enters a level too, so that
  `Lvgl::enter` fails there when raw code holds LVGL at depth 0:
  `enter_callback` for a callback that may be skipped (handlers, timers,
  animations, observers), `enter_unskippable` for one that must run (the
  flush and read functions, the free observer, `lvgl_rust_host_assign_id`,
  wakers woken by a deletion, the drop of a boxed closure or of a driver,
  the destructor of a class state). It writes `depth` without the token,
  so only code that runs on the thread that holds LVGL may use it. The tick
  source (`Lvgl::set_tick_cb`), the allocator functions and a
  `ColorFilter` get no level: LVGL also calls them from its log, its
  profiler, an interrupt handler or a draw thread, where the write would
  race, and the allocator would pay it at each allocation. Their
  documentation forbids calling LVGL or the crate, and the safety contracts
  of `LvglAccess`, `Lvgl::assume` and `LvglAllocator` include the rule, so a
  program that breaks it also breaks an `unsafe` contract. Never add
  application code to a callback without a level, and never remove one. A
  new path that makes a view from an LVGL pointer goes through
  `getter_view`; `constructed_view` only for an object LVGL
  proves complete (the parameter of `CHILD_CREATED`). Views-only mode
  needs the OBJ_ID hooks too (`build.rs` refuses a configuration without
  them): the crate defines them and, without handles, they only log
  (`lv_obj_stringify_id` gives NULL there, and every object has id 0).
  The crate always defines `lv_obj_assign_id`, so the log cannot be
  skipped. With `host-object-ids` the application defines the four other
  hooks and `lvgl_rust_host_assign_id`, which `lv_obj_assign_id` calls
  after it logs the construction. Never make the crate depend on the host
  to log: a host that forgot would bring issue #131 back. Restricted
  handlers (`query.rs`) get a `QueryEvent`: no `Lvgl` access, no views, only the
  code's parameter, read and written in place. Give it only accessors
  whose every value is valid for LVGL (colors, opacities, the answer of
  a query); sizes, radii, pointers and drawing stay raw. Never add a way
  to get a `'static` `Lvgl` or view (a `DepthGuard` or session that can be
  leaked safely): a thread-local would carry it into restricted handlers,
  which is why `LvglAccess` forbids `'static` guards. Change the tiers
  through `audit.toml` and `mise run audit`, never by hand.
- **The system layer.** LVGL keeps pointers to its direct children (the
  cursor of a pointer device, `lv_indev.c:469`, `789-791`; the monitor
  labels, `lv_sysmon.c:107`) and raw code may keep more. Nothing tells
  them from other children, so `structural.rs` (`is_system_child`,
  `is_system_layer`) refuses to delete, own, move or reorder every direct
  child, to clean the layer, to create a direct child in it and to move into
  it (`accepts_children`). LVGL can still add a direct child: the list of a
  dropdown on an overlay inside the layer (`lv_dropdown.c:610`, `783`). Deeper objects stay editable: LVGL points only to
  direct children. It is a rule of the code, not a `classes.toml` entry.
  Keep it in every route that reaches the layer (`Lvgl::layer_sys`,
  `Obj::get_screen`, `DisplayEvent::screen`) by leaving it in the checks,
  never in one getter. The top and bottom layers stay open: LVGL holds no
  pointer to their children, except a message box backdrop, which goes
  with its box. `check_host_delete` (the host queues of `deferred-delete`)
  does not apply it: the host vouches for its objects. The rule costs
  about 80 bytes of code on thumbv6m (see the size gate budgets).
- **Display handlers.** `Display::on`, `on_with` and `on_boxed`
  (`display_event.rs`) take `&mut Lvgl`, since LVGL may be sending to the
  display's list, and a `DisplayEventCode` that has no constructor from an
  `EventCode`. `DisplayEvent` offers no `stop_processing` and no
  `stop_bubbling`: at `DELETE`, a stopped traversal would hide the event
  from the handlers added after it (a boxed closure is dropped by its
  `DELETE`). `screen()` compares the parameter with `disp->screens`
  (`lvgl_sys_display_has_screen`) before it reads it, since raw code can
  send a screen load code with any parameter. A handler gives no access to
  driver data at `DELETE`: drivers that raw code set up free their data in
  handlers that run first. The crate's own driver and buffers stay valid:
  `try_delete` releases them after `lv_display_delete` returns, and
  `deinit` never releases them. A subscription checks the 4-byte identifier
  of its display (`subscription_id` in `DisplayCore`, a load and a store,
  reset in `install` because cells are reused), not a registry slot. LVGL
  9.6 sends the screen load codes to a display only for loads without
  animation. Do not add a crate-side forwarder for animated loads. A boxed
  display handler keeps its descriptor in the display's list until
  `lv_event_remove_all` (`lv_display.c:205-207`), so its block is never
  freed before then: the trampoline uses `defer_free_display_block`, not
  `defer_free`, which frees at once inside `Lvgl::deinit` and would leave
  the next event to the display (sent by a shared call of another `DELETE`
  handler) reading a freed block. In `deinit` the block leaks.
  LVGL sends no created-widget event to a display. `CHILD_CREATED` goes to
  the parent and always bubbles, so the guide
  `documentation/how-to-guides/track-created-widgets.md` puts a handler on
  the screens and layers; a display handler on `SCREEN_LOAD_START` adds it
  to the screens loaded later (a shared call: the screen's list is not the
  one LVGL walks, and `Obj::on` returns `Busy` otherwise). Do not add a
  display-level child event.
- **Custom classes.** `custom_class!` writes no constructor into the
  descriptor (`lvgl_sys_obj_class_init`), so an object
  of a custom class is an object of its base class, and `structural.rs` (`rule_class`)
  applies the rules of the nearest base that is not a custom class. A
  base must implement `CustomBase`: `CustomClass::create` makes only
  `lv_obj_class_create_obj` and `lv_obj_class_init_obj`, which is not
  what `lv_msgbox_create` or `TileView::create` do. The generator
  implements `CustomBase` for each generated widget whose `access.toml`
  entry has `plain_create` (27 with LVGL 9.6): never write the impl by
  hand, and never add a widget to the list without the audit's proof. A
  class over a widget inherits the composite rules of `classes.toml` and
  the theme only for the object itself: children that LVGL adds later
  (tab view pages and buttons, calendar headers) have a custom class as
  parent, and themes compare the exact class (`lv_obj_check_type`), so
  they lose the base-specific styles. The exclusive methods of the
  widget are on `ObjMut<'_, Widget>` (`into_base`). The audit reads
  `lvgl-rust/conf` (`LV_USE_LOG 0`): with logging on, most of these C
  creation functions also log, which `CustomClass::create` skips. The
  descriptor is written at the first creation, under exclusive access,
  custom bases first; until then only its address is used. A class with
  state (`{ state: S }`) stores `S` at the instance size of its base
  aligned for `S` (the offset is in its `ClassDescriptor`; LVGL's
  `instance_size` is 16 bits, so a larger instance is refused at the
  first creation). `create_with` writes the states of the whole chain
  (`StateChain`, base first) between `lv_obj_class_create_obj` and
  `lv_obj_class_init_obj`: nothing runs between the two that could see
  the object. The destructor (`drop_state`, only when `S` needs a drop)
  runs in `lv_obj_destruct`, the only route to `lv_free` of a
  constructed object (`obj_delete_core`), after `DELETE` and the
  children, before the base destructors and the OBJ_ID free hook. One
  case skips it: `lv_obj_construct` sets `obj->class_p` to the base class
  while the base constructors run (`lv_obj_class.c:219-230`), so a raw
  deletion then starts `lv_obj_destruct` at the base and the derived
  states leak (no undefined behavior; the object's memory is freed).
  `create_owned_with` leaves the object and its states in the tree when
  `own` fails after the creation. A custom `lv_malloc_core` (without the
  `allocator` feature) must align blocks to at least a pointer. It
  enters a callback level so that `Lvgl::enter` fails, and gives no
  access. `S` is `Send` (sessions move between threads) and `'static`,
  and aligned to at most 4096 bytes (`MAX_STATE_ALIGN`, `check_state`).
  A state aligned to at most `HEAP_ALIGN` sits at the fixed offset
  `region_start`; a more aligned one (a `u64` on a 32-bit target, a
  `#[repr(align(16))]` type) has a region that starts at a multiple of
  `HEAP_ALIGN` and holds `slack` = `align - HEAP_ALIGN` bytes before the
  state, whose address `state_ptr` computes from the object address at
  each access (`create_with`, `state_of`, `drop_state` all go through it).
  The bound is exact: the address of the object block and the region start
  are multiples of `HEAP_ALIGN`, and alignments are powers of two. LVGL
  never reallocates the block of an object (`lv_obj_class_create_obj`
  allocates it once, `lv_obj_class.c:50-51`; `lv_realloc` serves only
  arrays of children, styles and screens), so the address is stable. The
  slack counts in `instance_size`, and so in the 65,535-byte limit, and the
  descriptor is unchanged (the alignment is a property of the type, not
  stored). Views reach the
  state only while the object is live and not being deleted (invariant
  V), so never before it is written or after it is dropped. Raw code
  must never create objects of a class with state, nor derive a raw
  class from one: the state would be unwritten.
- **Class event callbacks.** `ClassOptions::on_event`, `on_draw` and
  `on_query` make `ready` write `class_event::<C>` as the descriptor's
  `event_cb`;
  without them it stays NULL (no cost: `lv_obj_event_base` skips the
  class). `class_event` calls `lv_obj_event_base(C::class(), e)` first
  and returns on `LV_RESULT_INVALID` (the object was deleted), then runs
  the event function through `event::dispatch` (the shared tier, a
  callback level) for every code but `DELETE`, only when
  `Event::current_target()` gives a view (not under construction, no
  deleting ancestor), then the draw function (`draw::run`) and the
  restricted function in one `query::dispatch`. It reads the functions
  from `C::OPTIONS`, a
  constant, so the descriptor keeps its 72 B. `ClassOptions<C>` is
  generic so that a function of another class does not compile. The
  function runs where a handler of the object runs
  (`lv_obj_event.c:364-370`), which is why the tiers of `events.toml`
  hold for it: never call it from another place, and never give it
  more than a handler gets.
- **Draw functions.** `draw::run` calls the draw function only for the
  six `DRAW_MAIN*` and `DRAW_POST*` codes with a layer
  (`QueryEvent::layer`), and only when `getter_view` of the target
  succeeds (the view is dropped at once): the state is valid whenever the
  callback of the class is reachable, but the drop of the state runs
  inside the deletion, so the deletion check keeps the function away
  from a state being dropped. `DrawEvent::state` gives `&State` in a
  restricted function. That is sound because the only `&mut State` comes
  from `state_mut` on an `ObjMut`, which borrows the `Lvgl` access (no
  LVGL call runs meanwhile), and because a `Send + 'static` state holds
  no view and no `Lvgl`. Never give `DrawEvent` a view, an `Lvgl`, a
  handle resolution or a method that reaches a shared call: the frames of
  the refresh keep layers and tasks across the draw codes
  (`events.toml`). Drawing calls (`lv_draw_*`) stay raw through
  `Layer::as_ptr` until the audit proves them for the draw codes.
- **Deferred deletion queues.** `deferred_delete.rs` touches its queues
  and links only inside `locked` (`critical_section::with`, a loom mutex
  under loom): no atomics there. The drain deletes outside the section;
  a destructor's `forget` re-enters it. Keep every object in a queue live
  (the destructor's `forget` or the drain's pop takes it out first), and
  rerun `mise run loom` and `mise run miri` after a change.
- **Application code in the drain.** The drain runs in Rust frames that
  safe code can leave by a panic (`catch_unwind` around `timer_handler` or
  `enter`): the `Drop` of a boxed timer closure and a posted function.
  Settle the registry first (`Registry::free` or `resource_deleted`), then
  run the application code. `act_resource` does so and drops the closure in
  `drop_boxed_timer`, inside a level (`enter_unskippable`). A guard sets
  `any_req` again if the drop unwinds, so the next drain scans the slots
  that this one did not reach. `run_posted` clears its `running` flag in a
  guard. `enter_raw` builds the `Session` before it drains, so a panic in
  the drain of `Lvgl::enter` clears `entered` (the unwind drops the
  session); `Lvgl::init` runs no application code. A panic inside an LVGL call (a handler, a destructor) crosses
  `extern "C"` and aborts: only code that the drain itself calls needs
  these guards. `tests/heap.rs` and `tests/events.rs` test them. Timers
  are not in the model of `ffi_stub.rs`.
- **Registry atomics.** No read-modify-write anywhere (thumbv6m and
  riscv32imc have no compare-and-swap): code without a token only stores
  `req`, `any_req` and `ticks`. An `InputScope` is a slot of kind `Scope`
  whose pointer is its `'static` cell: its drop is `request_drop`, and
  the drain's `act_scope` calls `input_scope::finish` through the cell's
  pointer (so firmware without scopes does not link it), which restores
  the devices, then frees the slot. `finish` calls `sys::lv_indev_*`
  directly, not through `ffi.rs`: the core tests never create scope
  slots, so Miri does not reach it. `Registry::request_drop` and `drain`
  pair SeqCst fences; keep that pairing if either side changes, and rerun
  `mise run loom`. With `growable-registry` (cfg `lvgl_rust_growable`),
  a chunk is initialized before its pointer is stored with Release, once,
  by the token holder; every lookup loads it with Acquire. Chunks never
  move and are never freed (an `Owned` may store into its slot after
  `deinit`), and every index lookup stays panic-free (indices of no
  published chunk give the FREE sentinel slot).
- **Free observer.** With `free-observer` (cfg
  `lvgl_rust_free_observer`), `Registry::on_free` calls the observer
  inside LVGL's destructor: it gets no `Lvgl` and must never get one.
  Which client may use which object is the host's policy: keep it out of
  the registry (no owner bits in handles), and point hosts to
  `documentation/how-to-guides/host-several-clients.md`.
- **Display buffers.** LVGL checks draw buffer sizes only when they are
  set (and only with `LV_USE_CHECK_ARG`). A display call that changes what
  is rendered into them (resolution, rotation, color format, render mode)
  goes through `Display::change_geometry` (`display.rs`): `Geometry::fits`
  mirrors `lv_refr.c` and `_calculate_draw_buf_size`, and
  `lvgl_sys_display_reshape_buffers` gives every buffer the new shape,
  since direct mode with two buffers copies areas between them with their
  stored shapes. Drivers sit right after their header (`layout::trailing`)
  in a `repr(C)` cell or an `LvBox` block; keep both layouts in step.
  `flush_trampoline` enters a callback level (`enter_unskippable`: any depth,
  never skipped, since LVGL waits for `flushing`) around `Flush::flush`.
  LVGL renders during the flush and holds layers and draw tasks, and raw
  code can run a refresh at depth 0 with no session, so without the level
  safe driver code could start a session there. The deferred completion
  (`FlushDone`) touches only the atomic flag and needs no level.
  `DisplayCell::driver_mut(&self, &mut Lvgl)` rests on that: the driver is
  touched only by `flush_trampoline` (inside an LVGL call, in a callback
  level), `create` and `try_delete` (both `&mut Lvgl`). `try_delete` drops
  the driver (`release_cell`) while `claimed` is still set, since `create`
  could reuse the cell during the drop. The drop therefore runs inside a
  callback level (`enter_unskippable`): no session and no `&mut Lvgl` can
  exist during it, also when raw code deletes the display at depth 0, so
  `Drop for D` cannot reach the driver through `driver_mut`. A guard
  (`layout::Unclaim`) clears `claimed` after the drop and also on unwind:
  a `Drop for D` that panics unwinds through `try_delete` (no `extern "C"`
  frame), where safe code can catch the panic, and a cell that stayed
  claimed would give `driver_mut` a dropped driver. Never clear `claimed`
  with a plain store after the drop. `Indev::delete` does the same for
  readers. A boxed driver or reader is freed on unwind too (`LvBox::free`
  drops the header and frees the block in a guard), so the block does not
  leak. Keep every new access to the driver under `&mut Lvgl`, and never
  give a boxed display an accessor without a stored type identity.
- **The embedded-graphics adapter.** `DrawTargetFlush` and the colors
  (`embedded_graphics.rs`, feature `embedded-graphics`) have no `unsafe` code
  and no buffer: one `fill_contiguous` call for each area. `TargetColor::fill` matches the
  format once and calls `walk::draw` with one decoder type for each format,
  so there is no test of the format for each pixel. `Source::origin` checks
  every product and that the last bit lies in the slice before any read; the
  decoders read with `get` and a fallback, so the walk has no panic path.
  The palette of I1 is skipped, not read: the display path of LVGL never
  fills it (`lv_draw_buf_set_palette` has callers only in the canvas and the
  barcode and QR code widgets), and a set bit is a light pixel
  (`LV_DRAW_SW_I1_LUM_THRESHOLD`). Keep `TargetColor` sealed: the formats
  that a color accepts and the decoders must stay in step. No format with
  alpha is accepted. The position of the area in the buffer
  (`FlushRequest::origin`, private) comes from `buffer_origin`
  (`display.rs`): `(0, 0)` in partial mode, and in direct and full modes the
  area minus the raw offset of the display (`lvgl_sys_display_raw_offset`,
  which reads `disp->offset_x` and `_y`). `lv_display_get_offset_x` and `_y`
  change with the rotation (`lv_display.c:436-474`), but `call_flush_cb` adds
  the raw fields (`lv_refr.c:1453-1456`): never use the getters here. The
  adapter refuses matrix rotation and software rotation together with a
  display offset (`FlushRequest::has_offset`, private) with `Unsupported`:
  `call_flush_cb` adds the raw offset to the area before the flush, and
  `lv_display_rotate_area` rotates that area as it is, so the result means
  nothing on the panel and LVGL defines no other rule. Software rotation
  (`Source::rotation`) changes only the order of the walk, never the buffer:
  `Source::walk` gives the first pixel and two steps (`Step`, a direction and
  a number of bits, since a stride that fits in `usize` may not fit in
  `isize`), with the table of `lv_display_rotate_area`; every sum is checked,
  every step lands inside the area, and the wrapping operations only guard
  against a panic. The
  rectangle sent to the target is `rotated_area()`, and `walk::draw` refuses
  a rectangle whose size is not the one of the walk. The buffer holds the
  rotated screen in direct and full modes
  (`lv_refr.c:912-923`, without matrix rotation), so the origin of the area
  in the buffer is the one of an unrotated display. It never calls
  `fill_solid`.
- **Diagnostic counters.** `counters::count` is the only way to bump
  them, a load and a store like the registry (no read-modify-write), and
  it compiles to nothing without `debug-counters`. Count only what the
  crate does or refuses silently: an error returned to the caller needs no
  counter.
- **New LVGL calls in the core** go through `base/ffi.rs`, with a matching
  model in `base/ffi_stub.rs`, or Miri cannot run the tests.
- **Bindgen output lints.** Generated code lives in the `bindings` module in
  `src/lib.rs`, which carries its own `#[allow(...)]` list. Do not add
  crate-wide allows for bindgen warnings.
- **`c_char` signedness.** `c_char` is `i8` on x86 and `u8` on aarch64 and some
  embedded targets. Code like `x as u8` can look redundant to clippy on one
  host and be required on another; allow `clippy::unnecessary_cast` locally
  with a comment rather than removing the cast.
- **C semantics in `string_impl.rs`.** These functions replace libc for LVGL:
  compare bytes as `unsigned char`, never read past `n`, and treat the NUL
  terminator as part of the string for `strchr`/`strrchr`. Add a test for any
  change.
- **Color depth in `lv_conf.h`.** LVGL 9 configures `LV_COLOR_FORMAT_DEFAULT`;
  `LV_COLOR_DEPTH` is derived from it and deprecated. A config that hard-codes
  either value without `#ifndef` silently conflicts with the `color_depth_*`
  features.
- **Fonts.** The recommended mode builds fonts in a separate crate from the
  exported metadata, so font edits never rebuild LVGL. Legacy `LVGL_FONTS_DIR`
  must keep working, but must stay opt-in: never scan the working directory
  for fonts implicitly.
- **Cross-compilation.** The build script never passes `--target` to clang:
  for non-host targets bindgen derives the clang triple from `TARGET` itself
  (`riscv32imc-unknown-none-elf` becomes `riscv32-unknown-none-elf`, `espidf`
  becomes `elf`, `aarch64-apple-*` becomes `arm64-apple-*`). The C compiler
  comes from `cc`, which honours `CC_<target>`/`CFLAGS_<target>`; give bindgen
  the same headers with `BINDGEN_EXTRA_CLANG_ARGS_<target>` (see the
  `cross-riscv32` task). Targets without a C library (`wasm*-unknown-unknown`)
  get `shims/freestanding/` on every include path, for `inttypes.h`, and
  bindgen (only) gets `-ffreestanding`: with a second clang's built-in
  headers on the path, hosted `<stdint.h>` defines nothing
  (`cross-wasm32` checks it).
  `wasm32-wasip1` uses wasi-sdk (`CC_wasm32_wasip1=wasm32-wasip1-clang`,
  bindgen gets `--sysroot`); WASI has no threads and wasm aborts on panic,
  so tests that spawn threads or catch panics carry
  `cfg_attr(target_os = "wasi", ignore)` or
  `cfg_attr(panic = "abort", ignore)`: keep the ignored part in a test of
  its own so the rest still runs there. The root `[env]` of `mise.toml`
  points `cc` and bindgen at the Debian/Ubuntu riscv32 and arm-none-eabi
  toolchains. CI builds `wasm32-unknown-unknown`,
  `riscv32imc-unknown-none-elf` (the riscv C toolchain is declared in
  `[bootstrap.packages]` of `mise.toml`, installed with
  `mise bootstrap packages apply`) and `wasm32-wasip1` (wasi-sdk and
  wasmtime are tools of the `cross-wasip1` task, no bootstrap packages),
  and runs the wasip1 tests under wasmtime; host builds do
  not prove that a change works on other targets (xtensa included), so say
  what you actually checked.
- **Submodules.** Never edit files under `lvgl/` or `lvgl_theme_shadcn/`. Fix
  problems in `build/`, `shims/` or `conf/`, or bump the pinned commit.
- **Generated files.** `bindings.rs` and `liblvgl.a` live in `target/`; never
  commit build output. The `*.generated.c` font fixtures are small hand-written
  stand-ins for `lv_font_conv` output.

## Documentation

User documentation lives in `documentation/` and follows
[Diátaxis](https://diataxis.fr); `documentation/README.md` is the index.

- `tutorials/`: lessons followed from start to finish
  (`first-application.md`, whose program is
  `lvgl-rust/examples/first_application.rs`: keep the two in step).
- `how-to-guides/`: one goal each, in steps, with pitfalls.
- `explanation/`: why the crate works the way it does.
- `reference/`: every item, input and number, to look up.
  `reference/overhead.md` is generated by `mise run overhead`.

Rules:

- Use full words in file and directory names (`documentation`,
  `how-to-guides`, `configuration`), never shortened forms, and link
  between pages with relative paths. Add new pages to the index and to the
  Documentation table of the root `README.md`.
- Check every API name, signature, size and default against the source
  and the generated `gen.rs`. Quote time and memory figures only from
  `reference/overhead.md`, with a link to it.
- Describe users generically ("an embedded OS", "your application").
- When a user-visible change lands, update: `reference/api-overview.md`
  (public items), `reference/features.md` (Cargo features),
  `reference/build-configuration.md` (environment variables, metadata,
  cfgs, generated files), `reference/errors.md` (`Error` variants or the
  functions returning them), `reference/supported-targets.md` and
  `how-to-guides/build-for-embedded-targets.md` (targets and CI jobs),
  `reference/development-tasks.md` (mise tasks and workflows), the
  explanation page of the mechanism it changes (access, lifetime, events,
  generator), and the how-to guide a user would follow.

## Conventions

- Rust 2024 edition, MSRV 1.85 (`rust-version` in the root `Cargo.toml`).
  Do not use let chains: they need Rust 1.88. The workspace uses resolver 2,
  which keeps the latest dependency releases in `Cargo.lock`. The `[resolver]`
  setting in `.cargo/config.toml` keeps this behaviour after a move to resolver 3.
  Format with `cargo fmt`; match the surrounding style and comment density.
- Commit messages follow `type: summary` (`build:`, `conf:`, `fix:`, `test:`,
  `docs:`, `ci:`, `feat:`), with a body explaining the why for anything
  non-trivial.
- Keep pull requests focused, one concern each. For larger work, prefer a
  stack of small PRs, each targeting the previous branch.
- Do not add AI attribution (no `Co-Authored-By` trailers for assistants and
  no "generated with" lines in commits or pull requests).
- Document user-visible changes (features, environment variables, metadata) in
  `documentation/` (see Documentation) and the READMEs, and keep this file up
  to date when the workflow changes.
