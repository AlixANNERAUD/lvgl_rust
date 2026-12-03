//! Checks that the `lvgl-rust-sys` build can host the safe layer, writes the
//! build-time configuration (`$OUT_DIR/config.rs`) and generates the
//! wrappers (`$OUT_DIR/gen.rs`, `$OUT_DIR/coverage.txt`) from this build's
//! bindings.

use std::{
    env,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

const SLOTS_VAR: &str = "LVGL_RUST_HANDLE_SLOTS";
const DEPTH_VAR: &str = "LVGL_RUST_MAX_CALLBACK_DEPTH";
const DEFAULT_SLOTS: u32 = 32;
const MAX_SLOTS: u32 = 32_768;
const DEFAULT_DEPTH: u32 = 16;
const POST_VAR: &str = "LVGL_RUST_POST_SLOTS";
const DEFAULT_POST: u32 = 4;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(lvgl_rust_views_only)");
    println!("cargo::rustc-check-cfg=cfg(lvgl_rust_docs)");
    println!("cargo::rustc-check-cfg=cfg(lvgl_rust_growable)");
    println!("cargo::rustc-check-cfg=cfg(lvgl_rust_free_observer)");
    println!("cargo::rustc-check-cfg=cfg(lvgl_rust_host_hooks)");

    let mut errors = Vec::new();
    let slots = match handle_slots(env_var(SLOTS_VAR).as_deref()) {
        Ok(slots) => slots,
        Err(error) => {
            errors.push(error);
            DEFAULT_SLOTS
        }
    };
    let depth = match callback_depth(env_var(DEPTH_VAR).as_deref()) {
        Ok(depth) => depth,
        Err(error) => {
            errors.push(error);
            DEFAULT_DEPTH
        }
    };
    let post = match post_slots(env_var(POST_VAR).as_deref()) {
        Ok(post) => post,
        Err(error) => {
            errors.push(error);
            DEFAULT_POST
        }
    };
    // The `views-only` feature is `LVGL_RUST_HANDLE_SLOTS=0` for a dependent
    // crate that cannot set the environment of its own build.
    let slots = if env::var_os("CARGO_FEATURE_VIEWS_ONLY").is_some() {
        0
    } else {
        slots
    };
    // Views-only mode with this feature: the application defines the five
    // OBJ_ID hooks, instead of the crate.
    let host_hooks = env::var_os("CARGO_FEATURE_HOST_OBJECT_IDS").is_some();
    if slots == 0 {
        println!("cargo::rustc-cfg=lvgl_rust_views_only");
        if host_hooks {
            println!("cargo::rustc-cfg=lvgl_rust_host_hooks");
        }
    } else {
        if env::var_os("CARGO_FEATURE_GROWABLE_REGISTRY").is_some() {
            // Views-only mode has no registry to grow: the feature does
            // nothing there, so a dependency enabling it cannot break such a
            // build.
            println!("cargo::rustc-cfg=lvgl_rust_growable");
        }
        // Likewise, the free observer watches tracked objects: nothing to
        // watch without a registry.
        if env::var_os("CARGO_FEATURE_FREE_OBSERVER").is_some() {
            println!("cargo::rustc-cfg=lvgl_rust_free_observer");
        }
    }
    // For dependents' build scripts: `DEP_LVGL_RUST_HANDLE_SLOTS`.
    println!("cargo::metadata=HANDLE_SLOTS={slots}");

    // docs.rs builds `lvgl-rust-sys` with its own configuration (OBJ_ID off)
    // and links nothing: document the API, skip the checks.
    if env_var("DOCS_RS").is_some() {
        println!("cargo::rustc-cfg=lvgl_rust_docs");
    } else {
        if env_var("DEP_LVGL_RUST_SYS_LINKED").as_deref() != Some("1") {
            errors.push(
                "lvgl-rust needs the C library: enable the `build-lvgl` feature of lvgl-rust-sys"
                    .to_owned(),
            );
        }
        let bindings = env_var("DEP_LVGL_RUST_SYS_BINDINGS")
            .expect("lvgl_rust_sys did not export DEP_LVGL_RUST_SYS_BINDINGS");
        println!("cargo::rerun-if-changed={bindings}");
        let bindings = fs::read_to_string(&bindings)
            .unwrap_or_else(|error| panic!("Cannot read {bindings}: {error}"));
        // rustfmt may be missing: compare the bindings without whitespace.
        let compact: String = bindings.chars().filter(|c| !c.is_whitespace()).collect();
        if env::var_os("CARGO_FEATURE_ALLOCATOR").is_some()
            && constant(&compact, "LV_USE_STDLIB_MALLOC") != constant(&compact, "LV_STDLIB_CUSTOM")
        {
            errors.push(
                "the `allocator` feature needs `#define LV_USE_STDLIB_MALLOC LV_STDLIB_CUSTOM` in lv_conf.h"
                    .to_owned(),
            );
        }
        // Both modes need the hooks: they tell the crate which objects are
        // under construction. Only the definition differs.
        errors.extend(check_obj_id(&compact, slots == 0 && host_hooks));
    }

    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    generate(&out);

    let mut config = String::new();
    writeln!(config, "pub(crate) const HANDLE_SLOTS: usize = {slots};").unwrap();
    writeln!(config, "pub(crate) const MAX_CALLBACK_DEPTH: u8 = {depth};").unwrap();
    writeln!(config, "pub(crate) const POST_SLOTS: usize = {post};").unwrap();
    for error in errors {
        writeln!(config, "compile_error!({error:?});").unwrap();
    }
    fs::write(out.join("config.rs"), config).unwrap();
}

/// Runs `lvgl-rust-gen` on this build's bindings and headers.
fn generate(out: &Path) {
    let bindings = env_var("DEP_LVGL_RUST_SYS_BINDINGS")
        .expect("lvgl_rust_sys did not export DEP_LVGL_RUST_SYS_BINDINGS");
    // LVGL's public headers (`lvgl/include`) and the shims carry the docs.
    let header_dirs = env_var("DEP_LVGL_RUST_SYS_INCLUDE_PATHS")
        .unwrap_or_default()
        .split(';')
        .map(PathBuf::from)
        .filter(|p| p.ends_with("include") || p.ends_with("shims"))
        .collect();
    let config = lvgl_rust_gen::Config {
        bindings: PathBuf::from(bindings),
        header_dirs,
        tables_root: lvgl_rust_gen::tables_root(),
        strict: env_var("LVGL_RUST_GEN_STRICT").is_some(),
    };
    let output = lvgl_rust_gen::generate(&config).unwrap_or_else(|error| panic!("{error}"));
    for input in &output.inputs {
        println!("cargo::rerun-if-changed={}", input.display());
    }
    for warning in &output.warnings {
        println!("cargo::warning=lvgl-rust-gen: {warning}");
    }
    for (cfg, enabled) in &output.cfgs {
        println!("cargo::rustc-check-cfg=cfg({cfg})");
        if *enabled {
            println!("cargo::rustc-cfg={cfg}");
        }
    }
    fs::write(out.join("gen.rs"), &output.code).unwrap();
    fs::write(out.join("coverage.txt"), &output.coverage).unwrap();
}

/// `LVGL_RUST_HANDLE_SLOTS`: rounded up to a power of two; `0` selects the
/// views-only mode.
fn handle_slots(raw: Option<&str>) -> Result<u32, String> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_SLOTS);
    };
    match raw.trim().parse::<u32>() {
        Ok(0) => Ok(0),
        Ok(slots) if slots <= MAX_SLOTS => Ok(slots.next_power_of_two()),
        _ => Err(format!(
            "{SLOTS_VAR} must be an integer from 0 to {MAX_SLOTS}, got {raw:?}"
        )),
    }
}

/// `LVGL_RUST_POST_SLOTS`: 0 to 255 entries of `Lvgl::post`.
fn post_slots(raw: Option<&str>) -> Result<u32, String> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_POST);
    };
    match raw.trim().parse::<u32>() {
        Ok(slots @ 0..=255) => Ok(slots),
        _ => Err(format!(
            "{POST_VAR} must be an integer from 0 to 255, got {raw:?}"
        )),
    }
}

/// `LVGL_RUST_MAX_CALLBACK_DEPTH`: 1 to 254, so depth counters fit in a `u8`.
fn callback_depth(raw: Option<&str>) -> Result<u32, String> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_DEPTH);
    };
    match raw.trim().parse::<u32>() {
        Ok(depth @ 1..=254) => Ok(depth),
        _ => Err(format!(
            "{DEPTH_VAR} must be an integer from 1 to 254, got {raw:?}"
        )),
    }
}

/// The crate needs LVGL's OBJ_ID hooks in both modes. They tell it which
/// objects are under construction (`base/construction.rs`), and with handles
/// they track the objects too. LVGL must call them and must not define its
/// own. `host_hooks` is views-only mode with the application defining four
/// of the hooks and `lvgl_rust_host_assign_id`.
fn check_obj_id(bindings: &str, host_hooks: bool) -> Option<String> {
    let expected = [
        ("LV_USE_OBJ_ID", 1),
        ("LV_OBJ_ID_AUTO_ASSIGN", 1),
        ("LV_USE_OBJ_ID_BUILTIN", 0),
    ];
    if expected
        .iter()
        .all(|&(name, value)| constant(bindings, name) == Some(value))
    {
        return None;
    }
    let who = if host_hooks {
        "lvgl-rust defines lv_obj_assign_id and calls the application's \
         lvgl_rust_host_assign_id (same arguments, no result). The application \
         defines lvgl_rust_host_assign_id, lv_obj_free_id, lv_obj_set_id, \
         lv_obj_id_compare and lv_obj_stringify_id, because the \
         `host-object-ids` feature is enabled."
    } else {
        "lvgl-rust then defines lv_obj_assign_id, lv_obj_free_id, lv_obj_set_id, \
         lv_obj_id_compare and lv_obj_stringify_id. To define them in the application \
         instead (views-only mode with its own object ids), enable the \
         `host-object-ids` feature too."
    };
    Some(format!(
        "lvgl-rust needs LVGL's OBJ_ID hooks (views-only mode too: they tell it \
         which objects are under construction). Add to lv_conf.h:\n\
         \n    #define LV_USE_OBJ_ID 1\n    #define LV_OBJ_ID_AUTO_ASSIGN 1\n    #define LV_USE_OBJ_ID_BUILTIN 0\n\n\
         {who} The hooks cost 4 bytes per object (lv_obj_t::id)."
    ))
}

/// Value of an integer constant in bindgen output stripped of whitespace
/// (`pubconstNAME:T=V;`).
fn constant(compact: &str, name: &str) -> Option<i64> {
    let start = compact.find(&format!("pubconst{name}:"))?;
    let rest = &compact[start..];
    let statement = &rest[..rest.find(';')?];
    statement.split('=').nth(1)?.parse().ok()
}

fn env_var(name: &str) -> Option<String> {
    println!("cargo::rerun-if-env-changed={name}");
    env::var(name).ok().filter(|value| !value.is_empty())
}
