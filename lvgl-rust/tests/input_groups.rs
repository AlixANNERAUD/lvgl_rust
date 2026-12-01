//! Input devices and focus groups, read through views: the devices and
//! groups of the crate and those that raw code created.
#![cfg(not(lvgl_rust_views_only))]

use lvgl_rust::{
    GroupView, Indev, IndevCell, IndevData, IndevKind, Lvgl, LvglAccess, Obj, Read, Session, sys,
    widgets::Button,
};
use std::sync::{Mutex, MutexGuard};

static LOCK: Mutex<bool> = Mutex::new(false);

struct Guard(MutexGuard<'static, bool>);

// SAFETY: a guard of the mutex serializing every test's LVGL calls.
unsafe impl LvglAccess for Guard {}

fn guard() -> Guard {
    Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()))
}

/// Starts LVGL (once) or enters the session again. Entering drains the
/// deletions that dropped owners requested.
fn session(guard: &mut Guard) -> Session<'_> {
    if !*guard.0 {
        *guard.0 = true;
        let lv = lvgl_rust::init(guard).unwrap();
        // SAFETY: session held.
        unsafe { sys::lv_display_create(240, 160) };
        lv
    } else {
        Lvgl::enter(guard).unwrap()
    }
}

/// The group of the listed device `device`.
fn group_of(lv: &Lvgl, device: *mut sys::lv_indev_t) -> Option<GroupView<'_>> {
    let view = lv.input_devices().find(|v| v.as_ptr() == device);
    view.expect("the device is listed").group()
}

struct Keys;

impl Read for Keys {
    fn read(&mut self, _: &mut IndevData<'_>) {}
}

static KEYS: IndevCell<Keys> = IndevCell::new();

/// A device that raw code creates. It has no reader: these tests never run
/// LVGL's timers.
fn raw_device(kind: Option<sys::lv_indev_type_t>) -> *mut sys::lv_indev_t {
    // SAFETY: session held by the caller.
    unsafe {
        let device = sys::lv_indev_create();
        if let Some(kind) = kind {
            sys::lv_indev_set_type(device, kind);
        }
        device
    }
}

#[test]
fn input_devices_include_devices_the_crate_did_not_create() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let before = lv.input_devices().count();

    let keypad = Indev::create(&mut lv, &KEYS, Keys, IndevKind::Keypad).unwrap();
    let encoder = raw_device(Some(sys::lv_indev_type_t_LV_INDEV_TYPE_ENCODER));
    let pointer = raw_device(Some(sys::lv_indev_type_t_LV_INDEV_TYPE_POINTER));
    let untyped = raw_device(None);

    {
        let views: Vec<_> = lv.input_devices().collect();
        assert_eq!(views.len(), before + 4);
        let kind_of = |device| {
            let view = views.iter().find(|v| v.as_ptr() == device);
            view.expect("the device is listed").kind()
        };
        assert_eq!(kind_of(encoder), Some(IndevKind::Encoder));
        assert_eq!(kind_of(pointer), Some(IndevKind::Pointer));
        // A device whose type is not set has no kind.
        assert_eq!(kind_of(untyped), None);
        // The view of the crate's device is the one that `is` it.
        let own: Vec<_> = views.iter().filter(|v| v.is(&keypad)).collect();
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].kind(), Some(IndevKind::Keypad));
        assert_eq!(*own[0], keypad.view(&lv));
        assert_eq!(own[0].as_ptr(), keypad.as_ptr());
    }

    // The iteration ends and stays ended.
    let mut devices = lv.input_devices();
    assert_eq!(devices.by_ref().count(), before + 4);
    assert_eq!(devices.next(), None);
    assert_eq!(devices.next(), None);

    for device in [encoder, pointer, untyped] {
        // SAFETY: session held; no view of the device is left.
        unsafe { sys::lv_indev_delete(device) };
    }
    assert_eq!(lv.input_devices().count(), before + 1);
    keypad.delete(&mut lv);
    assert_eq!(lv.input_devices().count(), before);
}

#[test]
fn a_device_reports_its_group() {
    let mut guard = guard();
    let mut lv = session(&mut guard);

    let owned = lv.create_group().unwrap();
    let group = owned.handle();
    let mut keypad = Indev::create(&mut lv, &KEYS, Keys, IndevKind::Keypad).unwrap();
    assert_eq!(keypad.view(&lv).group(), None);

    keypad.set_group(&mut lv, Some(group)).unwrap();
    let view = keypad.view(&lv).group().expect("the keypad has a group");
    assert_eq!(view.handle(), Some(group));
    assert_eq!(group.get(&lv), Ok(view));

    // A group that raw code made and gave to a raw encoder: the view works,
    // the group has no handle.
    let raw_group = {
        // SAFETY: session held.
        unsafe { sys::lv_group_create() }
    };
    let encoder = raw_device(Some(sys::lv_indev_type_t_LV_INDEV_TYPE_ENCODER));
    let pointer = raw_device(Some(sys::lv_indev_type_t_LV_INDEV_TYPE_POINTER));
    // SAFETY: session held; live device and group.
    unsafe {
        sys::lv_indev_set_group(encoder, raw_group);
        // LVGL keeps a group only for keypads and encoders.
        sys::lv_indev_set_group(pointer, raw_group);
    }
    let foreign = group_of(&lv, encoder).expect("the encoder has a group");
    assert_eq!(foreign.as_ptr(), raw_group);
    assert_eq!(foreign.handle(), None);
    assert_eq!(foreign.obj_count(), 0);
    assert_ne!(foreign, view);
    assert_eq!(group_of(&lv, pointer), None);

    // A dropped owner asks for the deletion: the group has no usable handle
    // until LVGL deletes it at the next drain, which detaches it.
    drop(owned);
    assert_eq!(keypad.view(&lv).group().unwrap().handle(), None);
    drop(lv);
    let mut lv = session(&mut guard);
    assert_eq!(keypad.view(&lv).group(), None);
    assert_eq!(group.get(&lv), Err(lvgl_rust::Error::Dead));

    // Raw code deletes its group: LVGL detaches the encoder.
    // SAFETY: session held; no view of the group is left.
    unsafe { sys::lv_group_delete(raw_group) };
    assert_eq!(group_of(&lv, encoder), None);

    for device in [encoder, pointer] {
        // SAFETY: as above.
        unsafe { sys::lv_indev_delete(device) };
    }
    keypad.delete(&mut lv);
}

#[test]
fn a_group_lists_its_objects() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let (first, second, outside) = {
        let mut screen = lv.screen_active_mut().unwrap();
        (
            Button::create_owned(&mut screen).unwrap(),
            Button::create_owned(&mut screen).unwrap(),
            Button::create_owned(&mut screen).unwrap(),
        )
    };
    let owned = lv.create_group().unwrap();
    let group = owned.handle();

    // An empty group.
    {
        let view = group.get(&lv).unwrap();
        assert_eq!(view.obj_count(), 0);
        assert!(view.obj_at(0).is_none());
        assert!(view.focused().is_none());
    }

    group.add_obj(&mut lv, first.handle().upcast()).unwrap();
    group.add_obj(&mut lv, second.handle().upcast()).unwrap();
    let pointer = |button: &lvgl_rust::Owned<Button>| button.get(&lv).unwrap().as_ptr();
    let (first_ptr, second_ptr) = (pointer(&first), pointer(&second));

    let view = group.get(&lv).unwrap();
    assert_eq!(view.obj_count(), 2);
    assert_eq!(view.obj_at(0).map(Obj::as_ptr), Some(first_ptr));
    assert_eq!(view.obj_at(1).map(Obj::as_ptr), Some(second_ptr));
    // An index past the end is not an error, and reads nothing.
    assert!(view.obj_at(2).is_none());
    assert!(view.obj_at(u32::MAX).is_none());
    assert_eq!(view.focused().map(Obj::as_ptr), Some(first_ptr));

    // The group of an object, and none for an object in no group.
    assert_eq!(first.get(&lv).unwrap().group(), Some(view));
    assert_eq!(
        second.get(&lv).unwrap().group().unwrap().handle(),
        Some(group)
    );
    assert_eq!(outside.get(&lv).unwrap().group(), None);

    // A group made by raw code takes the third button.
    let outside_ptr = pointer(&outside);
    // SAFETY: session held; live group and object.
    let raw_group = unsafe {
        let raw_group = sys::lv_group_create();
        sys::lv_group_add_obj(raw_group, outside_ptr);
        raw_group
    };
    let foreign = outside.get(&lv).unwrap().group().unwrap();
    assert_eq!(foreign.as_ptr(), raw_group);
    assert_eq!(foreign.handle(), None);
    assert_eq!(foreign.obj_count(), 1);
    assert_eq!(foreign.obj_at(0).map(Obj::as_ptr), Some(outside_ptr));
    assert_eq!(foreign.focused().map(Obj::as_ptr), Some(outside_ptr));
    assert!(foreign.obj_at(1).is_none());

    // Deleting the group clears the objects' group.
    // SAFETY: session held; no view of the group is left.
    unsafe { sys::lv_group_delete(raw_group) };
    assert_eq!(outside.get(&lv).unwrap().group(), None);

    drop(owned);
    drop(lv);
    let lv = session(&mut guard);
    assert_eq!(first.get(&lv).unwrap().group(), None);
}

#[test]
fn the_default_group_is_a_view() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    assert_eq!(lv.default_group(), None);

    let owned = lv.create_group().unwrap();
    let group = owned.handle();
    group.set_default(&lv).unwrap();
    let default = lv.default_group().expect("a default group");
    assert_eq!(default.handle(), Some(group));
    assert_eq!(group.get(&lv), Ok(default));

    // A widget made now joins the default group.
    let button = {
        let mut screen = lv.screen_active_mut().unwrap();
        Button::create_owned(&mut screen).unwrap()
    };
    assert_eq!(button.get(&lv).unwrap().group(), lv.default_group());

    // A group of raw code can be the default too.
    // SAFETY: session held.
    let raw_group = unsafe { sys::lv_group_create() };
    // SAFETY: as above.
    unsafe { sys::lv_group_set_default(raw_group) };
    let default = lv.default_group().expect("a default group");
    assert_eq!(default.as_ptr(), raw_group);
    assert_eq!(default.handle(), None);
    // SAFETY: session held; no view of the group is left.
    unsafe { sys::lv_group_delete(raw_group) };
    assert_eq!(lv.default_group(), None);

    // Deleting the crate's group (at the next drain) leaves no default.
    group.set_default(&lv).unwrap();
    drop(owned);
    drop(lv);
    let lv = session(&mut guard);
    assert_eq!(lv.default_group(), None);
    assert_eq!(button.get(&lv).unwrap().group(), None);
}

#[test]
fn a_device_changed_to_another_kind_gets_no_stale_group() {
    let mut guard = guard();
    let lv = session(&mut guard);
    let owned = lv.create_group().unwrap();
    let group = owned.handle().get(&lv).unwrap().as_ptr();
    let encoder = raw_device(Some(sys::lv_indev_type_t_LV_INDEV_TYPE_ENCODER));
    // SAFETY: session held; live device and group.
    unsafe { sys::lv_indev_set_group(encoder, group) };
    assert_eq!(group_of(&lv, encoder).map(|g| g.as_ptr()), Some(group));

    // Raw code makes the encoder a pointer. LVGL keeps its group field,
    // but clears it for a keypad or an encoder only
    // (`lv_indev_set_group`), so deleting the group leaves it stale.
    // SAFETY: as above.
    unsafe { sys::lv_indev_set_type(encoder, sys::lv_indev_type_t_LV_INDEV_TYPE_POINTER) };
    drop(owned);
    drop(lv);
    let lv = session(&mut guard);
    // SAFETY: session held; reading a field of a live device.
    assert_eq!(unsafe { sys::lv_indev_get_group(encoder) }, group);
    assert_eq!(group_of(&lv, encoder), None);

    // SAFETY: as above; no view of the device is left.
    unsafe { sys::lv_indev_delete(encoder) };
}
