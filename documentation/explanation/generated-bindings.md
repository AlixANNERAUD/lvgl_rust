# Generated bindings

Most of the API of lvgl-rust is not written by hand. Its build script
runs the generator, `lvgl-rust-gen`, on the bindgen output of the same
build of `lvgl-rust-sys`. The build script then writes `gen.rs` (the
`widgets`, `enums`, `functions` and `props` modules) and `coverage.txt`
into `OUT_DIR`. This page explains why the crate generates its API, what the
generator needs besides the bindings, and what it deliberately leaves
raw.

## Why generate, and why per configuration

LVGL is configured at compile time. `lv_conf.h` decides which widgets
exist, which functions are compiled, the layout of some structs and the
color format. A hand-written binding must pick one configuration, or
guard every item with features that mirror `LV_USE_*` and drift out of
step with them. Generation from the bindings of your own build removes
this problem. `lvgl-rust-sys` publishes the path of its `bindings.rs`
(`DEP_LVGL_RUST_SYS_BINDINGS`). The generator reads exactly the functions
that your LVGL was compiled with. A widget that is disabled in your
`lv_conf.h` is absent from the safe API. Hand-written code that depends
on a widget uses `lv_use_<x>` cfgs, which are generated from the same
values.

LVGL has about two thousand public functions, and they change between
minor releases. Generation also keeps this surface reviewable. What
changes in a release shows up as a diff of tables, not as thousands of
lines of edited wrappers.

## What the bindings do not say

A C prototype does not answer the questions that decide soundness:

- Can this call delete or move objects, directly or through a handler?
- Does LVGL copy this pointer argument, or keep it and read it later?
- Is this index bounds-checked, or used to index an array blindly?
- Does this returned string belong to the object, and when is it freed?

The answers are in reviewed tables, one directory for each LVGL minor
version (`lvgl-rust-gen/tables/lvgl-9.6/`). The generator refuses
bindings of a version that has no tables.

| Table | Says | Written by |
| --- | --- | --- |
| `access.toml` | each function's access: `shared` (view method), `exclusive` (`ObjMut` or `&mut Lvgl` method), `pure` or `isr` (free function, no token) or `raw` (stays in `sys`); an `lv_<widget>_create` that only creates and initialises one object also carries `plain_create`, the name of its class (the audit proves it on `lvgl-rust/conf`, where `LV_USE_LOG` is 0; the generator reads it to implement `CustomBase`) | the access audit, never by hand |
| `events.toml` | each event code's handler tier, whether safe code may send it and whether LVGL sends it to displays | the access audit, never by hand |
| `classes.toml` | the widget hierarchy and names; functions wrapped by hand (`manual`) or reserved to the crate (`crate_owned`); the composite widget rules of the structural checks | hand, from the LVGL sources |
| `relations.toml` | functions that make one object keep a pointer to another (a keyboard's textarea) | hand |
| `overrides/**/*.toml` | per-parameter kinds and certified returns, each with a `why` citing the LVGL lines; per-type settings (flags types, constants left out) | hand |
| `universe.txt` | every function of the full configuration, to tell a typo from a function your `lv_conf.h` disabled | `mise run bump` |

[The access model](access-model.md#how-the-access-audit-decides) and
[event handlers](event-handlers.md#event-tiers) explain how the audit
computes `access.toml` and `events.toml`.

## Raw by default

The generator wraps nothing that it cannot justify:

- A function is wrapped only if `access.toml` lists it.
- A pointer parameter stays raw until an override gives its kind:
  - `copied_str` and `copied`: LVGL copies the data during the call.
  - `static_str`: LVGL keeps the pointer, so it must be `'static`.
  - `out`: LVGL only writes the data.
  - `retained` with a `rust` type: LVGL keeps the pointer and reads it
    later. The generator maps it to a checked Rust type (see below).
  - The other kinds (`slice`, `retained_mut`, a plain `retained`) still
    leave the function raw.

  `@nullable` in the header comment of LVGL gives an `Option`.
- An index parameter stays raw until an override marks it `checked` and
  cites the lines that check its bounds. A check under `LV_USE_CHECK_ARG`
  or `LV_ASSERT` does not count, because configurations can turn those
  off.
- A function that returns an object returns an untyped `&Obj`, unless an
  override certifies the class of the object.

Anything that is not wrapped stays available in `lvgl_rust::sys`.
`coverage.txt` records what happened to every bound function and why:

```text
lv_anim_count_running: LvglShared anim_count_running
lv_anim_delete: raw (parameter `var`: pointer kept by LVGL (retained))
lv_anim_get_timer: raw (return: pointer return)
lv_anim_init: manual (crate-managed resource)
```

Each line is the function, then its fate. The fate is one of these:

- a wrapper (view, `ObjMut`, `Lvgl`, style, creation or free function)
  with its Rust name;
- `manual` (wrapped by hand in the crate);
- `raw`, with the parameter or return value that kept it raw;
- `skip` (no table entry).

A function that is raw is not necessarily dangerous. It means only that
nobody has yet shown that the function is safe. Migrating code can mix
both: `as_ptr()` on a view gives the pointer for a raw call, and
`Obj::from_raw` goes the other way.

## Data LVGL keeps

Many LVGL setters store a pointer and read it later. Examples are image
sources, button maps, gradients, transitions, color filters, color keys
and subjects. The C API accepts a pointer to a local array, which the
next frame overwrites. In the generated API, these parameters take types
of lvgl-rust that are `'static` and whose layout is checked when they
are built.
The types are: `ImageSrc` (an `ImageDsc` over aligned `ImageData`,
checked against its format and size), `ButtonMap` (terminated, built with
`button_map![...]`), `GradDsc`, `TransitionDsc`, `ColorFilter`,
`ImageColorkey`, `IntSubject` and `ColorSubject`. The constant ones
(images, maps, gradients, transitions and filters) are built in `const`
contexts, so they sit in flash and cost no RAM. Subjects are `static`
values that initialise themselves on first use.

A few setters need more than a type, so the crate wraps them by hand:
keyboard layouts (`KeyboardMap`), scale labels (`ScaleLabels`, `'static`
and NULL-terminated, because LVGL walks the array up to its terminator)
and grid templates (`GridTemplate`). The crate sets the two grid
templates together, so that LVGL's unchecked subgrid path is unreachable.
It also bounds the cell spans. The raw template style setters stay raw.

The generator types styles and fonts directly. A `const lv_style_t *`
parameter takes a `'static` `Style` or `ConstStyle`. A
`const lv_font_t *` parameter takes a `&'static Font`.
`lv_style_set_<p>` becomes a `StyleMut` method. It is exclusive whatever
the audit says, because objects may be reading the style.

## Strings

Strings show the per-parameter decisions most clearly:

| LVGL behaviour | Rust parameter or return | Example |
| --- | --- | --- |
| copies the string during the call | `&CStr` (`copied_str`) | `Label::set_text(&self, text: Option<&CStr>)` |
| keeps the pointer | `&'static CStr` (`static_str`) | `Checkbox::set_text_static(&self, txt: &'static CStr)` |
| returns a pointer into the object | `x_into(&self, buf)` on the view, `x(&mut self)` on `ObjMut` (`borrowed_internal`) | `Label::get_text_into(&self, buf)`, `ObjMut<Label>::get_text(&mut self)` |

A getter that returns the object's own text cannot hand out a
`&CStr` from a view, because another shared setter could free the text
while the reference lives. So the view method copies the text into your
buffer (`Error::TooSmall` if it does not fit). The `ObjMut` method lends
the text for as long as the exclusive borrow lasts, when nothing can
change the object. An override marks a getter `borrowed_internal` only
after checking that the pointer is the object's own text, a
literal, or static text that the object was given. For labels,
hand-written setters also accept a `&str` and integers, without
`core::fmt`.

## Widgets as bases of custom classes

The audit marks a creation function `plain_create = "lv_<widget>_class"` in
`access.toml` when it proves that the C function makes one object of its
own class with `lv_obj_class_create_obj` and `lv_obj_class_init_obj`. The
function does nothing else. `CustomClass::create` makes the same two calls.
The generator therefore implements `CustomBase` for the widget, and
`custom_class!` can derive a class from it.

The generator does not trust the marker alone. It implements
`CustomBase` only if all of these conditions are true:

- the marker names the class of the widget (`lv_<widget>_class` for
  `lv_<widget>_create`); another name fails the build;
- `classes.toml` does not list the creation function as `manual` (the
  tile view installs a handler around the two calls);
- the creation function is generated: it is not raw, not consuming and
  not deprecated.

The marker says what the C function does. It does not say that the widget
is a good base. The rules of `classes.toml` (parts, closed, pinned,
indexed) still apply to the objects of the custom class. See
[Define a custom class](../how-to-guides/define-a-custom-class.md).

## Errors at build time

Table errors fail the build. An example is an override that contradicts
`access.toml`. Stale entries are warnings: an entry for a function that
is in neither your bindings nor `universe.txt` (a misspelled name, for
example), or for a parameter that no longer exists. An entry for a
function that is missing from your bindings but listed in `universe.txt`
is accepted, because your `lv_conf.h` may disable the function.
`LVGL_RUST_GEN_STRICT=1`, which every development task sets, turns these
warnings into errors.

## Bumping LVGL

A new LVGL minor version gets a new table directory. The process, in
outline:

1. Add `tables/lvgl-<major>.<minor>/`, usually as a copy of the tables of
   the previous version.
2. `mise run bump` rewrites `universe.txt` from the new bindings. It
   lists hierarchy lines that disagree with the `.base_class` fields of
   the LVGL sources. It also lists stale entries (functions or parameters
   that no longer exist). Fix these by hand.
3. `mise run audit` recomputes `access.toml` and `events.toml` from the
   new sources. Review their diffs. A function that became exclusive
   moves from the view to `ObjMut`, and a function that became shared
   moves the other way.
4. Read again, against the new sources, the overrides and the composite
   rules whose cited lines changed.

The compiler then reports every place where application code relied on a
decision that changed. This is the intended result. An LVGL update that
adds a path from a setter to a deletion becomes a compile error, not a
use-after-free in the field.

Related: [Access model](access-model.md),
[API overview](../reference/api-overview.md),
[Migrate from raw bindings](../how-to-guides/migrate-from-raw-bindings.md),
[Build configuration](../reference/build-configuration.md).
