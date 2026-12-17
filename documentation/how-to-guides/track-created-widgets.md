# Track the widgets created on a display

An application sometimes needs to know every widget that other components
create: a theme that styles them, an accessibility layer that lists them, a
debugger that draws their outlines. The components create widgets on the
screens and the layers of a display, before and after the observer starts.
The application loads new screens at any time. The observer in this
guide covers the active screen, the top layer and the bottom layer. It
leaves out the system layer (see the pitfalls).

LVGL has no event for "a widget was created on this display". It sends
`CHILD_CREATED` to the parent of the new widget. This guide builds the
observer from three parts. The first part is a `CHILD_CREATED` handler on
the active screen and on the top and bottom layers of the display. The
second part is the same handler, added to each screen that is loaded later
(a display handler on `SCREEN_LOAD_START` adds it). The third part is a way
to catch up after a screen was loaded with an animation.

The code below is the `tracker` module of
[`lvgl-rust/tests/created_widgets.rs`](../../lvgl-rust/tests/created_widgets.rs).
That file runs the code against LVGL.

## What you need

- lvgl-rust with handles (not views-only mode), configured as in
  [Configure LVGL](configure-lvgl.md). The retry in step 4 needs a handle.
- A display made by `Display::create` (or `create_boxed`). A display that
  raw driver code created has no `Display` value, so lvgl-rust cannot add a
  handler to it.
- One user flag of the screens and layers (step 2).

## What LVGL does

- LVGL sends `CHILD_CREATED` to the parent of a new widget, after the
  constructors of the new widget ran (`lv_obj_class.c:115-132`). The event
  parameter is the new widget. `Event::param_obj` gives it. The
  constructors have run, but the `lv_<widget>_create` function of the
  widget can still add parts after the event (the content of a message
  box, `lv_msgbox.c:126-132`).
- `CHILD_CREATED` always bubbles to the ancestors of the parent
  (`lv_obj_event.c:403-411`). A handler on a screen therefore sees every
  widget created under that screen, at any depth, not only its direct
  children. `Event::target` is the object the widget was created in, and
  `Event::current_target` is the screen.
- The constructor of a widget can create parts (the constructor of a text
  area creates its label, `lv_textarea.c:848-851`). LVGL sends
  `CHILD_CREATED` for each part while the constructor of the widget still
  runs. The target of that event is then incomplete: its own fields are not
  set yet (`ta->label` is NULL). The same holds for each ancestor that LVGL
  is still building. lvgl-rust hides such objects from handlers: their
  views are `None` (see the pitfalls).
- LVGL sends the screen load codes to the event list of the display only for
  a load without animation (`lv_display.c:1641-1670`). A load with an
  animation sends them to the screens only (`lv_display.c:1036`, `1699`,
  `1726-1730`).
- The layers (bottom, top and system) belong to the display and stay when a
  screen is loaded. LVGL keeps pointers to the children of the system layer
  (`lv_indev.c:465`, `785-787`: the cursor of an input device; `lv_sysmon.c:107`:
  the labels of the performance and memory monitors), so lvgl-rust gives
  no view of it on a `Display` and refuses to change its children.

## Steps

### 1. Choose what to do with each widget

The observer calls a function for every widget. A handler of `Obj::on` cannot
capture values, so the function belongs to a type that implements `Report`:
the handler names the type, not a value.

```rust
use lvgl_rust::{
    Display, DisplayEventCode, DisplaySub, Error, Handle, Lvgl, Obj, WidgetExt,
    enums::EventCode,
};

/// What the application does with each widget. The constructors of
/// `widget` have run, but its create function can still add parts: read
/// those later (see the pitfalls).
pub trait Report: 'static {
    fn created(lv: &Lvgl, widget: &Obj);
}

/// The user flag that marks the screens and layers that are observed.
/// Use another bit if your application uses this one.
const OBSERVED: u32 = 0;
```

Handlers have shared access. `created` gets `&Lvgl` and views, and cannot
delete, move or create widgets. To keep a widget or to change it, take its
handle (`WidgetExt::handle`, which takes a registry slot). Pass it to
[`Lvgl::post`](handle-events.md) and work in the next drain. When the drain
runs, LVGL has finished building.

### 2. Observe a screen or a layer

`observe` adds the `CHILD_CREATED` handler and reports the widgets that
exist already, so a widget created before the handler cannot be missed.

```rust
/// Reports the widgets under `top` now, and the ones created later.
/// Does nothing if `top` is observed already. Fails with
/// [`Error::Busy`] if LVGL is sending an event to `top`, or if it may still
/// be building a widget under `top`.
pub fn observe<R: Report>(lv: &Lvgl, top: &Obj) -> Result<(), Error> {
    if top.get_user_flag(OBSERVED)? {
        return Ok(());
    }
    // Inside a handler, lvgl-rust hides the widgets whose constructors may
    // still run: `report_existing` would skip them.
    if !all_visible(top) {
        return Err(Error::Busy);
    }
    // `CHILD_CREATED` bubbles: this handler also sees the descendants.
    // Pass on the parameter, the new widget: its constructors have run.
    top.on(EventCode::CHILD_CREATED, |event| {
        if let Some(widget) = event.param_obj() {
            R::created(event.lv(), widget);
        }
    })?;
    top.set_user_flag(OBSERVED, true)?;
    report_existing::<R>(lv, top);
    Ok(())
}

/// Whether every descendant of `parent` has a view.
fn all_visible(parent: &Obj) -> bool {
    (0..parent.get_child_count() as i32)
        .all(|index| parent.child(index).is_some_and(all_visible))
}

/// Reports every descendant of `parent`, parents first.
fn report_existing<R: Report>(lv: &Lvgl, parent: &Obj) {
    let mut index = 0;
    while let Some(widget) = parent.child(index) {
        R::created(lv, widget);
        report_existing::<R>(lv, widget);
        index += 1;
    }
}
```

The user flag stops a second registration on the same screen, for example
when a screen is loaded again. Without it, the application would receive
each widget twice. The flag is a property of the object: a screen that is
deleted and created again has no flag. If your application already uses
`OBSERVED`, choose another bit (0 to 3).

LVGL walks the event list of an object while it sends an event to it.
Adding a handler to a list that is being walked is not safe. `Obj::on`
therefore returns `Error::Busy` if LVGL is sending an event to that object.
The flag is set only after the handler was added, so a refused registration
can be repeated.

Inside a handler, a widget that LVGL may still be building has no view
(see the pitfalls), so `report_existing` would skip it and its descendants.
`observe` then returns `Error::Busy` before it changes anything. The
caller retries at the next drain, where every widget has a view.

### 3. Observe the active screen and the layers

`synchronize` observes the three top-level objects that can hold widgets
now. It skips those that are observed already, so it can run again at any
time.

```rust
/// Observes the active screen and the bottom and top layers of `display`.
/// Call it again after a screen was loaded with an animation: it skips what
/// is observed already.
pub fn synchronize<R: Report>(lv: &Lvgl, display: &Display) -> Result<(), Error> {
    let tops = [
        display.screen_active(lv),
        display.layer_bottom(lv),
        display.layer_top(lv),
    ];
    for top in tops.into_iter().flatten() {
        observe::<R>(lv, top)?;
    }
    Ok(())
}
```

### 4. Observe the screens that are loaded later

A display handler on `SCREEN_LOAD_START` gets the new screen before LVGL
makes it the active screen. `observe` registers the handler on the
screen with shared access, which is the access that a display handler has.
The display handler runs while LVGL sends to the display. `observe`
changes the event list of the screen, which is another list.

`observe` returns `Error::Busy` in two cases. In the first case, raw code
loads a screen from inside one of the handlers of that same screen. Then
the event list of the screen is in use. In the second case, a widget on the
screen may still be under construction (step 2). This happens when raw
code created a widget and loaded the screen, and no lvgl-rust call ran
outside a handler between the two. The code then posts a retry for the
next drain. The retry needs a handle of the screen, which takes a registry
slot, and a slot of the `post` queue (`LVGL_RUST_POST_SLOTS`, default 4).
The code discards the errors of both (`let _ = event.lv().post(...)`). If
the registry is full, or if `post` refuses the request because its queue
is full, the retry is lost and the screen stays unobserved. The `start` function registers the display
handler first and calls `synchronize` second. Nothing runs between them,
because `start` holds exclusive access.

```rust
/// Starts to track `display`: its layers and screens now, every screen
/// that is loaded without an animation later.
pub fn start<R: Report>(lv: &mut Lvgl, display: &Display) -> Result<DisplaySub, Error> {
    let subscription = display.on(lv, DisplayEventCode::SCREEN_LOAD_START, |event| {
        let Some(screen) = event.screen() else { return };
        // LVGL is sending to the display, not to the screen: `observe`
        // fails only if raw code loads a screen from one of its own
        // handlers, or if a widget on the screen may still be under
        // construction. The retry runs at the next drain.
        if observe::<R>(event.lv(), screen) == Err(Error::Busy) {
            if let Ok(handle) = screen.handle() {
                let _ = event.lv().post(retry::<R>, handle);
            }
        }
    })?;
    if let Err(error) = synchronize::<R>(lv, display) {
        // Do not leave a handler that nothing can remove.
        let _ = subscription.remove(lv, display);
        return Err(error);
    }
    Ok(subscription)
}

fn retry<R: Report>(lv: &mut Lvgl, screen: Handle<Obj>) {
    if let Ok(screen) = screen.get(lv) {
        let _ = observe::<R>(lv, screen);
    }
}
```

`Display::on` takes exclusive access. Call `start` where you hold
`&mut Lvgl`: after you create the display, and before you give control to
`timer_handler`.

```rust
let _subscription = tracker::start::<Log>(&mut lv, &display)?;
```

`Log` is your type that implements `Report`.

### 5. Cover the screens that are loaded with an animation

A display handler does not see a load with an animation. For such a screen,
choose one of these methods:

- Call `tracker::observe::<Log>(&lv, screen)` when the application creates
  the screen, before the load. This method misses no widget.
- Call `tracker::synchronize::<Log>(&lv, &display)` after the load started,
  for example from a timer or when the animation ends. The screen is the
  active screen from the moment the animation starts, after its delay
  (`lv_display.c:1695-1699`). `synchronize` then reports the widgets that
  were created since the load started, late: the application sees them
  after other code did.

Both methods are safe to call for a screen that is observed already.

### 6. Stop

`DisplaySub::remove` removes the display handler. Screens that were
observed keep their `CHILD_CREATED` handler until LVGL deletes them,
because `Obj::on` has no removal. If you delete the display, LVGL deletes
the screens, the layers and their handlers.

## Costs

- Each observed screen or layer has one more event descriptor in LVGL's
  memory, and one user flag.
- LVGL sends `CHILD_CREATED` up the whole chain of ancestors, so one widget
  creation runs one handler for each observed ancestor. Only the screens and
  the layers are observed, so the cost is one call for each widget, plus
  LVGL's walk up the tree.
- `observe` visits every widget under the screen once. `report_existing`
  recurses: its stack use grows with the depth of the widget tree, one frame
  per level.

## Pitfalls

- **Animated loads.** A display handler never sees them. Use step 5.
- **Reported widgets can be parts of other widgets, and other objects are
  hidden while LVGL builds them.** LVGL creates the internal objects of a
  widget (the label of a text area) inside the constructor of that widget.
  It reports each one while the constructor still runs. The constructors of
  the widget that you receive have run, but the widgets between it and the
  screen may be incomplete. Inside handlers, lvgl-rust gives no view of an
  object whose constructors may still run. `Event::target`, `parent`,
  `child`, `screen_active` and the other getters return `None` for it, and
  a walk with `child` stops there. lvgl-rust cannot see the end of a
  constructor. Therefore it hides every widget whose construction started
  since lvgl-rust last ran outside a handler (except plain `Obj` objects,
  which have no other constructor). The widget that `created` receives is
  never hidden. See
  [Event handlers](../explanation/event-handlers.md#re-entrancy). The
  `lv_<widget>_create` function of the new widget can also add parts after
  the event (the content of a message box is `None` in `created`). Read
  these later: take the handle of the widget, pass it to `post`, and read
  in the posted function, where LVGL has finished building.
- **`stop_bubbling`.** If a handler on a widget calls `stop_bubbling` on a
  `CHILD_CREATED` event, the screen does not see the new widgets under
  that widget. The observer does not cover such a widget. Calling `observe`
  on that widget does not fix this cleanly. `observe` reports the children
  that exist already, and the screen reported them before. It also reports
  each future child twice whenever the event bubbles on, once from the
  widget and once from the screen. If you need those widgets, make
  `created` ignore a widget that it has seen already. Call `observe` only
  on a widget whose handler stops the bubbling every time.
- **The system layer.** The observer does not cover it. LVGL puts the
  cursor of an input device and the labels of its monitors there and keeps
  pointers to them. Therefore the structural checks refuse to delete, own,
  move or reorder its direct children. They also refuse to clean the layer
  and to create children in it. `Lvgl::layer_sys` gives a view of it, but
  safe code creates no direct child there. Properties of the children
  (visibility, style, position, text) stay editable. `Display` has no
  getter for it. The observer does not report widgets that raw code or LVGL
  creates in the system layer.
- **The user flag.** `observe` skips a screen or layer whose user flag bit
  `OBSERVED` is set, and it returns `Ok` without a warning. The flag does
  not say who set it. If a component sets that bit on a screen, or if two
  trackers use the same bit, `observe` skips the screen. The screen gets no
  handler, and its widgets are never reported. Give each tracker its own
  bit. Keep that bit out of the other components of your application.
- **Screens that are not loaded.** A screen that the application creates and
  does not load is not observed. The widgets created on it are reported
  when `observe` runs for that screen, which can be late.
- **Displays that raw code created.** `Display::on` needs a `Display`
  value. Observe such a display with the raw functions of `lvgl-rust-sys`,
  outside lvgl-rust.
- **Several displays.** Call `start` once for each `Display`. Each display
  handler reports only the screens of its own display.

## See also

- [Display events](../explanation/event-handlers.md#display-events): which
  events reach display handlers, and why registration needs exclusive
  access.
- [Handle events](handle-events.md): the handlers of objects, and `post`.
- [API overview](../reference/api-overview.md#displays): `Display::on`,
  `screen_active` and the layer getters.
