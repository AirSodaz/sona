use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=LLAMA_CPP_LIB_DIR");
    println!("cargo:rerun-if-env-changed=LLAMA_BUILD_SHARED_LIBS");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let vulkan = env::var_os("CARGO_FEATURE_VULKAN").is_some();
    let metal = target_os == "macos" && env::var_os("CARGO_FEATURE_METAL").is_some();
    if env::var("LLAMA_BUILD_SHARED_LIBS").as_deref() == Ok("0") {
        assert!(
            !vulkan && target_os != "macos",
            "GPU isolation requires dynamic ggml backends"
        );
        return;
    }

    if target_os == "android" && env::var_os("LLAMA_CPP_LIB_DIR").is_none() {
        return;
    }

    let Ok(out_dir) = env::var("OUT_DIR") else {
        return;
    };
    let out_path = PathBuf::from(out_dir);
    let Some(profile_dir) = resolve_profile_dir(&out_path) else {
        return;
    };

    // Cargo supplies these from the exact sys dependency linked into this binary.
    // A sibling build hash may contain a ggml which registers Vulkan at startup.
    let backends_dir = env::var_os("DEP_LLAMA_BACKENDS_DIR").map(PathBuf::from);
    let cmake = env::var_os("DEP_LLAMA_GGML_CMAKE_DIR").map(PathBuf::from);
    let lib_dir = cmake.as_deref().and_then(Path::parent);
    let install = backends_dir
        .as_deref()
        .and_then(Path::parent)
        .or_else(|| lib_dir.and_then(Path::parent));
    if vulkan || target_os == "macos" {
        assert!(
            backends_dir.is_some(),
            "GPU isolation requires dynamic ggml backends"
        );
    }
    if let Some(modules) = &backends_dir {
        assert!(
            !vulkan || dir_has_vulkan_backend(modules, &target_os),
            "Missing dynamic ggml-vulkan module in {}",
            modules.display()
        );
        assert!(
            !metal || modules.join("libggml-metal.so").is_file(),
            "Missing dynamic ggml-metal module in {}",
            modules.display()
        );
        let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
        let baseline = match (target_os.as_str(), arch.as_str()) {
            ("windows", "x86_64") => Some("ggml-cpu-x64.dll"),
            ("macos", "aarch64") => Some("libggml-cpu-apple_m1.so"),
            (_, "x86_64") => Some("libggml-cpu-x64.so"),
            _ => None,
        };
        if let Some(baseline) = baseline {
            assert!(
                modules.join(baseline).is_file(),
                "Missing baseline CPU backend {baseline}"
            );
        }
    }
    let explicit = env::var_os("LLAMA_CPP_LIB_DIR").map(PathBuf::from);
    let install = install
        .or(explicit.as_deref())
        .expect("Missing llama.cpp install directory");
    let source_dir = [
        install.join("bin"),
        lib_dir.unwrap_or(install).to_owned(),
        install.join("lib"),
        install.join("lib64"),
        install.to_owned(),
    ]
    .into_iter()
    .find(|dir| {
        fs::read_dir(dir).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                is_base_backend_lib(&entry.file_name().to_string_lossy(), &target_os, "llama")
                    && entry.path().is_file()
            })
        })
    })
    .expect("Missing llama.cpp core runtime library");
    assert!(
        !dir_has_vulkan_backend(&source_dir, &target_os)
            && !source_dir.join("libggml-vulkan.dylib").exists(),
        "Rejecting legacy Vulkan runtime in {}",
        source_dir.display()
    );
    let mut files = Vec::new();
    for dir in std::iter::once(&source_dir).chain(backends_dir.iter()) {
        for entry in fs::read_dir(dir).expect("Cannot read llama.cpp runtime directory") {
            let path = entry.unwrap().path();
            let name = path
                .file_name()
                .unwrap()
                .to_str()
                .expect("Invalid runtime filename");
            if is_llama_runtime_lib(name, &target_os) {
                assert!(path.is_file(), "Broken runtime library {}", path.display());
                if backends_dir.is_some() && dir == &source_dir {
                    assert!(
                        !is_base_backend_lib(name, &target_os, "ggml-cpu")
                            && !is_cpu_variant_lib(name, &target_os)
                            && !is_base_backend_lib(name, &target_os, "ggml-metal"),
                        "Unexpected backend in ggml core directory"
                    );
                }
                files.push(path);
            }
        }
    }
    files.sort();
    let manifest = files
        .iter()
        .map(|p| p.to_str().expect("Invalid runtime path"))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(out_path.join("llama-runtime.txt"), manifest)
        .expect("Cannot write llama runtime manifest");

    println!(
        "cargo:rustc-env=SONA_LLAMA_CPP_LIB_DIR={}",
        source_dir.display()
    );
    if let Some(ref backends) = backends_dir {
        println!(
            "cargo:rustc-env=SONA_LLAMA_CPP_BACKENDS_DIR={}",
            backends.display()
        );
    }

    let deps_dir = profile_dir.join("deps");
    fs::create_dir_all(&deps_dir).expect("Cannot create runtime directory");

    for dst in [&profile_dir, &deps_dir] {
        copy_llama_runtime_libs(&files, dst, &target_os);
    }

    // Note: Cargo applies `rustc-link-arg` from a library crate's build script
    // only to this crate's own targets; downstream binaries (`platforms/desktop`
    // and `platforms/cli`) declare matching `/DELAYLOAD` linker arguments.
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" {
        println!("cargo:rustc-link-arg=delayimp.lib");
        println!("cargo:rustc-link-arg=/IGNORE:4199");
        println!("cargo:rustc-link-arg=/DELAYLOAD:llama.dll");
        println!("cargo:rustc-link-arg=/DELAYLOAD:llama-common.dll");
        println!("cargo:rustc-link-arg=/DELAYLOAD:ggml.dll");
        println!("cargo:rustc-link-arg=/DELAYLOAD:ggml-base.dll");
        println!("cargo:rustc-link-arg=/DELAYLOAD:ggml-cpu.dll");
        println!("cargo:rustc-link-arg=/DELAYLOAD:mtmd.dll");
    }
}

fn resolve_profile_dir(out_path: &Path) -> Option<PathBuf> {
    out_path
        .ancestors()
        .find(|p| p.file_name().and_then(|n| n.to_str()) == Some("build"))
        .and_then(|p| p.parent())
        .map(Path::to_path_buf)
        .or_else(|| out_path.ancestors().nth(3).map(Path::to_path_buf))
}

fn dir_has_vulkan_backend(dir: &Path, target_os: &str) -> bool {
    let candidates: &[&str] = match target_os {
        "windows" => &["ggml-vulkan.dll", "libggml-vulkan.dll"],
        _ => &["libggml-vulkan.so"],
    };
    candidates.iter().any(|name| dir.join(name).is_file())
}

fn is_llama_runtime_lib(file_name: &str, target_os: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    match target_os {
        "windows" => {
            lower.ends_with(".dll")
                && (lower.starts_with("llama")
                    || lower.starts_with("ggml")
                    || lower.starts_with("mtmd")
                    || lower.starts_with("libllama")
                    || lower.starts_with("libggml")
                    || lower.starts_with("libmtmd"))
        }
        "macos" => {
            (lower.ends_with(".dylib") || lower.ends_with(".so"))
                && (lower.starts_with("libllama")
                    || lower.starts_with("libggml")
                    || lower.starts_with("libmtmd"))
        }
        _ => {
            (lower.ends_with(".so") || lower.contains(".so."))
                && (lower.starts_with("libllama")
                    || lower.starts_with("libggml")
                    || lower.starts_with("libmtmd"))
        }
    }
}

fn is_cpu_variant_lib(file_name: &str, target_os: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    match target_os {
        "windows" => lower.starts_with("ggml-cpu-") && lower.ends_with(".dll"),
        "macos" => {
            lower.starts_with("libggml-cpu-")
                && (lower.ends_with(".dylib") || lower.ends_with(".so"))
        }
        _ => {
            lower.starts_with("libggml-cpu-") && (lower.ends_with(".so") || lower.contains(".so."))
        }
    }
}

fn copy_llama_runtime_libs(files: &[PathBuf], dst_dir: &Path, target_os: &str) {
    let names: std::collections::HashSet<_> = files
        .iter()
        .map(|p| p.file_name().unwrap().to_str().unwrap())
        .collect();
    assert_eq!(names.len(), files.len(), "Ambiguous llama runtime manifest");
    for entry in fs::read_dir(dst_dir)
        .expect("Cannot inspect runtime destination")
        .flatten()
    {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let backend = is_cpu_variant_lib(&name, target_os)
            || ["ggml-cpu", "ggml-vulkan", "ggml-metal"]
                .iter()
                .any(|prefix| is_base_backend_lib(&name, target_os, prefix));
        if backend && !names.contains(name.as_ref()) {
            fs::remove_file(entry.path()).expect("Cannot remove stale llama runtime");
        }
    }
    for path in files {
        let name = path.file_name().unwrap().to_str().unwrap();
        let dst = dst_dir.join(name);
        if path == &dst {
            continue;
        }
        #[cfg(unix)]
        if let Some(link) = same_dir_symlink_target(path, name, &names) {
            if fs::read_link(&dst).is_ok_and(|old| old == link) {
                continue;
            }
            let _ = fs::remove_file(&dst);
            std::os::unix::fs::symlink(link, &dst).expect("Cannot stage llama alias");
            continue;
        }
        // Never overwrite a hard link into a different Cargo build.
        if !dst.is_symlink()
            && fs::metadata(&dst).is_ok_and(|m| m.len() == fs::metadata(path).unwrap().len())
            && fs::read(&dst).ok() == Some(fs::read(path).unwrap())
        {
            continue;
        }
        if dst.exists() || dst.is_symlink() {
            fs::remove_file(&dst).expect("Cannot replace staged llama library");
        }
        fs::copy(path, &dst).unwrap_or_else(|e| panic!("Cannot stage {}: {e}", dst.display()));
    }
}

#[cfg(unix)]
fn same_dir_symlink_target(
    path: &Path,
    file_name: &str,
    staged_names: &std::collections::HashSet<&str>,
) -> Option<PathBuf> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_symlink() {
        return None;
    }
    let link_target = fs::read_link(path).ok()?;
    let target_name = link_target.to_str()?;
    if Path::new(target_name).file_name().and_then(|n| n.to_str()) == Some(target_name)
        && target_name != file_name
        && staged_names.contains(target_name)
    {
        Some(link_target)
    } else {
        None
    }
}

fn is_version_suffix(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

fn is_base_backend_lib(file_name: &str, target_os: &str, prefix: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    let lib_prefix = format!("lib{prefix}");
    match target_os {
        "windows" => lower == format!("{prefix}.dll") || lower == format!("{lib_prefix}.dll"),
        "macos" => {
            lower == format!("{lib_prefix}.so")
                || lower == format!("{lib_prefix}.dylib")
                || lower
                    .strip_prefix(&format!("{lib_prefix}."))
                    .and_then(|rest| rest.strip_suffix(".dylib"))
                    .is_some_and(is_version_suffix)
        }
        _ => {
            lower == format!("{lib_prefix}.so")
                || lower
                    .strip_prefix(&format!("{lib_prefix}.so."))
                    .is_some_and(is_version_suffix)
        }
    }
}
