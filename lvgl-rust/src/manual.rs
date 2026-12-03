//! Hand-written wrappers where LVGL needs more than a type can say: state
//! that another call must update, or values that would divide by zero.

#[cfg(lv_use_dropdown)]
mod dropdown {
    use crate::{sys, widgets::Dropdown};
    use core::ffi::CStr;

    impl Dropdown {
        /// Sets the options (`"a\nb\nc"`), which LVGL copies.
        ///
        /// `lv_dropdown_set_options`.
        pub fn set_options(&self, options: &CStr) {
            // SAFETY: shared access, live dropdown; LVGL copies the text.
            unsafe { sys::lv_dropdown_set_options(self.as_ptr(), options.as_ptr()) };
            self.repoint_list_label();
        }

        /// Sets options that LVGL keeps without copying.
        ///
        /// `lv_dropdown_set_options_static`.
        pub fn set_options_static(&self, options: &'static CStr) {
            // SAFETY: as above; the text is `'static`.
            unsafe { sys::lv_dropdown_set_options_static(self.as_ptr(), options.as_ptr()) };
            self.repoint_list_label();
        }

        /// Removes every option.
        ///
        /// `lv_dropdown_clear_options`.
        pub fn clear_options(&self) {
            // SAFETY: as above.
            unsafe { sys::lv_dropdown_clear_options(self.as_ptr()) };
            self.repoint_list_label();
        }

        /// Opening the list makes its label show `options` as static text
        /// (`lv_dropdown.c:610`), and the option setters free the old
        /// options without updating it (`:224-412`): point the label at
        /// the current options.
        fn repoint_list_label(&self) {
            // SAFETY: a live dropdown under the token; its list's first
            // child is the label (`lv_dropdown.c:818`), and the options
            // (or a literal) outlive it until the next setter.
            unsafe {
                let list = sys::lv_dropdown_get_list(self.as_ptr());
                if list.is_null() {
                    return;
                }
                let label = sys::lv_obj_get_child(list, 0);
                if !label.is_null() {
                    sys::lv_label_set_text_static(
                        label,
                        sys::lv_dropdown_get_options(self.as_ptr()),
                    );
                }
            }
        }
    }
}

#[cfg(lv_use_label)]
mod label {
    use crate::{Error, sys, widgets::Label};
    use core::ffi::CStr;

    impl Label {
        /// Shows `text` without copying it (`None`: refreshes the current
        /// text). Refused with [`Error::Internal`] on the label of a
        /// textarea, which edits its text in place (`lv_textarea.c:257`).
        ///
        /// `lv_label_set_text_static`.
        pub fn set_text_static(&self, text: Option<&'static CStr>) -> Result<(), Error> {
            #[cfg(lv_use_textarea)]
            if self.is_textarea_label() {
                return Err(Error::Internal);
            }
            // SAFETY: shared access, live label; the text is `'static`.
            unsafe {
                sys::lv_label_set_text_static(
                    self.as_ptr(),
                    text.map_or(core::ptr::null(), CStr::as_ptr),
                )
            };
            Ok(())
        }

        #[cfg(lv_use_textarea)]
        fn is_textarea_label(&self) -> bool {
            // SAFETY: a live label under the token; the parent is checked
            // to be a textarea before its label is read.
            unsafe {
                let parent = sys::lv_obj_get_parent(self.as_ptr());
                !parent.is_null()
                    && sys::lv_obj_has_class(parent, &raw const sys::lv_textarea_class)
                    && sys::lv_textarea_get_label(parent) == self.as_ptr()
            }
        }
    }
}

/// User flags: LVGL keeps four, `LV_OBJ_FLAG_USER_1` to `LV_OBJ_FLAG_USER_4`.
mod user_flags {
    use crate::{Error, Obj, sys};

    /// How many user flags an object has.
    const USER_FLAG_COUNT: u32 = 4;

    impl Obj {
        /// Sets user flag `bit` (0 to 3, for `LV_OBJ_FLAG_USER_1` to
        /// `LV_OBJ_FLAG_USER_4`). Refused ([`Error::InvalidArg`]) for a
        /// larger `bit`: LVGL checks it only with `LV_USE_CHECK_ARG`
        /// (`lv_obj.c:1411`), and computes `1 << (bit + 4)` on an `int`
        /// (`lv_obj.c:1419-1420`), which is undefined from `bit == 27`
        /// (`1 << 31` overflows an `int`).
        ///
        /// `lv_obj_set_user_flag`.
        pub fn set_user_flag(&self, bit: u32, value: bool) -> Result<(), Error> {
            if bit >= USER_FLAG_COUNT {
                return Err(Error::InvalidArg);
            }
            // SAFETY: shared access, live object; `bit` is below 4.
            unsafe { sys::lv_obj_set_user_flag(self.as_ptr(), bit, value) };
            Ok(())
        }

        /// Whether user flag `bit` (0 to 3) is set. Refused
        /// ([`Error::InvalidArg`]) for a larger `bit`, as
        /// [`set_user_flag`](Self::set_user_flag).
        ///
        /// `lv_obj_get_user_flag`.
        pub fn get_user_flag(&self, bit: u32) -> Result<bool, Error> {
            if bit >= USER_FLAG_COUNT {
                return Err(Error::InvalidArg);
            }
            // SAFETY: as above.
            Ok(unsafe { sys::lv_obj_get_user_flag(self.as_ptr(), bit) })
        }
    }
}

/// Palette colors. LVGL indexes static tables with the palette and the level
/// and checks them only under `LV_USE_CHECK_ARG` (`lv_palette.c:46-48`,
/// `:76-78`, `:109-111`): without it, `Palette::LAST` and `Palette::NONE`
/// (both outside the tables) and a level outside the range read past the
/// tables.
mod palette {
    use crate::{Error, Lvgl, enums::Palette, sys};

    /// Whether `p` names a palette: LVGL's tables have `LV_PALETTE_LAST`
    /// rows (`Palette::LAST` and `Palette::NONE` are not rows).
    fn is_row(p: Palette) -> bool {
        p.0 < Palette::LAST.0
    }

    impl Lvgl {
        /// The main color of palette `p`.
        ///
        /// Refused ([`Error::InvalidArg`]) for `Palette::LAST` and
        /// `Palette::NONE`, which are not palettes.
        ///
        /// `lv_palette_main`.
        pub fn palette_main(&self, p: Palette) -> Result<sys::lv_color_t, Error> {
            if !is_row(p) {
                return Err(Error::InvalidArg);
            }
            // SAFETY: `p` is a row of the table.
            #[allow(clippy::unnecessary_cast)] // the bindgen alias may be `u32` or `i32`
            Ok(unsafe { sys::lv_palette_main(p.0 as sys::lv_palette_t) })
        }

        /// Lighter shade `lvl` (1 to 5)
        /// of palette `p`.
        ///
        /// Refused ([`Error::InvalidArg`]) for `Palette::LAST`,
        /// `Palette::NONE` and a `lvl` outside `1..=5`.
        ///
        /// `lv_palette_lighten`.
        pub fn palette_lighten(&self, p: Palette, lvl: u8) -> Result<sys::lv_color_t, Error> {
            if !is_row(p) || !(1..=5).contains(&lvl) {
                return Err(Error::InvalidArg);
            }
            // SAFETY: `p` is a row of the table, `lvl` is 1 to 5.
            #[allow(clippy::unnecessary_cast)] // as above
            Ok(unsafe { sys::lv_palette_lighten(p.0 as sys::lv_palette_t, lvl) })
        }

        /// Darker shade `lvl` (1 to 4) of palette `p`. The darken tables
        /// have four levels, one fewer than the lighten tables.
        ///
        /// Refused ([`Error::InvalidArg`]) for `Palette::LAST`,
        /// `Palette::NONE` and a `lvl` outside `1..=4`.
        ///
        /// `lv_palette_darken`.
        pub fn palette_darken(&self, p: Palette, lvl: u8) -> Result<sys::lv_color_t, Error> {
            if !is_row(p) || !(1..=4).contains(&lvl) {
                return Err(Error::InvalidArg);
            }
            // SAFETY: `p` is a row of the table, `lvl` is 1 to 4.
            #[allow(clippy::unnecessary_cast)] // as above
            Ok(unsafe { sys::lv_palette_darken(p.0 as sys::lv_palette_t, lvl) })
        }
    }
}

#[cfg(lv_use_scale)]
mod scale {
    use crate::{Error, sys, widgets::Scale};

    impl Scale {
        /// Sets the range. `min == max` is refused ([`Error::InvalidArg`]):
        /// needles divide by `max - min` (`lv_scale.c:329, 384`).
        ///
        /// `lv_scale_set_range`.
        pub fn set_range(&self, min: i32, max: i32) -> Result<(), Error> {
            if min == max {
                return Err(Error::InvalidArg);
            }
            // SAFETY: shared access, live scale.
            unsafe { sys::lv_scale_set_range(self.as_ptr(), min, max) };
            Ok(())
        }

        /// Sets the minimum, refused if it equals the maximum.
        ///
        /// `lv_scale_set_min_value`.
        pub fn set_min_value(&self, min: i32) -> Result<(), Error> {
            // SAFETY: as above.
            if min == unsafe { sys::lv_scale_get_range_max_value(self.as_ptr()) } {
                return Err(Error::InvalidArg);
            }
            // SAFETY: as above.
            unsafe { sys::lv_scale_set_min_value(self.as_ptr(), min) };
            Ok(())
        }

        /// Sets the maximum, refused if it equals the minimum.
        ///
        /// `lv_scale_set_max_value`.
        pub fn set_max_value(&self, max: i32) -> Result<(), Error> {
            // SAFETY: as above.
            if max == unsafe { sys::lv_scale_get_range_min_value(self.as_ptr()) } {
                return Err(Error::InvalidArg);
            }
            // SAFETY: as above.
            unsafe { sys::lv_scale_set_max_value(self.as_ptr(), max) };
            Ok(())
        }
    }
}

/// A message box closes by deleting itself, or the backdrop LVGL made for it.
#[cfg(lv_use_msgbox)]
mod msgbox {
    use crate::{Error, ObjMut, base::structural, sys, widgets::MsgBox};
    use core::ptr;

    impl ObjMut<'_, MsgBox> {
        /// Closes the message box: deletes it and its children, and the
        /// backdrop LVGL made for a box without a parent.
        ///
        /// The object LVGL deletes gets the checks of
        /// [`delete`](ObjMut::delete): [`Error::Internal`] if it, or
        /// anything in it, is owned by the host (a custom class, see
        /// [`ExternalClassPolicy`](crate::ExternalClassPolicy)), and
        /// [`Error::Busy`] if it is a screen being loaded. Nothing is
        /// deleted on error.
        ///
        /// `lv_msgbox_close`.
        pub fn close(self) -> Result<(), Error> {
            let message_box = self.as_raw();
            // `lv_msgbox_close` deletes the parent of a box made with the
            // backdrop (`auto_parent`, private to LVGL). Whatever put a box
            // under a backdrop, checking the backdrop covers everything
            // either deletion would take (the box is in its subtree).
            // SAFETY: exclusive access, live box.
            let parent = unsafe { sys::lv_obj_get_parent(message_box) };
            // SAFETY: the descriptor is only compared.
            let backdrop = ptr::addr_of!(sys::lv_msgbox_backdrop_class);
            // SAFETY: `parent` is live when not null.
            let under_backdrop =
                !parent.is_null() && unsafe { sys::lv_obj_get_class(parent) } == backdrop;
            // The box itself is no deletable object under a backdrop: a
            // backdrop is not a widget the part tables describe.
            structural::check_delete(if under_backdrop { parent } else { message_box })?;
            // SAFETY: exclusive access, checks passed on every object the
            // call deletes.
            unsafe { sys::lv_msgbox_close(message_box) };
            Ok(())
        }
    }
}

/// Relations (`relations.toml`): an object that keeps another one gets it
/// cleared when that one is deleted.
#[cfg(all(lv_use_keyboard, lv_use_textarea, not(lvgl_rust_views_only)))]
mod keyboard {
    use crate::{
        Error, Handle, ObjMut, WidgetExt,
        base::{
            enter_crate_callback,
            gen_support::resolve_obj,
            registry::{Kind, reg},
        },
        event::{decode, encode},
        sys,
        widgets::{Keyboard, TextArea},
    };
    use core::ptr;

    impl ObjMut<'_, Keyboard> {
        /// Types into `textarea` (`None`: no textarea). LVGL keeps it; the
        /// keyboard forgets it when the textarea is deleted. Takes a
        /// registry slot for the keyboard.
        ///
        /// `lv_keyboard_set_textarea`.
        pub fn set_textarea(&mut self, textarea: Option<Handle<TextArea>>) -> Result<(), Error> {
            let keyboard = self.view().handle()?;
            let ta = match textarea {
                Some(h) => resolve_obj(h.upcast())?,
                None => ptr::null_mut(),
            };
            if !ta.is_null() {
                watch(ta, keyboard)?;
            }
            // SAFETY: exclusive access; a live textarea or NULL.
            unsafe { sys::lv_keyboard_set_textarea(self.as_raw(), ta) };
            Ok(())
        }
    }

    /// Installs, once per keyboard, a DELETE handler on `ta` that clears the
    /// keyboard's pointer.
    fn watch(ta: *mut sys::lv_obj_t, keyboard: Handle<Keyboard>) -> Result<(), Error> {
        let data = encode(keyboard);
        // SAFETY: a live object under exclusive access; descriptors are only
        // compared.
        unsafe {
            for i in 0..sys::lv_obj_get_event_count(ta) {
                let dsc = sys::lv_obj_get_event_dsc(ta, i);
                let same_cb = sys::lv_event_dsc_get_cb(dsc)
                    .is_some_and(|cb| ptr::fn_addr_eq(cb, forget as unsafe extern "C" fn(_)));
                if same_cb && sys::lv_event_dsc_get_user_data(dsc) == data {
                    return Ok(());
                }
            }
            let dsc = sys::lv_obj_add_event_cb(
                ta,
                Some(forget),
                sys::lv_event_code_t_LV_EVENT_DELETE,
                data,
            );
            if dsc.is_null() {
                Err(Error::OutOfMemory)
            } else {
                Ok(())
            }
        }
    }

    /// The textarea is being deleted: the keyboard (if still allocated)
    /// forgets it if it still types into it. Runs no user code.
    ///
    /// LVGL runs it inside the deletion, maybe at depth 0 (a deletion made
    /// by an exclusive call): it enters a level, so that nothing it reaches
    /// takes the depth for "no LVGL call runs". The keyboard is looked up
    /// by its slot only: a keyboard that is being deleted, or whose
    /// deletion is requested, is still allocated and must not keep a
    /// pointer to a freed textarea.
    unsafe extern "C" fn forget(e: *mut sys::lv_event_t) {
        // SAFETY: LVGL runs it inside a call made by the session holder;
        // the guard stays within this callback.
        let _level = unsafe { enter_crate_callback() };
        // SAFETY: a DELETE event of the textarea, with a keyboard handle
        // stored by `watch`.
        unsafe {
            let keyboard = decode::<Handle<Keyboard>>(sys::lv_event_get_user_data(e));
            let Some(kb) = reg().allocated(keyboard.raw(), Kind::Obj) else {
                return;
            };
            let kb = kb.as_ptr().cast::<sys::lv_obj_t>();
            let ta = sys::lv_event_get_target_obj(e);
            if sys::lv_keyboard_get_textarea(kb) == ta {
                sys::lvgl_sys_keyboard_forget_textarea(kb);
            }
        }
    }
}

/// Layout setters: the grid layout is set only with its templates
/// ([`ObjMut::set_grid_dsc_array`](crate::ObjMut::set_grid_dsc_array)), so
/// LVGL never takes its unchecked subgrid path (`grid.rs`).
mod layout {
    use crate::{Error, ObjMut, Selector, StyleMut, Widget, sys};

    /// Whether `layout` (as LVGL stores it: a `uint16_t`,
    /// `lv_obj_style_gen.c`) is `LV_LAYOUT_GRID`.
    pub(crate) const fn is_grid(layout: u16) -> bool {
        #[cfg(lv_use_grid)]
        {
            layout == sys::lv_layout_t_LV_LAYOUT_GRID as u16
        }
        #[cfg(not(lv_use_grid))]
        {
            let _ = layout;
            false
        }
    }

    impl<W: Widget> ObjMut<'_, W> {
        /// Sets the layout (`LV_LAYOUT_NONE`, `LV_LAYOUT_FLEX`, ...).
        /// `LV_LAYOUT_GRID` is refused ([`Error::InvalidArg`]): use
        /// `set_grid_dsc_array`, which sets it with its templates.
        ///
        /// `lv_obj_set_layout`.
        pub fn set_layout(&mut self, layout: u32) -> Result<(), Error> {
            // LVGL truncates to `uint16_t` (`lv_obj_pos.c:288`).
            if is_grid(layout as u16) {
                return Err(Error::InvalidArg);
            }
            // SAFETY: exclusive access to a live object (as generated).
            unsafe { sys::lv_obj_set_layout(self.as_raw(), layout) };
            Ok(())
        }

        /// Sets the `layout` style property; `LV_LAYOUT_GRID` is refused
        /// as in [`set_layout`](Self::set_layout).
        ///
        /// `lv_obj_set_style_layout`.
        pub fn set_style_layout(
            &mut self,
            value: u16,
            selector: impl Into<Selector>,
        ) -> Result<(), Error> {
            if is_grid(value) {
                return Err(Error::InvalidArg);
            }
            // SAFETY: as above.
            unsafe { sys::lv_obj_set_style_layout(self.as_raw(), value, selector.into().bits()) };
            Ok(())
        }

        /// Removes a local style property. The grid templates are refused
        /// ([`Error::InvalidArg`]): the grid layout set with them would stay
        /// without them. `Ok(false)` if the property was not set.
        ///
        /// `lv_obj_remove_local_style_prop`.
        pub fn remove_local_style_prop(
            &mut self,
            prop: sys::lv_style_prop_t,
            selector: impl Into<Selector>,
        ) -> Result<bool, Error> {
            #[cfg(lv_use_grid)]
            if crate::grid::is_template_prop(prop) {
                return Err(Error::InvalidArg);
            }
            // SAFETY: as above.
            Ok(unsafe {
                sys::lv_obj_remove_local_style_prop(self.as_raw(), prop, selector.into().bits())
            })
        }
    }

    impl StyleMut<'_> {
        /// Sets the `layout` property; `LV_LAYOUT_GRID` is refused
        /// ([`Error::InvalidArg`]): a style cannot carry an object's grid
        /// templates.
        ///
        /// `lv_style_set_layout`.
        pub fn set_layout(&mut self, value: u16) -> Result<(), Error> {
            if is_grid(value) {
                return Err(Error::InvalidArg);
            }
            // SAFETY: exclusive access to the style (as generated).
            unsafe { sys::lv_style_set_layout(self.as_raw(), value) };
            Ok(())
        }
    }
}

pub(crate) use layout::is_grid;
