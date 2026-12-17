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

sed -E \
  -e 's/^#define LV_FONT_MONTSERRAT_(16|20|28|40) +0/#define LV_FONT_MONTSERRAT_\1 1/' \
  -e 's/^( *#define LV_THEME_DEFAULT_DARK) +0/\1 1/' \
  lvgl-rust/conf/lv_conf.h > "$work/conf/lv_conf.h"

DEP_LV_CONFIG_PATH="$PWD/$work/conf" CARGO_TARGET_DIR="$PWD/$work/target" \
  cargo run -q --manifest-path "$here/Cargo.toml" -- "$here/demonstration.gif" "$@"
ls -l "$here/demonstration.gif"
