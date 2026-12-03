//! Custom classes (`custom_class!`): the descriptor written at the first
//! creation, creation through the parent's `ObjMut`, class checks, theme
//! inheritance, typed handles and the structural rules of the base class.
//! Everything except handles and ownership also runs in views-only mode.

use lvgl_rust::{
    ClassOptions, CustomClass, Error, Lvgl, LvglAccess, Obj, Session, Widget, custom_class, sys,
    widgets::{Arc, Keyboard, Roller, TabView, Table, TextArea, TileView},
};
use std::{
    mem::MaybeUninit,
    sync::{Mutex, MutexGuard},
};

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

custom_class! {
    /// A class that the theme does not style as its base class.
    struct Unstyled: Obj = ClassOptions::new(c"unstyled").theme_inheritable(false);
}

custom_class! {
    /// A class over a generated widget whose creation the audit proved
    /// plain.
    struct Dial: Arc = ClassOptions::new(c"dial");
}

custom_class! {
    /// A class over a custom class over `Arc`: `rule_class` and the theme
    /// walk two levels.
    struct Knob: Dial = ClassOptions::new(c"knob");
}

custom_class! {
    /// A text area with its own class name.
    struct Notes: TextArea = ClassOptions::new(c"notes");
}

custom_class! {
    /// A roller, a closed widget.
    struct Wheel: Roller = ClassOptions::new(c"wheel");
}

custom_class! {
    /// A tab view, whose bar and content LVGL finds by index.
    struct Pages: TabView = ClassOptions::new(c"pages");
}

custom_class! {
    /// A keyboard, whose exclusive methods are on `ObjMut<'_, Keyboard>`.
    #[cfg_attr(lvgl_rust_views_only, allow(dead_code))]
    struct Keys: Keyboard = ClassOptions::new(c"keys");
}

custom_class! {
    /// A table, whose constructor makes one cell.
    struct Grid: Table = ClassOptions::new(c"grid");
}

/// Storage for a class that raw code derives from `Battery`, as an
/// embedding host could. Only `a_raw_subclass_of_a_custom_class_is_external`
/// uses it, under the lock.
static mut RAW_BATTERY: MaybeUninit<[usize; 16]> = MaybeUninit::uninit();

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

#[test]
fn a_subclass_of_a_custom_class_is_moved_owned_and_deleted() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    {
        let mut screen = lv.screen_active_mut().unwrap();
        Obj::create(&mut screen).unwrap();
        Charger::create(&mut screen).unwrap();
    }
    // The rules of `Obj`, the nearest base that is not a custom class.
    lv.edit(|lv| lv.screen_active()?.child(-1))
        .unwrap()
        .set_parent_to(|lv| lv.screen_active()?.child(-2))
        .unwrap();
    let charger: fn(&Lvgl) -> Option<&Obj> = |lv| lv.screen_active()?.child(-1)?.child(0);
    assert!(charger(&lv).unwrap().downcast::<Charger>().is_some());
    lv.edit(charger).unwrap().move_to_index(0).unwrap();
    #[cfg(not(lvgl_rust_views_only))]
    {
        use lvgl_rust::WidgetExt;
        let owned = charger(&lv).unwrap().own().unwrap();
        owned.delete(&mut lv).unwrap();
    }
    #[cfg(lvgl_rust_views_only)]
    lv.edit(charger).unwrap().delete().unwrap();
    assert!(charger(&lv).is_none());
    lv.edit(|lv| lv.screen_active()?.child(-1))
        .unwrap()
        .delete()
        .unwrap();
}

#[test]
fn a_raw_subclass_of_a_custom_class_is_external() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    // Writes the descriptor of `Battery`, the base of the raw class.
    Battery::create(&mut lv.screen_active_mut().unwrap()).unwrap();
    let class = (&raw mut RAW_BATTERY).cast::<sys::lv_obj_class_t>();
    // SAFETY: session held; no object uses the storage yet, and `Battery`
    // is written.
    let raw = unsafe {
        let descriptor = sys::lvgl_sys_obj_class_descriptor_t {
            base_class: Battery::class(),
            name: c"raw battery".as_ptr(),
            theme_inheritable: 1,
            ..Default::default()
        };
        let size = size_of::<[usize; 16]>();
        assert!(sys::lvgl_sys_obj_class_init(class, size, &descriptor));
        let battery = sys::lv_obj_get_child(sys::lv_screen_active(), -1);
        let raw = sys::lv_obj_class_create_obj(class, battery);
        sys::lv_obj_class_init_obj(raw);
        raw
    };
    let raw_view: fn(&Lvgl) -> Option<&Obj> = |lv| lv.screen_active()?.child(-1)?.child(0);
    // A `Battery` for the class checks, an external object for the
    // structural checks: no custom class descriptor is its own.
    assert!(raw_view(&lv).unwrap().downcast::<Battery>().is_some());
    #[cfg(not(lvgl_rust_views_only))]
    {
        use lvgl_rust::WidgetExt;
        assert_eq!(raw_view(&lv).unwrap().own().err(), Some(Error::Internal));
    }
    let mut edit = lv.edit(raw_view).unwrap();
    assert_eq!(edit.move_to_index(0), Err(Error::Internal));
    assert_eq!(
        edit.set_parent_to(Lvgl::screen_active),
        Err(Error::Internal)
    );
    assert_eq!(edit.delete(), Err(Error::Internal));
    // The `Battery` holds an external object: it is not deleted or cleaned.
    let mut battery = lv.edit(|lv| lv.screen_active()?.child(-1)).unwrap();
    assert_eq!(battery.clean(), Err(Error::Internal));
    assert_eq!(battery.delete(), Err(Error::Internal));
    // SAFETY: session held, an object that raw code created.
    unsafe { sys::lv_obj_delete(raw) };
    lv.edit(|lv| lv.screen_active()?.child(-1))
        .unwrap()
        .delete()
        .unwrap();
}

#[test]
fn the_theme_styles_a_custom_class_as_its_base_only_if_inheritable() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let mut screen = lv.screen_active_mut().unwrap();
    let plain = Obj::create(&mut screen).unwrap().as_ptr();
    let battery = Battery::create(&mut screen).unwrap().as_ptr();
    let unstyled = Unstyled::create(&mut screen).unwrap().as_ptr();
    // SAFETY: live objects, session held.
    unsafe {
        // The default theme (`LV_USE_THEME_DEFAULT`) gives an `Obj` its card
        // style, whose background is opaque (255). Without a style the
        // background is transparent (0).
        assert!(!sys::lv_theme_get_from_obj(plain).is_null());
        assert_eq!(sys::lv_obj_get_style_bg_opa(plain, 0), 255);
        assert_eq!(sys::lv_obj_get_style_bg_opa(battery, 0), 255);
        assert_eq!(sys::lv_obj_get_style_bg_opa(unstyled, 0), 0);
    }
    screen.clean().unwrap();
}

#[test]
fn custom_objects_are_not_created_in_closed_widgets() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    {
        let mut screen = lv.screen_active_mut().unwrap();
        TileView::create(&mut screen).unwrap();
        Roller::create(&mut screen).unwrap();
    }
    // A tile view finds its tiles by position, a roller its label.
    for index in [-2, -1] {
        let mut widget = lv.edit(|lv| lv.screen_active()?.child(index)).unwrap();
        assert_eq!(Battery::create(&mut widget).err(), Some(Error::Internal));
    }
    lv.screen_active_mut().unwrap().clean().unwrap();
}

#[test]
fn a_class_over_arc_is_an_arc_with_its_theme_and_size() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    let (plain, dial, knob) = {
        let mut screen = lv.screen_active_mut().unwrap();
        let plain = Arc::create(&mut screen).unwrap().as_ptr();
        let dial = Dial::create(&mut screen).unwrap().as_ptr();
        let knob = Knob::create(&mut screen).unwrap().as_ptr();
        (plain, dial, knob)
    };
    // SAFETY: live objects, session held.
    unsafe {
        let indicator = sys::lv_part_t_LV_PART_INDICATOR;
        // The default theme gives an arc a width for its indicator.
        let width = sys::lv_obj_get_style_arc_width(plain, indicator);
        assert!(width > 0);
        for custom in [dial, knob] {
            assert_eq!(sys::lv_obj_get_style_arc_width(custom, indicator), width);
            assert!(sys::lv_obj_has_class(custom, &raw const sys::lv_arc_class));
            assert!(sys::lv_obj_has_class(custom, Dial::class()));
            assert!(sys::lv_obj_has_class(custom, &raw const sys::lv_obj_class));
        }
        assert!(sys::lv_obj_has_class(knob, Knob::class()));
        assert!(!sys::lv_obj_has_class(dial, Knob::class()));
        assert!(!sys::lv_obj_has_class(plain, Dial::class()));
    }
    // The default size of the arc.
    assert_eq!(size(dial), size(plain));
    assert_eq!(size(knob), size(plain));

    // The methods of `Arc` through `Deref`, and exclusive access as an
    // `ObjMut<'_, Arc>`.
    let view = lv.screen_active().unwrap().child(-2).unwrap();
    let dial_view: &Dial = view.downcast::<Dial>().unwrap();
    dial_view.set_range(0, 50);
    dial_view.set_value(20);
    assert_eq!(dial_view.get_value(), 20);
    let mut arc = lv
        .edit(|lv| lv.screen_active()?.child(-2)?.downcast::<Dial>())
        .unwrap()
        .into_base::<Arc>();
    assert_eq!(arc.view().get_value(), 20);
    // The rules of `Obj` for an arc.
    Obj::create(&mut arc).unwrap();
    arc.clean().unwrap();
    lv.screen_active_mut().unwrap().clean().unwrap();
}

#[test]
fn a_class_over_text_area_keeps_the_label_part() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    Notes::create(&mut lv.screen_active_mut().unwrap()).unwrap();
    let notes: fn(&Lvgl) -> Option<&Notes> =
        |lv| lv.screen_active()?.child(-1)?.downcast::<Notes>();
    assert!(notes(&lv).unwrap().get_label().is_some());
    // The text area holds a pointer to its label: it stays, and so does
    // the object that holds it.
    let label = lv.edit(|lv| notes(lv)?.get_label()).unwrap();
    assert_eq!(label.delete(), Err(Error::Internal));
    let mut edit = lv.edit(notes).unwrap();
    assert_eq!(edit.clean(), Err(Error::Internal));
    edit.delete().unwrap();
}

#[test]
fn a_class_over_roller_is_closed() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    Wheel::create(&mut lv.screen_active_mut().unwrap()).unwrap();
    // A roller finds its label by position.
    let mut wheel = lv.edit(|lv| lv.screen_active()?.child(-1)).unwrap();
    assert_eq!(Obj::create(&mut wheel).err(), Some(Error::Internal));
    assert_eq!(Battery::create(&mut wheel).err(), Some(Error::Internal));
    wheel.delete().unwrap();
}

#[test]
fn a_class_over_tab_view_adds_tabs_and_keeps_its_indexed_parts() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    Pages::create(&mut lv.screen_active_mut().unwrap()).unwrap();
    let pages: fn(&Lvgl) -> Option<&Pages> =
        |lv| lv.screen_active()?.child(-1)?.downcast::<Pages>();
    {
        let mut edit = lv.edit(pages).unwrap().into_base::<TabView>();
        assert!(edit.add_tab(Some(c"One")).is_some());
        assert!(edit.add_tab(Some(c"Two")).is_some());
    }
    assert_eq!(pages(&lv).unwrap().get_tab_count(), 2);
    // LVGL finds the bar and the content by index and the pages by count:
    // no child can be added to the view, and its two parts stay.
    let mut edit = lv.edit(pages).unwrap();
    assert_eq!(Obj::create(&mut edit).err(), Some(Error::Internal));
    assert_eq!(edit.clean(), Err(Error::Internal));
    for index in 0..2 {
        let part = lv.edit(|lv| pages(lv)?.child(index)).unwrap();
        assert_eq!(part.delete(), Err(Error::Internal), "part {index}");
    }
    lv.edit(pages).unwrap().delete().unwrap();
}

#[test]
fn a_class_over_table_reaches_the_cell_of_the_constructor() {
    let mut guard = guard();
    let mut lv = session(&mut guard);
    Grid::create(&mut lv.screen_active_mut().unwrap()).unwrap();
    let grid: fn(&Lvgl) -> Option<&Grid> = |lv| lv.screen_active()?.child(-1)?.downcast::<Grid>();
    // The constructor makes one row and one column.
    grid(&lv).unwrap().set_cell_value(0, 0, c"cell").unwrap();
    let mut table = lv.edit(grid).unwrap().into_base::<Table>();
    assert_eq!(table.get_cell_value(0, 0).unwrap(), c"cell");
    assert_eq!(table.get_cell_value(0, 1).err(), Some(Error::InvalidArg));
    table.delete().unwrap();
}

#[cfg(not(lvgl_rust_views_only))]
mod handles {
    use super::*;
    use lvgl_rust::{Component, Handle, WidgetExt, widgets::Label};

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
    fn a_keyboard_class_types_into_a_text_area_class() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let notes = Notes::create_owned(&mut lv.screen_active_mut().unwrap()).unwrap();
        let keys = Keys::create_owned(&mut lv.screen_active_mut().unwrap()).unwrap();
        // The exclusive methods of a keyboard are on `ObjMut<'_, Keyboard>`.
        keys.handle()
            .get_mut(&mut lv)
            .unwrap()
            .into_base::<Keyboard>()
            .set_textarea(Some(notes.handle().upcast::<TextArea>()))
            .unwrap();
        let (keyboard, textarea) = (
            keys.handle().get(&lv).unwrap().as_ptr(),
            notes.handle().get(&lv).unwrap().as_ptr(),
        );
        // SAFETY: live objects, session held.
        assert_eq!(unsafe { sys::lv_keyboard_get_textarea(keyboard) }, textarea);
        // The keyboard forgets a text area that goes away.
        notes.delete(&mut lv).unwrap();
        // SAFETY: as above.
        assert!(unsafe { sys::lv_keyboard_get_textarea(keyboard) }.is_null());
        keys.delete(&mut lv).unwrap();
    }

    #[test]
    fn exclusive_arc_methods_work_on_a_class_over_arc() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let dial = Dial::create_owned(&mut lv.screen_active_mut().unwrap()).unwrap();
        let marker = Obj::create_owned(&mut lv.screen_active_mut().unwrap()).unwrap();
        dial.handle()
            .get_mut(&mut lv)
            .unwrap()
            .into_base::<Arc>()
            .rotate_obj_to_angle(marker.handle(), 0)
            .unwrap();
        marker.delete(&mut lv).unwrap();
        dial.delete(&mut lv).unwrap();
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
