#!/bin/sh
# Builds the browser demonstration: the WebAssembly module and the page.
# Run through `mise run web-demonstration` from the repository root.
#
# The module is the panel of the README, compiled for
# `wasm32-unknown-unknown`. It needs clang with the wasm32 target, as
# `mise run cross-wasm32` does. The configuration of LVGL comes from
# assets/configure-panel.sh, which the GIF renderer
# (assets/demonstration/render.sh) uses too.
#
# An optional argument names the output directory. The default is
# target/web-demonstration/site. Serve the directory with any static file
# server, for example `python3 -m http.server --directory <directory>`.
set -eu

here=assets/web-demonstration
work=target/web-demonstration
site=${1:-$work/site}
mkdir -p "$site"

sh assets/configure-panel.sh "$work/conf"

DEP_LV_CONFIG_PATH="$PWD/$work/conf" CARGO_TARGET_DIR="$PWD/$work/target" \
  cargo build -q --release --target wasm32-unknown-unknown \
  --manifest-path "$here/Cargo.toml"

cp "$work/target/wasm32-unknown-unknown/release/web_demonstration.wasm" "$site/"
cp "$here/index.html" "$site/"
ls -l "$site"
