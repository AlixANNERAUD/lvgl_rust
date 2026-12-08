//! The `software-draw-*` features and `LVGL_SOFTWARE_BLEND_OPTIMIZATION_LEVEL`
//! against a real LVGL build.

mod common;

use common::*;
use std::fs;

const ONLY_RGB565_AND_ARGB8888: [&str; 3] = [
    "software-draw-only-selected-formats",
    "software-draw-rgb565",
    "software-draw-argb8888",
];

#[test]
fn selected_formats_and_blend_level_reach_the_archive() {
    let fixture = scratch_dir("software-draw-formats");
    write(
        fixture.join("Cargo.toml"),
        &dependent_manifest(
            "software-draw-formats-fixture",
            &ONLY_RGB565_AND_ARGB8888,
            false,
        ),
    );
    write(
        fixture.join("src/lib.rs"),
        "pub use lvgl_rust_sys::lv_init;\n",
    );

    let target = fixture.join("target");
    run(
        cargo("build", &fixture.join("Cargo.toml"), &target)
            .env("LVGL_SOFTWARE_BLEND_OPTIMIZATION_LEVEL", "2")
            // Makes `cc` print each compiler command in the build script output.
            .env("CC_ENABLE_DEBUG_OUTPUT", "1"),
        "fixture build",
    );
    let out_dir = lvgl_out_dir(&target);
    let archive = out_dir.join("liblvgl.a");

    // The selected formats are compiled, the other ones are not.
    let symbols = binutils("nm", &["--defined-only"], &archive);
    for present in [
        "lv_draw_sw_blend_color_to_rgb565",
        "lv_draw_sw_blend_color_to_argb8888",
    ] {
        assert!(symbols.contains(present), "{present} missing");
    }
    // LVGL 9.6 compiles `lv_draw_sw_blend_to_i1.c` whatever
    // `LV_DRAW_SW_SUPPORT_I1` is (the file checks only `LV_USE_DRAW_SW`), so
    // its functions are in the archive. The dispatcher does not call them,
    // and the linker leaves them out of a firmware.
    for absent in [
        "lv_draw_sw_blend_color_to_rgb565_swapped",
        "lv_draw_sw_blend_color_to_l8",
        "lv_draw_sw_blend_color_to_al88",
        "lv_draw_sw_blend_color_to_argb8888_premultiplied",
    ] {
        assert!(!symbols.contains(absent), "{absent} compiled");
    }
    assert!(out_dir.join("software_draw_formats_check.c").exists());

    // Each blend file is in the archive once.
    let members = binutils("ar", &["t"], &archive);
    for file in [
        "lv_draw_sw_blend.o",
        "lv_draw_sw_blend_to_rgb565.o",
        "lv_draw_sw_blend_to_argb8888.o",
    ] {
        let count = members
            .lines()
            .filter(|member| member.ends_with(file))
            .count();
        assert_eq!(
            count, 1,
            "{file} is {count} times in the archive:\n{members}"
        );
    }

    // The blend files take the level of the variable, the other files the
    // level of the profile (`dev`: 0).
    // Before Cargo 1.100: <unit>/output. Cargo 1.100: <unit>/run/stdout.
    let unit = out_dir.parent().unwrap();
    let output = fs::read_to_string(unit.join("output"))
        .or_else(|_| fs::read_to_string(unit.join("run/stdout")))
        .expect("build script output");
    let command = |file: &str| {
        output
            .lines()
            .find(|line| line.contains("running:") && line.contains(file))
            .unwrap_or_else(|| panic!("no compiler command for {file}"))
            .to_owned()
    };
    assert!(command("lv_draw_sw_blend_to_rgb565.c").contains("\"-O2\""));
    assert!(command("lv_draw_sw_blend.c").contains("\"-O2\""));
    let other = command("lv_obj.c");
    assert!(
        other.contains("\"-O0\"") && !other.contains("\"-O2\""),
        "{other}"
    );
    fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn configuration_that_sets_a_selected_format_fails_the_build() {
    let fixture = scratch_dir("software-draw-unguarded");
    let configuration = fixture.join("configuration");
    let shipped = fs::read_to_string(crate_root().join("conf/lv_conf.h")).unwrap();
    let guarded = "#ifndef LV_DRAW_SW_SUPPORT_L8\n    #define LV_DRAW_SW_SUPPORT_L8 1\n#endif";
    assert!(shipped.contains(guarded));
    write(
        configuration.join("lv_conf.h"),
        &shipped.replace(guarded, "#define LV_DRAW_SW_SUPPORT_L8 1"),
    );
    write(
        fixture.join("Cargo.toml"),
        &dependent_manifest(
            "software-draw-unguarded-fixture",
            &ONLY_RGB565_AND_ARGB8888,
            false,
        ),
    );
    write(fixture.join("src/lib.rs"), "");

    let output = cargo(
        "build",
        &fixture.join("Cargo.toml"),
        &fixture.join("target"),
    )
    .env("DEP_LV_CONFIG_PATH", &configuration)
    .output()
    .unwrap();
    assert!(!output.status.success());
    let log = stdout_and_stderr(&output);
    assert!(
        log.contains("lv_conf.h sets LV_DRAW_SW_SUPPORT_L8 itself"),
        "{log}"
    );
    fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn invalid_blend_level_is_reported() {
    let fixture = scratch_dir("software-blend-level");
    write(
        fixture.join("Cargo.toml"),
        &dependent_manifest("software-blend-level-fixture", &[], false)
            .replace("features = []", "default-features = false"),
    );
    write(fixture.join("src/lib.rs"), "");

    let output = cargo(
        "build",
        &fixture.join("Cargo.toml"),
        &fixture.join("target"),
    )
    .env("LVGL_SOFTWARE_BLEND_OPTIMIZATION_LEVEL", "fast")
    .output()
    .unwrap();
    assert!(!output.status.success());
    let log = stdout_and_stderr(&output);
    assert!(
        log.contains("LVGL_SOFTWARE_BLEND_OPTIMIZATION_LEVEL must be 0, 1, 2, 3, s or z"),
        "{log}"
    );
    fs::remove_dir_all(fixture).unwrap();
}
