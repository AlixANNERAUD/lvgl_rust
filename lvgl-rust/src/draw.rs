//! The draw function of custom classes ([`ClassOptions::on_draw`]).
//!
//! LVGL draws an object in `lv_obj_redraw` (`lv_refr.c:105-270`; `lv_obj_refr`,
//! `lv_refr.c:510`, only chooses the layer and calls it): it sends
//! `DRAW_MAIN_BEGIN`, `DRAW_MAIN` and `DRAW_MAIN_END` with the layer it
//! renders into, draws the children, then sends `DRAW_POST_BEGIN`,
//! `DRAW_POST` and `DRAW_POST_END`. These codes are in the restricted tier
//! (`events.toml`): the frames of the refresh keep layers across them, so
//! the draw function gets no [`Lvgl`](crate::Lvgl) access and no view, as
//! a restricted handler ([`QueryEvent`]).
//!
//! What it gets in addition is its object, as values: the area of the
//! object and, for a class with state, a shared reference to the state.
//! The state is valid whenever LVGL reaches the callback of the class:
//! [`CustomClass::create_with`] writes it before the constructors run,
//! and the destructor drops it last, after which `obj->class_p` is the base
//! class (`lv_obj_class.c:151-158`). The crate also calls the function only
//! when a view of the object would be allowed (not under construction, no
//! deleting ancestor), as for the event function. A shared reference never
//! meets a `&mut` to the same state: `state_mut` borrows an
//! [`ObjMut`](crate::ObjMut), which borrows the `Lvgl` access, so no LVGL
//! call (and no draw) runs while it lives. The state is `Send + 'static`
//! but need not be `Sync`: LVGL draws on the thread that holds the access,
//! and the reference does not outlive the call.
//!
//! The reference gives no more than a restricted handler already has: a
//! `Send + 'static` value cannot hold a view or an `Lvgl` (they are
//! borrowed for less than `'static`), and a restricted handler can already
//! reach any such value through a `static`.
//!
//! A class without state of its own cannot read the state of its base class
//! from its draw function. `DrawEvent::state` exists only for a class
//! declared with a state (`Chain = WithState<C>`), and `DrawEvent` has no
//! `Deref` to the event of the base class, as a view has to the view of its
//! base. The function of the base class sees its own state. A subclass that
//! needs the data declares a state of its own.
//!
//! Each draw code makes one ancestor walk (`getter_view`: the checks for
//! construction and deletion), and an object makes six draw codes in each
//! refresh: keep the function short.
//!
//! Drawing into the layer stays raw ([`Layer::as_ptr`]).
//!
//! [`ClassOptions::on_draw`]: crate::ClassOptions::on_draw

use crate::{
    CustomBase, CustomClass, Layer, QueryEvent, WithState, base::gen_support::getter_view,
    enums::EventCode, sys,
};
use core::{marker::PhantomData, ptr::NonNull};

/// A draw event delivered to the draw function of a custom class `C`
/// ([`ClassOptions::on_draw`](crate::ClassOptions::on_draw)): one of
/// `DRAW_MAIN_BEGIN`, `DRAW_MAIN`, `DRAW_MAIN_END`, `DRAW_POST_BEGIN`,
/// `DRAW_POST` and `DRAW_POST_END`, sent with a layer.
///
/// It gives the code, the layer and its clip area, the area of the object
/// and, for a class with state, the state. Like a [`QueryEvent`], it gives
/// no [`Lvgl`](crate::Lvgl) access and no view: the function runs in the
/// middle of rendering. `!Send`, and borrowed for the call only.
///
/// LVGL neither bubbles these codes (`event_is_bubbled`,
/// `lv_obj_event.c:419-438`) nor trickles them down (`event_is_trickled`,
/// `lv_obj_event.c:444-474`), so the object is always the target of the
/// event: an object of class `C` or of a subclass.
pub struct DrawEvent<'e, C> {
    event: &'e QueryEvent<'e>,
    layer: Layer<'e>,
    object: NonNull<sys::lv_obj_t>,
    _class: PhantomData<fn() -> C>,
}

impl<'e, C: CustomClass> DrawEvent<'e, C> {
    /// The code: `DRAW_MAIN_BEGIN`, `DRAW_MAIN`, `DRAW_MAIN_END`,
    /// `DRAW_POST_BEGIN`, `DRAW_POST` or `DRAW_POST_END`.
    pub fn code(&self) -> EventCode {
        self.event.code()
    }

    /// The layer that LVGL renders into, with the clip area of the object
    /// ([`Layer::clip_area`]): `lv_obj_redraw` limits it to the area of the
    /// object extended by its extra draw size (`lv_refr.c:118-129`).
    pub fn layer(&self) -> &Layer<'e> {
        &self.layer
    }

    /// The area of the object, in absolute coordinates
    /// (`lv_obj_get_coords`).
    pub fn coords(&self) -> sys::lv_area_t {
        let mut area = sys::lv_area_t {
            x1: 0,
            y1: 0,
            x2: 0,
            y2: 0,
        };
        // SAFETY: a live object, during the dispatch of its event. The call
        // copies `obj->coords` (`lv_obj_pos.c:528-534`) and frees nothing.
        unsafe { sys::lv_obj_get_coords(self.object.as_ptr(), &mut area) };
        area
    }
}

impl<'e, C> DrawEvent<'e, C>
where
    C: CustomClass + CustomBase<Chain = WithState<C>>,
{
    /// The state of the object, shared for the call. Change it through
    /// `Cell` and similar types, as with `state()` on a view.
    pub fn state(&self) -> &'e C::State {
        // SAFETY: an object of class `C` or of a subclass (the callback of
        // `C` runs only for those), whose state `create_with` wrote and the
        // destructor has not dropped (`run` checked that the object is not
        // being deleted). Only `state_mut` makes a `&mut` to it, which
        // borrows the access: no LVGL call runs while it lives.
        unsafe { crate::custom_class::state_at::<C>(self.object.as_ptr()) }
    }
}

/// Runs the draw function `f` of class `C` for the restricted event
/// `event`, if it is a draw code with a layer and its object may have a
/// view. Called by the class callback, inside `query::dispatch`.
pub(crate) fn run<C: CustomClass>(event: &QueryEvent<'_>, f: fn(&DrawEvent<'_, C>)) {
    // `layer()` gives a layer only for the six draw codes with a non-NULL
    // parameter: safe code may send some of them with NULL.
    let Some(layer) = event.layer() else {
        return;
    };
    // SAFETY: a live event during its dispatch. These codes neither bubble
    // nor trickle, so the current target is the target, an object of class
    // `C` or of a subclass (LVGL found the callback of `C` in its class
    // chain).
    let object = unsafe { sys::lv_event_get_current_target_obj(event.as_raw()) };
    let Some(object) = NonNull::new(object) else {
        return;
    };
    // The checks of a view: not while the object's constructors may still
    // run, and not while it or an ancestor is being deleted (the state is
    // dropped in the deletion). `getter_view` makes a view and the check
    // drops it at once. `dispatch` entered a callback level, so it never
    // empties the construction log. The raw pointer is kept: a pointer
    // made from the zero-sized view would cover no byte of the object.
    if getter_view(object.as_ptr()).is_none() {
        return;
    }
    f(&DrawEvent {
        event,
        layer,
        object,
        _class: PhantomData,
    });
}
