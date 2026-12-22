use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=LLAMA_CPP_LIB_DIR");
    println!("cargo:rerun-if-env-changed=LLAMA_BUILD_SHARED_LIBS");

    if env::var("LLAMA_BUILD_SHARED_LIBS").as_deref() == Ok("0") {
        return;
    }

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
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

    let Some((source_dir, backends_dir)) = find_llama_runtime_dirs(&profile_dir, &target_os) else {
        return;
    };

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
    let _ = fs::create_dir_all(&deps_dir);

    copy_llama_runtime_libs(
        &source_dir,
        backends_dir.as_deref(),
        &profile_dir,
        &target_os,
    );
    copy_llama_runtime_libs(&source_dir, backends_dir.as_deref(), &deps_dir, &target_os);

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

fn find_llama_runtime_dirs(
    profile_dir: &Path,
    target_os: &str,
) -> Option<(PathBuf, Option<PathBuf>)> {
    // Prefer libraries freshly built by llama-cpp-sys-2 over LLAMA_CPP_LIB_DIR
    // fallback binaries so self-compiled GPU backends and matching ABIs are used.
    if let Some(compiled_dirs) = find_compiled_llama_runtime_dirs(profile_dir, target_os) {
        return Some(compiled_dirs);
    }

    if let Ok(explicit_dir) = env::var("LLAMA_CPP_LIB_DIR") {
        let explicit_path = PathBuf::from(explicit_dir);
        let backends_dir = explicit_path
            .join("backends")
            .is_dir()
            .then(|| explicit_path.join("backends"));
        for candidate in [
            explicit_path.clone(),
            explicit_path.join("bin"),
            explicit_path.join("lib"),
        ] {
            if find_anchor_library(&candidate, target_os).is_some() {
                return Some((candidate, backends_dir));
            }
        }
    }

    None
}

fn collect_llama_sys_out_dirs(build_dir: &Path) -> Vec<PathBuf> {
    let mut out_dirs = Vec::new();
    let push_out_dir = |package_dir: PathBuf, out: &mut Vec<PathBuf>| {
        let out_dir = package_dir.join("out");
        if out_dir.is_dir() {
            out.push(out_dir);
        }
    };

    let nested_root = build_dir.join("llama-cpp-sys-2");
    if nested_root.is_dir()
        && let Ok(entries) = fs::read_dir(&nested_root)
    {
        for entry in entries.flatten() {
            push_out_dir(entry.path(), &mut out_dirs);
        }
    }

    if let Ok(entries) = fs::read_dir(build_dir) {
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("llama-cpp-sys-2-"))
            {
                push_out_dir(entry.path(), &mut out_dirs);
            }
        }
    }

    out_dirs
}

fn find_compiled_llama_runtime_dirs(
    profile_dir: &Path,
    target_os: &str,
) -> Option<(PathBuf, Option<PathBuf>)> {
    let build_dir = profile_dir.join("build");
    if !build_dir.is_dir() {
        return None;
    }

    let out_dirs = collect_llama_sys_out_dirs(&build_dir);

    let want_vulkan = cfg!(feature = "vulkan") && target_os != "macos";
    let want_metal = cfg!(feature = "metal") && target_os == "macos";
    let mut best: Option<(bool, SystemTime, PathBuf, Option<PathBuf>)> = None;

    for out_dir in out_dirs {
        let backends_candidate = out_dir.join("backends");
        let backends_dir = backends_candidate.is_dir().then_some(backends_candidate);
        let subdirs = match target_os {
            "windows" => [out_dir.join("bin"), out_dir.join("lib"), out_dir.clone()],
            _ => [out_dir.join("lib"), out_dir.join("lib64"), out_dir.clone()],
        };
        for dir in subdirs {
            let Some(anchor_mtime) = find_anchor_library(&dir, target_os) else {
                continue;
            };
            let has_vulkan = dir_has_vulkan_backend(&dir, target_os)
                || backends_dir
                    .as_deref()
                    .is_some_and(|b| dir_has_vulkan_backend(b, target_os));
            let has_metal = dir_has_metal_backend(&dir, target_os)
                || backends_dir
                    .as_deref()
                    .is_some_and(|b| dir_has_metal_backend(b, target_os));
            let backend_matches = if want_vulkan {
                has_vulkan
            } else if want_metal {
                has_metal
            } else {
                !has_vulkan && !has_metal
            };

            let replace = match &best {
                None => true,
                Some((best_match, best_mtime, _, _)) => {
                    (backend_matches && !best_match)
                        || (backend_matches == *best_match && anchor_mtime > *best_mtime)
                }
            };
            if replace {
                best = Some((backend_matches, anchor_mtime, dir, backends_dir.clone()));
            }
        }
    }

    best.map(|(_, _, dir, backends)| (dir, backends))
}

fn find_anchor_library(dir: &Path, target_os: &str) -> Option<SystemTime> {
    if !dir.is_dir() {
        return None;
    }
    let candidates: &[&str] = match target_os {
        "windows" => &["llama.dll", "libllama.dll"],
        "macos" => &["libllama.dylib"],
        _ => &["libllama.so"],
    };
    for name in candidates {
        let path = dir.join(name);
        if path.is_file() {
            return path
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .or(Some(SystemTime::UNIX_EPOCH));
        }
    }
    None
}

fn dir_has_vulkan_backend(dir: &Path, target_os: &str) -> bool {
    let candidates: &[&str] = match target_os {
        "windows" => &["ggml-vulkan.dll", "libggml-vulkan.dll"],
        "macos" => &["libggml-vulkan.dylib"],
        _ => &["libggml-vulkan.so"],
    };
    candidates.iter().any(|name| dir.join(name).is_file())
}

fn dir_has_metal_backend(dir: &Path, target_os: &str) -> bool {
    target_os == "macos" && dir.join("libggml-metal.dylib").is_file()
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
            (lower.ends_with(".dylib") || lower.contains(".dylib."))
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

fn dir_has_cpu_variants(dir: &Path, target_os: &str) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path = entry.path();
        path.is_file()
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| is_cpu_variant_lib(name, target_os))
    })
}

fn is_cpu_variant_lib(file_name: &str, target_os: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    match target_os {
        "windows" => lower.starts_with("ggml-cpu-") && lower.ends_with(".dll"),
        "macos" => {
            lower.starts_with("libggml-cpu-")
                && (lower.ends_with(".dylib") || lower.contains(".dylib."))
        }
        _ => {
            lower.starts_with("libggml-cpu-") && (lower.ends_with(".so") || lower.contains(".so."))
        }
    }
}

fn copy_llama_runtime_libs(
    src_dir: &Path,
    backends_dir: Option<&Path>,
    dst_dir: &Path,
    target_os: &str,
) {
    if src_dir == dst_dir && backends_dir.is_none() {
        return;
    }
    let src_has_vulkan = dir_has_vulkan_backend(src_dir, target_os)
        || backends_dir.is_some_and(|b| dir_has_vulkan_backend(b, target_os));
    let dst_had_vulkan = dir_has_vulkan_backend(dst_dir, target_os);
    let src_has_metal = dir_has_metal_backend(src_dir, target_os)
        || backends_dir.is_some_and(|b| dir_has_metal_backend(b, target_os));
    let dst_had_metal = dir_has_metal_backend(dst_dir, target_os);
    let src_has_cpu_variants = dir_has_cpu_variants(src_dir, target_os)
        || backends_dir.is_some_and(|b| dir_has_cpu_variants(b, target_os));
    let dst_had_cpu_variants = dir_has_cpu_variants(dst_dir, target_os);
    let backend_switched = (src_has_vulkan != dst_had_vulkan)
        || (src_has_metal != dst_had_metal)
        || (src_has_cpu_variants != dst_had_cpu_variants);

    if let Ok(dst_entries) = fs::read_dir(dst_dir) {
        for entry in dst_entries.flatten() {
            let path = entry.path();
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let stale_vulkan =
                !src_has_vulkan && is_base_backend_lib(file_name, target_os, "ggml-vulkan");
            let stale_metal =
                !src_has_metal && is_base_backend_lib(file_name, target_os, "ggml-metal");
            let stale_cpu_variant =
                !src_has_cpu_variants && is_cpu_variant_lib(file_name, target_os);
            let stale_single_cpu =
                src_has_cpu_variants && is_base_backend_lib(file_name, target_os, "ggml-cpu");
            if stale_vulkan || stale_metal || stale_cpu_variant || stale_single_cpu {
                let _ = fs::remove_file(&path);
            }
        }
    }

    let mut dirs_to_copy = Vec::new();
    if src_dir != dst_dir {
        dirs_to_copy.push(src_dir);
    }
    if let Some(backends) = backends_dir
        && backends != dst_dir
        && backends != src_dir
    {
        dirs_to_copy.push(backends);
    }

    let mut candidate_files: Vec<(PathBuf, String)> = Vec::new();
    for dir in dirs_to_copy {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !is_llama_runtime_lib(file_name, target_os) {
                continue;
            }
            let file_name = file_name.to_owned();
            candidate_files.push((path, file_name));
        }
    }

    #[cfg(unix)]
    let staged_names: std::collections::HashSet<&str> = candidate_files
        .iter()
        .map(|(_, name)| name.as_str())
        .collect();

    for (path, file_name) in &candidate_files {
        let dst = dst_dir.join(file_name);
        #[cfg(unix)]
        if let Some(link_target) = same_dir_symlink_target(path, file_name, &staged_names) {
            let already_linked = fs::symlink_metadata(&dst)
                .is_ok_and(|meta| meta.file_type().is_symlink())
                && fs::read_link(&dst).is_ok_and(|existing| existing == link_target);
            if backend_switched || !already_linked {
                let _ = fs::remove_file(&dst);
                let _ = std::os::unix::fs::symlink(&link_target, &dst);
            }
            continue;
        }
        if backend_switched || should_copy(path, &dst) {
            // Unlink before copying so hard links created by llama-cpp-sys-2 are
            // never truncated and overwritten in place.
            let _ = fs::remove_file(&dst);
            let _ = fs::copy(path, &dst);
        }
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
            lower == format!("{lib_prefix}.dylib")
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

fn should_copy(src: &Path, dst: &Path) -> bool {
    let Ok(dst_meta) = fs::metadata(dst) else {
        return true;
    };
    let Ok(src_meta) = fs::metadata(src) else {
        return false;
    };
    if src_meta.len() != dst_meta.len() {
        return true;
    }
    match (src_meta.modified(), dst_meta.modified()) {
        (Ok(src_time), Ok(dst_time)) => src_time > dst_time,
        _ => true,
    }
}
