#!/usr/bin/env bash
# Size gate for lvgl-rust: builds the firmware in this directory for an
# embedded target and checks the crate's footprint in the linked image.
#
#   gate.sh <target> <slots> <text budget in bytes> [firmware features: defmt, debug-counters, growable-registry, deferred-delete, display, embedded-graphics]
#
# Checks: the registry static is 8·N + 24 bytes in .bss (8 bytes with N = 0;
# 4·(16 − log2 N) + 8 more with growable-registry, whose firmware brings a
# bump allocator),
# and the `post` queue 8·P + 4 bytes (none with P = 0,
# LVGL_RUST_POST_SLOTS, default 4), plus the 8 bytes of counters with
# `debug-counters` (and nothing else from them without it), plus the chain
# head with `deferred-delete` (a pointer and a flag, 5 to 8 bytes, and none
# without it), plus the construction log (36 bytes, with every N), plus the
# head of the list of custom class descriptors (one pointer, with every N);
# the crate has no .data; no core::fmt or panic code is linked; the five
# OBJ_ID hooks are defined with every N (views-only mode too); the crate's
# code fits the budget. The C toolchain comes from the `size-gate` mise task.
#
# It also prints the whole firmware's sizes (LVGL included), and with
# SIZE_GATE_REPORT set to a file appends one tab-separated line there:
# target, slots, features, crate .bss, .data and code, budget, firmware
# text, data and bss (`size`, Berkeley format), registry, post queue and
# counters bytes (read by `mise run overhead`).
set -euo pipefail

target=$1
slots=$2
budget=$3
features=${4:-}
root=$(cd "$(dirname "$0")/../.." && pwd)

conf=$root/lvgl-rust/conf # OBJ_ID hooks, needed with N = 0 too
dir=$root/target/size-gate/n$slots
feature_args=()
if [ -n "$features" ]; then
    dir=$dir-${features//,/-}
    feature_args=(--features "$features") # forwarded by the firmware's Cargo.toml
fi
DEP_LV_CONFIG_PATH=$conf LVGL_RUST_HANDLE_SLOTS=$slots CARGO_TARGET_DIR=$dir \
    cargo build --quiet -p lvgl-rust-size-gate --profile size --target "$target" "${feature_args[@]}"
elf=$dir/$target/size/lvgl-rust-size-gate

case $target in
thumb*) nm=arm-none-eabi-nm size_tool=arm-none-eabi-size ;;
riscv*) nm=riscv64-unknown-elf-nm size_tool=riscv64-unknown-elf-size ;;
*) echo "unsupported target $target" >&2 && exit 2 ;;
esac

label="$target, N = $slots${features:+, $features}"
fail() {
    echo "size gate ($label): $*" >&2
    exit 1
}

hooks='lv_obj_assign_id|lv_obj_free_id|lv_obj_set_id|lv_obj_id_compare|lv_obj_stringify_id'
# "address size type name", sized symbols only, one line per address.
symbols=$("$nm" -S -C "$elf" | awk 'NF >= 4' | sort -u -k1,1)
# Which symbols are the crate's code. Crate code is:
#   - a symbol whose name starts with `lvgl_rust::` or `<lvgl_rust::`;
#   - the OBJ_ID hooks (C functions);
#   - `<X as lvgl_rust::Trait>::method` where `X` is not a type of the
#     firmware (`lvgl_rust_size_gate::`). This is the crate's impl of its own
#     trait for a foreign type, for example `fill` of `TargetColor` for
#     `Rgb565`, instantiated for the firmware's target;
#   - `<lvgl_rust_size_gate::X as lvgl_rust::Trait>::method` where the
#     firmware does not write `method` itself. This is a default method of a
#     crate trait, instantiated for a firmware type (`accepts_format` of
#     `Flush`): the instantiation is the crate's cost.
# The methods that the firmware writes for the crate's traits are firmware
# code and stay out: list them in `firmware_methods` (space separated), or the
# gate counts them as crate code and fails on its budget.
# The firmware's impls of foreign traits (`<Null as DrawTarget>::...`) and its
# own functions are never counted, whatever they instantiate.
firmware_methods='flush'
crate=$(awk -v hooks="^($hooks)$" -v methods=" $firmware_methods " '
    {
        name = $0
        sub(/^[^ ]+ [^ ]+ [^ ]+ /, "", name)
        if (name ~ /^<?lvgl_rust::/ || name ~ hooks) { print; next }
        if (name !~ /^<.* as lvgl_rust::/) next
        owner = substr(name, 2)
        sub(/ as lvgl_rust::.*/, "", owner)
        if (owner !~ /^lvgl_rust_size_gate::/) { print; next }
        method = name
        sub(/^<[^>]* as lvgl_rust::[^>]*>::/, "", method)
        sub(/[:<(].*/, "", method)
        if (index(methods, " " method " ") == 0) print
    }' <<<"$symbols")

if [ "$slots" = 0 ]; then expected_reg=8; else expected_reg=$((8 * slots + 24)); fi
# growable-registry: a 4-byte pointer per possible chunk (16 - log2 N) and
# an 8-byte sentinel slot; no effect in views-only mode.
if [ "$slots" != 0 ] && [[ ",$features," == *,growable-registry,* ]]; then
    log2=0
    while [ $((1 << log2)) -lt "$slots" ]; do log2=$((log2 + 1)); done
    expected_reg=$((expected_reg + 4 * (16 - log2) + 8))
fi
reg=$(grep -E ' lvgl_rust::base::registry::REG$' <<<"$symbols" || fail "registry static not found")
reg_size=$((16#$(awk '{print $2}' <<<"$reg")))
reg_type=$(awk '{print $3}' <<<"$reg")
[ "$reg_size" = "$expected_reg" ] || fail "registry is $reg_size B, expected $expected_reg B"
[[ $reg_type =~ ^[bB]$ ]] || fail "registry is in section type '$reg_type', expected .bss"

data=$(awk '$3 ~ /^[dD]$/' <<<"$crate")
[ -z "$data" ] || fail "crate data in .data: $data"

post_slots=${LVGL_RUST_POST_SLOTS:-4}
if [ "$post_slots" = 0 ]; then expected_post=0; else expected_post=$((8 * post_slots + 4)); fi
counters=$(grep -E ' lvgl_rust::counters::enabled::COUNTERS$' <<<"$symbols" || true)
if [[ ",$features," == *,debug-counters,* ]]; then
    expected_counters=8
    [ -n "$counters" ] || fail "debug counters not found"
    counters_size=$((16#$(awk '{print $2}' <<<"$counters")))
    [ "$counters_size" = 8 ] || fail "debug counters are $counters_size B, expected 8 B"
else
    expected_counters=0
    [ -z "$counters" ] || fail "debug counters linked without debug-counters"
fi
# The chain head is a pointer and a flag: 8 B, or 5 B when LLVM splits it
# into one global per field.
chain=$(grep -E ' lvgl_rust::base::deferred_delete::CHAIN$' <<<"$symbols" || true)
if [[ ",$features," == *,deferred-delete,* ]]; then
    [ -n "$chain" ] || fail "deferred deletion chain not found"
    expected_chain=0
    while read -r _ size _ _; do expected_chain=$((expected_chain + 16#$size)); done <<<"$chain"
    [ "$expected_chain" -ge 5 ] && [ "$expected_chain" -le 8 ] ||
        fail "deferred deletion chain is $expected_chain B, expected 5 to 8 B"
else
    expected_chain=0
    [ -z "$chain" ] || fail "deferred deletion chain linked without deferred-delete"
fi
# The construction log: 8 object pointers and a state byte. Every mode has
# it: the crate's `lv_obj_assign_id` records the constructions.
construction=$(grep -E ' lvgl_rust::base::construction::LOG$' <<<"$symbols" || true)
expected_log=36
[ -n "$construction" ] || fail "construction log not found"
log_size=$((16#$(awk '{print $2}' <<<"$construction")))
[ "$log_size" = "$expected_log" ] || fail "construction log is $log_size B, expected $expected_log B"
# The head of the list of written custom class descriptors: one pointer.
# The structural checks read it in every mode.
classes=$(grep -E ' lvgl_rust::custom_class::LIST$' <<<"$symbols" || true)
expected_classes=4
[ -n "$classes" ] || fail "custom class list not found"
classes_size=$((16#$(awk '{print $2}' <<<"$classes")))
[ "$classes_size" = "$expected_classes" ] || fail "custom class list is $classes_size B, expected $expected_classes B"
expected_bss=$((expected_reg + expected_post + expected_counters + expected_chain + expected_log + expected_classes))
bss=0
while read -r _ size _ _; do bss=$((bss + 16#$size)); done < <(awk '$3 ~ /^[bB]$/' <<<"$crate")
[ "$bss" = "$expected_bss" ] || fail "crate .bss is $bss B, expected $expected_bss B (registry $expected_reg, post queue $expected_post, counters $expected_counters, chain $expected_chain, construction log $expected_log, custom class list $expected_classes)"

panics=$("$nm" -C "$elf" | grep -E 'core::fmt|core::panicking|unwrap_failed' || true)
[ -z "$panics" ] || fail "formatting or panic code linked: $panics"

defined_hooks=$(grep -cE " [tT] ($hooks)$" <<<"$symbols" || true)
[ "$defined_hooks" = 5 ] || fail "$defined_hooks of the 5 OBJ_ID hooks are defined"

text=0
while read -r _ size _ _; do text=$((text + 16#$size)); done < <(awk '$3 ~ /^[tTrR]$/' <<<"$crate")
echo "size gate ($label): .bss $bss B, .data 0 B, code $text B (budget $budget B)"
read -r fw_text fw_data fw_bss _ < <("$size_tool" "$elf" | awk 'NR == 2')
echo "size gate ($label): firmware text $fw_text B, data $fw_data B, bss $fw_bss B (LVGL included)"
if [ -n "${SIZE_GATE_REPORT:-}" ]; then
    printf '%s\t%s\t%s\t%s\t0\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$target" "$slots" "${features:--}" \
        "$bss" "$text" "$budget" "$fw_text" "$fw_data" "$fw_bss" "$expected_reg" "$expected_post" \
        "$expected_counters" >>"$SIZE_GATE_REPORT"
fi
[ "$text" -le "$budget" ] || fail "code is $text B, over the $budget B budget"
