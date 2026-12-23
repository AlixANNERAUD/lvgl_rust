# Configure LVGL for lvgl-rust

This guide configures `lv_conf.h` and the build variables that lvgl-rust
reads. You configure LVGL itself as in C. lvgl-rust adds three OBJ_ID
settings and three optional build variables.

## What you need

- A crate that depends on `lvgl-rust` (see the
  [first application tutorial](../tutorials/first-application.md)).
- A directory of your own for `lv_conf.h`, for example `lvgl-configuration/` at
  the root of your crate.

## Steps

### 1. Start from a working configuration

Copy [`lvgl-rust/conf/lv_conf.h`](../../lvgl-rust/conf/lv_conf.h) into
your directory. It is the `lv_conf_template.h` of LVGL 9.6 with:

- its content enabled (`#if 1`);
- `LV_COLOR_FORMAT_DEFAULT` wrapped in `#ifndef`, so the `color_depth_*`
  features can override it;
- `LV_USE_ASSERT_NULL` and `LV_USE_ASSERT_MALLOC` set to 1;
- the OBJ_ID settings of the next step.

It uses the builtin heap of LVGL (`LV_USE_STDLIB_MALLOC LV_STDLIB_BUILTIN`)
with `LV_MEM_SIZE` of 65536 bytes, and no operating system (`LV_USE_OS
LV_OS_NONE`). Change anything else as you would for a C project.

### 2. Enable the OBJ_ID hooks

lvgl-rust uses the OBJ_ID hooks of LVGL for two purposes. It finds objects
(handles) with them. It also uses them to find the objects that LVGL has
not finished constructing (in every mode, views-only mode too). lvgl-rust
defines the hooks. Your `lv_conf.h` must contain:

```c
#define LV_USE_OBJ_ID 1
#define LV_OBJ_ID_AUTO_ASSIGN 1
#define LV_USE_OBJ_ID_BUILTIN 0
```

Then lvgl-rust defines `lv_obj_assign_id`, `lv_obj_free_id`,
`lv_obj_set_id`, `lv_obj_id_compare` and `lv_obj_stringify_id`. Neither
LVGL nor your application may define them. Each LVGL object grows by 4
bytes on 32-bit targets (the `id` field).

If one of the three values differs, the build of lvgl-rust stops with a
`compile_error!`. The message is:

```text
lvgl-rust needs LVGL's OBJ_ID hooks (views-only mode too: they tell it which objects are under construction). Add to lv_conf.h:

    #define LV_USE_OBJ_ID 1
    #define LV_OBJ_ID_AUTO_ASSIGN 1
    #define LV_USE_OBJ_ID_BUILTIN 0

lvgl-rust then defines lv_obj_assign_id, lv_obj_free_id, lv_obj_set_id, lv_obj_id_compare and lv_obj_stringify_id. To define them in the application instead (views-only mode with its own object ids), enable the `host-object-ids` feature too. The hooks cost 4 bytes per object (lv_obj_t::id).
```

Views-only mode needs the hooks too. The build refuses a configuration with
`LV_USE_OBJ_ID 0`, with the hooks of LVGL (`LV_USE_OBJ_ID_BUILTIN 1`) or
without `LV_OBJ_ID_AUTO_ASSIGN 1`.

The ids of LVGL are lost. With `LV_USE_OBJ_ID_BUILTIN 1`, LVGL numbered
the objects of each class (`button3`), and `lv_obj_dump_tree` printed
those ids. The hooks of lvgl-rust never assign an id in views-only mode.
Therefore every object has id 0, `lv_obj_dump_tree` prints `obj0`, and
`lv_obj_find_by_id` finds nothing that LVGL numbered. If your application
needs ids, enable the `host-object-ids` feature and assign the ids
yourself (see [Host-owned object identity](host-owned-object-identity.md)).

The build reads these values from the generated bindings. Therefore they
are the values that LVGL was compiled with, `LVGL_CFLAGS` included.

### 3. Point the build at the directory

Set `DEP_LV_CONFIG_PATH` to the directory that contains `lv_conf.h`. The
simplest place to set it is `.cargo/config.toml` in your crate or
workspace:

```toml
[env]
DEP_LV_CONFIG_PATH = { value = "lvgl-configuration", relative = true }
```

The variable is required. An empty value counts as unset. The build of
`lvgl-rust-sys` fails without the variable. The build reruns when the
variable or any file of the directory changes.

### 4. Choose the color depth

Either set `LV_COLOR_FORMAT_DEFAULT` in `lv_conf.h`, or enable one feature
of lvgl-rust:

```toml
[dependencies]
lvgl-rust = { version = "0.5", features = ["color_depth_16"] }
```

| Feature | `LV_COLOR_FORMAT_DEFAULT` | `LV_COLOR_DEPTH` |
| --- | --- | --- |
| `color_depth_1` | `LV_COLOR_FORMAT_I1` | 1 |
| `color_depth_8` | `LV_COLOR_FORMAT_L8` | 8 |
| `color_depth_16` | `LV_COLOR_FORMAT_RGB565` | 16 |
| `color_depth_24` | `LV_COLOR_FORMAT_RGB888` | 24 |
| `color_depth_32` | `LV_COLOR_FORMAT_XRGB8888` | 32 |

The feature defines both values for the C library, bindgen and the
metadata exported to other build scripts. Keep `LV_COLOR_FORMAT_DEFAULT`
inside `#ifndef LV_COLOR_FORMAT_DEFAULT`, and do not define
`LV_COLOR_DEPTH` yourself. If you break one of these rules, the feature
and the file disagree.
If you enable several features (with `--all-features`, for example), the
smallest depth wins and the build prints a warning.

### 5. Size the registry and the queues (optional)

lvgl-rust reads three variables at build time. Set them in the same
`[env]` table:

```toml
[env]
DEP_LV_CONFIG_PATH = { value = "lvgl-configuration", relative = true }
LVGL_RUST_HANDLE_SLOTS = "16"
LVGL_RUST_POST_SLOTS = "8"
LVGL_RUST_MAX_CALLBACK_DEPTH = "16"
```

| Variable | Default | Accepted values | Effect |
| --- | --- | --- | --- |
| `LVGL_RUST_HANDLE_SLOTS` | 32 | 0 to 32768, rounded up to a power of two | Registry slots: how many objects, timers and groups can have a handle at once. 0 selects views-only mode. |
| `LVGL_RUST_POST_SLOTS` | 4 | 0 to 255 | Entries of the `Lvgl::post` queue. `post` returns `Error::Busy` when it is full. |
| `LVGL_RUST_MAX_CALLBACK_DEPTH` | 16 | 1 to 254 | Nested callbacks (an event handler that triggers another event, ...). A callback past the limit is skipped. |

A value out of range stops the build with a `compile_error!` that names
the variable and its range. The build reruns when one of the variables
changes.

Each registry slot costs 8 bytes of `.bss` on 32-bit targets. Each `post`
entry costs 8 bytes. [Reduce the footprint](reduce-the-footprint.md)
and the [overhead reference](../reference/overhead.md) give the totals.

If the application has a global allocator and cannot bound its handles,
enable the `growable-registry` feature of lvgl-rust. In that case, do not
use a large `LVGL_RUST_HANDLE_SLOTS`. The registry starts with
`LVGL_RUST_HANDLE_SLOTS` static slots. When all slots are in use, it
allocates chunks that double its size, up to 65,535 slots. The chunks are
never freed ([features reference](../reference/features.md)).

```toml
[dependencies]
lvgl-rust = { version = "0.5", features = ["growable-registry"] }
```

### 6. Build without handles (optional)

With the `views-only` feature of `lvgl-rust`, or with
`LVGL_RUST_HANDLE_SLOTS=0`, lvgl-rust keeps only sessions, views and
`ObjMut`. It has no `Handle`, `Owned`, `WidgetExt`, `delete_later`,
`clean_later`, `load_screen_later`, timers, groups, components,
`on_removable` or `OwnedQueue`. `Lvgl::create_screen` then returns an
`ObjMut` instead of an `Owned<Obj>`.

The `views-only` feature is not additive. If one dependent crate enables it,
the whole build has no handles.

This mode needs the same three OBJ_ID lines as handles (step 2). The
crate logs the objects under construction in its `lv_obj_assign_id`, so
that event handlers never get a view of an object whose constructors still
run. It defines the five hooks and never reads the `id` field. If your
application owns that field, enable the `host-object-ids` feature and
define `lvgl_rust_host_assign_id` and the four other hooks yourself. The
crate keeps `lv_obj_assign_id`, which calls your function after it logs
the construction (see
[Host-owned object identity](host-owned-object-identity.md)).

The vendored
[`lvgl-rust-sys/conf/lv_conf.h`](../../lvgl-rust-sys/conf/lv_conf.h)
turns OBJ_ID off (`LV_USE_OBJ_ID 0`). The build refuses it in this mode
too. Use [`lvgl-rust/conf/lv_conf.h`](../../lvgl-rust/conf/lv_conf.h).

Build scripts of crates that depend on lvgl-rust read the slot count as
`DEP_LVGL_RUST_HANDLE_SLOTS` (0 in views-only mode).

### 7. Add definitions without editing the file (optional)

`LVGL_CFLAGS` adds comma-separated `NAME` or `NAME=VALUE` definitions to
the C compiler and to bindgen. Use it, for example, to turn a widget off
for one build:

```sh
LVGL_CFLAGS="LV_USE_CHART=0,LV_USE_CALENDAR=0" cargo build
```

## Pitfalls

- **Disabled widgets have no wrappers.** lvgl-rust generates its wrappers
  from the bindings of your configuration. With `LV_USE_CHART 0`, there is
  no `widgets::Chart`. Code that uses a widget fails to compile until you
  enable it in `lv_conf.h`.
- **The `use-vendored-config` feature of `lvgl-rust-sys` does not help.**
  Its vendored configuration turns OBJ_ID off, so lvgl-rust refuses it in
  every mode.
- **The `allocator` feature needs `LV_USE_STDLIB_MALLOC LV_STDLIB_CUSTOM`.**
  The build stops with a `compile_error!` otherwise. See
  [Use the heap](use-the-heap.md).
- **lvgl-rust needs the C library.** It enables the `build-lvgl` feature
  of `lvgl-rust-sys`. A build where LVGL is not compiled stops with
  "lvgl-rust needs the C library".
- **One copy only.** lvgl-rust defines the OBJ_ID hook symbols, so its
  manifest declares `links = "lvgl_rust"`. Two versions of the crate in one
  dependency graph fail to resolve.

## See also

- [Build configuration reference](../reference/build-configuration.md)
- [Features reference](../reference/features.md)
- [Reduce the footprint](reduce-the-footprint.md)
