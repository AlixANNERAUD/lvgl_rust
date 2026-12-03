# Host-owned object identity

Goal: give some objects a host-defined identity (an integer a guest or
another process can hold) without a handle registry, at no cost for the
objects that never get one.

Handles ([Host several clients](host-several-clients.md)) cost a registry
slot per tracked object. On a board with a few hundred kilobytes of RAM you
may want none of that: borrowed views for native code, and one 4 B word per
object that LVGL already has when `LV_USE_OBJ_ID` is on.

## Steps

1. Select views-only mode with the `views-only` feature of `lvgl-rust`
   (or `LVGL_RUST_HANDLE_SLOTS=0`), and enable the `host-object-ids`
   feature. The crate then defines `lv_obj_assign_id` only: it logs the
   start of each construction, then calls your `lvgl_rust_host_assign_id`.
   Without `host-object-ids`, the crate defines all five hooks and your
   definitions fail at link time.
2. In `lv_conf.h`, set `LV_USE_OBJ_ID 1`, `LV_OBJ_ID_AUTO_ASSIGN 1` and
   `LV_USE_OBJ_ID_BUILTIN 0`. Views-only mode needs these three lines
   with or without `host-object-ids`: the build fails without them.
   LVGL calls `lv_obj_free_id` from the destructor only with
   `LV_OBJ_ID_AUTO_ASSIGN 1`.
3. Define `lvgl_rust_host_assign_id`, `lv_obj_free_id`, `lv_obj_set_id`,
   `lv_obj_id_compare` and `lv_obj_stringify_id` with `#[unsafe(no_mangle)]`.
   Do not define `lv_obj_assign_id`: the crate does. LVGL calls it at the
   start of every construction, and the crate logs that construction before
   it calls your function. You cannot skip the log, so an event handler
   never gets a view of an object whose constructors still run (see
   [Event handlers](../explanation/event-handlers.md#re-entrancy)).
   The signature of `lvgl_rust_host_assign_id` is the one of
   `lv_obj_assign_id` (`unsafe extern "C" fn(*const lv_obj_class_t, *mut
   lv_obj_t)`, no result). It gives the new object its id, if the host
   wants one at creation. It runs inside the root constructor, before the
   subclass constructors: the object is incomplete, so write only its `id`
   field and call no LVGL function on it. The test host leaves it empty and gives ids
   later.
   `lv_obj_free_id` runs at the end of the destructor of every object, on
   every deletion path (`delete`, a parent's deletion, `clean`, a deleted
   screen, `Lvgl::deinit`), while the object's memory and its `id` are still
   valid.
4. Keep the table that names your objects as a sorted array of
   `(id, pointer)` pairs, allocated to its exact size. Binary search gives
   lookups in O(log n) and costs 8 B per named object on 32-bit targets,
   nothing for the others.
5. Write the `id` field from one function only, which also updates the table.
   Remove entries in `lv_obj_free_id`, keyed by pointer: read the object's
   `id`, find it, and compare the stored pointer before removing, so an
   identical number held for another table is left alone.

## Pitfalls

- `lv_obj_free_id` runs inside LVGL's destructor, from the code that
  deletes the object. Shrinking the table there (`shrink_to_fit`, a
  `realloc`) calls your allocator from that frame: it must not wait for a
  lock that frame may hold. An allocator that shrinks in place never
  moves the table, so it never needs more memory to free some.

- Never dereference an `id` as a pointer, and never pass an `id` a guest
  supplied to `lv_obj_find_by_id`: with a null root it searches every
  object, whatever table it belongs to.
- Issue identifiers from a counter that is never reset, and fail creations
  when it runs out. An address LVGL reuses after a deletion then never
  carries an old identity.
- A build either uses the registry (`lvgl-rust` stores slot indices in the
  `id` field and defines the hooks) or this setup. Two definitions of the
  hooks fail at link time. The feature `host-object-ids` has no effect with
  handles: `lvgl-rust` then defines the hooks.
- A host that built in views-only mode before this requirement and defined
  the five hooks must enable `host-object-ids` now. Without it, the crate
  defines the same symbols and the link fails. With it, rename the host's
  `lv_obj_assign_id` to `lvgl_rust_host_assign_id`: the crate defines
  `lv_obj_assign_id`, and the link fails on a second definition. A Rust host
  that calls `lvgl_rust::construction_started` gets the compile error
  "cannot find function `construction_started` in crate `lvgl_rust`": remove
  the call, the crate makes it.
- LVGL's own ids (`LV_USE_OBJ_ID_BUILTIN 1`) are not available in this mode.
  See [Configure LVGL](configure-lvgl.md).

`lvgl-rust/tests/host_object_ids.rs` is a complete host.
