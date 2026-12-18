# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.3.3](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-gen-v0.3.2...lvgl-rust-gen-v0.3.3) - 2026-12-18

### Added

- draw on an embedded-graphics DrawTarget (#180)

### Changed

- rely on LVGL 9.6.1 to repoint the dropdown list label (#155)

### Documentation

- rewrite the READMEs in simplified technical English (#161)
- point LVGL line citations at 9.6.1 (#169)

### Fixed

- give CREATE the reason LVGL 9.6.1 supports (#171)

## [0.3.2](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-gen-v0.3.1...lvgl-rust-gen-v0.3.2) - 2026-12-17

### Miscellaneous

- bump LVGL to 9.6.1 (#152)

## [0.3.1](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-gen-v0.3.0...lvgl-rust-gen-v0.3.1) - 2026-12-17

### Miscellaneous

- lower the minimum Rust version to 1.85 (#150)

## [0.3.0](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-gen-v0.2.0...lvgl-rust-gen-v0.3.0) - 2026-12-08

### Added

- inspect input devices and group membership (#120)
- record which event codes reach display handlers (#125)
- observe display events with Display::on (#128)
- define widget classes in Rust with custom_class! (#138)
- prove plain widget creation in the access audit (#141)
- derive custom classes from generated widgets (#142)
- give custom classes per-object state (#143)

### Fixed

- [**breaking**] refuse user flag bits of 4 or more (#119)
- [**breaking**] remove ImagebuttonState::NUM (#122)
- [**breaking**] refuse palettes and levels outside LVGL's tables (#121)
- hide objects under construction from handlers (#133)

## [0.2.0](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-gen-v0.1.1...lvgl-rust-gen-v0.2.0) - 2026-11-19

### Added

- [**breaking**] views-only feature and host-owned object ids (#95)

### Fixed

- protect externally owned LVGL objects (#96)

## [0.1.1](https://github.com/AlixANNERAUD/lvgl_rust/compare/lvgl-rust-gen-v0.1.0...lvgl-rust-gen-v0.1.1) - 2026-11-14

### Added

- growable owner-scoped handles and a free observer (#91)

## [0.1.0](https://github.com/AlixANNERAUD/lvgl_rust/releases/tag/lvgl-rust-gen-v0.1.0) - 2026-10-27

### Added

- generate safe wrappers from the bindings
- derive the access table from a call graph of LVGL
- generate out parameters, keep style selectors as values
- enforce composite part tables, classify parameters
- typed styles, constant styles and fonts
- copy-out text getters, label text from str and integers
- retained data: images, button maps, gradients, transitions
- lvgl-rust-gen bump
- event handlers and posted work
- subjects, observers and bindings
- calls on two objects, the keyboard-textarea relation
- display and input drivers
- focus groups
- held-region analysis and events.toml in the access audit
- generate the handler mask and sendable event codes from events.toml
- object-aware access audit, 17 setters become shared (#54)
- shims for the hit test parameter
- generate the restricted handler mask and query codes
- audit the hit test shims
- keyboard layouts, grid templates and scale labels
- defmt and debug-counters diagnostic features
- display geometry setters, button input devices, boxed drivers (#60)

### Documentation

- Diataxis documentation, overhead measurements and rewritten READMEs (#69)

### Fixed

- check creation and reordering, protect message box header buttons
- close holes found by the M4 handler review
- creating objects needs exclusive access (#66)

### Miscellaneous

- turn the repository into a workspace
- release with release-plz, coverage with Codecov
- fix the release, Miri and coverage jobs on main
- rename the package to lvgl-rust-sys, update repository links

### Other

- Merge the held-region audit into the stack
