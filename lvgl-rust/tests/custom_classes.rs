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

/// Classes with state: the state is written before the constructors run,
/// read and changed through views and `ObjMut`, and dropped once on every
/// deletion path. `mise run test-asan` runs these tests with LVGL under
/// AddressSanitizer.
mod state {
    use super::*;
    use lvgl_rust::{ObjMut, enums::EventCode};
    use std::{cell::Cell, ptr::NonNull};

    /// The `id` of every `Probe` dropped, in order. Written under the lock
    /// (drops run inside LVGL calls); each test empties it first.
    static DROPPED: Mutex<Vec<u32>> = Mutex::new(Vec::new());

    /// A state that records its drop.
    pub struct Probe {
        id: u32,
        value: Cell<u32>,
    }

    impl Probe {
        fn new(id: u32) -> Self {
            Self {
                id,
                value: Cell::new(id * 10),
            }
        }
    }

    impl Drop for Probe {
        fn drop(&mut self) {
            DROPPED.lock().unwrap().push(self.id);
        }
    }

    fn dropped() -> Vec<u32> {
        std::mem::take(&mut *DROPPED.lock().unwrap())
    }

    custom_class! {
        /// A class with state over `Obj`.
        pub struct Meter: Obj { state: Probe } = ClassOptions::new(c"meter");
    }

    custom_class! {
        /// A class with state over a class with state.
        pub struct Tagged: Meter { state: Probe } = ClassOptions::new(c"tagged");
    }

    custom_class! {
        /// A class without state over a class with state.
        struct Plain: Meter = ClassOptions::new(c"plain");
    }

    /// A state aligned beyond the heap (a pointer) on every target: 16 bytes
    /// is more than the heap's alignment on 32-bit and 64-bit hosts.
    #[repr(align(16))]
    pub struct Wide {
        probe: Probe,
        tail: Cell<u8>,
    }

    impl Wide {
        fn new(id: u32) -> Self {
            Self {
                probe: Probe::new(id),
                tail: Cell::new(1),
            }
        }
    }

    /// A state aligned to 32 bytes, for the second level of a chain.
    #[repr(align(32))]
    pub struct Wider {
        probe: Probe,
        extra: Cell<u64>,
    }

    impl Wider {
        fn new(id: u32) -> Self {
            Self {
                probe: Probe::new(id),
                extra: Cell::new(1),
            }
        }
    }

    /// A state with a 64-bit field: aligned to 8 bytes, more than the heap
    /// on 32-bit targets (a timestamp, for example).
    pub struct Stamp {
        id: u32,
        micros: Cell<u64>,
    }

    impl Drop for Stamp {
        fn drop(&mut self) {
            DROPPED.lock().unwrap().push(self.id);
        }
    }

    custom_class! {
        /// A class whose state is over-aligned.
        pub struct Aligned: Obj { state: Wide } = ClassOptions::new(c"aligned");
    }

    custom_class! {
        /// Both states are over-aligned.
        pub struct Doubly: Aligned { state: Wider } = ClassOptions::new(c"doubly");
    }

    custom_class! {
        /// A state without alignment slack after an over-aligned one.
        pub struct Trailing: Aligned { state: Probe } = ClassOptions::new(c"trailing");
    }

    custom_class! {
        /// A state with a `u64`.
        pub struct Timed: Obj { state: Stamp } = ClassOptions::new(c"timed");
    }

    /// A state of one byte: the instance of its class is not a multiple of
    /// `HEAP_ALIGN`.
    pub struct Marker {
        id: Cell<u8>,
    }

    impl Drop for Marker {
        fn drop(&mut self) {
            DROPPED.lock().unwrap().push(u32::from(self.id.get()));
        }
    }

    custom_class! {
        /// A class with a state of one byte over `Obj`.
        pub struct Small: Obj { state: Marker } = ClassOptions::new(c"small");
    }

    custom_class! {
        /// An over-aligned state after a state of one byte.
        pub struct Mixed: Small { state: Wide } = ClassOptions::new(c"mixed");
    }

    custom_class! {
        /// An over-aligned state over a generated widget.
        pub struct Ring: Arc { state: Wide } = ClassOptions::new(c"ring");
    }

    custom_class! {
        /// A state that is not over-aligned, over a generated widget.
        pub struct Spinner: Arc { state: Probe } = ClassOptions::new(c"spinner");
    }

    /// What `Lvgl::enter` returned inside each drop of an `Entry`, in
    /// order. Written under the lock; each test empties it first.
    static ENTERED: Mutex<Vec<Option<Error>>> = Mutex::new(Vec::new());

    fn entered() -> Vec<Option<Error>> {
        std::mem::take(&mut *ENTERED.lock().unwrap())
    }

    /// An access that no session backs, as code inside a destructor would
    /// invent to call `Lvgl::enter`.
    struct Intruder;

    // SAFETY: `Intruder` locks nothing itself. The tests that use it hold
    // the lock of `guard` for as long as a value exists and never leak one
    // for `'static`. They call `Lvgl::enter` with it only inside a state's
    // drop, where a held session or the destructor's callback level makes
    // it fail, so no session ever runs under `Intruder`.
    unsafe impl LvglAccess for Intruder {}

    /// A state whose drop tries to start a session.
    pub struct Entry(#[allow(dead_code)] u8);

    impl Drop for Entry {
        fn drop(&mut self) {
            ENTERED
                .lock()
                .unwrap()
                .push(Lvgl::enter(&mut Intruder).err());
        }
    }

    custom_class! {
        /// A class whose state calls `Lvgl::enter` when it drops.
        pub struct Spy: Obj { state: Entry } = ClassOptions::new(c"spy");
    }

    /// A state that owns another object. `Owned` is `Send`, as a state must be.
    #[cfg(not(lvgl_rust_views_only))]
    pub struct Keeper(#[allow(dead_code)] lvgl_rust::Owned<Obj>);

    #[cfg(not(lvgl_rust_views_only))]
    custom_class! {
        /// A class whose state owns another object.
        pub struct Warden: Obj { state: Keeper } = ClassOptions::new(c"warden");
    }

    /// Fits the state check (at most 65,535 bytes), but not with the
    /// instance of `Obj` before it. (An instance that fits but that LVGL's
    /// heap cannot hold would stop in `LV_ASSERT_MALLOC`, which loops.)
    pub struct Huge {
        _probe: Probe,
        _bytes: [u8; 65_500],
    }

    custom_class! {
        /// Its instance with the state is larger than 65,535 bytes.
        struct Oversized: Obj { state: Huge } = ClassOptions::new(c"oversized");
    }

    /// Exclusive access to the object at `object`, of class `W`.
    fn edit<W: Widget>(lv: &mut Lvgl, object: *mut sys::lv_obj_t) -> ObjMut<'_, W> {
        lv.edit(|lv| {
            // SAFETY: a live object, not being deleted, constructed.
            unsafe { Obj::from_raw(lv, NonNull::new(object)?) }.downcast::<W>()
        })
        .unwrap()
    }

    /// A new container on the active screen.
    fn container(lv: &mut Lvgl) -> *mut sys::lv_obj_t {
        Obj::create(&mut lv.screen_active_mut().unwrap())
            .unwrap()
            .as_ptr()
    }

    /// The `value` of the `Meter` state of the child that `CHILD_CREATED`
    /// names, seen by a handler of its parent: the state is written before
    /// the event.
    static SEEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    #[test]
    fn the_state_is_written_before_the_first_event() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        dropped();
        let parent = container(&mut lv);
        // SAFETY: a live object.
        let view = unsafe { Obj::from_raw(&lv, NonNull::new(parent).unwrap()) };
        view.on(EventCode::CHILD_CREATED, |event| {
            if let Some(meter) = event.param_obj().and_then(|o| o.downcast::<Meter>()) {
                SEEN.store(
                    meter.state().value.get(),
                    std::sync::atomic::Ordering::Relaxed,
                );
            }
        })
        .unwrap();
        {
            let mut parent = edit::<Obj>(&mut lv, parent);
            let meter = Meter::create(&mut parent, Probe::new(4)).unwrap();
            assert_eq!(meter.state().id, 4);
        }
        assert_eq!(SEEN.load(std::sync::atomic::Ordering::Relaxed), 40);
        edit::<Obj>(&mut lv, parent).delete().unwrap();
        assert_eq!(dropped(), [4]);
    }

    #[test]
    fn views_and_obj_mut_reach_the_state() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        dropped();
        let parent = container(&mut lv);
        let object = {
            let mut parent = edit::<Obj>(&mut lv, parent);
            let meter = Meter::create(&mut parent, Probe::new(1)).unwrap();
            // Shared access changes the state through its `Cell`.
            meter.state().value.set(11);
            meter.as_ptr()
        };
        let view = lv
            .screen_active()
            .unwrap()
            .child(-1)
            .unwrap()
            .child(0)
            .unwrap();
        let meter = view.downcast::<Meter>().unwrap();
        assert_eq!(meter.state().value.get(), 11);
        // Exclusive access changes it in place.
        edit::<Meter>(&mut lv, object).state_mut().id = 2;
        // Each object has its own state.
        Meter::create(&mut edit::<Obj>(&mut lv, parent), Probe::new(3)).unwrap();
        assert!(dropped().is_empty());
        edit::<Meter>(&mut lv, object).delete().unwrap();
        assert_eq!(dropped(), [2]);
        edit::<Obj>(&mut lv, parent).delete().unwrap();
        assert_eq!(dropped(), [3]);
    }

    #[test]
    fn clean_and_parent_deletion_drop_the_states() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        dropped();
        let parent = container(&mut lv);
        for id in [1, 2] {
            Meter::create(&mut edit::<Obj>(&mut lv, parent), Probe::new(id)).unwrap();
        }
        edit::<Obj>(&mut lv, parent).clean().unwrap();
        assert_eq!(dropped(), [1, 2]);
        // A grandchild goes with its grandparent.
        let middle = Obj::create(&mut edit::<Obj>(&mut lv, parent))
            .unwrap()
            .as_ptr();
        Meter::create(&mut edit::<Obj>(&mut lv, middle), Probe::new(3)).unwrap();
        edit::<Obj>(&mut lv, parent).delete().unwrap();
        assert_eq!(dropped(), [3]);
    }

    #[test]
    fn a_subclass_carries_both_states() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        dropped();
        let parent = container(&mut lv);
        let object = {
            let mut parent = edit::<Obj>(&mut lv, parent);
            // The base state first, then the state of the subclass.
            let tagged = Tagged::create(&mut parent, (Probe::new(1), Probe::new(2))).unwrap();
            let base: &Meter = tagged;
            assert_eq!((base.state().id, tagged.state().id), (1, 2));
            let (base, own) = (
                (base.state() as *const Probe).addr(),
                (tagged.state() as *const Probe).addr(),
            );
            // The state of the subclass follows the instance of the base,
            // which ends with the base's state.
            assert!(own >= base + size_of::<Probe>());
            let object = tagged.as_ptr();
            // SAFETY: a live object, session held.
            let instance = unsafe { sys::lvgl_sys_obj_class_instance_size(Tagged::class()) };
            assert_eq!(own + size_of::<Probe>(), object.addr() + instance as usize);
            object
        };
        edit::<Meter>(&mut lv, object).state_mut().value.set(5);
        edit::<Tagged>(&mut lv, object).state_mut().value.set(6);
        let view = edit::<Tagged>(&mut lv, object);
        assert_eq!(view.view().state().value.get(), 6);
        // A class without state takes the values of its base and reaches
        // its state through `Deref`.
        let mut parent = edit::<Obj>(&mut lv, parent);
        let plain = Plain::create_with(&mut parent, Probe::new(3)).unwrap();
        assert_eq!(plain.state().id, 3);
        // The subclass's destructor runs first.
        parent.delete().unwrap();
        assert_eq!(dropped(), [2, 1, 3]);
    }

    #[test]
    fn a_failed_creation_drops_the_states() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        dropped();
        let parent = container(&mut lv);
        let huge = Box::new(Huge {
            _probe: Probe::new(1),
            _bytes: [0; 65_500],
        });
        assert_eq!(
            Oversized::create(&mut edit::<Obj>(&mut lv, parent), *huge).err(),
            Some(Error::InvalidArg)
        );
        assert_eq!(dropped(), [1]);
        // A closed parent refuses the object before it exists.
        let roller = Roller::create(&mut edit::<Obj>(&mut lv, parent))
            .unwrap()
            .as_ptr();
        assert_eq!(
            Meter::create(&mut edit::<Obj>(&mut lv, roller), Probe::new(2)).err(),
            Some(Error::Internal)
        );
        assert_eq!(dropped(), [2]);
        // SAFETY: a live object, session held.
        assert_eq!(unsafe { sys::lv_obj_get_child_count(parent) }, 1);
        edit::<Obj>(&mut lv, parent).delete().unwrap();
    }

    #[cfg(not(lvgl_rust_views_only))]
    #[test]
    fn owned_objects_and_handles_reach_the_state() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        dropped();
        let owned =
            Meter::create_owned(&mut lv.screen_active_mut().unwrap(), Probe::new(1)).unwrap();
        let handle = owned.handle();
        handle.get_mut(&mut lv).unwrap().state_mut().id = 8;
        assert_eq!(handle.get(&lv).unwrap().state().id, 8);
        let tagged = Tagged::create_owned(
            &mut lv.screen_active_mut().unwrap(),
            (Probe::new(2), Probe::new(3)),
        )
        .unwrap();
        assert_eq!(
            tagged
                .handle()
                .upcast::<Meter>()
                .get(&lv)
                .unwrap()
                .state()
                .id,
            2
        );
        owned.delete(&mut lv).unwrap();
        assert_eq!(dropped(), [8]);
        // Dropping the owner deletes the object at the next drain.
        drop(tagged);
        lv.timer_handler();
        assert_eq!(dropped(), [3, 2]);
        let _ = handle.get(&lv).err();
    }

    /// The bytes of the instance of `class` in `object`, which the state at
    /// `states` (address and size of each) does not hold.
    fn bytes_outside(
        object: *mut sys::lv_obj_t,
        class: *const sys::lv_obj_class_t,
        states: &[(usize, usize)],
    ) -> Vec<(usize, u8)> {
        // SAFETY: a class written by a creation.
        let size = unsafe { sys::lvgl_sys_obj_class_instance_size(class) } as usize;
        (0..size)
            .filter(|offset| {
                let address = object.addr() + offset;
                !states
                    .iter()
                    .any(|&(start, len)| (start..start + len).contains(&address))
            })
            // SAFETY: inside the block that LVGL allocated for the object.
            .map(|offset| (offset, unsafe { *object.cast::<u8>().add(offset) }))
            .collect()
    }

    /// The instance size of the base class `Obj`.
    fn obj_size() -> usize {
        // SAFETY: the class of `Obj` is always written.
        unsafe { sys::lvgl_sys_obj_class_instance_size(Obj::class()) as usize }
    }

    /// Whether the heap of this build is LVGL's built-in allocator (TLSF),
    /// read from the bindings (`LV_USE_STDLIB_MALLOC`). It aligns blocks to
    /// a pointer only (4 bytes on 32-bit targets, 8 on 64-bit ones), so the
    /// address of an object varies modulo 16 and an over-aligned state needs
    /// padding. The C library `malloc` (`mise run test-asan`) usually aligns
    /// to 16 on a 64-bit host: the padding is then always 0.
    fn heap_aligns_to_a_pointer_only() -> bool {
        sys::LV_USE_STDLIB_MALLOC == sys::LV_STDLIB_BUILTIN
    }

    /// Creates objects of other sizes after `index`, so that the next block
    /// of an over-aligned class starts at another address modulo its
    /// alignment.
    fn shift_the_heap(parent: &mut ObjMut<'_, Obj>, index: usize) {
        match index % 4 {
            0 => {
                Obj::create(parent).unwrap();
            }
            1 => {
                Arc::create(parent).unwrap();
            }
            2 => {
                Small::create(parent, Marker { id: Cell::new(0) }).unwrap();
                Obj::create(parent).unwrap();
            }
            _ => {}
        }
    }

    /// Checks the paddings (bytes between the start of the region of the
    /// state and the state) that a test measured for a state aligned to
    /// `align`: at most the slack, and under the built-in heap not all
    /// zero. A state aligned at most to a pointer has no padding, and the
    /// C library heap may align every block to 16: the assertion does not
    /// apply there, and the test says so.
    fn check_paddings(paddings: &[usize], align: usize) {
        let slack = align.saturating_sub(size_of::<usize>());
        assert!(paddings.iter().all(|&padding| padding <= slack));
        if slack == 0 {
            eprintln!("no padding to test: alignment {align} <= pointer size");
        } else if heap_aligns_to_a_pointer_only() {
            assert!(
                paddings.iter().any(|&padding| padding != 0),
                "alignment {align}: every state sat at the start of its region {paddings:?}"
            );
        } else {
            eprintln!("padding assertion skipped: the heap is not LVGL's built-in allocator");
        }
    }

    /// Asserts that a state at `address` with `len` bytes lies in the
    /// instance of `class` of `object`, after the first `after` bytes.
    fn assert_inside(
        object: *mut sys::lv_obj_t,
        class: *const sys::lv_obj_class_t,
        address: usize,
        len: usize,
        after: usize,
    ) {
        // SAFETY: a class written by a creation.
        let instance = unsafe { sys::lvgl_sys_obj_class_instance_size(class) } as usize;
        assert!(address >= object.addr() + after);
        assert!(address + len <= object.addr() + instance);
    }

    #[test]
    fn an_over_aligned_state_is_aligned_inside_the_instance() {
        assert!(align_of::<Wide>() > size_of::<usize>());
        let mut guard = guard();
        let mut lv = session(&mut guard);
        dropped();
        let parent = container(&mut lv);
        let mut objects = Vec::new();
        let mut paddings = Vec::new();
        // Objects of other sizes between the creations move the next block:
        // the residues of the addresses modulo 16 differ.
        for id in 1..=16 {
            let mut parent = edit::<Obj>(&mut lv, parent);
            let aligned = Aligned::create(&mut parent, Wide::new(id)).unwrap();
            let state = aligned.state();
            let address = state as *const Wide as usize;
            let object = aligned.as_ptr();
            assert_eq!(address % align_of::<Wide>(), 0, "object {id}");
            // The region starts after the instance of `Obj`, rounded to a
            // pointer, and holds the slack before the state.
            let region = object.addr() + obj_size().next_multiple_of(size_of::<usize>());
            assert!(address >= region);
            assert_inside(
                object,
                Aligned::class(),
                address,
                size_of::<Wide>(),
                obj_size(),
            );
            assert_eq!((state.probe.id, state.tail.get()), (id, 1));
            // SAFETY: a written class.
            let instance =
                unsafe { sys::lvgl_sys_obj_class_instance_size(Aligned::class()) } as usize;
            assert_eq!(
                instance,
                region - object.addr()
                    + (align_of::<Wide>() - size_of::<usize>())
                    + size_of::<Wide>()
            );
            paddings.push(address - region);
            objects.push(object);
            shift_the_heap(&mut parent, id as usize);
        }
        check_paddings(&paddings, align_of::<Wide>());
        for &object in &objects {
            let before = bytes_outside(
                object,
                Aligned::class(),
                &[(state_address(&mut lv, object), size_of::<Wide>())],
            );
            // Changes to the state leave the base fields and the slack as
            // they are.
            let mut view = edit::<Aligned>(&mut lv, object);
            let state = view.state_mut();
            state.tail.set(0xff);
            state.probe.value.set(u32::MAX);
            state.probe.id += 100;
            let after = bytes_outside(
                object,
                Aligned::class(),
                &[(state_address(&mut lv, object), size_of::<Wide>())],
            );
            assert_eq!(before, after);
            // The bytes outside the state beyond the instance of `Obj`
            // (slack, padding) are still zero: nothing wrote there.
            assert!(after.iter().skip(obj_size()).all(|&(_, byte)| byte == 0));
        }
        assert!(dropped().is_empty());
        edit::<Obj>(&mut lv, parent).delete().unwrap();
        // Each state is dropped once, with the id that `state_mut` changed.
        let mut ids = dropped();
        ids.retain(|&id| id != 0);
        ids.sort_unstable();
        assert_eq!(ids, (101..=116).collect::<Vec<_>>());
    }

    /// The address of the state of the `Aligned` object at `object`.
    fn state_address(lv: &mut Lvgl, object: *mut sys::lv_obj_t) -> usize {
        edit::<Aligned>(lv, object).view().state() as *const Wide as usize
    }

    #[test]
    fn a_state_with_a_u64_is_aligned_on_every_target() {
        assert_eq!(align_of::<Stamp>(), align_of::<u64>());
        let mut guard = guard();
        let mut lv = session(&mut guard);
        dropped();
        let parent = container(&mut lv);
        let mut paddings = Vec::new();
        for id in 1..=16 {
            let mut parent = edit::<Obj>(&mut lv, parent);
            let timed = Timed::create(
                &mut parent,
                Stamp {
                    id,
                    micros: Cell::new(u64::from(id) << 40),
                },
            )
            .unwrap();
            let state = timed.state();
            let address = state as *const Stamp as usize;
            assert_eq!(address % align_of::<u64>(), 0);
            assert_inside(
                timed.as_ptr(),
                Timed::class(),
                address,
                size_of::<Stamp>(),
                obj_size(),
            );
            assert_eq!(state.micros.get(), u64::from(id) << 40);
            if align_of::<u64>() > size_of::<usize>() {
                let region =
                    timed.as_ptr().addr() + obj_size().next_multiple_of(size_of::<usize>());
                paddings.push(address - region);
            } else {
                // A state aligned at most to a pointer sits at the offset
                // aligned for it: no region and no padding to measure.
                assert_eq!(
                    address,
                    timed.as_ptr().addr() + obj_size().next_multiple_of(align_of::<u64>())
                );
            }
            shift_the_heap(&mut parent, id as usize);
        }
        // On a 64-bit target `u64` is aligned to the pointer size: no
        // padding exists and the check says so. On wasm32 and other 32-bit
        // targets it is aligned to 8, more than LVGL's heap (4).
        check_paddings(&paddings, align_of::<u64>());
        edit::<Obj>(&mut lv, parent).delete().unwrap();
        let mut ids = dropped();
        ids.retain(|&id| id != 0);
        ids.sort_unstable();
        assert_eq!(ids, (1..=16).collect::<Vec<_>>());
    }

    #[test]
    fn an_over_aligned_state_after_a_small_state_starts_at_a_rounded_offset() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        dropped();
        let parent = container(&mut lv);
        let pointer = size_of::<usize>();
        // The instance of `Small` is `Obj` and one byte: not a multiple of
        // `HEAP_ALIGN`, so the region of `Mixed` starts at the next multiple.
        let small = obj_size() + size_of::<Marker>();
        assert_ne!(small % pointer, 0);
        let region = small.next_multiple_of(pointer);
        let mut paddings = Vec::new();
        for id in 1..=16u8 {
            let mut parent = edit::<Obj>(&mut lv, parent);
            let mixed = Mixed::create(
                &mut parent,
                (
                    Marker {
                        id: Cell::new(100 + id),
                    },
                    Wide::new(u32::from(id)),
                ),
            )
            .unwrap();
            let object = mixed.as_ptr();
            let first = {
                let base: &Small = mixed;
                base.state() as *const Marker as usize
            };
            let second = mixed.state() as *const Wide as usize;
            // The first state sits right after `Obj`.
            assert_eq!(first, object.addr() + obj_size());
            assert_eq!(second % align_of::<Wide>(), 0);
            // The second region starts at the rounded size of `Small`.
            assert!(second >= object.addr() + region);
            assert_inside(object, Mixed::class(), second, size_of::<Wide>(), small);
            // SAFETY: written classes.
            let (small_size, mixed_size) = unsafe {
                (
                    sys::lvgl_sys_obj_class_instance_size(Small::class()) as usize,
                    sys::lvgl_sys_obj_class_instance_size(Mixed::class()) as usize,
                )
            };
            assert_eq!(small_size, small);
            assert_eq!(
                mixed_size,
                region + (align_of::<Wide>() - pointer) + size_of::<Wide>()
            );
            assert_eq!(mixed.state().probe.id, u32::from(id));
            assert_eq!(mixed.state().tail.get(), 1);
            let base: &Small = mixed;
            assert_eq!(base.state().id.get(), 100 + id);
            paddings.push(second - (object.addr() + region));
            shift_the_heap(&mut parent, usize::from(id));
        }
        check_paddings(&paddings, align_of::<Wide>());
        // One drop each, the subclass first.
        let last = {
            let mut parent = edit::<Obj>(&mut lv, parent);
            Mixed::create(&mut parent, (Marker { id: Cell::new(200) }, Wide::new(99)))
                .unwrap()
                .as_ptr()
        };
        dropped();
        edit::<Mixed>(&mut lv, last).delete().unwrap();
        assert_eq!(dropped(), [99, 200]);
        edit::<Obj>(&mut lv, parent).delete().unwrap();
        // The 16 other objects drop their two states each (the fillers of
        // `shift_the_heap` drop a marker with id 0).
        let mut ids = dropped();
        ids.retain(|&id| id != 0);
        ids.sort_unstable();
        let expected: Vec<u32> = (1..=16).chain(101..=116).collect();
        assert_eq!(ids, expected);
    }

    #[test]
    fn an_over_aligned_state_over_arc_stays_clear_of_the_arc() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        dropped();
        let parent = container(&mut lv);
        // SAFETY: the class of `Arc` is always written.
        let arc =
            unsafe { sys::lvgl_sys_obj_class_instance_size(&raw const sys::lv_arc_class) } as usize;
        let pointer = size_of::<usize>();
        let region = arc.next_multiple_of(pointer);
        let mut paddings = Vec::new();
        let mut objects = Vec::new();
        for id in 1..=16 {
            let mut parent = edit::<Obj>(&mut lv, parent);
            let ring = Ring::create(&mut parent, Wide::new(id)).unwrap();
            let object = ring.as_ptr();
            let address = ring.state() as *const Wide as usize;
            assert_eq!(address % align_of::<Wide>(), 0);
            assert!(address >= object.addr() + region);
            assert_inside(object, Ring::class(), address, size_of::<Wide>(), arc);
            // SAFETY: a written class.
            let instance = unsafe { sys::lvgl_sys_obj_class_instance_size(Ring::class()) } as usize;
            assert_eq!(
                instance,
                region + (align_of::<Wide>() - pointer) + size_of::<Wide>()
            );
            paddings.push(address - (object.addr() + region));
            objects.push(object);
            shift_the_heap(&mut parent, id as usize);
        }
        check_paddings(&paddings, align_of::<Wide>());
        for (index, &object) in objects.iter().enumerate() {
            let id = index as u32 + 1;
            // The arc's own setters and getters leave the state alone, and
            // the state's changes leave the arc alone.
            // SAFETY: a live arc, session held.
            unsafe {
                sys::lv_arc_set_range(object, 0, 1000);
                sys::lv_arc_set_value(object, 900);
                sys::lv_arc_set_bg_angles(object, 10, 350);
                sys::lv_arc_set_rotation(object, 45);
                sys::lv_arc_set_mode(object, sys::lv_arc_mode_t_LV_ARC_MODE_REVERSE);
            }
            let mut view = edit::<Ring>(&mut lv, object);
            assert_eq!(
                (
                    view.view().state().probe.id,
                    view.view().state().probe.value.get(),
                    view.view().state().tail.get()
                ),
                (id, id * 10, 1)
            );
            let state = view.state_mut();
            state.tail.set(0xff);
            state.probe.value.set(u32::MAX);
            // SAFETY: as above.
            unsafe {
                assert_eq!(sys::lv_arc_get_value(object), 900);
                assert_eq!(sys::lv_arc_get_min_value(object), 0);
                assert_eq!(sys::lv_arc_get_max_value(object), 1000);
                assert_eq!(sys::lv_arc_get_rotation(object), 45);
                assert_eq!(sys::lv_arc_get_bg_angle_start(object), 10);
                assert_eq!(sys::lv_arc_get_bg_angle_end(object), 350);
                assert_eq!(
                    sys::lv_arc_get_mode(object),
                    sys::lv_arc_mode_t_LV_ARC_MODE_REVERSE
                );
            }
            let state = view.view().state();
            assert_eq!(
                (state.probe.id, state.probe.value.get(), state.tail.get()),
                (id, u32::MAX, 0xff)
            );
        }
        assert!(dropped().is_empty());
        // One drop each.
        let last = objects[0];
        edit::<Ring>(&mut lv, last).delete().unwrap();
        assert_eq!(dropped(), [1]);
        edit::<Obj>(&mut lv, parent).delete().unwrap();
        let mut ids = dropped();
        ids.retain(|&id| id != 0);
        ids.sort_unstable();
        assert_eq!(ids, (2..=16).collect::<Vec<_>>());
    }

    #[test]
    fn a_state_in_a_class_over_arc_sits_at_the_arc_size_rounded_up() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        dropped();
        let parent = container(&mut lv);
        // SAFETY: the class of `Arc` is always written.
        let arc =
            unsafe { sys::lvgl_sys_obj_class_instance_size(&raw const sys::lv_arc_class) } as usize;
        // A state that is not over-aligned sits at the end of the base
        // instance, rounded up to its own alignment: no slack, no padding.
        let offset = arc.next_multiple_of(align_of::<Probe>());
        let mut objects = Vec::new();
        for id in 1..=8 {
            let mut parent = edit::<Obj>(&mut lv, parent);
            let spinner = Spinner::create(&mut parent, Probe::new(id)).unwrap();
            let object = spinner.as_ptr();
            let address = spinner.state() as *const Probe as usize;
            assert_eq!(address, object.addr() + offset);
            assert_inside(object, Spinner::class(), address, size_of::<Probe>(), arc);
            // SAFETY: a written class.
            let instance =
                unsafe { sys::lvgl_sys_obj_class_instance_size(Spinner::class()) } as usize;
            assert_eq!(instance, offset + size_of::<Probe>());
            objects.push(object);
            shift_the_heap(&mut parent, id as usize);
        }
        for (index, &object) in objects.iter().enumerate() {
            let id = index as u32 + 1;
            // The arc's calls leave the state alone, and the state's
            // changes leave the arc alone.
            // SAFETY: a live arc, session held.
            unsafe {
                sys::lv_arc_set_range(object, 0, 1000);
                sys::lv_arc_set_value(object, 900);
                sys::lv_arc_set_bg_angles(object, 10, 350);
            }
            let mut view = edit::<Spinner>(&mut lv, object);
            assert_eq!(
                (view.view().state().id, view.view().state().value.get()),
                (id, id * 10)
            );
            view.state_mut().value.set(u32::MAX);
            // SAFETY: as above.
            unsafe {
                assert_eq!(sys::lv_arc_get_value(object), 900);
                assert_eq!(sys::lv_arc_get_bg_angle_start(object), 10);
                assert_eq!(sys::lv_arc_get_bg_angle_end(object), 350);
            }
            assert_eq!(view.view().state().value.get(), u32::MAX);
        }
        assert!(dropped().is_empty());
        let first = objects[0];
        edit::<Spinner>(&mut lv, first).delete().unwrap();
        assert_eq!(dropped(), [1]);
        edit::<Obj>(&mut lv, parent).delete().unwrap();
        let mut ids = dropped();
        // `shift_the_heap` made objects whose state has the id 0.
        ids.retain(|&id| id != 0);
        ids.sort_unstable();
        assert_eq!(ids, (2..=8).collect::<Vec<_>>());
    }

    /// A new `Spy` under `parent`.
    fn new_spy(lv: &mut Lvgl, parent: *mut sys::lv_obj_t) -> *mut sys::lv_obj_t {
        Spy::create(&mut edit::<Obj>(lv, parent), Entry(1))
            .unwrap()
            .as_ptr()
    }

    #[test]
    fn a_drop_started_by_safe_code_cannot_enter_a_session() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        entered();
        let parent = container(&mut lv);
        let spy = new_spy(&mut lv, parent);
        edit::<Spy>(&mut lv, spy).delete().unwrap();
        // The session of the caller is held, so `entered` alone already
        // refuses: the next test checks the level of the destructor.
        assert_eq!(entered(), [Some(Error::Reentrant)]);
        edit::<Obj>(&mut lv, parent).delete().unwrap();
        // The level was left: once the caller's session ends, a session
        // starts.
        drop(lv);
        let lv = session(&mut guard);
        drop(lv);
    }

    #[test]
    fn a_drop_started_by_raw_code_cannot_enter_a_session() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        entered();
        let parent = container(&mut lv);
        let spy = new_spy(&mut lv, parent);
        // Raw deletion with the session held. As in the safe case, the
        // held session already refuses, so this part does not prove the
        // level of the destructor.
        // SAFETY: a live object, session held, outside a callback.
        unsafe { sys::lv_obj_delete(spy) };
        assert_eq!(entered(), [Some(Error::Reentrant)]);
        let spy = new_spy(&mut lv, parent);
        // Raw deletion at depth 0 by code that holds LVGL without a session
        // (the lock serializes the tests): only the level of the destructor
        // refuses the session here.
        drop(lv);
        // SAFETY: a live object; the test holds the lock, and LVGL runs
        // nowhere else.
        unsafe { sys::lv_obj_delete(spy) };
        assert_eq!(entered(), [Some(Error::Reentrant)]);
        // The level is left: a session starts.
        let mut lv = session(&mut guard);
        edit::<Obj>(&mut lv, parent).delete().unwrap();
        assert_eq!(entered(), []);
    }

    /// The children of `parent`: a `Warden` that owns the other one, and the
    /// owned object. Returns the pointer of the `Warden` and the handle of
    /// the owned object.
    #[cfg(not(lvgl_rust_views_only))]
    fn warden_with_owned(
        lv: &mut Lvgl,
        parent: *mut sys::lv_obj_t,
    ) -> (*mut sys::lv_obj_t, lvgl_rust::Handle<Obj>) {
        let other = Obj::create_owned(&mut edit::<Obj>(lv, parent)).unwrap();
        let handle = other.handle();
        let warden = Warden::create(&mut edit::<Obj>(lv, parent), Keeper(other))
            .unwrap()
            .as_ptr();
        // SAFETY: a live object, session held.
        assert_eq!(unsafe { sys::lv_obj_get_child_count(parent) }, 2);
        (warden, handle)
    }

    #[cfg(not(lvgl_rust_views_only))]
    #[test]
    fn an_owned_dropped_by_a_state_is_deleted_at_the_next_drain() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let parent = container(&mut lv);
        let (warden, handle) = warden_with_owned(&mut lv, parent);
        edit::<Warden>(&mut lv, warden).delete().unwrap();
        // `Owned::drop` ran inside the destructor and only recorded a
        // request: the object is still a child, but its handle is already
        // dead.
        // SAFETY: a live object, session held.
        assert_eq!(unsafe { sys::lv_obj_get_child_count(parent) }, 1);
        assert!(handle.get(&lv).is_err());
        lv.timer_handler();
        // SAFETY: as above.
        assert_eq!(unsafe { sys::lv_obj_get_child_count(parent) }, 0);
        assert!(handle.get(&lv).is_err());
        edit::<Obj>(&mut lv, parent).delete().unwrap();
    }

    #[cfg(not(lvgl_rust_views_only))]
    #[test]
    fn an_owned_dropped_by_a_state_in_a_raw_deletion_waits_for_the_drain() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        let parent = container(&mut lv);
        let (warden, handle) = warden_with_owned(&mut lv, parent);
        drop(lv);
        // SAFETY: a live object; the test holds the lock, and LVGL runs
        // nowhere else.
        unsafe { sys::lv_obj_delete(warden) };
        // No session started since, so nothing drained.
        // SAFETY: as above.
        assert_eq!(unsafe { sys::lv_obj_get_child_count(parent) }, 1);
        let mut lv = session(&mut guard);
        // `Lvgl::enter` carried out the request.
        // SAFETY: as above.
        assert_eq!(unsafe { sys::lv_obj_get_child_count(parent) }, 0);
        assert!(handle.get(&lv).is_err());
        edit::<Obj>(&mut lv, parent).delete().unwrap();
    }

    #[test]
    fn two_over_aligned_states_in_a_chain_do_not_overlap() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        dropped();
        let parent = container(&mut lv);
        for id in [10, 20, 30] {
            let mut parent = edit::<Obj>(&mut lv, parent);
            let doubly = Doubly::create(&mut parent, (Wide::new(id), Wider::new(id + 1))).unwrap();
            let object = doubly.as_ptr();
            let base: &Aligned = doubly;
            let first = base.state() as *const Wide as usize;
            let second = doubly.state() as *const Wider as usize;
            assert_eq!(first % align_of::<Wide>(), 0);
            assert_eq!(second % align_of::<Wider>(), 0);
            // The second region follows the whole first one, slack included.
            assert!(first >= object.addr() + obj_size());
            assert!(second >= first + size_of::<Wide>());
            // SAFETY: a written class.
            let instance =
                unsafe { sys::lvgl_sys_obj_class_instance_size(Doubly::class()) } as usize;
            assert!(second + size_of::<Wider>() <= object.addr() + instance);
            assert_eq!(
                (base.state().probe.id, doubly.state().probe.id),
                (id, id + 1)
            );
            doubly.state().extra.set(u64::MAX);
            assert_eq!(base.state().tail.get(), 1, "the second state stays apart");
            // A state without slack after an over-aligned one: its own
            // region follows the first.
            let trailing =
                Trailing::create(&mut parent, (Wide::new(id + 2), Probe::new(id + 3))).unwrap();
            let base: &Aligned = trailing;
            let own = trailing.state() as *const Probe as usize;
            assert_eq!(own % align_of::<Probe>(), 0);
            assert!(own >= base.state() as *const Wide as usize + size_of::<Wide>());
            assert_eq!(base.state().tail.get(), 1);
            assert_eq!(
                (base.state().probe.id, trailing.state().id),
                (id + 2, id + 3)
            );
            Obj::create(&mut parent).unwrap();
        }
        edit::<Obj>(&mut lv, parent).delete().unwrap();
        let mut ids = dropped();
        ids.sort_unstable();
        assert_eq!(ids, [10, 11, 12, 13, 20, 21, 22, 23, 30, 31, 32, 33]);
    }

    #[test]
    fn an_over_aligned_chain_drops_the_subclass_first() {
        let mut guard = guard();
        let mut lv = session(&mut guard);
        dropped();
        let parent = container(&mut lv);
        Doubly::create(
            &mut edit::<Obj>(&mut lv, parent),
            (Wide::new(1), Wider::new(2)),
        )
        .unwrap();
        edit::<Obj>(&mut lv, parent).clean().unwrap();
        assert_eq!(dropped(), [2, 1]);
        edit::<Obj>(&mut lv, parent).delete().unwrap();
        assert!(dropped().is_empty());
    }
}
