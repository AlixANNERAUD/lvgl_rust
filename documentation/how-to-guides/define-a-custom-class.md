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
- A base class: `Obj` or another custom class.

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
raw code defines over a custom class stays external.

## Pitfalls

- **Only `CustomBase` classes are bases.** `Obj` and custom classes are.
  The creation of some widgets does more than `lv_obj_class_create_obj`
  and `lv_obj_class_init_obj`: the message box creates its content part,
  and lvgl-rust wraps the tile view's scroll handler. A class over such a
  widget does not compile.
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
