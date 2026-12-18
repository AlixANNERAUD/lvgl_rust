# Reduce the footprint

This guide reduces the flash and RAM that lvgl-rust and LVGL use.
lvgl-rust itself is small. Most of a firmware is LVGL, so the
configuration of LVGL matters most. All numbers come from the generated
[overhead reference](../reference/overhead.md) (size profile, no LTO, LVGL
9.6 with the vendored `lvgl-rust/conf/lv_conf.h`). To measure your own
changes, run `mise run overhead` again.

## What you need

- A firmware that builds for your target
  ([Build for embedded targets](build-for-embedded-targets.md)).
- A way to read sizes: `size` and `nm` from your toolchain
  (`arm-none-eabi-size`, `riscv64-unknown-elf-nm`, ...).

## Where the bytes are

The size-gate firmware initialises LVGL, creates, owns, cleans and deletes
objects, and runs the timer handler. Its sizes are:

| Target | Configuration | Crate code, B | Crate .bss, B | Firmware text, B | Firmware bss, B | Crate share of text |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `thumbv6m-none-eabi` | 16 handle slots | 5182 | 228 | 245408 | 66304 | 2.1 % |
| `thumbv6m-none-eabi` | views only | 3070 | 84 | 242744 | 66160 | 1.3 % |
| `riscv32imc-unknown-none-elf` | 16 handle slots | 6478 | 228 | 269972 | 66304 | 2.4 % |
| `riscv32imc-unknown-none-elf` | views only | 3756 | 84 | 266768 | 66160 | 1.4 % |

The crate has no `.data`. Almost all of the `.bss` of the firmware is the
builtin heap of LVGL (`LV_MEM_SIZE`, 65536 bytes in that configuration).
Almost all of the text of the firmware is LVGL.

Each class that `custom_class!` defines adds one 72 B class descriptor to
`.bss` on 32-bit targets, in every mode, with or without handles. The
firmware above defines no class, so the table does not include it. The
head of the custom class list (4 B) is included in the `Crate .bss, B`
column in every mode. See [Fixed and per-item costs](../reference/overhead.md#fixed-and-per-item-costs).

## Steps

### 1. Shrink LVGL first

In `lv_conf.h`:

- **`LV_MEM_SIZE`.** With the builtin allocator, this static array is the
  largest item of `.bss`. Choose its size from `lv_mem_monitor` on your
  real interface. Alternatively, use your own allocator (`LV_STDLIB_CUSTOM`
  with the `allocator` feature, see [Use the heap](use-the-heap.md)).
- **Widgets.** Set `LV_USE_<WIDGET> 0` for every widget that you do not
  use. lvgl-rust generates wrappers only for the widgets present in the
  bindings. A disabled widget therefore costs nothing on either side.
- **Fonts.** Each `LV_FONT_MONTSERRAT_<size> 1` adds its glyph tables to
  flash. Keep the sizes that you draw with. Alternatively, build subset
  fonts in their own crate ([Use external fonts](use-external-fonts.md)).
- **Features.** Logging (`LV_USE_LOG`), asserts, the performance and memory
  monitors, file systems, image decoders, layouts and draw formats that you
  do not need (`LV_DRAW_SW_SUPPORT_*`) all cost flash.
- **Color depth.** A smaller `LV_COLOR_FORMAT_DEFAULT` (or
  `color_depth_16` instead of `color_depth_32`) halves the draw buffers.

### 2. Size the draw buffers

`DrawBuf`s are `static`s in `.bss`. In partial mode, a buffer needs at
least one row. A tenth of the screen is a common trade-off. One buffer
instead of two halves the memory and serialises rendering and flushing.
See [Write a display driver](write-a-display-driver.md).

### 3. Size the handle registry

The registry is a static array: 8 bytes per slot plus a 24-byte header on
32-bit targets. In views-only mode it has no slots and an 8-byte header.

| `LVGL_RUST_HANDLE_SLOTS` | Registry `.bss` |
| --- | ---: |
| 32 (default) | 280 B |
| 16 | 152 B |
| 0 (views only) | 8 B |

Each object or timer that has a handle (`handle()`, `own()`,
`create_owned`, `delete_later` until the drain, `on_removable`,
`subscribe_owned`) takes a slot. Each group takes a slot too. `handle()`
returns `Error::RegistryFull` when no slot is left. Set the smallest power
of two that your interface needs, in `.cargo/config.toml`:

```toml
[env]
LVGL_RUST_HANDLE_SLOTS = "16"
```

If you cannot bound the number of handles at build time, enable the
`growable-registry` feature. In that case, do not size for the worst
case. The static
slots stay. When they run out, chunks from the global allocator double the
capacity, up to 65,535 slots. The feature needs a `#[global_allocator]`. It
adds 4 B for each possible chunk and an 8-byte slot to the static. That is
52 B with 32 slots and 56 B with 16, on 32-bit targets. It also adds code
(620 B on `thumbv6m-none-eabi`, 1230 B on `riscv32imc-unknown-none-elf` in
the firmware of the size gate with 16 slots). The feature never frees a
chunk, so the peak number of slots stays allocated. Keep the feature off on
targets without an allocator, or when you know a fixed bound. Then
`Error::RegistryFull` reports that the bound was reached.

### 4. Drop handles altogether (views-only mode)

The `views-only` feature of `lvgl-rust`, or `LVGL_RUST_HANDLE_SLOTS=0`,
keeps sessions, views and `ObjMut`. It removes
handles, ownership, deferred deletion, timers and groups. On the measured
firmware, it removes about two fifths of the code of the crate. The code
goes from 5182 B to 3070 B on `thumbv6m` and from 6478 B to 3756 B on
`riscv32imc`. The registry then takes 8 B. This mode still needs the OBJ_ID
hooks (4 bytes in every LVGL object). It logs the objects under
construction (36 B of `.bss`) and keeps the head of the custom class list
(4 B of `.bss`). For the configuration that this mode needs, see step 6 of
[Configure LVGL](configure-lvgl.md).

### 5. Size the `post` queue

`LVGL_RUST_POST_SLOTS` (default 4) costs 8 bytes for each entry plus 4
bytes (36 B by default). Set it to 0 if no callback posts work. `post`
then always returns `Error::Busy`.

### 6. Leave optional features off

`async`, `heap`, `allocator`, `fmt`, `defmt` and `debug-counters` cost
nothing when they are off. When you enable them:

| Feature | Cost |
| --- | --- |
| `debug-counters` | 8 B of `.bss`; the measured firmware stays within the same code budgets (on `thumbv6m`, 3098 B instead of 3070 B in views-only mode) |
| `defmt` | not measured alone; with `debug-counters` too, the 16-slot `thumbv6m` firmware has 5250 B of crate code instead of 5182 B |
| `heap` | 4 B of `.bss`, plus heap blocks for what you put there |
| `fmt` | links `core::fmt` for `set_text_fmt` and `Display for Error`; `set_text_i32` and `set_text_u32` avoid it |

### 7. Build with the size profile and LTO

The measurements above use `opt-level = "s"` without LTO, so that the
symbols of the crate stay separate. In your own firmware, enable LTO as
well. LTO drops code that nothing calls.

```toml
[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
```

## Pitfalls

- **Per-object cost of the OBJ_ID field.** Every LVGL object carries the
  4-byte OBJ_ID field in every mode (views-only mode too), whether or not
  it has a handle.
- **Too few slots fail at run time, not at build time.** Check the
  `Result` of `handle()`, `own()` and `delete_later()` (with
  `growable-registry`, for `Error::OutOfMemory` too).
- **Views-only mode removes API.** Code that uses `Handle`, `Owned` or
  timers stops compiling. Choose the mode before you write the interface.
- **Firmware numbers are one configuration.** Rerun `mise run overhead`
  (or measure your own image with `size`) after you change `lv_conf.h`.

## See also

- [Overhead explanation](../explanation/overhead.md)
- [Overhead reference](../reference/overhead.md)
- [Build configuration reference](../reference/build-configuration.md)
