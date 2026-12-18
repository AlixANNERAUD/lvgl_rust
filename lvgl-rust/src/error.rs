//! The crate's error type.

/// Why an operation failed. 1 byte.
#[repr(u8)]
#[non_exhaustive]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Error {
    /// The object (or resource) was deleted.
    Dead = 1,
    /// No registry slot is left: the `LVGL_RUST_HANDLE_SLOTS` static slots,
    /// or with `growable-registry` the 65,535 slots raw handles can address.
    RegistryFull,
    /// LVGL could not allocate memory, or with `growable-registry` the
    /// global allocator could not allocate a chunk of registry slots.
    OutOfMemory,
    /// An argument is out of range or would make LVGL's state inconsistent
    /// (a parent cycle, loading a screen that has a parent, ...).
    InvalidArg,
    /// LVGL still uses the object (a screen being loaded), a queue is full,
    /// or a free observer is installed already.
    Busy,
    /// LVGL keeps pointers to the object: a display layer, a child of a
    /// widget (see [`ObjMut`](crate::ObjMut)) or a child of the system
    /// layer. The operation is refused.
    Internal,
    /// LVGL is already initialized, or a session or a callback is active.
    Reentrant,
    /// LVGL is not initialized, or was deinitialized.
    NotInitialized,
    /// The object already has an owner.
    AlreadyOwned,
    /// A buffer is too small.
    TooSmall,
    /// A group (or other resource) that raw code created and the registry
    /// does not track: raw code can delete it without the crate knowing,
    /// so the crate cannot keep it to use later.
    Untracked,
}

#[cfg(feature = "fmt")]
impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Error::Dead => "the object was deleted",
            Error::RegistryFull => "no registry slot is left",
            #[cfg(not(lvgl_rust_growable))]
            Error::OutOfMemory => "LVGL could not allocate memory",
            #[cfg(lvgl_rust_growable)]
            Error::OutOfMemory => "out of memory",
            Error::InvalidArg => "invalid argument",
            Error::Busy => "LVGL still uses it, a queue is full, or a free observer is installed",
            Error::Internal => "LVGL keeps pointers to it: refused",
            Error::Reentrant => "LVGL is already initialized, or a session or callback is active",
            Error::NotInitialized => "LVGL is not initialized",
            Error::AlreadyOwned => "already owned",
            Error::TooSmall => "buffer too small",
            Error::Untracked => "not tracked by the registry",
        })
    }
}

#[cfg(feature = "fmt")]
impl core::error::Error for Error {}
