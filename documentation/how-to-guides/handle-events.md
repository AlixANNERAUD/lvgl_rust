# Handle events

This guide shows how to register Rust handlers for LVGL events. It also
shows what a handler may do, and how a handler hands exclusive work
(creating or deleting objects) to the next drain.

## What you need

- A view of the object (`&Obj`, `&Button`, ...), from a creation, a handle
  (`handle.get(&lv)?`) or an `ObjMut` (`obj.view()`).
- The event codes: `lvgl_rust::enums::EventCode` (`CLICKED`,
  `VALUE_CHANGED`, `PRESSED`, `KEY`, `DELETE`, ...).

## Steps

### 1. Pick a registration method

All of these methods take `&self` on a view. They store nothing on the
heap, unless the name says `boxed`:

| Method | Handler | State |
| --- | --- | --- |
| `obj.on(code, \|e\| ...)` | closure without captures | none |
| `obj.on_fn(code, f)` | `fn(&Event<'_>)` | none |
| `obj.on_with(code, data, \|e, data\| ...)` | closure without captures | `data`: a `UserData` value of at most 4 bytes (`u8` to `u32`, `i8` to `i32`, `f32`, `bool`, `char`, `()`, `Handle<W>`, `Option<Handle<W>>`), stored in LVGL's event descriptor |
| `obj.on_static(code, &HANDLER)` | `Handler { ctx, f }` in a `static` | `ctx: C` where `C: Sync` |
| `obj.on_removable(code, data, \|e, data\| ...)` | as `on_with` | returns an `EventSub` |
| `obj.on_boxed(code, move \|e\| ...)` | any `Fn` closure (feature `heap`) | captures on LVGL's heap |

```rust
use lvgl_rust::{Event, WidgetExt, enums::EventCode, widgets::{Button, Label}};

// Each view borrows `parent`: take the label's handle before creating
// the button, whose view stays in use below.
let count = Label::create(&mut parent)?.handle()?;
let button = Button::create(&mut parent)?;

// Pass a handle as the handler's data: 4 bytes, no allocation.
button.on_with(EventCode::CLICKED, count, |e: &Event<'_>, count| {
    // `Error::Dead` if the label was deleted: dropped, like every error.
    count.get(e.lv())?.set_text_str("clicked")
})?;
```

A handler returns `()` or `Result<(), Error>`. The crate drops errors,
because LVGL cannot report them. `EventCode::ALL` registers for every code
that a handler may receive. Each of these handlers costs one event
descriptor of LVGL, as a raw callback does. The
[overhead reference](../reference/overhead.md) measures the extra time for
each event at a few nanoseconds.

The `Event` gives `lv()` (shared access), `code()`, `target()` and
`current_target()` (views, `None` while the object is being deleted),
`target_is(handle)`, `param_obj()` for `CHILD_CHANGED` and
`CHILD_CREATED`, `key()` for `KEY`, `point()` for pointer events,
`stop_bubbling()` and `stop_processing()`.

### 2. Do shared work directly in the handler

A handler runs inside the LVGL call that sent the event, with shared
access. `e.lv()` gives `&Lvgl`. A handler can do everything that a view
can do: getters, view setters (`set_text_str`, `set_ext_click_area`, ...),
resolving handles with `get`, starting timers with `e.lv().timer(...)`.

Work that needs `&mut Lvgl` or an `ObjMut` does not compile in a handler.
Examples are creating, deleting, moving or cleaning objects, geometry
setters such as `set_size`, and setting subjects. Defer this work with one
of the next steps.

### 3. Delete objects or load screens from a handler

```rust
use lvgl_rust::{ScreenAnim, enums::EventCode};

// A close button deleting its window (`window: Handle<Obj>`).
close.on_with(EventCode::CLICKED, window, |e, window| {
    window.get(e.lv())?.delete_later()
})?;

// Switch screens at the next drain (`settings: Handle<Obj>`).
open.on_with(EventCode::CLICKED, settings, |e, settings| {
    e.lv().load_screen_later(settings, ScreenAnim::NONE)
})?;
```

- `delete_later` and `clean_later` record the request. The next drain (the
  next `Lvgl::enter`, or the end of `timer_handler`) executes it. Until
  then, they take a registry slot if the object has none. A request that
  the structural checks refuse for good (a part of a widget, a display
  layer) fails at once with `Error::Internal`.
- `load_screen_later(screen, anim)` replaces any pending load. The drain
  skips a screen that was deleted meanwhile.

### 4. Post exclusive work to the next drain

`e.lv().post(f, data)` runs `f(&mut Lvgl, data)` at the next drain, with
exclusive access. `f` is a function item or a closure without captures.
`data` is a `UserData` value:

```rust
use lvgl_rust::{Lvgl, Obj, enums::EventCode};

fn open_window(lv: &mut Lvgl, number: u32) {
    if let Some(mut screen) = lv.screen_active_mut() {
        if let Ok(window) = Obj::create(&mut screen) {
            let _ = number; // build the window
            let _ = window;
        }
    }
}

launcher.on(EventCode::CLICKED, |e| {
    let _ = e.lv().post(open_window, 1u32);
})?;
```

`post` fails with `Error::Busy` when the queue is full
(`LVGL_RUST_POST_SLOTS`, default 4 entries of 8 bytes each on 32-bit
targets). Work that is posted while posted functions run waits for the
following drain.

### 5. Remove a handler later

```rust
let sub = slider.on_removable(EventCode::VALUE_CHANGED, (), |e, ()| {
    // ...
})?;
// Later, with exclusive access:
sub.remove(&mut lv);
```

`on_removable` takes a registry slot for the object. `remove` does
nothing if the object was deleted (its handlers were removed with it).

### 6. Send events

| Call | Codes | Access |
| --- | --- | --- |
| `obj.send_event(code)` | `SafeEventCode` (`READY`, `CANCEL`, `CHECKED`, `SCROLL`, ...): no handler LVGL installs deletes or frees anything for them | shared, `&self` |
| `obj_mut.send_event(code)` | `SendableEventCode`: `SafeEventCode`'s codes plus those whose handlers may delete objects (`CLICKED`, `VALUE_CHANGED`, `DEFOCUSED`, `SIZE_CHANGED`, ...) | consumes the `ObjMut`, returns it if the object survived, `Error::Dead` otherwise |

```rust
use lvgl_rust::enums::{SafeEventCode, SendableEventCode};

// Shared access is enough:
label.send_event(SafeEventCode::READY)?;

// CLICKED may delete objects (a message box's close button):
let button = handle.get_mut(&mut lv)?;
let button = button.send_event(SendableEventCode::CLICKED)?;
```

Both calls send a NULL parameter. Therefore codes whose handlers read a
parameter (`PRESSED`, `KEY`, ...) are in neither type and stay raw
(`lv_obj_send_event` through `lvgl_rust::sys`). Neither type holds
`DELETE`, because the handlers of `DELETE` free the state of each
object on the assumption that the object goes away. Neither type has a public
constructor. The access audit decides which codes they hold.

### 7. Answer query and draw codes with restricted handlers

LVGL sends some codes in the middle of layout or rendering
(`GET_SELF_SIZE`, `HIT_TEST`, `COVER_CHECK`, `REFR_EXT_DRAW_SIZE`,
`DRAW_MAIN`, `DRAW_POST` and their `_BEGIN` and `_END` variants,
`DRAW_TASK_ADDED`). `on` and the related methods refuse them with
`Error::InvalidArg`. Register them with `on_query`, `on_query_with` or
`on_query_fn`, which take a `QueryCode`:

```rust
use lvgl_rust::{QueryEvent, enums::QueryCode};

// Content of 120 × 40.
obj.on_query(QueryCode::GET_SELF_SIZE, |e: &QueryEvent<'_>| {
    if let Some(size) = e.self_size() {
        size.extend(120, 40);
    }
})?;

// Clickable only in its left half (`half_width` given as data).
obj.on_query_with(QueryCode::HIT_TEST, 60i32, |e: &QueryEvent<'_>, half_width| {
    if let Some(hit) = e.hit_test() {
        hit.set_result(hit.point().x < half_width);
    }
})?;
```

A `QueryEvent` has no `Lvgl` access and no views. It reads the typed
parameter of the code (`self_size`, `hit_test`, `cover_check`,
`ext_draw_size`, `layer`, `draw_task`) and writes the answer.
`draw_task()` can change the color or the opacity of a task (`set_color`,
`set_opacity`). Drawing into a layer stays raw (`Layer::as_ptr`).

### 8. Keep a capturing closure (optional, feature `heap`)

```rust
// 8 bytes of state: too large for `on_with`.
let limit: u64 = 1_000_000;
button.on_boxed(EventCode::CLICKED, move |e| {
    let _ = (limit, e.code());
})?;
```

The closure and its captures move into one block of the heap of LVGL
(8-byte header on 32-bit targets, plus the closure). The crate drops the
closure when the object is deleted and frees the block at the next drain.
See [Use the heap](use-the-heap.md).

### 9. Observe a display (optional)

LVGL sends the screen load codes and `DELETE` to the display, not to its
screens. Register on the `Display` that `Display::create` returned, with
exclusive access:

```rust
use lvgl_rust::{DisplayEvent, DisplayEventCode};

// `on` takes a closure without captures, as `Obj::on` does; `on_with`
// carries a `UserData` value and, with the `heap` feature, `on_boxed`
// carries any state.
let sub = display.on(&mut lv, DisplayEventCode::SCREEN_LOADED, |e: &DisplayEvent<'_>| {
    if let Some(screen) = e.screen() {
        // Shared work only, as in any handler: here, the new screen.
        let _ = screen.as_ptr();
    }
})?;

// Later: remove it, if the display is still alive.
sub.remove(&mut lv, &display)?;
```

- `DisplayEventCode::ALL` passes every code of the type: the four screen
  load codes and `DELETE`.
- `e.screen()` is the old screen for `SCREEN_UNLOAD_START` and
  `SCREEN_UNLOADED`, and the new one for `SCREEN_LOAD_START` and
  `SCREEN_LOADED`. It is `None` at `DELETE`, and when LVGL does not list
  the object as a top-level object of the display.
- LVGL removes every handler of a display after `DELETE`. A subscription
  that outlives its display returns `Error::Dead` from `remove`.
- At `DELETE`, do not read the data of a driver that raw code set up. Its
  own `DELETE` handler may have freed the data. The driver and the draw
  buffers of a display made by `Display::create` are still valid then,
  but the event gives no access to them.
- LVGL 9.6 sends the screen load codes to the display only for loads
  without animation. To follow animated loads, register on the screens.
  `SCREEN_LOAD_START` and the other codes go to them in both cases.
- Only displays made by `Display::create` and `Display::create_boxed` can
  be observed.

## Pitfalls

- **`on` rejects captures at compile time.** A closure with captures that
  you give to `on`, `on_with`, `on_removable`, `timer` or `post` fails to
  build. The message names the alternative (`on` says "use on_with or
  on_static for state"). Pass a value with `on_with`, pass a `static` with
  `on_static`, or use `on_boxed`.
- **Some codes have no handlers.** `on` returns `Error::InvalidArg` for
  `CREATE` (sent before a handler can be registered) and for the codes
  that LVGL sends only to displays. The screen load codes and `DELETE` of
  a display go to `Display::on`. `handler_allowed(code)` and
  `query_handler_allowed(code)` tell which tier accepts a code.
- **Registering on an object LVGL is sending to fails.** Inside a handler,
  adding a handler to an object whose event list LVGL is walking returns
  `Error::Busy`. Post the registration instead.
- **`Lvgl::enter` fails in handlers** with `Error::Reentrant`. Use
  `e.lv()`. Do not take your LVGL lock in a handler either.
- **Objects under deletion.** The crate refuses views and handles of
  objects whose ancestor is being deleted (`target()` returns `None`,
  `handle.get` returns `Error::Dead`).
- **Deep recursion is cut.** The crate skips handlers past
  `LVGL_RUST_MAX_CALLBACK_DEPTH` nested callbacks (default 16). With
  `debug-counters`, `DebugCounters::read().skipped` counts them.

## See also

- [Event handlers](../explanation/event-handlers.md)
- [Access model](../explanation/access-model.md)
- [Receive events asynchronously](receive-events-asynchronously.md)
