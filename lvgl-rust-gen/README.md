# lvgl-rust-gen: build-time generator of the safe LVGL bindings

[![crates.io](https://img.shields.io/crates/v/lvgl-rust-gen.svg)](https://crates.io/crates/lvgl-rust-gen)
[![CI](https://github.com/AlixANNERAUD/lvgl_rust/actions/workflows/ci.yml/badge.svg)](https://github.com/AlixANNERAUD/lvgl_rust/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/LICENSE)

This crate is the host-only code generator and access audit of
[`lvgl-rust`](https://crates.io/crates/lvgl-rust), the safe, `no_std` Rust
bindings to LVGL 9. **You do not need to depend on it directly:** the build
script of `lvgl-rust` runs it for you.

## What it does

- **Generates the safe API.** It parses the `bindings.rs` that
  [`lvgl-rust-sys`](https://crates.io/crates/lvgl-rust-sys) generated for the
  current `lv_conf.h`. It also parses the LVGL headers. Then it writes
  `gen.rs` (widgets, enums, functions and style properties) and
  `coverage.txt`. `coverage.txt` says what happened to every bound function.
  The safe API therefore always matches the widgets and features that your
  configuration enables.
- **Applies reviewed tables.** The directory `tables/lvgl-<major>.<minor>/`
  records what the generator wraps, with shared or exclusive access, and how
  it handles each pointer parameter. The generator refuses bindings of an
  LVGL version without tables.
- **Audits LVGL's access rules** (feature `cli`, maintainers only). The
  `lvgl-rust-gen audit` tool compiles LVGL to LLVM IR with clang, builds its
  call graph and decides which functions can delete objects or free memory
  that event handlers hold. It writes the access and event tables that the
  generator reads. It also checks the tables when the LVGL version changes.

To learn how the generated code is organised and why the audit exists, read
[generated bindings](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/explanation/generated-bindings.md)
and [access model](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/explanation/access-model.md).
[Development tasks](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/documentation/reference/development-tasks.md)
lists the maintainer tasks (`mise run audit`, `mise run bump`).

## License

MIT, see [LICENSE](https://github.com/AlixANNERAUD/lvgl_rust/blob/main/LICENSE).
