# Delete host objects later

Goal: let the owner type of an object of your own LVGL class (a window, an
application logo) delete the object when the owner is dropped. The
deletion works from any thread. It needs no LVGL lock and no handle
registry.

The `Drop` of an owner often runs while another task holds the LVGL lock.
For example, that task is suspended at an `.await` on the same
single-threaded executor. Waiting for the lock there causes a deadlock.
`Owned<W>` solves this with the registry. The `deferred-delete` feature
solves it for host classes, in views-only mode too. The drop queues the
object. The next drain
([`Lvgl::enter`, `Lvgl::timer_handler`](../reference/api-overview.md#deferred-work))
deletes it.

## Steps

1. Enable the `deferred-delete` feature of `lvgl-rust`. Link a
   [`critical-section`](https://docs.rs/critical-section) implementation
   in the final binary. Use the `std` feature of `critical-section` on a
   host. On a target, use the implementation of your HAL or OS. The queues
   use it instead of atomics, so they work on targets without
   compare-and-swap (`thumbv6m`, `riscv32imc`).
2. Add a `DeferredLink` to the instance struct of your class. Give the
   class its size:

   ```rust
   #[repr(C)]
   struct Window {
       obj: lv_obj_t,
       link: DeferredLink,
   }
   // In the class descriptor: instance_size = size_of::<Window>().
   ```

   LVGL zeroes every new instance. Zero is the "not queued" value of the
   link. Nothing else may write the link.
3. Declare one `DeferredClass` per class, in a `static`:

   ```rust
   // SAFETY: only `Window`s are given to WINDOWS, and their `link` is used
   // through WINDOWS only.
   static WINDOWS: DeferredClass = unsafe { DeferredClass::new(offset_of!(Window, link)) };
   ```
4. In the destructor of the class (`destructor_cb`), call
   `WINDOWS.forget(obj)`. LVGL runs the destructor on every deletion path
   (a deletion, the deletion of the parent, `clean`, a screen deleted by
   a load, `lv_deinit`). Therefore an object that dies before the drain
   leaves its queue, and the queue never keeps a freed object.
5. In the `Drop` of the owner, call `WINDOWS.request_delete(obj)`. It
   needs no session, allocates nothing and calls no LVGL function. A
   second request for the same object does nothing.
6. If the owner already has exclusive access (`&mut Lvgl`), it can delete
   the object at once with `WINDOWS.delete_now(&mut lv, obj)`. This call
   makes the same checks as the drain.

`lvgl-rust/tests/deferred_delete.rs` is a complete host class, with an
owner dropped without a session and on another thread.

## What the drain does

The drain deletes the queued objects first, before the requests of the
crate itself. It takes each object out of its queue inside the critical
section. Then it calls `lv_obj_delete` outside the critical section. The
destructors run as for any deletion. They are your destructor and the
OBJ_ID free hook of LVGL. The free observer and a host id table rely on
that hook. If a screen is being loaded, the drain queues it again for the
next drain. The drain refuses a display layer (counted in `refused` with
`debug-counters`). Objects queued while the drain runs wait for the next
drain. The drain does not apply the rule for children of the system layer
(the cursor of a pointer device, the labels of the monitors). Never queue
an object that LVGL still points to.

## Pitfalls

- `request_delete` needs a live object. Its memory must not be freed before
  the call returns. If the LVGL side can delete the object while its owner
  lives on another thread (for example, with its parent), let the
  destructor tell the owner. Do this inside `critical_section::with`. Then
  check that flag in the `Drop` of the owner, inside its own
  `critical_section::with`, before the request (critical sections nest).
  The crate ignores a request that arrives while the object is being
  deleted, before its memory is freed.
- Use the same `DeferredClass` for every call about an object. A subclass
  of your class keeps the link at the same offset, so its objects can use
  the `DeferredClass` of the base class.
- Do not call `request_delete` from an interrupt handler, unless your
  critical-section implementation masks interrupts.
- After `Lvgl::deinit` starts, requests and `forget` touch nothing. LVGL
  frees every object, and owners that you drop later hold freed pointers.

## Costs

The link costs one pointer per object of a participating class. The
`DeferredClass` costs four pointers per class (16 B on 32-bit targets).
The chain head costs a pointer and a flag in the `.bss` of the crate (5 B
on 32-bit targets once LLVM splits it, 8 B otherwise). The code costs
about 440 to 500 B on `thumbv6m` and 630 to 700 B on `riscv32imc`. The
size gate measures these values
([Overhead measurements](../reference/overhead.md)).

Queues are first in, first out. A request appends at the end. Inside the
critical section, a drain counts each queue once, and the removal of an
object from the middle of a queue walks the queue. Therefore keep queues
short when the critical section masks interrupts.
