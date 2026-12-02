//! Input scopes against LVGL: keypads and encoders lent to a group and
//! given their previous groups back.
#![cfg(not(lvgl_rust_views_only))]

use lvgl_rust::{
    Error, Group, Handle, Indev, IndevCell, IndevData, IndevKind, InputScope, InputScopeCell, Lvgl,
    LvglAccess, Read, Session, sys,
};
use std::sync::{Mutex, MutexGuard};

static LOCK: Mutex<bool> = Mutex::new(false);

struct Guard(MutexGuard<'static, bool>);

// SAFETY: a guard of the mutex serializing every test's LVGL calls.
unsafe impl LvglAccess for Guard {}

fn guard() -> Guard {
    Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()))
}

/// Starts LVGL (once) or enters the session again, which drains.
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

struct Keys;

impl Read for Keys {
    fn read(&mut self, _: &mut IndevData<'_>) {}
}

/// A device that raw code creates, with no reader: these tests never run
/// LVGL's timers.
fn raw_device(kind: sys::lv_indev_type_t) -> *mut sys::lv_indev_t {
    // SAFETY: session held by the caller.
    unsafe {
        let device = sys::lv_indev_create();
        sys::lv_indev_set_type(device, kind);
        device
    }
}

const KEYPAD: sys::lv_indev_type_t = sys::lv_indev_type_t_LV_INDEV_TYPE_KEYPAD;
const ENCODER: sys::lv_indev_type_t = sys::lv_indev_type_t_LV_INDEV_TYPE_ENCODER;
const POINTER: sys::lv_indev_type_t = sys::lv_indev_type_t_LV_INDEV_TYPE_POINTER;

/// The group of the listed device `device`, as a pointer (null for none).
fn group_of(lv: &Lvgl, device: *mut sys::lv_indev_t) -> *mut sys::lv_group_t {
    let view = lv.input_devices().find(|v| v.as_ptr() == device);
    let group = view.expect("the device is listed").group();
    group.map_or(std::ptr::null_mut(), |g| g.as_ptr())
}

fn ptr(lv: &Lvgl, group: Handle<Group>) -> *mut sys::lv_group_t {
    group.get(lv).unwrap().as_ptr()
}

fn delete_raw(devices: &[*mut sys::lv_indev_t]) {
    for &device in devices {
        // SAFETY: session held by the caller; no view of the device is left.
        unsafe { sys::lv_indev_delete(device) };
    }
}

#[test]
fn a_scope_moves_keypads_and_encoders_and_gives_them_back() {
    static CELL: InputScopeCell<2> = InputScopeCell::new();
    static KEYS: IndevCell<Keys> = IndevCell::new();
    // 20 + 8·2 bytes on 32-bit targets, 24 + 16·2 on 64-bit ones.
    assert_eq!(size_of::<InputScopeCell<2>>(), 16 + 5 * size_of::<usize>());
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let previous = lv.create_group().unwrap();
    let temporary = lv.create_group().unwrap();
    let mut keypad = Indev::create(&mut lv, &KEYS, Keys, IndevKind::Keypad).unwrap();
    keypad.set_group(&mut lv, Some(previous.handle())).unwrap();
    let encoder = raw_device(ENCODER);
    let pointer = raw_device(POINTER);

    // `select` sees keypads and encoders only (LVGL lists the newest
    // device first).
    let mut offered = Vec::new();
    let scope = InputScope::start(&lv, &CELL, temporary.handle(), |device| {
        offered.push(device.kind());
        true
    })
    .unwrap();
    assert_eq!(offered, [Some(IndevKind::Encoder), Some(IndevKind::Keypad)]);
    let target = ptr(&lv, temporary.handle());
    assert_eq!(group_of(&lv, keypad.as_ptr()), target);
    assert_eq!(group_of(&lv, encoder), target);
    // SAFETY: session held; reading a field of a live device.
    assert!(unsafe { sys::lv_indev_get_group(pointer) }.is_null());

    // The cell is in use until the scope ends.
    let again = InputScope::start(&lv, &CELL, temporary.handle(), |_| true);
    assert_eq!(again.err(), Some(Error::AlreadyOwned));

    scope.end(&mut lv);
    assert_eq!(group_of(&lv, keypad.as_ptr()), ptr(&lv, previous.handle()));
    assert!(group_of(&lv, encoder).is_null());
    // SAFETY: as above.
    assert!(unsafe { sys::lv_indev_get_group(pointer) }.is_null());

    // A subset: the crate's keypad only.
    let scope =
        InputScope::start(&lv, &CELL, temporary.handle(), |device| device.is(&keypad)).unwrap();
    assert_eq!(group_of(&lv, keypad.as_ptr()), target);
    assert!(group_of(&lv, encoder).is_null());
    scope.end(&mut lv);
    assert_eq!(group_of(&lv, keypad.as_ptr()), ptr(&lv, previous.handle()));

    delete_raw(&[encoder, pointer]);
    keypad.delete(&mut lv);
}

#[test]
fn a_scope_refuses_what_it_cannot_give_back() {
    static SMALL: InputScopeCell<1> = InputScopeCell::new();
    static CELL: InputScopeCell<2> = InputScopeCell::new();
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let temporary = lv.create_group().unwrap();
    let first = raw_device(KEYPAD);
    let second = raw_device(ENCODER);

    // More devices than the cell holds.
    let result = InputScope::start(&lv, &SMALL, temporary.handle(), |_| true);
    assert_eq!(result.err(), Some(Error::TooSmall));
    assert!(group_of(&lv, first).is_null());

    // A device in a group raw code created: raw code could delete that
    // group, so the scope refuses to record it. Nothing is moved.
    // SAFETY: session held.
    let raw_group = unsafe { sys::lv_group_create() };
    // SAFETY: as above; a live device and group.
    unsafe { sys::lv_indev_set_group(second, raw_group) };
    let result = InputScope::start(&lv, &CELL, temporary.handle(), |_| true);
    assert_eq!(result.err(), Some(Error::Untracked));
    assert!(group_of(&lv, first).is_null());
    assert_eq!(group_of(&lv, second), raw_group);

    // A deleted group. Both refusals left the cells free.
    // SAFETY: session held; no view of the group is left.
    unsafe { sys::lv_group_delete(raw_group) };
    let dead = lv.create_group().unwrap();
    let handle = dead.handle();
    dead.delete(&mut lv).unwrap();
    let result = InputScope::start(&lv, &CELL, handle, |_| true);
    assert_eq!(result.err(), Some(Error::Dead));
    InputScope::start(&lv, &CELL, temporary.handle(), |_| true)
        .unwrap()
        .end(&mut lv);
    InputScope::start(&lv, &SMALL, temporary.handle(), |d| d.as_ptr() == first)
        .unwrap()
        .end(&mut lv);

    delete_raw(&[first, second]);
}

#[test]
fn a_dropped_scope_gives_the_input_back_at_the_drain_and_deletes_its_group() {
    static CELL: InputScopeCell<1> = InputScopeCell::new();
    let mut guard = guard();
    let lv = session(&mut guard);
    let previous = lv.create_group().unwrap();
    let keypad = raw_device(KEYPAD);
    // SAFETY: session held; a live device and group.
    unsafe { sys::lv_indev_set_group(keypad, ptr(&lv, previous.handle())) };
    let owned = lv.create_group().unwrap();
    let temporary = owned.handle();
    let scope = InputScope::start_owned(&lv, &CELL, owned, |_| true).unwrap();
    assert_eq!(group_of(&lv, keypad), ptr(&lv, temporary));
    drop(lv);

    // Dropped without a session.
    drop(scope);
    let mut lv = session(&mut guard);
    assert_eq!(group_of(&lv, keypad), ptr(&lv, previous.handle()));
    assert_eq!(temporary.get(&lv).err(), Some(Error::Dead));

    // A group the scope does not own, dropped with it: the drain may reach
    // the scope first, with the group's deletion pending. The device is
    // still in that group, so it gets its previous group back.
    let owned = lv.create_group().unwrap();
    let scope = InputScope::start(&lv, &CELL, owned.handle(), |_| true).unwrap();
    drop(owned);
    scope.end(&mut lv);
    assert_eq!(group_of(&lv, keypad), ptr(&lv, previous.handle()));
    delete_raw(&[keypad]);
}

#[test]
#[cfg_attr(target_os = "wasi", ignore)] // WASI has no threads.
fn a_scope_dropped_on_another_thread_gives_the_input_back_at_the_drain() {
    static CELL: InputScopeCell<1> = InputScopeCell::new();
    let mut guard = guard();
    let lv = session(&mut guard);
    let owned = lv.create_group().unwrap();
    let temporary = owned.handle();
    let scope = InputScope::start_owned(&lv, &CELL, owned, |_| true).unwrap();
    drop(lv);
    std::thread::spawn(move || drop(scope)).join().unwrap();
    // The drain ended the scope: it deleted the group.
    let lv = session(&mut guard);
    assert_eq!(temporary.get(&lv).err(), Some(Error::Dead));
}

#[test]
fn nested_scopes_give_the_input_back_in_reverse_order() {
    static OUTER: InputScopeCell<1> = InputScopeCell::new();
    static INNER: InputScopeCell<1> = InputScopeCell::new();
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let previous = lv.create_group().unwrap();
    let encoder = raw_device(ENCODER);
    // SAFETY: session held; a live device and group.
    unsafe { sys::lv_indev_set_group(encoder, ptr(&lv, previous.handle())) };

    let first = lv.create_group().unwrap();
    let outer_group = first.handle();
    let outer = InputScope::start_owned(&lv, &OUTER, first, |_| true).unwrap();
    let inner_group = lv.create_group().unwrap();
    let inner = InputScope::start(&lv, &INNER, inner_group.handle(), |_| true).unwrap();
    assert_eq!(group_of(&lv, encoder), ptr(&lv, inner_group.handle()));
    inner.end(&mut lv);
    assert_eq!(group_of(&lv, encoder), ptr(&lv, outer_group));
    outer.end(&mut lv);
    assert_eq!(group_of(&lv, encoder), ptr(&lv, previous.handle()));

    // The wrong order is safe: the outer scope leaves the device, which
    // is in the inner group, and the inner scope gives it the outer
    // group, deleted by then: no group.
    let first = lv.create_group().unwrap();
    let outer = InputScope::start_owned(&lv, &OUTER, first, |_| true).unwrap();
    let inner = InputScope::start(&lv, &INNER, inner_group.handle(), |_| true).unwrap();
    outer.end(&mut lv);
    assert_eq!(group_of(&lv, encoder), ptr(&lv, inner_group.handle()));
    inner.end(&mut lv);
    assert!(group_of(&lv, encoder).is_null());

    // Both dropped before one drain: the drain ends the inner scope first,
    // whatever the order of the slots, so the outer one finds the device in
    // its group before it deletes that group.
    // SAFETY: session held; a live device and group.
    unsafe { sys::lv_indev_set_group(encoder, ptr(&lv, previous.handle())) };
    let first = lv.create_group().unwrap();
    let outer_group = first.handle();
    let outer = InputScope::start_owned(&lv, &OUTER, first, |_| true).unwrap();
    drop(InputScope::start(&lv, &INNER, inner_group.handle(), |_| true).unwrap());
    drop((outer, lv));
    let lv = session(&mut guard);
    assert_eq!(group_of(&lv, encoder), ptr(&lv, previous.handle()));
    assert_eq!(outer_group.get(&lv).err(), Some(Error::Dead));
    delete_raw(&[encoder]);
}

#[test]
fn groups_deleted_during_a_scope_are_not_given_back() {
    static CELL: InputScopeCell<1> = InputScopeCell::new();
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let keypad = raw_device(KEYPAD);
    let temporary = lv.create_group().unwrap();

    // The previous group is deleted during the scope: no group.
    let previous = lv.create_group().unwrap();
    // SAFETY: session held; a live device and group.
    unsafe { sys::lv_indev_set_group(keypad, ptr(&lv, previous.handle())) };
    let scope = InputScope::start(&lv, &CELL, temporary.handle(), |_| true).unwrap();
    previous.delete(&mut lv).unwrap();
    scope.end(&mut lv);
    assert!(group_of(&lv, keypad).is_null());

    // The scope's group is deleted during the scope: LVGL detaches the
    // device, which then gets its previous group back.
    let previous = lv.create_group().unwrap();
    // SAFETY: as above.
    unsafe { sys::lv_indev_set_group(keypad, ptr(&lv, previous.handle())) };
    let scope = InputScope::start(&lv, &CELL, temporary.handle(), |_| true).unwrap();
    temporary.delete(&mut lv).unwrap();
    assert!(group_of(&lv, keypad).is_null());
    scope.end(&mut lv);
    assert_eq!(group_of(&lv, keypad), ptr(&lv, previous.handle()));

    // A previous group whose deletion is pending is recorded as no group.
    let temporary = lv.create_group().unwrap();
    let pending = previous.handle();
    drop(previous);
    let scope = InputScope::start(&lv, &CELL, temporary.handle(), |_| true).unwrap();
    assert_eq!(pending.get(&lv).err(), Some(Error::Dead));
    scope.end(&mut lv);
    assert!(group_of(&lv, keypad).is_null());
    delete_raw(&[keypad]);
}

#[test]
fn devices_deleted_or_changed_during_a_scope_are_left_alone() {
    static CELL: InputScopeCell<3> = InputScopeCell::new();
    static KEYS: IndevCell<Keys> = IndevCell::new();
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let previous = lv.create_group().unwrap();
    let temporary = lv.create_group().unwrap();
    let keypad = Indev::create(&mut lv, &KEYS, Keys, IndevKind::Keypad).unwrap();
    let raw = raw_device(KEYPAD);
    let changed = raw_device(ENCODER);
    for device in [keypad.as_ptr(), raw, changed] {
        // SAFETY: session held; a live device and group.
        unsafe { sys::lv_indev_set_group(device, ptr(&lv, previous.handle())) };
    }
    let scope = InputScope::start(&lv, &CELL, temporary.handle(), |_| true).unwrap();
    let target = ptr(&lv, temporary.handle());

    keypad.delete(&mut lv);
    delete_raw(&[raw]);
    // A device created now may take the address of a deleted one: it has
    // no group, so the scope does not touch it.
    let fresh = raw_device(KEYPAD);
    // Raw code makes the encoder a pointer: LVGL keeps its group field,
    // and the scope does not write it.
    // SAFETY: session held; a live device.
    unsafe { sys::lv_indev_set_type(changed, POINTER) };

    scope.end(&mut lv);
    assert!(group_of(&lv, fresh).is_null());
    // SAFETY: as above; reading a field of a live device.
    assert_eq!(unsafe { sys::lv_indev_get_group(changed) }, target);

    // SAFETY: as above. The encoder again, detached before the group goes.
    unsafe {
        sys::lv_indev_set_type(changed, ENCODER);
        sys::lv_indev_set_group(changed, std::ptr::null_mut());
    }
    delete_raw(&[fresh, changed]);
}
