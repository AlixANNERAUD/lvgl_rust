//! The hand-written core: access, registry, views, ownership, deletion.

#[cfg(not(any(miri, loom)))]
pub(crate) mod ffi;
#[cfg(any(miri, loom))]
#[path = "ffi_stub.rs"]
pub(crate) mod ffi;

#[cfg(lvgl_rust_construction)]
pub(crate) mod construction;
#[cfg(feature = "heap")]
pub(crate) mod deferred;
#[cfg(feature = "deferred-delete")]
pub(crate) mod deferred_delete;
pub(crate) mod drain;
#[cfg(lvgl_rust_free_observer)]
mod free_observer;
#[cfg(not(lvgl_rust_views_only))]
pub(crate) mod handle;
#[cfg(all(not(lvgl_rust_views_only), not(lvgl_rust_docs)))]
mod hook;
mod objmut;
pub(crate) mod post;
pub(crate) mod registry;
mod session;
pub(crate) mod structural;
pub(crate) mod sync;
mod view;

#[cfg(all(lvgl_rust_construction, lvgl_rust_views_only))]
pub use construction::construction_started;
#[cfg(feature = "deferred-delete")]
pub use deferred_delete::{DeferredClass, DeferredLink};
#[cfg(lvgl_rust_free_observer)]
pub use free_observer::Freed;
#[cfg(not(lvgl_rust_views_only))]
pub use handle::{Handle, HandleCell, Owned, Tracked};
pub use objmut::ObjMut;
#[cfg(all(lv_use_keyboard, lv_use_textarea, not(lvgl_rust_views_only)))]
pub(crate) use session::enter_crate_callback;
pub use session::{DepthGuard, Lvgl, LvglAccess, Session, init, tick_inc};
#[cfg(not(lvgl_rust_views_only))]
pub use view::WidgetExt;
pub use view::{IsA, Obj, Widget};

/// The current callback depth (0 outside callbacks).
pub(crate) fn callback_depth() -> u8 {
    registry::reg().hdr.depth.get()
}

/// What the generated wrappers (`gen.rs`) use from the core.
pub(crate) mod gen_support {
    pub(crate) use super::structural::check_create;

    /// The object of a handle, under exclusive access.
    #[cfg(not(lvgl_rust_views_only))]
    pub(crate) fn resolve_obj(
        handle: crate::Handle<crate::Obj>,
    ) -> Result<*mut super::ffi::lv_obj_t, crate::Error> {
        super::registry::reg()
            .resolve(handle.raw(), super::registry::Kind::Obj, core::ptr::null())
            .map(|p| p.as_ptr().cast())
    }
    pub(crate) use super::view::{constructed_view, created, getter_view, ptr_of};
    // Shared creations and certified getters; none in some tables.
    #[allow(unused_imports)]
    pub(crate) use super::view::view;
    pub(crate) use crate::style::font;
    pub(crate) use crate::text::{borrow_str, copy_str};
}
