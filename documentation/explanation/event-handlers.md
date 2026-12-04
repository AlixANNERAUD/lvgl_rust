# Event handlers

Event handlers are where an LVGL binding is most likely to be unsound,
because they run in the middle of LVGL's own work. This page explains
what a lvgl-rust handler may do, why it may do no more, and why the
default handler is a closure without captures.

## Handlers run inside the call that sent the event

LVGL calls handlers synchronously, from whatever function sent the event.
A click is delivered from inside `lv_timer_handler` (which reads the
input device), a `STYLE_CHANGED` from inside the style setter that
changed a property, a `SIZE_CHANGED` from inside a layout pass:

```text
your code                      Lvgl::timer_handler(&mut lv)
LVGL                             lv_timer_handler
                                   input device read timer
                                     lv_obj_send_event(button, CLICKED)
                                       ...event list traversal...
trampoline                               dispatch: tier check, depth + 1
your handler                               |e| { ... }      shared access
```

Every frame above the handler is LVGL code that may be holding pointers
into objects, children arrays, event lists or style data, and will use
them after the handler returns. If the handler frees any of that memory,
those frames continue on freed memory. This is why handlers get **shared
access only**: `Event::lv()` returns a `&Lvgl`, never a `&mut Lvgl`, so
the compiler rejects deleting, cleaning, reparenting or creating from a
handler. What needs exclusive access is deferred to the drain, where no
LVGL frame is on the stack: `obj.delete_later()`, `clean_later()`,
`lv.load_screen_later(..)`, and `lv.post(f, data)` for anything else,
creating objects included (see [Object lifetime](object-lifetime.md)).

Shared access is not automatically harmless either. The
[access audit](access-model.md#how-the-access-audit-decides) checks every
place where LVGL sends an event while holding a pointer into memory that
some *shared* function could free, and decides each case. The result is a
tier for every event code, in `events.toml`.

## Event tiers

| Tier | Codes (LVGL 9.6) | Handler gets | Registered with |
| --- | --- | --- | --- |
| shared | input, value, state, focus, scroll, child, screen, size, style and layout codes, `DELETE`, and custom codes from `lv_event_register_id` | an `Event` with shared access | `on`, `on_with`, `on_static`, `on_fn`, `on_removable`, `on_boxed`; `ClassOptions::on_event` for every object of a custom class |
| restricted | `HIT_TEST`, `COVER_CHECK`, `REFR_EXT_DRAW_SIZE`, `GET_SELF_SIZE`, the `DRAW_*` codes, `DRAW_TASK_ADDED` | a `QueryEvent`: the typed parameter only | `on_query`, `on_query_with`, `on_query_fn`; `ClassOptions::on_query` for every object of a custom class, and `ClassOptions::on_draw` (a `DrawEvent`) for its draw codes |
| none | `CREATE`, and display and refresh codes (`INVALIDATE_AREA`, `REFR_*`, `RENDER_*`, `FLUSH_*`, `VSYNC`, ...) | nothing | refused |

Codes that LVGL sends to displays have their own registration, described
in [Display events](#display-events).

**Shared** codes are those whose send sites hold nothing a shared call
could free, or where LVGL checks at run time (an event list being
traversed, an animation list that changed) and the audit records the
check.

**Restricted** codes are sent in the middle of layout or rendering. A
queued label draw task keeps a pointer to the label's text
(`lv_label.c:936`), so a handler that
merely called `label.set_text(..)`, an ordinary shared setter, would
leave the renderer reading freed memory. Rather than making every such
setter exclusive everywhere, these codes get a handler with no access at
all. A `QueryEvent` exposes the event's parameter, typed per code, and
the answer the code expects (`e.self_size()` with `extend`, `hit_test()`
with `set_result`, `draw_task()` with `set_color`), and nothing else. The
handler is a zero-sized `Send + 'static` closure whose data is a 4-byte
value, so it cannot capture a view, and resolving a handle needs a
`&Lvgl` it does not have. The one remaining way in would be a
thread-local holding a `&'static Lvgl`, which needs a guard borrowed for
`'static`; the `LvglAccess` contract forbids that, and that rule exists
for this reason.

**None** covers `CREATE`, sent while the object is still being built and
before any handler can be registered, and the codes LVGL sends only to
displays. Those are sent from the middle of other work: invalidation
(`INVALIDATE_AREA`, `REFR_REQUEST`), the refresh and rendering
(`REFR_*`, `RENDER_*`, `FLUSH_*`, `SYNC_*`), every layout update
(`UPDATE_LAYOUT_COMPLETED`), the geometry setters before lvgl-rust gives
the draw buffers their new shape (`RESOLUTION_CHANGED`,
`COLOR_FORMAT_CHANGED`), and drivers (`VSYNC`, `VSYNC_REQUEST`). Each
has a reason in `[event_policy]` of `audit.toml`.

`handler_allowed(code)` tests a bitmask generated from `events.toml`, so
the tier check in every trampoline is a shift and a mask. Registering a
handler for a code outside the shared tier returns `Error::InvalidArg`;
`EventCode::ALL` registers for every code but only shared ones are
delivered.

### Class event functions

A custom class can give LVGL an event callback
(`ClassOptions::on_event`, `on_draw` and `on_query`,
[Define a custom class](../how-to-guides/define-a-custom-class.md#events)).
LVGL calls the event callback of a class from `lv_obj_event_base`
(`lv_obj_event.c:78-103`): `event_send_core` calls it for each object that
receives an event, after the preprocess handlers of the object and before
its other handlers (`lv_obj_event.c:364-370`), at the same send sites as
handlers. So the function of a class is one more handler of each object of
the class, and follows the same tiers: the event function gets a
`ClassEvent` (an `Event` and the typed object) for shared codes, the
restricted function a `QueryEvent` for restricted codes, and neither runs
for the codes of the none tier. The draw function is a restricted function
for the six `DRAW_MAIN*` and `DRAW_POST*` codes. It gets a `DrawEvent`:
the layer, the area of the object and its state, as values. A restricted
function can read the state because nothing can change it during the
drawing: `state_mut` borrows an `ObjMut`, which borrows the `Lvgl` access,
so no LVGL call, and no drawing, runs while a `&mut` to the state lives.
The state is `Send + 'static`, so it holds no view and no `Lvgl`: it gives
the function no more than a `static` gives a restricted handler.

The crate's callback first calls `lv_obj_event_base` with its own class,
as LVGL's widgets do, so the base class processes the event before the
function runs, and a function of a custom base class runs once, before the
function of its subclass. If the object was deleted meanwhile,
`lv_obj_event_base` reports it and the function does not run. The event
function also never runs for `DELETE`, nor while its object or an ancestor
is being deleted or its constructors may still run: it needs a view of its
object. LVGL sends no `CREATE` to objects in 9.6, and the events of
`lv_obj_class_init_obj` reach the object while it is under construction,
so a class function cannot act as a constructor. A class without these
options has no callback, and LVGL calls the callback of its base class
directly.

### Display events

LVGL also sends events to displays (`lv_display_send_event`), to the
display's own handler list. The tier of a code holds for these handlers
too: the held-region analysis treats a display send like an object send,
so the holds of `load_new_screen` (`lv_display.c:1641-1670`) and of
`lv_display_delete` (`lv_display.c:205`) were checked with the screen
codes and `DELETE`. The audit also records, per code, whether LVGL sends
it to displays (`display` in `events.toml`, from the call sites of
`lv_display_send_event` with a constant code).
`display_handler_allowed(code)` tests the codes that are both: in LVGL
9.6, the four screen load codes and `DELETE`. Custom codes are refused
there, since safe code cannot send display events.

`Display::on`, `on_with` and `on_boxed` register display handlers. They
take a `DisplayEventCode`, a type without a constructor from an
`EventCode`. Each of its constants is checked against
`display_handler_allowed` when the crate is built, so an audit that
removes a code from the set breaks the build and no handler receives a
code that is not safe. The trampolines test the set again before they run
the user's function.

The handler gets a `DisplayEvent`: shared access (`lv()`), the code and,
for the screen load codes, the screen (`screen()`). It has no raw display
pointer, no user data cast, `stop_bubbling` or `stop_processing`. A
stopped traversal at `DELETE` would hide the event from the handlers added
after it, which release their own state there (a boxed closure is dropped
by its `DELETE`).

Registration takes `&mut Lvgl`, so no handler is added while LVGL is
sending to the display (adding one reallocates the handler list). A
shared-access caller could not prove that.

**The screen.** LVGL passes the screen as the event parameter
(`lv_display.c:1641-1670`). Safe code cannot send display events, but
raw code can send a screen load code with any parameter, and an earlier
handler may have deleted the screen. `screen()` therefore compares the
address with the top-level objects that LVGL lists for the display that
sent the event (`disp->screens`: the screens and the layers) before it
reads anything, and it refuses an object under deletion. A refused
parameter gives `None`.

**Lifetime.** After `DELETE`, LVGL removes every handler of the display
(`lv_display.c:206-207`), also inside `Lvgl::deinit` (`lv_deinit` deletes
the displays). A boxed closure is dropped by that `DELETE`, and its block
is freed at the next drain, except inside `Lvgl::deinit` (below).
`DisplaySub::remove` removes a handler of a live display, and drops a
boxed closure at once.

Inside `Lvgl::deinit` the block is not freed. After the closure is
dropped, `lv_display_delete` keeps the descriptors in the list until
`lv_event_remove_all` (`lv_display.c:205-207`). A later handler of the same
`DELETE` can call a shared function that sends another event to the
display (`lv_obj_invalidate` sends `INVALIDATE_AREA`), and the trampoline
then reads the header of its block (`doomed`, `busy`). During `deinit`,
the deferred-free list frees blocks at once. This is sound for objects,
since a view of an object under deletion is refused and so no handler
sends to it, but not here. The header stays readable and marks the
closure as dropped, so the trampoline returns. The block leaks only in
`deinit`, which is terminal: LVGL's builtin heap is discarded at the end
of `lv_deinit`. With the C library's `malloc` or the `allocator` feature,
the block stays allocated until the process ends.

A boxed display handler makes the same trust assumption as `Obj::on_boxed`:
LVGL sends `DELETE` only when it deletes the display. Raw code that sends
`DELETE` to a live display (`lv_display_send_event`, which is `unsafe`)
makes the trampoline drop the closure and queue its block. The next drain
frees the block while the handler is still registered, and the next event
to the display reads freed memory. A later `DisplaySub::remove` drops the
closure a second time and frees the block a second time. Safe code cannot
send events to a display.

A subscription cannot use a registry slot: the registry has no kind for it.
Instead, each display receives an identifier at its first subscription
(4 bytes in the crate's state of the display, taken from a counter with a
load and a store under exclusive access). `remove` compares it with the
identifier of the `Display` it gets, so the subscription of a deleted
display never removes a handler of a display that was created later in the
same cell, or at the same address. It returns `Error::Dead` then.

**Created widgets.** LVGL sends no event to a display when a widget is
created. It sends `CHILD_CREATED` to the parent of the widget, and that code
always bubbles (`lv_obj_event.c:403-411`): a handler on a screen or a layer
sees every widget created under it, at any depth.

A display handler on `SCREEN_LOAD_START` can add that handler to a screen
that is loaded later. `Obj::on` takes shared access, which a display handler
has. Adding a handler changes the handler list of the screen, and LVGL is
walking the list of the display, not the one of the screen. The exception is
raw code that loads a screen from inside one of the handlers of that same
screen: `Obj::on` then returns `Error::Busy`. The how-to guide
[Track the widgets created on a display](../how-to-guides/track-created-widgets.md)
builds the observer, retries that case through `post`, and covers the loads
with an animation, which no display handler sees.

**What a handler cannot see.** The audit compiles no display driver
(`lvgl-rust/conf` enables none), so this check does not cover the
handlers that drivers register on their displays. Some drivers free their
data in their own `DELETE` handler, for example SDL
(`lv_sdl_window.c:94`, `346-361`), the Linux framebuffer
(`lv_linux_fbdev.c:134`, `393`), DRM (`lv_linux_drm.c:153`, `1085`) and
X11 (`lv_x11_display.c:372`, `189`). A driver registers its handler when
it creates the display. LVGL runs the handlers of a list in the order of
registration, after a first pass for the handlers with the
`LV_EVENT_PREPROCESS` flag (`lv_event.c:91-94`). Safe code registers no
preprocess handler. A display handler that safe code adds later therefore
runs after such a driver freed its data. At `DELETE`, a `DisplayEvent` gives
no access to driver data or draw buffers, and a closure must not read them
through other means.

The driver and the buffers of a display made by `Display::create` are
different: `Display::try_delete` releases them after `lv_display_delete`
returns, so they are still valid at `DELETE`. The restriction stays, since
a `DisplayEvent` cannot tell which driver a display has.

For the screen load codes, LVGL runs the display's handlers before the
handlers of the screen (`lv_display.c:1641-1673`).

**Animated loads are not seen.** LVGL 9.6 sends the screen load codes to
the display only from `load_new_screen`, that is, for a load without
animation (and when a new load finishes a pending one). A load with an
animation (a time or a delay above 0) sends `SCREEN_UNLOAD_START`,
`SCREEN_LOAD_START`, `SCREEN_LOADED` and `SCREEN_UNLOADED` only to the
screens (`lv_display.c:1036`, `1699`, `1726-1730`). A display handler does
not see it. The crate does not forward these events: a handler on the
screens sees them.

**Which displays.** Only displays made by `Display::create` and
`Display::create_boxed` have a `Display` to subscribe on. A display that
raw code created cannot be observed.

### Sending events

The same table decides which codes safe code may *send*, with a NULL
parameter, through two code types that have no public constructor:

- `SafeEventCode` (`Obj::send_event`, shared access): codes whose
  handlers cannot delete anything and that read no parameter;
- `SendableEventCode` (`ObjMut::send_event`, exclusive access): those plus
  codes whose handlers may delete objects. The call consumes the `ObjMut`
  and returns it only if the object survived.

Codes whose handlers read the parameter (`PRESSED` reads the input
device) cannot be sent at all, since safe code would pass NULL. `DELETE`
is never sendable: its handlers free per-object state on the assumption
that the object goes away.

## Re-entrancy

A handler can trigger other events, which run other handlers, which can
trigger more. The crate bounds and polices this:

- **Depth limit.** Each trampoline enters a callback level; at
  `LVGL_RUST_MAX_CALLBACK_DEPTH` (default 16, from 1 to 254) further
  handlers are skipped instead of run, which keeps stack use bounded on
  microcontrollers. Skips are counted as `skipped` with feature
  `debug-counters`. Raw C callbacks that call safe code enter a level
  with the unsafe `Lvgl::enter_callback()`.
- **No nested session.** `Lvgl::enter` fails with `Error::Reentrant`
  while a callback is running, as it would with a recursive lock.
- **No growing a list LVGL is traversing.** Adding a handler to an object
  LVGL is currently sending to would reallocate its event list under a
  copy of the list header that LVGL keeps for the traversal, and frees
  again if the object is deleted during the send (`lv_event.c:111, 145`).
  Inside callbacks, registering on such an object returns `Error::Busy`.
- **No views of dying objects.** LVGL sends `DELETE` to the children of
  an object it has already marked as deleting. Inside callbacks, views
  from getters and resolved handles are refused for objects under a
  deleting ancestor: `Event::target()` returns `None`, and
  `handle.get()` returns `Error::Dead`.
- **No views of objects under construction.** LVGL runs the constructors
  of an object base class first, and a constructor can create parts: the
  text area creates its label while `ta->label` is NULL
  (`lv_textarea.c:848-851`). The `CHILD_CREATED` of the label bubbles to
  the ancestors while the text area is incomplete, and a shared getter of
  the text area would read the NULL label. Inside callbacks, views from
  getters and from the event (`Event::target()`, `parent()`, `child()`,
  `screen_active()`, ...) are therefore refused for an object whose
  constructors may still run. Handles need no check of their own: a handle
  comes from a view.

  LVGL calls the OBJ_ID hook `lv_obj_assign_id` at the end of the root
  constructor (`lv_obj.c:1510-1512`), before the constructors of the
  subclasses, so the crate logs each object whose construction starts.
  LVGL calls nothing the crate defines when the last constructor returns.
  The log is therefore emptied only when lvgl-rust runs at depth 0, where
  no LVGL call and no constructor runs: a getter, `Handle::get`, an
  `ObjMut`, a create function that returned, or the drain. Until then, the
  check is conservative: an object that raw code created, or that the same
  LVGL call created earlier, stays hidden although it is complete. Two
  cases are exact. An object of `lv_obj_class` is complete when the hook
  runs, so it is never logged. `Event::param_obj()` of a `CHILD_CREATED`
  event always gives the new widget, since LVGL sends that code after the
  constructors returned (`lv_obj_class.c:113-132`), and removes it from the
  log. The log holds 8 objects (36 B of `.bss` on 32-bit targets). Past
  that, every object that is not of `lv_obj_class` is hidden until the log
  is emptied.

  Depth 0 must always mean that no LVGL call runs. Every callback that
  lvgl-rust gives LVGL and that can reach code that empties the log enters
  a callback level first: event, query and display handlers, the event
  callbacks of custom classes, timers,
  animations, subject observers, and the `DELETE` handler that
  `Keyboard::set_textarea` adds. The other callbacks call no such code
  (the scroll check of the tile view, the `DELETE` handler of images, the
  `CHILD_CREATED` and `DELETE` handlers of event queues, the OBJ_ID
  hooks), or run application code that gets no
  `Lvgl` and no view (display and input drivers, wakers, the tick source,
  the free observer).

  The check covers the constructors only. A create function, or another
  function that creates an object, can continue to set up that object
  after its constructors return, and the object is visible then:
  `lv_msgbox_create` sets `mbox->content` after `lv_obj_class_init_obj`
  returns (`lv_msgbox.c:120-132`), `lv_tileview_add_tile` sets the
  direction of the tile after it (`lv_tileview.c:77-81`), and the roller
  constructor sets the options of its label after the label is built
  (`lv_roller.c:365-367`). Not every getter that a handler can reach was
  audited for such set-up after the constructors.

  Views-only mode needs the OBJ_ID hooks too, and the build fails without
  them (`LV_USE_OBJ_ID 0`, `LV_USE_OBJ_ID_BUILTIN 1` or
  `LV_OBJ_ID_AUTO_ASSIGN 0`). The crate always defines `lv_obj_assign_id`,
  and it logs the construction there. Without handles, the crate defines
  the four other hooks too and never reads the `id` field. A host that owns
  that field enables the feature `host-object-ids` and defines those four
  hooks and `lvgl_rust_host_assign_id` itself: the crate calls the last one
  from `lv_obj_assign_id`, after it logged the construction, so the host
  cannot skip the log (see
  [Host-owned object identity](../how-to-guides/host-owned-object-identity.md)).

## Why closures without captures

`obj.on(code, |e| ...)` takes a closure whose type is zero-sized: no
captures, or only zero-sized ones. The compiler checks this with a
`const` assertion, and a capturing closure fails to build. The reasons:

- **No allocation.** LVGL's event descriptor has one pointer of user
  data. A zero-sized closure needs none of it: the trampoline is
  monomorphised for the closure's type and conjures the value from a
  dangling pointer, so nothing is stored or allocated. Registering costs
  what a raw `lv_obj_add_event_cb` costs.
- **No destructor to run.** LVGL frees event descriptors with the object
  and calls no Rust code when it does. A zero-sized closure has nothing to
  drop, so nothing leaks and no drop can run at the wrong moment.
- **Same behaviour on every target.** State that must travel with the
  handler goes through `on_with(code, data, |e, data| ...)`, where `data`
  is a `UserData` value: `Copy`, padding-free and at most 4 bytes (an
  integer, a `bool`, a `Handle`), stored by value in the user data
  pointer. The 4-byte limit holds on 64-bit hosts too, so a program that
  builds on the host builds for a 32-bit microcontroller. Larger state
  lives in a `static` given to `on_static`, or in objects reached through
  handles.

The trampolines differ only in how they recover the closure and its data;
the shared part (the tier check, the depth level) is a single non-generic
function, so each handler adds little code. In the benchmark, an event
reaches an `on` handler about 2 ns later than a raw `extern "C"` callback
(19.2 ns against 17.0 ns), and an `on_with` handler about 2 ns later
([measurements](../reference/overhead.md)).

### Boxed closures, with feature `heap`

Some state does not fit 4 bytes and does not belong in a `static`. With
feature `heap`, `obj.on_boxed(code, move |e| ...)` accepts any
`Send + 'static` closure and stores it in one block of LVGL's own heap,
after an 8-byte header on 32-bit targets. There is still no Rust global
allocator involved: the block comes from whatever allocator LVGL is
configured with.

The difficulty is freeing it. The closure is dropped when its object
receives `DELETE`, but LVGL may still call the handler after that (a
`DELETE` handler can send to an ancestor that trickles events back down,
until LVGL removes the object's handlers). So the header counts the
frames running the closure and marks it doomed at `DELETE`; the
outermost frame drops the closure, and the block itself goes on the
deferred-free list and is freed at the next drain, when no LVGL frame can
reach it. The benchmark puts a boxed handler at 3.3 ns over a raw
callback.

### Handling events outside the frame

When a handler would need exclusive access for most of what it does, it
is simpler not to do the work in the handler. With feature `async`,
`obj.subscribe(code, &QUEUE)` records events into a `StaticQueue`, and
your task receives them with `next_event(lock, &rx).await`, together
with the guard: the work then runs in a session, with exclusive access
and no LVGL frame below it. See
[Receive events asynchronously](../how-to-guides/receive-events-asynchronously.md).

Related: [Access model](access-model.md),
[Handle events](../how-to-guides/handle-events.md),
[Use the heap](../how-to-guides/use-the-heap.md).
