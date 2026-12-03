//! Focus groups: which objects keypads and encoders move between.

use crate::{
    Error, Handle, Indev, Lvgl, Obj, ObjMut, Owned, Widget,
    base::{
        gen_support::{getter_view, resolve_obj},
        handle::private::Sealed,
        registry::{Kind, meta::*, reg},
    },
    sys,
};
use core::{cell::UnsafeCell, marker::PhantomData, ptr, ptr::NonNull};

/// An LVGL group, as the type of [`Owned<Group>`](Owned) and
/// [`Handle<Group>`](Handle). Created by [`Lvgl::create_group`].
pub struct Group {
    _g: UnsafeCell<[u8; 0]>,
}

impl Sealed for Group {}
impl crate::Tracked for Group {}

impl Lvgl {
    /// Creates a group. Takes a registry slot ([`Error::RegistryFull`], or
    /// [`Error::OutOfMemory`] when a `growable-registry` cannot grow, as
    /// when LVGL cannot allocate the group); dropping the [`Owned`]
    /// deletes the group at the next drain (its objects and input devices
    /// are detached).
    pub fn create_group(&self) -> Result<Owned<Group>, Error> {
        // SAFETY: shared access; creating a group frees nothing.
        let g = unsafe { sys::lv_group_create() };
        if g.is_null() {
            return Err(Error::OutOfMemory);
        }
        let reg = reg();
        match reg.mint(g.cast(), Kind::Group) {
            Ok(minted) => {
                reg.slot(minted.index).set(OWNED);
                // SAFETY: a fresh slot tracking this group, owned by the
                // returned value only.
                Ok(unsafe { Owned::from_raw(minted.raw) })
            }
            Err(error) => {
                // SAFETY: not handed out yet: no object or device uses it.
                unsafe { sys::lv_group_delete(g) };
                Err(error)
            }
        }
    }
}

/// A view of a group, whoever created it: the crate ([`Owned<Group>`](Owned))
/// or raw code. It borrows the session, so no exclusive call (a drain that
/// deletes the group, for instance) runs while it lives. Made by
/// [`Handle::get`](Handle::get), [`Lvgl::default_group`], [`Obj::group`] and
/// [`IndevView::group`](crate::IndevView::group).
///
/// A view gives queries only. [`GroupView::handle`] gives the [`Handle`] of
/// a group the crate tracks, which the changing calls take; a group raw
/// code created has none.
#[derive(Clone, Copy, Debug)]
pub struct GroupView<'a> {
    group: NonNull<sys::lv_group_t>,
    _lv: PhantomData<&'a Lvgl>,
}

impl PartialEq for GroupView<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.group == other.group
    }
}

impl Eq for GroupView<'_> {}

impl<'a> GroupView<'a> {
    /// # Safety
    ///
    /// `group` is a live group and stays so for `'a`.
    pub(crate) unsafe fn new(group: NonNull<sys::lv_group_t>) -> Self {
        Self {
            group,
            _lv: PhantomData,
        }
    }

    /// The LVGL group, for raw calls.
    pub fn as_ptr(self) -> *mut sys::lv_group_t {
        self.group.as_ptr()
    }

    /// The handle of this group, if the crate tracks it and it is not
    /// being deleted: `None` for a group raw code created. Scans the
    /// registry's used slots, since groups have no id.
    pub fn handle(self) -> Option<Handle<Group>> {
        let reg = reg();
        let index = reg.find_group(self.as_ptr().cast())?;
        // SAFETY: the raw handle of a live slot tracking this group.
        Some(unsafe { Handle::from_slot(reg.handle_raw(index)) })
    }

    /// The number of objects in the group (`lv_group_get_obj_count`).
    pub fn obj_count(self) -> u32 {
        // SAFETY: shared access; a live group (`lv_group.c:391-395`).
        unsafe { sys::lv_group_get_obj_count(self.as_ptr()) }
    }

    /// The object at `index` in the group, or `None` past the end
    /// (`lv_group_get_obj_by_index`). LVGL walks the list and compares a
    /// counter with `index`, so no value reads outside it
    /// (`lv_group.c:397-410`). Inside callbacks, `None` also for an object
    /// that is being deleted or whose constructors may still run.
    pub fn obj_at(self, index: u32) -> Option<&'a Obj> {
        // SAFETY: as above.
        getter_view(unsafe { sys::lv_group_get_obj_by_index(self.as_ptr(), index) })
    }

    /// The focused object, if any (`lv_group_get_focused`). Inside
    /// callbacks, `None` also for an object that is being deleted or whose
    /// constructors may still run.
    pub fn focused(self) -> Option<&'a Obj> {
        // SAFETY: shared access; a live group (`lv_group.c:359-365`).
        getter_view(unsafe { sys::lv_group_get_focused(self.as_ptr()) })
    }
}

impl Handle<Group> {
    /// A view of the group, or [`Error::Dead`] if it was deleted.
    pub fn get(self, lv: &Lvgl) -> Result<GroupView<'_>, Error> {
        let _ = lv;
        let group = reg().resolve(self.raw(), Kind::Group, ptr::null())?;
        // SAFETY: resolved: a live group, which the borrow of the session
        // keeps alive.
        Ok(unsafe { GroupView::new(group.cast()) })
    }
}

impl Lvgl {
    /// The default group, where new focusable widgets join, or `None`
    /// (`lv_group_get_default`). LVGL clears it when the group is deleted
    /// (`lv_group.c:103`).
    pub fn default_group(&self) -> Option<GroupView<'_>> {
        // SAFETY: shared access.
        let group = unsafe { sys::lv_group_get_default() };
        // SAFETY: a group the default points to is live (`lv_group.c:103`),
        // and stays so while the session is borrowed.
        NonNull::new(group).map(|group| unsafe { GroupView::new(group) })
    }
}

impl Obj {
    /// The group the object belongs to, or `None` (`lv_obj_get_group`).
    ///
    /// Limit: `lv_group_add_obj` stores the group in the object before it
    /// links the object into the list of the group (`lv_group.c:141-145`).
    /// If LVGL cannot allocate that link, the object keeps a group it is
    /// not in, and deleting the group does not clear the field: this call
    /// then returns a freed group. LVGL reaches that state only when
    /// `LV_USE_ASSERT_MALLOC` is off: when it is on (both vendored
    /// configurations), the failure calls `LV_ASSERT_HANDLER`, which by
    /// default never returns. Keep `LV_USE_ASSERT_MALLOC` on, or do not use
    /// this call on a configuration that lets allocations fail.
    /// [`Handle::add_obj`] cannot repair the field: no LVGL call clears it
    /// for an object that is not in the list.
    pub fn group(&self) -> Option<GroupView<'_>> {
        // SAFETY: shared access; a live object (view invariant).
        let group = unsafe { sys::lv_obj_get_group(self.as_ptr()) };
        // SAFETY: `lv_group_delete` clears the field of the objects in its
        // list (`lv_group.c:87-91`), and `lv_group_add_obj` links an object
        // right after it sets the field (`lv_group.c:141-145`, but see the
        // limit above), so a group read from an object is live, and stays
        // so while the object's view lives.
        NonNull::new(group).map(|group| unsafe { GroupView::new(group) })
    }
}

fn group(handle: Handle<Group>) -> Result<*mut sys::lv_group_t, Error> {
    reg()
        .resolve(handle.raw(), Kind::Group, ptr::null())
        .map(|p| p.as_ptr().cast())
}

impl Handle<Group> {
    /// Adds `obj` to the group. Exclusive access: focus may move, sending
    /// FOCUSED and DEFOCUSED while LVGL walks the group.
    pub fn add_obj(self, lv: &mut Lvgl, obj: Handle<Obj>) -> Result<(), Error> {
        let _ = lv;
        let (g, o) = (group(self)?, resolve_obj(obj)?);
        // SAFETY: exclusive access; a live group and object.
        unsafe { sys::lv_group_add_obj(g, o) };
        Ok(())
    }

    /// Removes every object from the group.
    pub fn remove_all(self, lv: &mut Lvgl) -> Result<(), Error> {
        let _ = lv;
        // SAFETY: as above.
        unsafe { sys::lv_group_remove_all_objs(group(self)?) };
        Ok(())
    }

    /// Focuses the next object.
    pub fn focus_next(self, lv: &mut Lvgl) -> Result<(), Error> {
        let _ = lv;
        // SAFETY: as above.
        unsafe { sys::lv_group_focus_next(group(self)?) };
        Ok(())
    }

    /// Focuses the previous object.
    pub fn focus_prev(self, lv: &mut Lvgl) -> Result<(), Error> {
        let _ = lv;
        // SAFETY: as above.
        unsafe { sys::lv_group_focus_prev(group(self)?) };
        Ok(())
    }

    /// Switches between navigating (encoder steps move focus) and editing
    /// the focused object.
    pub fn set_editing(self, lv: &mut Lvgl, editing: bool) -> Result<(), Error> {
        let _ = lv;
        // SAFETY: as above.
        unsafe { sys::lv_group_set_editing(group(self)?, editing) };
        Ok(())
    }

    /// Whether focus wraps around at the ends.
    pub fn set_wrap(self, lv: &Lvgl, wrap: bool) -> Result<(), Error> {
        let _ = lv;
        // SAFETY: shared access; a flag.
        unsafe { sys::lv_group_set_wrap(group(self)?, wrap) };
        Ok(())
    }

    /// Makes this the default group: new focusable widgets join it.
    /// Deleting the group clears it (`lv_group.c:103`).
    pub fn set_default(self, lv: &Lvgl) -> Result<(), Error> {
        let _ = lv;
        // SAFETY: shared access; LVGL forgets the group when it is deleted.
        unsafe { sys::lv_group_set_default(group(self)?) };
        Ok(())
    }

    /// The focused object. Inside callbacks, `None` also for an object that
    /// is being deleted or whose constructors may still run.
    pub fn focused(self, lv: &Lvgl) -> Result<Option<&Obj>, Error> {
        let _ = lv;
        // SAFETY: shared access; a live group.
        Ok(getter_view(unsafe {
            sys::lv_group_get_focused(group(self)?)
        }))
    }

    /// The number of objects in the group.
    pub fn obj_count(self, lv: &Lvgl) -> Result<u32, Error> {
        let _ = lv;
        // SAFETY: as above.
        Ok(unsafe { sys::lv_group_get_obj_count(group(self)?) })
    }
}

impl Indev {
    /// Sends this device's keys or encoder steps to `group` (`None`: no
    /// group). LVGL detaches the group when it is deleted.
    pub fn set_group(
        &mut self,
        lv: &mut Lvgl,
        group_handle: Option<Handle<Group>>,
    ) -> Result<(), Error> {
        let _ = lv;
        let g = match group_handle {
            Some(h) => group(h)?,
            None => ptr::null_mut(),
        };
        // SAFETY: exclusive access; a live device and group (or none).
        unsafe { sys::lv_indev_set_group(self.as_ptr(), g) };
        Ok(())
    }
}

impl<W: Widget> ObjMut<'_, W> {
    /// Removes the object from its group, if any. Exclusive access: the
    /// group's list node is freed while focus may move.
    pub fn remove_from_group(&mut self) {
        // SAFETY: exclusive access; a live object.
        unsafe { sys::lv_group_remove_obj(self.as_raw()) }
    }
}
