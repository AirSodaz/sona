use std::collections::BTreeMap;
#[cfg(not(target_os = "windows"))]
use std::ffi::CString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use sona_core::runtime::gpu::{EngineGpuBackends, VulkanUnavailableReason};

/// Minimum Vulkan API version required by `ggml-vulkan` (Vulkan 1.2.0).
pub(crate) const VK_API_VERSION_1_2: u32 = (1 << 22) | (2 << 12);

const VULKAN_PROBE_CHILD_ENV: &str = "SONA_INTERNAL_PROBE_VULKAN_LIB";
const VULKAN_PROBE_OK_MARKER: &str = "SONA_VULKAN_PROBE_OK";
const PROBE_EXIT_LOAD_FAILED: u8 = 20;
const PROBE_EXIT_NO_DEVICE: u8 = 21;
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const PROBE_PIPE_DRAIN_TIMEOUT: Duration = Duration::from_millis(250);
const PROBE_POLL_INTERVAL: Duration = Duration::from_millis(15);
const MAX_PROBE_STDERR_BYTES: usize = 64 * 1024;
/// Matches `GGML_BACKEND_API_VERSION` in pinned `llama-cpp-sys-2 = "=0.1.161"`.
#[cfg(target_os = "windows")]
const GGML_BACKEND_API_VERSION: std::ffi::c_int = 3;

static SUBPROCESS_PROBE_ENABLED: AtomicBool = AtomicBool::new(false);
static VULKAN_UNAVAILABLE_REASON: OnceLock<Option<VulkanUnavailableReason>> = OnceLock::new();

unsafe extern "C" {
    #[cfg(not(target_os = "windows"))]
    fn ggml_backend_load(path: *const std::ffi::c_char) -> *mut std::ffi::c_void;
    #[cfg(target_os = "windows")]
    fn ggml_backend_register(reg: *mut std::ffi::c_void);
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
    if raw_path.is_empty() || raw_path.to_string_lossy().trim().is_empty() {
        return None;
    }
    Some(run_vulkan_probe_child(&PathBuf::from(raw_path)))
}

/// Returns llama.cpp GPU backend capabilities together with the structured
/// reason Vulkan is unavailable (when `caps.vulkan` is `false`).
pub fn gpu_backend_capabilities_with_vulkan_reason()
-> (EngineGpuBackends, Option<VulkanUnavailableReason>) {
    let caps = crate::batch::gpu_backend_capabilities();
    let reason = if caps.vulkan {
        None
    } else {
        vulkan_unavailable_reason()
    };
    (caps, reason)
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
pub(crate) fn load_dynamic_cpu_backend_if_needed() -> Result<(), String> {
    if !cfg!(feature = "vulkan") {
        return Ok(());
    }

    // Trigger delay-load of `ggml.dll` / `ggml-base.dll` before scoring CPU modules.
    let existing = unsafe { ggml_backend_reg_count() };
    if existing > 0 {
        return Ok(());
    }

    let candidate_dirs = collect_backend_search_dirs();
    let Some(best_cpu_path) = select_best_cpu_backend_module(&candidate_dirs) else {
        let message = format!(
            "No dynamic ggml-cpu backend module found in {candidate_dirs:?}; refusing to fall back to ggml_backend_load_all()"
        );
        log::error!("[llama-cpp] {message}");
        return Err(message);
    };

    if load_ggml_backend_file(&best_cpu_path).is_none() {
        let message = format!(
            "Failed to load dynamic CPU backend {}; refusing to fall back to ggml_backend_load_all()",
            best_cpu_path.display()
        );
        log::error!("[llama-cpp] {message}");
        return Err(message);
    }

    if unsafe { ggml_backend_reg_count() } == 0 {
        let message = format!(
            "Dynamic CPU backend {} loaded without registering any ggml backend; refusing to fall back to ggml_backend_load_all()",
            best_cpu_path.display()
        );
        log::error!("[llama-cpp] {message}");
        return Err(message);
    }

    log::info!(
        "[llama-cpp] loaded dynamic CPU backend from {}",
        best_cpu_path.display()
    );
    Ok(())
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
        let c_path = CString::new(path.to_string_lossy().as_bytes()).ok()?;
        let reg = unsafe { ggml_backend_load(c_path.as_ptr()) };
        (!reg.is_null()).then_some(reg)
    }
}

/// Loads a ggml backend DLL via UTF-16 `LoadLibraryExW` and registers it with
/// `ggml_backend_register`, bypassing `ggml_backend_load(const char*)`'s ANSI
/// code-page path decoding on Windows.
#[cfg(target_os = "windows")]
fn load_ggml_backend_via_wide_api(path: &Path) -> Option<*mut std::ffi::c_void> {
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
    unsafe { ggml_backend_register(reg) };
    Some(reg)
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

    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            log::warn!(
                "[llama-cpp] failed to spawn Vulkan probe subprocess {}: {error}",
                exe_path.display()
            );
            return Err(VulkanUnavailableReason::LoadFailed);
        }
    };

    wait_for_probe_child(child, PROBE_TIMEOUT)
}

fn read_stdout_for_marker_notify(
    reader: impl Read,
    marker: &str,
    on_found: &std::sync::mpsc::Sender<bool>,
) -> bool {
    let mut buf_reader = BufReader::new(reader);
    let mut line_buf = Vec::new();
    let mut found = false;
    loop {
        line_buf.clear();
        match buf_reader.read_until(b'\n', &mut line_buf) {
            Ok(0) => break,
            Ok(_) => {
                if !found && String::from_utf8_lossy(&line_buf).trim() == marker {
                    found = true;
                    let _ = on_found.send(true);
                }
            }
            Err(_) => break,
        }
    }
    if !found {
        let _ = on_found.send(false);
    }
    found
}

#[cfg(test)]
fn read_stdout_for_marker(reader: impl Read, marker: &str) -> bool {
    let (tx, _rx) = std::sync::mpsc::channel();
    read_stdout_for_marker_notify(reader, marker, &tx)
}

fn read_stderr_bounded(mut reader: impl Read, max_bytes: usize) -> String {
    let mut captured = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if captured.len() < max_bytes {
                    let remaining = max_bytes - captured.len();
                    captured.extend_from_slice(&chunk[..n.min(remaining)]);
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&captured).into_owned()
}

fn wait_for_probe_pipes(
    stdout_rx: Option<std::sync::mpsc::Receiver<bool>>,
    stderr_rx: Option<std::sync::mpsc::Receiver<String>>,
    drain_timeout: Duration,
) -> (bool, String) {
    let deadline = Instant::now() + drain_timeout;
    let marker_seen = stdout_rx
        .and_then(|rx| {
            let remaining = deadline.saturating_duration_since(Instant::now());
            rx.recv_timeout(remaining).ok()
        })
        .unwrap_or(false);
    let stderr = stderr_rx
        .and_then(|rx| {
            let remaining = deadline.saturating_duration_since(Instant::now());
            rx.recv_timeout(remaining).ok()
        })
        .unwrap_or_default();
    (marker_seen, stderr)
}

fn wait_for_probe_child(
    mut child: Child,
    timeout: Duration,
) -> Result<(), VulkanUnavailableReason> {
    // Drain stdout and stderr concurrently while waiting so verbose ggml or
    // Vulkan driver output cannot fill the OS pipe buffer and deadlock the probe.
    // Deliver results over bounded-wait channels instead of unconditional `join()`
    // so a grandchild/driver helper inheriting pipe handles cannot hang startup.
    let stdout_rx = child.stdout.take().map(|stdout| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = read_stdout_for_marker_notify(stdout, VULKAN_PROBE_OK_MARKER, &tx);
        });
        rx
    });
    let stderr_rx = child.stderr.take().map(|stderr| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let captured = read_stderr_bounded(stderr, MAX_PROBE_STDERR_BYTES);
            let _ = tx.send(captured);
        });
        rx
    });

    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let (marker_seen, stderr) =
                    wait_for_probe_pipes(stdout_rx, stderr_rx, PROBE_PIPE_DRAIN_TIMEOUT);
                let outcome = interpret_probe_child_result(status.code(), marker_seen);
                if let Err(reason) = outcome {
                    log::warn!(
                        "[llama-cpp] Vulkan subprocess probe failed ({reason:?}, status={:?}): {}",
                        status.code(),
                        stderr.trim()
                    );
                }
                return outcome;
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = wait_for_probe_pipes(stdout_rx, stderr_rx, PROBE_PIPE_DRAIN_TIMEOUT);
                    log::warn!(
                        "[llama-cpp] Vulkan subprocess probe timed out after {}ms",
                        timeout.as_millis()
                    );
                    return Err(VulkanUnavailableReason::ProbeTimedOut);
                }
                std::thread::sleep(PROBE_POLL_INTERVAL);
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = wait_for_probe_pipes(stdout_rx, stderr_rx, PROBE_PIPE_DRAIN_TIMEOUT);
                log::warn!("[llama-cpp] error waiting on Vulkan probe subprocess: {error}");
                return Err(VulkanUnavailableReason::ProbeCrashed);
            }
        }
    }
}

fn interpret_probe_child_result(
    exit_code: Option<i32>,
    marker_seen: bool,
) -> Result<(), VulkanUnavailableReason> {
    match exit_code {
        Some(0) if marker_seen => Ok(()),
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
        assert_eq!(interpret_probe_child_result(Some(0), true), Ok(()));
        // Exit 0 without our marker means the child didn't run the probe path -> treat as crash.
        assert_eq!(
            interpret_probe_child_result(Some(0), false),
            Err(VulkanUnavailableReason::ProbeCrashed)
        );
        assert_eq!(
            interpret_probe_child_result(Some(i32::from(PROBE_EXIT_NO_DEVICE)), false),
            Err(VulkanUnavailableReason::NoCompatibleDevice)
        );
        assert_eq!(
            interpret_probe_child_result(Some(i32::from(PROBE_EXIT_LOAD_FAILED)), false),
            Err(VulkanUnavailableReason::LoadFailed)
        );
        assert_eq!(
            interpret_probe_child_result(Some(-1073741819), false),
            Err(VulkanUnavailableReason::ProbeCrashed)
        );
        assert_eq!(
            interpret_probe_child_result(None, false),
            Err(VulkanUnavailableReason::ProbeCrashed)
        );
    }

    #[test]
    fn probe_stdout_reader_finds_marker_after_large_output() {
        let mut noisy = vec![b'x'; 256 * 1024];
        noisy.push(b'\n');
        noisy.extend_from_slice(b"SONA_VULKAN_PROBE_OK\n");
        assert!(read_stdout_for_marker(
            noisy.as_slice(),
            VULKAN_PROBE_OK_MARKER
        ));
        assert!(!read_stdout_for_marker(
            b"no marker here\n".as_slice(),
            VULKAN_PROBE_OK_MARKER
        ));
    }

    #[test]
    fn probe_stderr_reader_drains_all_bytes_while_capping_retained_log() {
        let noisy = vec![b'e'; MAX_PROBE_STDERR_BYTES + 16_384];
        let captured = read_stderr_bounded(noisy.as_slice(), MAX_PROBE_STDERR_BYTES);
        assert_eq!(captured.len(), MAX_PROBE_STDERR_BYTES);
    }

    #[test]
    fn probe_pipe_wait_times_out_when_pipe_stays_open() {
        let (_stdout_tx, stdout_rx) = std::sync::mpsc::channel::<bool>();
        let (_stderr_tx, stderr_rx) = std::sync::mpsc::channel::<String>();
        let start = Instant::now();
        let (marker_seen, stderr) =
            wait_for_probe_pipes(Some(stdout_rx), Some(stderr_rx), Duration::from_millis(50));
        assert!(!marker_seen);
        assert!(stderr.is_empty());
        assert!(start.elapsed() < Duration::from_secs(1));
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
