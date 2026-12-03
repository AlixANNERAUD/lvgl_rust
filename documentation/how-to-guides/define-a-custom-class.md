# Define a custom class

Goal: give a widget of your application its own LVGL class, so that
objects of it have their own type in Rust (`&Battery`, `Handle<Battery>`)
and their own class pointer in LVGL, and safe code creates, keeps and
deletes them like any other widget.

A custom class is a class descriptor (`lv_obj_class_t`) that lvgl-rust
owns, made by the `custom_class!` macro. It changes only what
`ClassOptions` sets (name, default size, editable and group flags, theme
inheritance). It has no constructor, destructor, event callback or
instance data of its own: its objects are objects of its base class.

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
4. Make the class the root of a component, so the component has a typed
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
a custom class and a component with a custom root. It also checks theme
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
- **Structural rules are those of the base class.** A custom class adds
  nothing that LVGL points to, so the structural checks treat its objects
  as objects of the nearest base class that is not a custom class:
  children of a `Battery` can be created, moved, cleaned and deleted as
  children of an `Obj` can. See
  [Structural checks](../explanation/object-lifetime.md#structural-checks).
- **Keep state outside the object.** The class has no instance data: keep
  it in the component struct, or carry it into handlers with `on_with`.
