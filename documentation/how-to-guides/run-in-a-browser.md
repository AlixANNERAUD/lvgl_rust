# Run lvgl-rust in a browser

Goal: compile an lvgl-rust program to WebAssembly and show its display in a
web page. The repository contains a working module, the smart-home panel of
the README: `assets/web-demonstration/`. This guide explains how it works so
that you can do the same with your own interface.

The module targets `wasm32-unknown-unknown`: the browser provides no C
library and no operating system. [Build for embedded targets](build-for-embedded-targets.md)
describes the toolchain for this target.

## Build and run the demonstration

```sh
mise run web-demonstration
python3 -m http.server --directory target/web-demonstration/site
```

Open `http://localhost:8000`. The task builds the module in release mode
and copies it, with `assets/web-demonstration/index.html`, to
`target/web-demonstration/site`. You need clang with the WebAssembly backend
and `libclang`, as for the other `wasm32` tasks.

## How the module is built

1. **A `cdylib` crate.** `crate-type = ["cdylib"]` makes Cargo produce a
   `.wasm` file. The crate depends on `lvgl-rust` and nothing else. It does
   not need `wasm-bindgen`.
2. **A display driver that copies pixels.** The `Flush` driver copies each
   rendered area into a buffer in the memory of the module and converts the
   pixels to the RGBA order that a canvas wants. LVGL renders with a
   buffer of 40 rows (`RenderMode::Partial`). Only the copy of the whole
   screen has the size of the screen.
3. **An input driver that reads shared state.** The page reports the
   pointer position and button state. The `Read` driver returns them when
   LVGL polls it. LVGL polls once for each timer period, so a tap shorter
   than a period must stay pressed until the next poll. The module latches
   each press for that reason.
4. **Exported functions.** The module has no `main`. It exports
   `extern "C"` functions with `#[unsafe(no_mangle)]`:

   | Export | Purpose |
   | --- | --- |
   | `demonstration_start` | Initializes LVGL, creates the display and the pointer, and builds the panel |
   | `demonstration_frame(elapsed_ms)` | Calls `tick_inc` and `timer_handler`. Returns 1 if LVGL drew |
   | `demonstration_pointer(x, y, down)` | Reports the pointer |
   | `demonstration_pixels()` | Returns the address of the pixels in the module memory |
   | `demonstration_width()`, `demonstration_height()` | Return the size of the display |

   The module also exports functions that its dependencies define with
   `no_mangle`: the hooks of `lvgl-rust` (`lv_obj_assign_id`,
   `lv_obj_free_id`, `lv_obj_set_id`, `lv_obj_id_compare` and
   `lv_obj_stringify_id`) and the C string functions of `lvgl-rust-sys`
   (`strlen`, `strcmp` and others). LVGL calls them inside the module. The
   page does not use them.

   The lock that `LvglAccess` requires is a `Mutex`. The page calls one
   export at a time, on one thread, so the lock is never contended.

## How the page uses it

`assets/web-demonstration/index.html` loads the module with
`WebAssembly.instantiate` and then:

- calls `demonstration_start` once;
- calls `demonstration_frame` from `requestAnimationFrame` with the time
  since the last call, limited to 100 ms so that a hidden tab does not make
  LVGL jump;
- when `demonstration_frame` returns 1, makes an `ImageData` from the module
  memory at `demonstration_pixels()` and draws it on the canvas. The page
  makes a new view each time, because the memory can grow and detach the
  old view;
- forwards pointer events of the canvas to `demonstration_pointer`, with
  coordinates scaled to the size of the display;
- stops the loop and shows the message in the status line if a call into
  the module throws an error, for example when the module traps after a
  panic.

The module imports nothing from the page. If a build adds a function import,
the page gives it a stub that throws an error when the module calls it, and
the page shows that error as for any other failure of a call. The page
refuses to start only for an import that is not a function, such as a
memory or a table.

## Publish the page with GitHub Pages

`.github/workflows/pages.yml` builds the demonstration on every pull request
that touches it. On a push to `main`, it also publishes the page, if the
repository owner has done these steps:

1. Open the repository settings, then Pages, and set the source to
   "GitHub Actions".
2. Create the repository variable `PAGES_ENABLED` with the value `true`
   (settings, then Secrets and variables, then Actions, then Variables).

Without the variable, the deploy job is skipped, and a push to `main` does
not fail. The page is then at `https://<owner>.github.io/lvgl_rust/`.

If you turn publishing on after the last push to `main`, the page does not
exist yet. Run the workflow by hand once:

1. Open the Actions tab of the repository and select the workflow "Pages".
2. Choose "Run workflow" (the `workflow_dispatch` trigger) with the branch
   `main`. The command `gh workflow run Pages --ref main` does the same.

## Limits

- The demonstration draws on a canvas. It does not use the GPU.
- The module has no persistent storage and no network access.
- Mouse and touch work through pointer events. A keyboard or an encoder
  needs its own `Read` driver and its own page code.
