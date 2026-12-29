# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.5.2+lvgl.9.6.1](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-sys-v0.5.1+lvgl.9.6.1...lvgl-rust-sys-v0.5.2+lvgl.9.6.1) - 2026-12-29

### Performance

- compile the C files of LVGL at the same time (#199)

## [0.5.1+lvgl.9.6.1](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-sys-v0.5.0+lvgl.9.6.1...lvgl-rust-sys-v0.5.1+lvgl.9.6.1) - 2026-12-26

### Miscellaneous

- bump the shadcn theme to 0.5.3 (#196)

## [0.5.0+lvgl.9.6.1](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-sys-v0.4.1+lvgl.9.6.0...lvgl-rust-sys-v0.5.0+lvgl.9.6.1) - 2026-12-23

### Added

- draw on an embedded-graphics DrawTarget (#180)

### Changed

- call the public lv_image_cache_drop from lvgl-rust (#156)

### Documentation

- point the dependency snippets at the crates.io releases (#154)
- rewrite the READMEs in simplified technical English (#161)
- correct facts in the documentation (#168)
- build the optional features on docs.rs (#186)

### Miscellaneous

- bump LVGL to 9.6.1 (#152)
- bump the shadcn theme to 0.5.2 (#194)
- set the version to 0.5.0 for LVGL 9.6.1 (#195)

## [0.4.1+lvgl.9.6.0](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-sys-v0.4.0+lvgl.9.6.0...lvgl-rust-sys-v0.4.1+lvgl.9.6.0) - 2026-12-17

### Miscellaneous

- lower the minimum Rust version to 1.85 (#150)

## [0.4.0+lvgl.9.6.0](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-sys-v0.3.2+lvgl.9.6.0...lvgl-rust-sys-v0.4.0+lvgl.9.6.0) - 2026-12-08

### Added

- observe display events with Display::on (#128)
- define widget classes in Rust with custom_class! (#138)
- select the software draw formats and the blend optimization level (#149)

### Miscellaneous

- bump the shadcn theme to 0.5.1 (#124)

## [0.3.2+lvgl.9.6.0](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-sys-v0.3.1+lvgl.9.6.0...lvgl-rust-sys-v0.3.2+lvgl.9.6.0) - 2026-11-28

### Fixed

- pass -mlongcalls on Xtensa targets (#111)

## [0.3.1+lvgl.9.6.0](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-sys-v0.3.0+lvgl.9.6.0...lvgl-rust-sys-v0.3.1+lvgl.9.6.0) - 2026-11-21

### Fixed

- match Rust calling conventions on RISC-V (#108)

## [0.3.0+lvgl.9.6.0](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-sys-v0.2.0+lvgl.9.6.0...lvgl-rust-sys-v0.3.0+lvgl.9.6.0) - 2026-11-19

### Fixed

- protect externally owned LVGL objects (#96)
- generate wasm32-unknown-unknown bindings freestanding (#106)
- regenerate the bindings when bindgen's clang environment changes (#107)

### Miscellaneous

- [**breaking**] bump lvgl_theme_shadcn to v0.5.0 (#105)

## [0.1.2+lvgl.9.6.0](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-sys-v0.1.1...lvgl-rust-sys-v0.1.2+lvgl.9.6.0) - 2026-11-04

### Miscellaneous

- name the vendored LVGL in the crate versions (#89)

## [0.1.1](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-sys-v0.1.0...lvgl-rust-sys-v0.1.1) - 2026-11-01

### Fixed

- ship the shadcn theme in the lvgl-rust-sys package (#73)

## [0.1.0](https://github.com/AlixANNERAUD/lvgl_rust/releases/tag/lvgl-rust-sys-v0.1.0) - 2026-10-27

### Added

- export bindings path and link status, add private-state shims
- event handlers and posted work
- calls on two objects, the keyboard-textarea relation
- shims for the hit test parameter
- display geometry setters, button input devices, boxed drivers (#60)

### Documentation

- Diataxis documentation, overhead measurements and rewritten READMEs (#69)

### Fixed

- build for riscv32imc and wasm32-unknown-unknown

### Miscellaneous

- turn the repository into a workspace
- move to the 2024 edition
- check the minimum Rust version
- point links at the renamed repository
- release with release-plz, coverage with Codecov
- rename the package to lvgl-rust-sys, update repository links
- wasm32-wasip1 with wasi-sdk, tests and desktop example under wasmtime
