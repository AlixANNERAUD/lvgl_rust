# Object lifetime

In LVGL, an object lives until something deletes it: your code, the
deletion of its parent, a screen loaded with `auto_delete`, the close
button of a message box, or `lv_deinit`. None of these tells the Rust
side. lvgl-rust gives three ways to refer to an object. Each way answers
the question "what if the object was deleted?" differently. The crate
also keeps a small amount of static bookkeeping, which LVGL itself keeps
up to date.

## Three kinds of reference

| | View (`&Obj`, `&Label`) | `Handle<W>` | `Owned<W>` |
| --- | --- | --- | --- |
| Size on 32-bit targets | 4 B (a pointer) | 4 B | 4 B |
| Lives | while its `&Lvgl` borrow lasts | as long as you keep it | as long as you keep it |
| `Copy`, `Send` | `Copy`, not `Send` | both | neither `Copy` nor `Clone`; `Send` |
| If the object is deleted | cannot happen while it exists | `get` returns `Error::Dead` | `get` returns `Error::Dead`; dropping it does nothing more |
| Deletes the object | no | no | when dropped, from any thread |
| Costs | nothing | one registry slot | one registry slot |

`Option<Handle<W>>` and `Option<Owned<W>>` are 4 bytes too, through the
niche of the `NonZeroU32` inside. The overhead benchmark checks the sizes
(see [the measurements](../reference/overhead.md)).

**Views** are described in the [access model](access-model.md). They
borrow shared access, and nothing that can free an object runs while
shared access is borrowed. A view needs no bookkeeping. A build with
`LVGL_RUST_HANDLE_SLOTS=0` (views only) therefore works, with a registry
header of 8 bytes in place of the whole registry.

**Handles** are for everything that a view cannot do: keeping a
reference in a struct, in a `static` (`HandleCell`), across sessions, or
sending it to another thread. A handle is a slot index and a generation
in one 32-bit word (`generation << 16 | index + 1`). You resolve a handle
with `handle.get(&lv)` or `handle.get_mut(&mut lv)`. Resolving checks
these conditions:

1. the generation of the slot matches the generation of the handle;
2. the slot is live and tracks an object (not a timer or a group);
3. no deletion is pending for the object (a dropped `Owned`, a
   `delete_later`);
4. inside a callback only: neither the object nor an ancestor is being
   deleted (LVGL sends `DELETE` to the children of an object that it has
   already marked);
5. for a typed handle such as `Handle<Label>`: the class of the object is
   `W` or a subclass (`Handle<Obj>` skips this check).

These checks are a few loads and compares: 2.3 ns for a `Handle<Obj>` and
3.0 ns for a `Handle<Label>` in the benchmark.

**Generations and slot reuse.** The generation is 16 bits wide. It
advances each time the crate frees a slot. A handle that you keep after
its object died is reported dead until the slot has been reused 65,536
times. After that, it may resolve to whatever the slot tracks then, if
its class is compatible. This is a logic error, never undefined behaviour:
the resolved object is live and of the right class. The registry also
delays reuse. It hands out never-used slots first, then the free slot
that has been free the longest (a FIFO list). Drop handles to dead
objects instead of keeping them for days.

## The registry

Handles point into a single static array, the registry. The crate places
it in `.bss`, so it costs no flash and no start-up copy:

```text
REG: Registry
┌──────────────────────────── Header, 24 B ───────────────────────────┐
│ ticks │ high-water mark │ free list head, tail │ pending screen load │
│ load animation │ callback depth │ any_req │ entered │ init           │
├──────────────────────────── N slots, 8 B each (32-bit) ─────────────┤
│ slot 0: pointer │ generation (16 bits) │ meta (8 bits) │ req (atomic)│
│ slot 1: ...                                                         │
└─────────────────────────────────────────────────────────────────────┘
```

N is `LVGL_RUST_HANDLE_SLOTS`, rounded up to a power of two (default 32, at
most 32,768). The registry therefore takes 8·N + 24 bytes on 32-bit targets
(280 B by default, 152 B for the 16 slots of the size-gate firmware). It
takes 16·N + 24 bytes on 64-bit hosts. The power of two lets the code mask
an index instead of checking its bounds, so no panic path is linked. The
crate takes slots lazily. A slot is used only by an object that you take a
handle to, own, or request a deferred operation on. Owned timers and groups
use slots too. When no slot is left, the call returns
`Error::RegistryFull`. Nothing is allocated.

A fixed capacity is the default trade-off. A growable table needs an
allocator and a fallible operation in the middle of ordinary calls. Most
interfaces hold a known, small number of objects that they must find
again. They reach everything else through views from a parent or an
event.

### Growing the registry (`growable-registry`)

Some applications do not know in advance how many handles they need. For
these applications, the `growable-registry` feature keeps the N static
slots and adds chunks from the global allocator (the `alloc` crate, no
`std`). It adds a chunk when every slot is in use and the free list is
empty:

```text
static REG                      global allocator (never freed)
┌ Header, 24 B ┐                chunk 0: slots N   .. 2N - 1   (N slots)
├ N slots ─────┤                chunk 1: slots 2N  .. 4N - 1   (2N slots)
├ chunk table ─┤ ─ pointers ─▶  chunk 2: slots 4N  .. 8N - 1   (4N slots)
│ sentinel slot│                ...
└──────────────┘                last:    slots ... 65,534
```

Each chunk is as large as the registry before it, so the capacity
doubles (N·2^k after k chunks). A slot index finds its chunk in
constant time: chunk `log2(index) − log2(N)`, at offset
`index − 2^log2(index)`. The limit is 65,535 slots, because a handle
keeps `index + 1` in 16 bits (handles stay 4 bytes). The last chunk stops
there. The chunk table holds one pointer for each possible chunk,
16 − log2(N) pointers, and the crate only appends to it. With the
sentinel slot, it costs 52 B of `.bss` on 32-bit targets with the default
32 slots. The sentinel slot is what an index of no published chunk
resolves to. It is always free, so it is dead.

Slots never move. A `BTreeMap` or a reallocated array would move them,
but an `Owned` that is dropped on another thread writes into its slot
without the token. For the same reason, the crate never frees chunks, not
even in `Lvgl::deinit` (an `Owned` dropped after it still stores its
request). Once reached, at most (65,535 − N) slots of 8 B stay allocated
(524,024 B with N = 32 on 32-bit targets; 16 B per slot on 64-bit ones).
The global allocator must outlive LVGL for the same reason. It must not
take its memory from LVGL's own heap, which `Lvgl::deinit` releases.
When the allocator returns null, the call that needed a slot returns
`Error::OutOfMemory` and takes nothing. `Error::RegistryFull` remains for
the 65,535-slot limit.

The crate publishes a chunk once. First it zeroes the chunk (every slot
free, generation 0, no request). Then it stores the pointer of the chunk
with Release ordering. Every lookup loads the pointer with Acquire. The
token holder sees its own stores and the stores of earlier holders (the
`LvglAccess` contract orders them). A thread without the token reaches a
chunk only through an `Owned` that was minted in that chunk, after the
store. The `Owned` moves to the thread in a way that synchronizes with the
store (as `Send` requires: a channel, a spawn, a lock). The pointer is
therefore visible there. Like the rest of the protocol below, this uses
loads and stores only, without compare-and-swap.

### Kept in sync by LVGL

A registry is useful only if it knows when objects die, whatever deleted
them. lvgl-rust does not wrap every deletion path to find out. It lets
LVGL tell it. With `LV_USE_OBJ_ID 1` and `LV_USE_OBJ_ID_BUILTIN 0` in
`lv_conf.h`, LVGL calls five hook functions that the crate defines
(`base/hook.rs`):

- `lv_obj_t::id` holds the slot index of the object plus one, or 0 when
  the object has no slot. The crate assigns ids when safe code first
  takes a handle. `lv_obj_assign_id` runs at the end of the root
  constructor, before the constructors of the subclasses
  (`lv_obj.c:1519`). It logs the object, so that handlers get no view of it
  while its constructors may run (see
  [Event handlers](event-handlers.md#re-entrancy)).
- `lv_obj_free_id` runs at the end of the destructor of every object, on
  every deletion path. It frees the slot of the object (and advances its
  generation), or it marks the slot dead if an `Owned` still refers to
  the object.

The price is the `id` field that LVGL adds to every object: 4 bytes for
each object, whether or not it has a handle. With the hooks, a handle
stays correct when raw `sys` code, a widget or the screen loading of LVGL
deletes its object. `lv_obj_set_id` is reserved to the crate. Taking a
handle to an object finds its existing slot through `id`, and does not
scan.

### Host objects deleted later (`deferred-delete`)

`Owned::drop` records a request in the registry, which a drop can do
without the LVGL lock. Views-only mode has no registry, and the objects
of classes that a host defines are not the crate's to own. For these
objects, a host embeds a `DeferredLink` in the instance struct of the
class: one pointer, zero as LVGL creates the instance. A `DeferredClass`
for each class holds the queue. A request links the object in, inside a
critical section, without calling LVGL. The drain takes each object out,
then deletes it outside the section, so destructors run as usual. The
destructor of the class removes an object that dies first (its parent was
deleted). This keeps the queue free of dangling objects without a
callback for each object. The queue uses a lock, not atomics, because
loads and stores alone cannot remove an object from the middle of a list.
The crate avoids read-modify-write so as to run on targets without
compare-and-swap.

### The free observer (`free-observer`)

The OBJ_ID free hook already sees every deletion of a tracked object,
whatever its path. With the `free-observer` feature, it also calls one
function that the application installs (`Lvgl::set_free_observer`), with
the handle of the object. There a host releases what it keeps for each
handle (the entry of a client table, events queued for the object). It
needs no event callback for each object, whose descriptor LVGL would
allocate. The observer runs inside the destructor of LVGL. It gets no
`Lvgl`, and entering a session from it fails with `Reentrant`, also when raw
code deletes the object with no session. The crate enters a callback level
around the call of the observer.

Which client may use which object is the policy of the host, not of the
crate. A host hands its clients indices into a table of its own, as in
[Host several clients](../how-to-guides/host-several-clients.md). The
table costs 4 bytes for each object in the host, and it keeps the full
16-bit generation of every handle. Raw handles (`Handle::into_raw`) are
keys for code that you trust, never capabilities. Any number is safe to
look up, but a guessed number can name any tracked object.

## `Owned`, and dropping from any thread

`Owned<W>` is the single owner of an object (or a timer or a group).
Dropping it deletes what it owns. Drop needs no session, so an `Owned`
can live in a struct that any thread drops, at any time. It cannot delete
there, because deleting needs exclusive access. Instead it records a
request that the next session carries out.

The registry must accept that request from a thread that does not hold
the token, on targets with no compare-and-swap. The protocol uses stores
and fences only:

```text
 any thread, no token: Owned::drop          token holder: drain
 ─────────────────────────────────         ───────────────────────────────
 slot.req   = 1          (store)            if any_req (load):
 fence(SeqCst)                                any_req = false     (store)
 any_req    = true       (store)              fence(SeqCst)
                                              for each slot used so far:
                                                act on slot.req   (load)
```

The two SeqCst fences pair. Either the scan of the drain sees `req`, or the
store of the drop to `any_req` comes after the drain cleared it. In the
second case, the next drain looks again. Code without the token writes only
`req`, `any_req` and `ticks`. Every other field is a `Cell` that only the
token holder touches, and the `LvglAccess` contract orders successive
holders. The loom models in `lvgl-rust/src/tests.rs` (`mise run loom`)
explore the interleavings of drops that race the drain (and, with
`growable-registry`, that race the publication of a chunk). Miri runs the
core tests against a Rust model of the LVGL functions that the core calls
(`mise run miri`).

`Owned::delete(self, &mut lv)` deletes at once instead, under the
exclusive access that you already hold, after the same structural checks
as any other deletion.

An `InputScope` uses the same request. It is a registry slot of its own
kind, whose pointer is the `'static` `InputScopeCell` of the scope.
Dropping the scope stores `req` as `Owned::drop` does. The drain reads
the cell to give each device its previous group back, then frees the
slot. The cell is `'static` because the drain reads it after the scope is
gone.

## The drain

The drain carries out everything that was deferred. It runs with the
token held and no callback on the stack. It runs:

- at the start of every session (`Lvgl::enter`);
- in `Lvgl::timer_handler`, before `lv_timer_handler` (so dropped timers
  and objects are gone before timers run) and after it (so requests that
  handlers and timers made do not wait a whole period);
- in `Lvgl::deinit`, before `lv_deinit`.

The drain does its work in this order:

1. the slot requests (dropped `Owned` values and input scopes,
   `delete_later`, `clean_later`);
2. a pending `load_screen_later`;
3. the functions queued with `Lvgl::post`, in the order of posting;
4. with feature `heap`, the frees of the heap blocks that the earlier
   deletions retired.

When nothing is pending, the drain is one
load of `any_req` and a few cheap checks. The benchmark measures a whole
session at 5.3 ns ([measurements](../reference/overhead.md)).

`Obj::delete_later` and `clean_later` are how shared code, event
handlers in particular, delete objects. They run the structural checks
at once, so the caller receives a permanent refusal immediately. They
take a temporary registry slot if the object has none. The crate releases
that slot when the request completes.

## Structural checks

Exclusive access makes deletion safe for Rust references. It does not
make deletion safe for the pointers that LVGL keeps, and LVGL accepts
operations that leave it with pointers to freed memory:

- a display keeps pointers to its three layers and deletes them again in
  `lv_display_delete`;
- LVGL keeps pointers to children of the system layer: the cursor of a
  pointer device (`lv_indev.c:469`, read at `789-791`) and the labels of
  the performance and memory monitors (`lv_sysmon.c:107`);
- widgets keep pointers to some of their children (the label of a text
  area; the header, title, footer and content of a message box);
- widgets find other children by index (the tab bar buttons and pages of
  a tab view; the label of a roller as child 0);
- a tile view casts every child to a tile, and the handlers of a calendar
  header read its parent as the calendar.

The structural checks (`base/structural.rs`) refuse these operations
before they reach LVGL, with `Error::Internal`. Their rules come from the
`[composite.<widget>]` tables of `classes.toml`, which the build
generates into the crate. `parts` names how to find the objects that a
widget points to. `indexed` gives how many levels below a part LVGL finds
objects by position. `closed` marks a widget whose children only its own
API may create. `pinned` marks a widget that must not change parent. The
checks look up parts when they run, so lazily created parts count. The
checks then decide:

| Operation | Refused when |
| --- | --- |
| delete, own | the object is a display layer or a child of the system layer, is or contains a part, is found by index, or sits inside a widget class the tables do not describe |
| clean | the object is a system layer, has parts, contains a part of a widget above it, or its children are counted by index |
| set parent, move to index | as for delete, or the (new) parent is a closed or indexed widget or a system layer; for set parent, also when the object is pinned |
| create | the parent is closed or indexed (a new child would shift or be cast), or a system layer |

LVGL classes inherit their built-in part rules. A custom class
(`custom_class!`) adds no callback and no pointer that LVGL keeps. Its
objects therefore get the rules of the nearest base class that is not a
custom class. The checks find that class through the list of descriptors
that the crate wrote. A class that the host defines is identified by its
exact descriptor, even if it subclasses an LVGL widget. The default
external class policy protects the object and its children. A host may
mark a class `ChildrenOnly` to allow structural edits to its content.
Deleting, cleaning, owning or moving an ancestor still checks the
affected subtree for host-owned objects.

### The system layer

The system layer is the topmost layer of a display, above the screens and
the top layer. LVGL puts the cursor of a pointer device there
(`lv_indev_set_cursor` moves the object, then stores the pointer). It
also puts there the labels of the performance and memory monitors. Raw
code can keep pointers to more of its children, for example a driver that
creates its own cursor. Nothing in an object tells which children LVGL or
raw code points to, so the rule covers all of them:

- safe code cannot delete, own, move or reorder a direct child of the
  system layer (it could be the cursor, which LVGL positions at every
  pointer read);
- safe code cannot clean the system layer;
- safe code creates no direct child in the system layer and moves no
  object into it. Such a child could never be deleted again, because it
  looks like the others. LVGL makes one exception: a dropdown on an
  overlay inside the layer makes LVGL create its list as a direct child
  of the layer (`lv_dropdown.c:610`, `783`). The list is a direct child
  like the others, so safe code cannot delete it, and LVGL deletes it with
  the dropdown;
- objects deeper in the tree belong to the application, because LVGL
  points only to direct children (the cursor object itself can have
  children).

Every safe route to the layer reaches the same checks: `Lvgl::layer_sys`,
`Obj::get_screen` of an object under it, and the `screen` of a display
event whose sender passed it. For that reason the rule sits in the
structural checks, and the crate removes no getter. The top and bottom
layers stay open. The only object that LVGL holds there is the backdrop
of a message box, which `close` and the deletion of the box remove
together.

A host that wants overlays above everything can create them in the top
layer. `DeferredClass` deletions skip this rule, as they skip the part
tables: the host vouches for its objects (see
[Delete host objects later](../how-to-guides/delete-host-objects-later.md)).
The host must therefore not queue the object that a device uses as its
cursor.

### Message boxes

`lv_msgbox_close` deletes the box, or the backdrop that LVGL created on
the top layer for a box without a parent. `ObjMut<MsgBox>::close` checks
the object that LVGL deletes like any other delete, so a host-owned
object inside the box keeps it open. The crate does not wrap
`lv_msgbox_add_close_button`. Its click handler calls `lv_msgbox_close`
from inside LVGL, where nothing can run a check. The box would take a
host-owned object with it. Raw code that uses it owns that risk. Safe
code adds its own button and calls `close`.

### Screen loads that delete

`auto_delete` makes LVGL delete the old screen. Finishing a pending load
first deletes the previous screen when that load asked for it, whatever
the new load asks for. `load_screen` refuses (`Internal` with
`auto_delete`, `Busy` while a load is pending) when the active, loading
or previous screen holds a host-owned object.

The check runs when the caller requests the load, but LVGL deletes later,
after the animation has completed. Host rule: do not put host-owned
objects (a Window, any custom class) in a screen that an animated
`auto_delete` load is going to delete. This includes creating such an
object on `lv_screen_active()` while such a load is pending. The check
cannot see raw code that creates objects there after the check.

### Busy screens

One refusal is temporary. While LVGL loads a screen, it keeps a pointer to
that screen. During an animated load, it also keeps a pointer to the
previous screen. Deleting either screen now would leave the load animation
working on freed memory. Loading the previous screen while `auto_delete` is
set would make LVGL delete it and then load the freed object. These
operations return `Error::Busy`. A deferred request that meets `Busy` stays
pending, and the drain retries it until the load completes. `Owned::delete`
behaves the same way. Every other refusal is permanent: the drain drops the
request (counted as `refused` with feature `debug-counters`), and
`Owned::delete` returns it (`Error::Internal`). This leaves the object
alive and unowned, as a refused drop does.

Related: [Access model](access-model.md),
[Event handlers](event-handlers.md), [Overhead](overhead.md),
[Errors](../reference/errors.md).
