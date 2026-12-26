# Development tasks

This page describes the [mise](https://mise.jdx.dev) tasks of `mise.toml`
(mise 2026.9.2 or newer) and the GitHub workflows. `mise install` installs
the toolchain. `mise run <task>` runs a task. `mise tasks` lists the tasks.
Cargo runs through mbx ([mr boxington](https://github.com/jdx/mr-boxington)),
a build cache that restores the C objects of LVGL and the output of build
scripts. `mise bootstrap packages apply` installs the C toolchains of the
embedded targets.

`mise.toml` sets `LVGL_RUST_GEN_STRICT=1` for every task, and the
compiler and flags of the riscv32 and arm-none-eabi targets
([Supported targets](supported-targets.md)). Tasks that build
`lvgl-rust` set `DEP_LV_CONFIG_PATH` to a configuration with the OBJ_ID
hooks and use their own target directory. Most tasks set
`RUSTFLAGS=-D warnings`, as CI does.

## Tasks

| Task | Runs | CI |
| --- | --- | --- |
| `submodules` | `git submodule update --init --recursive`. | CI checks out submodules itself. |
| `fetch` | `cargo fetch` for `lvgl-rust-sys/examples/external-fonts` and `lvgl-rust-sys/tests/fixtures/font_incremental`, whose nested builds run offline. | `ci.yml` Test (every matrix entry). |
| `fmt` | `cargo fmt --all --check`; `rustfmt --check` on the compile-fail and compile-pass cases; `cargo fmt --check` for the external-fonts example, the incremental-font fixture, `assets/social-banner/screen` and `assets/demonstration`. | `ci.yml` Format. |
| `clippy` | Clippy on `lvgl-rust-sys` and `lvgl-rust-gen` (all targets), `lvgl-rust-sys` with all features, `lvgl-rust-sys` without default features. | `ci.yml` Clippy (the same three commands, one per matrix entry). |
| `test-fast` | `cargo test -p lvgl-rust-sys --lib --test build_config`. | `release.yml` validate. |
| `test` | `fetch`, then `cargo test -p lvgl-rust-sys -p lvgl-rust-gen` (full suite, integration tests included). | `ci.yml` Test (default). |
| `package` | `cargo package` of the three crates, each built from its package (`lvgl-rust/conf`, mbx build-script cache off). | `ci.yml` Package; `release.yml` validate. |
| `coverage` | `cargo llvm-cov` over `lvgl-rust-sys` (library and build-config tests), `lvgl-rust-gen`, and `lvgl-rust` with `async`, `heap`, `fmt` (`lvgl-rust/conf`), merged into `coverage.lcov`. The task excludes integration tests. | `coverage.yml`. |
| `social-banner` | Renders `assets/social-banner/social-banner.png` (`assets/social-banner/render.sh`, resvg 0.49.0). The task downloads its fonts. | - |
| `demonstration` | Renders `assets/demonstration/demonstration.gif` (`assets/demonstration/render.sh`): LVGL output of a scripted pointer, which the program encodes itself. An optional argument names a directory for one PNG file per frame. | Not in CI. |
| `web-demonstration` | Builds the browser demonstration: the panel of the README as a WebAssembly module (`wasm32-unknown-unknown`, release profile) and its page, into `target/web-demonstration/site` or the directory that the first argument names (`assets/web-demonstration/build.sh`). Needs clang with the WebAssembly backend. | `pages.yml` Build. |
| `cross-wasm32` | Builds `lvgl-rust-sys` and `lvgl-rust` for `wasm32-unknown-unknown`, then the bindings with a second copy of clang's headers on the path (as on a machine with several LLVM installations). | `ci.yml` Cross (wasm32-unknown-unknown). |
| `cross-wasip1` | With wasi-sdk-33 and wasmtime 50.0.0: `lvgl-rust-sys` library tests, `lvgl-rust` tests (`async`, `heap`, `fmt`) and the desktop example for `wasm32-wasip1`, run under wasmtime. | `ci.yml` Cross (wasm32-wasip1). |
| `cross-riscv32` | Builds `lvgl-rust-sys` for `riscv32imc-unknown-none-elf`. | `ci.yml` Cross (riscv32imc-unknown-none-elf). |
| `cross-arm` | Builds the size-gate firmware for `thumbv7em-none-eabihf` (handles, also with `growable-registry`, `free-observer` and `deferred-delete`, and views only) and `thumbv8m.main-none-eabihf` (handles), size profile. | `ci.yml` Cross (thumbv7em and thumbv8m.main firmware). |
| `size-gate` | `lvgl-rust/size-gate/gate.sh` for `thumbv6m-none-eabi` and `riscv32imc-unknown-none-elf`: 16 slots and views only (code budgets 5184 B and 3072 B on thumbv6m, 6496 B and 3776 B on riscv32imc, with the 36 B construction log and the 4 B head of the custom class list in `.bss` with slots and views only), then with `defmt` and `debug-counters` (thumbv6m, 16 slots, 5264 B), `debug-counters` (thumbv6m views only, 3120 B; riscv32imc 16 slots, 6624 B), `growable-registry` (16 slots: 5824 B on thumbv6m, 7728 B on riscv32imc), `deferred-delete` (both targets, 16 slots and views only: 5632 B and 3584 B on thumbv6m, 7120 B and 4480 B on riscv32imc, with the chain head in `.bss`); then with `display` and with `embedded-graphics` (a display with a driver that sends nothing, and with `DrawTargetFlush` over a target that discards its pixels; 16 slots: 7248 B and 8944 B on thumbv6m, 8816 B and 10528 B on riscv32imc); then `cargo check` of `lvgl-rust` with `async`, `heap`, `growable-registry` and `embedded-graphics` for both targets. | `ci.yml` Cross (thumbv6m and riscv32imc firmware). |
| `overhead` | `lvgl-rust/benches/overhead-report.sh`: the `overhead` benchmark (release, feature `heap`) and the `overhead_adapter` benchmark (release, feature `embedded-graphics`), then `size-gate`, then writes [`documentation/reference/overhead.md`](overhead.md). Without the embedded C toolchains, it takes the crate's sizes from the size-gate job of CI. | None (host times vary between machines) |
| `msrv` | The task uses Rust 1.85 and the latest dependency releases (`cargo update`; the task then restores `Cargo.lock`). It runs `cargo check` of the published libraries (`lvgl-rust-sys`, `lvgl-rust`, `lvgl-rust-gen`) with their feature sets on the host, and of `lvgl-rust-sys` and `lvgl-rust` for `wasm32-unknown-unknown` and `riscv32imc-unknown-none-elf`. It builds no tests, examples or dev-dependencies. | `ci.yml` MSRV. |
| `clippy-safe` | Clippy on `lvgl-rust` and the size-gate firmware, all targets, features `async`, `heap`, `fmt`, `defmt`, `debug-counters`, `embedded-graphics`. | `ci.yml` lvgl-rust (clippy-safe). |
| `test-external-classes` | Runs the ownership regression against real LVGL with a host class policy and private class descriptors enabled for the fixture. | `ci.yml` lvgl-rust (test-external-classes). |
| `test-safe` | `cargo test -p lvgl-rust` with `async`, `heap`, `fmt`, `defmt`, `debug-counters`, `embedded-graphics`. | `ci.yml` lvgl-rust (test-safe); `release.yml` validate. |
| `test-views-only` | With `LVGL_RUST_HANDLE_SLOTS=0` and `lvgl-rust/conf` (the crate defines the OBJ_ID hooks): clippy and tests without features, with `defmt` and `debug-counters`, and with `async` and `heap`. Then `lvgl-rust/tests/refuse-views-only-without-hooks.sh` checks that `lvgl-rust-sys/conf` (OBJ_ID off, with and without `host-object-ids`) and copies of `lvgl-rust/conf` with `LV_USE_OBJ_ID_BUILTIN 1` and with `LV_OBJ_ID_AUTO_ASSIGN 0` fail to build, and that the message gives the three `lv_conf.h` lines. Each configuration compiles LVGL once. | `ci.yml` lvgl-rust (test-views-only). |
| `test-asan` | With nightly Rust, clang and `-fsanitize=address`, on a copy of `lvgl-rust/conf` using the C library's `malloc`: `lvgl-rust` tests (`async`, `heap`, `fmt`) and the desktop example. | `ci.yml` lvgl-rust (test-asan). |
| `example` | `cargo run -p lvgl-rust --example first_application` (the [tutorial](../tutorials/first-application.md)'s program), then `--example desktop` (a scripted desktop shell), then `--features embedded-graphics --example embedded_graphics` (the screen of the tutorial on a simulator target, through `DrawTargetFlush`; with a path argument it also saves a PNG file). | `ci.yml` lvgl-rust (example). |
| `test-matrix` | `lvgl-rust` tests with `color_depth_16`, and with `color_depth_32` and `shadcn-theme` (plus `async`, `heap`, `fmt`, `embedded-graphics`). | `ci.yml` lvgl-rust (test-matrix). |
| `test-compile-fail` | With Rust 1.99.1: the trybuild cases of `lvgl-rust/tests/compile-fail` (features `async`, `heap`). | `ci.yml` lvgl-rust (test-compile-fail). |
| `test-allocator` | On a copy of `lvgl-rust/conf` with `LV_STDLIB_CUSTOM`: clippy and the `allocator` test with `allocator` and `heap`. | `ci.yml` lvgl-rust (test-allocator). |
| `miri` | With nightly Rust: the `lvgl-rust` library tests under Miri against the Rust model of LVGL, without features, with `heap`, with `growable-registry` and `free-observer`, the tests of `DrawTargetFlush` (`embedded-graphics`), and the `deferred-delete` queues on stand-in objects. | `ci.yml` lvgl-rust (miri). |
| `test-host-object-ids` | `views-only` with `host-object-ids` on `lvgl-rust/conf`: clippy, then the `host_object_ids` test, a host that defines `lvgl_rust_host_assign_id` and the four other OBJ_ID hooks and owns each object's `id` (the free hook runs for every deletion path). | `ci.yml` lvgl-rust (test-host-object-ids). |
| `test-deferred-delete` | `deferred-delete` with `LV_USE_PRIVATE_API=1`: clippy, the queue tests on stand-in objects (`--lib deferred_delete`), then the `deferred_delete` test, a host class against LVGL, with the registry and the free observer, and in views-only mode, with `host-object-ids` (the test defines the four other OBJ_ID hooks and `lvgl_rust_host_assign_id`) and without (the crate defines them). | `ci.yml` lvgl-rust (test-deferred-delete). |
| `loom` | `--cfg loom`, `LVGL_RUST_HANDLE_SLOTS=4`: the `protocol` tests of `lvgl-rust` in release, also with `growable-registry` and with `deferred-delete` (requests on other threads against the drain). | `ci.yml` lvgl-rust (loom). |
| `audit` | With clang 22.1.8: `lvgl-rust-gen audit`, rewriting `access.toml` and `events.toml`. | None (`audit-check` checks it) |
| `bump` | `lvgl-rust-gen bump`: rewrites `universe.txt`, reports hierarchy and stale table entries. | None (`audit-check` checks it) |
| `audit-check` | Clippy and tests of `lvgl-rust-gen` with `cli`, then `audit --check` and `bump --check`. | `ci.yml` Access audit. |
| `doc` | `cargo doc` of `lvgl-rust-sys` (no default features, then the default features with `shadcn-theme`, the `docs.rs` features) and `lvgl-rust` (default features, then the `docs.rs` features) in docs.rs mode (`DOCS_RS=1`, empty `DEP_LV_CONFIG_PATH`, `RUSTDOCFLAGS=-D warnings`). | `ci.yml` Docs (docs.rs mode). |
| `check` | `fmt`, `clippy`, `test-fast`, `clippy-safe`, `test-safe`, one after the other. Run it before you push. | - |

## Workflows

| Workflow | Trigger | Jobs |
| --- | --- | --- |
| `ci.yml` | Pushes to `main`, pull requests, manual dispatch. Concurrent runs of a ref are cancelled. `RUSTFLAGS=-D warnings`. | Format (`fmt`); Clippy (default, all features, bindgen only); Test (default, shadcn theme, color depth 32, color depth 8, no string functions); Access audit (`audit-check`); lvgl-rust (`clippy-safe`, `test-safe`, `test-external-classes`, `test-host-object-ids`, `test-deferred-delete`, `test-views-only`, `test-asan`, `test-allocator`, `test-matrix`, `test-compile-fail`, `example`, `miri`, `loom`); Cross (`cross-wasm32`, `cross-wasip1`, `cross-riscv32`, `size-gate`, `cross-arm`, after `mise bootstrap packages apply`); MSRV (`msrv`); Docs (`doc`); Package (`package`). |
| `coverage.yml` | Pushes to `main`, pull requests. | `coverage`, then uploads `coverage.lcov` to Codecov (`CODECOV_TOKEN`). |
| `pages.yml` | Pushes to `main` and pull requests that touch the browser demonstration, `lvgl-rust`, `lvgl-rust-sys`, `lvgl-rust-gen`, `mise.toml` or the workflow; manual dispatch. | Build (`web-demonstration`, uploads the site as a Pages artifact). Deploy publishes it with GitHub Pages on a push to `main` or a manual dispatch on `main`, only when the repository variable `PAGES_ENABLED` is `true`. [Run lvgl-rust in a browser](../how-to-guides/run-in-a-browser.md) lists the settings that the repository owner must change. |
| `release.yml` | Pushes to `main` (repository owner only). | validate (`test-fast`, `test-safe`, `package`); then release-plz `release` (publishes the crates, `CARGO_REGISTRY_TOKEN`) and `release-pr` (keeps the release pull request up to date), both with `DEP_LV_CONFIG_PATH` set to `lvgl-rust/conf`. `lvgl-rust-sys` and `lvgl-rust` share one version, with the vendored LVGL as build metadata ([versioning](versioning.md)). |
| `pr-title.yml` | Pull requests opened, edited, reopened or synchronised. | Checks that the title follows Conventional Commits: `feat`, `fix`, `perf`, `refactor`, `docs`, `test`, `ci`, `build`, `conf`, `chore`, `style` or `revert`, an optional `(scope)`, an optional `!`, then `: ` and a summary. release-plz builds the changelogs from these titles. |

Every compiling job installs the toolchain with `jdx/mise-action` and
restores the mbx cache with `jdx/mr-boxington-action`. The job saves the
cache only on pushes to `main`.
