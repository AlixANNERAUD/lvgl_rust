#!/usr/bin/env bash
# Checks that views-only mode refuses a configuration without OBJ_ID hooks
# (`lvgl-rust-sys/conf`: LV_USE_OBJ_ID 0), with a message that says what to
# add to lv_conf.h, with and without `host-object-ids`. Run by
# `mise run test-views-only`.
set -uo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
export DEP_LV_CONFIG_PATH=$root/lvgl-rust-sys/conf LVGL_RUST_HANDLE_SLOTS=0
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$root/target/views-only}-refusal

for features in "" "--features host-object-ids"; do
    # shellcheck disable=SC2086
    if output=$(cargo check -q -p lvgl-rust $features 2>&1); then
        echo "views-only mode built without OBJ_ID hooks (${features:-no features})" >&2
        exit 1
    fi
    for text in "#define LV_USE_OBJ_ID 1" "#define LV_OBJ_ID_AUTO_ASSIGN 1" "#define LV_USE_OBJ_ID_BUILTIN 0"; do
        grep -qF -- "$text" <<<"$output" || {
            echo "the refusal (${features:-no features}) does not say: $text" >&2
            echo "$output" >&2
            exit 1
        }
    done
done
echo "views-only mode without OBJ_ID hooks is refused"
