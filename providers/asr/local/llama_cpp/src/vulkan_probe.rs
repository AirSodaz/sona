use crate::backend_loader;
#[cfg(target_os = "windows")]
use crate::backend_loader::WindowsErrorDialogGuard;
use crate::batch::LlamaGpuBackend;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use sona_core::runtime::gpu::{EngineGpuBackends, VulkanUnavailableReason};

/// Minimum Vulkan API version required by `ggml-vulkan` (Vulkan 1.2.0).
pub(crate) const VK_API_VERSION_1_2: u32 = (1 << 22) | (2 << 12);

const PROBE_OK_MARKER: &str = "SONA_GPU_PROBE_OK";
const PROBE_EXIT_LOAD_FAILED: u8 = 20;
const PROBE_EXIT_NO_DEVICE: u8 = 21;
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const PROBE_PIPE_DRAIN_TIMEOUT: Duration = Duration::from_millis(250);
#[cfg(not(windows))]
const PROBE_POLL_INTERVAL: Duration = Duration::from_millis(15);
const MAX_PROBE_STDERR_BYTES: usize = 64 * 1024;
const PROBE_EXIT_LOADER_MISSING: u8 = 22;
const PROBE_EXIT_LOADER_OLD: u8 = 23;
const PROBE_KIND_ENV: &str = "SONA_INTERNAL_GPU_PROBE";
const PROBE_PATH_ENV: &str = "SONA_INTERNAL_GPU_MODULE";
static SUBPROCESS_PROBE_ENABLED: AtomicBool = AtomicBool::new(false);

/// Opts this executable into self-reexec subprocess GPU probing.
///
/// Hosts (`sona` desktop and `sona-cli`) should call [`maybe_run_vulkan_probe_child`]
/// at the very top of `main()`, then call this function before any normal startup.
/// Leaving this disabled in `cargo test` harnesses prevents accidental recursive
/// spawning of test runners.
pub fn enable_subprocess_vulkan_probe() {
    SUBPROCESS_PROBE_ENABLED.store(true, Ordering::Release);
}

/// If this process was spawned as a crash-isolated GPU probe child, executes
/// the probe and returns the exit code to terminate `main()` immediately.
///
/// Must be called at the very start of `main()` before GUI/CLI/panic-dialog
/// initialization.
pub fn maybe_run_vulkan_probe_child() -> Option<ExitCode> {
    let kind = match std::env::var_os(PROBE_KIND_ENV)?.to_str() {
        // Release verification uses the packaged executable and libraries.
        Some("cpu-smoke") => {
            return Some(match crate::batch::get_llama_backend() {
                Ok(_) => {
                    let devices = llama_cpp_2::list_llama_ggml_backend_devices();
                    let cpu = devices
                        .iter()
                        .any(|d| d.device_type == llama_cpp_2::LlamaBackendDeviceType::Cpu);
                    let gpu = devices.iter().any(|d| {
                        matches!(
                            d.device_type,
                            llama_cpp_2::LlamaBackendDeviceType::Gpu
                                | llama_cpp_2::LlamaBackendDeviceType::IntegratedGpu
                        )
                    });
                    if cpu && !gpu {
                        println!("SONA_CPU_READY");
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::FAILURE
                    }
                }
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            });
        }
        Some("vulkan") => LlamaGpuBackend::Vulkan,
        Some("cuda") => LlamaGpuBackend::Cuda,
        Some("metal") => LlamaGpuBackend::Metal,
        _ => return Some(ExitCode::from(PROBE_EXIT_LOAD_FAILED)),
    };
    #[cfg(target_os = "windows")]
    suppress_process_error_dialogs_for_probe_child();
    let module = std::env::var_os(PROBE_PATH_ENV).map(PathBuf::from);
    Some(execute_probe(kind, module.as_deref()))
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
    crate::runtime::vulkan_unavailable_reason()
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

fn execute_probe(kind: LlamaGpuBackend, module: Option<&Path>) -> ExitCode {
    use LlamaGpuBackend::*;
    let failed = ExitCode::from(PROBE_EXIT_LOAD_FAILED);
    if kind == Vulkan {
        match preflight_vulkan_loader() {
            Err(VulkanUnavailableReason::LoaderMissing) => {
                return ExitCode::from(PROBE_EXIT_LOADER_MISSING);
            }
            Err(VulkanUnavailableReason::LoaderTooOld) => {
                return ExitCode::from(PROBE_EXIT_LOADER_OLD);
            }
            Err(_) => return failed,
            Ok(_) => {}
        }
    }
    crate::ensure_windows_runtime_dlls();
    if kind == Cuda {
        let Some(dir) = module.and_then(Path::parent) else {
            return failed;
        };
        // The parent's AddDllDirectory cookies and Linux dlopen handles are not inherited.
        if sona_core::runtime::cuda_addon::activate_cuda_addon_directory(dir).is_err() {
            return failed;
        }
    }
    let Some(path) = module else {
        return failed;
    };
    if backend_loader::load_ggml_backend_file(path).is_none() {
        return failed;
    }
    let devices = llama_cpp_2::list_llama_ggml_backend_devices();
    if crate::batch::select_preferred_gpu_device_indices(&devices, kind).is_empty() {
        return ExitCode::from(PROBE_EXIT_NO_DEVICE);
    }
    println!("\n{PROBE_OK_MARKER}");
    ExitCode::SUCCESS
}

pub(crate) fn probe(kind: LlamaGpuBackend, module: &Path) -> Result<(), VulkanUnavailableReason> {
    if !SUBPROCESS_PROBE_ENABLED.load(Ordering::Acquire) {
        return Err(VulkanUnavailableReason::LoadFailed);
    }
    let Ok(exe_path) = std::env::current_exe() else {
        return Err(VulkanUnavailableReason::LoadFailed);
    };

    let mut command = Command::new(&exe_path);
    command
        .env(PROBE_KIND_ENV, kind.as_str())
        .env(PROBE_PATH_ENV, module)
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
                "[llama-cpp] failed to spawn GPU probe subprocess {}: {error}",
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
    // Match one exact line without retaining arbitrary driver output.
    let mut reader = reader;
    let mut chunk = [0u8; 4096];
    let mut line = Vec::with_capacity(marker.len() + 1);
    let mut overflow = false;
    let mut found = false;
    while let Ok(n) = reader.read(&mut chunk) {
        if n == 0 {
            break;
        }
        if found {
            continue;
        }
        for &byte in &chunk[..n] {
            if byte == b'\n' {
                if !overflow && line.strip_suffix(b"\r").unwrap_or(&line) == marker.as_bytes() {
                    found = true;
                    let _ = on_found.send(true);
                    break;
                }
                line.clear();
                overflow = false;
            } else if line.len() <= marker.len() {
                line.push(byte);
            } else {
                overflow = true;
            }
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
    let stdout_rx = child.stdout.take().and_then(|stdout| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .spawn(move || {
                let _ = read_stdout_for_marker_notify(stdout, PROBE_OK_MARKER, &tx);
            })
            .ok()?;
        Some(rx)
    });
    let stderr_rx = child.stderr.take().and_then(|stderr| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .spawn(move || {
                let captured = read_stderr_bounded(stderr, MAX_PROBE_STDERR_BYTES);
                let _ = tx.send(captured);
            })
            .ok()?;
        Some(rx)
    });

    if stdout_rx.is_none() || stderr_rx.is_none() {
        terminate_probe(child);
        return Err(VulkanUnavailableReason::LoadFailed);
    }
    let status = wait_for_exit(&mut child, timeout);
    let outcome = match status {
        Ok(Some(status)) => {
            let (marker_seen, stderr) =
                wait_for_probe_pipes(stdout_rx, stderr_rx, PROBE_PIPE_DRAIN_TIMEOUT);
            let outcome = interpret_probe_child_result(status.code(), marker_seen);
            if let Err(reason) = outcome {
                log::warn!(
                    "[llama-cpp] GPU probe failed ({reason:?}, {status}): {}",
                    stderr.trim()
                );
            }
            return outcome;
        }
        Ok(None) => VulkanUnavailableReason::ProbeTimedOut,
        Err(error) => {
            log::warn!("[llama-cpp] error waiting on GPU probe subprocess: {error}");
            VulkanUnavailableReason::ProbeCrashed
        }
    };
    terminate_probe(child);
    Err(outcome)
}

fn terminate_probe(mut child: Child) {
    // A failed kill must never turn into an unbounded wait on the calling thread.
    let _ = child.kill();
    let _ = std::thread::Builder::new().spawn(move || {
        let _ = child.wait();
    });
}

#[cfg(windows)]
fn wait_for_exit(
    child: &mut Child,
    timeout: Duration,
) -> std::io::Result<Option<std::process::ExitStatus>> {
    use std::os::windows::io::AsRawHandle;
    unsafe extern "system" {
        fn WaitForSingleObject(handle: *mut std::ffi::c_void, milliseconds: u32) -> u32;
    }
    // Child owns this process handle until the wait completes.
    match unsafe {
        WaitForSingleObject(
            child.as_raw_handle(),
            timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32,
        )
    } {
        0 => child.try_wait(),
        258 => Ok(None),
        _ => Err(std::io::Error::last_os_error()),
    }
}

#[cfg(not(windows))]
fn wait_for_exit(
    child: &mut Child,
    timeout: Duration,
) -> std::io::Result<Option<std::process::ExitStatus>> {
    let deadline = Instant::now() + timeout;
    loop {
        let status = child.try_wait()?;
        if status.is_some() || Instant::now() >= deadline {
            return Ok(status);
        }
        std::thread::sleep(
            PROBE_POLL_INTERVAL.min(deadline.saturating_duration_since(Instant::now())),
        );
    }
}

fn interpret_probe_child_result(
    exit_code: Option<i32>,
    marker_seen: bool,
) -> Result<(), VulkanUnavailableReason> {
    match exit_code {
        Some(0) if marker_seen => Ok(()),
        Some(code) if code == i32::from(PROBE_EXIT_LOADER_MISSING) => {
            Err(VulkanUnavailableReason::LoaderMissing)
        }
        Some(code) if code == i32::from(PROBE_EXIT_LOADER_OLD) => {
            Err(VulkanUnavailableReason::LoaderTooOld)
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
        noisy.extend_from_slice(b"SONA_GPU_PROBE_OK\n");
        assert!(read_stdout_for_marker(noisy.as_slice(), PROBE_OK_MARKER));
        assert!(!read_stdout_for_marker(
            b"no marker here\n".as_slice(),
            PROBE_OK_MARKER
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
    fn child_fixture() {
        use std::io::Write;
        match std::env::var("SONA_TEST_CHILD").as_deref() {
            Ok("noise") => {
                let bytes = vec![b'x'; 1024 * 1024];
                std::io::stdout().write_all(&bytes).unwrap();
                std::io::stderr().write_all(&bytes).unwrap();
                println!("\n{PROBE_OK_MARKER}");
            }
            Ok("wrong-backend") => {
                // Exercise the real module loader without needing GPU hardware.
                let name = if cfg!(windows) {
                    "ggml-cpu-x64.dll"
                } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
                    "libggml-cpu-apple_m1.so"
                } else {
                    "libggml-cpu-x64.so"
                };
                let module = backend_loader::collect_backend_search_dirs()
                    .into_iter()
                    .map(|dir| dir.join(name))
                    .find(|path| path.is_file())
                    .expect("baseline CPU module");
                let status = execute_probe(LlamaGpuBackend::Metal, Some(&module));
                assert_eq!(status, ExitCode::from(PROBE_EXIT_NO_DEVICE));
                println!("\n{PROBE_OK_MARKER}");
            }
            Ok("hang") => std::thread::sleep(Duration::from_secs(30)),
            Ok("crash") => std::process::exit(99),
            Ok("missing") => std::process::exit(i32::from(PROBE_EXIT_LOADER_MISSING)),
            Ok("old") => std::process::exit(i32::from(PROBE_EXIT_LOADER_OLD)),
            _ => {}
        }
    }

    fn fixture(mode: &str, timeout: Duration) -> Result<(), VulkanUnavailableReason> {
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "vulkan_probe::tests::child_fixture",
                "--nocapture",
            ])
            .env("SONA_TEST_CHILD", mode)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        wait_for_probe_child(child, timeout)
    }

    #[test]
    #[cfg(any(target_arch = "x86_64", target_os = "macos"))]
    fn dynamic_cpu_module_cannot_pass_as_gpu() {
        if option_env!("SONA_LLAMA_CPP_BACKENDS_DIR").is_some() {
            assert_eq!(fixture("wrong-backend", PROBE_TIMEOUT), Ok(()));
        }
    }

    #[test]
    fn real_child_errors_are_bounded_and_leave_cpu_usable() {
        use VulkanUnavailableReason::*;
        for (mode, expected) in [
            ("noise", Ok(())),
            ("crash", Err(ProbeCrashed)),
            ("no-marker", Err(ProbeCrashed)),
            ("missing", Err(LoaderMissing)),
            ("old", Err(LoaderTooOld)),
        ] {
            assert_eq!(fixture(mode, PROBE_TIMEOUT), expected, "{mode}");
        }
        let start = Instant::now();
        assert_eq!(
            fixture("hang", Duration::from_millis(100)),
            Err(ProbeTimedOut)
        );
        assert!(start.elapsed() < Duration::from_secs(5));
        crate::batch::get_llama_backend().expect("CPU after probe failure");
        assert_eq!(
            crate::batch::model_params_for_backend(0, LlamaGpuBackend::Cpu)
                .unwrap()
                .1,
            LlamaGpuBackend::Cpu
        );
    }

    #[test]
    fn missing_host_support_never_runs_in_process() {
        assert_eq!(
            probe(LlamaGpuBackend::Metal, Path::new("unreachable")),
            Err(VulkanUnavailableReason::LoadFailed)
        );
    }
}
