//! Display events: handlers on the event list of a [`Display`], with shared
//! access to LVGL.
//!
//! LVGL sends a few events to displays instead of objects: the screen load
//! codes and `DELETE`. [`display_handler_allowed`] lists the codes that
//! handlers with shared access may receive; the trampolines here run the
//! user's function only for them.

use crate::{
    Display, Error, HandlerResult, Lvgl, Obj, UserData,
    base::gen_support::getter_view,
    enums::EventCode,
    event::{decode, display_handler_allowed, encode},
    sys,
};
use core::{ffi::c_void, marker::PhantomData, mem, ptr, ptr::NonNull};

/// An event code that a display handler may receive, or [`ALL`] for every
/// such code.
///
/// There is no constructor from [`EventCode`]: every constant is checked
/// against [`display_handler_allowed`] when the crate is built, so an access
/// audit that removes a code from that set breaks the build instead of
/// handing a handler a code that is not safe.
///
/// ```compile_fail
/// let _ = lvgl_rust::DisplayEventCode(10);
/// ```
///
/// [`ALL`]: DisplayEventCode::ALL
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[repr(transparent)]
pub struct DisplayEventCode(u32);

impl DisplayEventCode {
    /// A screen starts to be unloaded. The parameter is the old screen.
    pub const SCREEN_UNLOAD_START: Self = Self::allowed(EventCode::SCREEN_UNLOAD_START);
    /// A screen starts to be loaded. The parameter is the new screen.
    pub const SCREEN_LOAD_START: Self = Self::allowed(EventCode::SCREEN_LOAD_START);
    /// A screen is loaded. The parameter is the new screen.
    pub const SCREEN_LOADED: Self = Self::allowed(EventCode::SCREEN_LOADED);
    /// A screen is unloaded. The parameter is the old screen.
    pub const SCREEN_UNLOADED: Self = Self::allowed(EventCode::SCREEN_UNLOADED);
    /// The display is being deleted. LVGL removes every handler of the
    /// display afterwards.
    pub const DELETE: Self = Self::allowed(EventCode::DELETE);
    /// Every code of this type. Never the code of an event.
    pub const ALL: Self = Self(EventCode::ALL.bits());

    const fn allowed(code: EventCode) -> Self {
        assert!(
            display_handler_allowed(code),
            "the access audit no longer allows this code in display handlers"
        );
        Self(code.bits())
    }

    /// Whether `self` is one of the four screen load codes.
    fn is_screen_load(self) -> bool {
        self == Self::SCREEN_UNLOAD_START
            || self == Self::SCREEN_LOAD_START
            || self == Self::SCREEN_LOADED
            || self == Self::SCREEN_UNLOADED
    }
}

// Evaluated even when no code is used: an associated constant is checked
// only where it is used.
const _: () = {
    let _ = DisplayEventCode::SCREEN_UNLOAD_START;
    let _ = DisplayEventCode::SCREEN_LOAD_START;
    let _ = DisplayEventCode::SCREEN_LOADED;
    let _ = DisplayEventCode::SCREEN_UNLOADED;
    let _ = DisplayEventCode::DELETE;
};

/// A display event being delivered to a handler. Borrows shared access to
/// LVGL for the handler's duration.
///
/// It offers no way to stop the event: at `DELETE`, a handler that stopped
/// the remaining handlers would hide the event from the handlers added after
/// it, which release their own state there (a boxed closure is dropped by
/// its `DELETE`). At `DELETE` it also gives no access to what a driver
/// owns: drivers that raw code set up free their data in their own
/// `DELETE` handler, which runs before the handlers added later (see
/// [`Display::on`]).
pub struct DisplayEvent<'cb> {
    e: NonNull<sys::lv_event_t>,
    _p: PhantomData<(&'cb Lvgl, *mut ())>,
}

impl<'cb> DisplayEvent<'cb> {
    /// Shared access, for the handler's duration.
    pub fn lv(&self) -> &'cb Lvgl {
        // SAFETY: `Lvgl` is zero-sized; handlers get shared access only.
        unsafe { &*NonNull::<Lvgl>::dangling().as_ptr() }
    }

    /// The code (`lv_event_get_code`). Never [`DisplayEventCode::ALL`].
    pub fn code(&self) -> DisplayEventCode {
        // SAFETY: a live event, during its dispatch.
        DisplayEventCode(unsafe { sys::lv_event_get_code(self.e.as_ptr()) } as u32)
    }

    /// The screen of a screen load event: the old screen for
    /// `SCREEN_UNLOAD_START` and `SCREEN_UNLOADED`, the new one for
    /// `SCREEN_LOAD_START` and `SCREEN_LOADED`. `None` for `DELETE`.
    ///
    /// Also `None` unless LVGL lists the object among the top-level objects
    /// of the display that sent the event (its screens and layers,
    /// `disp->screens`) and neither it nor an ancestor is being deleted. The
    /// check compares addresses and reads nothing from the parameter first:
    /// raw code can send these codes with any parameter, and an earlier
    /// handler may have deleted the screen.
    pub fn screen(&self) -> Option<&'cb Obj> {
        if !self.code().is_screen_load() {
            return None;
        }
        // SAFETY: a live event. For display events the target is the
        // display (`lv_display_send_event`).
        let (display, param) = unsafe {
            (
                sys::lv_event_get_target(self.e.as_ptr()).cast::<sys::lv_display_t>(),
                sys::lv_event_get_param(self.e.as_ptr()).cast::<sys::lv_obj_t>(),
            )
        };
        // SAFETY: only compares the addresses.
        if !unsafe { sys::lvgl_sys_display_has_screen(display, param) } {
            return None;
        }
        getter_view(param)
    }
}

/// Runs `body` for the event `e` if its code is allowed and the callback
/// depth limit is not reached. LVGL runs these handlers inside the call that
/// sent the event, also inside `Lvgl::deinit` (`lv_deinit` deletes the
/// displays): the depth guard needs no initialized session.
fn dispatch(e: *mut sys::lv_event_t, body: &mut dyn FnMut(&DisplayEvent<'_>)) {
    let Some(e) = NonNull::new(e) else { return };
    let event = DisplayEvent { e, _p: PhantomData };
    if !display_handler_allowed(EventCode(event.code().0)) {
        return;
    }
    // SAFETY: LVGL runs handlers only inside calls made by the session
    // holder; the guard stays within this callback.
    let Some(_depth) = (unsafe { Lvgl::enter_callback() }) else {
        return;
    };
    body(&event);
}

unsafe extern "C" fn zst_trampoline<F, R>(e: *mut sys::lv_event_t)
where
    F: Fn(&DisplayEvent<'_>) -> R + Send + 'static,
    R: HandlerResult,
{
    // SAFETY: `F` is zero-sized (checked by `on`): a dangling pointer is a
    // valid reference to it, and no `F` value is ever created or dropped.
    let f = unsafe { NonNull::<F>::dangling().as_ref() };
    dispatch(e, &mut |event| {
        let _ = f(event);
    });
}

unsafe extern "C" fn data_trampoline<D, F, R>(e: *mut sys::lv_event_t)
where
    D: UserData,
    F: Fn(&DisplayEvent<'_>, D) -> R + Send + 'static,
    R: HandlerResult,
{
    // SAFETY: as above.
    let f = unsafe { NonNull::<F>::dangling().as_ref() };
    // SAFETY: stored by `on_with` with `encode::<D>`.
    let d = unsafe { decode::<D>(sys::lv_event_get_user_data(e)) };
    dispatch(e, &mut |event| {
        let _ = f(event, d);
    });
}

/// A handler on a display, from [`Display::on`] and its variants. Dropping
/// it keeps the handler.
///
/// LVGL removes every handler of a display after `DELETE`, and a boxed
/// closure is dropped at that moment: a subscription of a deleted display
/// needs no call.
#[must_use = "dropping it keeps the handler; call `remove` to remove it"]
pub struct DisplaySub {
    /// The identifier of the display ([`Display::subscription_id`]).
    id: u32,
    dsc: *const sys::lv_event_dsc_t,
    cb: unsafe extern "C" fn(*mut sys::lv_event_t),
    /// Drops the closure of a boxed handler and frees its block.
    #[cfg(feature = "heap")]
    retire: Option<unsafe fn(*mut c_void)>,
}

// SAFETY: the descriptor pointer is only compared, never dereferenced.
unsafe impl Send for DisplaySub {}

impl DisplaySub {
    /// Removes the handler, and drops its closure if it is a boxed one.
    /// Exclusive access: the display's handler list shrinks.
    ///
    /// `display` must be the display the handler was added to. Fails with
    /// [`Error::Dead`] if that display was deleted (LVGL removed the
    /// handler then), also when another display now uses its cell or its
    /// address, and when `display` is any other display: each display has an
    /// identifier that no later display takes.
    pub fn remove(self, lv: &mut Lvgl, display: &Display) -> Result<(), Error> {
        let _ = lv;
        if self.id == 0 || display.current_subscription_id() != self.id {
            return Err(Error::Dead);
        }
        let d = display.as_ptr();
        // SAFETY: a live display under exclusive access; the stored
        // descriptor is compared with the display's own, never
        // dereferenced.
        unsafe {
            let count = sys::lv_display_get_event_count(d);
            for i in 0..count {
                let dsc = sys::lv_display_get_event_dsc(d, i);
                // The callback LVGL returns is the pointer value `self.cb`
                // was registered with: an exact round trip.
                let same_cb =
                    sys::lv_event_dsc_get_cb(dsc).is_some_and(|cb| ptr::fn_addr_eq(cb, self.cb));
                if !(ptr::eq(dsc, self.dsc) && same_cb) {
                    continue;
                }
                #[cfg(feature = "heap")]
                let block = sys::lv_event_dsc_get_user_data(dsc);
                sys::lv_display_remove_event(d, i);
                // Nothing runs the handler any more, and no handler runs
                // now (exclusive access): the closure goes at once.
                // The drop is application code inside a callback level, so
                // that `Lvgl::enter` fails there, also when `lv` comes from
                // `Lvgl::assume`.
                #[cfg(feature = "heap")]
                if let Some(retire) = self.retire {
                    let _level = crate::base::enter_unskippable();
                    retire(block);
                }
                return Ok(());
            }
        }
        Err(Error::Dead)
    }
}

impl Display {
    fn add_handler(
        &self,
        lv: &mut Lvgl,
        code: DisplayEventCode,
        cb: unsafe extern "C" fn(*mut sys::lv_event_t),
        user_data: *mut c_void,
    ) -> Result<DisplaySub, Error> {
        let id = self.subscription_id(lv);
        // SAFETY: exclusive access, so LVGL is not sending to this display
        // (the list may be reallocated); a live display. The trampoline and
        // its data stay valid while the handler exists.
        let dsc = unsafe {
            sys::lv_display_add_event_cb(
                self.as_ptr(),
                Some(cb),
                code.0 as sys::lv_event_code_t,
                user_data,
            )
        };
        if dsc.is_null() {
            return Err(Error::OutOfMemory);
        }
        Ok(DisplaySub {
            id,
            dsc,
            cb,
            #[cfg(feature = "heap")]
            retire: None,
        })
    }

    /// Calls the zero-sized closure `f` (no captures, or zero-sized ones)
    /// for every `code` event of this display. Captured values are never
    /// dropped.
    ///
    /// Only displays made by [`Display::create`] and `Display::create_boxed`
    /// can be observed: displays that raw code created have no
    /// [`Display`].
    ///
    /// # Which events a handler sees
    ///
    /// - LVGL 9.6 sends the screen load codes to the display only for a
    ///   load without animation (`lv_display.c:1641-1670`). A load with an
    ///   animation sends them to the screens only (`lv_display.c:1036`,
    ///   `1699`, `1726-1730`): the display handlers do not see it.
    /// - The handler is added after the handlers that a driver registered.
    ///   Some drivers free their data in their own `DELETE` handler (SDL,
    ///   the Linux framebuffer, DRM, X11), which runs first: the closure
    ///   must not read the data of such a driver that raw code set up. The
    ///   driver and the draw buffers of a display made by
    ///   [`Display::create`] are still valid at `DELETE`, since
    ///   [`Display::try_delete`] releases them after LVGL deleted the
    ///   display and [`Lvgl::deinit`](crate::Lvgl::deinit) never releases
    ///   them, but [`DisplayEvent`] gives no access to them.
    /// - LVGL sends `DELETE` to the display from `lv_display_delete`, also
    ///   inside [`Lvgl::deinit`](crate::Lvgl::deinit), and removes every
    ///   handler afterwards.
    ///
    /// Takes exclusive access, so no handler is added while LVGL sends to
    /// this display.
    pub fn on<F, R>(&self, lv: &mut Lvgl, code: DisplayEventCode, f: F) -> Result<DisplaySub, Error>
    where
        F: Fn(&DisplayEvent<'_>) -> R + Send + 'static,
        R: HandlerResult,
    {
        const { assert!(mem::size_of::<F>() == 0, "use on_with for state") };
        mem::forget(f);
        self.add_handler(lv, code, zst_trampoline::<F, R>, ptr::null_mut())
    }

    /// Calls the zero-sized closure `f` with `data` (a [`UserData`] value,
    /// stored in the handler: no allocation) for every `code` event. See
    /// [`on`](Display::on) for the events a handler sees.
    pub fn on_with<D, F, R>(
        &self,
        lv: &mut Lvgl,
        code: DisplayEventCode,
        data: D,
        f: F,
    ) -> Result<DisplaySub, Error>
    where
        D: UserData,
        F: Fn(&DisplayEvent<'_>, D) -> R + Send + 'static,
        R: HandlerResult,
    {
        const {
            assert!(
                mem::size_of::<F>() == 0,
                "pass state as data: the closure must have no captures"
            )
        };
        mem::forget(f);
        self.add_handler(lv, code, data_trampoline::<D, F, R>, encode(data))
    }
}

#[cfg(feature = "heap")]
use crate::event::BoxedHandler;

/// Drops the closure of a block of [`Display::on_boxed`] and frees it.
///
/// # Safety
///
/// `block` is the block of a handler of closure type `F` that is registered
/// no more and cannot run: not queued, not freed.
#[cfg(feature = "heap")]
unsafe fn retire_boxed<F>(block: *mut c_void) {
    // SAFETY: caller contract.
    unsafe { crate::heap::LvBox::<BoxedHandler, F>::free(block) }
}

/// As `boxed_trampoline` of the object handlers (`event.rs`): the closure
/// is dropped once, by the outermost frame that sees `DELETE` (the display
/// is deleted once), and the block is freed at the next drain, since LVGL
/// still reads the handler's descriptor until the send ends. Inside
/// `Lvgl::deinit` the block is not freed: see `defer_free_display_block`.
#[cfg(feature = "heap")]
unsafe extern "C" fn boxed_trampoline<F, R>(e: *mut sys::lv_event_t)
where
    F: Fn(&DisplayEvent<'_>) -> R + Send + 'static,
    R: HandlerResult,
{
    use crate::heap::LvBox;
    // SAFETY: the user data of this descriptor is its box (`on_boxed`); it
    // is reached through raw pointers only, never a reference held while
    // user code runs. After `DELETE` the descriptor stays in the display's
    // list until `lv_event_remove_all` (`lv_display.c:205-207`), and other
    // handlers of that `DELETE` may send more events to the display: the
    // block is not freed before then (a drain, or never inside `deinit`),
    // and `doomed` makes the later calls return.
    unsafe {
        let block = sys::lv_event_get_user_data(e);
        let header = LvBox::<BoxedHandler, F>::header(block);
        if (*header).doomed {
            return;
        }
        let code = sys::lv_event_get_code(e) as u32;
        let wanted = (*header).code as u32;
        if wanted == EventCode::ALL.bits() || wanted == code {
            (*header).busy += 1;
            let f = LvBox::<BoxedHandler, F>::value(block);
            dispatch(e, &mut |event| {
                let _ = (*f)(event);
            });
            (*header).busy -= 1;
        }
        if code == EventCode::DELETE.bits() {
            (*header).doomed = true;
        }
        if (*header).doomed && (*header).busy == 0 {
            // As in `event.rs`: application code inside a callback level.
            let _level = crate::base::enter_unskippable();
            ptr::drop_in_place(LvBox::<BoxedHandler, F>::value(block));
            crate::base::deferred::defer_free_display_block(block);
        }
    }
}

#[cfg(feature = "heap")]
impl Display {
    /// Calls the closure `f` for every `code` event of this display. `f` and
    /// what it captures live on LVGL's heap (header of 8 bytes on 32-bit
    /// targets) until the handler is removed ([`DisplaySub::remove`]) or the
    /// display is deleted: `f` is dropped then, and the block freed at the
    /// next drain (it stays allocated inside
    /// [`Lvgl::deinit`](crate::Lvgl::deinit), which is terminal). See
    /// [`on`](Display::on) for the events a handler sees.
    pub fn on_boxed<F, R>(
        &self,
        lv: &mut Lvgl,
        code: DisplayEventCode,
        f: F,
    ) -> Result<DisplaySub, Error>
    where
        F: Fn(&DisplayEvent<'_>) -> R + Send + 'static,
        R: HandlerResult,
    {
        use crate::heap::LvBox;
        let header = BoxedHandler {
            link: ptr::null_mut(),
            code: code.0 as u16,
            busy: 0,
            doomed: false,
        };
        let block = LvBox::new(header, f)
            .map_err(|_| Error::OutOfMemory)?
            .into_raw();
        // Every code reaches the trampoline, `DELETE` included, which frees
        // the box.
        match self.add_handler(lv, DisplayEventCode::ALL, boxed_trampoline::<F, R>, block) {
            Ok(sub) => Ok(DisplaySub {
                retire: Some(retire_boxed::<F>),
                ..sub
            }),
            Err(error) => {
                // SAFETY: not registered: nothing else has the block.
                unsafe { LvBox::<BoxedHandler, F>::free(block) };
                Err(error)
            }
        }
    }
}
