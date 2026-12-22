use std::collections::BTreeMap;
#[cfg(not(target_os = "windows"))]
use std::ffi::CString;
use std::path::{Path, PathBuf};
/// Matches `GGML_BACKEND_API_VERSION` in pinned `llama-cpp-sys-2 = "=0.1.161"`.
#[cfg(target_os = "windows")]
const GGML_BACKEND_API_VERSION: std::ffi::c_int = 3;

/// RAII guard suppressing Windows critical-error / missing-entry-point modal
/// dialogs on the current thread while probing or loading optional DLLs.
#[cfg(target_os = "windows")]
pub(crate) struct WindowsErrorDialogGuard {
    old_mode: u32,
    restorable: bool,
}

#[cfg(target_os = "windows")]
impl WindowsErrorDialogGuard {
    pub(crate) fn suppress_critical_errors() -> Self {
        const SEM_FAILCRITICALERRORS: u32 = 0x0001;
        const SEM_NOGPFAULTERRORBOX: u32 = 0x0002;
        const SEM_NOOPENFILEERRORBOX: u32 = 0x8000;

        unsafe extern "system" {
            fn SetThreadErrorMode(dwNewMode: u32, lpOldMode: *mut u32) -> i32;
        }

        let mut old_mode = 0u32;
        let ok = unsafe {
            SetThreadErrorMode(
                SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX,
                &mut old_mode,
            )
        };
        Self {
            old_mode,
            restorable: ok != 0,
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for WindowsErrorDialogGuard {
    fn drop(&mut self) {
        if self.restorable {
            unsafe extern "system" {
                fn SetThreadErrorMode(dwNewMode: u32, lpOldMode: *mut u32) -> i32;
            }
            unsafe {
                let _ = SetThreadErrorMode(self.old_mode, std::ptr::null_mut());
            }
        }
    }
}

/// Ensures the best dynamic CPU backend module is loaded before `LlamaBackend::init()`
/// so `llama_backend_init()` does not fall back to `ggml_backend_load_all()` (which
/// would load GPU modules without our subprocess guards).
pub(crate) fn load_dynamic_cpu_backend_if_needed() -> Result<(), String> {
    if option_env!("SONA_LLAMA_CPP_BACKENDS_DIR").is_none() {
        return Ok(());
    }

    let cpu_registered = || unsafe {
        !llama_cpp_sys_2::ggml_backend_dev_by_type(llama_cpp_sys_2::GGML_BACKEND_DEVICE_TYPE_CPU)
            .is_null()
    };
    if cpu_registered() {
        return Ok(());
    }
    let dirs = collect_backend_search_dirs();
    for path in ranked_cpu_modules(&dirs) {
        if load_ggml_backend_file(&path).is_some() && cpu_registered() {
            log::info!("[llama-cpp] loaded CPU backend {}", path.display());
            return Ok(());
        }
        log::warn!(
            "[llama-cpp] CPU backend {} failed, trying fallback",
            path.display()
        );
    }
    Err(format!(
        "No usable CPU backend in {dirs:?}, refusing ggml_backend_load_all()"
    ))
}

// Process-lifetime modules remain resident. The CUDA addon is explicitly
// unregistered under the registry write lock after its final model lease ends.
pub(crate) struct Registration {
    reg: usize,
    #[cfg(target_os = "windows")]
    handle: usize,
}

impl Registration {
    /// The registry write lock keeps indices and registrations stable. Full
    /// device properties (including free VRAM) were checked in the child.
    pub(crate) fn device_indices(&self) -> Vec<usize> {
        use llama_cpp_sys_2 as sys;
        let mut discrete = Vec::new();
        let mut integrated = Vec::new();
        unsafe {
            for index in 0..sys::ggml_backend_dev_count() {
                let device = sys::ggml_backend_dev_get(index);
                if sys::ggml_backend_dev_backend_reg(device) as usize != self.reg {
                    continue;
                }
                match sys::ggml_backend_dev_type(device) {
                    sys::GGML_BACKEND_DEVICE_TYPE_GPU => discrete.push(index),
                    sys::GGML_BACKEND_DEVICE_TYPE_IGPU => integrated.push(index),
                    _ => {}
                }
            }
        }
        if discrete.is_empty() {
            integrated
        } else {
            discrete
        }
    }

    pub(crate) fn unload(self) {
        unsafe { llama_cpp_sys_2::ggml_backend_unload(self.reg as _) };
        #[cfg(target_os = "windows")]
        unsafe {
            unsafe extern "system" {
                fn FreeLibrary(module: *mut std::ffi::c_void) -> i32;
            }
            FreeLibrary(self.handle as _);
        }
    }
}

pub(crate) fn load_ggml_backend_file(path: &Path) -> Option<Registration> {
    #[cfg(target_os = "windows")]
    {
        let _guard = WindowsErrorDialogGuard::suppress_critical_errors();
        // Always load via UTF-16 `LoadLibraryExW` + `ggml_backend_register` directly
        // on Windows: it avoids `ggml_backend_load(const char*)`'s ANSI code-page
        // path decoding, searches the backend's own directory for sibling DLLs, and
        // ensures `ggml_backend_init()` is never executed twice on failure.
        load_ggml_backend_via_wide_api(path)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let c_path = CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
        let reg = unsafe { llama_cpp_sys_2::ggml_backend_load(c_path.as_ptr()) };
        (!reg.is_null()).then_some(Registration { reg: reg as usize })
    }
}

/// Loads a ggml backend DLL via UTF-16 `LoadLibraryExW` and registers it with
/// `ggml_backend_register`, bypassing `ggml_backend_load(const char*)`'s ANSI
/// code-page path decoding on Windows.
#[cfg(target_os = "windows")]
fn load_ggml_backend_via_wide_api(path: &Path) -> Option<Registration> {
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
        fn GetProcAddress(
            hModule: *mut std::ffi::c_void,
            lpProcName: *const std::ffi::c_char,
        ) -> *mut std::ffi::c_void;
        fn FreeLibrary(hLibModule: *mut std::ffi::c_void) -> i32;
    }

    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let handle = unsafe {
        let h = LoadLibraryExW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        );
        if h.is_null() {
            LoadLibraryW(wide.as_ptr())
        } else {
            h
        }
    };
    if handle.is_null() {
        return None;
    }

    let score_sym = unsafe { GetProcAddress(handle, c"ggml_backend_score".as_ptr()) };
    if !score_sym.is_null() {
        type ScoreFn = unsafe extern "C" fn() -> std::ffi::c_int;
        let score_fn: ScoreFn = unsafe { std::mem::transmute(score_sym) };
        if unsafe { score_fn() } == 0 {
            unsafe {
                let _ = FreeLibrary(handle);
            }
            return None;
        }
    }

    let init_sym = unsafe { GetProcAddress(handle, c"ggml_backend_init".as_ptr()) };
    if init_sym.is_null() {
        unsafe {
            let _ = FreeLibrary(handle);
        }
        return None;
    }

    type InitFn = unsafe extern "C" fn() -> *mut std::ffi::c_void;
    let init_fn: InitFn = unsafe { std::mem::transmute(init_sym) };
    let reg = unsafe { init_fn() };
    if reg.is_null() {
        unsafe {
            let _ = FreeLibrary(handle);
        }
        return None;
    }

    // `api_version` is the first `int` field of `struct ggml_backend_reg`.
    let api_version = unsafe { *(reg as *const std::ffi::c_int) };
    if api_version != GGML_BACKEND_API_VERSION {
        log::warn!(
            "[llama-cpp] incompatible ggml backend API version for {}: backend={api_version} expected={GGML_BACKEND_API_VERSION}",
            path.display()
        );
        unsafe {
            let _ = FreeLibrary(handle);
        }
        return None;
    }

    // Intentionally retain `handle` for the lifetime of the process since
    // `ggml_backend_register` does not take ownership of the module handle.
    unsafe { llama_cpp_sys_2::ggml_backend_register(reg.cast()) };
    Some(Registration {
        reg: reg as usize,
        handle: handle as usize,
    })
}

pub(crate) fn collect_backend_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut push_unique = |dir: PathBuf| {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    };

    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(parent) = exe_path.parent() {
            push_unique(parent.to_path_buf());
            #[cfg(target_os = "linux")]
            if let Some(grandparent) = parent.parent() {
                push_unique(grandparent.join("lib").join("sona"));
            }
            #[cfg(target_os = "macos")]
            if let Some(contents) = parent.parent() {
                push_unique(contents.join("Frameworks"));
            }
            push_unique(parent.join("backends"));
        }
        #[cfg(target_os = "windows")]
        for dir in crate::collect_windows_runtime_candidate_dirs(&exe_path) {
            push_unique(dir.clone());
            if let Some(parent) = dir.parent() {
                push_unique(parent.join("backends"));
            }
        }
        #[cfg(not(target_os = "windows"))]
        if let Some(parent) = exe_path.parent() {
            if parent.file_name().and_then(|n| n.to_str()) == Some("deps")
                && let Some(profile_dir) = parent.parent()
            {
                push_unique(profile_dir.to_path_buf());
            } else {
                push_unique(parent.join("deps"));
            }
        }
    }

    if let Some(backends_dir) = option_env!("SONA_LLAMA_CPP_BACKENDS_DIR") {
        push_unique(PathBuf::from(backends_dir));
    }
    if let Some(build_time_dir) = option_env!("SONA_LLAMA_CPP_LIB_DIR") {
        let path = PathBuf::from(build_time_dir);
        push_unique(path.clone());
        if let Some(parent) = path.parent() {
            push_unique(parent.join("backends"));
        }
    }
    if let Some(lib_dir) = std::env::var_os("LLAMA_CPP_LIB_DIR") {
        let path = PathBuf::from(lib_dir);
        push_unique(path.join("backends"));
        push_unique(path.join("bin"));
        push_unique(path.join("lib"));
        push_unique(path);
    }

    dirs
}

fn is_cpu_variant_filename(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    #[cfg(target_os = "windows")]
    {
        lower.starts_with("ggml-cpu-") && lower.ends_with(".dll")
    }
    #[cfg(not(target_os = "windows"))]
    {
        lower.starts_with("libggml-cpu-") && (lower.ends_with(".so") || lower.contains(".so."))
    }
}

fn cpu_variant_canonical_key(file_name: &str) -> String {
    let lower = file_name.to_ascii_lowercase();
    #[cfg(not(target_os = "windows"))]
    if let Some(idx) = lower.find(".so.") {
        return lower[..idx + 3].to_owned();
    }
    lower
}

fn deduplicate_cpu_variants(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut by_key: BTreeMap<String, PathBuf> = BTreeMap::new();
    for path in paths {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let key = cpu_variant_canonical_key(name);
        let is_unversioned = name.to_ascii_lowercase() == key;
        match by_key.get(&key) {
            None => {
                by_key.insert(key, path);
            }
            Some(existing) => {
                let existing_unversioned = existing
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.to_ascii_lowercase() == key);
                if is_unversioned && !existing_unversioned {
                    by_key.insert(key, path);
                }
            }
        }
    }
    by_key.into_values().collect()
}

fn cpu_base_filename() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "ggml-cpu.dll"
    }
    #[cfg(not(target_os = "windows"))]
    {
        "libggml-cpu.so"
    }
}

fn vulkan_module_filenames() -> &'static [&'static str] {
    #[cfg(target_os = "windows")]
    {
        &["ggml-vulkan.dll", "libggml-vulkan.dll"]
    }
    #[cfg(not(target_os = "windows"))]
    {
        &["libggml-vulkan.so"]
    }
}

pub(crate) fn find_vulkan_backend_module(search_dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in search_dirs {
        if !dir.is_dir() {
            continue;
        }
        for name in vulkan_module_filenames() {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        #[cfg(not(target_os = "windows"))]
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file()
                    && let Some(name) = path.file_name().and_then(|n| n.to_str())
                    && name.starts_with("libggml-vulkan.so.")
                {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn ranked_cpu_modules(search_dirs: &[PathBuf]) -> Vec<PathBuf> {
    // Prefer the installed runtime over development paths, even if a stale
    // development module advertises a higher score.
    for dir in search_dirs {
        if !dir.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let variants = deduplicate_cpu_variants(
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.is_file()
                        && path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(is_cpu_variant_filename)
                })
                .collect(),
        );

        let base = dir.join(cpu_base_filename());
        if variants.is_empty() && !base.is_file() {
            continue;
        }
        let mut modules = rank_candidates(variants, query_ggml_backend_score);
        if base.is_file() {
            modules.push(base);
        }
        return modules;
    }
    Vec::new()
}

fn rank_candidates(paths: Vec<PathBuf>, score: impl Fn(&Path) -> Option<i32>) -> Vec<PathBuf> {
    let mut ranked: Vec<_> = paths
        .into_iter()
        .filter_map(|path| {
            score(&path)
                .filter(|s| *s > 0)
                .map(|s| (std::cmp::Reverse(s), path))
        })
        .collect();
    ranked.sort();
    ranked.into_iter().map(|(_, path)| path).collect()
}

#[cfg(target_os = "windows")]
fn query_ggml_backend_score(path: &Path) -> Option<i32> {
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
        fn GetProcAddress(
            hModule: *mut std::ffi::c_void,
            lpProcName: *const std::ffi::c_char,
        ) -> *mut std::ffi::c_void;
        fn FreeLibrary(hLibModule: *mut std::ffi::c_void) -> i32;
    }

    let _guard = WindowsErrorDialogGuard::suppress_critical_errors();
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let handle = unsafe {
        let h = LoadLibraryExW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        );
        if h.is_null() {
            LoadLibraryW(wide.as_ptr())
        } else {
            h
        }
    };
    if handle.is_null() {
        return None;
    }

    let score_sym = unsafe { GetProcAddress(handle, c"ggml_backend_score".as_ptr()) };
    let score = if !score_sym.is_null() {
        type ScoreFn = unsafe extern "C" fn() -> std::ffi::c_int;
        let f: ScoreFn = unsafe { std::mem::transmute(score_sym) };
        Some(unsafe { f() })
    } else {
        None
    };

    unsafe {
        let _ = FreeLibrary(handle);
    }
    score
}

#[cfg(unix)]
fn query_ggml_backend_score(path: &Path) -> Option<i32> {
    const RTLD_NOW: std::ffi::c_int = 0x0002;
    const RTLD_LOCAL: std::ffi::c_int = 0x0000;

    unsafe extern "C" {
        fn dlopen(
            filename: *const std::ffi::c_char,
            flags: std::ffi::c_int,
        ) -> *mut std::ffi::c_void;
        fn dlsym(
            handle: *mut std::ffi::c_void,
            symbol: *const std::ffi::c_char,
        ) -> *mut std::ffi::c_void;
        fn dlclose(handle: *mut std::ffi::c_void) -> std::ffi::c_int;
    }

    let c_path = CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
    let handle = unsafe { dlopen(c_path.as_ptr(), RTLD_NOW | RTLD_LOCAL) };
    if handle.is_null() {
        return None;
    }

    let score_sym = unsafe { dlsym(handle, c"ggml_backend_score".as_ptr()) };
    let score = if !score_sym.is_null() {
        type ScoreFn = unsafe extern "C" fn() -> std::ffi::c_int;
        let f: ScoreFn = unsafe { std::mem::transmute(score_sym) };
        Some(unsafe { f() })
    } else {
        None
    };

    unsafe {
        let _ = dlclose(handle);
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cpu_fallback_keeps_compatible_variants_in_score_order() {
        let paths = ["1", "0", "5", "3", "broken"].map(PathBuf::from);
        let ranked = rank_candidates(paths.to_vec(), |path| path.to_str()?.parse().ok());
        assert_eq!(ranked, ["5", "3", "1"].map(PathBuf::from));
    }

    #[test]
    fn cpu_variant_filename_matching_matches_current_platform() {
        #[cfg(target_os = "windows")]
        {
            assert!(is_cpu_variant_filename("ggml-cpu-haswell.dll"));
            assert!(is_cpu_variant_filename("ggml-cpu-x64.dll"));
            assert!(!is_cpu_variant_filename("ggml-cpu.dll"));
            assert!(!is_cpu_variant_filename("ggml-vulkan.dll"));
        }
        #[cfg(not(target_os = "windows"))]
        {
            assert!(is_cpu_variant_filename("libggml-cpu-haswell.so"));
            assert!(is_cpu_variant_filename("libggml-cpu-haswell.so.0"));
            assert!(is_cpu_variant_filename("libggml-cpu-haswell.so.0.9.4"));
            assert!(is_cpu_variant_filename("libggml-cpu-x64.so"));
            assert!(!is_cpu_variant_filename("libggml-cpu.so"));
            assert!(!is_cpu_variant_filename("libggml-vulkan.so"));

            let deduped = deduplicate_cpu_variants(vec![
                PathBuf::from("/lib/libggml-cpu-haswell.so.0.9.4"),
                PathBuf::from("/lib/libggml-cpu-haswell.so.0"),
                PathBuf::from("/lib/libggml-cpu-haswell.so"),
                PathBuf::from("/lib/libggml-cpu-x64.so.0"),
            ]);
            assert_eq!(
                deduped,
                vec![
                    PathBuf::from("/lib/libggml-cpu-haswell.so"),
                    PathBuf::from("/lib/libggml-cpu-x64.so.0"),
                ]
            );
        }
    }
}
