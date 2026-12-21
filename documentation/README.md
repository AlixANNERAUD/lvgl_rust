# lvgl-rust documentation

This is the user documentation of `lvgl-rust`, the safe `no_std` bindings
for LVGL 9, and of `lvgl-rust-sys`, the raw bindings that `lvgl-rust` builds
on. The pages follow the [Diátaxis](https://diataxis.fr) structure:

- **Tutorials** teach by doing. Follow one from start to finish.
- **How-to guides** give the steps to reach one goal. They are for readers
  who know what they want.
- **Explanation** says why the crate works the way it does.
- **Reference** describes each item, input and number. Use it to look up
  facts.

The API documentation of each item is on
[docs.rs](https://docs.rs/lvgl-rust). The architecture and the rules for
changes are in [`AGENTS.md`](../AGENTS.md).

## Tutorials

| Page | What you build |
| --- | --- |
| [Your first application](tutorials/first-application.md) | A button and a label on a 320 × 240 screen, driven from a host program that counts clicks and checks what LVGL drew |

## How-to guides

| Page | Goal |
| --- | --- |
| [Configure LVGL](how-to-guides/configure-lvgl.md) | Write the `lv_conf.h` and set the build variables lvgl-rust reads |
| [Share LVGL between threads](how-to-guides/share-lvgl-between-threads.md) | Implement `LvglAccess` for the guard of your lock: hosted, bare metal or RTOS |
| [Write a display driver](how-to-guides/write-a-display-driver.md) | Send rendered pixels to a screen with a `Flush` driver and `static` draw buffers |
| [Draw on an embedded-graphics display](how-to-guides/draw-on-embedded-graphics-displays.md) | Show LVGL on a panel crate such as `mipidsi`, `st7735-lcd` or `ssd1306` with the `DrawTargetFlush` adapter, and look at it in a simulator |
| [Write an input driver](how-to-guides/write-an-input-driver.md) | Connect a touch panel, mouse, keypad, encoder or buttons with a `Read` driver |
| [Move input to a modal group](how-to-guides/move-input-to-a-modal-group.md) | Lend keypads and encoders to a dialog's group and give their previous groups back with an `InputScope` |
| [Handle events](how-to-guides/handle-events.md) | Register Rust handlers and hand exclusive work to the next drain |
| [Use the heap](how-to-guides/use-the-heap.md) | Enable features `heap` and `allocator` for boxed closures, owned images and a Rust allocator |
| [Receive events asynchronously](how-to-guides/receive-events-asynchronously.md) | Record events into a queue and read them from an async task with `next_event` |
| [Build for embedded targets](how-to-guides/build-for-embedded-targets.md) | Cross-compile LVGL and lvgl-rust for microcontrollers and WebAssembly |
| [Reduce the footprint](how-to-guides/reduce-the-footprint.md) | Trim what lvgl-rust and LVGL take in flash and RAM |
| [Migrate from raw bindings](how-to-guides/migrate-from-raw-bindings.md) | Move an application from `lvgl-rust-sys` to lvgl-rust one module at a time |
| [Use external fonts](how-to-guides/use-external-fonts.md) | Compile `lv_font_conv` fonts in a crate of their own and use them from lvgl-rust |
| [Host several clients](how-to-guides/host-several-clients.md) | Share LVGL between clients that must reach only their own objects, with a handle table per client |
| [Define a custom class](how-to-guides/define-a-custom-class.md) | Give a widget its own LVGL class, view type and typed handles with `custom_class!`, and make it the root of a component |
| [Delete host objects later](how-to-guides/delete-host-objects-later.md) | Queue objects of your own classes for deletion from an owner's `Drop`, on any thread, without the registry |
| [Host-owned object identity](how-to-guides/host-owned-object-identity.md) | Name some objects with a host-issued identifier and no registry, for the smallest boards |
| [Run lvgl-rust in a browser](how-to-guides/run-in-a-browser.md) | Compile a program to WebAssembly, draw its display on a canvas and forward the pointer, as the demonstration page does |
| [Track the widgets created on a display](how-to-guides/track-created-widgets.md) | Report the widgets that other components create on a display, with `CHILD_CREATED` handlers on its screens and layers and a display handler for the screens loaded later |

## Explanation

| Page | Question it answers |
| --- | --- |
| [Access model](explanation/access-model.md) | Why views, `ObjMut` and sessions, and how the audit decides shared or exclusive access |
| [Object lifetime](explanation/object-lifetime.md) | How handles, `Owned` objects, the registry and the structural checks follow objects LVGL deletes |
| [Event handlers](explanation/event-handlers.md) | What a handler may do inside LVGL's frame, and why some event codes have no handlers |
| [Generated bindings](explanation/generated-bindings.md) | How `lvgl-rust-gen` turns the bindings and the reviewed tables into the safe API |
| [Overhead](explanation/overhead.md) | Where each time and memory cost comes from, and what the measurements leave out |
| [Choosing lvgl-rust or an alternative](explanation/alternatives.md) | How lvgl-rust differs from the `lvgl` crate, `oxivgl`, `rlvgl`, Slint and embedded-graphics, with sources and dates, and when to pick another crate |

## Reference

| Page | Contents |
| --- | --- |
| [API overview](reference/api-overview.md) | The public API by area, with the access each item needs and its cost |
| [Cargo features](reference/features.md) | Every feature of the three crates and what it costs |
| [Build configuration](reference/build-configuration.md) | Environment variables, exported metadata, generated files and cfgs |
| [Errors](reference/errors.md) | Every `Error` variant and the functions that return it |
| [Supported targets](reference/supported-targets.md) | What each target needs and what CI checks for it |
| [Overhead measurements](reference/overhead.md) | Timings and firmware sizes, generated by `mise run overhead` |
| [Development tasks](reference/development-tasks.md) | The mise tasks and the CI jobs that mirror them |
| [Versioning](reference/versioning.md) | How the crates are versioned, and which LVGL each release vendors |
