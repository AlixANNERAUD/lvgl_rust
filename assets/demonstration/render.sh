#!/bin/sh
# Renders demonstration.gif, the animation at the top of the README. Run
# through `mise run demonstration` from the repository root.
#
# The animation is real LVGL output: `src/main.rs` builds a panel with
# lvgl-rust (dark theme, larger Montserrat fonts), moves a scripted pointer
# device over it, and writes the display buffer after each timer period as a
# frame of the GIF file. No external tool is needed.
#
# An optional argument names a directory that receives each distinct frame
# as a PNG file, to inspect the animation.
set -eu

here=assets/demonstration
work=target/demonstration
mkdir -p "$work/conf"

sh assets/configure-panel.sh "$work/conf"

DEP_LV_CONFIG_PATH="$PWD/$work/conf" CARGO_TARGET_DIR="$PWD/$work/target" \
  cargo run -q --manifest-path "$here/Cargo.toml" -- "$here/demonstration.gif" "$@"
ls -l "$here/demonstration.gif"
