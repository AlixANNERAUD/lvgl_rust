//! Access to LVGL: the [`LvglAccess`] token, [`Lvgl`] and [`Session`].

use super::{ffi, registry::reg, sync::Ordering};
use crate::{Error, config::MAX_CALLBACK_DEPTH};
use core::{marker::PhantomData, ops::Deref, ops::DerefMut, ptr::NonNull};

/// Proof of exclusive access to LVGL.
///
/// # Safety
///
/// Implement it only on a type whose existence proves exclusive,
/// non-recursive access to LVGL (a guard of the mutex that serializes every
/// LVGL call, a newtype dedicated to it, never a guard type shared with
/// unrelated mutexes). The end of one value's lifetime must
/// synchronize-with the start of the next one, on any thread (Release/Acquire
/// or stronger, as mutexes provide): this orders the crate's state and LVGL's
/// own C globals between successive holders.
///
/// The tick source ([`Lvgl::set_tick_cb`]) and the function of a
/// [`ColorFilter`](crate::ColorFilter) must not create, lock or receive a
/// value. LVGL calls them without a callback level, also from its log, its
/// profiler, its draw threads and interrupt handlers. When raw code holds
/// LVGL with no session, [`Lvgl::enter`] therefore cannot refuse a session
/// started there. A lock that the caller of LVGL holds makes such a call wait,
/// or deadlock on the same thread. A recursive lock does not, so the rule
/// applies to it too.
///
/// No value may ever be borrowed for `'static` by [`init`] or
/// [`Lvgl::enter`] (a guard leaked with `Box::leak`, or kept in a `static`):
/// the session would then give a `&'static Lvgl`, which a thread-local could
/// hand to a restricted handler ([`QueryEvent`](crate::QueryEvent)) running
/// in the middle of layout or rendering, where shared calls may free what
/// LVGL holds. Keep the type private to the code that locks LVGL and drop
/// each value when its access ends, as mutex guards are used.
pub unsafe trait LvglAccess {}

/// Shared (`&Lvgl`) or exclusive (`&mut Lvgl`) access to LVGL. Zero-sized,
/// `!Send` and `!Sync`; obtained from a [`Session`].
///
/// Shared access allows every call that cannot free an object: views,
/// getters, most setters. Calls that may delete objects or move them
/// between parents need exclusive access, so no view can be held across
/// them; creating an object is one of them (it can focus another object,
/// whose handler may move objects).
pub struct Lvgl {
    _p: PhantomData<*mut ()>,
}

/// Access to LVGL for as long as the guard it was entered with is borrowed.
/// Dereferences to [`Lvgl`]. Zero-sized.
pub struct Session<'g> {
    lv: Lvgl,
    _guard: PhantomData<&'g mut ()>,
}

impl Session<'_> {
    fn new() -> Self {
        Self {
            lv: Lvgl { _p: PhantomData },
            _guard: PhantomData,
        }
    }
}

impl Deref for Session<'_> {
    type Target = Lvgl;
    fn deref(&self) -> &Lvgl {
        &self.lv
    }
}

impl DerefMut for Session<'_> {
    fn deref_mut(&mut self) -> &mut Lvgl {
        &mut self.lv
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        reg().hdr.entered.store(false, Ordering::SeqCst);
    }
}

/// Initializes LVGL (`lv_init`) and returns the first session.
///
/// Fails with [`Error::Reentrant`] if LVGL is already initialized or a
/// session is active, and with [`Error::NotInitialized`] after
/// [`Lvgl::deinit`]. `guard` is never borrowed for `'static` (see
/// [`LvglAccess`]).
#[inline]
pub fn init<'g, A: LvglAccess>(guard: &'g mut A) -> Result<Session<'g>, Error> {
    let _ = guard;
    init_raw().map(|()| Session::new())
}

fn init_raw() -> Result<(), Error> {
    let hdr = &reg().hdr;
    match hdr.init.load(Ordering::SeqCst) {
        0 => {}
        1 => return Err(Error::Reentrant),
        _ => return Err(Error::NotInitialized),
    }
    if hdr.entered.load(Ordering::SeqCst) || hdr.depth.get() != 0 {
        return Err(Error::Reentrant);
    }
    hdr.entered.store(true, Ordering::SeqCst);
    // SAFETY: first LVGL call, under the caller's exclusive access.
    unsafe {
        ffi::init();
        // After `lv_init`, which zeroes LVGL's globals.
        ffi::set_tick_cb(crate_tick_cb);
    }
    #[cfg(not(lvgl_rust_docs))]
    super::hook::keep();
    hdr.init.store(1, Ordering::SeqCst);
    Ok(())
}

/// LVGL's tick source until [`Lvgl::set_tick_cb`] replaces it.
unsafe extern "C" fn crate_tick_cb() -> u32 {
    reg().hdr.ticks.load(Ordering::Relaxed)
}

/// Advances LVGL's clock by `ms` milliseconds. Needs no token: call it from a
/// timer interrupt or a dedicated thread. On targets without atomic
/// read-modify-write (`thumbv6m`, `riscv32imc`), concurrent callers may lose
/// ticks, so call it from one context there.
pub fn tick_inc(ms: u32) {
    let ticks = &reg().hdr.ticks;
    #[cfg(target_has_atomic = "32")]
    ticks.fetch_add(ms, Ordering::Relaxed);
    #[cfg(not(target_has_atomic = "32"))]
    ticks.store(
        ticks.load(Ordering::Relaxed).wrapping_add(ms),
        Ordering::Relaxed,
    );
}

impl Lvgl {
    /// Starts a session. Fails with [`Error::NotInitialized`] before
    /// [`init`] or after [`Lvgl::deinit`], and with [`Error::Reentrant`] if a
    /// session is active or a callback is running (a recursive lock).
    ///
    /// Requests recorded since the previous session (dropped `Owned`
    /// handles, `delete_later`, ...) are carried out first. `guard` is never
    /// borrowed for `'static` (see [`LvglAccess`]).
    #[inline]
    pub fn enter<'g, A: LvglAccess>(guard: &'g mut A) -> Result<Session<'g>, Error> {
        let _ = guard;
        enter_raw()
    }

    /// Carries out the deferred requests, runs LVGL's timers
    /// (`lv_timer_handler`), then carries out the requests they made.
    /// Returns the time in milliseconds until the next timer.
    pub fn timer_handler(&mut self) -> u32 {
        // Dropped timers and objects go before the timers run.
        super::drain::drain();
        // SAFETY: exclusive access.
        let next = unsafe { ffi::timer_handler() };
        super::drain::drain();
        next
    }

    /// Makes `f` LVGL's tick source instead of [`tick_inc`].
    ///
    /// LVGL calls `f` from many places: its timers, animations and input
    /// devices, but also its log and profiler, which can run on another
    /// thread or in an interrupt handler. The crate enters no callback level
    /// around it (a level is a write to a counter that only the thread that
    /// holds access to LVGL may make). `f` must therefore only read a clock:
    /// it must not call LVGL or this crate, and it must not start a session.
    /// The safety contracts of [`LvglAccess`] and [`Lvgl::assume`] include
    /// this rule.
    pub fn set_tick_cb(&mut self, f: extern "C" fn() -> u32) {
        // SAFETY: exclusive access; a safe `extern "C"` function pointer is a
        // valid tick callback.
        unsafe { ffi::set_tick_cb(f) }
    }

    /// Deinitializes LVGL (`lv_deinit`), deleting every object. Terminal:
    /// [`init`] and [`Lvgl::enter`] fail afterwards.
    pub fn deinit(session: Session<'_>) -> Result<(), Error> {
        super::drain::drain();
        // Objects requested after this drain die in `lv_deinit` with the
        // rest; owners dropped later hold freed pointers, which the queues
        // must no longer touch.
        #[cfg(feature = "deferred-delete")]
        super::deferred_delete::begin_deinit();
        // Blocks retired by the deletions of `lv_deinit` are freed at once.
        #[cfg(feature = "heap")]
        super::deferred::begin_deinit();
        // SAFETY: exclusive access; no session can follow.
        unsafe { ffi::deinit() };
        reg().hdr.init.store(2, Ordering::SeqCst);
        drop(session);
        Ok(())
    }

    /// Exclusive access without a session, for interop with raw code.
    ///
    /// # Safety
    ///
    /// The caller must have exclusive access to LVGL for `'a` (as a session
    /// holder does) and must not create overlapping references. LVGL must
    /// not be running: never call it from a callback, the tick source and
    /// color filters included.
    pub unsafe fn assume<'a>() -> &'a mut Lvgl {
        // SAFETY: `Lvgl` is zero-sized: any aligned non-null pointer is valid.
        unsafe { &mut *NonNull::<Lvgl>::dangling().as_ptr() }
    }

    /// Enters a callback level, for raw C callbacks (registered through
    /// `sys`) that call safe code. Returns `None` at the depth limit
    /// (`LVGL_RUST_MAX_CALLBACK_DEPTH`).
    ///
    /// # Safety
    ///
    /// Call it only from a callback that LVGL runs inside a call made by the
    /// session holder (an event, timer or animation callback), and keep the
    /// guard within that callback. Never use the guard's shared access
    /// ([`DepthGuard::lv`]) in a restricted handler
    /// ([`QueryEvent`](crate::QueryEvent)) or a raw handler of a query or
    /// draw code: LVGL is in the middle of layout or rendering there, and
    /// shared access could free what it holds. (The crate's restricted
    /// trampolines enter a level only so that [`Lvgl::enter`] fails, and
    /// never hand its access out.)
    pub unsafe fn enter_callback() -> Option<DepthGuard> {
        let depth = &reg().hdr.depth;
        let current = depth.get();
        if current >= MAX_CALLBACK_DEPTH {
            crate::counters::count(crate::counters::Counter::Skipped);
            return None;
        }
        depth.set(current + 1);
        Some(DepthGuard { _p: PhantomData })
    }
}

/// A callback level for a crate callback that runs no user code and must
/// never be skipped (it clears a pointer LVGL keeps). It enters a level only
/// at depth 0, so the depth limit (at least 1) never applies: inside the
/// level, the core knows that LVGL runs and never empties the construction
/// log.
///
/// # Safety
///
/// As for [`Lvgl::enter_callback`].
#[cfg(all(lv_use_keyboard, lv_use_textarea, not(lvgl_rust_views_only)))]
pub(crate) unsafe fn enter_crate_callback() -> Option<DepthGuard> {
    let depth = &reg().hdr.depth;
    if depth.get() != 0 {
        return None;
    }
    depth.set(1);
    Some(DepthGuard { _p: PhantomData })
}

/// A callback level that is never skipped, for a crate callback that runs
/// application code without access to LVGL: the destructor of a custom class
/// state (`custom_class.rs`), the flush callback of a display
/// (`display.rs`), the release of drivers (`Display::try_delete` and
/// `Indev::delete` drop a display driver or an input reader), the drop of a
/// boxed timer closure in the drain (`drop_boxed_timer`), the read function
/// of an input device, the free observer, `lvgl_rust_host_assign_id`, the
/// wakers that the `DELETE` handlers of event queues wake, the drop of a
/// boxed handler closure during a deletion, and `DisplaySub::remove`.
/// Inside it, [`Lvgl::enter`] fails. The level is entered at any depth, so
/// that no drop and no flush is skipped (LVGL waits for the end of a flush).
/// At the largest depth the counter stays as it is (already non-zero), and
/// `None` leaves it there.
///
/// # Safety
///
/// Call it only on the thread that holds access to LVGL, and keep the guard
/// within the code that runs the application code. That is one of:
/// - a callback that LVGL runs (the session holder, or the raw code that
///   called LVGL: a destructor, or a flush made by `lv_refr_now` or
///   `lv_timer_handler` with no crate session);
/// - a function of the crate whose caller holds `&mut Lvgl` (the session or
///   `Lvgl::assume`), such as `Display::try_delete` and `Indev::delete`.
///
/// The function writes `depth` without the token: the caller must be the
/// only code that uses the registry header at that moment.
pub(crate) unsafe fn enter_unskippable() -> Option<DepthGuard> {
    let depth = &reg().hdr.depth;
    depth.set(depth.get().checked_add(1)?);
    Some(DepthGuard { _p: PhantomData })
}

/// Marks LVGL as entered, then carries out the deferred requests. The
/// session exists before the drain runs: the drain can run application code
/// that panics (the drop of a boxed timer closure, a posted function), and
/// the unwinding drops the session, which clears `entered`. Without it,
/// every later `Lvgl::enter` and `init` would return [`Error::Reentrant`].
fn enter_raw<'g>() -> Result<Session<'g>, Error> {
    let hdr = &reg().hdr;
    if hdr.init.load(Ordering::SeqCst) != 1 {
        return Err(Error::NotInitialized);
    }
    if hdr.entered.load(Ordering::SeqCst) || hdr.depth.get() != 0 {
        return Err(Error::Reentrant);
    }
    hdr.entered.store(true, Ordering::SeqCst);
    let session = Session::new();
    super::drain::drain();
    Ok(session)
}

/// One callback level (see [`Lvgl::enter_callback`]). Zero-sized, `!Send`;
/// dropping it leaves the level.
pub struct DepthGuard {
    _p: PhantomData<*mut ()>,
}

impl DepthGuard {
    /// Shared access, as an event callback gets.
    pub fn lv(&self) -> &Lvgl {
        // SAFETY: `Lvgl` is zero-sized; callbacks only get shared access.
        unsafe { &*NonNull::<Lvgl>::dangling().as_ptr() }
    }
}

impl Drop for DepthGuard {
    fn drop(&mut self) {
        let depth = &reg().hdr.depth;
        depth.set(depth.get() - 1);
    }
}
