# Event handlers

Event handlers are where an LVGL binding is most likely to be unsound,
because they run in the middle of the work of LVGL. This page explains
what a lvgl-rust handler may do, why it may do no more, and why the
default handler is a closure without captures.

## Handlers run inside the call that sent the event

LVGL calls handlers synchronously, from the function that sent the event.
LVGL delivers a click from inside `lv_timer_handler` (which reads the
input device). It delivers `STYLE_CHANGED` from inside the style setter
that changed a property, and `SIZE_CHANGED` from inside a layout pass:

```text
your code                      Lvgl::timer_handler(&mut lv)
LVGL                             lv_timer_handler
                                   input device read timer
                                     lv_obj_send_event(button, CLICKED)
                                       ...event list traversal...
trampoline                               dispatch: tier check, depth + 1
your handler                               |e| { ... }      shared access
```

Every frame above the handler is LVGL code. That code may hold pointers
into objects, children arrays, event lists or style data, and it will use
them after the handler returns. If the handler frees any of that memory,
those frames continue on freed memory. For this reason handlers get
**shared access only**: `Event::lv()` returns a `&Lvgl`, never a
`&mut Lvgl`. The compiler therefore rejects deleting, cleaning,
reparenting or creating from a handler. The drain carries out what needs
exclusive access, because no LVGL frame is on the stack there. A handler
defers the work with `obj.delete_later()`, `clean_later()`,
`lv.load_screen_later(..)`, or `lv.post(f, data)` for anything else,
creating objects included (see [Object lifetime](object-lifetime.md)).

Shared access is not automatically harmless. The
[access audit](access-model.md#how-the-access-audit-decides) checks every
place where LVGL sends an event while it holds a pointer into memory that
some *shared* function could free. It decides each case. The result
is a tier for every event code, in `events.toml`.

## Event tiers

| Tier | Codes (LVGL 9.6) | Handler gets | Registered with |
| --- | --- | --- | --- |
| shared | input, value, state, focus, scroll, child, screen, size, style and layout codes, `DELETE`, and custom codes from `lv_event_register_id` | an `Event` with shared access | `on`, `on_with`, `on_static`, `on_fn`, `on_removable`, `on_boxed`; `ClassOptions::on_event` for every object of a custom class |
| restricted | `HIT_TEST`, `COVER_CHECK`, `REFR_EXT_DRAW_SIZE`, `GET_SELF_SIZE`, the `DRAW_*` codes, `DRAW_TASK_ADDED` | a `QueryEvent`: the typed parameter only | `on_query`, `on_query_with`, `on_query_fn`; `ClassOptions::on_query` for every object of a custom class, and `ClassOptions::on_draw` (a `DrawEvent`) for its draw codes |
| none | `CREATE`, and display and refresh codes (`INVALIDATE_AREA`, `REFR_*`, `RENDER_*`, `FLUSH_*`, `VSYNC`, ...) | nothing | refused |

Codes that LVGL sends to displays have their own registration, described
in [Display events](#display-events).

**Shared** codes are the codes whose send sites hold nothing that a
shared call could free. Shared codes also include codes where LVGL checks
at run time (an event list that it traverses, an animation list that
changed). The audit records the check.

**Restricted** codes are sent in the middle of layout or rendering. A
queued label draw task keeps a pointer to the label's text
(`lv_label.c:945`). Suppose a handler called `label.set_text(..)`, an
ordinary shared setter. The renderer would then read freed memory. The
crate does not make every such setter exclusive everywhere. Instead, these
codes get a handler with no access at all. A `QueryEvent` exposes the
parameter of the event, typed for each code. It also exposes the answer
that the code expects (`e.self_size()` with `extend`, `hit_test()` with
`set_result`, `draw_task()` with `set_color`). It exposes nothing else. The
handler is a zero-sized `Send + 'static` closure whose data is a 4-byte
value, so it cannot capture a view. Resolving a handle needs a `&Lvgl` that
the handler does not have. The only other way in would be a thread-local
that holds a `&'static Lvgl`. That needs a guard that is borrowed for
`'static`. The `LvglAccess` contract forbids this, and that rule exists for
this reason.

**None** covers `CREATE` and the codes that LVGL sends only to displays.
LVGL 9.6 sends `CREATE` only to the outline callback of a FreeType context
(`lv_freetype_outline.c:419`), never to objects. LVGL sends the other
codes from the middle of other work. These are invalidation
(`INVALIDATE_AREA`, `REFR_REQUEST`), the refresh and rendering (`REFR_*`,
`RENDER_*`, `FLUSH_*`, `SYNC_*`), every layout update
(`UPDATE_LAYOUT_COMPLETED`), the geometry setters before lvgl-rust gives
the draw buffers their new shape (`RESOLUTION_CHANGED`,
`COLOR_FORMAT_CHANGED`), and drivers (`VSYNC`, `VSYNC_REQUEST`). Each code
has a reason in `[event_policy]` of `audit.toml`.

`handler_allowed(code)` tests a bitmask that the build generates from
`events.toml`. The tier check in every trampoline is therefore a shift
and a mask. Registering a handler for a code outside the shared tier
returns `Error::InvalidArg`. `EventCode::ALL` registers for every code,
but the trampoline runs the handler only for the shared codes.

### Class event functions

A custom class can give LVGL an event callback
(`ClassOptions::on_event`, `on_draw` and `on_query`,
[Define a custom class](../how-to-guides/define-a-custom-class.md#events)).
LVGL calls the event callback of a class from `lv_obj_event_base`
(`lv_obj_event.c:78-103`). `event_send_core` calls it for each object that
receives an event. It calls it after the preprocess handlers of the object
and before its other handlers (`lv_obj_event.c:364-370`), at the same send
sites as handlers. The function of a class is therefore one more handler
of each object of the class, and it follows the same tiers. The event
function gets a `ClassEvent` (an `Event` and the typed object) for shared
codes. The restricted function gets a `QueryEvent` for restricted codes.
Neither runs for the codes of the none tier.

The draw function is a restricted function for the six `DRAW_MAIN*` and
`DRAW_POST*` codes. It gets a `DrawEvent`: the layer, the area of the
object and its state, as values. A restricted function can read the
state, because nothing can change the state during the drawing.
`state_mut` borrows an `ObjMut`, which borrows the `Lvgl` access. So no
LVGL call, and no drawing, runs while a `&mut` to the state lives. The
state is `Send + 'static`, so it holds no view and no `Lvgl`. It gives
the function no more than a `static` gives a restricted handler.

The callback of the crate first calls `lv_obj_event_base` with its own
class, as the widgets of LVGL do. The base class therefore processes the
event before the function runs. The function of a custom base class
runs once, before the function of its subclass. If the object was deleted
meanwhile, `lv_obj_event_base` reports it and the function does not run.
The event function also never runs for `DELETE`. It needs a view of its
object. Therefore it does not run while the object or an ancestor is
being deleted, or while its constructors may still run. LVGL 9.6 sends no
`CREATE` to objects, and the events of `lv_obj_class_init_obj` reach the
object while it is under construction. A class function therefore cannot
act as a constructor. A class without these options has no callback, and
LVGL calls the callback of its base class directly.

### Display events

LVGL also sends events to displays (`lv_display_send_event`), to the
handler list of the display itself. The tier of a code holds for these
handlers too. The held-region analysis treats a display send like an object
send. It checked the holds of `load_new_screen` (`lv_display.c:1641-1670`)
and of `lv_display_delete` (`lv_display.c:205`) with the screen codes and
`DELETE`. The audit also records, for each code, whether LVGL sends it to
displays (`display` in `events.toml`, from the call sites of
`lv_display_send_event` with a constant code).
`display_handler_allowed(code)` tests the codes that are both shared and
sent to displays: in LVGL 9.6, the four screen load codes and `DELETE`. It
refuses custom codes, because safe code cannot send display events.

`Display::on`, `on_with` and `on_boxed` register display handlers. They
take a `DisplayEventCode`, a type without a constructor from an
`EventCode`. The build checks each constant of this type against
`display_handler_allowed`. If an audit removes a code from the set, the
build breaks, so no handler receives a code that is not safe. The
trampolines test the set again before they run your function.

The handler gets a `DisplayEvent`: shared access (`lv()`), the code and,
for the screen load codes, the screen (`screen()`). It has no raw display
pointer, no cast of user data, no `stop_bubbling` and no
`stop_processing`. A stopped traversal at `DELETE` would hide the event
from the handlers that were added after it. Those handlers release their
own state there (`DELETE` drops a boxed closure).

Registration takes `&mut Lvgl`, so no handler is added while LVGL is
sending to the display (adding a handler reallocates the handler list). A
caller with shared access could not prove this.

**The screen.** LVGL passes the screen as the event parameter
(`lv_display.c:1641-1670`). Safe code cannot send display events. Raw
code can send a screen load code with any parameter, and an earlier
handler may have deleted the screen. `screen()` therefore compares the
address with the top-level objects that LVGL lists for the display that
sent the event (`disp->screens`: the screens and the layers). It does
this before it reads anything. It also refuses an object under deletion.
A refused parameter gives `None`.

**Lifetime.** After `DELETE`, LVGL removes every handler of the display
(`lv_display.c:206-207`). This also happens inside `Lvgl::deinit`
(`lv_deinit` deletes the displays). `DELETE` drops a boxed closure, and
the next drain frees its block, except inside `Lvgl::deinit` (below).
`DisplaySub::remove` removes a handler of a live display and drops a
boxed closure at once.

Inside `Lvgl::deinit` the block is not freed. After the closure is dropped,
`lv_display_delete` keeps the descriptors in the list until
`lv_event_remove_all` (`lv_display.c:205-207`). A later handler of the same
`DELETE` can call a shared function that sends another event to the display
(`lv_obj_invalidate` sends `INVALIDATE_AREA`). The trampoline then reads
the header of its block (`doomed`, `busy`). During `deinit`, the
deferred-free list frees blocks at once. This is sound for objects, because
the crate refuses a view of an object under deletion, so no handler sends
to it. It is not sound here. The header stays readable and marks the
closure as dropped, so the trampoline returns. The block leaks only in
`deinit`, which is terminal: LVGL discards its builtin heap at the end of
`lv_deinit`. With the `malloc` of the C library or the `allocator` feature,
the block stays allocated until the process ends.

A boxed display handler makes the same trust assumption as
`Obj::on_boxed`: LVGL sends `DELETE` only when it deletes the display.
Raw code can send `DELETE` to a live display (`lv_display_send_event`,
which is `unsafe`). Then the trampoline drops the closure and queues its
block. The next drain frees the block while the handler is still
registered, and the next event to the display reads freed memory. A later
`DisplaySub::remove` drops the closure a second time and frees the block
a second time. Safe code cannot send events to a display.

A subscription cannot use a registry slot, because the registry has no
kind for it. Instead, each display receives an identifier at its first
subscription. The identifier takes 4 bytes in the crate state of the
display. It comes from a counter, with a load and a store under exclusive
access. `remove` compares the identifier with the identifier of the
`Display` that it gets. The subscription of a deleted display therefore
never removes a handler of a display that was created later. That display
can be in the same cell or at the same address. The subscription returns
`Error::Dead` then.

**Created widgets.** LVGL sends no event to a display when a widget is
created. It sends `CHILD_CREATED` to the parent of the widget, and this
code always bubbles (`lv_obj_event.c:403-411`). A handler on a screen or a
layer therefore sees every widget created under it, at any depth.

A display handler on `SCREEN_LOAD_START` can add that handler to a screen
that is loaded later. `Obj::on` takes shared access, which a display
handler has. Adding a handler changes the handler list of the screen, and
LVGL is walking the list of the display, not the list of the screen. The
exception is raw code that loads a screen from inside one of the handlers
of that same screen: `Obj::on` then returns `Error::Busy`. The how-to guide
[Track the widgets created on a display](../how-to-guides/track-created-widgets.md)
builds the observer and retries that case through `post`. It also covers
the loads with an animation, which no display handler sees.

**What a handler cannot see.** The audit compiles no display driver
(`lvgl-rust/conf` enables none). This check therefore does not cover the
handlers that drivers register on their displays. Some drivers free their
data in their own `DELETE` handler. Examples are SDL
(`lv_sdl_window.c:93`, `340-355`), the Linux framebuffer
(`lv_linux_fbdev.c:134`, `393`), DRM (`lv_linux_drm.c:153`, `1086`) and
X11 (`lv_x11_display.c:372`, `189`). A driver registers its handler when
it creates the display. LVGL runs the handlers of a list in the order of
registration, after a first pass for the handlers with the
`LV_EVENT_PREPROCESS` flag (`lv_event.c:91-94`). Safe code registers no
preprocess handler. A display handler that safe code adds later therefore
runs after such a driver freed its data. At `DELETE`, a `DisplayEvent`
gives no access to driver data or draw buffers, and a closure must not
read them through other means.

The driver and the buffers of a display made by `Display::create` are
different: `Display::try_delete` releases them after `lv_display_delete`
returns, so they are still valid at `DELETE`. The restriction stays,
because a `DisplayEvent` cannot tell which driver a display has.

For the screen load codes, LVGL runs the handlers of the display before
the handlers of the screen (`lv_display.c:1641-1673`).

**Animated loads are not seen.** LVGL 9.6 sends the screen load codes to
the display only from `load_new_screen`. That is, it sends them for a load
without animation (and when a new load finishes a pending one). A load
with an animation (a time or a delay above 0) sends `SCREEN_UNLOAD_START`,
`SCREEN_LOAD_START`, `SCREEN_LOADED` and `SCREEN_UNLOADED` only to the
screens (`lv_display.c:1036`, `1699`, `1726-1730`). A display handler does
not see these events. The crate does not forward them: a handler on the
screens sees them.

**Which displays.** Only displays made by `Display::create` and
`Display::create_boxed` have a `Display` to subscribe on. A display that
raw code created cannot be observed.

### Sending events

The same table decides which codes safe code may *send*, with a NULL
parameter. Two code types with no public constructor express this:

- `SafeEventCode` (`Obj::send_event`, shared access): codes whose
  handlers cannot delete anything and that read no parameter;
- `SendableEventCode` (`ObjMut::send_event`, exclusive access): the same
  codes, plus codes whose handlers may delete objects. The call consumes
  the `ObjMut` and returns it only if the object survived.

Safe code cannot send codes whose handlers read the parameter (`PRESSED`
reads the input device), because safe code would pass NULL. `DELETE` is
never sendable: its handlers free state that belongs to their object, on
the assumption that the object goes away.

## Re-entrancy

A handler can trigger other events, which run other handlers, which can
trigger more events. The crate bounds and polices this:

- **Depth limit.** Each trampoline enters a callback level. At
  `LVGL_RUST_MAX_CALLBACK_DEPTH` (default 16, from 1 to 254), the crate
  skips further handlers instead of running them. This keeps stack use
  bounded on microcontrollers. With feature `debug-counters`, the crate
  counts the skips as `skipped`. A raw C callback that calls safe code
  enters a level with the unsafe `Lvgl::enter_callback()`.
- **No nested session.** `Lvgl::enter` fails with `Error::Reentrant`
  while a callback is running, as it would with a recursive lock.
- **No growing a list LVGL is traversing.** Adding a handler to an object
  that LVGL is currently sending to would reallocate its event list. LVGL
  keeps a copy of the old list header for the traversal. If the object is
  deleted during the send, LVGL frees the array of that copy, which the
  reallocation already freed (`lv_event.c:111, 145`).
  Inside callbacks, registering on such an object returns `Error::Busy`.
- **No views of dying objects.** LVGL sends `DELETE` to the children of an
  object that it has already marked as deleting. Inside callbacks, the
  crate refuses views from getters and resolved handles for objects under
  a deleting ancestor: `Event::target()` returns `None`, and
  `handle.get()` returns `Error::Dead`.
- **No views of objects under construction.** LVGL runs the constructors
  of the base class of an object first, and a constructor can create
  parts. For example, the text area creates its label while `ta->label`
  is NULL (`lv_textarea.c:848-851`). The `CHILD_CREATED` event of the
  label bubbles to the ancestors while the text area is incomplete. A shared
  getter of the text area would read the NULL label. Inside
  callbacks, the crate therefore refuses views from getters and from the
  event (`Event::target()`, `parent()`, `child()`, `screen_active()`, ...)
  for an object whose constructors may still run. Handles need no check
  of their own, because a handle comes from a view.

  LVGL calls the OBJ_ID hook `lv_obj_assign_id` at the end of the root
  constructor (`lv_obj.c:1514-1516`), before the constructors of the
  subclasses. The crate therefore logs each object whose construction
  starts. LVGL calls nothing that the crate defines when the last
  constructor returns. The crate therefore empties the log only when
  lvgl-rust runs at depth 0, where no LVGL call and no constructor runs.
  This happens in a getter, `Handle::get`, an `ObjMut`, a create function
  that returned, or the drain. Until then, the check is conservative. An
  object that raw code created, or that the same LVGL call created earlier,
  stays hidden although it is complete. Two cases are exact. An object of
  `lv_obj_class` is complete when the hook runs, so the crate never logs
  it. `Event::param_obj()` of a `CHILD_CREATED` event always gives the new
  widget, because LVGL sends that code after the constructors returned
  (`lv_obj_class.c:113-132`). `param_obj()` also removes the widget from
  the log. The log holds 8 objects (36 B of `.bss` on 32-bit targets). When
  the log is full, every object that is not of `lv_obj_class` stays hidden
  until the crate empties the log.

  Depth 0 must always mean that no LVGL call runs. Every callback that
  lvgl-rust gives to LVGL, and that can reach code that empties the log,
  enters a callback level first. These callbacks are: event, query and
  display handlers, the event, query and draw functions of custom classes,
  timers, animations, subject observers, the destructor of a custom class
  state, the flush function of a display driver, the read function of an
  input device, the free observer, the `lvgl_rust_host_assign_id` function
  of `host-object-ids`, the wake-up of a waker by the deletion of an object
  with an event queue, the drop of a boxed handler closure by a deletion, and
  the `DELETE` handler that `Keyboard::set_textarea` adds. `Display::try_delete`,
  `Indev::delete` and `DisplaySub::remove` also enter a level, around the
  drop of a display driver, of an input reader or of a boxed handler
  closure. The drain enters one around the drop of a boxed timer closure.
  They are not callbacks: their caller holds `&mut Lvgl`.

  The destructor of a class state, the flush function, the read function,
  the free observer, wakers, the drop of a boxed closure and the drop of a
  driver or of a reader run application code that gets no `Lvgl` and no
  view. They need a level for another reason. Raw code can start the call
  that runs them with no session, at depth 0: it deletes an object, a
  display or an input device, or it calls `lv_refr_now` or
  `lv_timer_handler`. Without a level, the application code could call
  `Lvgl::enter` and start a session while LVGL deletes an object or renders.
  A drop of a driver could then reach the driver that it drops through
  `DisplayCell::driver_mut`. These callbacks and functions enter the level
  at any depth, and never skip it, since LVGL waits for the end of a flush,
  a drop must run and an observer must see every object.

  Three kinds of application code run with no level:
  - The tick source (`Lvgl::set_tick_cb`). LVGL also calls it from its log
    and its profiler, on any thread or in an interrupt handler. A level is a
    write to a counter that only the thread that holds access to LVGL may
    make.
  - The functions of an allocator (`LvglAllocator`). They run at each
    allocation, also before the initialisation.
  - The filter of a `ColorFilter`. It can run on a draw thread.

  These functions must not call LVGL or the crate and must not start a
  session. The documentation of each one states it, and the crate cannot
  check it. The rule is part of `unsafe` contracts. The contracts of
  `LvglAccess` and `Lvgl::assume` cover the tick source and color filters:
  they must not create, lock or receive a value of `LvglAccess`, and must
  not call `Lvgl::assume`. The contract of `LvglAllocator` covers the
  allocator. A program that breaks the rule therefore also breaks a
  contract that it accepted with `unsafe`. A lock that the caller of LVGL
  holds makes a session started there wait, or deadlock on the same thread.

  The other callbacks need no level. They call no code that empties the
  log, and they run application code only inside a function that enters a
  level: the scroll check of the tile view, the `DELETE` handler of images,
  the `CHILD_CREATED` handler, the push handlers of event queues (they call
  the capture function and wake a waker only inside `dispatch`, which
  enters a level), and the OBJ_ID hooks of the crate.

  The check covers the constructors only. A create function, or another
  function that creates an object, can continue to set up the object
  after its constructors return. The object is visible then. Three
  examples: `lv_msgbox_create` sets `mbox->content` after
  `lv_obj_class_init_obj` returns (`lv_msgbox.c:120-132`);
  `lv_tileview_add_tile` sets the direction of the tile after it
  (`lv_tileview.c:77-81`); the roller constructor sets the options of its
  label after it builds the label (`lv_roller.c:367-369`). Not every getter
  that a handler can reach was audited for such set-up after the
  constructors.

  Views-only mode needs the OBJ_ID hooks too, and the build fails without
  them (`LV_USE_OBJ_ID 0`, `LV_USE_OBJ_ID_BUILTIN 1` or
  `LV_OBJ_ID_AUTO_ASSIGN 0`). The crate always defines `lv_obj_assign_id`,
  and it logs the construction there. Without handles, the crate defines
  the four other hooks too and never reads the `id` field. A host that owns
  that field enables the feature `host-object-ids` and defines those four
  hooks and `lvgl_rust_host_assign_id` itself. The crate calls
  `lvgl_rust_host_assign_id` from `lv_obj_assign_id`, after it logged the
  construction, so the host cannot skip the log (see
  [Host-owned object identity](../how-to-guides/host-owned-object-identity.md)).

## Why closures without captures

`obj.on(code, |e| ...)` takes a closure whose type is zero-sized: it has
no captures, or only zero-sized captures. The compiler checks this with a
`const` assertion, and a capturing closure fails to build. The reasons
are these:

- **No allocation.** LVGL's event descriptor has one pointer of user
  data. A zero-sized closure needs none of it. The trampoline is
  monomorphized for the type of the closure and conjures the value from a
  dangling pointer, so the crate stores and allocates nothing. Registering
  costs what a raw `lv_obj_add_event_cb` costs.
- **No destructor to run.** LVGL frees event descriptors with the object
  and calls no Rust code when it does. A zero-sized closure has nothing to
  drop. Nothing leaks, and no drop can run at the wrong moment.
- **Same behaviour on every target.** State that must travel with the
  handler goes through `on_with(code, data, |e, data| ...)`. `data` is a
  `UserData` value: `Copy`, padding-free and at most 4 bytes (an integer,
  a `bool`, a `Handle`). The crate stores it by value in the user data
  pointer. The 4-byte limit holds on 64-bit hosts too, so a program that
  builds on the host builds for a 32-bit microcontroller. Larger state
  lives in a `static` that you give to `on_static`, or in objects that you
  reach through handles.

The trampolines differ only in how they recover the closure and its data.
The shared part (the tier check and the depth level) is a single
non-generic function, so each handler adds little code. In the benchmark,
an event reaches an `on` handler about 2 ns later than a raw `extern "C"`
callback (18.6 ns against 16.3 ns). It reaches an `on_with` handler about
2 ns later ([measurements](../reference/overhead.md)).

### Boxed closures, with feature `heap`

Some state does not fit in 4 bytes and does not belong in a `static`.
With feature `heap`, `obj.on_boxed(code, move |e| ...)` accepts any
`Send + 'static` closure. It stores the closure in one block of LVGL's
heap, after an 8-byte header on 32-bit targets. No Rust global allocator
is involved: the block comes from the allocator that LVGL is configured
with.

Freeing the block is the difficulty. The crate drops the closure when its
object receives `DELETE`. But LVGL may still call the handler after that.
A `DELETE` handler can send to an ancestor that trickles events back
down, until LVGL removes the handlers of the object. So the header counts
the frames that run the closure, and it marks the closure as doomed at
`DELETE`. The outermost frame drops the closure. The block itself goes on
the deferred-free list, and the next drain frees it, when no LVGL frame
can reach it. The benchmark puts a boxed handler at 2.6 ns over a raw
callback.

### Handling events outside the frame

When a handler would need exclusive access for most of its work, it is
simpler not to do the work in the handler. With feature `async`,
`obj.subscribe(code, &QUEUE)` records events into a `StaticQueue`. Your
task receives them with `next_event(lock, &rx).await`, together with the
guard. The work then runs in a session, with exclusive access and no LVGL
frame below it. See
[Receive events asynchronously](../how-to-guides/receive-events-asynchronously.md).

Related: [Access model](access-model.md),
[Handle events](../how-to-guides/handle-events.md),
[Use the heap](../how-to-guides/use-the-heap.md).
