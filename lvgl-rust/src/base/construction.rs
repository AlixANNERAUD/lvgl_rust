//! The objects whose constructors may still run.
//!
//! LVGL builds an object in `lv_obj_class_init_obj`: it runs the
//! constructors of the class and of its bases, base first, then sends
//! `CHILD_CHANGED` and `CHILD_CREATED` to the parent
//! (`lv_obj_class.c:107-136`, `lv_obj_class.c:204-233`). A constructor
//! that creates parts sends events while its own object is incomplete: the
//! text area creates its label while `ta->label` is NULL
//! (`lv_textarea.c:848-851`), and `CHILD_CREATED` always bubbles
//! (`lv_obj_event.c:403-411`). A handler that got a view of the text area
//! could then call a shared getter that reads the NULL label.
//!
//! The OBJ_ID hook `lv_obj_assign_id` runs at the end of
//! `lv_obj_constructor` (`lv_obj.c:1510-1512`), the constructor of the
//! root class, which runs first: the start of a construction is visible.
//! Its end is not: after the last constructor, LVGL calls nothing that the
//! crate defines. So the log keeps every object whose construction started
//! since the last [`settle`], and [`settle`] runs only at depth 0, where no
//! LVGL call runs and so no constructor either. Views made in callbacks
//! refuse the logged objects ([`under_construction`]). An object of
//! `lv_obj_class` is complete when the hook runs (it has no other
//! constructor): it is not logged.
//!
//! LVGL sends `CHILD_CREATED` only after the constructors of its parameter
//! have returned: [`finished`] removes the parameter from the log.
//!
//! The log has [`CAPACITY`] entries. When a construction finds no free
//! entry, every object that is not of `lv_obj_class` counts as under
//! construction until the next [`settle`].
//!
//! Every field is read and written by the token holder only, like the
//! `Cell` fields of the registry: LVGL calls the hook inside a call that the
//! token holder made.

use super::ffi::{self, lv_obj_class_t, lv_obj_t};
use core::{cell::Cell, ptr};

/// Number of objects the log holds before it overflows.
pub(crate) const CAPACITY: usize = 8;

/// `len` after a construction found no free entry.
const OVERFLOW: u8 = u8::MAX;

struct Log {
    /// The logged objects: the first `len` entries, of which null ones are
    /// free.
    objects: [Cell<*mut lv_obj_t>; CAPACITY],
    len: Cell<u8>,
}

// SAFETY: only the token holder reads or writes the log (see the module
// documentation).
unsafe impl Sync for Log {}

static LOG: Log = Log {
    objects: [const { Cell::new(ptr::null_mut()) }; CAPACITY],
    len: Cell::new(0),
};

/// The logged entries. After an overflow, `len` is past the end and every
/// entry is yielded.
fn logged() -> impl Iterator<Item = &'static Cell<*mut lv_obj_t>> {
    LOG.objects.iter().take(LOG.len.get().into())
}

/// Records that the construction of `object`, of class `class`, started.
/// Called from `lv_obj_assign_id`, under the token.
pub(crate) fn started(class: *const lv_obj_class_t, object: *mut lv_obj_t) {
    if class == ffi::obj_class() {
        return;
    }
    let len = LOG.len.get();
    // `OVERFLOW` is past the end: nothing is appended after an overflow.
    if let Some(entry) = LOG.objects.get(usize::from(len)) {
        entry.set(object);
        LOG.len.set(len + 1);
    } else if let Some(entry) = logged().find(|entry| entry.get().is_null()) {
        entry.set(object);
    } else {
        LOG.len.set(OVERFLOW);
    }
}

/// Records that the constructors of `object` have returned.
pub(crate) fn finished(object: *mut lv_obj_t) {
    for entry in logged() {
        if entry.get() == object {
            entry.set(ptr::null_mut());
        }
    }
}

/// Empties the log.
///
/// Call it only at depth 0: no LVGL call runs there, so every construction
/// has finished.
pub(crate) fn settle() {
    debug_assert_eq!(super::registry::reg().hdr.depth.get(), 0);
    LOG.len.set(0);
}

/// Whether the constructors of `o` may still run.
///
/// # Safety
///
/// `o` must be a live object, under the token.
pub(crate) unsafe fn under_construction(o: *mut lv_obj_t) -> bool {
    if LOG.len.get() == OVERFLOW {
        // SAFETY: caller contract.
        return (unsafe { ffi::obj_class_of(o) }) != ffi::obj_class();
    }
    logged().any(|entry| entry.get() == o)
}

/// Records the start of a construction for a host that defines the OBJ_ID
/// hooks in views-only mode. Call it from the host's `lv_obj_assign_id`,
/// with the arguments LVGL passes. Without this call, a handler can get a
/// view of an object whose constructors still run.
///
/// # Safety
///
/// Call it only from `lv_obj_assign_id`, which LVGL calls inside a call of
/// the session holder.
#[cfg(lvgl_rust_host_hooks)]
pub unsafe fn construction_started(class: *const lv_obj_class_t, object: *mut lv_obj_t) {
    started(class, object);
}
