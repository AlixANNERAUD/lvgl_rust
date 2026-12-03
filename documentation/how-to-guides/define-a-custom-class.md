# Define a custom class

Goal: give a widget of your application its own LVGL class, so that
objects of it have their own type in Rust (`&Battery`, `Handle<Battery>`)
and their own class pointer in LVGL, and safe code creates, keeps and
deletes them like any other widget.

A custom class is a class descriptor (`lv_obj_class_t`) that lvgl-rust
owns, made by the `custom_class!` macro. It changes only what
`ClassOptions` sets (name, default size, editable and group flags, theme
inheritance) and, optionally, adds a state: a Rust value in each object.
It has no constructor or event callback of its own: its objects are
objects of its base class.

## What you need

- lvgl-rust with handles for `create_owned` and typed handles (views-only
  mode has `create` and class checks only).
- A base class: `Obj`, another custom class, or a generated widget whose
  creation function the access audit proved plain (see
  [Choose the base class](#choose-the-base-class)).

## Steps

1. Define the class with `custom_class!`. The options are a constant
   expression:

   ```rust
   use lvgl_rust::{ClassOptions, Obj, custom_class};

   custom_class! {
       /// A battery indicator.
       pub struct Battery: Obj = ClassOptions::new(c"battery").width(64).height(32);
   }
   ```

   The macro makes `Battery` a zero-sized view type that dereferences to
   `Obj`, so every method of `Obj` works on it. `ClassOptions::width(0)`
   and `height(0)`, the values of `ClassOptions::new`, mean "inherit the
   default of the base class". `ClassOptions::editable` and
   `group_default` override the flags of the base class.
   `theme_inheritable` is true by default: a theme applies styles by exact
   class, so without it a theme gives no style to the object.
2. Add methods to the type in your own `impl` block. Write them with the
   safe API of the base class:

   ```rust
   use lvgl_rust::enums::State;

   impl Battery {
       pub fn is_charging(&self) -> bool {
           self.has_state(State::CHECKED)
       }
   }
   ```
3. Create objects with `CustomClass::create` or `create_owned`, which
   take the parent's `ObjMut` like the generated `create` functions. Bring
   the trait into scope:

   ```rust
   use lvgl_rust::{CustomClass, WidgetExt};

   let battery = Battery::create(&mut parent.get_mut(lv)?)?.handle()?;
   ```

   The first creation writes the class descriptor. `Battery::class()` is
   the descriptor's address before that too, so `downcast::<Battery>()`
   and `Handle<Battery>` work at any time.
4. Optionally, give each object a state. Write the state type between
   braces. The class then has its own `create(parent, state)`,
   `create_owned(parent, state)` and `state(&self)`:

   ```rust
   use core::cell::Cell;
   use lvgl_rust::{ClassOptions, Obj, custom_class};

   pub struct Level {
       percent: Cell<u8>,
   }

   custom_class! {
       /// A battery indicator with its charge.
       pub struct Gauge: Obj { state: Level } = ClassOptions::new(c"gauge");
   }

   let gauge = Gauge::create(&mut parent.get_mut(lv)?, Level { percent: Cell::new(80) })?;
   gauge.state().percent.set(75);
   ```

   A view gives `&Level`: change it through `Cell`, `RefCell` and similar
   types. `ObjMut<'_, Gauge>::state_mut` gives `&mut Level` with
   exclusive access. See [State](#state).
5. Make the class the root of a component, so the component has a typed
   root handle and goes with it:

   ```rust
   use lvgl_rust::{Component, Handle, widgets::Label};

   struct Indicator {
       battery: Handle<Battery>,
       level: Handle<Label>,
   }

   impl Component for Indicator {
       type Root = Battery;
       fn root(&self) -> Handle<Battery> {
           self.battery
       }
   }
   ```

   `Indicator::delete(lv)` deletes the root and so the label, whose
   handle then reports `Error::Dead`.

`lvgl-rust/tests/custom_classes.rs` creates custom classes, a subclass of
a custom class and a component with a custom root. Its `state` module
checks classes with state over `Obj` and over another class with state,
and the drop of the state on each deletion path. It also checks theme
inheritance, the refusals inside closed widgets and that a subclass that
raw code defines over a custom class stays external. Classes over `Arc`,
`TextArea`, `Roller`, `TabView`, `Keyboard` and `Table` check the widget
bases.

## Choose the base class

A base must implement `CustomBase`. These types do:

- `Obj` and every custom class.
- Every generated widget whose `lv_<widget>_create` function the access
  audit proved to be `lv_obj_class_create_obj` and `lv_obj_class_init_obj`
  and nothing else. The audit writes `plain_create` for each of them in
  `lvgl-rust-gen/tables/lvgl-9.6/access.toml`, and the generator
  implements `CustomBase` for the widget. In LVGL 9.6 these are
  `Animimg`, `Arc`, `Arclabel`, `Bar`, `Button`, `ButtonMatrix`,
  `Calendar`, `Canvas`, `Chart`, `Checkbox`, `Dropdown`, `Image`,
  `ImageButton`, `Keyboard`, `Label`, `Led`, `Line`, `Roller`, `Scale`,
  `Slider`, `SpanGroup`, `Spinbox`, `Spinner`, `Switch`, `Table`,
  `TabView` and `TextArea`.

No other widget is a base. `lv_msgbox_create` also creates the content
part of the message box. `TileView::create` wraps the scroll handler of
the tile view. `List`, `Menu` and `Win` have deprecated creation
functions, so they have no wrapper, and `lv_list_create` also sets the
flex flow of the list. A class over any other widget does not compile.

A class over a widget has the methods of the widget through `Deref`:

```rust
use lvgl_rust::{ClassOptions, custom_class, widgets::Arc};

custom_class! {
    /// A dial.
    pub struct Gauge: Arc = ClassOptions::new(c"gauge");
}
```

`Gauge` takes the default size and the theme of `Arc`, and `Gauge::create`
makes an arc. The structural checks use the rules of the widget: the
parts that the widget holds stay protected, a closed widget (`Roller`)
accepts no child, and an indexed widget (`TabView`) accepts no child
except through its own functions.

## State

`create` writes the state into the object after LVGL allocates it and
before the constructors run (`lv_obj_class_init_obj`), so the state is
valid before any event reaches the object. LVGL drops it in place when it
deletes the object, on each path that crate code or LVGL starts:
`ObjMut::delete`, the deletion or the clean of an ancestor, a dropped
`Owned`, a screen deleted after an animation and `Lvgl::deinit`. One case
skips the drop: raw code that deletes the object while the constructors of
its base class run. `lv_obj_construct` sets the class of the object to the
base class during that time (`lv_obj_class.c:219-230`), so the destructors
of the derived classes do not run. The resources of the states leak. LVGL
frees the memory of the object. Safe code cannot delete the object then.
Each object is
`instance size of the base, aligned for the state, + size of the state`
bytes. A state aligned more than LVGL's heap needs more bytes (see
below). LVGL limits the object to 65,535 bytes.

The state type must be:

- `'static`: the object keeps the state after the borrow that created it
  ends.
- `Send`: a later session can run on another thread and read, change or
  drop the state there. It need not be `Sync`: only the holder of the
  access reads it. `Rc` is refused; use `Arc`, or keep the shared data
  outside the object.
- aligned to at most 4096 bytes. A type with a larger alignment does not
  compile. A state aligned to at most a pointer (the alignment of
  LVGL's heap) sits at a fixed offset and costs no extra byte. A state
  aligned more, such as a `#[repr(align(16))]` type, or a `u64` or `f64`
  field on a 32-bit target (ARM, RISC-V and wasm32 align them to 8; 32-bit
  x86 Linux, `i686-unknown-linux-gnu`, aligns them to 4), costs
  `alignment - pointer size` bytes more in each object: the object holds
  that slack before the state, and the crate finds the first aligned
  address after it. LVGL never moves or reallocates the block of an
  object, so the address of the state does not change. The 65,535-byte
  limit includes the slack.

LVGL's heap gives the alignment of the object. The built-in allocator
(TLSF, `lv_tlsf.c:236-242`: 4 bytes on 32-bit targets, 8 on 64-bit ones),
the C library `malloc` and the `allocator` feature (`allocator.rs`) align
blocks to at least a pointer. If you define `lv_malloc_core` yourself with
`LV_STDLIB_CUSTOM` and without the `allocator` feature, it must return
blocks aligned to at least a pointer. The crate does not check this. The
slack of an over-aligned state counts on that guarantee: a block aligned
to less breaks the alignment of every state.

A subclass of a class with state carries both states, the base's first in
the object. Its `create` takes both, base first, as a pair:

```rust
custom_class! {
    /// A gauge that also charges.
    pub struct Charger: Gauge { state: Current } = ClassOptions::new(c"charger");
}

let charger = Charger::create(parent, (Level { percent: Cell::new(80) }, Current(500)))?;
let level: &Level = (**charger).state(); // the state of `Gauge`, through `Deref`
let current: &Current = charger.state();
```

A third level takes `((Level, Current), Third)`. The type of these values
is `StateInit<Class>`. A class without state over a class with state has
no `create(parent)`: call `CustomClass::create_with(parent, states)`, with
the states of its bases. Its `state()` is the base's, through `Deref`.

When `create` fails (a refused parent, LVGL out of memory, an instance
larger than 65,535 bytes), it drops the states before it returns.
`create_owned` can fail after the creation, when it cannot take ownership
(`Error::RegistryFull`, or `Error::OutOfMemory` with `growable-registry`).
The object and its states then stay alive in the tree, and nothing drops
them. Delete its parent or clean the parent to drop them, or use `create`
and call `own()` when a slot is free.

## Pitfalls

- **Only `CustomBase` classes are bases.** `Obj`, custom classes and
  the widgets listed above are. The creation of other widgets does more
  than `lv_obj_class_create_obj` and `lv_obj_class_init_obj`: the message
  box creates its content part, and lvgl-rust wraps the tile view's scroll
  handler. A class over such a widget does not compile.
- **Exclusive methods of a widget need `into_base`.** The exclusive
  methods of a widget are on `ObjMut<'_, Widget>`, not on
  `ObjMut<'_, Gauge>`. Call `into_base::<Arc>()` first (it consumes the
  `ObjMut`, and a handle gives a new one). Methods that take `&self` work
  on `&Gauge` through `Deref`.
- **Children that LVGL adds later do not take a theme style of the
  base.** A theme compares the exact class (`lv_obj_check_type`) of the
  parent of such a child. The pages and the buttons that `add_tab` makes
  in a custom tab view, and the header of a custom calendar, have a
  custom class as parent and get no tab view or calendar style. The
  object itself is styled (`theme_inheritable`). Style those children
  yourself.
- **LVGL's logging is skipped.** The audit reads `lvgl-rust/conf`, where
  `LV_USE_LOG` is 0. With `LV_USE_LOG 1` most C creation functions also
  log (`LV_LOG_INFO`); `CustomClass::create` does not.
- **A custom class cannot be a screen.** `create` needs the `ObjMut` of
  a parent, and no `create_screen` exists for a custom class. Create the
  screen with `Lvgl::create_screen`, then objects of the class on it.
- **Raw code must not create objects of the class.** The descriptor is
  empty until the first `CustomClass::create`, and LVGL would read it.
  For a class with state, raw code would also leave the state unwritten,
  and the destructor would drop it. For the same reason, raw code must
  not derive a class of its own from a class with state.
- **Structural rules are those of the base class.** A custom class adds
  nothing that LVGL points to, so the structural checks treat its objects
  as objects of the nearest base class that is not a custom class:
  children of a `Battery` can be created, moved, cleaned and deleted as
  children of an `Obj` can. See
  [Structural checks](../explanation/object-lifetime.md#structural-checks).
- **The drop of the state runs inside LVGL's destructor.** It runs while
  LVGL deletes the object, after the `DELETE` event and the deletion of
  the children, before the destructors of the base classes. It gets no
  access to LVGL: no view, no `Lvgl`, and `Lvgl::enter` fails there. It
  can update its own data, drop an `Owned` (the deletion it requests runs
  at the next drain) or queue a notification. A panic in it aborts the
  program.
- **`RefCell` panics when two borrows overlap.** A handler that runs while
  the state is borrowed (a re-entrant event) and calls `borrow_mut` again
  panics. The crate's callbacks are `extern "C"` functions and do not
  catch panics, so a panic in a handler aborts the program. Keep borrows
  short, and do not send events or call LVGL while a borrow is alive.
- **A large state can loop in LVGL's assertion.** With
  `LV_USE_ASSERT_MALLOC 1` and the default `LV_ASSERT_HANDLER`
  (`while(1);`), LVGL's assertion loops forever when its heap cannot hold
  the object. This is true for any widget. A large state makes
  it easy to reach: size `LV_MEM_SIZE` (or the allocator) for the instance
  size plus the state.
- **Shared access cannot give `&mut State`.** A handler or any other code
  with a view gets `&State`. Use `Cell` or `RefCell` for the fields that
  shared code changes, or `state_mut` with exclusive access.
