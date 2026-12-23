# Migrate from raw bindings

Objects that use a class descriptor that the host defines keep their raw
owner.
Enable `external-class-policy` to export a policy hook if safe code must
edit the children of that class. See the
[structural rules](../explanation/object-lifetime.md#structural-checks).
A class with no callback and no instance data can become a custom class
instead. Safe code creates, keeps and deletes the objects of a custom
class ([Define a custom class](define-a-custom-class.md)).

This guide moves an application written against `lvgl-rust-sys` to
lvgl-rust, one module at a time. lvgl-rust builds on `lvgl-rust-sys` and
does not change it. Therefore raw and safe code live side by side during
the move. The raw API stays available as `lvgl_rust::sys`.

## What you need

- An application that calls LVGL through `lvgl-rust-sys` under a lock.
- The `lv_conf.h` of the application. You change it in step 1.

## Steps

### 1. Turn on the OBJ_ID hooks

In `lv_conf.h`:

```c
#define LV_USE_OBJ_ID 1
#define LV_OBJ_ID_AUTO_ASSIGN 1
#define LV_USE_OBJ_ID_BUILTIN 0
```

lvgl-rust defines the five OBJ_ID functions (`lv_obj_assign_id`,
`lv_obj_free_id`, `lv_obj_set_id`, `lv_obj_id_compare`,
`lv_obj_stringify_id`). Remove any definition of them from your
application. Each object grows by 4 bytes on 32-bit targets. Views-only
mode (the `views-only` feature or `LVGL_RUST_HANDLE_SLOTS=0`, see
[Configure LVGL](configure-lvgl.md)) needs the same lines. The ids of LVGL
itself (`LV_USE_OBJ_ID_BUILTIN 1`) are lost: every object has id 0. If your
application assigns ids itself, enable the `host-object-ids` feature in
views-only mode. In that case, rename your `lv_obj_assign_id` to
`lvgl_rust_host_assign_id` and keep the four other functions (see
[Host-owned object identity](host-owned-object-identity.md)).

### 2. Depend on lvgl-rust and reach the raw API through it

```toml
[dependencies]
lvgl-rust = { version = "0.5", features = ["color_depth_16"] }
```

Replace `use lvgl_rust_sys::*` with `use lvgl_rust::sys::*`.
Alternatively, keep a direct `lvgl-rust-sys` dependency from the same
repository with the same features. The program must contain only one LVGL.

### 3. Give the lock a guard type of its own

Before:

```rust
static LVGL: Mutex<()> = Mutex::new(());

fn with_lvgl<R>(f: impl FnOnce() -> R) -> R {
    let _guard = LVGL.lock().unwrap();
    f()
}
```

After: the lock returns a dedicated guard. Only that type implements
`LvglAccess`:

```rust
use lvgl_rust::LvglAccess;
use std::sync::{Mutex, MutexGuard};

static LVGL: Mutex<()> = Mutex::new(());

pub struct Guard(MutexGuard<'static, ()>);

pub fn lock() -> Guard {
    Guard(LVGL.lock().unwrap())
}

// SAFETY: a guard of the only mutex that serializes LVGL calls.
unsafe impl LvglAccess for Guard {}
```

Never implement the trait on a `MutexGuard` that other mutexes share. For
details, see [Share LVGL between threads](share-lvgl-between-threads.md).

### 4. Initialise and drive LVGL through a session

Before:

```rust
unsafe {
    lv_init();
}
loop {
    let wait = with_lvgl(|| unsafe { lv_timer_handler() });
    sleep_ms(wait.min(10));
}
```

After:

```rust
use lvgl_rust::Lvgl;

{
    let mut guard = lock();
    let _lv = lvgl_rust::init(&mut guard)?;
}
loop {
    let mut guard = lock();
    let wait = Lvgl::enter(&mut guard)?.timer_handler();
    drop(guard);
    sleep_ms(wait.min(10));
}
```

`init` replaces `lv_init`. Raw `lv_timer_handler` stays valid while you
migrate. Deferred deletions and posted work then run at the next
`Lvgl::enter` or `timer_handler`.

### 5. Move a module: from raw pointers to views

Before:

```rust
unsafe fn build_status(parent: *mut lv_obj_t) -> *mut lv_obj_t {
    let label = lv_label_create(parent);
    lv_label_set_text(label, c"Ready".as_ptr());
    lv_obj_center(label);
    label
}
```

After:

```rust
use lvgl_rust::{Error, Handle, Lvgl, WidgetExt, widgets::Label};

fn build_status(lv: &mut Lvgl) -> Result<Handle<Label>, Error> {
    let mut screen = lv.screen_active_mut().ok_or(Error::Dead)?;
    let label = Label::create(&mut screen)?; // a view, borrowing `screen`
    label.set_text(Some(c"Ready"));
    let label = label.handle()?;             // 4 bytes, storable
    label.get_mut(lv)?.center();             // geometry needs exclusive access
    Ok(label)
}
```

At the boundary between migrated and raw code:

- **Safe to raw:** `view.as_ptr()` (also `ObjMut::view().as_ptr()`)
  gives the `*mut lv_obj_t`. It stays valid until the next exclusive call,
  which may delete the object. `Display::as_ptr` and `Indev::as_ptr` give
  the `lv_display_t` and `lv_indev_t`.
- **Raw to safe:** `unsafe { Obj::from_raw(&lv, ptr) }` takes a
  `NonNull<lv_obj_t>` of a live object that is not being deleted and
  returns a `&Obj`. `obj.downcast::<Label>()` checks the class. Keep a
  handle (`obj.handle()?`), not the pointer.
- **Raw code that holds the lock without a session:**
  `unsafe { Lvgl::assume() }` returns `&mut Lvgl`. The caller must hold
  exclusive access for the returned lifetime and must not overlap it with
  a session or another `assume`.

### 6. Make raw C callbacks call safe code

A raw callback that you register with `lv_obj_add_event_cb` runs inside
LVGL. Before it calls safe code, it enters a callback level:

```rust
use core::ptr::NonNull;
use lvgl_rust::{Lvgl, Obj, sys};

unsafe extern "C" fn on_close(e: *mut sys::lv_event_t) {
    // None past LVGL_RUST_MAX_CALLBACK_DEPTH.
    let Some(depth) = (unsafe { Lvgl::enter_callback() }) else { return };
    let lv = depth.lv(); // shared access, as a Rust handler gets
    if let Some(target) = NonNull::new(unsafe { sys::lv_event_get_target_obj(e) }) {
        let object = unsafe { Obj::from_raw(lv, target) };
        let _ = object.delete_later();
    }
} // dropping `depth` leaves the level
```

`enter_callback` is `unsafe`. Call it only from an event, timer or
animation callback that LVGL runs inside a call of the session holder.
Never call it from a query or draw code handler (`GET_SELF_SIZE`,
`DRAW_*`, ...). It is simpler to write new handlers with `obj.on(...)` and
the related methods ([Handle events](handle-events.md)).

### 7. Replace unsafe deletions

- To close a window from its own button, use `delete_later`. It replaces
  synchronous deletion under a re-entrant lock. It also replaces unlocked
  `lv_obj_delete_async` calls in `Drop` implementations.
- For an object that must die with a Rust value, keep an `Owned<W>`
  (`create_owned`, `own()`). If you drop it on any thread, the next drain
  deletes the object.
- Windows and dialogs become components with the `Component` trait: a
  root handle and part handles.

### 8. Replace hand-written allocator exports

Before, the application defined `lv_malloc_core`, `lv_realloc_core`,
`lv_free_core` and the related functions itself. After, with
`LV_USE_STDLIB_MALLOC LV_STDLIB_CUSTOM` and the `allocator` feature:

```rust
static LVGL_HEAP: lvgl_rust::SizedHeader<MyAllocator> = lvgl_rust::SizedHeader(MyAllocator);
lvgl_rust::lvgl_allocator!(LVGL_HEAP);
```

See [Use the heap](use-the-heap.md).

### 9. Move the drivers

Replace `lv_display_create`, `lv_display_set_flush_cb` and
`lv_display_set_buffers` with `Display::create`, a `Flush` driver and
`DrawBuf` statics. Replace `lv_indev_create` and its read callback with
`Indev::create` and a `Read` driver (or `create_boxed`, feature `heap`).
See [Write a display driver](write-a-display-driver.md) and
[Write an input driver](write-an-input-driver.md).

### 10. Find what stays raw

The build writes `coverage.txt` next to the generated wrappers, in
`target/<profile>/build/lvgl-rust-<hash>/out/`. One line for each bound
function says what became of it:

```text
lv_label_set_text: View set_text
lv_obj_set_x: ObjMut { consumes: false } set_x
lv_obj_add_event_cb: raw (parameter `event_cb`: unsupported type lv_event_cb_t)
lv_obj_delete_async: raw (schedules a deletion: lv_obj_delete_async -> ...)
lv_obj_create: manual (wrapped by hand in the core)
```

The labels mean this. `View` is a method on views. `ObjMut` is a method
on exclusive access. `Create` is the `create` of a widget. `LvglShared`
and `LvglExclusive` are methods on `Lvgl`. `Style` is a method on
`StyleMut`. `Free` is a free function. A `raw` function stays in `sys`,
with the reason. A `manual` function is wrapped by hand (or kept by the
crate). A `skip` function gets nothing (deprecated, variadic, defined by
the crate, or not in the access table). Keep raw calls under the lock
until a wrapper exists.

Object flags are one case of this. `lv_obj_add_flag`, `lv_obj_remove_flag`,
`lv_obj_set_flag`, `lv_obj_has_flag` and `lv_obj_has_flag_any` are
deprecated in LVGL 9.6 and appear as `skip (deprecated)`. Replace each call
with the method of the flag: `lv_obj_add_flag(obj, LV_OBJ_FLAG_FLOATING)`
becomes `obj.set_floating(true)`, and `lv_obj_has_flag(obj,
LV_OBJ_FLAG_HIDDEN)` becomes `obj.is_hidden()`. Only `set_hidden` needs an
`ObjMut`. See [Object flags](../reference/api-overview.md#object-flags).

## Pitfalls

- **Raw calls can invalidate views.** A raw call that deletes, cleans or
  moves objects while a view exists breaks the guarantees that safe code
  relies on. Make such calls only with exclusive access (an `ObjMut` or
  `&mut Lvgl` in scope, no view alive). Never make them from a Rust
  handler.
- **Cross-object pointers are yours.** A keyboard textarea or a widget part
  that you set through `sys` points at objects that safe code may delete.
- **Do not call `lv_init` or `lv_deinit` directly** after you use `init`.
  `Lvgl::deinit(session)` is the terminal call.
- **The crate detects a raw `lv_obj_delete` on a handled object.** Its
  handles report `Error::Dead` afterwards, whatever deleted it.

## See also

- [Access model](../explanation/access-model.md)
- [Generated bindings](../explanation/generated-bindings.md)
- [API overview](../reference/api-overview.md)
- [Host several clients](host-several-clients.md)
