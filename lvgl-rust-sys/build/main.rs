//! Compiles LVGL, generates its Rust bindings and exports the native build
//! configuration to dependent build scripts (see the README).
//!
//! The same include paths, definitions and target flags feed `cc`, `bindgen`
//! and the exported metadata so the library, bindings and downstream C code
//! use the same calling convention.

mod config;

use config::{
    CFLAGS_VAR, CONFIG_DIR_VAR, ColorDepth, Define, FONTS_DIR_VAR,
    SOFTWARE_BLEND_OPTIMIZATION_LEVEL_VAR, SoftwareDrawFormats,
};
use std::{
    env,
    path::{Path, PathBuf},
};

fn main() {
    let paths = Paths::new();
    let native = NativeConfig::from_env(&paths);

    let linked = cargo_feature("BUILD_LVGL");
    if linked {
        compile_lvgl(&native, &paths);
    }
    let bindings = PathBuf::from(cargo_env("OUT_DIR")).join("bindings.rs");
    native.export_metadata(&bindings, linked);
    generate_bindings(&native, &bindings);
}

/// Locations inside this crate.
struct Paths {
    lvgl: PathBuf,
    lvgl_src: PathBuf,
    lvgl_include: PathBuf,
    shims: PathBuf,
    freestanding: PathBuf,
    vendored_config: PathBuf,
    shadcn_theme: PathBuf,
}

impl Paths {
    fn new() -> Self {
        let manifest = canonicalize(&PathBuf::from(cargo_env("CARGO_MANIFEST_DIR")));
        let lvgl = manifest.join("lvgl");
        Self {
            lvgl_src: lvgl.join("src"),
            lvgl_include: lvgl.join("include"),
            lvgl,
            shims: manifest.join("shims"),
            freestanding: manifest.join("shims/freestanding"),
            vendored_config: manifest.join("conf"),
            shadcn_theme: shadcn_theme_dir(&manifest),
        }
    }
}

/// The shadcn theme: the submodule in a checkout. Cargo leaves the
/// submodule out of the package (it is a workspace of its own), so the
/// package carries its sources under `shadcn-theme/`, through symlinks.
fn shadcn_theme_dir(manifest: &Path) -> PathBuf {
    let submodule = manifest.join("lvgl_theme_shadcn");
    if submodule.join("include").is_dir() {
        submodule
    } else {
        manifest.join("shadcn-theme")
    }
}

/// Everything needed to compile LVGL-compatible C code.
struct NativeConfig {
    target: String,
    compiler_flags: Vec<String>,
    bindgen_compiler_flags: Vec<String>,
    /// Directories whose `.c` files are compiled into the LVGL archive.
    source_dirs: Vec<PathBuf>,
    /// Headers handed to bindgen.
    headers: Vec<PathBuf>,
    include_paths: Vec<PathBuf>,
    /// Definitions derived from the crate configuration.
    defines: Vec<Define>,
    /// User supplied definitions from `LVGL_CFLAGS`.
    custom_defines: Vec<Define>,
    /// C source checking the `software-draw-*` values against `lv_conf.h`.
    software_draw_check: Option<String>,
    /// Level of the software blend files, from
    /// `LVGL_SOFTWARE_BLEND_OPTIMIZATION_LEVEL`. `None`: the Cargo profile's.
    software_blend_optimization_level: Option<String>,
}

impl NativeConfig {
    fn from_env(paths: &Paths) -> Self {
        let config_dir = config_dir(paths);
        let fonts_dir = env_var(FONTS_DIR_VAR).map(|dir| canonicalize(Path::new(&dir)));
        let custom_defines = config::parse_cflags(&env_var(CFLAGS_VAR).unwrap_or_default());
        let target = cargo_env("TARGET");
        let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
        // Cargo always sets this, to an empty string when the target names no ABI.
        let target_calling_convention = env::var("CARGO_CFG_TARGET_ABI").unwrap_or_default();
        let bindgen_compiler_flags =
            config::riscv_compiler_flags(&target, &target_calling_convention);
        let mut compiler_flags = bindgen_compiler_flags.clone();
        // `-mlongcalls` changes GCC call code generation only; clang warns on or
        // rejects it, and headers do not depend on it.
        compiler_flags.extend(config::xtensa_compiler_flags(&target, &target_arch));

        let mut config = Self {
            compiler_flags,
            bindgen_compiler_flags,
            target,
            source_dirs: vec![
                paths.lvgl_src.clone(),
                config_dir.clone(),
                paths.shims.clone(),
            ],
            headers: vec![paths.shims.join("lvgl_sys.h")],
            include_paths: vec![
                paths.lvgl_src.clone(),
                // LVGL 9.6 public headers: resolves `lvgl/...` includes such
                // as the default `LV_PROFILER_INCLUDE`.
                paths.lvgl_include.clone(),
                // LVGL root: resolves `lvgl.h` and `include/lvgl/...`.
                paths.lvgl.clone(),
                config_dir.clone(),
                paths.shims.clone(),
            ],
            defines: vec![Define::new("LV_CONF_INCLUDE_SIMPLE", Some("1"))],
            custom_defines,
            software_draw_check: None,
            software_blend_optimization_level: env_var(SOFTWARE_BLEND_OPTIMIZATION_LEVEL_VAR).map(
                |value| {
                    config::parse_optimization_level(&value)
                        .map(str::to_owned)
                        .unwrap_or_else(|error| panic!("{error}"))
                },
            ),
        };

        rerun_if_changed(&config_dir.join("lv_conf.h"));
        rerun_if_changed(&paths.lvgl_src);
        rerun_if_changed(&paths.lvgl_include);
        rerun_if_changed(&paths.lvgl.join("lvgl.h"));
        rerun_if_changed(&paths.shims);

        let color_depth =
            ColorDepth::from_features(|depth| cargo_feature(&format!("COLOR_DEPTH_{depth}")));
        if color_depth.is_conflicting() {
            println!(
                "cargo:warning=Multiple color depth features enabled ({:?}); using {}",
                color_depth.requested,
                color_depth.selected.unwrap()
            );
        }
        config.defines.extend(color_depth.defines());

        let formats = SoftwareDrawFormats::from_features(cargo_feature);
        if formats.is_empty_selection() {
            println!(
                "cargo:warning=software-draw-only-selected-formats is enabled without a \
                 software-draw-* format feature: the software renderer draws nothing"
            );
        }
        config.defines.extend(formats.defines());
        config.software_draw_check = formats.check_source();

        // Legacy mode: fonts are compiled into the LVGL archive, so any font
        // change rebuilds LVGL and regenerates the bindings.
        if let Some(fonts_dir) = fonts_dir {
            rerun_if_changed(&fonts_dir);
            config.headers.extend(headers_in(&fonts_dir));
            config.source_dirs.insert(0, fonts_dir.clone());
            config.include_paths.push(fonts_dir);
        }

        // A quoted `LV_INTTYPES_INCLUDE` finds this directory before clang's
        // builtin header, whose `#include_next` needs a C library.
        if config::is_freestanding(&config.target) {
            config.include_paths.push(paths.freestanding.clone());
        }

        if cargo_feature("SHADCN_THEME") {
            let theme = &paths.shadcn_theme;
            rerun_if_changed(&theme.join("src"));
            rerun_if_changed(&theme.join("include"));
            config.source_dirs.push(theme.join("src"));
            config.include_paths.push(theme.join("include"));
            config.headers.push(theme.join("include/lv_theme_shadcn.h"));
        }

        config
    }

    fn all_defines(&self) -> impl Iterator<Item = &Define> {
        self.defines.iter().chain(&self.custom_defines)
    }

    /// Publishes the configuration as `DEP_LVGL_RUST_SYS_*` variables.
    fn export_metadata(&self, bindings: &Path, linked: bool) {
        println!(
            "cargo:INCLUDE_PATHS={}",
            config::join_paths(&self.include_paths)
        );
        println!("cargo:DEFINES={}", config::join_defines(&self.defines, ";"));
        println!(
            "cargo:CFLAGS={}",
            config::join_defines(&self.custom_defines, ",")
        );
        println!("cargo:COMPILER_FLAGS={}", self.compiler_flags.join(" "));
        println!("cargo:TARGET={}", self.target);
        println!("cargo:BINDINGS={}", bindings.display());
        println!("cargo:LINKED={}", u8::from(linked));
    }

    /// Arguments making clang see the headers exactly as the C compiler does.
    fn clang_args(&self) -> Vec<String> {
        let mut args: Vec<String> = self
            .include_paths
            .iter()
            .map(|path| format!("-I{}", path.display()))
            .collect();
        args.extend(self.all_defines().map(Define::to_compiler_arg));
        args.extend(self.bindgen_compiler_flags.iter().cloned());
        args.push("-fvisibility=default".into());
        // Without a C library, clang's own headers are the only ones. In
        // hosted mode its <stdint.h> defers with #include_next and a guard
        // shared by every copy, so a second clang's headers on the path
        // (bindgen adds those of whichever `clang` it finds) leave the
        // integer types undefined. Freestanding, the first copy defines
        // them. The C compiler keeps its defaults: this changes no type.
        if config::is_freestanding(&self.target) {
            args.push("-ffreestanding".into());
        }
        // No `--target`: for a cross build, bindgen passes the clang spelling
        // of `TARGET` itself (Rust triples such as
        // `riscv32imc-unknown-none-elf` are not valid clang targets).
        if self.target.ends_with("emscripten") {
            let emsdk = env_var("EMSDK").expect(
                "The EMSDK environment variable is not set. Has emscripten been properly initialized?",
            );
            let system = Path::new(&emsdk).join("upstream/emscripten/system");
            for include in [
                "include/libc",
                "lib/libc/musl/arch/emscripten",
                "include/SDL",
            ] {
                args.push(format!("-I{}", system.join(include).display()));
            }
        }
        args
    }
}

fn config_dir(paths: &Paths) -> PathBuf {
    let vendored = (cargo_feature("USE_VENDORED_CONFIG") || env_var("DOCS_RS").is_some())
        .then(|| paths.vendored_config.clone());
    let dir = config::resolve_config_dir(env_var(CONFIG_DIR_VAR).map(PathBuf::from), vendored)
        .and_then(|dir| config::validate_config_dir(&dir).map(|()| dir))
        .unwrap_or_else(|error| panic!("{error}"));
    canonicalize(&dir)
}

fn compile_lvgl(native: &NativeConfig, paths: &Paths) {
    let mut sources = Vec::new();
    for dir in &native.source_dirs {
        sources.extend(
            config::collect_files(dir, "c")
                .unwrap_or_else(|error| panic!("Cannot read {}: {error}", dir.display())),
        );
    }
    let out_dir = PathBuf::from(cargo_env("OUT_DIR"));
    if let Some(check) = &native.software_draw_check {
        let path = out_dir.join("software_draw_formats_check.c");
        std::fs::write(&path, check)
            .unwrap_or_else(|error| panic!("Cannot write {}: {error}", path.display()));
        sources.push(path);
    }

    let mut build = c_build(native);
    // The blend files are compiled on their own, at their level, and their
    // objects join the same archive: each file is compiled once and the
    // library links as one archive.
    if let Some(level) = &native.software_blend_optimization_level {
        let (blend, other): (Vec<PathBuf>, Vec<PathBuf>) = sources
            .into_iter()
            .partition(|file| config::is_software_blend_file(&paths.lvgl_src, file));
        sources = other;
        let objects = c_build(native)
            .files(blend)
            .opt_level_str(level)
            .out_dir(out_dir.join("software-blend"))
            .compile_intermediates();
        build.objects(objects);
    }
    build.files(sources);
    build.compile("lvgl");
}

/// A C compiler configured like LVGL's native build, without source files.
fn c_build(native: &NativeConfig) -> cc::Build {
    let mut build = cc::Build::new();
    build.warnings(true);
    build.includes(&native.include_paths);
    for define in native.all_defines() {
        build.define(&define.name, define.value.as_deref());
    }
    for flag in &native.compiler_flags {
        build.flag(flag);
    }
    build
}

fn generate_bindings(native: &NativeConfig, output: &Path) {
    // clang-sys reads it when bindgen looks for a `clang` executable, whose
    // built-in headers bindgen adds. `LIBCLANG_PATH` and `LLVM_CONFIG_PATH`
    // are tracked by bindgen's own build script.
    println!("cargo:rerun-if-env-changed=CLANG_PATH");
    native
        .headers
        .iter()
        .fold(bindgen::Builder::default(), |builder, header| {
            builder.header(header.display().to_string())
        })
        .generate_comments(false)
        .derive_default(true)
        .layout_tests(false)
        .use_core()
        .ctypes_prefix("core::ffi")
        .clang_args(native.clang_args())
        // Reruns when an environment variable bindgen reads changes.
        // bindgen's build script tracks `BINDGEN_EXTRA_CLANG_ARGS_<TARGET>`
        // for its own target, the host: the per-target forms of a cross
        // build need these declarations. Headers are tracked by directory
        // already.
        .parse_callbacks(Box::new(
            bindgen::CargoCallbacks::new().rerun_on_header_files(false),
        ))
        .generate()
        .expect("Unable to generate bindings")
        .write_to_file(output)
        .expect("Unable to write bindings");
}

/// Top-level headers of `dir` (generated font headers are not nested).
fn headers_in(dir: &Path) -> Vec<PathBuf> {
    let mut headers: Vec<PathBuf> = dir
        .read_dir()
        .unwrap_or_else(|error| panic!("Cannot read {}: {error}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "h"))
        .collect();
    headers.sort();
    headers
}

/// Reads an environment variable (empty means unset) and tells Cargo to rerun
/// when it changes.
fn env_var(name: &str) -> Option<String> {
    println!("cargo:rerun-if-env-changed={name}");
    env::var(name).ok().filter(|value| !value.is_empty())
}

/// Reads a variable that Cargo always sets for build scripts.
fn cargo_env(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("Cargo did not set {name}"))
}

/// Whether the Cargo feature with the given (upper snake case) name is enabled.
fn cargo_feature(name: &str) -> bool {
    env::var_os(format!("CARGO_FEATURE_{name}")).is_some()
}

fn rerun_if_changed(path: &Path) {
    println!("cargo:rerun-if-changed={}", path.display());
}

fn canonicalize(path: &Path) -> PathBuf {
    config::canonicalize(path)
        .unwrap_or_else(|error| panic!("Cannot resolve {}: {error}", path.display()))
}
