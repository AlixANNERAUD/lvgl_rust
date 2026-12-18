# Overhead

A safe layer over a C library costs something: checks that the C code
does not make, and bookkeeping that it does not need. lvgl-rust is
designed so that the cost is small, fixed and visible. This page
explains where each cost comes from and why it has its size. The numbers
on this page come from
[the overhead measurements](../reference/overhead.md), which
`mise run overhead` regenerates. Read that page for the machine, the
method and the full tables.

## Design principles

- **Access is a type, not a value.** `Session` and `Lvgl` are zero-sized.
  Shared and exclusive access are borrows that the compiler checks. A
  call through a view is the FFI call and nothing else.
- **Static memory, sized at build time.** The handle registry and the
  `post` queue are statics in `.bss`. `LVGL_RUST_HANDLE_SLOTS` and
  `LVGL_RUST_POST_SLOTS` set their sizes. The crate allocates nothing,
  unless you enable feature `heap` and call a function that says so. Even
  then, the block comes from LVGL's own heap.
- **Pay where you use it.** A handle costs a registry slot only when you
  take one. A deferred request costs a drain only when one is pending.
  Diagnostic features cost nothing when they are off.
- **No formatting or panic machinery.** The crate masks indices instead
  of checking their bounds, and it formats numbers without `core::fmt`.
  The size gate checks that the firmware links no `core::fmt`,
  `core::panicking` or `unwrap_failed` symbol. Formatting is opt-in with
  feature `fmt`.

## Time

Host build, release profile, median of 21 samples. The raw calls include
the OBJ_ID hooks, which LVGL runs for every object either way.

| Operation | lvgl-rust | Raw | Where the difference goes |
| --- | ---: | ---: | --- |
| Shared setter through a view | 1.6 ns | 1.7 ns | nowhere: the same call |
| Start and end a session | 5.3 ns | none | atomic loads and stores of the session flags, and a drain with nothing pending |
| Resolve a `Handle<Obj>` | 2.3 ns | none | generation, state and pending-request checks in the registry |
| Resolve a `Handle<Label>` | 3.0 ns | none | the same, plus a class check |
| Event to an `on` handler | 18.6 ns | 16.3 ns | the trampoline: tier bitmask test, callback depth level |
| Event to an `on_boxed` closure | 20.2 ns | 17.6 ns | the same, plus the box's header bookkeeping |
| Create and delete an object | 1295.5 ns | 1131.6 ns | structural checks on creation and deletion, walking the ancestors' composite rules |
| `Owned` dropped, deleted by the drain | 1482.5 ns | 1147.1 ns | the registry slot, the request, a session to drain it, the checks |
| `lv.post(f, data)` run by the drain | 6.9 ns | 1.9 ns | queueing, and a session to drain it |
| `timer_handler` with nothing pending | 23.6 ns | 19.2 ns | a drain before and after `lv_timer_handler` |

The pattern is this: the safe layer adds a few nanoseconds to operations
that are themselves cheap. It adds between about 13 % (149.0 ns over
1136.3 ns) and 29 % (335.5 ns over 1147.1 ns) to creating and deleting
objects, depending on the path. LVGL itself makes these operations
expensive (more than a microsecond here). Rows that drain include the
cost of a whole session for each operation. A real program drains once
for each session, for all pending requests together.

Why each cost is small:

- **Views.** `&Obj` is a pointer to a zero-sized type at the address of
  the object. The generated method passes it straight to LVGL.
- **Sessions.** `Lvgl::enter` checks the session flags, sets one flag and
  runs the drain. With nothing pending, the drain reads `any_req`, the
  pending screen load, the length of the `post` queue and the head of the
  deferred-free list. Dropping the session stores one flag.
- **Handle resolution.** The low 16 bits of the handle, masked, index the
  registry directly (no search). The rest is a few compares on one slot.
  The check for ancestors that are being deleted runs only inside
  callbacks, where it can matter. The crate skips the class check for
  `Handle<Obj>`.
- **Views from getters.** Inside callbacks, a getter that returns an
  object also reads the construction log. The read is one load when the
  log is empty. It is a scan of at most 8 pointers when the log is not
  empty. Outside callbacks, the
  getter empties the log with one store instead. The log takes 36 B of
  `.bss` on 32-bit targets, with handles and in views-only mode.
- **Trampolines.** The closure is zero-sized. The crate stores its 4
  bytes of data by value in LVGL's user data. The trampoline therefore
  loads nothing extra. The shared part (the tier mask and the depth
  counter) is one non-generic function.
- **Structural checks.** They walk up from the object. For each ancestor,
  they test its class against the composite tables. They find parts by
  calling the getters of LVGL. The walk is proportional to the depth of
  the tree, not to its size, and it runs only for operations that change
  the tree. This is the price of refusing operations that would leave
  LVGL with dangling pointers (see [Object lifetime](object-lifetime.md)).

## Memory

### Fixed costs, on 32-bit targets

| Item | Cost |
| --- | --- |
| Handle registry | 8·N + 24 B of `.bss` (280 B for the default N = 32); 8 B in views-only mode |
| Construction log | 36 B of `.bss`, in every mode (`base/construction.rs`) |
| Custom class list | 4 B of `.bss`, in every mode (`custom_class.rs`) |
| Each custom class (`custom_class!`) | 72 B of `.bss`: 16 words for the class descriptor and 2 pointers |
| `post` queue | 8·P + 4 B of `.bss` (36 B for the default P = 4) |
| Debug counters (feature `debug-counters`) | 8 B of `.bss` |
| Deferred-free list (feature `heap`) | 4 B of `.bss` |
| `.data` | none |

The size gate builds firmware for `thumbv6m-none-eabi` and
`riscv32imc-unknown-none-elf`. It checks exactly the registry, the
construction log, the custom class list, the `post` queue and the debug
counters. It also checks that there is no `.data`. These values therefore
cannot drift unnoticed. Its firmware enables no `heap` and defines no
custom class, so the check does not cover the deferred-free list and the
class descriptors.

### Per-object and per-item costs

| Item | Cost |
| --- | --- |
| Each LVGL object | 4 B for `lv_obj_t::id` (`LV_USE_OBJ_ID`), whether or not it has a handle, in every mode: views-only mode needs the OBJ_ID hooks too |
| Each object, timer or group with a handle | one registry slot, no heap |
| `on`, `on_with`, `on_fn`, `on_static` handlers | LVGL's event descriptor only, as for a raw callback |
| `on_boxed` (feature `heap`) | one LVGL heap block: 8 B header, then the closure |
| `timer_boxed` (feature `heap`) | one LVGL heap block: 4 B header, then the closure |
| `set_src_owned`, `set_src_buffer` (feature `heap`) | one LVGL heap block: 4 B header, then the image |
| `Handle<W>`, `Owned<W>`, and their `Option` | 4 B |
| `ObjMut<'_, W>`, views | one pointer |
| `Session`, `Lvgl` | 0 B |

LVGL's allocator adds its own header to each heap block.

### Code

The table shows the firmware of the size gate: size profile, no LTO, the
whole image including LVGL.

| Target | Configuration | Crate code | Firmware text | Crate share |
| --- | --- | ---: | ---: | ---: |
| `thumbv6m-none-eabi` | 16 handle slots | 5182 B | 245408 B | 2.1 % |
| `thumbv6m-none-eabi` | views only | 3070 B | 242744 B | 1.3 % |
| `riscv32imc-unknown-none-elf` | 16 handle slots | 6478 B | 269972 B | 2.4 % |
| `riscv32imc-unknown-none-elf` | views only | 3756 B | 266768 B | 1.4 % |

A budget limits the crate code on each target (5184 B and 3072 B on
thumbv6m, 6496 B and 3776 B on riscv32imc, with and without handles).
`mise run size-gate` checks the budgets in CI. A change that needs more code
raises the budget in the same change, with the reason. Generated wrappers
are `#[inline]`. A wrapper that you call compiles to the FFI call that it
wraps, plus any argument conversion. A wrapper that you do not call costs
nothing.

### The embedded-graphics adapter

`DrawTargetFlush` (feature `embedded-graphics`) is a generic type, so its
code exists only for the colors and targets that the application uses. The
feature also adds a small fixed work to each flush of every display,
whatever its driver: the flush trampoline reads the raw offset of the
display and computes the position of the area in the buffer, and
`FlushRequest` holds two more fields. The size gate includes this work,
because its `display` baseline is built without the feature. In the
firmware of the size gate, with a display and an `Rgb565` target that
discards its pixels, the feature adds 1694 B of crate code on
`thumbv6m-none-eabi` and 1712 B on `riscv32imc-unknown-none-elf`, and no
crate `.bss`. The
adapter itself takes 16 B on 32-bit targets, plus the target, in the cell
of the display. On the host, a refresh of a whole screen of 8192 pixels
takes 0.86 ns more for each pixel than a hand-written driver that copies
the bytes, because the adapter decodes each pixel and passes it to the
target through an iterator. The row for the display turned by 90 degrees
compares the adapter with a slow baseline: the hand-written driver copies
one pixel at a time. See the measurements of
[the size](../reference/overhead.md#cost-of-the-embedded-graphics-adapter)
and of
[the time](../reference/overhead.md#display-refresh-through-the-embedded-graphics-adapter).

## What is not counted, and caveats

- Host timings depend on the machine. The reference page was measured in
  a virtual machine, where results move by tens of nanoseconds between
  runs for the operations that create objects. Compare the two columns of
  one run. Do not compare runs on different machines.
- The event rows depend on where the linker places the
  code. A build of the benchmark with feature `embedded-graphics` moved
  them by 1 to 2 ns, with the same instructions at other addresses. A
  difference of about 2 ns in these rows is within this effect.
- Embedded sizes are without LTO, so that the symbols of the crate stay
  separate and countable. With LTO, the linker removes code that a
  program does not call.
- LVGL's own costs (its heap, its object sizes, its rendering) are the
  same with or without lvgl-rust. The exception is the 4-byte `id` per
  object, which exists in every mode.

## Regenerating the numbers

`mise run overhead` runs the benchmark (`lvgl-rust/benches/overhead.rs`,
release profile, feature `heap`, the vendored `lvgl-rust/conf/lv_conf.h`),
the benchmark of the embedded-graphics adapter
(`lvgl-rust/benches/overhead_adapter.rs`, feature `embedded-graphics`) and
then the size gate. It rewrites
[`documentation/reference/overhead.md`](../reference/overhead.md). It is
not part of CI, because host timings vary between machines. The size gate
is part of CI, so CI checks the memory numbers on every change. Without
the cross C toolchains (`mise bootstrap packages apply`), the script
takes the sizes of the crate from the size-gate job of CI and says so on
the page.

Related: [Reduce the footprint](../how-to-guides/reduce-the-footprint.md),
[Features](../reference/features.md),
[Build configuration](../reference/build-configuration.md).
