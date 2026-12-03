//! The system layer: LVGL keeps pointers to its children (the cursor of a
//! pointer device, `lv_indev.c:465` and `785-787`; the labels of the
//! monitors, `lv_sysmon.c:107`), so safe code can read it but cannot delete,
//! own, move, reorder or clean its children, or add children to it. Raw
//! calls create the devices, the cursor and the overlays, as other components
//! of an application would.
//!
//! The vendored configuration has `LV_USE_SYSMON 0`: a raw label on the system
//! layer stands for a monitor label (the same place, the same kind of owner).
//! Handles are needed for `delete_later`, `own` and `set_parent`, so most
//! tests are skipped in views-only mode. The refusals that need no handle
//! run in both modes (`the_system_layer_is_closed_without_handles`).

#[cfg(not(lvgl_rust_views_only))]
use core::ptr::NonNull;
#[cfg(not(lvgl_rust_views_only))]
use lvgl_rust::WidgetExt;
use lvgl_rust::{Error, Lvgl, LvglAccess, Obj, Session, sys};
use std::sync::{Mutex, MutexGuard};

static LOCK: Mutex<bool> = Mutex::new(false);

struct Guard(MutexGuard<'static, bool>);

// SAFETY: a guard of the mutex serializing every test's LVGL calls.
unsafe impl LvglAccess for Guard {}

fn guard() -> Guard {
    Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()))
}

/// Starts LVGL and a display (once) or enters the session again.
fn session(guard: &mut Guard) -> Session<'_> {
    if !*guard.0 {
        *guard.0 = true;
        let lv = lvgl_rust::init(guard).unwrap();
        // SAFETY: session held. The first display is the default one.
        unsafe { sys::lv_display_create(240, 160) };
        lv
    } else {
        Lvgl::enter(guard).unwrap()
    }
}

fn system_layer() -> *mut sys::lv_obj_t {
    // SAFETY: the test lock is held.
    unsafe { sys::lv_layer_sys() }
}

fn child_count(parent: *mut sys::lv_obj_t) -> u32 {
    // SAFETY: the test lock is held, `parent` is live.
    unsafe { sys::lv_obj_get_child_count(parent) }
}

#[cfg(not(lvgl_rust_views_only))]
/// A pointer device whose cursor is `cursor`, as raw code sets it up: LVGL
/// moves the cursor to the system layer and keeps a pointer to it.
fn pointer_device(cursor: *mut sys::lv_obj_t) -> *mut sys::lv_indev_t {
    // SAFETY: the test lock is held, `cursor` is live.
    unsafe {
        let device = sys::lv_indev_create();
        sys::lv_indev_set_type(device, sys::lv_indev_type_t_LV_INDEV_TYPE_POINTER);
        sys::lv_indev_set_cursor(device, cursor);
        device
    }
}

#[cfg(not(lvgl_rust_views_only))]
/// Every refusal for the child `child` of the system layer, and the checks
/// that nothing changed.
fn assert_child_is_closed(lv: &mut Lvgl, child: *mut sys::lv_obj_t) {
    let layer = system_layer();
    let before = child_count(layer);
    let screen = lv.screen_active().unwrap().handle().unwrap();
    let layer_handle = lv.layer_sys().unwrap().handle().unwrap();

    // Routes to the child: the layer view, and `get_screen` of its descendants.
    let view = lv.layer_sys().unwrap().child(0).unwrap();
    assert_eq!(view.as_ptr(), child);
    assert_eq!(view.delete_later(), Err(Error::Internal));
    assert_eq!(view.own().err(), Some(Error::Internal));
    let handle = view.handle().unwrap();
    {
        let mut edit = handle.get_mut(lv).unwrap();
        assert_eq!(edit.set_parent(screen), Err(Error::Internal));
        assert_eq!(edit.move_to_index(0), Err(Error::Internal));
        // `delete` consumes the access.
        assert_eq!(edit.delete(), Err(Error::Internal));
    }
    assert_eq!(child_count(layer), before);
    // SAFETY: the test lock is held, both objects are live.
    assert_eq!(unsafe { sys::lv_obj_get_parent(child) }, layer);

    // The layer itself.
    let layer_view = lv.layer_sys().unwrap();
    assert_eq!(layer_view.clean_later(), Err(Error::Internal));
    assert_eq!(layer_view.delete_later(), Err(Error::Internal));
    {
        let mut edit = lv.edit(|lv| lv.layer_sys()).unwrap();
        assert_eq!(edit.clean(), Err(Error::Internal));
        // No child is created in it ...
        assert_eq!(Obj::create(&mut edit).err(), Some(Error::Internal));
        assert_eq!(Obj::create_owned(&mut edit).err(), Some(Error::Internal));
        assert_eq!(edit.delete(), Err(Error::Internal));
    }
    // ... and none is moved into it.
    let moved = Obj::create_owned(&mut lv.screen_active_mut().unwrap()).unwrap();
    let moved_handle = moved.handle();
    assert_eq!(
        moved_handle.get_mut(lv).unwrap().set_parent(layer_handle),
        Err(Error::Internal)
    );
    moved.delete(lv).unwrap();
    assert_eq!(child_count(layer), before);
}

#[cfg(not(lvgl_rust_views_only))]
#[test]
fn the_cursor_of_a_pointer_device_stays() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let layer = system_layer();
    assert_eq!(child_count(layer), 0);

    // SAFETY: session held, live parent.
    let cursor = unsafe { sys::lv_obj_create(sys::lv_screen_active()) };
    let device = pointer_device(cursor);
    // SAFETY: as above.
    assert_eq!(unsafe { sys::lv_obj_get_parent(cursor) }, layer);

    assert_child_is_closed(&mut lv, cursor);

    // SAFETY: session held; the device keeps its pointer to the cursor until
    // it is deleted.
    unsafe {
        sys::lv_indev_delete(device);
        sys::lv_obj_delete(cursor);
    }
    assert_eq!(child_count(layer), 0);
}

#[cfg(not(lvgl_rust_views_only))]
#[test]
fn the_labels_of_a_monitor_stay() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let layer = system_layer();
    assert_eq!(child_count(layer), 0);

    // `lv_sysmon.c:107`: the label is a child of the system layer.
    // SAFETY: session held, live parent.
    let label = unsafe { sys::lv_label_create(layer) };
    assert_child_is_closed(&mut lv, label);

    // SAFETY: session held, live object.
    unsafe { sys::lv_obj_delete(label) };
    assert_eq!(child_count(layer), 0);
}

#[cfg(not(lvgl_rust_views_only))]
#[test]
fn get_screen_of_an_object_under_the_system_layer_gives_the_same_refusals() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let layer = system_layer();

    // SAFETY: session held, live parents. An overlay of the host with a
    // child of its own: LVGL holds pointers to the direct children of the
    // layer only.
    let (overlay, inner) = unsafe {
        let overlay = sys::lv_obj_create(layer);
        (overlay, sys::lv_obj_create(overlay))
    };
    // SAFETY: session held, live object.
    let inner_view = unsafe { Obj::from_raw(&lv, NonNull::new(inner).unwrap()) };
    let reached = inner_view.get_screen().unwrap();
    assert_eq!(reached.as_ptr(), layer);
    assert_eq!(reached.clean_later(), Err(Error::Internal));
    assert_eq!(
        reached.child(0).unwrap().delete_later(),
        Err(Error::Internal)
    );
    let reached = reached.handle().unwrap();
    assert_eq!(
        reached.get_mut(&mut lv).unwrap().clean(),
        Err(Error::Internal)
    );
    assert_eq!(child_count(layer), 1);

    // Deeper objects are the application's: LVGL holds no pointer to them.
    let inner = lv.layer_sys().unwrap().child(0).unwrap().child(0).unwrap();
    let inner = inner.handle().unwrap();
    inner.get_mut(&mut lv).unwrap().delete().unwrap();
    let overlay_handle = lv.layer_sys().unwrap().child(0).unwrap().handle().unwrap();
    let mut edit = overlay_handle.get_mut(&mut lv).unwrap();
    let child = Obj::create_owned(&mut edit);
    // The overlay is a child of the layer, not the layer: it takes children.
    assert!(child.is_ok());
    assert_eq!(edit.clean(), Ok(()));
    drop(child);

    // SAFETY: session held, live object.
    unsafe { sys::lv_obj_delete(overlay) };
    assert_eq!(child_count(layer), 0);
}

#[cfg(not(lvgl_rust_views_only))]
#[test]
fn the_top_and_bottom_layers_stay_open() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let layers = [
        lv.layer_top().unwrap().handle().unwrap(),
        lv.layer_bottom().unwrap().handle().unwrap(),
    ];
    for layer in layers {
        let mut edit = layer.get_mut(&mut lv).unwrap();
        let child = Obj::create_owned(&mut edit).unwrap();
        let handle = child.handle();
        assert_eq!(edit.clean(), Ok(()));
        assert_eq!(handle.get_mut(&mut lv).err(), Some(Error::Dead));
        drop(child);
    }
}

/// The refusals that need no handle, in both modes: an exclusive access to
/// a child of the system layer (a raw label, standing for a monitor label)
/// cannot delete it or reorder it, and cannot move another object into the
/// layer; an exclusive access to the layer cannot clean or delete it, and
/// creates no child in it. Views-only mode has no handles, so it reaches
/// the objects through `Lvgl::edit`.
#[test]
fn the_system_layer_is_closed_without_handles() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let layer = system_layer();
    assert_eq!(child_count(layer), 0);

    // SAFETY: session held, live parent.
    let label = unsafe { sys::lv_label_create(layer) };
    {
        let mut child = lv.edit(|lv| lv.layer_sys()?.child(0)).unwrap();
        assert_eq!(child.view().as_ptr(), label);
        assert_eq!(child.move_to_index(0), Err(Error::Internal));
        assert_eq!(
            child.set_parent_to(|lv| lv.screen_active()),
            Err(Error::Internal)
        );
        // `delete` consumes the access.
        assert_eq!(child.delete(), Err(Error::Internal));
    }
    {
        let mut edit = lv.edit(|lv| lv.layer_sys()).unwrap();
        assert_eq!(edit.clean(), Err(Error::Internal));
        assert_eq!(Obj::create(&mut edit).err(), Some(Error::Internal));
        assert_eq!(edit.delete(), Err(Error::Internal));
    }
    // An object of the application cannot move into the layer.
    Obj::create(&mut lv.screen_active_mut().unwrap()).unwrap();
    let mut moved = lv.edit(|lv| lv.screen_active()?.child(-1)).unwrap();
    assert_eq!(
        moved.set_parent_to(|lv| lv.layer_sys()),
        Err(Error::Internal)
    );
    moved.delete().unwrap();

    assert_eq!(child_count(layer), 1);
    // SAFETY: session held, live object.
    assert_eq!(unsafe { sys::lv_obj_get_parent(label) }, layer);
    // SAFETY: as above.
    unsafe { sys::lv_obj_delete(label) };
    assert_eq!(child_count(layer), 0);
}
