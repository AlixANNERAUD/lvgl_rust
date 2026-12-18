//! LVGL's OBJ_ID hooks (`LV_USE_OBJ_ID 1`, `LV_OBJ_ID_AUTO_ASSIGN 1`,
//! `LV_USE_OBJ_ID_BUILTIN 0`). With handles, `obj->id` holds the object's
//! slot index + 1 (0: untracked). `lv_obj_free_id` runs at the end of every
//! object's destructor, whatever the deletion path, and keeps the registry
//! in sync.
//!
//! Views-only mode has no registry. The hooks then only log constructions
//! (`lv_obj_assign_id`) and leave `obj->id` to LVGL's callers: raw code may
//! write it with `lv_obj_set_id`, and no crate code reads it. Every object
//! has id 0 unless raw code writes another value, so
//! `lv_obj_stringify_id` gives NULL (`lv_obj_dump_tree` then prints
//! `obj0`).
//!
//! The crate always defines `lv_obj_assign_id`, so the log of objects under
//! construction cannot be skipped. The `host-object-ids` feature (cfg
//! `lvgl_rust_host_hooks`, views-only mode) leaves the four other hooks to
//! the application, and `lv_obj_assign_id` then calls the application's
//! `lvgl_rust_host_assign_id` after it logged the construction.

#[cfg(not(lvgl_rust_host_hooks))]
use super::ffi;
#[cfg(not(lvgl_rust_views_only))]
use super::registry::reg;
#[cfg(not(lvgl_rust_host_hooks))]
use core::ffi::{c_char, c_int, c_void};
use lvgl_rust_sys::{lv_obj_class_t, lv_obj_t};

#[cfg(lvgl_rust_host_hooks)]
unsafe extern "C" {
    /// Defined by the application with `host-object-ids`: the part of
    /// `lv_obj_assign_id` that gives the object an id. It runs after the
    /// crate logged the construction, inside the same LVGL call.
    fn lvgl_rust_host_assign_id(class: *const lv_obj_class_t, obj: *mut lv_obj_t);
}

/// Ids are assigned lazily, when safe code first takes a handle. LVGL calls
/// this hook at the end of `lv_obj_constructor`, before the constructors of
/// the subclasses: it records that a construction started.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lv_obj_assign_id(class: *const lv_obj_class_t, obj: *mut lv_obj_t) {
    super::construction::started(class, obj);
    #[cfg(lvgl_rust_host_hooks)]
    // SAFETY: the application's function has the contract of
    // `lv_obj_assign_id`, with the same arguments. It runs inside a
    // construction that raw code can start with no session, at depth 0, so
    // it runs inside a callback level: `Lvgl::enter` fails there. The
    // level is never skipped, since the host gives every object an id. LVGL
    // runs the hook on the thread that holds access to it.
    unsafe {
        let _level = super::enter_unskippable();
        lvgl_rust_host_assign_id(class, obj)
    };
}

#[cfg(not(lvgl_rust_host_hooks))]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lv_obj_free_id(obj: *mut lv_obj_t) {
    #[cfg(not(lvgl_rust_views_only))]
    if !obj.is_null() {
        // SAFETY: LVGL passes the object being destroyed.
        let id = unsafe { ffi::obj_id(obj) };
        reg().on_free(obj, id);
    }
    // Without handles, nothing is tracked: nothing to release.
    #[cfg(lvgl_rust_views_only)]
    let _ = obj;
}

/// With handles, only the registry sets ids: `NULL` untracks the object, as
/// the builtin frees the old id first; other values are ignored. Without
/// handles, nothing reads the id: the value is stored as the builtin does.
#[cfg(not(lvgl_rust_host_hooks))]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lv_obj_set_id(obj: *mut lv_obj_t, id: *mut c_void) {
    #[cfg(not(lvgl_rust_views_only))]
    {
        debug_assert!(id.is_null(), "lv_obj_set_id is reserved to lvgl-rust");
        if obj.is_null() || !id.is_null() {
            return;
        }
        // SAFETY: LVGL API contract: `obj` is a live object.
        unsafe {
            lv_obj_free_id(obj);
            ffi::obj_set_id(obj, 0);
        }
    }
    #[cfg(lvgl_rust_views_only)]
    if !obj.is_null() {
        // SAFETY: LVGL API contract: `obj` is a live object.
        unsafe { ffi::obj_set_id(obj, id.addr()) };
    }
}

#[cfg(not(lvgl_rust_host_hooks))]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lv_obj_id_compare(a: *const c_void, b: *const c_void) -> c_int {
    (a != b) as c_int
}

/// Without handles, gives NULL: LVGL calls this function only from
/// `lv_obj_dump_tree`, which accepts NULL and prints `obj0` (`lv_obj_tree.c`).
#[cfg(all(lvgl_rust_views_only, not(lvgl_rust_host_hooks)))]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lv_obj_stringify_id(
    _: *mut lv_obj_t,
    _: *mut c_char,
    _: u32,
) -> *const c_char {
    core::ptr::null()
}

/// Writes `#<slot index + 1>` (`#0` when untracked).
#[cfg(not(lvgl_rust_views_only))]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lv_obj_stringify_id(
    obj: *mut lv_obj_t,
    buf: *mut c_char,
    len: u32,
) -> *const c_char {
    if obj.is_null() || buf.is_null() || len == 0 {
        return core::ptr::null();
    }
    // SAFETY: LVGL passes a live object and a buffer of `len` bytes.
    let (mut id, out) = unsafe {
        (
            ffi::obj_id(obj),
            core::slice::from_raw_parts_mut(buf.cast::<u8>(), len as usize),
        )
    };
    // Iterators only: no bounds check, no panic path.
    let mut digits = [0u8; 20];
    let mut count = 0;
    for digit in digits.iter_mut() {
        *digit = b'0' + (id % 10) as u8;
        count += 1;
        id /= 10;
        if id == 0 {
            break;
        }
    }
    let text = core::iter::once(b'#').chain(digits.iter().take(count).rev().copied());
    let mut written = 0;
    let room = out.len() - 1;
    for (dst, byte) in out.iter_mut().take(room).zip(text) {
        *dst = byte;
        written += 1;
    }
    if let Some(end) = out.get_mut(written) {
        *end = 0;
    }
    buf
}

/// Keeps the hooks linked: LVGL's archive references them, but the linker
/// only pulls the object file defining them if Rust code does too.
pub(crate) fn keep() {
    #[cfg(lvgl_rust_host_hooks)]
    let hooks: [*const (); 1] = [lv_obj_assign_id as *const ()];
    #[cfg(not(lvgl_rust_host_hooks))]
    let hooks: [*const (); 5] = [
        lv_obj_assign_id as *const (),
        lv_obj_free_id as *const (),
        lv_obj_set_id as *const (),
        lv_obj_id_compare as *const (),
        lv_obj_stringify_id as *const (),
    ];
    core::hint::black_box(hooks);
}
