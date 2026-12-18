# Host-owned object identity

Goal: give some objects an identity that the host defines (an integer
that a guest or another process can hold). The setup needs no handle
registry. Objects that never get an identity cost nothing.

Handles ([Host several clients](host-several-clients.md)) cost one
registry slot for each tracked object. A board with a few hundred
kilobytes of RAM may not want that cost. Then use borrowed views for
native code, and the 4 B word that LVGL already gives each object when
`LV_USE_OBJ_ID` is on.

## Steps

1. Select views-only mode with the `views-only` feature of `lvgl-rust`
   (or `LVGL_RUST_HANDLE_SLOTS=0`). Enable the `host-object-ids` feature.
   The crate then defines `lv_obj_assign_id` only. It logs the start of
   each construction, then calls your `lvgl_rust_host_assign_id`. Without
   `host-object-ids`, the crate defines all five hooks, and your
   definitions fail at link time.
2. In `lv_conf.h`, set `LV_USE_OBJ_ID 1`, `LV_OBJ_ID_AUTO_ASSIGN 1` and
   `LV_USE_OBJ_ID_BUILTIN 0`. Views-only mode needs these three lines
   with or without `host-object-ids`. The build fails without them.
   LVGL calls `lv_obj_free_id` from the destructor only with
   `LV_OBJ_ID_AUTO_ASSIGN 1`.
3. Define `lvgl_rust_host_assign_id`, `lv_obj_free_id`, `lv_obj_set_id`,
   `lv_obj_id_compare` and `lv_obj_stringify_id` with `#[unsafe(no_mangle)]`.
   Do not define `lv_obj_assign_id`: the crate does. LVGL calls it at the
   start of every construction. The crate logs that construction before
   it calls your function. You cannot skip the log. Therefore an event
   handler never gets a view of an object whose constructors still run
   (see [Event handlers](../explanation/event-handlers.md#re-entrancy)).
   The signature of `lvgl_rust_host_assign_id` is the signature of
   `lv_obj_assign_id` (`unsafe extern "C" fn(*const lv_obj_class_t, *mut
   lv_obj_t)`, no result). It gives the new object its id, if the host
   wants an id at creation. It runs inside the root constructor, before
   the subclass constructors. The object is incomplete, so write only its
   `id` field and call no LVGL function on it. The crate calls it inside a
   callback level: `Lvgl::enter` fails there, also when raw code creates
   the object with no session. The test host leaves it empty (it only tries
   `Lvgl::enter`) and gives ids later.
   `lv_obj_free_id` runs at the end of the destructor of every object. It
   runs on every deletion path (`delete`, the deletion of a parent,
   `clean`, a deleted screen, `Lvgl::deinit`). The memory of the object
   and its `id` are still valid then.
4. Keep the table that names your objects as a sorted array of
   `(id, pointer)` pairs, allocated to its exact size. Binary search gives
   lookups in O(log n). The table costs 8 B per named object on 32-bit
   targets, and nothing for the other objects.
5. Write the `id` field from one function only. That function also
   updates the table. Remove entries in `lv_obj_free_id`, keyed by
   pointer. Read the `id` of the object, find it in the table, and compare
   the stored pointer before you remove the entry. Then an identical
   number that belongs to another table stays.

## Pitfalls

- `lv_obj_free_id` runs inside the destructor of LVGL, from the code that
  deletes the object. Shrinking the table there (`shrink_to_fit`, a
  `realloc`) calls your allocator from that frame. The allocator must not
  wait for a lock that this frame may hold. An allocator that shrinks in
  place never moves the table, so it never needs more memory to free some.

- Never dereference an `id` as a pointer. Never pass an `id` that a guest
  supplied to `lv_obj_find_by_id`: with a null root it searches every
  object, whatever table the object belongs to.
- Issue identifiers from a counter that is never reset, and fail creations
  when it runs out. Then an address that LVGL reuses after a deletion
  never carries an old identity.
- A build uses either the registry (`lvgl-rust` stores slot indices in the
  `id` field and defines the hooks) or this setup. Two definitions of the
  hooks fail at link time. The feature `host-object-ids` has no effect with
  handles: `lvgl-rust` then defines the hooks.
- A host that built in views-only mode before this requirement and defined
  the five hooks must enable `host-object-ids` now. Without it, the crate
  defines the same symbols and the link fails. With it, rename the
  `lv_obj_assign_id` of the host to `lvgl_rust_host_assign_id`: the crate
  defines `lv_obj_assign_id`, and the link fails on a second definition. A
  Rust host that calls `lvgl_rust::construction_started` gets the compile
  error "cannot find function `construction_started` in crate
  `lvgl_rust`". Remove the call, because the crate makes it.
- The ids of LVGL itself (`LV_USE_OBJ_ID_BUILTIN 1`) are not available in
  this mode. See [Configure LVGL](configure-lvgl.md).

`lvgl-rust/tests/host_object_ids.rs` is a complete host.
