# Host several clients

Some hosts share one LVGL between several clients: applications in
sandboxes, WebAssembly modules, scripts, remote sessions. Each client must
reach only its own objects. When a client goes away, its objects must go
too. lvgl-rust leaves that policy to the host. lvgl-rust gives handles.
For each client, the host keeps a table of the handles that the client may
use. This guide builds that table.

The code in this guide is the `host` module of
[`lvgl-rust/tests/clients.rs`](../../lvgl-rust/tests/clients.rs). That file
runs the code against LVGL.

## What you need

- lvgl-rust with handles (not views-only mode), configured as in
  [Configure LVGL](configure-lvgl.md).
- An allocator for the tables (`Vec` here). A host without one can use
  fixed arrays, because nothing below depends on growth.
- Optionally, the `free-observer` feature, to forget objects that LVGL
  deletes on its own (step 5).

## Steps

### 1. Give clients indices, never handles

A client gets a number that has meaning only in its own table, like a
file descriptor. The client never sees a `Handle`. A raw handle names a
slot of the registry that every client shares. A client that guesses a raw
handle could reach the object of another client.

```rust
use lvgl_rust::{Error, Handle, Lvgl, Obj, WidgetExt};

/// What a client holds: an index into its own table, never a handle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ClientObject(pub u32);

/// The objects one client may use.
#[derive(Default)]
pub struct Client {
    objects: Vec<Option<Handle<Obj>>>,
}

impl Client {
    /// Gives the client an object: returns the index it will use.
    pub fn insert(&mut self, handle: Handle<Obj>) -> ClientObject {
        let index = match self.objects.iter().position(Option::is_none) {
            Some(free) => free,
            None => {
                self.objects.push(None);
                self.objects.len() - 1
            }
        };
        self.objects[index] = Some(handle);
        ClientObject(index as u32)
    }

    /// The handle behind an index the client sent. An index the client
    /// was never given fails like a deleted object.
    pub fn handle(&self, object: ClientObject) -> Result<Handle<Obj>, Error> {
        self.objects
            .get(object.0 as usize)
            .copied()
            .flatten()
            .ok_or(Error::Dead)
    }

    /// Forgets an entry, so its index can be given again.
    pub fn remove(&mut self, object: ClientObject) {
        if let Some(entry) = self.objects.get_mut(object.0 as usize) {
            *entry = None;
        }
    }
}
```

Two clients can hold the same index. The index names a different object
in each table, or nothing.

### 2. Resolve every request through the client's table

Look up the index in the table of the client that sent it. Then resolve
the handle as usual. A deleted object, or an index from another client,
gives `Error::Dead`.

```rust
/// Creates an object inside one the client owns, and gives it to the
/// client.
pub fn create_child(
    lv: &mut Lvgl,
    client: &mut Client,
    parent: ClientObject,
) -> Result<ClientObject, Error> {
    let mut parent = client.handle(parent)?.get_mut(lv)?;
    let handle = Obj::create(&mut parent)?.handle()?;
    Ok(client.insert(handle))
}
```

When a client starts, give it a root container of its own (an `Obj` on
the screen, inserted in its table). Create everything else inside the
container. Never insert shared objects (a screen, a display layer) in the
table of a client. The client could then delete or restyle them.

### 3. Delete a client's objects when it goes away

```rust
impl Client {
    /// Deletes what is left of the client's objects.
    pub fn delete_all(&mut self, lv: &mut Lvgl) {
        for handle in self.objects.drain(..).flatten() {
            // An object deleted with its parent is `Dead`: skipped.
            if let Ok(object) = handle.get_mut(lv) {
                let _ = object.delete();
            }
        }
    }
}
```

The order does not matter. The deletion of a parent deletes its children,
and their handles then report `Dead`. If the structural checks refuse a
deletion (a part of a widget), the call returns an error and leaves the
object to its widget.

### 4. Reuse indices only after removing them

An entry whose object was deleted stays in the table until the host calls
`remove`. Resolving the entry gives `Error::Dead`. Reuse an index only
after you tell the client that it is gone. Otherwise an old index of that
client reaches its new object. Handles themselves are never confused,
because the generation of a slot changes when its object is freed.

### 5. Forget objects LVGL deletes on its own (`free-observer`)

LVGL also deletes objects that the client never asked about: children
with their parent, and a screen unloaded with auto-deletion. Without help,
their entries stay until the next lookup fails. With the `free-observer`
feature, the host receives a notice for every tracked object that LVGL
frees:

```toml
[dependencies]
lvgl-rust = { version = "0.4", features = ["free-observer"] }
```

The observer is a plain function. The crate calls it inside the destructor
of LVGL. It gets no context, it must not call LVGL or lvgl-rust, and it
cannot enter a session. Record the handle and process it after the LVGL
work:

```rust
use std::sync::Mutex;

/// Objects LVGL freed since the host last looked.
pub static FREED: Mutex<Vec<Handle<Obj>>> = Mutex::new(Vec::new());

pub fn record(freed: lvgl_rust::Freed) {
    // Never held while calling LVGL, so never contended here.
    if let Ok(mut freed_list) = FREED.lock() {
        freed_list.push(freed.handle());
    }
}

impl Client {
    /// Forgets the entries of an object LVGL freed.
    pub fn forget(&mut self, freed: Handle<Obj>) {
        for entry in &mut self.objects {
            if *entry == Some(freed) {
                *entry = None;
            }
        }
    }
}

/// Run after each batch of LVGL work (`timer_handler`, a client request).
pub fn forget_freed(clients: &mut [Client]) {
    let freed = core::mem::take(&mut *FREED.lock().unwrap());
    for handle in freed {
        for client in clients.iter_mut() {
            client.forget(handle);
        }
    }
}
```

Install the observer once with `lv.set_free_observer(record)?`. The call
fails with `Error::Busy` if another observer is installed.
`take_free_observer` removes the observer. Without `std`, a fixed ring of
raw handles (`Handle::into_raw`) behind your own lock does the same. A
host with many objects for each client can keep a map from handle to
`(client, index)` instead of a scan of every table.

## Costs

- The table costs one `Option<Handle<Obj>>` for each object, 4 bytes, in
  the memory of the host. lvgl-rust adds nothing for each client.
- `free-observer` costs one function pointer, 4 bytes of `.bss` on 32-bit
  targets, and a test in the OBJ_ID free hook. Without it, no event
  callback for each object is needed either. The lookup finds stale
  entries.

## Pitfalls

- **Raw handles are not capabilities.** `Handle::from_raw` accepts any
  number, and a lookup only checks the slot, its generation and the
  class. A guessed number can name any tracked object. Give clients
  indices into their own table.
- **Never call LVGL from the observer.** It runs while LVGL destroys the
  object. If the observer takes a lock, do not hold that lock while you call
  LVGL.
- **Objects that the host creates for a client belong in its table.**
  Objects that it shares with every client do not.

## See also

- [Object lifetime explanation](../explanation/object-lifetime.md)
- [API overview: handles and ownership](../reference/api-overview.md)
- [Features reference](../reference/features.md)
