# Write an input driver

This guide connects a touch panel, a mouse, a keypad, a rotary encoder or
hardware buttons to LVGL through a `Read` driver.

## What you need

- A display created as in
  [Write a display driver](write-a-display-driver.md). Input devices attach
  to the default display.
- A way to read the state of the device. Interrupt handlers usually store
  the state in atomics that the driver reads.

## Steps

### 1. Implement `Read`

LVGL polls each input device from `Lvgl::timer_handler` (every
`LV_DEF_REFR_PERIOD` milliseconds by default). It calls `Read::read`,
which fills an `IndevData`:

```rust
use core::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use lvgl_rust::{IndevData, Read};

// Written by the touch controller's interrupt handler.
static TOUCH_X: AtomicI32 = AtomicI32::new(0);
static TOUCH_Y: AtomicI32 = AtomicI32::new(0);
static TOUCH_DOWN: AtomicBool = AtomicBool::new(false);

struct Touch;

impl Read for Touch {
    fn read(&mut self, data: &mut IndevData<'_>) {
        data.set_point(TOUCH_X.load(Relaxed), TOUCH_Y.load(Relaxed));
        data.set_pressed(TOUCH_DOWN.load(Relaxed));
    }
}
```

What each kind of device reports:

| `IndevKind` | Setters |
| --- | --- |
| `Pointer` (touch panel, mouse) | `set_point(x, y)`, `set_pressed(bool)` |
| `Keypad` (keyboard, keys) | `set_key(u32)` (a character or an `LV_KEY_*` code), `set_pressed(bool)` |
| `Encoder` (rotary knob) | `set_steps(i16)` (steps since the last read), `set_pressed(bool)` |
| `Button` (hardware buttons) | `set_button(id)`, `set_pressed(bool)` |

For buffered input, `set_continue_reading(true)` asks LVGL to call
`read` again right away. The driver must be `Send + 'static`.

### 2. Create the device with a static cell

```rust
use lvgl_rust::{Indev, IndevCell, IndevKind};

static TOUCH: IndevCell<Touch> = IndevCell::new();

let touch = Indev::create(&mut lv, &TOUCH, Touch, IndevKind::Pointer)?;
```

`Indev::create` fails with `Error::AlreadyOwned` if the cell is in use.
It fails with `Error::OutOfMemory` if LVGL cannot allocate the device. It
fails with `Error::InvalidArg` for `IndevKind::Button`, which needs its
points (step 4). If you drop the `Indev`, the device stays.
`touch.delete(&mut lv)` deletes the device and releases the cell.

### 3. Route keys and encoder steps to a focus group

Keypads and encoders send their input to the focused object of a group:

```rust
use lvgl_rust::{Indev, IndevCell, IndevData, IndevKind, Read, WidgetExt, sys};

struct Keys;

impl Read for Keys {
    fn read(&mut self, data: &mut IndevData<'_>) {
        // From your key scanning: here, Enter held down.
        data.set_key(sys::lv_key_t_LV_KEY_ENTER);
        data.set_pressed(true);
    }
}

static KEYS: IndevCell<Keys> = IndevCell::new();

let group = lv.create_group()?; // Owned<Group>: keep it alive
let mut keypad = Indev::create(&mut lv, &KEYS, Keys, IndevKind::Keypad)?;
keypad.set_group(&mut lv, Some(group.handle()))?;

// Add objects one by one...
group.handle().add_obj(&mut lv, button)?; // button: Handle<Obj>
// ...or make it the default group: focusable widgets created later join it.
group.handle().set_default(&lv)?;
```

`Handle<Group>` also has `focus_next`, `focus_prev`, `set_wrap`,
`set_editing` (for encoders: steps edit the focused object instead of
moving the focus), `focused`, `obj_count` and `remove_all`. If you drop
the `Owned<Group>`, the next drain deletes the group and detaches its
objects and devices. `ObjMut::remove_from_group` removes one object.

To see what exists, including devices and groups that raw code created,
use views. Views borrow the session. Therefore no exclusive call that
could delete the device or group runs while a view lives:

```rust
for device in lv.input_devices() {
    let group = device.group(); // Option<GroupView>
    // `handle()` is `None` for a group that raw code created.
    let tracked = group.and_then(|group| group.handle());
}
let first = lv.default_group().and_then(|group| group.obj_at(0));
```

`GroupView` also has `obj_count` and `focused`. `Obj::group` gives the
group of an object. A view gives no way to change anything. To move a
device to another group, use `Indev::set_group` with a `Handle<Group>`.
`IndevView::is` tells which view stands for an `Indev` of the crate.
A view of a group or device that raw code created stays valid only while
no raw code deletes it.

To lend keypads and encoders to the group of a dialog, and to give their
previous groups back afterwards, see
[Move input to a modal group](move-input-to-a-modal-group.md).

### 4. Map hardware buttons to points of the screen

A button device presses a point of the screen for each button id. LVGL
keeps the points. Therefore they are a `'static` array:

```rust
use lvgl_rust::{Indev, IndevCell, IndevData, Read, sys};

static POINTS: [sys::lv_point_t; 2] = [
    sys::lv_point_t { x: 40, y: 220 },  // button 0: "Back"
    sys::lv_point_t { x: 280, y: 220 }, // button 1: "Next"
];

struct Buttons;

impl Read for Buttons {
    fn read(&mut self, data: &mut IndevData<'_>) {
        let (id, pressed) = read_gpio(); // your code
        data.set_button(id);
        data.set_pressed(pressed);
    }
}

static BUTTONS: IndevCell<Buttons> = IndevCell::new();

Indev::create_button(&mut lv, &BUTTONS, Buttons, &POINTS)?;
```

An id past the array reads as button 0 released. Therefore a wrong id
never makes LVGL read past `POINTS`. An empty array does not compile.

### 5. Keep the driver on LVGL's heap instead (optional, feature `heap`)

`Indev::create_boxed(&mut lv, reader, kind)` and
`Indev::create_button_boxed(&mut lv, reader, &POINTS)` take no cell. The
driver goes in a block of the heap of LVGL. The crate frees the block when
the device is deleted. Both functions fail with `Error::OutOfMemory` if the
block cannot be allocated.

## Pitfalls

- **Read is called with the lock held.** It runs inside `timer_handler`.
  Keep it short. Do not block on a bus transfer. Never take the LVGL lock
  in it. Sample the hardware elsewhere, and read the latest state.
- **Delete devices outside callbacks.** `Indev::delete` takes `&mut Lvgl`
  at depth 0, because LVGL keeps the device across the events that it
  sends while it processes input.
- **Groups need handles.** Groups, `add_obj`, `set_group`, `GroupView`,
  `Handle<Group>::get`, `Lvgl::default_group`, `Obj::group` and
  `IndevView::group` do not exist in views-only mode
  (`LVGL_RUST_HANDLE_SLOTS=0`). `IndevView` and `Lvgl::input_devices` do.
  The group takes one registry slot, and each object added to it needs a
  handle.
- **Do not turn off `LV_USE_ASSERT_MALLOC`.** If LVGL cannot allocate the
  list entry in `lv_group_add_obj`, the object keeps a group it is not in.
  Then `Obj::group` can return a freed group after that group is deleted.
  With the assertion on, as in the vendored configurations, LVGL calls
  `LV_ASSERT_HANDLER` first. Keep a handler that does not return, as the
  default handler of LVGL does.
- **Keep the kind of a device that has a group.** `IndevView::group` gives
  `None` for a device that is not a keypad or an encoder. Raw code that
  changes the kind of a device with `lv_indev_set_type` must not change it
  back to a keypad or an encoder after the group was deleted. The device
  would then keep a freed group.
- **Raw access.** `Indev::as_ptr` returns the `lv_indev_t` for calls that
  have no safe wrapper (`lv_indev_set_long_press_time`,
  `lv_indev_set_cursor`, ...). Make these calls under the lock.

## See also

- [Handle events](handle-events.md)
- [Move input to a modal group](move-input-to-a-modal-group.md)
- [API overview](../reference/api-overview.md)
