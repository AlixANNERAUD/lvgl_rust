# Errors

`lvgl_rust::Error` is the error type of every fallible operation of
`lvgl-rust`. It is a `#[repr(u8)]`, `#[non_exhaustive]` enum of 1 byte. It
implements `Copy`, `Eq`, `Hash` and `Debug`. With feature `fmt`, it
implements `Display` and `core::error::Error`. With `defmt`, it implements
`defmt::Format`.

Event handlers may return `Result<(), Error>`. LVGL has no way to report
the error, so the error is dropped.

## Variants

| Variant | Meaning | `Display` (feature `fmt`) |
| --- | --- | --- |
| `Dead` | The object or resource was deleted, or is about to be. | the object was deleted |
| `RegistryFull` | No handle slot is left (`LVGL_RUST_HANDLE_SLOTS`, or 65,535 slots with `growable-registry`). | no registry slot is left |
| `OutOfMemory` | LVGL could not allocate memory, or a growable registry could not allocate a chunk. | LVGL could not allocate memory (out of memory with `growable-registry`) |
| `InvalidArg` | An argument is out of range or would make LVGL's state inconsistent. | invalid argument |
| `Busy` | LVGL still uses the object, a queue is full, or a free observer is already installed. Retrying later can succeed, except for an installed free observer, which the caller must remove first (`take_free_observer`). | LVGL still uses it, a queue is full, or a free observer is installed |
| `Internal` | LVGL keeps pointers to the object (a display layer, a part of a widget), so the crate refuses the operation. | LVGL keeps pointers to it: refused |
| `Reentrant` | LVGL is already initialised, or a session or a callback is active. | LVGL is already initialized, or a session or callback is active |
| `NotInitialized` | LVGL is not initialised, or was deinitialised. | LVGL is not initialized |
| `AlreadyOwned` | The object already has an owner, or a driver cell or draw buffer is in use. | already owned |
| `TooSmall` | A buffer is too small. | buffer too small |
| `Untracked` | A group that raw code created. The registry does not track it, so the crate cannot keep it to use later. | not tracked by the registry |

## Dead

A handle resolves to `Dead` in these cases:

- Its object was deleted by any path.
- Its deletion is pending (its `Owned` was dropped, or `delete_later` was
  requested).
- The class of the object is not the type of the handle.
- Inside callbacks, the object or an ancestor is being deleted.

| Returned by | Action |
| --- | --- |
| `Handle::get`, `Handle::get_mut`, `Owned::get`, `Owned::get_mut` | Drop the handle; recreate the object if it is still needed. |
| Calls that take a `Handle`: `ObjMut::set_parent`, `Lvgl::load_screen`, `Lvgl::load_screen_later`, `Handle<Group>::add_obj`, `Indev::set_group`, `ObjMut<TileView>::set_tile`, `ObjMut<Keyboard>::set_textarea`, generated exclusive calls taking another object | as above |
| `Handle<Timer>::pause`, `resume`, `set_period`, `set_repeat_count`, `ready`, `reset` | The timer was deleted (dropped `Owned<Timer>`, `TimerCtx::delete_later`). |
| `Handle<Group>` methods, `Handle<Group>::get` | The group was deleted. |
| `InputScope::start`, `InputScope::start_owned` | The scope's group was deleted. |
| `ObjMut::set_parent_to` | The selector returned `None`. |
| `DisplaySub::remove` | The display of the subscription was deleted (LVGL removed the handler then), or the `Display` passed is another display. Each display has an identifier that no later display takes, so a display created in the same cell is not mistaken for it. |
| `Obj::send_event`, `ObjMut::send_event` | A handler deleted the object during the send. `ObjMut::send_event` consumes the access, so nothing refers to the object any more. |
| `Component::delete` | The root is already gone. |

`Handle::downcast` returns `None` instead.

## RegistryFull

| Returned by | Action |
| --- | --- |
| `WidgetExt::handle`, `WidgetExt::own`, `create_owned`, `Lvgl::create_screen` | Raise `LVGL_RUST_HANDLE_SLOTS`, or drop handles of objects no longer needed (the crate frees a slot when its object is deleted and, for an owned object, when its `Owned` is dropped). |
| `Obj::delete_later`, `Obj::clean_later` (object without a slot) | as above |
| `Obj::on_removable`, `Obj::subscribe_owned`, `ObjMut<Keyboard>::set_textarea` | as above |
| `Lvgl::timer`, `Lvgl::timer_boxed`, `Lvgl::create_group`, `InputScope::start`, `InputScope::start_owned` | as above |

With feature `growable-registry`, these calls take a slot from a new chunk
instead. They return `RegistryFull` only when 65,535 slots are in use (the
limit of the 16-bit index in a handle). A failed allocation of the chunk
gives `OutOfMemory` (below).

## OutOfMemory

| Returned by | Action |
| --- | --- |
| `Obj::create`, `<Widget>::create`, `create_owned`, `Lvgl::create_screen`, `TileView::create` | Free objects or raise the heap of LVGL (`LV_MEM_SIZE` with the built-in allocator). `TileView::create` can also fail after it created the tile view. The tile view then stays in the parent without a scroll handler. |
| `Obj::on*` registrations, `Obj::subscribe`, `subscribe_owned`, `observe`, `observe_obj`, `bind_value`, `bind_checked`, `bind_text` | as above |
| `Obj::on_boxed`, `Lvgl::timer_boxed`, `set_src_owned`, `set_src_buffer`, `Display::create_boxed`, `Display::on`, `on_with`, `on_boxed`, `Indev::create_boxed`, `create_button_boxed` | as above |
| `Lvgl::timer`, `Lvgl::create_group`, `ObjMut::animate`, `Display::create`, `Indev::create`, `Indev::create_button`, `Chart::add_series` | as above |
| Every call listed under [RegistryFull](#registryfull), with `growable-registry` | Every slot is in use and the global allocator returned null for the next chunk (as many slots as the registry has, 8 B each on 32-bit targets). Nothing is taken: the object, timer or group is left as it was (a new timer or group is deleted again). Free memory, or drop handles to free slots. |
| `ObjMut::set_grid_dsc_array` | The crate could not store a template, so it does not set the layout. |
| `Label::set_text_str`, `Label::set_text_fmt` | The label is left empty. |

## InvalidArg

| Returned by | Condition |
| --- | --- |
| `ObjMut::set_parent`, `set_parent_to` | A cycle (the new parent is the object or a descendant), or the object is a screen. |
| `ObjMut::move_to_index` | The object is a screen. |
| `CustomClass::create_with`, `create_owned_with` and the `create` functions of a class with state | At the first creation of an object of the class, the total size is larger than 65,535 bytes (LVGL's 16-bit `instance_size`). The total is the instance of the base class, plus the alignment slack of the state, plus the state. The instance is aligned for the state if the state is aligned at most to a pointer, else rounded up to a multiple of the pointer size. The slack is `alignment - pointer size` bytes, and 0 for a state aligned at most to a pointer. The states are dropped. |
| `ObjMut::load_screen`, `Lvgl::load_screen` | The object has a parent. |
| `Obj::on`, `on_with`, `on_fn`, `on_static`, `on_removable`, `on_boxed` | A code that handlers never receive (`handler_allowed` is false). |
| `Label::set_text_str`, `Label::set_text_fmt` | A NUL byte in the text. |
| `ObjMut::set_layout`, `set_style_layout`, `StyleMut::set_layout` | `LV_LAYOUT_GRID` (use `ObjMut::set_grid_dsc_array`). |
| `ObjMut::remove_local_style_prop` | A grid template property. |
| `ObjMut::set_grid_cell`, `set_style_grid_cell_column_span`, `set_style_grid_cell_row_span`, `StyleMut::set_grid_cell_column_span`, `set_grid_cell_row_span` | A span above `GridTemplate::MAX_SPAN` (65,535). |
| `ButtonMatrix::set_ctrl_map` | Fewer entries than buttons in the current map. |
| `Obj::set_user_flag`, `get_user_flag` | A bit number of 4 or more. LVGL checks it only with `LV_USE_CHECK_ARG`, and shifts an `int` by `bit + 4`. |
| `Lvgl::palette_main`, `palette_lighten`, `palette_darken` | `Palette::LAST` or `Palette::NONE`, or a level outside `1..=5` (`palette_lighten`) or `1..=4` (`palette_darken`). LVGL checks them only with `LV_USE_CHECK_ARG`, and indexes static tables with them. |
| `Scale::set_range`, `set_min_value`, `set_max_value` | Minimum equal to maximum. |
| `ObjMut<Calendar>::set_month_shown`, `set_shown_month` | A month outside `1..=12`. |
| `Chart` series calls | A series of another chart, or already removed. |
| `Chart::set_point_count` | Point arrays that would not fit in the address space. |
| `Chart::set_series_values2` | Arrays of different lengths. |
| `Table::set_row_count`, `set_column_count` | 0, or more than `TABLE_CELL_LIMIT` cells. |
| `Table` cell setters | A cell that would grow the table past `TABLE_CELL_LIMIT`. |
| `Table` cell getters | A cell outside the table. |
| `ObjMut<TileView>::set_tile` | Not one of this tile view's tiles. |
| `ImageBuffer::new`, `set_src_buffer` | Data shorter than the palette and the rows, or a stride shorter than a row. |
| `set_src_owned`, `set_src_buffer` | LVGL refused the image (it then shows nothing). |
| `Display::create`, `Display::create_boxed` | A zero size, a size above `LV_COORD_MAX`, a buffer too small for the render mode (one line in partial mode, the screen otherwise), or a default color format that `Flush::accepts_format` of the driver refuses. The display is deleted and the driver is dropped. |
| `Display::set_resolution`, `set_rotation`, `set_color_format`, `set_render_mode` | A zero size, sizes that would wrap LVGL's 32-bit size arithmetic, or a color format that `Flush::accepts_format` of the driver refuses. The format that the display would have after the change counts: for a display whose format raw code set to a refused one, every change fails. The general way out is a raw `lv_display_set_color_format` to an accepted format whose pixels the draw buffers hold (the raw call checks no size); `set_color_format` works only if `DisplayFormat` names that format and the buffers fit it. The display keeps its old geometry. |
| `Display::set_tile_count` | Outside `1..=255`, or above the draw buffer size in bytes. |
| `Indev::create`, `Indev::create_boxed` | `IndevKind::Button` (use `create_button`, which takes the points). |

`const fn` assertions check constant data (`ConstStyle`, `ImageDsc`,
`button_map!`, `KeyboardMap`, `grid_template!`, `Track`, `scale_labels!`,
`GradDsc`, `TransitionDsc`) instead. A wrong shape is a compile
error in a `static` and a panic elsewhere.

## Busy

| Returned by | Condition | Action |
| --- | --- | --- |
| `ObjMut::delete` | The object is a screen being loaded, or the previous screen of an animated load. | Retry after the load, or use `delete_later`, which the drain retries. |
| `Owned::delete` | as above | The request stays pending and is retried at each drain. |
| `ObjMut::load_screen`, `Lvgl::load_screen` | The screen is the previous screen of an animated load, or another load is pending and a screen that it involves (active, loading or previous) holds host-owned objects. Finishing the pending load first can delete a host-owned object. | Retry once the load completes. |
| `ObjMut<MsgBox>::close` | The message box, or the backdrop LVGL made for it, is a screen being loaded. | Retry after the load. |
| `Lvgl::post` | The queue is full (`LVGL_RUST_POST_SLOTS`, default 4). | Raise `LVGL_RUST_POST_SLOTS`, or retry after the next drain. |
| `Obj::on*`, `Obj::subscribe`, `subscribe_owned`, `observe_obj` | Called from a callback on an object LVGL is sending an event to. | Register outside the handler, or post the registration with `Lvgl::post`. |
| `Display::try_delete` | A flush is pending. The `Display` is returned with the error. | Complete the flush (`FlushDone`), then retry. |
| `Lvgl::set_free_observer` | An observer is installed already (`free-observer`). | To replace it, remove it first with `take_free_observer`. |

`delete_later`, `clean_later` and dropped `Owned`s never return `Busy`.
The drain retries them.

## Internal

The structural checks refuse these calls ([API overview](api-overview.md#exclusive-access-to-an-object-objmut)).
Structural edits can also fail when they would delete, own or move an object
whose class the embedding host manages.

| Returned by | Condition |
| --- | --- |
| `ObjMut::delete`, `Obj::delete_later` | The object is a display layer or a direct child of the system layer, a part of a widget or contains one, an object a widget finds by index, or inside a widget class the part tables do not list. |
| `ObjMut::clean`, `Obj::clean_later` | The object is a system layer, has parts, contains a part of a widget above it, has children a widget counts, or is inside an unknown widget. |
| `Owned::delete` | As for `delete`, for an object raw code moved there (safe code cannot). The crate releases the object, alive and unowned, as it does for a refused drop. |
| `WidgetExt::own`, `create_owned` | As for `delete`. |
| `ObjMut::set_parent`, `set_parent_to`, `move_to_index` | The object is a layer, protected as for `delete`, or pinned (a calendar header); or the new parent does not accept children (a closed or indexed widget, a part whose children are counted, a system layer). |
| `Obj::create`, `<Widget>::create`, `TileView::create`, `CustomClass::create` | The parent does not accept children (for example a tile view: use `add_tile`, or a system layer). |
| `ObjMut::load_screen`, `Lvgl::load_screen` | The object is a display layer; or `auto_delete` is set and the active, loading or previous screen holds host-owned objects. |
| `ObjMut<MsgBox>::close` | As for `delete`, for the object LVGL deletes: the box, or the backdrop it made on the top layer for a box without a parent. A host-owned object anywhere inside refuses the call, and nothing is deleted. |
| `Label::set_text_static` | The label belongs to a textarea. |
| `TileView::create` | LVGL's tile view has no handler to wrap (not expected with LVGL 9.6). |

When the drain finds a permanent refusal of a deferred request
(`delete_later`, `clean_later`, a dropped `Owned`), it drops the request and
leaves the object alive. With `debug-counters`, the crate counts these as
`refused`. It does not count a refusal that `Owned::delete` returns, because
the caller sees it.

## Reentrant and NotInitialized

| Returned by | `Reentrant` | `NotInitialized` |
| --- | --- | --- |
| `init` | LVGL is already initialised, or a session or a callback is active. | After `Lvgl::deinit`. |
| `Lvgl::enter` | A session is active, or a callback is running (a recursive lock). A callback is an event, query or display handler, a timer or animation callback, a subject observer, an event, query or draw function of a custom class, the drop of a class state, the drop of a display driver or of an input reader (in `Display::try_delete` and `Indev::delete`), `Flush::flush`, `Read::read`, the free observer, a waker woken by the deletion of an object with an event queue, the drop of a boxed handler closure (by a deletion or by `DisplaySub::remove`), the drop of a boxed timer closure, or `lvgl_rust_host_assign_id`. The tick source, the allocator and a `ColorFilter` are not callbacks of the crate: they must not start a session. | Before `init`, or after `Lvgl::deinit`. |

`next_event` returns `None` with the guard when `Lvgl::enter` fails.

## AlreadyOwned

| Returned by | Condition |
| --- | --- |
| `WidgetExt::own`, `create_owned` | The object already has an `Owned`. |
| `Display::create` | The `DisplayCell` is in use, a draw buffer is in use, or both buffers are the same. |
| `Display::create_boxed` | A draw buffer is in use, or both buffers are the same. |
| `Indev::create`, `Indev::create_button` | The `IndevCell` is in use. |
| `InputScope::start`, `InputScope::start_owned` | The `InputScopeCell` is in use: its scope did not end yet, or was dropped and the drain did not run since. |

A cell or buffer is released when its display or device is deleted
(`Display::try_delete`, `Indev::delete`). If you drop a `Display` or `Indev`
without deleting it, the cell or buffer stays claimed.

## TooSmall

| Returned by | Condition |
| --- | --- |
| `*_into` getters (`Label::get_text_into`, `Table::get_cell_value_into`, ...) | The text does not fit in the buffer with its NUL. |
| `Display::set_resolution`, `set_rotation`, `set_color_format`, `set_render_mode` | The draw buffers cannot hold what LVGL would then render: a row in partial mode, the whole screen in full and direct modes. |
| `InputScope::start`, `InputScope::start_owned` | More devices are selected than the `InputScopeCell` holds. |
| `CustomClass::create`, `create_owned`, `create_with`, `create_owned_with` | At the first creation of an object of the class: LVGL's class descriptor (`lv_obj_class_t`) is larger than the crate's storage for it. This never occurs with LVGL 9.6, whatever `lv_conf.h` enables. |

## Untracked

| Returned by | Condition | Action |
| --- | --- | --- |
| `InputScope::start`, `InputScope::start_owned` | A selected device is in a group that raw code created. Raw code can delete that group without the crate knowing. LVGL can give its address to a new group. The scope therefore cannot give the device its previous group back safely. | Create the group with `Lvgl::create_group`, or leave the device out with `select`. |
