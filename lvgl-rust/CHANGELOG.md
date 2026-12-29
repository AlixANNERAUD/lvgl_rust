# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]
# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.5.0+lvgl.9.6.1](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-v0.4.1+lvgl.9.6.0...lvgl-rust-v0.5.0+lvgl.9.6.1) - 2026-12-23

### Added

- describe the flushed pixels in FlushRequest (#173)
- let a Flush driver refuse color formats (#174)
- give access to the driver of a DisplayCell (#176)
- convert LVGL pixels to embedded-graphics colors (#178)
- draw on an embedded-graphics DrawTarget (#180)
- rotate the pixels in the embedded-graphics adapter (#181)

### Changed

- rely on LVGL 9.6.1 to repoint the dropdown list label (#155)
- call the public lv_image_cache_drop from lvgl-rust (#156)

### Documentation

- point the dependency snippets at the crates.io releases (#154)
- rewrite the READMEs in simplified technical English (#161)
- correct facts in the documentation (#168)
- point LVGL line citations at 9.6.1 (#169)
- update the DRAW_TASK_ADDED examples for LVGL 9.6.1 (#172)
- draw LVGL on embedded-graphics displays (#183)
- clarify rotation, failure counts and byte swap (#184)
- build the optional features on docs.rs (#186)
- regenerate the overhead measurements on main (#188)
- forbid sessions in the tick source and color filters by contract (#189)

### Fixed

- keep the palette of indexed formats in partial flushes (#166)
- say that a free observer keeps set_free_observer busy (#170)
- refuse sessions inside a display flush (#175)
- free the slot of a boxed timer before its closure drops (#177)
- enter a callback level in every callback that runs application code (#179)
- mark the size gate dependency as used on the host (#187)

### Miscellaneous

- bump LVGL to 9.6.1 (#152)
- measure the embedded-graphics adapter (#182)
- check the size hint of the embedded-graphics walk (#185)
- set the version to 0.5.0 for LVGL 9.6.1 (#195)

## [0.4.1+lvgl.9.6.0](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-v0.4.0+lvgl.9.6.0...lvgl-rust-v0.4.1+lvgl.9.6.0) - 2026-12-17

### Miscellaneous

- lower the minimum Rust version to 1.85 (#150)

## [0.4.0+lvgl.9.6.0](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-v0.3.2+lvgl.9.6.0...lvgl-rust-v0.4.0+lvgl.9.6.0) - 2026-12-08

### Added

- inspect input devices and group membership (#120)
- add input scopes that lend keypads and encoders to a group (#123)
- record which event codes reach display handlers (#125)
- observe display events with Display::on (#128)
- add Display::on_boxed for display handlers with state (#129)
- track widgets created on a display (#130)
- define widget classes in Rust with custom_class! (#138)
- derive custom classes from generated widgets (#142)
- give custom classes per-object state (#143)
- allow custom class states aligned past the heap alignment (#144)
- give custom classes an event callback (#146)
- give custom classes a draw function (#148)
- select the software draw formats and the blend optimization level (#149)

### Documentation

- document and test the object flag methods (#118)
- name the migration guide by its subject in the changelog (#126)
- regenerate the overhead measurements (#135)
- regenerate the overhead measurements after the system layer change (#137)
- regenerate the overhead measurements after custom classes (#140)

### Fixed

- [**breaking**] refuse user flag bits of 4 or more (#119)
- [**breaking**] remove ImagebuttonState::NUM (#122)
- [**breaking**] refuse palettes and levels outside LVGL's tables (#121)
- hide objects under construction from handlers (#133)
- [**breaking**] require OBJ_ID hooks in views-only mode (#134)
- [**breaking**] close the system layer to structural changes from safe code (#136)

### Miscellaneous

- check theme inheritance, closed parents and raw subclasses of custom classes (#139)
- cover the drop of custom class states (#145)
- cover the custom class event callback in deletions and depth limits (#147)
# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.3.0+lvgl.9.6.0](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-v0.2.0+lvgl.9.6.0...lvgl-rust-v0.3.0+lvgl.9.6.0) - 2026-11-19

### Added

- [**breaking**] views-only feature and host-owned object ids (#95)
- delete host objects later without the registry (#104). The `deferred-delete` feature: `DeferredClass` and `DeferredLink` queue objects of host classes for deletion from any thread, without a session or the registry, and the drain deletes them (`request_delete`, `forget` from the class destructor, `delete_now`). One pointer per object, four per class, 5 to 8 B of `.bss`; the binary provides a `critical-section` implementation.

### Fixed

- protect externally owned LVGL objects (#96)

## [0.2.0+lvgl.9.6.0](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-v0.1.2+lvgl.9.6.0...lvgl-rust-v0.2.0+lvgl.9.6.0) - 2026-11-14

### Added

- growable owner-scoped handles and a free observer (#91)

### Changed

- leave client ownership to the host (#94)

## [0.1.2+lvgl.9.6.0](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-v0.1.1...lvgl-rust-v0.1.2+lvgl.9.6.0) - 2026-11-04

### Miscellaneous

- name the vendored LVGL in the crate versions (#89)

## [0.1.1](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-v0.1.0...lvgl-rust-v0.1.1) - 2026-11-01

### Added

- opt-in growable handle registry (#71)

## [0.1.0](https://github.com/AlixANNERAUD/lvgl_rust/releases/tag/lvgl-rust-v0.1.0) - 2026-10-27

### Added

- add the safe core of lvgl-rust
- generate safe wrappers from the bindings
- derive the access table from a call graph of LVGL
- enforce composite part tables, classify parameters
- typed styles, constant styles and fonts
- copy-out text getters, label text from str and integers
- retained data: images, button maps, gradients, transitions
- event handlers and posted work
- timers
- animations
- subjects, observers and bindings
- calls on two objects, the keyboard-textarea relation
- the Component trait
- display and input drivers
- focus groups
- async event queues
- closures on LVGL's heap
- held-region analysis and events.toml in the access audit
- generate the handler mask and sendable event codes from events.toml
- LVGL's heap from a Rust allocator
- formatted label text, Display for Error
- a desktop example, migration notes from the raw bindings
- object-aware access audit, 17 setters become shared (#54)
- restricted handlers for query and draw codes
- keyboard layouts, grid templates and scale labels
- defmt and debug-counters diagnostic features
- display geometry setters, button input devices, boxed drivers (#60)
- owned image sources and event queues; fix a use-after-free in on_boxed (#61)

### Documentation

- clarify enter_callback in restricted handlers
- retained keyboard layouts, grid templates and scale labels
- Diataxis documentation, overhead measurements and rewritten READMEs (#69)

### Fixed

- close soundness gaps found in review of the safe core
- check creation and reordering, protect message box header buttons
- close holes found by the M4 handler review
- forbid 'static guards in the LvglAccess contract
- name draw task opacity accessors in full, correct handler examples
- keep panic-catching retained tests off targets where panics abort
- creating objects needs exclusive access (#66)
- repair CI on main after the #61 and #66 merges (#67)

### Miscellaneous

- turn the repository into a workspace
- format the safe core
- gate lvgl-rust's footprint on thumbv6m and riscv32imc, run ASan
- delete open dropdowns and closed message boxes under ASan
- release with release-plz, coverage with Codecov
- rename the package to lvgl-rust-sys, update repository links
- configuration matrix and Cortex-M firmware builds
- restricted handlers refuse codes outside their tier
- restricted handlers block sessions when none is active
- cover every counted drain path, and the counters in views-only mode
- run the lvgl-rust suite on targets without threads or unwinding
- wasm32-wasip1 with wasi-sdk, tests and desktop example under wasmtime
- keep the button map bounds checks running where panics abort
- compile-fail suite for lvgl-rust's ownership and access rules (#63)

### Other

- Merge the held-region audit into the stack
