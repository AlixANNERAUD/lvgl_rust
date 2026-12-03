//! Widget classes defined in Rust ([`custom_class!`]). A custom class adds
//! no constructor, destructor or event callback to its base class, so the
//! structural checks apply the rules of its nearest base class that is not
//! a custom class (`base/structural.rs`).
//!
//! The descriptor is a `static` [`ClassDescriptor`]. LVGL's `lv_obj_class_t`
//! is private, with bitfields and fields that depend on `lv_conf.h`, so the
//! C shim `lvgl_sys_obj_class_init` writes it at the first creation, under
//! exclusive access. Until then only its address is used (`lv_obj_has_class`
//! compares addresses). Each written descriptor joins a list that the
//! structural checks read. Only the token holder uses the list.
//!
//! [`custom_class!`]: macro@crate::custom_class

use crate::{Error, Obj, ObjMut, Widget, base::gen_support, sys};
use core::{
    cell::{Cell, UnsafeCell},
    ffi::CStr,
    mem::MaybeUninit,
    ptr,
};

#[cfg(not(lvgl_rust_views_only))]
use crate::Owned;

/// What a custom class changes from its base class. Build it in a `const`
/// context: [`custom_class!`] stores it as [`CustomClass::OPTIONS`].
///
/// ```no_run
/// # use lvgl_rust::ClassOptions;
/// const OPTIONS: ClassOptions = ClassOptions::new(c"battery").width(48).group_default(true);
/// ```
///
/// [`custom_class!`]: macro@crate::custom_class
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClassOptions {
    name: &'static CStr,
    width: i32,
    height: i32,
    editable: Option<bool>,
    group_default: Option<bool>,
    theme_inheritable: bool,
}

impl ClassOptions {
    /// Options that change only the name of the class (`name` in
    /// `lv_obj_class_t`, used by LVGL's logs and object names): the class
    /// takes the default size, the editable flag and the group flag of its
    /// base class, and the theme styles it as its base class.
    pub const fn new(name: &'static CStr) -> Self {
        Self {
            name,
            width: 0,
            height: 0,
            editable: None,
            group_default: None,
            theme_inheritable: true,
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
/// `LV_USE_OBJ_PROPERTY_NAME`). The shim refuses a smaller buffer.
const STORAGE_WORDS: usize = 16;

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
        }
    }

    /// The address of the class descriptor (written or not).
    pub const fn class(&self) -> *const sys::lv_obj_class_t {
        self.storage.get().cast_const().cast()
    }

    /// Writes the descriptor of class `C` the first time, then returns its
    /// address. A custom base class is written first: LVGL reads the
    /// fields of every base class when it creates an object.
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
        let options = C::OPTIONS;
        let descriptor = sys::lvgl_sys_obj_class_descriptor_t {
            base_class: base,
            constructor_cb: None,
            destructor_cb: None,
            event_cb: None,
            name: options.name.as_ptr(),
            width_def: options.width,
            height_def: options.height,
            instance_size: 0,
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
            // 9.6, whose largest is 104 bytes (64-bit targets, with every
            // `LV_USE_OBJ_PROPERTY*` field).
            return Err(Error::TooSmall);
        }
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
///   if the marker names another class than the widget's.
///
/// The creation functions of other widgets do more: the message box creates
/// its content part in `lv_msgbox_create` (`lv_msgbox.c:127-134`), and
/// lvgl-rust wraps the tile view's scroll handler in `TileView::create`. A
/// subclass created with the two calls would miss those steps, so these
/// widgets are not a `CustomBase`.
///
/// The audit measures `lvgl-rust/conf`, where `LV_USE_LOG` is 0. With
/// `LV_USE_LOG 1` the C creation functions of a few widgets also log
/// (`lv_log_add`, and the deprecation warnings of `LV_LOG_DEPRECATED`).
/// `CustomClass::create` skips that logging.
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
unsafe impl CustomBase for Obj {}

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
    const OPTIONS: ClassOptions;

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
    /// the crate's storage, which LVGL 9.6 never does).
    ///
    /// The new object is lent as a view borrowing the parent's `ObjMut`;
    /// exclusive calls on it go through a handle once that borrow ends.
    fn create<'p, P: Widget>(parent: &'p mut ObjMut<'_, P>) -> Result<&'p Self, Error> {
        gen_support::check_create(parent.as_raw())?;
        // SAFETY: exclusive access through the parent's `ObjMut`.
        let class = unsafe { <Self as CustomBase>::ready_class()? };
        // SAFETY: a written descriptor whose base classes are written too;
        // exclusive access. `lv_obj_create` makes the same two calls.
        let object = unsafe {
            let object = sys::lv_obj_class_create_obj(class, parent.as_raw());
            if !object.is_null() {
                sys::lv_obj_class_init_obj(object);
            }
            object
        };
        // SAFETY: NULL or an object of this class just created; the view
        // borrows the parent's `ObjMut`.
        unsafe { gen_support::created(object) }
    }

    /// Creates an object of the class and takes ownership of it.
    #[cfg(not(lvgl_rust_views_only))]
    fn create_owned<P: Widget>(parent: &mut ObjMut<'_, P>) -> Result<Owned<Self>, Error> {
        crate::WidgetExt::own(Self::create(parent)?)
    }
}

/// Defines a widget class in Rust: a view type that dereferences to its
/// base class, a class descriptor that the crate owns, typed creation
/// ([`CustomClass::create`], `create_owned`) and typed handles
/// (`Handle<Battery>`).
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
/// With handles, `Handle<Battery>` is typed and `Battery` can be a component
/// root (`documentation/how-to-guides/define-a-custom-class.md`).
///
/// The syntax is `$(#[attribute])* $visibility struct Name: Base =
/// options;`, where `Base` is a [`CustomBase`] ([`Obj`], another custom
/// class, or a generated widget whose creation the audit proved plain, such
/// as `Arc` or `TextArea`) and `options` a constant [`ClassOptions`] expression. The macro
/// implements [`Widget`], [`CustomBase`], [`CustomClass`],
/// `Deref<Target = Base>` and [`IsA`](crate::IsA) of `Name` and of every
/// class that `Base` is.
///
/// Objects of the class are objects of the base class: every method of the
/// base class works on them, and the structural checks apply the rules of
/// the base class. Methods written in safe Rust on `Name` are sound. Raw
/// code must not create objects of the class itself: the descriptor is
/// written at the first [`CustomClass::create`].
#[macro_export]
macro_rules! custom_class {
    (
        $(#[$attribute:meta])*
        $visibility:vis struct $name:ident : $base:ty = $options:expr ;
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

        // SAFETY: the two creation calls are what `CustomClass::create`
        // makes; the class adds no callback to its base.
        unsafe impl $crate::CustomBase for $name {
            unsafe fn ready_class()
            -> ::core::result::Result<*const $crate::sys::lv_obj_class_t, $crate::Error> {
                // SAFETY: caller contract; the descriptor of this class.
                unsafe { <Self as $crate::CustomClass>::descriptor().ready::<Self>() }
            }
        }

        // SAFETY: the descriptor is this class's own `static`, written by
        // `ready_class` above.
        unsafe impl $crate::CustomClass for $name {
            const OPTIONS: $crate::ClassOptions = $options;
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
