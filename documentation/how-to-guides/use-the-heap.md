# Use the heap

lvgl-rust needs no allocator. By default, every closure, driver and image
is a function item, a 4-byte value or a `static`. This guide enables the
two heap features. `heap` keeps closures and owned values on the heap of
LVGL. `allocator` makes that heap a Rust allocator.

## What you need

- lvgl-rust configured as in [Configure LVGL](configure-lvgl.md).
- For `heap`: room in the heap of LVGL. With the builtin allocator
  (`LV_USE_STDLIB_MALLOC LV_STDLIB_BUILTIN`), the room is `LV_MEM_SIZE`
  (65536 bytes in the vendored configuration).
- For `allocator`: a `static` allocator, for example the `GlobalAlloc` of
  the program.

## Steps

### 1. Enable `heap`

```toml
[dependencies]
lvgl-rust = { version = "0.4", features = ["heap"] }
```

Every block goes through `lv_malloc`. Therefore it comes from the
allocator that you configured for LVGL. The feature adds 4 bytes of
`.bss` (the list of blocks that wait to be freed). It adds nothing else
until you call its methods.

### 2. Keep closures with captures

```rust
use lvgl_rust::enums::EventCode;

let threshold: u64 = 1_000_000;
slider.on_boxed(EventCode::VALUE_CHANGED, move |e| {
    let _ = (threshold, e.code());
})?;

let timer = lv.timer_boxed(500, move |ctx| {
    let _ = (threshold, ctx.lv());
})?; // Owned<Timer>: dropping it deletes the timer
```

- `on_boxed` stores the closure after an 8-byte header (32-bit targets).
  The crate drops the closure when the object is deleted. It frees the
  block at the next drain, because LVGL may still call the closure during
  the deletion.
- `Display::on_boxed` does the same for a display handler. The crate drops
  the closure when the handler is removed (`DisplaySub::remove`) or the
  display is deleted. Inside `Lvgl::deinit`, the crate does not free the
  block (see [Event handlers](../explanation/event-handlers.md)).
  `deinit` is terminal. LVGL discards its builtin heap. With the `malloc`
  of the C library or the `allocator` feature, the block stays allocated
  until the process ends.
- `timer_boxed` stores the closure after a 4-byte header. The drain that
  deletes the timer frees the block (after the `Owned<Timer>` is dropped
  or deleted). The drain settles the registry slot of the timer first, and
  drops the closure last, inside a callback level: `Lvgl::enter` fails in
  the `Drop` code of the closure. If that code panics, the panic reaches
  the caller of `Lvgl::timer_handler`, `Lvgl::enter` or `Owned::delete`.
  If your code catches the panic around `Lvgl::enter`, no session is
  active afterwards, and the next call of `Lvgl::enter` succeeds. The timer
  is already deleted and the slot is free, so the next drain does not touch
  the timer again.

All three fail with `Error::OutOfMemory` when the heap of LVGL is full.

### 3. Give an image a source it owns

```rust
use lvgl_rust::{ImageBuffer, PixelFormat};

let mut image = image_handle.get_mut(&mut lv)?; // ObjMut<'_, Image>

// A small image built at run time: 8 × 8 pixels of 8-bit luminance.
image.set_src_owned(ImageBuffer::new(PixelFormat::L8, 8, 8, 0, [0x80; 64])?)?;

// A larger one, filled in place on the heap: never copied through the stack.
image.set_src_buffer::<{ 64 * 64 * 2 }>(PixelFormat::Rgb565, 64, 64, 0, |pixels| {
    pixels.fill(0xff);
})?;
```

The image (or an `ImageDsc`) moves into a block with a 4-byte header. A
later `set_src_owned` can replace the source, or the image object can be
deleted. In both cases, the image caches of LVGL drop the source, and the
next drain frees the block.
`ImageBuffer::new` and `set_src_buffer` return `Error::InvalidArg` if the
data does not match the format and size (`set_src_buffer` checks before
it allocates). `set_src_owned` and `set_src_buffer` return
`Error::InvalidArg` if LVGL refuses the image. They return
`Error::OutOfMemory` if the block cannot be allocated. `ImageBuffer::new`
and `set_src_buffer` exist on little-endian targets only.

### 4. Put an event queue on the heap (with feature `async`, not in views-only mode)

```rust
use lvgl_rust::{Event, OwnedQueue, enums::EventCode};

fn capture(e: &Event<'_>) -> Option<u32> {
    Some(e.code().bits())
}

let rx: OwnedQueue<u32, 8> = button.subscribe_owned(EventCode::CLICKED, capture)?;
```

The queue (indices, an `Option<Waker>`, the capture function and `N`
events) goes in a block with a 4-byte header. The `OwnedQueue` receiver
is 8 bytes and uses the registry slot of the object. The next drain frees
the block after the object is deleted or `rx.close(&mut lv)` detaches the
queue. See [Receive events asynchronously](receive-events-asynchronously.md).

### 5. Keep drivers on the heap

`Display::create_boxed`, `Indev::create_boxed` and
`Indev::create_button_boxed` take the driver without a `static` cell.
They free the driver when the display or device is deleted (never while a
flush is pending). See [Write a display driver](write-a-display-driver.md)
and [Write an input driver](write-an-input-driver.md).

### 6. Make LVGL's heap a Rust allocator (feature `allocator`)

1. In `lv_conf.h`:

   ```c
   #define LV_USE_STDLIB_MALLOC LV_STDLIB_CUSTOM
   ```

   Without this line, the build stops with "the `allocator` feature needs
   `#define LV_USE_STDLIB_MALLOC LV_STDLIB_CUSTOM` in lv_conf.h".
   `LV_MEM_SIZE` no longer applies.

2. Enable the feature (with `heap` if you also want steps 2 to 5):

   ```toml
   lvgl-rust = { version = "0.4", features = ["allocator", "heap"] }
   ```

3. Install the allocator once, in the binary crate:

   ```rust
   use lvgl_rust::SizedHeader;

   static LVGL_HEAP: SizedHeader<std::alloc::System> = SizedHeader(std::alloc::System);
   lvgl_rust::lvgl_allocator!(LVGL_HEAP);
   ```

   `lvgl_allocator!` defines the functions that LVGL calls with
   `LV_STDLIB_CUSTOM` (`lv_malloc_core`, `lv_realloc_core`,
   `lv_free_core`, ...). `SizedHeader` adapts any `GlobalAlloc + Sync`.
   The `realloc` and `free` of LVGL do not pass the size. Therefore each
   block starts with a header of one pointer that holds the size. On an
   embedded target, wrap the same allocator that your `#[global_allocator]`
   uses.

   To use another allocator, implement the `unsafe` trait `LvglAllocator`
   (`alloc`, `realloc`, `free`). Blocks must be aligned to a pointer.
   `realloc` must keep the old block valid when it fails.

## Costs

From the [overhead reference](../reference/overhead.md), on 32-bit
targets:

| Item | Cost |
| --- | --- |
| Deferred-free list | 4 B of `.bss` |
| `on_boxed` (object or display) | one LVGL heap block: 8 B header, then the closure |
| `timer_boxed` | one LVGL heap block: 4 B header, then the closure |
| `set_src_owned`, `set_src_buffer` | one LVGL heap block: 4 B header, then the image |
| `subscribe_owned` | one LVGL heap block: 4 B header, then the queue; the receiver is 8 B |

The allocator of LVGL adds its own block header to each block.
`SizedHeader` adds one more pointer. On the machine of that page,
delivering an event to a boxed closure measured 22.3 ns. A raw
`extern "C"` callback that reads its user data measured 19.0 ns.

## Pitfalls

- **Blocks are freed at the next drain, not at once.** The crate drops the
  closure of a deleted object during the deletion, but its block waits for
  the next `Lvgl::enter` or `timer_handler`. Keep some headroom in a tight
  heap.
- **`bubble_children` is permanent.** A `subscribe_owned` with
  `SubscribeOptions::new(code).bubble_children()` leaves the
  `EVENT_BUBBLE` flag of the children for the lifetime of the object, also
  after `close`.
- **A plain `set_src` keeps the old block.** After a raw or generated
  `set_src`, the previous owned source stays allocated until the next
  `set_src_owned` or the deletion of the image.
- **One allocator only.** `lvgl_allocator!` defines unmangled symbols. Use
  it once for each binary. Do not use it together with your own
  `lv_malloc_core`.
- **`lv_mem_monitor` reports zeros** with `allocator`, because the Rust
  allocator keeps its own statistics.

## See also

- [Reduce the footprint](reduce-the-footprint.md)
- [Features reference](../reference/features.md)
- [Overhead explanation](../explanation/overhead.md)
