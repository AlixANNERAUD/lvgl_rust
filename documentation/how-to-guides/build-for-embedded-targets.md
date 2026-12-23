# Build for embedded targets

This guide cross-compiles LVGL and lvgl-rust for microcontrollers and
WebAssembly. Two tools must know the target. The tool `cc` compiles the C
sources of LVGL. The tool bindgen (libclang) reads the same headers to
generate the bindings.

## What you need

- The Rust target, installed with `rustup target add <target>`.
- A C compiler for the target and the headers of a C library (newlib,
  picolibc, wasi-libc, ...), except for `wasm32-unknown-unknown`.
- `libclang` on the build machine, for bindgen.
- `lv_conf.h` configured as in [Configure LVGL](configure-lvgl.md).

## Steps

### 1. Tell `cc` and bindgen about the target

The build script never passes `--target` to clang. Instead, bindgen
derives the clang triple from the `TARGET` variable of Cargo
(`riscv32imc-unknown-none-elf` becomes `riscv32-unknown-none-elf`). Three
families of variables do the rest. Each name ends with the target triple,
with dashes written as underscores:

| Variable | Read by | Purpose |
| --- | --- | --- |
| `CC_<target>`, `AR_<target>` | `cc` | The C compiler and archiver. |
| `CFLAGS_<target>` | `cc` | Extra C flags, usually the C library's include directory. |
| `BINDGEN_EXTRA_CLANG_ARGS_<target>` | bindgen | The same headers for libclang, which does not know the GCC toolchain's paths. |

Put them in `.cargo/config.toml` so that every build sees them:

```toml
[env]
DEP_LV_CONFIG_PATH = { value = "lvgl-configuration", relative = true }
CC_thumbv7em_none_eabihf = "arm-none-eabi-gcc"
AR_thumbv7em_none_eabihf = "arm-none-eabi-ar"
CFLAGS_thumbv7em_none_eabihf = "-isystem /usr/include/newlib"
BINDGEN_EXTRA_CLANG_ARGS_thumbv7em_none_eabihf = "-isystem /usr/include/newlib"
```

Both tools receive the same C definitions: `lv_conf.h`, `LVGL_CFLAGS`
and the color depth. Therefore the library and the bindings always agree.

### 2. Use the recipe for your target family

The paths below are those of the Debian and Ubuntu packages, as in the
`mise.toml` of the repository. Adjust them for other systems.

**Arm Cortex-M (STM32, nRF52, RP2040, ...): `thumbv6m-none-eabi`,
`thumbv7em-none-eabihf`, `thumbv8m.main-none-eabihf`.** Install
`gcc-arm-none-eabi` and `libnewlib-arm-none-eabi`. Then add these lines
for each target:

```toml
[env]
CC_thumbv6m_none_eabi = "arm-none-eabi-gcc"
AR_thumbv6m_none_eabi = "arm-none-eabi-ar"
CFLAGS_thumbv6m_none_eabi = "-isystem /usr/include/newlib"
BINDGEN_EXTRA_CLANG_ARGS_thumbv6m_none_eabi = "-isystem /usr/include/newlib"
```

The name `thumbv8m.main-none-eabihf` has a dot. A POSIX shell cannot export
a variable with a dot in its name. Set the variables of this target in
`.cargo/config.toml`, with quoted keys that keep the dot
(`"CC_thumbv8m.main_none_eabihf"`). Alternatively, for a build of one
target, use the generic forms, as the `cross-arm` task does:
`TARGET_CC=arm-none-eabi-gcc`, `TARGET_AR=arm-none-eabi-ar`,
`TARGET_CFLAGS="-isystem /usr/include/newlib"` and
`BINDGEN_EXTRA_CLANG_ARGS="-isystem /usr/include/newlib"`.

**RISC-V microcontrollers (ESP32-C3, GD32V, ...):
`riscv32imc-unknown-none-elf`.** Install `gcc-riscv64-unknown-elf` and
`picolibc-riscv64-unknown-elf`:

```toml
[env]
CC_riscv32imc_unknown_none_elf = "riscv64-unknown-elf-gcc"
AR_riscv32imc_unknown_none_elf = "riscv64-unknown-elf-ar"
CFLAGS_riscv32imc_unknown_none_elf = "-isystem /usr/lib/picolibc/riscv64-unknown-elf/include"
BINDGEN_EXTRA_CLANG_ARGS_riscv32imc_unknown_none_elf = "-isystem /usr/lib/picolibc/riscv64-unknown-elf/include"
```

The build script passes the architecture and the calling convention to the
C compiler and to bindgen. For ESP32-P4 (`riscv32imafc-unknown-none-elf`),
it adds `-march=rv32imafc -mabi=ilp32f`. Configure the compiler and the
headers of the C library for your toolchain.

**ESP32, ESP32-S2, ESP32-S3 (Xtensa): `xtensa-*-none-elf` or
`xtensa-*-espidf`.** These targets need the Rust and LLVM toolchains of
Espressif. Install them with `espup`. The `libclang` of these toolchains
knows Xtensa. The targets also need the matching GCC
(`xtensa-esp32s3-elf-gcc`, ...) as `CC_<target>`. The build script passes
`-mlongcalls` to the C compiler and exports it in
`DEP_LVGL_RUST_SYS_COMPILER_FLAGS`, so that calls from flash reach ROM
functions. Give bindgen the headers of the C library of that toolchain
with `BINDGEN_EXTRA_CLANG_ARGS_<target>`. For `espidf` targets, bindgen
turns the triple into an `elf` one. The CI of the repository builds no
Xtensa target: see step 5.

**WebAssembly without WASI: `wasm32-unknown-unknown`.** There is no C
library. lvgl-rust-sys puts its own `inttypes.h` (in
`lvgl-rust-sys/shims/freestanding/`) on the include path and generates
the bindings with `-ffreestanding`. Therefore you need only a clang that
targets WebAssembly, and no variable. Keep `use-string-functions` on
(step 3). To run a module in a browser, read
[Run lvgl-rust in a browser](run-in-a-browser.md).

**WASI: `wasm32-wasip1`.** Use
[wasi-sdk](https://github.com/WebAssembly/wasi-sdk). Its clang finds the
sysroot of the SDK, but the libclang of bindgen needs the sysroot
explicitly:

```sh
export CC_wasm32_wasip1=$WASI_SDK/bin/wasm32-wasip1-clang
export AR_wasm32_wasip1=$WASI_SDK/bin/llvm-ar
export BINDGEN_EXTRA_CLANG_ARGS_wasm32_wasip1="--sysroot=$WASI_SDK/share/wasi-sysroot"
```

lvgl-rust needs no threads, so the whole crate works there.

**Emscripten: `wasm32-unknown-emscripten`.** Activate the Emscripten SDK
so that `EMSDK` is set. The build fails without it. The build script adds
the libc and SDL include directories of Emscripten to the arguments of
bindgen. `cc` uses `emcc`.

### 3. Decide on `use-string-functions`

The feature (on by default, in both crates) links Rust implementations of
`strlen`, `strcmp`, `strcpy` and the other C string functions that LVGL
may call. It serves targets without a C library. Keep it on for
bare-metal targets linked without libc and for `wasm32-unknown-unknown`.
If your firmware links a full C library that already defines these
functions, turn the feature off:

```toml
lvgl-rust = { version = "0.5", default-features = false }
```

Cargo unifies features. A crate in the dependency graph that depends on
`lvgl-rust-sys` with its default features (a font crate, for example)
turns the feature on again. Give such dependencies
`default-features = false` too.

### 4. Build

```sh
cargo build --release --target thumbv7em-none-eabihf
```

Bare-metal firmware also needs the parts that every `no_std` binary needs:
a runtime crate, a linker script for your chip, a panic handler, and a lock
as in [Share LVGL between threads](share-lvgl-between-threads.md). The
[`size-gate` firmware](../../lvgl-rust/size-gate/src/main.rs) is a minimal
`no_main` program that links for `thumbv6m` and `riscv32imc`.

### 5. Know what is verified

The CI of the repository (`.github/workflows/ci.yml`) runs on Linux and
checks:

| Target | What CI does |
| --- | --- |
| `wasm32-wasip1` | Builds both crates with wasi-sdk and runs the `lvgl-rust-sys` library tests, the `lvgl-rust` tests and the desktop example under wasmtime (`mise run cross-wasip1`). |
| `wasm32-unknown-unknown` | Builds `lvgl-rust-sys` and `lvgl-rust`, then the bindings with a second copy of clang's headers on the path (`mise run cross-wasm32`). |
| `riscv32imc-unknown-none-elf` | Builds `lvgl-rust-sys` (`cross-riscv32`); links the size-gate firmware with 16 handle slots and in views-only mode, and with a display without and with the embedded-graphics adapter, and checks its sizes (`size-gate`); checks `lvgl-rust` with `async`, `heap`, `growable-registry` and `embedded-graphics`. |
| `thumbv6m-none-eabi` | Links the size-gate firmware with 16 slots and views only, and with a display without and with the embedded-graphics adapter, and checks its sizes; checks `lvgl-rust` with `async`, `heap`, `growable-registry` and `embedded-graphics` (`size-gate`). |
| `thumbv7em-none-eabihf` | Builds the size-gate firmware with handles and in views-only mode (`cross-arm`). |
| `thumbv8m.main-none-eabihf` | Builds the size-gate firmware with handles (`cross-arm`). |

CI checks the minimum Rust version (1.85) on the host,
`wasm32-unknown-unknown` and `riscv32imc-unknown-none-elf`. Only the
wasip1 build runs code. CI builds and measures the embedded targets, and
never runs them on hardware. CI does not build the Xtensa, `espidf` and
Emscripten targets at all.

## Pitfalls

- **Link the support library of the compiler.** LVGL compiled by GCC can
  call helpers such as `__gnu_thumb1_case_uqi` that live in `libgcc.a`.
  The size-gate firmware adds the path that `arm-none-eabi-gcc
  -print-libgcc-file-name` prints to the link arguments
  ([`size-gate/build.rs`](../../lvgl-rust/size-gate/build.rs)).
- **Same headers for both tools.** A `CFLAGS_<target>` without the
  matching `BINDGEN_EXTRA_CLANG_ARGS_<target>` gives bindings that fail
  on a missing `stdint.h` or, worse, disagree with the compiled library.
- **Bindings without a C library, on a machine with several LLVM
  installations.** If bindgen gets no C library headers for a bare-metal
  target (for example, when your `lv_conf.h` brings its own `inttypes.h`),
  the built-in `<stdint.h>` of clang is the only one. Then bindgen adds the
  built-in headers of the `clang` that it finds. That `clang` can differ in
  version from the libclang that bindgen loads (the Ubuntu runners of
  GitHub have several). In hosted mode, the first copy of the header defers
  to the second, and the include guard of the second is already set. The
  build then fails with `unknown type name 'uintptr_t'` in `lv_types.h`.
  Add `-ffreestanding` to `BINDGEN_EXTRA_CLANG_ARGS_<target>`.
  Alternatively, point `CLANG_PATH` at the clang of the same version as
  `LIBCLANG_PATH`. lvgl-rust-sys passes the flag itself only for
  `wasm32-unknown-unknown`. That target never has a C library.
- **Ticks on targets without compare-and-swap.** On `thumbv6m` and
  `riscv32imc`, call `tick_inc` from one context only.
- **`DEP_LV_CONFIG_PATH` is needed for cross builds too.** The
  `color_depth_*` features apply to every target alike.
- **A host build proves nothing about another target.** Build for the
  target that you ship. Link the final firmware. A library that compiles
  can still miss symbols at link time.

## See also

- [Supported targets](../reference/supported-targets.md)
- [Reduce the footprint](reduce-the-footprint.md)
- [Development tasks](../reference/development-tasks.md)
