//! Input scopes: keypads and encoders lent to a group (a modal component's,
//! for instance), each given back its previous group when the scope ends.

use crate::{
    Error, Group, Handle, IndevKind, IndevView, Lvgl, Owned,
    base::{
        registry::{Kind, index, reg},
        sync::Ordering,
    },
    counters::{Counter, count},
    layout::trailing,
    sys,
};
use core::{cell::Cell, ffi::c_void, mem, num::NonZeroU32, ptr};

/// One device a scope moved: 8 bytes on 32-bit targets, 16 on 64-bit ones.
#[derive(Clone, Copy)]
struct Entry {
    /// Compared with the addresses of the listed devices, never
    /// dereferenced: the device may be gone at restoration.
    device: *mut sys::lv_indev_t,
    /// `None` for no group, or for a group whose deletion was pending.
    previous: Option<Handle<Group>>,
}

impl Entry {
    const EMPTY: Self = Self {
        device: ptr::null_mut(),
        previous: None,
    };
}

/// What the drain reads without knowing `N`: the entries follow it
/// (`layout::trailing`). 20 bytes on 32-bit targets.
#[repr(C)]
pub(crate) struct Header {
    claimed: Cell<bool>,
    len: Cell<u8>,
    /// Above that of every scope live at the start: orders ended scopes.
    sequence: Cell<u32>,
    group: Cell<Option<Handle<Group>>>,
    owned: Cell<Option<Owned<Group>>>,
    /// [`finish`], written by `start`: the drain calls it through this
    /// pointer, so firmware that never starts a scope does not link it.
    pub(crate) finish: Cell<Option<Finish>>,
}

type Finish = unsafe fn(&mut Lvgl, usize);

/// The record of an [`InputScope`]: an application `static`, claimed by
/// [`InputScope::start`] until the scope gives the input back. `N` is the
/// largest number of devices the scope moves (at most 255). The size is
/// 20 + 8·N bytes on 32-bit targets (36 bytes for `N = 2`), 24 + 16·N on
/// 64-bit ones.
///
/// The cell is `'static` because the drain reads it after the scope is
/// dropped, on any thread, without a session.
#[repr(C)]
pub struct InputScopeCell<const N: usize> {
    header: Header,
    entries: [Cell<Entry>; N],
}

// SAFETY: the cell is read and written only under the token: by `start`
// (shared access), `end` (exclusive access) and the drain.
unsafe impl<const N: usize> Sync for InputScopeCell<N> {}

impl<const N: usize> InputScopeCell<N> {
    /// An unclaimed cell.
    pub const fn new() -> Self {
        const { assert!(N <= u8::MAX as usize, "a scope moves at most 255 devices") };
        Self {
            header: Header {
                claimed: Cell::new(false),
                len: Cell::new(0),
                sequence: Cell::new(0),
                group: Cell::new(None),
                owned: Cell::new(None),
                finish: Cell::new(None),
            },
            entries: [const { Cell::new(Entry::EMPTY) }; N],
        }
    }
}

impl<const N: usize> Default for InputScopeCell<N> {
    fn default() -> Self {
        Self::new()
    }
}

/// Keypads and encoders lent to a group until the scope ends. 4 bytes.
///
/// [`InputScope::start`] moves the selected devices to the group and
/// records the previous group of each in an [`InputScopeCell`]. The scope
/// ends with [`InputScope::end`] (at once) or when it is dropped: dropping
/// needs no session, and the next drain ([`Lvgl::enter`] or after
/// [`Lvgl::timer_handler`]) gives the input back, as [`Owned`] deletes. With
/// [`InputScope::start_owned`], the scope deletes its group after that.
///
/// When the scope ends, a device gets its previous group back only if:
///
/// - it is still in LVGL's list of devices (a device deleted during the
///   scope is skipped);
/// - it is still a keypad or an encoder;
/// - its group is still the scope's group, or it has no group because the
///   scope's group was deleted. A device that other code moved to another
///   group keeps it.
///
/// A previous group deleted during the scope gives no group.
///
/// Scopes over the same devices (a modal over a modal) give the input back
/// exactly when they end in the reverse order of their start. Scopes
/// dropped before the same drain end in that order, whatever the order of
/// the drops; so do the scopes dropped and not yet drained that started
/// after a scope given to [`InputScope::end`]. Another order is safe, but
/// the devices then end in the outer scope's group, or in no group if that
/// group was deleted.
#[must_use = "dropping the scope gives the input back at the next drain"]
pub struct InputScope {
    raw: NonZeroU32,
}

impl core::fmt::Debug for InputScope {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("InputScope").field(&self.raw).finish()
    }
}

#[cfg(feature = "defmt")]
impl defmt::Format for InputScope {
    fn format(&self, f: defmt::Formatter<'_>) {
        defmt::write!(f, "InputScope({=u32})", self.raw.get())
    }
}

impl InputScope {
    /// Moves the keypads and encoders that `select` accepts to `group`,
    /// and records their previous groups in `cell`. `select` sees every
    /// keypad and encoder LVGL knows, the crate's and those raw code
    /// created (`|_| true` takes them all; [`IndevView::is`] picks a
    /// crate device). Other kinds take no group (`lv_indev_set_group`
    /// ignores them) and are never offered.
    ///
    /// Shared access: `lv_indev_set_group` only stores the group, so a
    /// handler can start a scope.
    ///
    /// Fails, with no device moved, with [`Error::AlreadyOwned`] if the
    /// cell is in use, [`Error::Dead`] if the group was deleted,
    /// [`Error::TooSmall`] if more than `N` devices are selected,
    /// [`Error::Untracked`] if a selected device is in a group raw code
    /// created (raw code can delete it without the crate knowing, so the
    /// scope cannot give it back safely), and [`Error::RegistryFull`]
    /// (or [`Error::OutOfMemory`] with `growable-registry`) if no registry
    /// slot is left for the scope. If `select` panics, the cell stays
    /// claimed: later starts on it return [`Error::AlreadyOwned`].
    pub fn start<const N: usize>(
        lv: &Lvgl,
        cell: &'static InputScopeCell<N>,
        group: Handle<Group>,
        select: impl FnMut(IndevView<'_>) -> bool,
    ) -> Result<InputScope, Error> {
        Self::start_with(lv, cell, group, None, select)
    }

    /// [`InputScope::start`], with a group the scope then owns: once the
    /// devices have their previous groups back, the group is deleted. On
    /// an error, the group is deleted at the next drain.
    pub fn start_owned<const N: usize>(
        lv: &Lvgl,
        cell: &'static InputScopeCell<N>,
        group: Owned<Group>,
        select: impl FnMut(IndevView<'_>) -> bool,
    ) -> Result<InputScope, Error> {
        Self::start_with(lv, cell, group.handle(), Some(group), select)
    }

    fn start_with<const N: usize>(
        lv: &Lvgl,
        cell: &'static InputScopeCell<N>,
        group: Handle<Group>,
        owned: Option<Owned<Group>>,
        mut select: impl FnMut(IndevView<'_>) -> bool,
    ) -> Result<InputScope, Error> {
        let header = &cell.header;
        if header.claimed.get() {
            return Err(Error::AlreadyOwned);
        }
        // Claimed first: a `select` that starts another scope on this cell
        // gets `AlreadyOwned`.
        header.claimed.set(true);
        let recorded = Self::record(lv, cell, group, &mut select).and_then(|(len, target)| {
            // Before the mint: this scope is not among the live ones yet.
            let last = scopes().map(|(_, other)| other.sequence.get()).max();
            header
                .sequence
                .set(last.map_or(0, |last| last.wrapping_add(1)));
            let minted = reg().mint(ptr::from_ref(cell).cast_mut().cast(), Kind::Scope)?;
            Ok((len, target, minted))
        });
        let (len, target, minted) = match recorded {
            Ok(recorded) => recorded,
            Err(error) => {
                header.claimed.set(false);
                return Err(error);
            }
        };
        // `N` is at most 255 (`InputScopeCell::new`).
        header.len.set(len as u8);
        header.group.set(Some(group));
        header.owned.set(owned);
        header.finish.set(Some(finish));
        debug_assert_eq!(
            trailing::<Header, Cell<Entry>>(header),
            cell.entries.as_ptr().cast_mut()
        );
        for entry in cell.entries.iter().take(len) {
            // SAFETY: shared access (`lv_indev_set_group` only stores the
            // pointer); a listed keypad or encoder, a live group, which
            // LVGL detaches from it when it is deleted (`lv_group.c:93-100`).
            unsafe { sys::lv_indev_set_group(entry.get().device, target) };
        }
        Ok(InputScope {
            // Raw handles hold `index + 1` in their low half: never zero.
            raw: NonZeroU32::new(minted.raw).unwrap_or(NonZeroU32::MIN),
        })
    }

    /// Writes the entries of the selected devices: their number, and the
    /// group to move them to.
    fn record<const N: usize>(
        lv: &Lvgl,
        cell: &InputScopeCell<N>,
        group: Handle<Group>,
        select: &mut impl FnMut(IndevView<'_>) -> bool,
    ) -> Result<(usize, *mut sys::lv_group_t), Error> {
        let target = group.get(lv)?.as_ptr();
        let mut len = 0;
        for view in lv.input_devices() {
            if !matches!(view.kind(), Some(IndevKind::Keypad | IndevKind::Encoder)) || !select(view)
            {
                continue;
            }
            let previous = match view.group() {
                None => None,
                Some(previous) => match previous.handle() {
                    Some(handle) => Some(handle),
                    // Tracked, with its deletion pending: no group to give
                    // back.
                    None if tracked(previous.as_ptr().cast()) => None,
                    None => return Err(Error::Untracked),
                },
            };
            let entry = cell.entries.get(len).ok_or(Error::TooSmall)?;
            entry.set(Entry {
                device: view.as_ptr(),
                previous,
            });
            len += 1;
        }
        Ok((len, target))
    }

    /// Ends the scope now: gives the devices their previous groups back
    /// (see [`InputScope`] for which), then deletes the group of
    /// [`InputScope::start_owned`].
    pub fn end(self, lv: &mut Lvgl) {
        let index = index(self.raw.get());
        mem::forget(self);
        // The token is held: no other thread reads `req` meanwhile.
        reg().slot(index).req.store(1, Ordering::Relaxed);
        // SAFETY: exclusive access; the slot of an ended scope.
        unsafe { finish(lv, index) };
    }
}

impl Drop for InputScope {
    fn drop(&mut self) {
        reg().request_drop(index(self.raw.get()));
    }
}

/// Whether the registry tracks the group `group`, even with a deletion
/// pending ([`GroupView::handle`](crate::GroupView::handle) says `None`
/// then).
fn tracked(group: *mut c_void) -> bool {
    let reg = reg();
    (0..reg.high_water_mark()).any(|index| {
        let slot = reg.slot(index);
        slot.ptr() == group && slot.is_live(Kind::Group)
    })
}

/// The group of `handle` while it exists, even with a deletion pending
/// (where [`Handle::get`] says [`Error::Dead`]).
fn existing(handle: Handle<Group>) -> Option<*mut c_void> {
    let reg = reg();
    let index = index(handle.into_raw());
    let slot = reg.slot(index);
    (reg.handle_raw(index) == handle.into_raw() && slot.is_live(Kind::Group)).then(|| slot.ptr())
}

/// The live scope slots and the headers of their cells.
fn scopes() -> impl Iterator<Item = (usize, &'static Header)> {
    let reg = reg();
    (0..reg.high_water_mark()).filter_map(move |index| {
        let slot = reg.slot(index);
        // SAFETY: a live scope slot points to the claimed `'static` cell
        // of its scope.
        slot.is_live(Kind::Scope)
            .then(|| unsafe { &*slot.ptr().cast::<Header>() })
            .map(|header| (index, header))
    })
}

/// Ends the scope of slot `index`, then frees the slot. The ended scopes
/// that started after it end first, latest first: their devices may sit
/// in groups that this scope gives back, or deletes with `start_owned`.
/// Live scopes have distinct sequences, so the loop ends with `index`.
///
/// # Safety
///
/// Exclusive access; `index` is a live scope slot with its `req` set.
pub(crate) unsafe fn finish(lv: &mut Lvgl, index: usize) {
    let reg = reg();
    // SAFETY: caller contract: a live scope slot points to its cell.
    let own = unsafe { (*reg.slot(index).ptr().cast::<Header>()).sequence.get() };
    while let Some((next, _)) = scopes()
        .filter(|(next, head)| {
            reg.slot(*next).req.load(Ordering::Relaxed) != 0 && head.sequence.get() >= own
        })
        .max_by_key(|(_, head)| head.sequence.get())
    {
        // SAFETY: exclusive access; an ended scope's live slot.
        unsafe { restore(lv, next) };
    }
}

/// Gives back the input the scope of slot `index` took, releases its cell,
/// deletes the group it owns, then frees the slot.
///
/// # Safety
///
/// As [`finish`].
unsafe fn restore(lv: &mut Lvgl, index: usize) {
    count(Counter::Drained);
    let header = reg().slot(index).ptr().cast::<Header>();
    // SAFETY: caller contract: a claimed cell, a `'static`.
    let head = unsafe { &*header };
    let first = trailing::<Header, Cell<Entry>>(header);
    // SAFETY: the cell holds at least `len` entries after its header
    // (`start_with`), and nothing else touches them under the token.
    let entries = unsafe { core::slice::from_raw_parts(first, head.len.get() as usize) };
    // `None` once the group was deleted: LVGL then detached its devices.
    // A group whose deletion is pending (its `Owned` dropped with the
    // scope, and its slot after the scope's in the drain) still holds the
    // devices: it counts.
    let target = head
        .group
        .get()
        .and_then(existing)
        .map(|group| group.cast());
    for entry in entries.iter().map(Cell::get) {
        // A device deleted during the scope is not listed. One created at
        // the same address since has another group (it is skipped below)
        // unless code gave it the scope's group: it then gets the previous
        // group, a live one (a logic error, never undefined behaviour).
        let Some(view) = lv
            .input_devices()
            .find(|view| view.as_ptr() == entry.device)
        else {
            continue;
        };
        // Other kinds keep their group field: `lv_indev_set_group` ignores
        // them (`lv_indev.c:473-479`).
        if !matches!(view.kind(), Some(IndevKind::Keypad | IndevKind::Encoder)) {
            continue;
        }
        if view.group().map(|group| group.as_ptr()) != target {
            continue;
        }
        let previous = entry
            .previous
            .and_then(|group| group.get(lv).ok())
            .map_or(ptr::null_mut(), |group| group.as_ptr());
        // SAFETY: shared access, a listed keypad or encoder, a live group
        // (or none).
        unsafe { sys::lv_indev_set_group(entry.device, previous) };
    }
    head.len.set(0);
    head.group.set(None);
    head.claimed.set(false);
    // After the devices: they are no longer in the group.
    if let Some(owned) = head.owned.take() {
        // A group is always deleted (`act_resource`).
        let _ = owned.delete(lv);
    }
    reg().free(index);
}
