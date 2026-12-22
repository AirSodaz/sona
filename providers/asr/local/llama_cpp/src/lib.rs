pub mod adapter;
pub mod batch;
pub mod llm;
pub mod streaming;
pub mod translation;
pub mod vulkan_probe;

/// Decodes one token into `output`, replacing its previous contents.
///
/// `decode_to_string` writes only into spare capacity and never grows the
/// string, so the bound must be reserved first. The bound also accounts for a
/// partial UTF-8 sequence carried over from the previous token.
pub(crate) fn decode_piece_into(
    decoder: &mut encoding_rs::Decoder,
    bytes: &[u8],
    output: &mut String,
) {
    output.clear();
    output.reserve(
        decoder
            .max_utf8_buffer_length(bytes.len())
            .expect("token output is too large to decode"),
    );
    let (result, read, _) = decoder.decode_to_string(bytes, output, false);
    assert!(
        matches!(result, encoding_rs::CoderResult::InputEmpty) && read == bytes.len(),
        "UTF-8 decoder capacity bound must consume the complete token"
    );
}

pub use adapter::LlamaCppAdapter;
pub use batch::{
    LlamaGpuBackend, LlamaRuntimeError, begin_cuda_backend_mutation, begin_cuda_model_load,
    clear_all_llama_models, effective_llama_execution_provider,
    effective_llama_execution_provider_for_backend, effective_llama_gpu_offload_ratio,
    gpu_backend_available, gpu_backend_capabilities, model_params_for_backend,
    prune_idle_llama_models, register_active_cuda_model, reload_cuda_backend, unload_cuda_backend,
};
pub use llama_cpp_2;
pub use llm::{
    LlamaCppLlmEngine, LlamaModelHandle, LlamaModelProvider, clear_all_llm_models,
    prune_idle_llm_models,
};
pub use streaming::{LlamaCppStreamingFactory, Qwen3PseudoStreamDecoder};
pub use translation::LlamaCppTranslationAdapter;
pub use vulkan_probe::{
    enable_subprocess_vulkan_probe, gpu_backend_capabilities_with_vulkan_reason,
    maybe_run_vulkan_probe_child, vulkan_unavailable_reason,
};

/// Preloads llama.cpp / ggml / mtmd shared libraries on Windows before any
/// delay-loaded FFI call when they are not located next to the executable
/// (for example in Cargo dev/test binaries under `target/<profile>/build/...`).
#[cfg(target_os = "windows")]
pub(crate) fn ensure_windows_runtime_dlls() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        #[cfg(feature = "vulkan")]
        const CORE_DLLS: &[&str] = &[
            "ggml-base.dll",
            "ggml.dll",
            "llama.dll",
            "llama-common.dll",
            "mtmd.dll",
        ];
        #[cfg(not(feature = "vulkan"))]
        const CORE_DLLS: &[&str] = &[
            "ggml-base.dll",
            "ggml-cpu.dll",
            "ggml.dll",
            "llama.dll",
            "llama-common.dll",
            "mtmd.dll",
        ];
        #[cfg(feature = "vulkan")]
        const LOAD_ORDER_DLLS: &[&str] = &[
            "ggml-base.dll",
            "ggml.dll",
            "llama.dll",
            "llama-common.dll",
            "mtmd.dll",
        ];
        #[cfg(not(feature = "vulkan"))]
        const LOAD_ORDER_DLLS: &[&str] = &[
            "ggml-base.dll",
            "ggml-cpu.dll",
            "ggml.dll",
            "llama.dll",
            "llama-common.dll",
            "mtmd.dll",
        ];

        let Ok(exe_path) = std::env::current_exe() else {
            return;
        };
        if exe_path
            .parent()
            .is_some_and(|dir| dir_has_all_dlls(dir, CORE_DLLS))
        {
            return;
        }

        let candidate_dirs = collect_windows_runtime_candidate_dirs(&exe_path);
        let Some(dll_dir) = candidate_dirs
            .into_iter()
            .find(|dir| dir_has_all_dlls(dir, CORE_DLLS))
        else {
            return;
        };

        use std::os::windows::ffi::OsStrExt;
        const LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR: u32 = 0x0000_0100;
        const LOAD_LIBRARY_SEARCH_DEFAULT_DIRS: u32 = 0x0000_1000;

        unsafe extern "system" {
            fn LoadLibraryExW(
                lpLibFileName: *const u16,
                hFile: *mut std::ffi::c_void,
                dwFlags: u32,
            ) -> *mut std::ffi::c_void;
            fn LoadLibraryW(lpLibFileName: *const u16) -> *mut std::ffi::c_void;
        }

        let _dialog_guard = vulkan_probe::WindowsErrorDialogGuard::suppress_critical_errors();

        for dll_name in LOAD_ORDER_DLLS {
            let dll_path = dll_dir.join(dll_name);
            if !dll_path.is_file() {
                continue;
            }
            let wide: Vec<u16> = dll_path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            // SAFETY: `wide` is a NUL-terminated UTF-16 path pointing to an existing DLL,
            // loaded in topological dependency order before any delay-loaded symbol executes.
            unsafe {
                let handle = LoadLibraryExW(
                    wide.as_ptr(),
                    std::ptr::null_mut(),
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
                );
                if handle.is_null() {
                    let _ = LoadLibraryW(wide.as_ptr());
                }
            }
        }
    });
}

#[cfg(target_os = "windows")]
fn dir_has_all_dlls(dir: &std::path::Path, required: &[&str]) -> bool {
    dir.is_dir() && required.iter().all(|name| dir.join(name).is_file())
}

#[cfg(target_os = "windows")]
fn find_cargo_build_profile_dir(exe_path: &std::path::Path) -> Option<std::path::PathBuf> {
    exe_path.ancestors().skip(1).find_map(|ancestor| {
        if ancestor.file_name().and_then(|n| n.to_str()) != Some("build") {
            return None;
        }
        let profile_dir = ancestor.parent()?;
        let is_profile_dir = profile_dir.join("deps").is_dir()
            || profile_dir
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| matches!(name, "debug" | "release"));
        is_profile_dir.then(|| profile_dir.to_path_buf())
    })
}

#[cfg(target_os = "windows")]
pub(crate) fn collect_windows_runtime_candidate_dirs(
    exe_path: &std::path::Path,
) -> Vec<std::path::PathBuf> {
    let mut candidate_dirs = Vec::new();
    let parent = exe_path.parent();
    if parent.and_then(|p| p.file_name()).and_then(|n| n.to_str()) == Some("deps") {
        if let Some(profile_dir) = parent.and_then(|p| p.parent()) {
            candidate_dirs.push(profile_dir.to_path_buf());
            collect_llama_sys_out_bin_dirs(&profile_dir.join("build"), &mut candidate_dirs);
        }
    } else if let Some(profile_dir) = find_cargo_build_profile_dir(exe_path) {
        candidate_dirs.push(profile_dir.join("deps"));
        candidate_dirs.push(profile_dir.to_path_buf());
        collect_llama_sys_out_bin_dirs(&profile_dir.join("build"), &mut candidate_dirs);
    } else if let Some(parent) = parent {
        candidate_dirs.push(parent.join("deps"));
        collect_llama_sys_out_bin_dirs(&parent.join("build"), &mut candidate_dirs);
    }
    if let Some(build_time_dir) = option_env!("SONA_LLAMA_CPP_LIB_DIR") {
        candidate_dirs.push(std::path::PathBuf::from(build_time_dir));
    }
    if let Some(lib_dir) = std::env::var_os("LLAMA_CPP_LIB_DIR") {
        let path = std::path::PathBuf::from(lib_dir);
        candidate_dirs.push(path.join("bin"));
        candidate_dirs.push(path);
    }
    candidate_dirs
}

#[cfg(target_os = "windows")]
fn collect_llama_sys_out_bin_dirs(
    build_dir: &std::path::Path,
    candidate_dirs: &mut Vec<std::path::PathBuf>,
) {
    let mut found: Vec<(std::time::SystemTime, std::path::PathBuf)> = Vec::new();
    let push_if_present =
        |package_dir: std::path::PathBuf,
         out: &mut Vec<(std::time::SystemTime, std::path::PathBuf)>| {
            let bin_dir = package_dir.join("out").join("bin");
            let anchor = bin_dir.join("llama.dll");
            if anchor.is_file() {
                let mtime = anchor
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                out.push((mtime, bin_dir));
            }
        };

    let nested_root = build_dir.join("llama-cpp-sys-2");
    if nested_root.is_dir()
        && let Ok(entries) = std::fs::read_dir(&nested_root)
    {
        for entry in entries.flatten() {
            push_if_present(entry.path(), &mut found);
        }
    }
    if let Ok(entries) = std::fs::read_dir(build_dir) {
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("llama-cpp-sys-2-"))
            {
                push_if_present(entry.path(), &mut found);
            }
        }
    }
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    candidate_dirs.extend(found.into_iter().map(|(_, dir)| dir));
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn ensure_windows_runtime_dlls() {}

#[cfg(test)]
mod tests {
    use super::decode_piece_into;

    #[test]
    fn decode_piece_handles_split_utf8_tokens() {
        let mut decoder = encoding_rs::UTF_8.new_decoder();
        let mut piece = String::new();
        decode_piece_into(&mut decoder, &[0xE4, 0xB8], &mut piece);
        assert_eq!(piece, "");
        decode_piece_into(&mut decoder, &[0xAD], &mut piece);
        assert_eq!(piece, "中");
        // Each call replaces the previous piece instead of appending to it.
        decode_piece_into(&mut decoder, b"ok", &mut piece);
        assert_eq!(piece, "ok");
    }

    #[test]
    fn runtime_backend_initializes_without_missing_dll() {
        crate::batch::get_llama_backend().expect("llama backend should initialize");
        let _ = crate::batch::gpu_backend_available();
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_runtime_candidate_dirs_resolve_cargo_nested_build_layout() {
        let exe_path = std::path::PathBuf::from(
            r"D:\workspace\target\debug\build\sona\abc123\out\tauri_appsona_lib.exe",
        );
        let dirs = super::collect_windows_runtime_candidate_dirs(&exe_path);
        assert!(dirs.contains(&std::path::PathBuf::from(r"D:\workspace\target\debug\deps")));
        assert!(dirs.contains(&std::path::PathBuf::from(r"D:\workspace\target\debug")));

        let deps_exe_path =
            std::path::PathBuf::from(r"D:\workspace\target\debug\deps\sona_core-abc123.exe");
        let deps_dirs = super::collect_windows_runtime_candidate_dirs(&deps_exe_path);
        assert!(deps_dirs.contains(&std::path::PathBuf::from(r"D:\workspace\target\debug")));
        assert!(!deps_dirs.contains(&std::path::PathBuf::from(
            r"D:\workspace\target\debug\deps\deps"
        )));

        let repo_in_build_deps =
            std::path::PathBuf::from(r"D:\build\sona\target\debug\deps\sona_core-abc123.exe");
        let repo_in_build_deps_dirs =
            super::collect_windows_runtime_candidate_dirs(&repo_in_build_deps);
        assert!(
            repo_in_build_deps_dirs
                .contains(&std::path::PathBuf::from(r"D:\build\sona\target\debug"))
        );
        assert!(!repo_in_build_deps_dirs.contains(&std::path::PathBuf::from(r"D:\deps")));

        let repo_in_build_bin = std::path::PathBuf::from(r"D:\build\sona\target\debug\sona.exe");
        let repo_in_build_bin_dirs =
            super::collect_windows_runtime_candidate_dirs(&repo_in_build_bin);
        assert!(repo_in_build_bin_dirs.contains(&std::path::PathBuf::from(
            r"D:\build\sona\target\debug\deps"
        )));
        assert!(!repo_in_build_bin_dirs.contains(&std::path::PathBuf::from(r"D:\deps")));
    }
}
