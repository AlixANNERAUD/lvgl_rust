# Move input to a modal group

A modal component (a dialog, a menu) takes the keypad and encoder input
while it is open. It gives each device its previous group back when it
closes. An `InputScope` does both.

## What you need

- Keypads or encoders, created as in
  [Write an input driver](write-an-input-driver.md), in groups that the
  crate tracks (created with `Lvgl::create_group`) or in no group.
- Registry slots (not views-only mode): one for the scope and one for its
  group.

## Steps

### 1. Reserve a cell for the scope

The scope records the previous group of each device in a `static` of the
application. `N` is the largest number of devices that the scope moves:

```rust
use lvgl_rust::InputScopeCell;

// 20 + 8·2 = 36 bytes on 32-bit targets.
static DIALOG_INPUT: InputScopeCell<2> = InputScopeCell::new();
```

One cell serves one open scope at a time. A dialog that can open over
another dialog needs a cell of its own.

### 2. Start the scope when the component opens

```rust
use lvgl_rust::{Error, InputScope, Lvgl, Obj, Owned, WidgetExt, widgets::Button};

struct Dialog {
    root: Owned<Obj>,
    input: InputScope,
}

impl Dialog {
    fn open(lv: &mut Lvgl) -> Result<Self, Error> {
        let group = lv.create_group()?;
        let root = Obj::create_owned(&mut lv.screen_active_mut().ok_or(Error::Dead)?)?;
        let ok = Button::create(&mut root.get_mut(lv)?)?.handle()?;
        group.handle().add_obj(lv, ok.upcast())?;
        // Every keypad and encoder; the scope deletes the group at the end.
        let input = InputScope::start_owned(lv, &DIALOG_INPUT, group, |_| true)?;
        Ok(Dialog { root, input })
    }
}
```

The `select` argument sees every keypad and encoder, including those that
raw code created. To move only some of them, test the view:
`|device| device.is(&keypad)` for an `Indev` of the crate, or compare
`device.as_ptr()` with a raw device. Use `InputScope::start` with a
`Handle<Group>` to keep the group after the scope.

`start` needs shared access only. A handler can start a scope with
`e.lv()`. Building the dialog needs exclusive access. Therefore a handler
posts that work with `Lvgl::post`.

### 3. End the scope when the component closes

Drop the component. Dropping the `InputScope` needs no session and works
on any thread. The next drain gives the input back, then deletes the
group of `start_owned`. If you have exclusive access, call
`input.end(&mut lv)` to do this at once.

## Pitfalls

- **Groups raw code created are refused.** `start` returns
  `Error::Untracked` when a selected device is in such a group. Raw code
  can delete the group without the crate knowing, so the scope cannot
  give it back safely. Create the group with `Lvgl::create_group`, or
  leave the device out with `select`.
- **What changed during the scope stays changed.** The scope skips a
  device that was deleted during the scope. It also skips a device that
  is no longer a keypad or an encoder. A device that other code moved to
  another group keeps that group. A previous group that was deleted
  during the scope gives no group.
- **End nested scopes in reverse order.** A dialog over a dialog gives the
  input back to the right groups only in two cases. In the first case, the
  inner scope ends first. In the second case, both scopes are dropped
  before the same drain (both dialogs closed in one frame). The other
  order is safe, but the devices end in the group of the outer dialog, or
  in no group if that group was deleted.
- **The cell stays claimed until the drain.** After a drop, a new `start`
  on the same cell returns `Error::AlreadyOwned` until the next drain.
- **Pointer and button devices take no group.** LVGL ignores
  `lv_indev_set_group` for them (`lv_indev.c:473-479`), so `select` never
  sees them.

## See also

- [Write an input driver](write-an-input-driver.md)
- [Handle events](handle-events.md)
- [API overview](../reference/api-overview.md)
