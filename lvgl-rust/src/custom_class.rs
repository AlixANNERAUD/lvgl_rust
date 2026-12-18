//! Widget classes defined in Rust ([`custom_class!`]). A custom class adds
//! no constructor to its base class, so the structural checks apply the
//! rules of its nearest base class that is not a custom class
//! (`base/structural.rs`). A class with state adds a destructor, which drops
//! the state. A class with [`ClassOptions::on_event`],
//! [`ClassOptions::on_draw`] or [`ClassOptions::on_query`] adds an event
//! callback, which runs the event processing of its base class first (see
//! [`ClassEvent`] and [`DrawEvent`]).
//!
//! The state of a class is stored in the object, after the instance of its
//! base class. A state aligned at most to the heap (`HEAP_ALIGN`, a
//! pointer) sits at a fixed offset: `instance_size` is the instance size of
//! the base class (`lvgl_sys_obj_class_instance_size`) aligned for the state,
//! plus the size of the state. A state aligned more than that, such as a
//! `u64` on a 32-bit target or a `#[repr(align(16))]` type, sits at the first
//! aligned address of a region of the instance: the region starts at a fixed
//! offset, a multiple of `HEAP_ALIGN`, and `align - HEAP_ALIGN` bytes of slack
//! precede the state. LVGL allocates the object once with `lv_malloc_zeroed`
//! (`lv_obj_class_create_obj`, `lv_obj_class.c:50-51`) and never reallocates
//! its block: only the arrays of children, styles and screens grow
//! (`lv_realloc` in `lv_obj.c:1213`, `lv_obj_style.c` and `lv_obj_class.c:71`,
//! none for the object itself), so the address is fixed from the creation to
//! the deletion and each access computes the same state address.
//! [`CustomClass::create_with`] writes the states of the
//! class and of its custom base classes after `lv_obj_class_create_obj`
//! and before `lv_obj_class_init_obj`, so they are valid before a
//! constructor or an event can reach the object. LVGL calls the destructor
//! of each class in `lv_obj_destruct` (`lv_obj_class.c:137-156`), from
//! `obj_delete_core` (`lv_obj_tree.c:728`), the only path that frees a
//! constructed object: `lv_obj_delete`, `lv_obj_clean`, the deletion of a
//! parent and `lv_deinit` (through `lv_display_delete`) all reach it.
//!
//! One case skips the destructors of a derived class. While the constructors
//! of a base class run, `lv_obj_construct` sets `obj->class_p` to that base
//! class (`lv_obj_class.c:219-230`). A raw deletion of the object at that
//! time starts `lv_obj_destruct` at the base class, so the states of the
//! derived classes are not dropped. Their resources leak. LVGL still frees
//! the memory of the object. Safe code cannot delete the object then: its
//! views are refused (`base/construction.rs`).
//!
//! The descriptor is a `static` [`ClassDescriptor`]. LVGL's `lv_obj_class_t`
//! is private, with bitfields and fields that depend on `lv_conf.h`, so the
//! C shim `lvgl_sys_obj_class_init` writes it at the first creation, under
//! exclusive access. Until then only its address is used (`lv_obj_has_class`
//! compares addresses). Each written descriptor joins a list that the
//! structural checks read. Only the token holder uses the list.
//!
//! [`custom_class!`]: macro@crate::custom_class

use crate::{
    DrawEvent, Error, Event, Obj, ObjMut, QueryEvent, Widget, base::gen_support, enums::EventCode,
    heap_align::HEAP_ALIGN, sys,
};
use core::{
    cell::{Cell, UnsafeCell},
    ffi::CStr,
    fmt,
    marker::PhantomData,
    mem::MaybeUninit,
    ops::Deref,
    ptr::{self, NonNull},
};

#[cfg(not(lvgl_rust_views_only))]
use crate::Owned;

/// What a custom class `C` changes from its base class. Build it in a
/// `const` context: [`custom_class!`] stores it as [`CustomClass::OPTIONS`].
///
/// ```no_run
/// # use lvgl_rust::{ClassOptions, Obj, custom_class};
/// custom_class! {
///     struct Battery: Obj = ClassOptions::new(c"battery").width(48).group_default(true);
/// }
/// ```
///
/// [`custom_class!`]: macro@crate::custom_class
pub struct ClassOptions<C> {
    name: &'static CStr,
    width: i32,
    height: i32,
    editable: Option<bool>,
    group_default: Option<bool>,
    theme_inheritable: bool,
    on_event: Option<fn(&ClassEvent<'_, C>)>,
    on_draw: Option<fn(&DrawEvent<'_, C>)>,
    on_query: Option<fn(&QueryEvent<'_>)>,
}

impl<C> Clone for ClassOptions<C> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<C> Copy for ClassOptions<C> {}

impl<C> fmt::Debug for ClassOptions<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClassOptions")
            .field("name", &self.name)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("editable", &self.editable)
            .field("group_default", &self.group_default)
            .field("theme_inheritable", &self.theme_inheritable)
            .field("on_event", &self.on_event.is_some())
            .field("on_draw", &self.on_draw.is_some())
            .field("on_query", &self.on_query.is_some())
            .finish()
    }
}

impl<C> ClassOptions<C> {
    /// Options that change only the name of the class (`name` in
    /// `lv_obj_class_t`, used by LVGL's logs and object names): the class
    /// takes the default size, the editable flag and the group flag of its
    /// base class, the theme styles it as its base class, and it has no
    /// event callback.
    pub const fn new(name: &'static CStr) -> Self {
        Self {
            name,
            width: 0,
            height: 0,
            editable: None,
            group_default: None,
            theme_inheritable: true,
            on_event: None,
            on_draw: None,
            on_query: None,
        }
    }

    /// The default width of new objects (`width_def`): pixels, a
    /// percentage (`functions::pct`) or `LV_SIZE_CONTENT`. 0 takes the
    /// default of the base class.
    pub const fn width(mut self, width: i32) -> Self {
        self.width = width;
        self
    }

    /// The default height of new objects (`height_def`), as
    /// [`width`](ClassOptions::width).
    pub const fn height(mut self, height: i32) -> Self {
        self.height = height;
        self
    }

    /// Whether an encoder edits the objects (`editable`), as it edits a
    /// slider, instead of only focusing them.
    pub const fn editable(mut self, editable: bool) -> Self {
        self.editable = Some(editable);
        self
    }

    /// Whether new objects join the default group (`group_def`).
    pub const fn group_default(mut self, group_default: bool) -> Self {
        self.group_default = Some(group_default);
        self
    }

    /// Whether the theme first styles new objects as objects of the base
    /// class (`theme_inheritable`). True by default: a theme applies
    /// styles by exact class, so without it a theme gives no style to an
    /// object of the custom class.
    pub const fn theme_inheritable(mut self, theme_inheritable: bool) -> Self {
        self.theme_inheritable = theme_inheritable;
        self
    }

    /// The event function of the class: LVGL calls it for every event of
    /// every object of the class (and of its subclasses), after the event
    /// processing of the base class and before the handlers of the object
    /// (`lv_obj_event.c:364-370`). It is one more handler of each object,
    /// with shared access, and the same rules: see [`ClassEvent`].
    ///
    /// `f` is a function or a closure without captures. Without
    /// `on_event`, [`on_draw`](ClassOptions::on_draw) and
    /// [`on_query`](ClassOptions::on_query), the class has no event
    /// callback and its events cost nothing more than those of its base
    /// class.
    pub const fn on_event(mut self, f: fn(&ClassEvent<'_, C>)) -> Self {
        self.on_event = Some(f);
        self
    }

    /// The draw function of the class: LVGL calls it while it draws an
    /// object of the class (or of a subclass), for `DRAW_MAIN_BEGIN`,
    /// `DRAW_MAIN`, `DRAW_MAIN_END`, `DRAW_POST_BEGIN`, `DRAW_POST` and
    /// `DRAW_POST_END`, after the event processing of the base class (which
    /// draws the base widget) and before the restricted function and the
    /// handlers of the object. It gets a [`DrawEvent`]: the layer and its
    /// clip area, the area of the object and its state, and no access to
    /// LVGL.
    ///
    /// LVGL calls it only for events sent with a layer, and only while the
    /// object could have a view: not while it or an ancestor is being
    /// deleted, and not while its constructors may still run. Past
    /// `LVGL_RUST_MAX_CALLBACK_DEPTH` nested callbacks, it is skipped.
    pub const fn on_draw(mut self, f: fn(&DrawEvent<'_, C>)) -> Self {
        self.on_draw = Some(f);
        self
    }

    /// The restricted function of the class: LVGL calls it for the query
    /// and draw codes ([`query_handler_allowed`](crate::query_handler_allowed))
    /// of every object of the class, after the event processing of the base
    /// class. It gets a [`QueryEvent`], as a restricted handler
    /// ([`Obj::on_query`]) does: the parameter of the code, and no access
    /// to LVGL.
    pub const fn on_query(mut self, f: fn(&QueryEvent<'_>)) -> Self {
        self.on_query = Some(f);
        self
    }

    /// The name of the class.
    pub const fn name(&self) -> &'static CStr {
        self.name
    }
}

/// A `lv_obj_class_editable_t` or `lv_obj_class_group_def_t` value: 0
/// inherits, 1 is true, 2 is false.
const fn flag(value: Option<bool>) -> u8 {
    match value {
        None => 0,
        Some(true) => 1,
        Some(false) => 2,
    }
}

/// Words of storage for a `lv_obj_class_t`: 60 bytes at most on 32-bit
/// targets and 104 on 64-bit targets, with every optional field that
/// `lv_conf.h` can enable (`LV_USE_OBJ_PROPERTY`,
/// `LV_USE_OBJ_PROPERTY_NAME`). The shim refuses a smaller buffer. With
/// the offset of the state, a `ClassDescriptor` is 72 bytes on 32-bit
/// targets.
const STORAGE_WORDS: usize = 15;

/// The storage of one custom class: LVGL's class descriptor, and the
/// class's place in the list of written descriptors. [`custom_class!`]
/// declares one per class, in a `static`. Not for direct use.
///
/// [`custom_class!`]: macro@crate::custom_class
#[doc(hidden)]
pub struct ClassDescriptor {
    /// The `lv_obj_class_t`, written once by `lvgl_sys_obj_class_init`.
    storage: UnsafeCell<MaybeUninit<[usize; STORAGE_WORDS]>>,
    /// The base class, null until the descriptor is written.
    base: Cell<*const sys::lv_obj_class_t>,
    /// The next written descriptor, null at the end of the list.
    next: Cell<*const ClassDescriptor>,
    /// The offset of the region of the state in its objects, written with
    /// the descriptor ([`region_start`]). Unused for a state of size 0.
    offset: Cell<u16>,
}

// SAFETY: the token holder alone writes the descriptor and its cells (in
// `ready`) and reads the cells (`base_of`); LVGL reads the descriptor
// inside calls the token holder makes. Other threads only take its address.
unsafe impl Sync for ClassDescriptor {}

impl ClassDescriptor {
    /// Storage that is not written yet.
    #[allow(clippy::new_without_default)] // Only a `const` value is useful.
    pub const fn new() -> Self {
        Self {
            storage: UnsafeCell::new(MaybeUninit::zeroed()),
            base: Cell::new(ptr::null()),
            next: Cell::new(ptr::null()),
            offset: Cell::new(0),
        }
    }

    /// The address of the class descriptor (written or not).
    pub const fn class(&self) -> *const sys::lv_obj_class_t {
        self.storage.get().cast_const().cast()
    }

    /// Writes the descriptor of class `C` the first time, then returns its
    /// address. A custom base class is written first: LVGL reads the
    /// fields of every base class when it creates an object. Fails with
    /// [`Error::InvalidArg`] if the instance with the state of `C` is
    /// larger than 65,535 bytes (`instance_size` has 16 bits); the
    /// alignment slack of the state counts.
    ///
    /// # Safety
    ///
    /// The caller holds exclusive access to LVGL, and `self` is the
    /// descriptor of `C` (`C::descriptor()`).
    pub unsafe fn ready<C: CustomClass>(
        &'static self,
    ) -> Result<*const sys::lv_obj_class_t, Error> {
        if !self.base.get().is_null() {
            return Ok(self.class());
        }
        // SAFETY: caller contract.
        let base = unsafe { <C::Base as CustomBase>::ready_class()? };
        let (offset, instance_size) = if size_of::<C::State>() == 0 {
            // The objects take the instance size of the base class.
            (0, 0)
        } else {
            // SAFETY: a written descriptor; exclusive access.
            let base_size = unsafe { sys::lvgl_sys_obj_class_instance_size(base) } as usize;
            // Every step is checked: on a 16-bit target, the rounded base
            // instance (up to 65,535 bytes) and the region after it do not
            // always fit a `usize`.
            let offset = region_start::<C::State>(base_size);
            let end = match (offset, region_size::<C::State>()) {
                (Some(offset), Some(size)) => offset.checked_add(size),
                _ => None,
            };
            let (Some(Ok(offset)), Some(Ok(end))) =
                (offset.map(u16::try_from), end.map(u16::try_from))
            else {
                return Err(Error::InvalidArg);
            };
            (offset, u32::from(end))
        };
        let options = C::OPTIONS;
        let descriptor = sys::lvgl_sys_obj_class_descriptor_t {
            base_class: base,
            constructor_cb: None,
            destructor_cb: if core::mem::needs_drop::<C::State>() {
                Some(drop_state::<C>)
            } else {
                None
            },
            // A class without event functions keeps no callback: LVGL then
            // calls the callback of the base class directly
            // (`lv_obj_event.c:85-96`).
            event_cb: if options.on_event.is_some()
                || options.on_draw.is_some()
                || options.on_query.is_some()
            {
                Some(class_event::<C>)
            } else {
                None
            },
            name: options.name.as_ptr(),
            width_def: options.width,
            height_def: options.height,
            instance_size,
            editable: flag(options.editable),
            group_def: flag(options.group_default),
            theme_inheritable: options.theme_inheritable.into(),
        };
        // SAFETY: the storage is `size_of` bytes of this static, which no
        // object uses yet (none of this class exists before this call);
        // exclusive access held.
        let written = unsafe {
            sys::lvgl_sys_obj_class_init(
                self.storage.get().cast(),
                size_of::<[usize; STORAGE_WORDS]>(),
                &descriptor,
            )
        };
        if !written {
            // A descriptor larger than `STORAGE_WORDS` words: never with LVGL
            // 9.6, whose largest is 60 bytes on 32-bit targets and 104 on
            // 64-bit targets (with every `LV_USE_OBJ_PROPERTY*` field).
            return Err(Error::TooSmall);
        }
        self.offset.set(offset);
        self.base.set(base);
        self.next.set(LIST.first.get());
        LIST.first.set(self);
        Ok(self.class())
    }
}

/// The written descriptors, most recent first.
struct List {
    first: Cell<*const ClassDescriptor>,
}

// SAFETY: as for `ClassDescriptor`: the token holder alone uses it.
unsafe impl Sync for List {}

static LIST: List = List {
    first: Cell::new(ptr::null()),
};

/// `class`, or for a written custom class the nearest base class that is
/// not one. Under the token.
pub(crate) fn rule_class(mut class: *const sys::lv_obj_class_t) -> *const sys::lv_obj_class_t {
    let mut next = LIST.first.get();
    // SAFETY: the list holds only `'static` descriptors.
    while let Some(descriptor) = unsafe { next.as_ref() } {
        next = descriptor.next.get();
        if descriptor.class() == class {
            // Base classes are written before their subclasses, so they
            // come later in the list.
            class = descriptor.base.get();
        }
    }
    class
}

/// A class that a custom class can derive from: creating an object of a
/// subclass with `lv_obj_class_create_obj` and `lv_obj_class_init_obj`
/// does what the creation of an object of this class does.
///
/// Implemented for:
///
/// - [`Obj`] (`lv_obj_create` is these two calls, `lv_obj.c:370-382`);
/// - every custom class;
/// - every generated widget whose `lv_<widget>_create` the access audit
///   proved to be these two calls and nothing else (the `plain_create`
///   marker of `access.toml`, `plain_creation` in the audit). The
///   generator implements the trait for each of them, and fails the build
///   if the marker names a class other than the widget's.
///
/// The creation functions of other widgets do more: the message box creates
/// its content part in `lv_msgbox_create` (`lv_msgbox.c:126-133`), and
/// lvgl-rust wraps the tile view's scroll handler in `TileView::create`. A
/// subclass created with the two calls would miss those steps, so these
/// widgets are not a `CustomBase`.
///
/// The audit measures `lvgl-rust/conf`, where `LV_USE_LOG` is 0. With
/// `LV_USE_LOG 1` most of these C creation functions also log
/// (`LV_LOG_INFO`). `CustomClass::create` skips that logging.
///
/// A plain creation says what the C function does, not that the widget is
/// a good base. The structural checks still apply its rules (the closed,
/// pinned and indexed widgets of `classes.toml`), and the widget's own
/// parts stay protected.
///
/// # Safety
///
/// The two calls above must create a valid object of a subclass, for
/// which every safe method of `Self` is sound.
pub unsafe trait CustomBase: Widget {
    /// The states that the objects of this class carry: [`NoState`] for
    /// [`Obj`] and the generated widgets, [`WithState`] for a custom class
    /// with state, and the chain of its base for a custom class without
    /// state.
    #[doc(hidden)]
    type Chain: StateChain;

    /// The class descriptor, ready for LVGL to create objects: a custom
    /// class writes its own and those of its custom base classes the first
    /// time.
    ///
    /// # Safety
    ///
    /// The caller holds exclusive access to LVGL.
    #[doc(hidden)]
    unsafe fn ready_class() -> Result<*const sys::lv_obj_class_t, Error> {
        Ok(Self::class())
    }
}

// SAFETY: `lv_obj_create` is these two calls (`lv_obj.c:370-382`).
unsafe impl CustomBase for Obj {
    type Chain = NoState;
}

/// The values that [`CustomClass::create_with`] takes for class `C`: the
/// state of each class with state in the chain from `C` up to [`Obj`],
/// base classes first. `()` without state, `S` for a class with state `S`
/// over a base without state, `(S1, S2)` for a class with state `S2` over a
/// class with state `S1`, `((S1, S2), S3)` one level further.
pub type StateInit<C> = <<C as CustomBase>::Chain as StateChain>::Init;

/// The list of the classes with state of a custom class and its bases
/// ([`CustomBase::Chain`]). Not for direct use.
///
/// # Safety
///
/// `write` must write the state of every class of the chain at its offset,
/// as `create_with` expects.
#[doc(hidden)]
pub unsafe trait StateChain {
    /// The values that `create_with` takes.
    type Init;
    /// The values for a subclass with state `S`.
    type Then<S>;
    /// Splits the values of a subclass into these values and its state.
    fn split<S>(values: Self::Then<S>) -> (Self::Init, S);
    /// Writes the states of the chain into `object`.
    ///
    /// # Safety
    ///
    /// `object` is an object of a class of this chain that
    /// `lv_obj_class_create_obj` just allocated, whose descriptors are
    /// written.
    unsafe fn write(object: *mut sys::lv_obj_t, values: Self::Init);
}

/// The chain of a class without custom state. Not for direct use.
#[doc(hidden)]
pub enum NoState {}

// SAFETY: nothing to write.
unsafe impl StateChain for NoState {
    type Init = ();
    type Then<S> = S;
    fn split<S>(values: S) -> ((), S) {
        ((), values)
    }
    unsafe fn write(_: *mut sys::lv_obj_t, (): ()) {}
}

/// The chain of the custom class `C`, which has state: the chain of its
/// base, then the state of `C`. Not for direct use.
#[doc(hidden)]
pub struct WithState<C>(PhantomData<fn() -> C>);

type BaseChain<C> = <<C as Widget>::Base as CustomBase>::Chain;

// SAFETY: writes the base states, then the state of `C` at its offset.
unsafe impl<C: CustomClass> StateChain for WithState<C> {
    type Init = <BaseChain<C> as StateChain>::Then<C::State>;
    type Then<S> = (Self::Init, S);
    fn split<S>(values: (Self::Init, S)) -> (Self::Init, S) {
        values
    }
    unsafe fn write(object: *mut sys::lv_obj_t, values: Self::Init) {
        let (base, state) = <BaseChain<C> as StateChain>::split(values);
        // SAFETY: caller contract; an object of a subclass of `C`, so the
        // base chain is a part of its chain.
        unsafe {
            <BaseChain<C> as StateChain>::write(object, base);
            state_ptr::<C>(object).write(state);
        }
    }
}

/// The largest alignment of a state ([`check_state`]): a memory page. The
/// slack of a state, `align - HEAP_ALIGN` bytes, is then below 4 KiB, and a
/// state aligned beyond a page has no use in an object of LVGL, whose
/// `instance_size` has 16 bits.
const MAX_STATE_ALIGN: usize = 4096;

/// The bytes that a state of type `S` needs before its first aligned address
/// in its region: none when `S` is aligned at most to the heap, else
/// `align - HEAP_ALIGN`.
///
/// The offset of the region is a multiple of `HEAP_ALIGN` ([`region_start`])
/// and LVGL's heap aligns the object to `HEAP_ALIGN`, so the address of the
/// region is a multiple of `HEAP_ALIGN`. Alignments are powers of two, so the
/// next multiple of `align` is at most `align - HEAP_ALIGN` bytes away. (A
/// region that started at any offset would need `align - 1`.) This is the
/// method of `layout::block_size`, with a region that starts on a multiple
/// of the block alignment.
const fn slack<S>() -> usize {
    if align_of::<S>() <= HEAP_ALIGN {
        0
    } else {
        align_of::<S>() - HEAP_ALIGN
    }
}

/// The offset of the region of the state `S` in an object whose base class
/// has an instance of `base_size` bytes. A state aligned at most to the heap
/// sits at the offset (aligned for it). For a more aligned state the offset
/// is only a multiple of `HEAP_ALIGN` and [`slack`] bytes follow it.
/// `None` if the rounded offset does not fit a `usize` (a 16-bit target).
const fn region_start<S>(base_size: usize) -> Option<usize> {
    if align_of::<S>() <= HEAP_ALIGN {
        base_size.checked_next_multiple_of(align_of::<S>())
    } else {
        base_size.checked_next_multiple_of(HEAP_ALIGN)
    }
}

/// The bytes of the region of the state `S`: the slack and the state.
/// `None` if the sum does not fit a `usize` (a 16-bit target).
const fn region_size<S>() -> Option<usize> {
    slack::<S>().checked_add(size_of::<S>())
}

/// Where the state of class `C` lies in `object`.
///
/// # Safety
///
/// `object` is an object of class `C` or of a subclass, and the descriptor
/// of `C` is written.
unsafe fn state_ptr<C: CustomClass>(object: *mut sys::lv_obj_t) -> *mut C::State {
    if size_of::<C::State>() == 0 {
        // Any aligned address holds a value of size 0.
        return NonNull::dangling().as_ptr();
    }
    let offset = usize::from(C::descriptor().offset.get());
    // SAFETY: the instance of a subclass of `C` holds the region of the
    // state of `C` at its offset (`ready`).
    let start = unsafe { object.cast::<u8>().add(offset) };
    if slack::<C::State>() == 0 {
        // The object is aligned to `HEAP_ALIGN` and the offset to the state.
        return start.cast();
    }
    // The first address of the region aligned for the state. Its distance is
    // at most `slack`, which the region holds before the state (`ready`).
    let padding = start.addr().wrapping_neg() & (align_of::<C::State>() - 1);
    // SAFETY: inside the region (`slack`).
    unsafe { start.add(padding).cast() }
}

/// An event delivered to the event function of a custom class
/// ([`ClassOptions::on_event`]): the [`Event`] (through `Deref`) and the
/// object of the class that receives it, typed.
///
/// The function is one more handler of every object of the class, and gets
/// what a handler gets: shared access ([`Event::lv`]), views, and the
/// accessors of [`Event`]. LVGL calls it only for the codes that shared
/// handlers receive ([`handler_allowed`](crate::handler_allowed)), never for
/// `DELETE`, and only while its object has a view: not while the object or
/// an ancestor is being deleted, and not while the constructors of the
/// object may still run. So it never sees its object during the creation:
/// the events that `lv_obj_class_init_obj` sends to the object (the style
/// refresh, the focus of the default group) arrive while the object is
/// under construction, and LVGL 9.6 sends no `CREATE` to objects. It runs
/// inside a callback level: past `LVGL_RUST_MAX_CALLBACK_DEPTH` nested
/// callbacks, LVGL's processing still runs and the function is skipped.
///
/// LVGL runs the event processing of the base class first (for a class
/// over `Arc`, the arc has already changed its value for a `KEY` event),
/// then the function, then the handlers of the object. A function of a
/// subclass runs after the function of its custom base class, once per
/// event. [`stop_processing`](Event::stop_processing) skips the handlers
/// of the object and the bubbling to its parent, not the functions of the
/// subclasses. A panic in the function aborts the program: LVGL calls it
/// through an `extern "C"` function.
pub struct ClassEvent<'cb, C> {
    event: &'cb Event<'cb>,
    object: NonNull<sys::lv_obj_t>,
    _class: PhantomData<fn() -> C>,
}

impl<'cb, C: CustomClass> ClassEvent<'cb, C> {
    /// The object of the class that receives the event: the current target
    /// ([`Event::current_target`]), which is the target or, when the event
    /// bubbles, the ancestor of the target that is of this class.
    ///
    /// Raw code must not derive a class of its own from a class with
    /// state: the objects of that raw class have no state written, and
    /// `state()` would read it through this view.
    pub fn object(&self) -> &'cb C {
        // SAFETY: `class_event` made the view of the current target, an
        // object of class `C` or of a subclass, for the duration of the
        // callback. `C` is zero-sized: a non-null pointer makes a valid
        // reference.
        unsafe { &*self.object.as_ptr().cast::<C>() }
    }
}

impl<'cb, C> Deref for ClassEvent<'cb, C> {
    type Target = Event<'cb>;

    fn deref(&self) -> &Event<'cb> {
        self.event
    }
}

/// LVGL's event callback of a class with an event function
/// ([`ClassOptions::on_event`], [`ClassOptions::on_draw`] or
/// [`ClassOptions::on_query`]).
///
/// LVGL calls it from `lv_obj_event_base` (`lv_obj_event.c:78-103`): from
/// `event_send_core`, for each object that receives an event, between the
/// preprocess handlers and the other handlers of the object
/// (`lv_obj_event.c:364-370`), and from the event callback of a subclass,
/// which calls `lv_obj_event_base` with its own class. In both cases
/// `lv_obj_event_base` finds this callback in the class chain of the current
/// target, so the current target is an object of class `C` or of a subclass.
/// LVGL's own widget callbacks rely on the same fact (`lv_arc_event` casts
/// the target to `lv_arc_t`). While the constructors of the base classes
/// run, and once the destructor of `C` has run, `obj->class_p` is a base
/// class (`lv_obj_class.c:153-158, 219-230`) and LVGL does not reach this
/// callback.
///
/// The callback runs the event processing of the base class first, as
/// LVGL's widgets do, and stops if the object was deleted meanwhile:
/// `lv_obj_destructor` marks the events of the object
/// (`lv_event_mark_deleted`, `lv_obj.c:1523`) and `lv_obj_event_base` then
/// returns `LV_RESULT_INVALID` (`lv_obj_event.c:100-101`). Then it runs the
/// event function as a shared handler ([`ClassEvent`]), and the draw
/// function ([`DrawEvent`]) and the restricted function ([`QueryEvent`]) as
/// restricted handlers, in one callback level. The shared and restricted
/// sets of codes do not overlap.
///
/// The event function runs where a handler of the object would run, so the
/// tiers of `events.toml` hold for it. A raw subclass reaches it from its
/// own event callback: that callback must call `lv_obj_event_base` before it
/// keeps pointers that a shared call could free, as LVGL's widgets do.
///
/// A panic aborts: the function is `extern "C"`.
unsafe extern "C" fn class_event<C: CustomClass>(
    class: *const sys::lv_obj_class_t,
    e: *mut sys::lv_event_t,
) {
    // SAFETY: a live event whose current target is an object of class `C`
    // or of a subclass (above), inside the LVGL call that sent it. LVGL
    // passes the class whose callback this is, the descriptor of `C`.
    if unsafe { sys::lv_obj_event_base(class, e) } != sys::lv_result_t_LV_RESULT_OK {
        return;
    }
    if let Some(f) = C::OPTIONS.on_event {
        // SAFETY: as above.
        let code = unsafe { sys::lv_event_get_code(e) } as u32;
        // `DELETE` is a shared code, but the object is being deleted: the
        // view below would be refused.
        if code != EventCode::DELETE.bits() {
            crate::event::dispatch(e, &mut |event| {
                // The view of the current target: none while it or an
                // ancestor is being deleted, or while its constructors may
                // still run. `dispatch` entered a callback level, so this
                // never empties the construction log.
                let Some(object) = event.current_target() else {
                    return;
                };
                f(&ClassEvent {
                    event,
                    object: NonNull::from(object).cast(),
                    _class: PhantomData,
                });
            });
        }
    }
    let (on_draw, on_query) = (C::OPTIONS.on_draw, C::OPTIONS.on_query);
    if on_draw.is_some() || on_query.is_some() {
        crate::query::dispatch(e, &mut |event| {
            if let Some(f) = on_draw {
                crate::draw::run(event, f);
            }
            if let Some(f) = on_query {
                f(event);
            }
        });
    }
}

/// LVGL's destructor of a class whose state needs a drop: drops the state
/// in place. LVGL calls it in `lv_obj_destruct`, after the `DELETE` event
/// and the deletion of the children, before the destructors of the base
/// classes (a subclass's state is dropped before its base's). The registry
/// frees the object's handle and calls the free observer later, in the
/// OBJ_ID hook of `lv_obj_destructor` (`lv_obj.c:1562`).
///
/// The drop gets no access to LVGL. It runs inside a callback level, so
/// [`Lvgl::enter`](crate::Lvgl::enter) fails there even when raw code made
/// the deletion. A panic aborts: the function is `extern "C"`.
unsafe extern "C" fn drop_state<C: CustomClass>(
    _: *const sys::lv_obj_class_t,
    object: *mut sys::lv_obj_t,
) {
    // SAFETY: LVGL runs this destructor in `lv_obj_destruct`, inside a
    // deletion that the access holder (or raw code that holds LVGL) made, on
    // its thread; the guard drops when the function returns. No other code
    // uses `depth` meanwhile: the thread that holds LVGL access is inside
    // the LVGL call that deletes, and code without access stores `req` and
    // `any_req` and updates `ticks`, but never touches `depth`.
    let _level = unsafe { crate::base::enter_unskippable() };
    // SAFETY: LVGL destroys an object of a subclass of `C` (the descriptor
    // of `C` is in its class chain), whose state `create_with` wrote, once.
    // No view of it exists: the object is being deleted.
    unsafe { ptr::drop_in_place(state_ptr::<C>(object)) }
}

/// The state of `object`, shared, for the draw function.
///
/// # Safety
///
/// `object` is a live object of class `C` or of a subclass, not being
/// deleted, and no `&mut` to its state exists for `'a`.
pub(crate) unsafe fn state_at<'a, C: CustomClass>(object: *mut sys::lv_obj_t) -> &'a C::State {
    // SAFETY: caller contract; `create_with` wrote the state.
    unsafe { &*state_ptr::<C>(object) }
}

/// The state of a view's object (`state` of a class with state). Not for
/// direct use.
#[doc(hidden)]
pub fn state_of<C>(view: &C) -> &C::State
where
    C: CustomClass + CustomBase<Chain = WithState<C>>,
{
    // The view is zero-sized: a pointer derived from it covers no byte of
    // the object, which LVGL allocated. `addr()` reads only the address and
    // exposes nothing. `with_exposed_provenance_mut` then relies on the
    // provenance that was exposed when the allocation was made: LVGL's C
    // code, and `ffi_stub.rs` under Miri (`new_object`).
    let object = ptr::with_exposed_provenance_mut(gen_support::ptr_of(view).addr());
    // SAFETY: a view is a live object of class `C` that is not being
    // deleted (invariant V): its state is written and not dropped yet, and
    // only exclusive access (no view lives then) gives `&mut` to it.
    unsafe { &*state_ptr::<C>(object) }
}

impl<C> ObjMut<'_, C>
where
    C: CustomClass + CustomBase<Chain = WithState<C>>,
{
    /// The state of the object, with exclusive access.
    pub fn state_mut(&mut self) -> &mut C::State {
        // SAFETY: a live object of class `C`, not being deleted; exclusive
        // access borrowed from `self`.
        unsafe { &mut *state_ptr::<C>(self.as_raw()) }
    }
}

/// Checks a state type at compile time. Not for direct use.
#[doc(hidden)]
pub const fn check_state<S>() {
    assert!(
        align_of::<S>() <= MAX_STATE_ALIGN,
        "the state of a custom class must not be aligned beyond 4096 bytes"
    );
    assert!(
        size_of::<S>() <= u16::MAX as usize,
        "the state of a custom class must fit in LVGL's 16-bit instance size"
    );
    // The slack needs no check: the size of a type is a multiple of its
    // alignment, so a state of at most 65,535 bytes and its slack (less than
    // the alignment) never reach 65,536 bytes. The instance of the base
    // class is added when the descriptor is written (`ready`).
}

/// A widget class defined in Rust by [`custom_class!`], with its typed
/// creation. Bring it into scope to call `create` (`use
/// lvgl_rust::CustomClass`).
///
/// # Safety
///
/// Implement it only through [`custom_class!`]: [`Widget::class`] must be
/// the address of [`descriptor`](CustomClass::descriptor), a descriptor
/// that no other class uses, and `CustomBase::ready_class` must write it
/// with `ClassDescriptor::ready::<Self>`.
///
/// [`custom_class!`]: macro@crate::custom_class
pub unsafe trait CustomClass: CustomBase<Base: CustomBase> + Sized {
    /// What the class changes from its base class.
    const OPTIONS: ClassOptions<Self>;

    /// The state of each object of the class, `()` for a class declared
    /// without state.
    ///
    /// It is `'static` and `Send`: the object keeps it after the session
    /// that created it, and a later session can run on another thread (see
    /// [`LvglAccess`](crate::LvglAccess)). It need not be `Sync`: only the
    /// holder of the access reads it, through views that are `!Send`.
    type State: Send + 'static;

    /// The storage of the class descriptor.
    #[doc(hidden)]
    fn descriptor() -> &'static ClassDescriptor;

    /// Creates an object of the class under `parent`
    /// (`lv_obj_class_create_obj`, then `lv_obj_class_init_obj`, as the
    /// `lv_<widget>_create` functions do), with the same rules as the
    /// generated `create` functions: exclusive access, the parent's
    /// structural checks ([`Error::Internal`]), [`Error::OutOfMemory`] when
    /// LVGL cannot allocate the object. The first creation writes the class
    /// descriptor ([`Error::TooSmall`] if LVGL's descriptor does not fit
    /// the crate's storage, which LVGL 9.6 never does;
    /// [`Error::InvalidArg`] if the instance with the state is larger than
    /// LVGL's limit of 65,535 bytes, the alignment slack of the states
    /// included).
    ///
    /// `states` holds the state of each class with state, from the first
    /// one under [`Obj`] to this class ([`StateInit`]). They are written
    /// into the object between the two calls, before any constructor or
    /// event can reach it. When `create_with` fails, it drops them before
    /// it returns.
    ///
    /// The new object is lent as a view borrowing the parent's `ObjMut`;
    /// exclusive calls on it go through a handle once that borrow ends.
    fn create_with<'p, P: Widget>(
        parent: &'p mut ObjMut<'_, P>,
        states: StateInit<Self>,
    ) -> Result<&'p Self, Error> {
        gen_support::check_create(parent.as_raw())?;
        // SAFETY: exclusive access through the parent's `ObjMut`.
        let class = unsafe { <Self as CustomBase>::ready_class()? };
        // SAFETY: a written descriptor whose base classes are written too;
        // exclusive access. `lv_obj_create` makes the same two calls.
        // `lv_obj_class_create_obj` only allocates the object (zeroed) and
        // adds it to the parent's children: nothing reads the states
        // before they are written.
        let object = unsafe {
            let object = sys::lv_obj_class_create_obj(class, parent.as_raw());
            if !object.is_null() {
                <Self::Chain as StateChain>::write(object, states);
                sys::lv_obj_class_init_obj(object);
            }
            object
        };
        // SAFETY: NULL or an object of this class just created; the view
        // borrows the parent's `ObjMut`.
        unsafe { gen_support::created(object) }
    }

    /// Creates an object of a class whose chain has no state, as
    /// [`create_with`](CustomClass::create_with). A class with state has
    /// its own `create(parent, state)`.
    fn create<'p, P: Widget>(parent: &'p mut ObjMut<'_, P>) -> Result<&'p Self, Error>
    where
        Self: CustomBase<Chain = NoState>,
    {
        Self::create_with(parent, ())
    }

    /// Creates an object of the class and takes ownership of it.
    ///
    /// When [`create_with`](CustomClass::create_with) fails, it drops the
    /// states. When the ownership fails after the creation (for example
    /// [`Error::RegistryFull`], the registry has no free slot), the object
    /// and its states stay alive in the tree: nothing drops them. Deleting or
    /// cleaning its parent drops them. To avoid this, create the object with
    /// `create_with` and call `own()` on the view when a slot is free.
    #[cfg(not(lvgl_rust_views_only))]
    fn create_owned_with<P: Widget>(
        parent: &mut ObjMut<'_, P>,
        states: StateInit<Self>,
    ) -> Result<Owned<Self>, Error> {
        crate::WidgetExt::own(Self::create_with(parent, states)?)
    }

    /// Creates an object of a class whose chain has no state and takes
    /// ownership of it.
    #[cfg(not(lvgl_rust_views_only))]
    fn create_owned<P: Widget>(parent: &mut ObjMut<'_, P>) -> Result<Owned<Self>, Error>
    where
        Self: CustomBase<Chain = NoState>,
    {
        Self::create_owned_with(parent, ())
    }
}

/// Defines a widget class in Rust: a view type that dereferences to its
/// base class, a class descriptor that the crate owns, typed creation
/// ([`CustomClass::create`], `create_owned`), typed handles
/// (`Handle<Battery>`) and, optionally, a state in each object.
///
/// ```no_run
/// use lvgl_rust::{ClassOptions, CustomClass, Error, Obj, ObjMut, custom_class, enums::State};
///
/// custom_class! {
///     /// A battery indicator.
///     pub struct Battery: Obj = ClassOptions::new(c"battery").width(64).height(32);
/// }
///
/// impl Battery {
///     /// Methods of the class use the API of its base classes.
///     pub fn is_charging(&self) -> bool {
///         self.has_state(State::CHECKED)
///     }
/// }
///
/// fn add_battery(parent: &mut ObjMut<'_, Obj>) -> Result<bool, Error> {
///     let battery: &Battery = Battery::create(parent)?;
///     Ok(battery.is_charging())
/// }
/// ```
///
/// A class with state gives each object a value of the state type, written
/// at the creation and dropped with the object:
///
/// ```no_run
/// use core::cell::Cell;
/// use lvgl_rust::{ClassOptions, Error, Obj, ObjMut, custom_class};
///
/// /// The charge of a battery, in percent.
/// pub struct Level {
///     percent: Cell<u8>,
/// }
///
/// custom_class! {
///     /// A battery indicator with its charge.
///     pub struct Gauge: Obj { state: Level } = ClassOptions::new(c"gauge");
/// }
///
/// fn add_gauge(parent: &mut ObjMut<'_, Obj>) -> Result<u8, Error> {
///     let gauge: &Gauge = Gauge::create(parent, Level { percent: Cell::new(80) })?;
///     // Shared access: change the state through `Cell` and similar types.
///     gauge.state().percent.set(75);
///     Ok(gauge.state().percent.get())
/// }
/// ```
///
/// A class with an event function ([`ClassOptions::on_event`]) handles the
/// events of all its objects, after its base class:
///
/// ```no_run
/// use lvgl_rust::{ClassEvent, ClassOptions, Obj, custom_class, enums::EventCode};
///
/// custom_class! {
///     /// An object that counts its clicks.
///     pub struct Counter: Obj { state: core::cell::Cell<u32> } = ClassOptions::new(c"counter")
///         .on_event(|e: &ClassEvent<'_, Counter>| {
///             if e.code() == EventCode::CLICKED {
///                 let clicks = e.object().state();
///                 clicks.set(clicks.get() + 1);
///             }
///         });
/// }
/// ```
///
/// With handles, `Handle<Battery>` is typed and `Battery` can be a component
/// root (`documentation/how-to-guides/define-a-custom-class.md`).
///
/// The syntax is `$(#[attribute])* $visibility struct Name: Base =
/// options;`, or `$(#[attribute])* $visibility struct Name: Base { state:
/// State } = options;` for a class with state, where `Base` is a
/// [`CustomBase`] ([`Obj`], another custom class, or a generated widget
/// whose creation the audit proved plain, such as `Arc` or `TextArea`),
/// `options` a constant [`ClassOptions`] expression and `State` a `Send +
/// 'static` type aligned at most to 4096 bytes. The
/// macro implements [`Widget`], [`CustomBase`], [`CustomClass`],
/// `Deref<Target = Base>` and [`IsA`](crate::IsA) of `Name` and of every
/// class that `Base` is.
///
/// A class with state also gets inherent functions: `create(parent,
/// states)` and `create_owned(parent, states)`, which call
/// [`CustomClass::create_with`] and `create_owned_with` (`states` is a
/// [`StateInit`]: the state alone over a base without state), and
/// `state(&self) -> &State`. `ObjMut::state_mut` gives `&mut State` with
/// exclusive access. A class without state over a class with state has no
/// `create(parent)`: use `create_with`, whose values are those of the base.
///
/// Objects of the class are objects of the base class: every method of the
/// base class works on them, and the structural checks apply the rules of
/// the base class. Methods written in safe Rust on `Name` are sound. Raw
/// code must not create objects of the class itself, nor of a raw class
/// derived from a class with state: the descriptor is written at the first
/// [`CustomClass::create_with`], which also writes the states that the
/// destructor drops.
#[macro_export]
macro_rules! custom_class {
    (
        $(#[$attribute:meta])*
        $visibility:vis struct $name:ident : $base:ty { state: $state:ty $(,)? } = $options:expr ;
    ) => {
        $crate::custom_class! {
            @class [$(#[$attribute])*] $visibility $name, $base, $options, $state,
            $crate::WithState<$name>
        }

        const _: () = $crate::check_custom_class_state::<$state>();

        impl $name {
            /// Creates an object of the class with its state (and the states
            /// of its custom base classes, base classes first), as
            /// `CustomClass::create_with`.
            #[allow(dead_code)]
            $visibility fn create<'p, P: $crate::Widget>(
                parent: &'p mut $crate::ObjMut<'_, P>,
                states: $crate::StateInit<Self>,
            ) -> ::core::result::Result<&'p Self, $crate::Error> {
                <Self as $crate::CustomClass>::create_with(parent, states)
            }

            $crate::__custom_class_create_owned!($visibility);

            /// The state of the object.
            #[allow(dead_code)]
            $visibility fn state(&self) -> &$state {
                $crate::custom_class_state(self)
            }
        }
    };
    (
        $(#[$attribute:meta])*
        $visibility:vis struct $name:ident : $base:ty = $options:expr ;
    ) => {
        $crate::custom_class! {
            @class [$(#[$attribute])*] $visibility $name, $base, $options, (),
            <$base as $crate::CustomBase>::Chain
        }
    };
    (
        @class [$(#[$attribute:meta])*] $visibility:vis $name:ident, $base:ty, $options:expr,
        $state:ty, $chain:ty
    ) => {
        $(#[$attribute])*
        #[repr(transparent)]
        $visibility struct $name($base);

        const _: () = ::core::assert!(::core::mem::size_of::<$name>() == 0);

        impl ::core::ops::Deref for $name {
            type Target = $base;
            #[inline]
            fn deref(&self) -> &$base {
                &self.0
            }
        }

        // SAFETY: a zero-sized `repr(transparent)` wrapper of its base,
        // whose descriptor derives from the base's and belongs to this
        // class only (the `static` below).
        unsafe impl $crate::Widget for $name {
            type Base = $base;
            #[inline]
            fn class() -> *const $crate::sys::lv_obj_class_t {
                <Self as $crate::CustomClass>::descriptor().class()
            }
        }

        // SAFETY: the two creation calls are what `CustomClass::create_with`
        // makes; the class adds no constructor to its base, only the
        // destructor of its state and the event callback of its options.
        // The chain is `WithState<Self>` for a class with state, the
        // base's otherwise.
        unsafe impl $crate::CustomBase for $name {
            type Chain = $chain;
            unsafe fn ready_class()
            -> ::core::result::Result<*const $crate::sys::lv_obj_class_t, $crate::Error> {
                // SAFETY: caller contract; the descriptor of this class.
                unsafe { <Self as $crate::CustomClass>::descriptor().ready::<Self>() }
            }
        }

        // SAFETY: the descriptor is this class's own `static`, written by
        // `ready_class` above.
        unsafe impl $crate::CustomClass for $name {
            const OPTIONS: $crate::ClassOptions<Self> = $options;
            type State = $state;
            fn descriptor() -> &'static $crate::ClassDescriptor {
                static DESCRIPTOR: $crate::ClassDescriptor = $crate::ClassDescriptor::new();
                &DESCRIPTOR
            }
        }

        // SAFETY: every object of this class is an instance of itself.
        unsafe impl $crate::IsA<$name> for $name {}
        // SAFETY: the descriptor's base class is the base's descriptor.
        unsafe impl<B: $crate::Widget> $crate::IsA<B> for $name where $base: $crate::IsA<B> {}
    };
}

/// The `create_owned` of a class with state ([`custom_class!`]), with
/// handles only. Not for direct use.
///
/// [`custom_class!`]: macro@crate::custom_class
#[cfg(not(lvgl_rust_views_only))]
#[doc(hidden)]
#[macro_export]
macro_rules! __custom_class_create_owned {
    ($visibility:vis) => {
        /// Creates an object of the class with its states, as `create`, and
        /// takes ownership of it.
        #[allow(dead_code)]
        $visibility fn create_owned<P: $crate::Widget>(
            parent: &mut $crate::ObjMut<'_, P>,
            states: $crate::StateInit<Self>,
        ) -> ::core::result::Result<$crate::Owned<Self>, $crate::Error> {
            <Self as $crate::CustomClass>::create_owned_with(parent, states)
        }
    };
}

/// Without handles, a class has no `create_owned`.
#[cfg(lvgl_rust_views_only)]
#[doc(hidden)]
#[macro_export]
macro_rules! __custom_class_create_owned {
    ($visibility:vis) => {};
}
