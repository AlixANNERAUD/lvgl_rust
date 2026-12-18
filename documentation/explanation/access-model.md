# The access model

LVGL is a single-threaded C library. It keeps raw pointers everywhere:
from parents to children, from widgets to their parts, from groups to
focused objects, and from the refresh code to the screens it draws.
Almost any call can run event handlers, and almost any handler can delete
or move objects. A safe Rust API must therefore answer two questions for
every call. The first question is who may make the call. The second
question is which references may still exist when it returns. lvgl-rust
answers the first question with a token. It answers the second question
with the borrow checker.

## Tokens instead of locks

The crate never locks. It does not know how your program serialises
access to LVGL, and it does not try to know. Your proof of exclusive
access is a token: a guard type that implements the unsafe trait
`LvglAccess`. You prove it once, when you implement `LvglAccess` on the
guard of the lock that you already use. `init(&mut guard)` and
`Lvgl::enter(&mut guard)` then return a `Session<'g>` that borrows that
guard. Every LVGL call goes through the session.

```text
  your lock ──► guard: impl LvglAccess
                  │  &mut borrow for 'g
                  ▼
              Session<'g>  ── Deref ──►  Lvgl   (zero-sized, !Send, !Sync)
                                          │
                       &Lvgl ─────────────┴──────────── &mut Lvgl
                    shared access                    exclusive access
```

`Session` and `Lvgl` are zero-sized. The token scheme therefore costs
nothing at run time, except the few atomic loads and stores of
`Lvgl::enter` (see [Overhead](overhead.md)). The crate does not lock
inside, for these reasons:

- **Portability.** `thumbv6m-none-eabi` and `riscv32imc-unknown-none-elf`
  have no compare-and-swap, so a portable spin lock is not available. The
  registry uses only atomic loads and stores (`base/sync.rs`). Every
  target has them.
- **Your lock is already the right one.** An RTOS mutex, a critical
  section, a `std::sync::Mutex` and an async lock each fit some programs
  and not others. The asynchronous API (`next_event(lock, &rx)`, feature
  `async`) takes the async lock function that you pass. A second lock
  inside the crate would add cost and a lock-ordering hazard. It would
  prove nothing that your own lock does not prove.
- **No hidden blocking.** Entering a session (`init`, `Lvgl::enter`)
  either succeeds or returns an error (`Error::Reentrant`,
  `Error::NotInitialized`). It never waits. If a wait is necessary, it
  happens in your lock, where you can see it.

The safety contract of the trait makes the token meaningful. The contract
has three requirements:

- The type must prove exclusive, non-recursive access. Use a guard
  dedicated to LVGL, never a guard type that unrelated mutexes share.
- The end of one holder must synchronise-with the start of the next, as
  mutexes provide. This orders the state of the crate and the C globals
  of LVGL between threads.
- A guard must never be borrowed for `'static`. A leaked guard would give
  a `&'static Lvgl` that could reach a restricted handler (see
  [Event handlers](event-handlers.md)).

Recursion is detected, not deadlocked: `Lvgl::enter` fails with
`Error::Reentrant` while a session is active or a callback is running.
A few calls need no token. `tick_inc` only updates an atomic, so a timer
interrupt can call it. Dropping an `Owned` only records a request (see
[Object lifetime](object-lifetime.md)). The few generated functions that
the tables mark `pure` touch no LVGL state, so they are free functions.

## Shared and exclusive access

The session gives two kinds of access, like `&` and `&mut`.

| | Shared: `&Lvgl` | Exclusive: `&mut Lvgl`, `ObjMut<'_, W>` |
| --- | --- | --- |
| Gives | views (`&Obj`, `&Label`, ...) | one object's `ObjMut`, or the whole `Lvgl` |
| Allows | getters, most setters, adding handlers, `delete_later`, `post` | everything shared allows, plus deleting, cleaning, reparenting, reordering, creating |
| Available in | sessions, event handlers, timer callbacks | sessions, posted functions |
| Size | views are one pointer | `ObjMut` is one pointer |

A view is a reference to a zero-sized type (`Obj` wraps an empty
`UnsafeCell`) placed at the address of the object. A view is a plain
pointer. A call through a view is the FFI call and nothing else. The
benchmark measures about the same time, 1.7 ns and 1.8 ns, for `obj.set_ext_click_area(v)`
and for the raw `lv_obj_set_ext_click_area(p, v)` (see
[the measurements](../reference/overhead.md)). The lifetime of a view is
the borrow of the `Lvgl` that it came from. A view cannot outlive the
session. It cannot survive any exclusive call either: the borrow checker
rejects a program that uses a view after `timer_handler`, `delete` or
`clean`.

The invariant that results is simple: **while a view exists, nothing that
can free its object can run.** Every operation that can free an object,
shrink a children array or free memory that objects point to takes
`&mut Lvgl` or an `ObjMut`. An `ObjMut` borrows `&mut Lvgl`, so no view
coexists with it.

### What needs exclusive access, and why

- **Deleting and cleaning** free objects directly.
- **Reparenting and reordering** (`set_parent`, `move_to_index`) shrink
  one children array and grow another. LVGL code that iterates over the
  children would read past the end.
- **Creating an object.** This looks harmless, but it is not. Creating an
  object initialises its class, and this adds the object to the default
  group. The group refocuses and sends focus events. A dropdown's focus
  handler opens its list and moves the list to another parent
  (`lv_dropdown_open` calls `lv_obj_set_parent`). The access audit finds
  this path and marks `lv_obj_create` exclusive. So `Obj::create` and
  every generated `create` take the `ObjMut` of the parent.
- **Any generated function that the audit finds can reach one of these
  effects.** This includes surprising functions. `lv_obj_set_hidden`
  is one: hiding an object moves focus to the next object, which can
  reach the same dropdown handler. `lv_obj_set_x` is another: a style
  refresh sends events, and a chain through the image, tab view and
  observer handlers ends at the same dropdown handler.

The crate lends a newly created object as a **view** that borrows the
parent's `ObjMut`, never as an `ObjMut` of its own. Suppose the child
had its own `ObjMut` while the parent's `ObjMut` was in scope. An
exclusive call on the child (for example, sending a deleting event) could
then delete the parent through a handler. The parent's `ObjMut` would
still claim that the parent is live. Exclusive work on the child
goes through its `Handle` (`handle.get_mut(&mut lv)`) or `Lvgl::edit`,
after the borrow of the parent ends.

The same reasoning shapes the `ObjMut` methods. Calls that may delete the
receiver consume it: `delete(self)`, `load_screen(self, ..)` and
`send_event(self, code)`. The last one returns the `ObjMut` only if the
object survived its handlers. `into_base` takes `self` too, since a
reborrowed `ObjMut` of a base class could be consumed by such a call
while the original stays in scope. In the generator, an exclusive
function that the audit finds can reach a *deleting* sink takes `self`
for the same reason.

Callbacks get shared access only, because they run inside an LVGL call
that holds pointers. Callbacks defer what needs exclusive access.
`Obj::delete_later`, `clean_later` and `Lvgl::load_screen_later` record a
request, and the next drain carries it out. `Lvgl::post(f, data)` runs
`f` with `&mut Lvgl` in the drain (see
[Object lifetime](object-lifetime.md)).

## How the access audit decides

Writing "shared" or "exclusive" by hand for about two thousand LVGL
functions would be tedious and wrong. The answer depends on what
every handler that LVGL installs can do. The access audit
(`mise run audit`, in `lvgl-rust-gen`) computes the answer from the code
of LVGL:

1. It compiles the vendored LVGL with `lvgl-rust/conf/lv_conf.h` to LLVM
   IR. It uses a pinned clang and the fixed target
   `x86_64-unknown-none-elf`, so the result does not depend on the host.
2. It builds a call graph, including indirect calls. It tracks callbacks
   for each struct field. A call through the event callback of a class
   reaches only the functions that LVGL stores in that field. An event
   send with a constant code reaches only the handlers of that code.
   Widget code reaches only the handlers that core code registers, that
   the widget registers itself, or that related widgets register.
3. A function that can reach a **sink** is exclusive. A sink is the
   deletion of an object or a display, the removal of a child from its
   parent, the removal of objects from a group, or the deletion of a
   group. The audit keeps the path as the `why` of the entry in
   `access.toml`, for example
   `lv_obj_set_hidden -> lv_group_focus_next -> ... -> lv_dropdown_open ->
   lv_obj_set_parent -> lv_obj_remove_child`.
4. A function that schedules a deletion for later stays raw. Every other
   function is shared, unless the held-region analysis below says
   otherwise.

### Held regions

Reaching a sink is not the only hazard. A handler runs with shared access
inside the frame that sent its event. That frame may keep a pointer into
memory that a *shared* function can free, and it may use the pointer
after the send. The held-region analysis looks for exactly this case. It
looks for a local of an LVGL function that received a pointer into a
region. The function reads that local after a call site that can send
events. A region is an object of a given type, a buffer at a given field
path, or a struct copy. The audit resolves each such hazard in one of
three ways:

1. LVGL or the crate already checks the hazard at run time. An entry
   under `[guarded]` in `audit.toml` names the check. Examples are the
   `anim_list_changed` flag and the `timer_deleted` flag of LVGL, and the
   refusal of the crate to grow the handler list of an object that LVGL
   is sending to;
2. the event codes involved are query or draw codes, which LVGL sends in
   the middle of layout or rendering. Those codes go to restricted
   handlers that have no access at all, and the freeing function stays
   shared;
3. otherwise the freeing function becomes exclusive, and its `why`
   describes the hold.

The second case is how a setter that frees memory can stay a shared view
method. `lv_label_set_text` frees the label's old text, yet it is
shared. A queued label draw task keeps a pointer to that text
(`lv_label.c:945`) while LVGL sends draw codes. No shared handler runs
for draw codes.

The audit writes `access.toml` and `events.toml`. CI checks that they are
up to date (`mise run audit-check`). Nobody edits them by hand. Changes
go through `audit.toml`, and each change has a comment that cites the
LVGL source lines that justify it. The analysis has known limits. It
computes holds for each local, not for each path, and it does not track
stale indices. Where its precision stops, it reports the limit and does
not assume safety.

## Why a method can move between a view and `ObjMut`

A generated function is a view method if the audit finds it shared. It is
an `ObjMut` method if the audit finds it exclusive. It is never both. From
an `ObjMut`, you reach shared methods with `.view()`. The classification
follows the code of LVGL, not the name of the function. It can therefore
change when LVGL changes. A new handler in some widget that moves objects
makes every function that can reach it exclusive. A refactoring that
removes such a path makes them shared again.

This is deliberate. When you update LVGL, a function that became
exclusive stops compiling on a view. The compiler points at every place
where your program relied on an assumption that is no longer true. A
hand-maintained list would keep compiling and would silently become
unsound.

## Alternatives considered

- **Wrappers that hold raw pointers.** The simplest design wraps each
  object in a Rust value that holds its pointer. Nothing stops LVGL, or a
  handler, from deleting the object while the value lives. Safe code
  could then use freed memory. The views of lvgl-rust cannot outlive the
  access that keeps their object alive, and its handles check liveness on
  every use.
- **A lock inside the crate.** Rejected, for the portability and
  composition reasons above.
- **Run-time borrow flags per object.** They would cost memory for each
  object and a check for each call. They still could not stop a handler
  from deleting an object that some frame holds. The split by type costs
  nothing for each call and covers handlers.
- **Everything exclusive.** This is sound, but every getter would need
  `&mut Lvgl`, and handlers could do nothing. The audit makes the shared
  set as large as the code of LVGL allows.

Related: [Object lifetime](object-lifetime.md),
[Event handlers](event-handlers.md),
[Generated bindings](generated-bindings.md),
[Share LVGL between threads](../how-to-guides/share-lvgl-between-threads.md).
