//! Custom classes (`custom_class!`): the descriptor written at the first
//! creation, creation through the parent's `ObjMut`, class checks, typed
//! handles and the structural rules of the base class. The class checks
//! and creation also run in views-only mode.

use lvgl_rust::{
    ClassOptions, CustomClass, Lvgl, LvglAccess, Obj, Session, Widget, custom_class, sys,
};
use std::sync::{Mutex, MutexGuard};

custom_class! {
    /// A box with its own default size, editable and in the default group.
    pub struct Battery: Obj = ClassOptions::new(c"battery")
        .width(64)
        .height(32)
        .editable(true)
        .group_default(true);
}

custom_class! {
    /// The base of `Charger`, created only by
    /// `a_subclass_writes_its_custom_base_first`.
    struct Gauge: Obj = ClassOptions::new(c"gauge").width(50).height(20);
}

custom_class! {
    /// A subclass of a custom class: takes the width of `Gauge`.
    struct Charger: Gauge = ClassOptions::new(c"charger").height(40);
}

custom_class! {
    /// No object of this class is created: only its address is used.
    struct Unused: Obj = ClassOptions::new(c"unused");
}

static LOCK: Mutex<bool> = Mutex::new(false);

struct Guard(MutexGuard<'static, bool>);

// SAFETY: a guard of the mutex serializing every test's LVGL calls.
unsafe impl LvglAccess for Guard {}

fn guard() -> Guard {
    Guard(LOCK.lock().unwrap_or_else(|p| p.into_inner()))
}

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

/// The size LVGL gives `object` after a layout update.
fn size(object: *mut sys::lv_obj_t) -> (i32, i32) {
    // SAFETY: a live object, session held by the caller.
    unsafe {
        sys::lv_obj_update_layout(object);
        (
            sys::lv_obj_get_width(object),
            sys::lv_obj_get_height(object),
        )
    }
}

#[test]
fn objects_of_a_custom_class_are_objects_of_their_base() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let object = {
        let mut screen = lv.screen_active_mut().unwrap();
        Battery::create(&mut screen).unwrap().as_ptr()
    };
    // SAFETY: a live object, session held.
    unsafe {
        assert_eq!(sys::lv_obj_get_class(object), Battery::class());
        assert!(sys::lv_obj_has_class(object, &raw const sys::lv_obj_class));
        assert!(sys::lv_obj_is_editable(object));
        assert!(sys::lv_obj_is_group_def(object));
        // No state of its own: the instance is an `lv_obj_t`.
        assert_eq!(
            sys::lvgl_sys_obj_class_instance_size(Battery::class()),
            sys::lvgl_sys_obj_class_instance_size(&raw const sys::lv_obj_class),
        );
    }
    assert_eq!(size(object), (64, 32));

    let screen = lv.screen_active().unwrap();
    let view = screen.child(-1).unwrap();
    assert_eq!(view.as_ptr(), object);
    let battery: &Battery = view.downcast::<Battery>().unwrap();
    // The view dereferences to its base class.
    let base: &Obj = battery;
    assert_eq!(base.as_ptr(), object);
    assert!(view.downcast::<Unused>().is_none());
    assert!(view.downcast::<Charger>().is_none());

    // The structural rules of `Obj`: children can be created and cleaned,
    // and the object can be moved and deleted.
    let mut edit = lv.edit(|lv| lv.screen_active()?.child(-1)).unwrap();
    Obj::create(&mut edit).unwrap();
    edit.clean().unwrap();
    edit.move_to_index(0).unwrap();
    edit.delete().unwrap();
}

#[test]
fn a_subclass_writes_its_custom_base_first() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let mut screen = lv.screen_active_mut().unwrap();
    // `Gauge` has no object yet: creating a `Charger` writes its descriptor.
    let charger = Charger::create(&mut screen).unwrap().as_ptr();
    // SAFETY: a live object, session held.
    unsafe {
        assert!(sys::lv_obj_has_class(charger, Gauge::class()));
        assert!(sys::lv_obj_has_class(charger, &raw const sys::lv_obj_class));
        assert!(!sys::lv_obj_is_editable(charger));
    }
    assert_eq!(size(charger), (50, 40));
    let gauge = Gauge::create(&mut screen).unwrap().as_ptr();
    assert_eq!(size(gauge), (50, 20));
    screen.clean().unwrap();
}

#[cfg(not(lvgl_rust_views_only))]
mod handles {
    use super::*;
    use lvgl_rust::{Component, Error, Handle, WidgetExt, widgets::Label};

    /// A component whose root is an object of a custom class.
    struct Indicator {
        battery: Handle<Battery>,
        level: Handle<Label>,
    }

    impl Indicator {
        fn build(parent: Handle<Obj>, lv: &mut Lvgl) -> Result<Self, Error> {
            let battery = Battery::create(&mut parent.get_mut(lv)?)?.handle()?;
            let level = Label::create(&mut battery.get_mut(lv)?)?.handle()?;
            Ok(Self { battery, level })
        }
    }

    impl Component for Indicator {
        type Root = Battery;
        fn root(&self) -> Handle<Battery> {
            self.battery
        }
    }

    #[test]
    fn handles_of_a_custom_class_are_typed() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let owned = Battery::create_owned(&mut lv.screen_active_mut().unwrap()).unwrap();
        let battery: Handle<Battery> = owned.handle();
        let _: &Battery = battery.get(&lv).unwrap();
        let object: Handle<Obj> = battery.upcast();
        assert_eq!(object.downcast::<Battery>(&lv), Some(battery));
        assert_eq!(object.downcast::<Unused>(&lv), None);
        // A handle of another class does not resolve to it.
        let unused = Handle::<Unused>::from_raw(battery.into_raw()).unwrap();
        assert_eq!(unused.get(&lv).err(), Some(Error::Dead));

        // A custom object is not an external one: it can be moved, and a
        // parent holding one can be deleted.
        let container = Obj::create_owned(&mut lv.screen_active_mut().unwrap()).unwrap();
        owned
            .get_mut(&mut lv)
            .unwrap()
            .set_parent(container.handle())
            .unwrap();
        container.delete(&mut lv).unwrap();
        assert_eq!(battery.get(&lv).err(), Some(Error::Dead));
        drop(owned);
        lv.timer_handler();
    }

    #[test]
    fn a_component_with_a_custom_root_goes_with_it() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let screen = lv.screen_active().unwrap().handle().unwrap();
        let indicator = Indicator::build(screen, &mut lv).unwrap();
        let root = indicator.root().get(&lv).unwrap();
        assert_eq!(
            root.child(0).unwrap().as_ptr(),
            indicator.level.get(&lv).unwrap().as_ptr()
        );
        let level = indicator.level;
        indicator.delete(&mut lv).unwrap();
        assert_eq!(level.get(&lv).err(), Some(Error::Dead));
    }
}
