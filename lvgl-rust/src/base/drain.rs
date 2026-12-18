//! Deferred requests: host deletions (`deferred-delete`), dropped `Owned`
//! handles and input scopes, `delete_later`, `clean_later` and
//! `load_screen_later`, carried out at depth 0 by
//! [`Lvgl::enter`](crate::Lvgl::enter) and around
//! [`Lvgl::timer_handler`](crate::Lvgl::timer_handler).

#[cfg(lvgl_rust_views_only)]
pub(crate) fn drain() {
    super::construction::settle();
    #[cfg(feature = "deferred-delete")]
    super::deferred_delete::drain();
    super::post::run_posted();
    #[cfg(feature = "heap")]
    super::deferred::free_deferred();
}

#[cfg(not(lvgl_rust_views_only))]
pub(crate) use slots::*;

#[cfg(not(lvgl_rust_views_only))]
mod slots {
    use crate::Error;
    use crate::base::{
        ffi,
        registry::{meta::*, reg},
        structural,
        sync::{Ordering, fence},
    };
    use crate::counters::{Counter, count};

    /// Carries out pending requests. Token held, depth 0.
    pub(crate) fn drain() {
        // Depth 0: every construction has finished.
        crate::base::construction::settle();
        // Host deletions first: their objects may hold tracked descendants,
        // whose slots the free hook then updates before the scan below.
        #[cfg(feature = "deferred-delete")]
        crate::base::deferred_delete::drain();
        let reg = reg();
        if reg.hdr.any_req.load(Ordering::Relaxed) {
            reg.hdr.any_req.store(false, Ordering::Relaxed);
            // Paired with the fence of `Registry::request_drop`: a drop whose
            // `any_req` store precedes the clear above has its `req` visible
            // to the scan below; a later one leaves `any_req` set.
            fence(Ordering::SeqCst);
            for index in 0..reg.high_water_mark() {
                // `Busy` sets `any_req` again: the next drain retries. A
                // permanent refusal reaches no caller: counted.
                if matches!(act(index), Err(error) if error != Error::Busy) {
                    count(Counter::Refused);
                }
            }
        }
        apply_pending_load();
        crate::base::post::run_posted();
        // Last: the deletions above may have retired blocks.
        #[cfg(feature = "heap")]
        crate::base::deferred::free_deferred();
    }

    /// Carries out the requests of one slot. Returns `Err(Busy)` when the
    /// structural checks asked for a retry (the request stays pending and
    /// `any_req` is set again), and their error when they refused for good
    /// (the request is dropped, the object stays alive and an `Owned`'s
    /// slot is released). Requests for dead objects succeed.
    pub(crate) fn act(index: usize) -> Result<(), Error> {
        let reg = reg();
        let slot = reg.slot(index);
        if slot.is_timer() || slot.is_group() {
            act_resource(index);
            return Ok(());
        }
        if slot.is_scope() {
            act_scope(index);
            return Ok(());
        }
        let dropped = slot.has(OWNED) && slot.req.load(Ordering::Relaxed) != 0;
        let delete = dropped || slot.has(P_DELETE);
        if !delete && !slot.has(P_CLEAN) {
            return Ok(());
        }
        let live = slot.state() == LIVE;
        let o = slot.ptr().cast::<ffi::lv_obj_t>();

        // A permanent refusal drops the request; `Busy` keeps it.
        let check = if !live {
            Ok(())
        } else if delete {
            structural::check_delete(o)
        } else {
            structural::check_clean(o)
        };
        if check == Err(Error::Busy) {
            reg.hdr.any_req.store(true, Ordering::Relaxed);
            return check;
        }
        let allowed = live && check.is_ok();
        if allowed {
            count(Counter::Drained);
        }

        if dropped {
            // (a) The `Owned` is gone. With OWNED still set, the hook only
            // marks the slot DEAD, so it is freed here exactly once.
            if allowed {
                // SAFETY: token held, depth 0, checks passed.
                unsafe { ffi::obj_delete(o) };
            }
            slot.clear(OWNED | P_DELETE | P_CLEAN | TEMP);
            // Clears the id of an object left alive by a refusal.
            reg.release(index);
        } else if slot.has(P_DELETE) {
            // Read before the delete: in case (c) the hook frees the slot, and
            // a callback run by the deletion may reuse it.
            let owned = slot.has(OWNED);
            if allowed {
                // (b) owned: the hook leaves the slot DEAD and OWNED until the
                // `Owned` is dropped. (c) not owned: the hook frees it.
                // SAFETY: as above.
                unsafe { ffi::obj_delete(o) };
            }
            if owned || !allowed {
                slot.clear(P_DELETE | P_CLEAN);
                release_temp(index);
            }
        } else {
            if allowed {
                // SAFETY: as above.
                unsafe { ffi::obj_clean(o) };
            }
            slot.clear(P_CLEAN);
            release_temp(index);
        }
        check
    }

    /// Deletes a timer or a group whose `Owned` was dropped or that asked
    /// to be deleted (`TimerCtx::delete_later`).
    ///
    /// The slot is settled before any application code runs: the closure
    /// of a boxed timer is dropped last. Its `Drop` can panic, and safe code
    /// can catch the panic around `Lvgl::timer_handler` or `Lvgl::enter`. A
    /// slot that still pointed to the deleted timer would make the next
    /// drain delete it again.
    fn act_resource(index: usize) {
        let reg = reg();
        let slot = reg.slot(index);
        let dropped = slot.has(OWNED) && slot.req.load(Ordering::Relaxed) != 0;
        if !dropped && !slot.has(P_DELETE) {
            return;
        }
        #[cfg(feature = "heap")]
        let mut boxed = None;
        if slot.state() == LIVE {
            count(Counter::Drained);
            // SAFETY: token held, depth 0; a LIVE slot points to a timer or
            // a group the crate created and nothing else deletes.
            unsafe {
                if slot.is_timer() {
                    #[cfg(feature = "heap")]
                    if slot.has(TIMER_BOXED) {
                        boxed = Some(ffi::timer_user_data(slot.ptr().cast()));
                    }
                    ffi::timer_delete(slot.ptr().cast());
                } else {
                    ffi::group_delete(slot.ptr().cast());
                }
            }
        }
        if dropped {
            reg.free(index);
        } else {
            reg.resource_deleted(index);
        }
        // The closure goes after its timer and after the slot.
        #[cfg(feature = "heap")]
        if let Some(block) = boxed {
            // SAFETY: the box of a timer that was just deleted: nothing
            // else uses it. Token held, depth 0.
            unsafe { drop_boxed_timer(block) };
        }
    }

    /// Drops the closure of a deleted boxed timer and frees its block, at a
    /// callback level: the closure is application code, and raw code can
    /// hold LVGL at depth 0 (`Lvgl::assume`), where `Lvgl::enter` would
    /// otherwise start a session inside the drain. The level is never
    /// skipped, since the box must be freed.
    ///
    /// If the drop panics, the drain stops here. The requests that it had
    /// not reached yet stay recorded, so `any_req` is set again during the
    /// unwind.
    ///
    /// # Safety
    ///
    /// `block` is the box of a boxed timer that was deleted, and nothing else
    /// uses it. Token held, depth 0.
    #[cfg(feature = "heap")]
    unsafe fn drop_boxed_timer(block: *mut core::ffi::c_void) {
        /// Marks that the next drain must scan the slots again. The closure
        /// can panic, and the unwinding stops either the drain before it
        /// scanned every slot or `act` (`Owned::delete`) before it released
        /// the slot.
        struct Rescan;

        impl Drop for Rescan {
            fn drop(&mut self) {
                reg().hdr.any_req.store(true, Ordering::Relaxed);
            }
        }

        let rescan = Rescan;
        // SAFETY: the thread holds access to LVGL (the drain).
        let _level = unsafe { crate::base::enter_unskippable() };
        let header = block.cast::<crate::timer::BoxedTimer>();
        // SAFETY: caller contract: the box is still allocated and holds the
        // closure; `free` drops it once and frees the block.
        unsafe { ((*header).free)(block) };
        core::mem::forget(rescan);
    }

    /// Gives back the input of a dropped input scope, then frees its slot.
    /// The request is the same `req` store as an `Owned` drop
    /// (`Registry::request_drop`), so the fence pairing above covers it.
    /// The call goes through the cell's pointer: firmware without scopes
    /// does not link `input_scope::finish`.
    fn act_scope(index: usize) {
        let slot = reg().slot(index);
        if slot.req.load(Ordering::Relaxed) == 0 {
            return;
        }
        // SAFETY: a scope slot points to the cell its scope claimed, which
        // stays claimed until `finish`; `start` wrote the pointer before
        // the mint. Token held at depth 0: exclusive access.
        unsafe {
            let header = slot.ptr().cast::<crate::input_scope::Header>();
            match (*header).finish.get() {
                Some(finish) => finish(crate::Lvgl::assume(), index),
                None => reg().free(index),
            }
        }
    }

    /// Releases a TEMP slot once its request completed.
    fn release_temp(index: usize) {
        let reg = reg();
        let slot = reg.slot(index);
        if slot.has(TEMP) && !slot.has(P_DELETE | P_CLEAN) {
            reg.release(index);
        }
    }

    /// Applies the pending `load_screen_later`, if its screen is still alive.
    fn apply_pending_load() {
        let hdr = &reg().hdr;
        let Some(index) = (hdr.load.get() as usize).checked_sub(1) else {
            return;
        };
        hdr.load.set(0);
        let slot = reg().slot(index);
        // Skip a screen that is dead or about to be deleted.
        if slot.state() != LIVE || slot.has(P_DELETE) || slot.req.load(Ordering::Relaxed) != 0 {
            return;
        }
        let screen = slot.ptr().cast();
        // A refused load is discarded, like a load of a dead screen.
        match structural::load_screen(screen, hdr.load_anim.get()) {
            Ok(()) => count(Counter::Drained),
            Err(_) => count(Counter::Refused),
        }
        release_temp(index);
    }
}
