use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use sona_core::runtime::gpu::VulkanUnavailableReason;

/// Minimum Vulkan API version required by `ggml-vulkan` (Vulkan 1.2.0).
pub(crate) const VK_API_VERSION_1_2: u32 = (1 << 22) | (2 << 12);

const VULKAN_PROBE_CHILD_ENV: &str = "SONA_INTERNAL_PROBE_VULKAN_LIB";
const VULKAN_PROBE_OK_MARKER: &str = "SONA_VULKAN_PROBE_OK";
const PROBE_EXIT_LOAD_FAILED: u8 = 20;
const PROBE_EXIT_NO_DEVICE: u8 = 21;
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const PROBE_POLL_INTERVAL: Duration = Duration::from_millis(15);

static SUBPROCESS_PROBE_ENABLED: AtomicBool = AtomicBool::new(false);
static VULKAN_UNAVAILABLE_REASON: OnceLock<Option<VulkanUnavailableReason>> = OnceLock::new();

unsafe extern "C" {
    fn ggml_backend_load(path: *const std::ffi::c_char) -> *mut std::ffi::c_void;
    fn ggml_backend_reg_count() -> usize;
}

/// Opts this executable into self-reexec subprocess Vulkan probing.
///
/// Hosts (`sona` desktop and `sona-cli`) should call [`maybe_run_vulkan_probe_child`]
/// at the very top of `main()`, then call this function before any normal startup.
/// Leaving this disabled in `cargo test` harnesses prevents accidental recursive
/// spawning of test runners.
pub fn enable_subprocess_vulkan_probe() {
    SUBPROCESS_PROBE_ENABLED.store(true, Ordering::Release);
}

/// If this process was spawned as a crash-isolated Vulkan probe child, executes
/// the probe and returns the exit code to terminate `main()` immediately.
///
/// Must be called at the very start of `main()` before GUI/CLI/panic-dialog
/// initialization.
pub fn maybe_run_vulkan_probe_child() -> Option<ExitCode> {
    let raw_path = std::env::var_os(VULKAN_PROBE_CHILD_ENV)?;
    Some(run_vulkan_probe_child(&PathBuf::from(raw_path)))
}

/// Returns the cached reason Vulkan is unavailable on this runtime, or `None`
/// if Vulkan is available (or probing has not recorded an unavailability reason).
pub fn vulkan_unavailable_reason() -> Option<VulkanUnavailableReason> {
    if let Some(reason) = VULKAN_UNAVAILABLE_REASON.get() {
        return *reason;
    }
    let _ = crate::batch::get_llama_backend();
    VULKAN_UNAVAILABLE_REASON.get().copied().flatten()
}

pub(crate) fn record_vulkan_unavailable_reason(reason: Option<VulkanUnavailableReason>) {
    let _ = VULKAN_UNAVAILABLE_REASON.set(reason);
}

pub(crate) fn is_vulkan_disabled_by_env() -> bool {
    parse_disable_env_value(std::env::var_os("GGML_DISABLE_VULKAN").as_deref())
}

fn parse_disable_env_value(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_some_and(|raw| {
        let text = raw.to_string_lossy();
        let trimmed = text.trim();
        !trimmed.is_empty() && trimmed != "0" && !trimmed.eq_ignore_ascii_case("false")
    })
}

pub(crate) fn decode_vulkan_version(api_version: u32) -> (u32, u32, u32) {
    let major = (api_version >> 22) & 0x7f;
    let minor = (api_version >> 12) & 0x3ff;
    let patch = api_version & 0xfff;
    (major, minor, patch)
}

fn is_supported_vulkan_api_version(api_version: u32) -> bool {
    api_version >= VK_API_VERSION_1_2
}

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

#[cfg(target_os = "windows")]
fn suppress_process_error_dialogs_for_probe_child() {
    const SEM_FAILCRITICALERRORS: u32 = 0x0001;
    const SEM_NOGPFAULTERRORBOX: u32 = 0x0002;
    const SEM_NOOPENFILEERRORBOX: u32 = 0x8000;

    unsafe extern "system" {
        fn SetErrorMode(uMode: u32) -> u32;
    }

    unsafe {
        let current =
            SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        let _ = SetErrorMode(
            current | SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX,
        );
    }
}

/// Ensures the best dynamic CPU backend module is loaded before `LlamaBackend::init()`
/// so `llama_backend_init()` does not fall back to `ggml_backend_load_all()` (which
/// would blindly load `ggml-vulkan` without our pre-flight and subprocess guards).
pub(crate) fn load_dynamic_cpu_backend_if_needed() {
    if !cfg!(feature = "vulkan") {
        return;
    }

    // Trigger delay-load of `ggml.dll` / `ggml-base.dll` before scoring CPU modules.
    let existing = unsafe { ggml_backend_reg_count() };
    if existing > 0 {
        return;
    }

    let candidate_dirs = collect_backend_search_dirs();
    let Some(best_cpu_path) = select_best_cpu_backend_module(&candidate_dirs) else {
        log::warn!(
            "[llama-cpp] no dynamic ggml-cpu backend module found in {:?}",
            candidate_dirs
        );
        return;
    };

    if load_ggml_backend_file(&best_cpu_path).is_some() {
        log::info!(
            "[llama-cpp] loaded dynamic CPU backend from {}",
            best_cpu_path.display()
        );
    } else {
        log::warn!(
            "[llama-cpp] ggml_backend_load failed for CPU backend {}",
            best_cpu_path.display()
        );
    }
}

/// Safely probes and loads the dynamic `ggml-vulkan` backend module.
///
/// Returns `Ok(())` when at least one Vulkan GPU/iGPU device is registered, or
/// `Err(reason)` explaining why Vulkan was skipped or unavailable.
pub(crate) fn try_load_vulkan_backend() -> Result<(), VulkanUnavailableReason> {
    if !cfg!(feature = "vulkan") {
        return Err(VulkanUnavailableReason::NotCompiled);
    }
    if is_vulkan_disabled_by_env() {
        log::info!("[llama-cpp] Vulkan backend disabled by GGML_DISABLE_VULKAN");
        return Err(VulkanUnavailableReason::DisabledByEnv);
    }

    let candidate_dirs = collect_backend_search_dirs();
    let Some(vulkan_lib_path) = find_vulkan_backend_module(&candidate_dirs) else {
        log::warn!(
            "[llama-cpp] ggml-vulkan backend library not found in {:?}",
            candidate_dirs
        );
        return Err(VulkanUnavailableReason::BackendLibraryMissing);
    };

    // Layer 1: fast in-process Vulkan loader & entry-point pre-flight (< 1ms).
    let api_version = preflight_vulkan_loader()?;
    let (major, minor, patch) = decode_vulkan_version(api_version);
    log::info!(
        "[llama-cpp] Vulkan loader pre-flight passed (API {major}.{minor}.{patch}); module={}",
        vulkan_lib_path.display()
    );

    // Layer 2: crash-isolated subprocess probe (when enabled by desktop/CLI host).
    if SUBPROCESS_PROBE_ENABLED.load(Ordering::Acquire) {
        probe_vulkan_in_subprocess(&vulkan_lib_path)?;
    }

    // Load `ggml-vulkan` into the live process now that both guards passed.
    if load_ggml_backend_file(&vulkan_lib_path).is_none() {
        log::warn!(
            "[llama-cpp] ggml_backend_load returned null for {}",
            vulkan_lib_path.display()
        );
        return Err(VulkanUnavailableReason::LoadFailed);
    }

    if has_registered_vulkan_gpu_device() {
        Ok(())
    } else {
        log::info!("[llama-cpp] ggml-vulkan loaded, but reported no compatible Vulkan GPU device");
        Err(VulkanUnavailableReason::NoCompatibleDevice)
    }
}

fn has_registered_vulkan_gpu_device() -> bool {
    llama_cpp_2::list_llama_ggml_backend_devices()
        .iter()
        .any(|device| {
            matches!(
                device.device_type,
                llama_cpp_2::LlamaBackendDeviceType::Gpu
                    | llama_cpp_2::LlamaBackendDeviceType::IntegratedGpu
            ) && device.backend.trim().eq_ignore_ascii_case("vulkan")
        })
}

fn load_ggml_backend_file(path: &Path) -> Option<*mut std::ffi::c_void> {
    let c_path = CString::new(path.to_string_lossy().as_bytes()).ok()?;
    #[cfg(target_os = "windows")]
    let _guard = WindowsErrorDialogGuard::suppress_critical_errors();
    let reg = unsafe { ggml_backend_load(c_path.as_ptr()) };
    (!reg.is_null()).then_some(reg)
}

fn run_vulkan_probe_child(vulkan_lib_path: &Path) -> ExitCode {
    #[cfg(target_os = "windows")]
    {
        suppress_process_error_dialogs_for_probe_child();
        let _guard = WindowsErrorDialogGuard::suppress_critical_errors();
        execute_vulkan_probe_child_body(vulkan_lib_path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        execute_vulkan_probe_child_body(vulkan_lib_path)
    }
}

fn execute_vulkan_probe_child_body(vulkan_lib_path: &Path) -> ExitCode {
    crate::ensure_windows_runtime_dlls();
    // Ensure `ggml.dll` is delay-loaded before invoking `ggml_backend_load`.
    let _ = unsafe { ggml_backend_reg_count() };
    if load_ggml_backend_file(vulkan_lib_path).is_none() {
        return ExitCode::from(PROBE_EXIT_LOAD_FAILED);
    }
    if has_registered_vulkan_gpu_device() {
        println!("{VULKAN_PROBE_OK_MARKER}");
        ExitCode::SUCCESS
    } else {
        ExitCode::from(PROBE_EXIT_NO_DEVICE)
    }
}

fn probe_vulkan_in_subprocess(vulkan_lib_path: &Path) -> Result<(), VulkanUnavailableReason> {
    let Ok(exe_path) = std::env::current_exe() else {
        return Err(VulkanUnavailableReason::LoadFailed);
    };

    let mut command = Command::new(&exe_path);
    command
        .env(VULKAN_PROBE_CHILD_ENV, vulkan_lib_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            log::warn!(
                "[llama-cpp] failed to spawn Vulkan probe subprocess {}: {error}",
                exe_path.display()
            );
            return Err(VulkanUnavailableReason::LoadFailed);
        }
    };

    let deadline = Instant::now() + PROBE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_status)) => {
                let output = match child.wait_with_output() {
                    Ok(output) => output,
                    Err(error) => {
                        log::warn!("[llama-cpp] failed to collect Vulkan probe output: {error}");
                        return Err(VulkanUnavailableReason::ProbeCrashed);
                    }
                };
                let stdout = String::from_utf8_lossy(&output.stdout);
                let stderr = String::from_utf8_lossy(&output.stderr);
                let outcome = interpret_probe_child_result(output.status.code(), &stdout);
                if let Err(reason) = outcome {
                    log::warn!(
                        "[llama-cpp] Vulkan subprocess probe failed ({reason:?}, status={:?}): {}",
                        output.status.code(),
                        stderr.trim()
                    );
                }
                return outcome;
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    log::warn!(
                        "[llama-cpp] Vulkan subprocess probe timed out after {}ms",
                        PROBE_TIMEOUT.as_millis()
                    );
                    return Err(VulkanUnavailableReason::ProbeTimedOut);
                }
                std::thread::sleep(PROBE_POLL_INTERVAL);
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                log::warn!("[llama-cpp] error waiting on Vulkan probe subprocess: {error}");
                return Err(VulkanUnavailableReason::ProbeCrashed);
            }
        }
    }
}

fn interpret_probe_child_result(
    exit_code: Option<i32>,
    stdout: &str,
) -> Result<(), VulkanUnavailableReason> {
    match exit_code {
        Some(0)
            if stdout
                .lines()
                .any(|line| line.trim() == VULKAN_PROBE_OK_MARKER) =>
        {
            Ok(())
        }
        Some(code) if code == i32::from(PROBE_EXIT_NO_DEVICE) => {
            Err(VulkanUnavailableReason::NoCompatibleDevice)
        }
        Some(code) if code == i32::from(PROBE_EXIT_LOAD_FAILED) => {
            Err(VulkanUnavailableReason::LoadFailed)
        }
        _ => Err(VulkanUnavailableReason::ProbeCrashed),
    }
}

/// Checks whether the system Vulkan loader exists, exports Vulkan 1.1+ symbols
/// (`vkGetPhysicalDeviceFeatures2`, `vkEnumerateInstanceVersion`), and reports
/// Vulkan API version >= 1.2 without triggering any Windows modal dialogs.
#[cfg(target_os = "windows")]
pub(crate) fn preflight_vulkan_loader() -> Result<u32, VulkanUnavailableReason> {
    use std::os::windows::ffi::OsStrExt;

    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;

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

    struct LibHandle(*mut std::ffi::c_void);
    impl Drop for LibHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = FreeLibrary(self.0);
                }
            }
        }
    }

    let _guard = WindowsErrorDialogGuard::suppress_critical_errors();
    let wide: Vec<u16> = std::ffi::OsStr::new("vulkan-1.dll")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let raw_handle = unsafe {
        let sys_handle = LoadLibraryExW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if sys_handle.is_null() {
            LoadLibraryW(wide.as_ptr())
        } else {
            sys_handle
        }
    };
    if raw_handle.is_null() {
        log::info!("[llama-cpp] vulkan-1.dll not found on system");
        return Err(VulkanUnavailableReason::LoaderMissing);
    }
    let handle = LibHandle(raw_handle);

    let features2 = unsafe { GetProcAddress(handle.0, c"vkGetPhysicalDeviceFeatures2".as_ptr()) };
    if features2.is_null() {
        log::warn!(
            "[llama-cpp] vulkan-1.dll does not export vkGetPhysicalDeviceFeatures2 (Vulkan 1.0 loader); skipping Vulkan backend"
        );
        return Err(VulkanUnavailableReason::LoaderTooOld);
    }

    let enum_ver = unsafe { GetProcAddress(handle.0, c"vkEnumerateInstanceVersion".as_ptr()) };
    if enum_ver.is_null() {
        log::warn!(
            "[llama-cpp] vulkan-1.dll does not export vkEnumerateInstanceVersion (Vulkan 1.0 loader); skipping Vulkan backend"
        );
        return Err(VulkanUnavailableReason::LoaderTooOld);
    }

    type VkEnumerateInstanceVersionFn = unsafe extern "system" fn(*mut u32) -> i32;
    let enumerate_version: VkEnumerateInstanceVersionFn = unsafe { std::mem::transmute(enum_ver) };
    let mut api_version = 0u32;
    let vk_result = unsafe { enumerate_version(&mut api_version) };
    if vk_result != 0 || !is_supported_vulkan_api_version(api_version) {
        let (major, minor, patch) = decode_vulkan_version(api_version);
        log::warn!(
            "[llama-cpp] Vulkan loader version {major}.{minor}.{patch} (result={vk_result}) is below required 1.2; skipping Vulkan backend"
        );
        return Err(VulkanUnavailableReason::LoaderTooOld);
    }

    Ok(api_version)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn preflight_vulkan_loader() -> Result<u32, VulkanUnavailableReason> {
    const RTLD_LAZY: std::ffi::c_int = 0x0001;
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

    struct LibHandle(*mut std::ffi::c_void);
    impl Drop for LibHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = dlclose(self.0);
                }
            }
        }
    }

    let raw_handle = unsafe {
        let h1 = dlopen(c"libvulkan.so.1".as_ptr(), RTLD_LAZY | RTLD_LOCAL);
        if h1.is_null() {
            dlopen(c"libvulkan.so".as_ptr(), RTLD_LAZY | RTLD_LOCAL)
        } else {
            h1
        }
    };
    if raw_handle.is_null() {
        log::info!("[llama-cpp] libvulkan.so.1 not found on system");
        return Err(VulkanUnavailableReason::LoaderMissing);
    }
    let handle = LibHandle(raw_handle);

    let features2 = unsafe { dlsym(handle.0, c"vkGetPhysicalDeviceFeatures2".as_ptr()) };
    if features2.is_null() {
        log::warn!(
            "[llama-cpp] libvulkan does not export vkGetPhysicalDeviceFeatures2; skipping Vulkan backend"
        );
        return Err(VulkanUnavailableReason::LoaderTooOld);
    }

    let enum_ver = unsafe { dlsym(handle.0, c"vkEnumerateInstanceVersion".as_ptr()) };
    if enum_ver.is_null() {
        log::warn!(
            "[llama-cpp] libvulkan does not export vkEnumerateInstanceVersion; skipping Vulkan backend"
        );
        return Err(VulkanUnavailableReason::LoaderTooOld);
    }

    type VkEnumerateInstanceVersionFn = unsafe extern "C" fn(*mut u32) -> i32;
    let enumerate_version: VkEnumerateInstanceVersionFn = unsafe { std::mem::transmute(enum_ver) };
    let mut api_version = 0u32;
    let vk_result = unsafe { enumerate_version(&mut api_version) };
    if vk_result != 0 || !is_supported_vulkan_api_version(api_version) {
        let (major, minor, patch) = decode_vulkan_version(api_version);
        log::warn!(
            "[llama-cpp] Vulkan loader version {major}.{minor}.{patch} (result={vk_result}) is below required 1.2; skipping Vulkan backend"
        );
        return Err(VulkanUnavailableReason::LoaderTooOld);
    }

    Ok(api_version)
}

#[cfg(target_os = "macos")]
pub(crate) fn preflight_vulkan_loader() -> Result<u32, VulkanUnavailableReason> {
    Err(VulkanUnavailableReason::NotCompiled)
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
        lower.starts_with("libggml-cpu-") && lower.ends_with(".so")
    }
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

fn find_vulkan_backend_module(search_dirs: &[PathBuf]) -> Option<PathBuf> {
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

fn select_best_cpu_backend_module(search_dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut best_score: i32 = 0;
    let mut best_path: Option<PathBuf> = None;

    for dir in search_dirs {
        if !dir.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut variants: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(is_cpu_variant_filename)
            })
            .collect();
        variants.sort();

        for path in variants {
            if let Some(score) = query_ggml_backend_score(&path)
                && score > best_score
            {
                best_score = score;
                best_path = Some(path);
            }
        }

        if best_path.is_some() {
            return best_path;
        }
    }

    // Fall back to base `ggml-cpu` module if no variant files exist.
    for dir in search_dirs {
        let base = dir.join(cpu_base_filename());
        if base.is_file() {
            return Some(base);
        }
    }

    None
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

    let c_path = CString::new(path.to_string_lossy().as_bytes()).ok()?;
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
    fn vulkan_version_decoding_and_minimum_check() {
        let v1_0 = 1 << 22;
        let v1_1 = (1 << 22) | (1 << 12);
        let v1_2 = (1 << 22) | (2 << 12);
        let v1_3_280 = (1 << 22) | (3 << 12) | 280;

        assert_eq!(decode_vulkan_version(v1_0), (1, 0, 0));
        assert_eq!(decode_vulkan_version(v1_1), (1, 1, 0));
        assert_eq!(decode_vulkan_version(v1_2), (1, 2, 0));
        assert_eq!(decode_vulkan_version(v1_3_280), (1, 3, 280));

        assert!(!is_supported_vulkan_api_version(v1_0));
        assert!(!is_supported_vulkan_api_version(v1_1));
        assert!(is_supported_vulkan_api_version(v1_2));
        assert!(is_supported_vulkan_api_version(v1_3_280));
    }

    #[test]
    fn disable_env_parsing_treats_empty_zero_and_false_as_enabled() {
        use std::ffi::OsStr;

        assert!(!parse_disable_env_value(None));
        assert!(!parse_disable_env_value(Some(OsStr::new(""))));
        assert!(!parse_disable_env_value(Some(OsStr::new("  "))));
        assert!(!parse_disable_env_value(Some(OsStr::new("0"))));
        assert!(!parse_disable_env_value(Some(OsStr::new("false"))));
        assert!(!parse_disable_env_value(Some(OsStr::new("FALSE"))));
        assert!(parse_disable_env_value(Some(OsStr::new("1"))));
        assert!(parse_disable_env_value(Some(OsStr::new("true"))));
        assert!(parse_disable_env_value(Some(OsStr::new("yes"))));
    }

    #[test]
    fn probe_child_exit_interpretation_distinguishes_ok_no_device_load_fail_and_crash() {
        assert_eq!(
            interpret_probe_child_result(Some(0), "some log\nSONA_VULKAN_PROBE_OK\n"),
            Ok(())
        );
        // Exit 0 without our marker means the child didn't run the probe path -> treat as crash.
        assert_eq!(
            interpret_probe_child_result(Some(0), ""),
            Err(VulkanUnavailableReason::ProbeCrashed)
        );
        assert_eq!(
            interpret_probe_child_result(Some(i32::from(PROBE_EXIT_NO_DEVICE)), ""),
            Err(VulkanUnavailableReason::NoCompatibleDevice)
        );
        assert_eq!(
            interpret_probe_child_result(Some(i32::from(PROBE_EXIT_LOAD_FAILED)), ""),
            Err(VulkanUnavailableReason::LoadFailed)
        );
        assert_eq!(
            interpret_probe_child_result(Some(-1073741819), ""),
            Err(VulkanUnavailableReason::ProbeCrashed)
        );
        assert_eq!(
            interpret_probe_child_result(None, ""),
            Err(VulkanUnavailableReason::ProbeCrashed)
        );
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
            assert!(is_cpu_variant_filename("libggml-cpu-x64.so"));
            assert!(!is_cpu_variant_filename("libggml-cpu.so"));
            assert!(!is_cpu_variant_filename("libggml-vulkan.so"));
        }
    }
}
