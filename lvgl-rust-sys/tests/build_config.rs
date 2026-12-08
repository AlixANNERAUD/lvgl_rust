//! Unit tests for the pure build script logic in `build/config.rs`.

#[allow(dead_code)]
#[path = "../build/config.rs"]
mod config;

use config::*;
use std::{fs, path::PathBuf};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lvgl-build-config-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn define_parses_names_and_values() {
    assert_eq!(
        Define::parse("FOO"),
        Some(Define::new("FOO", None::<String>))
    );
    assert_eq!(
        Define::parse(" FOO = 1 "),
        Some(Define::new("FOO", Some("1")))
    );
    assert_eq!(Define::parse("FOO="), Some(Define::new("FOO", Some(""))));
    assert_eq!(Define::parse("A=B=C"), Some(Define::new("A", Some("B=C"))));
    assert_eq!(Define::parse("  "), None);
}

#[test]
fn define_renders_metadata_and_compiler_syntax() {
    let flag = Define::new("FLAG", None::<String>);
    let value = Define::new("DEPTH", Some("16"));
    assert_eq!(flag.to_string(), "FLAG");
    assert_eq!(value.to_string(), "DEPTH=16");
    assert_eq!(flag.to_compiler_arg(), "-DFLAG");
    assert_eq!(value.to_compiler_arg(), "-DDEPTH=16");
}

#[test]
fn cflags_are_comma_separated_and_skip_blanks() {
    assert_eq!(parse_cflags(""), vec![]);
    assert_eq!(
        parse_cflags("A=1,,B, C=x "),
        vec![
            Define::new("A", Some("1")),
            Define::new("B", None::<String>),
            Define::new("C", Some("x")),
        ]
    );
}

#[test]
fn metadata_round_trips_through_cflags_parser() {
    let defines = vec![
        Define::new("A", Some("1")),
        Define::new("B", None::<String>),
    ];
    assert_eq!(join_defines(&defines, ";"), "A=1;B");
    assert_eq!(parse_cflags(&join_defines(&defines, ",")), defines);
    assert_eq!(
        join_paths(&[PathBuf::from("/a"), PathBuf::from("/b c")]),
        "/a;/b c"
    );
}

#[test]
fn color_depth_defaults_to_none() {
    let depth = ColorDepth::from_features(|_| false);
    assert_eq!(depth.selected, None);
    assert!(!depth.is_conflicting());
    assert!(depth.defines().is_empty());
}

#[test]
fn color_depth_sets_matching_format_and_depth() {
    for depth in COLOR_DEPTHS {
        let selected = ColorDepth::from_features(|d| d == depth);
        assert_eq!(selected.selected, Some(depth));
        assert_eq!(
            selected.defines(),
            vec![
                Define::new("LV_COLOR_FORMAT_DEFAULT", Some(color_format(depth))),
                Define::new("LV_COLOR_DEPTH", Some(depth.to_string())),
            ]
        );
    }
    assert_eq!(color_format(32), "LV_COLOR_FORMAT_XRGB8888");
}

#[test]
fn conflicting_color_depths_pick_the_smallest() {
    let depth = ColorDepth::from_features(|d| d == 16 || d == 32);
    assert_eq!(depth.selected, Some(16));
    assert_eq!(depth.requested, vec![16, 32]);
    assert!(depth.is_conflicting());
}

#[test]
fn config_dir_prefers_explicit_over_vendored() {
    let explicit = PathBuf::from("/explicit");
    let vendored = PathBuf::from("/vendored");
    assert_eq!(
        resolve_config_dir(Some(explicit.clone()), Some(vendored.clone())),
        Ok(explicit)
    );
    assert_eq!(
        resolve_config_dir(None, Some(vendored.clone())),
        Ok(vendored)
    );
    let error = resolve_config_dir(None, None).unwrap_err();
    assert!(error.contains(CONFIG_DIR_VAR), "{error}");
}

#[test]
fn config_dir_must_contain_lv_conf() {
    let dir = temp_dir("validate");
    assert!(validate_config_dir(&dir.join("missing")).is_err());
    assert!(validate_config_dir(&dir).unwrap_err().contains("lv_conf.h"));
    fs::write(dir.join("lv_conf.h"), "").unwrap();
    assert_eq!(validate_config_dir(&dir), Ok(()));
    assert!(validate_config_dir(&dir.join("lv_conf.h")).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn collect_files_is_recursive_filtered_and_sorted() {
    let dir = temp_dir("collect");
    for file in ["b.c", "a.c", "nested/deeper/z.c", "nested/c.h", "notes.txt"] {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }
    let files = collect_files(&dir, "c").unwrap();
    let relative: Vec<_> = files
        .iter()
        .map(|path| {
            path.strip_prefix(&dir)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    assert_eq!(relative, ["a.c", "b.c", "nested/deeper/z.c"]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn shipped_config_lets_features_override_color_format() {
    let conf = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/conf/lv_conf.h")).unwrap();
    assert!(conf.contains("#ifndef LV_COLOR_FORMAT_DEFAULT"));
    assert!(
        validate_config_dir(&PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/conf"))).is_ok()
    );
}

#[test]
fn shipped_configs_let_features_set_software_draw_formats() {
    for conf in [
        concat!(env!("CARGO_MANIFEST_DIR"), "/conf/lv_conf.h"),
        concat!(env!("CARGO_MANIFEST_DIR"), "/../lvgl-rust/conf/lv_conf.h"),
    ] {
        let conf = fs::read_to_string(conf).unwrap();
        for format in SOFTWARE_DRAW_FORMATS {
            let option = software_draw_option(format);
            assert!(
                conf.contains(&format!("#ifndef {option}\n    #define {option} 1\n#endif")),
                "{option} is not guarded"
            );
        }
    }
}

#[test]
fn software_draw_formats_follow_lv_conf_without_features() {
    let formats = SoftwareDrawFormats::from_features(|_| false);
    assert!(formats.enabled.is_empty());
    assert!(!formats.only_selected);
    assert!(formats.defines().is_empty());
    assert!(formats.check_source().is_none());
    assert!(!formats.is_empty_selection());
}

#[test]
fn software_draw_format_features_turn_their_formats_on() {
    let formats = SoftwareDrawFormats::from_features(|feature| {
        ["SOFTWARE_DRAW_L8", "SOFTWARE_DRAW_RGB565_SWAPPED"].contains(&feature)
    });
    assert_eq!(formats.enabled, ["RGB565_SWAPPED", "L8"]);
    assert_eq!(
        formats.defines(),
        [
            Define::new("LV_DRAW_SW_SUPPORT_RGB565_SWAPPED", Some("1")),
            Define::new("LV_DRAW_SW_SUPPORT_L8", Some("1")),
        ]
    );
}

#[test]
fn only_selected_software_draw_formats_turn_the_others_off() {
    let formats = SoftwareDrawFormats::from_features(|feature| {
        [
            "SOFTWARE_DRAW_ONLY_SELECTED_FORMATS",
            "SOFTWARE_DRAW_RGB565",
            "SOFTWARE_DRAW_ARGB8888",
        ]
        .contains(&feature)
    });
    let values = formats.values();
    assert_eq!(values.len(), SOFTWARE_DRAW_FORMATS.len());
    for (format, value) in values {
        let expected = u8::from(format == "RGB565" || format == "ARGB8888");
        assert_eq!(value, expected, "{format}");
    }
    // Underscores in a format name are not feature separators.
    assert!(formats.defines().contains(&Define::new(
        "LV_DRAW_SW_SUPPORT_ARGB8888_PREMULTIPLIED",
        Some("0")
    )));
    assert!(!formats.is_empty_selection());
}

#[test]
fn only_selected_without_formats_is_an_empty_selection() {
    let formats = SoftwareDrawFormats::from_features(|feature| {
        feature == "SOFTWARE_DRAW_ONLY_SELECTED_FORMATS"
    });
    assert!(formats.is_empty_selection());
    assert!(formats.values().iter().all(|(_, value)| *value == 0));
}

#[test]
fn software_draw_check_tests_every_value_it_sets() {
    let formats = SoftwareDrawFormats::from_features(|feature| {
        ["SOFTWARE_DRAW_ONLY_SELECTED_FORMATS", "SOFTWARE_DRAW_A8"].contains(&feature)
    });
    let source = formats.check_source().unwrap();
    assert!(source.contains("#include \"lvgl.h\""));
    assert!(source.contains("#if LV_DRAW_SW_SUPPORT_A8 != 1\n"));
    assert!(source.contains("#if LV_DRAW_SW_SUPPORT_I1 != 0\n"));
    assert_eq!(
        source.matches("#error").count(),
        SOFTWARE_DRAW_FORMATS.len()
    );
    assert!(source.contains("#ifndef LV_DRAW_SW_SUPPORT_I1 so that"));
}

#[test]
fn software_blend_optimization_levels_match_cargo_profiles() {
    for level in ["0", "1", "2", "3", "s", "z"] {
        assert_eq!(parse_optimization_level(level), Ok(level));
    }
    assert_eq!(parse_optimization_level(" 2 "), Ok("2"));
    for level in ["", "4", "O2", "-O2", "fast", "S"] {
        let error = parse_optimization_level(level).unwrap_err();
        assert!(
            error.contains(SOFTWARE_BLEND_OPTIMIZATION_LEVEL_VAR),
            "{error}"
        );
    }
}

#[test]
fn software_blend_files_are_the_blend_directory_tree() {
    let src = PathBuf::from("/lvgl/src");
    assert!(is_software_blend_file(
        &src,
        &src.join("draw/sw/blend/lv_draw_sw_blend_to_rgb565.c")
    ));
    assert!(is_software_blend_file(
        &src,
        &src.join("draw/sw/blend/neon/lv_draw_sw_blend_neon_to_rgb565.c")
    ));
    assert!(!is_software_blend_file(
        &src,
        &src.join("draw/sw/lv_draw_sw_img.c")
    ));
    assert!(!is_software_blend_file(&src, &src.join("core/lv_obj.c")));
    assert!(!is_software_blend_file(
        &src,
        &PathBuf::from("/configuration/draw/sw/blend/custom.c")
    ));
}

#[test]
fn only_targets_without_c_library_are_freestanding() {
    assert!(is_freestanding("wasm32-unknown-unknown"));
    assert!(is_freestanding("wasm64-unknown-unknown"));
    for target in [
        "wasm32-wasip1",
        "wasm32-unknown-emscripten",
        "riscv32imc-unknown-none-elf",
        "thumbv6m-none-eabi",
        "xtensa-esp32s3-espidf",
        "x86_64-unknown-linux-gnu",
    ] {
        assert!(!is_freestanding(target), "{target}");
    }
}

#[test]
fn riscv_compiler_flags_follow_the_target_architecture() {
    for (target, architecture_flag, calling_convention_flag) in [
        (
            "riscv32imac-unknown-none-elf",
            "-march=rv32imac",
            "-mabi=ilp32",
        ),
        (
            "riscv32imc-unknown-none-elf",
            "-march=rv32imc",
            "-mabi=ilp32",
        ),
        (
            "riscv32imafc-unknown-none-elf",
            "-march=rv32imafc",
            "-mabi=ilp32f",
        ),
        (
            "riscv32gc-unknown-linux-gnu",
            "-march=rv32gc",
            "-mabi=ilp32d",
        ),
        ("riscv64gc-unknown-none-elf", "-march=rv64gc", "-mabi=lp64d"),
        (
            "riscv64imac-unknown-none-elf",
            "-march=rv64imac",
            "-mabi=lp64",
        ),
        (
            "riscv32emc-unknown-none-elf",
            "-march=rv32emc",
            "-mabi=ilp32e",
        ),
        (
            "riscv64imafc-unknown-none-elf",
            "-march=rv64imafc",
            "-mabi=lp64f",
        ),
    ] {
        assert_eq!(
            riscv_compiler_flags(target, ""),
            [architecture_flag, calling_convention_flag],
            "{target}"
        );
    }
}

#[test]
fn riscv_compiler_flags_prefer_an_explicit_calling_convention() {
    assert_eq!(
        riscv_compiler_flags("riscv32imafc-unknown-none-elf", "ilp32"),
        ["-march=rv32imafc", "-mabi=ilp32"]
    );
}

#[test]
fn riscv_compiler_flags_leave_other_architectures_unchanged() {
    for target in [
        "x86_64-unknown-linux-gnu",
        "thumbv7em-none-eabihf",
        "riscv32-wrs-vxworks",
        "riscv64a23-unknown-linux-gnu",
    ] {
        assert!(riscv_compiler_flags(target, "").is_empty(), "{target}");
    }
}

#[test]
fn xtensa_compiler_flags_pass_longcalls_for_xtensa_targets() {
    for (target, arch) in [
        ("xtensa-esp32s3-none-elf", "xtensa"),
        ("xtensa-esp32-none-elf", "xtensa"),
        ("xtensa-esp32s2-none-elf", "xtensa"),
        ("xtensa-esp32s3-espidf", "xtensa"),
        ("xtensa-esp32s3-none-elf", ""),
        ("custom-esp32s3-none-elf", "xtensa"),
    ] {
        assert_eq!(
            xtensa_compiler_flags(target, arch),
            ["-mlongcalls"],
            "{target} ({arch})"
        );
    }
}

#[test]
fn xtensa_compiler_flags_leave_other_architectures_unchanged() {
    for (target, arch) in [
        ("x86_64-unknown-linux-gnu", "x86_64"),
        ("thumbv7em-none-eabihf", "arm"),
        ("riscv32imafc-unknown-none-elf", "riscv32"),
    ] {
        assert!(
            xtensa_compiler_flags(target, arch).is_empty(),
            "{target} ({arch})"
        );
    }
}
