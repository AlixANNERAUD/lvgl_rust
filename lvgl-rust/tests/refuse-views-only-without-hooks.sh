#!/usr/bin/env bash
# Checks that views-only mode refuses a configuration that does not give it
# the OBJ_ID hooks, with a message that says what to add to lv_conf.h:
#
# - `lvgl-rust-sys/conf` (LV_USE_OBJ_ID 0), with and without
#   `host-object-ids`;
# - a copy of `lvgl-rust/conf` with LV_USE_OBJ_ID_BUILTIN 1 (LVGL would
#   define the hooks itself);
# - a copy of it with LV_OBJ_ID_AUTO_ASSIGN 0 (LVGL would never call them).
#
# Each configuration compiles LVGL once (`cargo check` runs the build
# script), so the two copies are tried without features: the check does
# not depend on them. Run by `mise run test-views-only`.
set -uo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
export LVGL_RUST_HANDLE_SLOTS=0
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$root/target/views-only}-refusal
case $CARGO_TARGET_DIR in /*) ;; *) CARGO_TARGET_DIR=$root/$CARGO_TARGET_DIR ;; esac
# A fixed path, so the build cache can reuse the LVGL builds of the copies
# (their -I path and DEP_LV_CONFIG_PATH must not change between runs).
scratch=$CARGO_TARGET_DIR/configurations

# refuse <label> <configuration directory> [cargo feature arguments]
refuse() {
    local label=$1 directory=$2
    shift 2
    if output=$(DEP_LV_CONFIG_PATH=$directory cargo check -q -p lvgl-rust "$@" 2>&1); then
        echo "views-only mode was built with: $label" >&2
        exit 1
    fi
    for text in "#define LV_USE_OBJ_ID 1" "#define LV_OBJ_ID_AUTO_ASSIGN 1" "#define LV_USE_OBJ_ID_BUILTIN 0"; do
        grep -qF -- "$text" <<<"$output" || {
            echo "the refusal ($label) does not say: $text" >&2
            echo "$output" >&2
            exit 1
        }
    done
}

refuse "no OBJ_ID hooks" "$root/lvgl-rust-sys/conf"
refuse "no OBJ_ID hooks, host-object-ids" "$root/lvgl-rust-sys/conf" --features host-object-ids

mkdir -p "$scratch/builtin" "$scratch/no-auto-assign"
sed 's/^#define LV_USE_OBJ_ID_BUILTIN 0/#define LV_USE_OBJ_ID_BUILTIN 1/' \
    "$root/lvgl-rust/conf/lv_conf.h" >"$scratch/builtin/lv_conf.h"
sed 's/^#define LV_OBJ_ID_AUTO_ASSIGN 1/#define LV_OBJ_ID_AUTO_ASSIGN 0/' \
    "$root/lvgl-rust/conf/lv_conf.h" >"$scratch/no-auto-assign/lv_conf.h"
for directory in builtin no-auto-assign; do
    if cmp -s "$root/lvgl-rust/conf/lv_conf.h" "$scratch/$directory/lv_conf.h"; then
        echo "the $directory configuration equals lvgl-rust/conf: fix the script" >&2
        exit 1
    fi
done
refuse "LV_USE_OBJ_ID_BUILTIN 1" "$scratch/builtin"
refuse "LV_OBJ_ID_AUTO_ASSIGN 0" "$scratch/no-auto-assign"
echo "views-only mode without OBJ_ID hooks is refused"
