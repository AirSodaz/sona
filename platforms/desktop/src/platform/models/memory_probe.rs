use sona_core::runtime::model_memory::{
    BYTES_PER_MB, GpuAdapterMemoryReading, MemoryProbePort, MemoryScope, ProcessMemoryReading,
};
#[cfg(any(target_os = "windows", target_os = "linux"))]
use std::collections::HashMap;

#[derive(Debug, Default)]
pub struct DesktopMemoryProbe;

impl DesktopMemoryProbe {
    pub fn new() -> Self {
        Self
    }
}

impl MemoryProbePort for DesktopMemoryProbe {
    fn sample_process_memory(&self) -> ProcessMemoryReading {
        sample_desktop_process_memory()
    }
}

#[inline]
pub(crate) fn filter_nvml_used_bytes(used_gpu_memory: u64) -> Option<u64> {
    // NVML_VALUE_NOT_AVAILABLE is u64::MAX (common on Windows WDDM).
    (used_gpu_memory != u64::MAX && used_gpu_memory > 0).then_some(used_gpu_memory)
}

#[derive(Debug, Default, PartialEq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) struct ParsedLinuxMemInfo {
    pub private_commit_mb: Option<f64>,
    pub resident_working_set_mb: Option<f64>,
}

/// Parses `/proc/self/smaps_rollup` for `Private_Dirty`, `Pss`, and `Rss` (values in kB).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn parse_linux_smaps_rollup(content: &str) -> ParsedLinuxMemInfo {
    let mut private_dirty_kb: Option<u64> = None;
    let mut pss_kb: Option<u64> = None;
    let mut rss_kb: Option<u64> = None;

    for line in content.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let value_kb = rest
            .split_whitespace()
            .next()
            .and_then(|token| token.parse::<u64>().ok());
        match key.trim() {
            "Private_Dirty" => private_dirty_kb = value_kb,
            "Pss" => pss_kb = value_kb,
            "Rss" => rss_kb = value_kb,
            _ => {}
        }
    }

    ParsedLinuxMemInfo {
        private_commit_mb: private_dirty_kb.map(|kb| kb as f64 / 1024.0),
        resident_working_set_mb: pss_kb.or(rss_kb).map(|kb| kb as f64 / 1024.0),
    }
}

/// Parses `/proc/self/statm` (`size resident shared ...` in pages).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn parse_linux_statm(content: &str, page_size_bytes: u64) -> Option<f64> {
    let resident_pages = content.split_whitespace().nth(1)?.parse::<u64>().ok()?;
    Some((resident_pages.saturating_mul(page_size_bytes)) as f64 / BYTES_PER_MB)
}

fn parse_drm_size_bytes(raw_value: &str) -> Option<u64> {
    let mut parts = raw_value.split_whitespace();
    let num = parts.next()?.parse::<u64>().ok()?;
    let unit = parts.next().unwrap_or("B");
    let multiplier = match unit {
        "KiB" | "kB" | "KB" => 1024,
        "MiB" | "MB" => 1024 * 1024,
        "GiB" | "GB" => 1024 * 1024 * 1024,
        _ => 1,
    };
    Some(num.saturating_mul(multiplier))
}

/// Parses all `/proc/self/fdinfo/*` contents and deduplicates VRAM by `drm-client-id` so
/// multiple file descriptors referencing the same DRM client are never double-counted.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn parse_linux_drm_fdinfo<'a>(
    fdinfo_contents: impl IntoIterator<Item = &'a str>,
) -> Option<f64> {
    let mut per_client_vram: HashMap<String, u64> = HashMap::new();
    let mut anonymous_sum: u64 = 0;

    for content in fdinfo_contents {
        let mut client_id: Option<String> = None;
        let mut resident_vram: Option<u64> = None;
        let mut total_vram: Option<u64> = None;
        let mut legacy_vram: Option<u64> = None;

        for line in content.lines() {
            let Some((key, rest)) = line.split_once(':') else {
                continue;
            };
            let key = key.trim();
            let rest = rest.trim();
            match key {
                "drm-client-id" => client_id = Some(rest.to_string()),
                "drm-resident-vram" => resident_vram = parse_drm_size_bytes(rest),
                "drm-total-vram" => total_vram = parse_drm_size_bytes(rest),
                "drm-memory-vram" => legacy_vram = parse_drm_size_bytes(rest),
                _ => {}
            }
        }

        let Some(vram_bytes) = resident_vram.or(total_vram).or(legacy_vram) else {
            continue;
        };

        if let Some(id) = client_id {
            per_client_vram
                .entry(id)
                .and_modify(|existing| *existing = (*existing).max(vram_bytes))
                .or_insert(vram_bytes);
        } else {
            anonymous_sum = anonymous_sum.saturating_add(vram_bytes);
        }
    }

    let total_bytes: u64 = per_client_vram
        .values()
        .copied()
        .fold(anonymous_sum, |acc, v| acc.saturating_add(v));
    (total_bytes > 0).then(|| total_bytes as f64 / BYTES_PER_MB)
}

#[inline]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn should_fallback_to_nvml(process_vram_mb: Option<f64>) -> bool {
    process_vram_mb.is_none_or(|v| !v.is_finite() || v <= 0.0)
}

#[cfg(target_os = "windows")]
#[derive(Default)]
struct WindowsVramSample {
    process_vram_mb: Option<f64>,
    process_vram_shared_mb: Option<f64>,
    vram_source: Option<String>,
    vram_scope: Option<MemoryScope>,
    gpu_adapters: Vec<GpuAdapterMemoryReading>,
}

#[cfg(target_os = "windows")]
fn sample_desktop_process_memory() -> ProcessMemoryReading {
    let (private_commit_mb, resident_working_set_mb) = sample_windows_ram();
    let mut vram = sample_windows_dxgi_vram();

    // Only query NVML when DXGI has no positive process VRAM reading (e.g. headless/TCC GPUs).
    if should_fallback_to_nvml(vram.process_vram_mb)
        && let Some(nvml_adapters) = sample_nvml_process_vram()
    {
        let nvml_total_mb: f64 = nvml_adapters.iter().map(|a| a.dedicated_used_mb).sum();
        if nvml_total_mb > 0.0 {
            vram.process_vram_mb = Some(nvml_total_mb);
            vram.vram_source = Some("nvml".to_string());
            vram.vram_scope = Some(MemoryScope::Process);
            vram.gpu_adapters = nvml_adapters;
        }
    }

    ProcessMemoryReading {
        private_commit_mb,
        resident_working_set_mb,
        process_vram_mb: vram.process_vram_mb,
        process_vram_shared_mb: vram.process_vram_shared_mb,
        vram_source: vram.vram_source,
        vram_scope: vram.vram_scope,
        device_global_vram_mb: None,
        gpu_adapters: vram.gpu_adapters,
    }
}

#[cfg(target_os = "windows")]
fn sample_windows_ram() -> (Option<f64>, Option<f64>) {
    use windows::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows::Win32::System::Threading::GetCurrentProcess;

    unsafe {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        let ok = K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
            counters.cb,
        );
        if ok.as_bool() {
            let private_mb = counters.PrivateUsage as f64 / BYTES_PER_MB;
            let working_set_mb = counters.WorkingSetSize as f64 / BYTES_PER_MB;
            (Some(private_mb), Some(working_set_mb))
        } else {
            (None, None)
        }
    }
}

#[cfg(target_os = "windows")]
fn sample_windows_dxgi_vram() -> WindowsVramSample {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
        DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3,
        IDXGIFactory1,
    };
    use windows::core::Interface;

    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return WindowsVramSample::default();
    };

    let mut adapters = Vec::new();
    let mut total_dedicated_mb = 0.0f64;
    let mut total_shared_mb = 0.0f64;
    let mut any_shared = false;
    let mut index = 0u32;

    while let Ok(adapter1) = unsafe { factory.EnumAdapters1(index) } {
        let adapter_index = index;
        index += 1;
        let Ok(desc) = (unsafe { adapter1.GetDesc1() }) else {
            continue;
        };
        if (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0 {
            continue;
        }
        let Ok(adapter3) = adapter1.cast::<IDXGIAdapter3>() else {
            continue;
        };

        let mut local_info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        if unsafe {
            adapter3.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut local_info)
        }
        .is_err()
        {
            continue;
        }

        let mut shared_info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        let shared_mb = if unsafe {
            adapter3.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, &mut shared_info)
        }
        .is_ok()
        {
            any_shared = true;
            let mb = shared_info.CurrentUsage as f64 / BYTES_PER_MB;
            total_shared_mb += mb;
            Some(mb)
        } else {
            None
        };

        let dedicated_mb = local_info.CurrentUsage as f64 / BYTES_PER_MB;
        let budget_mb = (local_info.Budget > 0).then(|| local_info.Budget as f64 / BYTES_PER_MB);
        total_dedicated_mb += dedicated_mb;

        let name_len = desc
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(desc.Description.len());
        let name = String::from_utf16_lossy(&desc.Description[..name_len])
            .trim()
            .to_string();

        adapters.push(GpuAdapterMemoryReading {
            name: if name.is_empty() {
                format!("GPU #{adapter_index}")
            } else {
                name
            },
            dedicated_used_mb: dedicated_mb,
            shared_used_mb: shared_mb,
            budget_mb,
            source: "dxgi".to_string(),
        });
    }

    if adapters.is_empty() {
        WindowsVramSample::default()
    } else {
        WindowsVramSample {
            process_vram_mb: Some(total_dedicated_mb),
            process_vram_shared_mb: any_shared.then_some(total_shared_mb),
            vram_source: Some("dxgi".to_string()),
            vram_scope: Some(MemoryScope::Process),
            gpu_adapters: adapters,
        }
    }
}

#[cfg(target_os = "macos")]
fn sample_desktop_process_memory() -> ProcessMemoryReading {
    let footprint_mb = sample_macos_phys_footprint();
    ProcessMemoryReading {
        private_commit_mb: None,
        resident_working_set_mb: footprint_mb,
        // Apple Silicon uses unified memory; ri_phys_footprint already includes Metal buffers.
        process_vram_mb: None,
        process_vram_shared_mb: None,
        vram_source: footprint_mb.map(|_| "unified_memory".to_string()),
        vram_scope: None,
        device_global_vram_mb: None,
        gpu_adapters: Vec::new(),
    }
}

#[cfg(target_os = "macos")]
fn sample_macos_phys_footprint() -> Option<f64> {
    const RUSAGE_INFO_V4: i32 = 4;

    #[repr(C)]
    #[derive(Default)]
    struct RusageInfoV4 {
        ri_uuid: [u8; 16],
        ri_user_time: u64,
        ri_system_time: u64,
        ri_pkg_idle_wkups: u64,
        ri_interrupt_wkups: u64,
        ri_pageins: u64,
        ri_wired_size: u64,
        ri_resident_size: u64,
        ri_phys_footprint: u64,
        ri_proc_start_abstime: u64,
        ri_proc_exit_abstime: u64,
        ri_child_user_time: u64,
        ri_child_system_time: u64,
        ri_child_pkg_idle_wkups: u64,
        ri_child_interrupt_wkups: u64,
        ri_child_pageins: u64,
        ri_child_elapsed_abstime: u64,
        ri_diskio_bytesread: u64,
        ri_diskio_byteswritten: u64,
        ri_cpu_time_qos_default: u64,
        ri_cpu_time_qos_maintenance: u64,
        ri_cpu_time_qos_background: u64,
        ri_cpu_time_qos_utility: u64,
        ri_cpu_time_qos_legacy: u64,
        ri_cpu_time_qos_user_initiated: u64,
        ri_cpu_time_qos_user_interactive: u64,
        ri_billed_system_time: u64,
        ri_serviced_system_time: u64,
        ri_logical_writes: u64,
        ri_lifetime_max_phys_footprint: u64,
        ri_instructions: u64,
        ri_cycles: u64,
        ri_billed_energy: u64,
        ri_serviced_energy: u64,
        ri_interval_max_phys_footprint: u64,
        ri_runnable_time: u64,
    }

    unsafe extern "C" {
        fn getpid() -> i32;
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut RusageInfoV4) -> i32;
    }

    let mut info = RusageInfoV4::default();
    let rc = unsafe { proc_pid_rusage(getpid(), RUSAGE_INFO_V4, &mut info) };
    (rc == 0 && info.ri_phys_footprint > 0).then(|| info.ri_phys_footprint as f64 / BYTES_PER_MB)
}

#[cfg(target_os = "linux")]
fn sample_desktop_process_memory() -> ProcessMemoryReading {
    let parsed_ram = std::fs::read_to_string("/proc/self/smaps_rollup")
        .map(|content| parse_linux_smaps_rollup(&content))
        .unwrap_or_default();

    let resident_working_set_mb = parsed_ram.resident_working_set_mb.or_else(|| {
        let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
        let page_size = unsafe {
            unsafe extern "C" {
                fn sysconf(name: i32) -> i64;
            }
            const SC_PAGESIZE: i32 = 30;
            let val = sysconf(SC_PAGESIZE);
            if val > 0 { val as u64 } else { 4096 }
        };
        parse_linux_statm(&statm, page_size)
    });

    if let Some(nvml_adapters) = sample_nvml_process_vram() {
        let total_mb: f64 = nvml_adapters.iter().map(|a| a.dedicated_used_mb).sum();
        if total_mb > 0.0 {
            return ProcessMemoryReading {
                private_commit_mb: parsed_ram.private_commit_mb,
                resident_working_set_mb,
                process_vram_mb: Some(total_mb),
                process_vram_shared_mb: None,
                vram_source: Some("nvml".to_string()),
                vram_scope: Some(MemoryScope::Process),
                device_global_vram_mb: None,
                gpu_adapters: nvml_adapters,
            };
        }
    }

    if let Some(fdinfo_mb) = sample_linux_drm_fdinfo_vram() {
        return ProcessMemoryReading {
            private_commit_mb: parsed_ram.private_commit_mb,
            resident_working_set_mb,
            process_vram_mb: Some(fdinfo_mb),
            process_vram_shared_mb: None,
            vram_source: Some("drm_fdinfo".to_string()),
            vram_scope: Some(MemoryScope::Process),
            device_global_vram_mb: None,
            gpu_adapters: Vec::new(),
        };
    }

    let device_global_vram_mb = sample_linux_sysfs_device_vram();
    ProcessMemoryReading {
        private_commit_mb: parsed_ram.private_commit_mb,
        resident_working_set_mb,
        process_vram_mb: None,
        process_vram_shared_mb: None,
        vram_source: device_global_vram_mb.map(|_| "drm_sysfs".to_string()),
        vram_scope: device_global_vram_mb.map(|_| MemoryScope::DeviceGlobal),
        device_global_vram_mb,
        gpu_adapters: Vec::new(),
    }
}

#[cfg(target_os = "linux")]
fn sample_linux_drm_fdinfo_vram() -> Option<f64> {
    let entries = std::fs::read_dir("/proc/self/fdinfo").ok()?;
    let mut contents = Vec::new();
    for entry in entries.flatten() {
        if let Ok(text) = std::fs::read_to_string(entry.path()) {
            contents.push(text);
        }
    }
    parse_linux_drm_fdinfo(contents.iter().map(String::as_str))
}

#[cfg(target_os = "linux")]
fn sample_linux_sysfs_device_vram() -> Option<f64> {
    let entries = std::fs::read_dir("/sys/class/drm").ok()?;
    let mut total_bytes = 0u64;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !name_str.starts_with("card") || name_str.contains('-') {
            continue;
        }
        let vram_path = entry.path().join("device").join("mem_info_vram_used");
        if let Ok(text) = std::fs::read_to_string(vram_path)
            && let Ok(bytes) = text.trim().parse::<u64>()
        {
            total_bytes = total_bytes.saturating_add(bytes);
        }
    }
    (total_bytes > 0).then(|| total_bytes as f64 / BYTES_PER_MB)
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
fn sample_desktop_process_memory() -> ProcessMemoryReading {
    ProcessMemoryReading::default()
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn sample_nvml_process_vram() -> Option<Vec<GpuAdapterMemoryReading>> {
    use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
    use std::sync::OnceLock;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NvmlProcessInfoV2 {
        pid: c_uint,
        used_gpu_memory: u64,
        gpu_instance_id: c_uint,
        compute_instance_id: c_uint,
    }

    type NvmlInitV2Fn = unsafe extern "C" fn() -> c_int;
    type NvmlDeviceGetCountV2Fn = unsafe extern "C" fn(*mut c_uint) -> c_int;
    type NvmlDeviceGetHandleByIndexV2Fn = unsafe extern "C" fn(c_uint, *mut *mut c_void) -> c_int;
    type NvmlDeviceGetNameFn = unsafe extern "C" fn(*mut c_void, *mut c_char, c_uint) -> c_int;
    type NvmlDeviceGetRunningProcessesV3Fn =
        unsafe extern "C" fn(*mut c_void, *mut c_uint, *mut NvmlProcessInfoV2) -> c_int;

    struct NvmlApi {
        get_count: NvmlDeviceGetCountV2Fn,
        get_handle: NvmlDeviceGetHandleByIndexV2Fn,
        get_name: Option<NvmlDeviceGetNameFn>,
        get_compute_procs: Option<NvmlDeviceGetRunningProcessesV3Fn>,
        get_graphics_procs: Option<NvmlDeviceGetRunningProcessesV3Fn>,
    }

    // SAFETY: Function pointers resolved from loaded NVML dynamic library are process-wide valid.
    unsafe impl Send for NvmlApi {}
    unsafe impl Sync for NvmlApi {}

    static NVML_API: OnceLock<Option<NvmlApi>> = OnceLock::new();

    let api = NVML_API.get_or_init(|| unsafe {
        #[cfg(target_os = "windows")]
        let lib_handle = {
            use windows::Win32::System::LibraryLoader::LoadLibraryW;
            use windows::core::w;
            LoadLibraryW(w!("nvml.dll")).ok().map(|h| h.0)
        };
        #[cfg(target_os = "linux")]
        let lib_handle = {
            unsafe extern "C" {
                fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
            }
            const RTLD_LAZY: c_int = 1;
            let ptr = dlopen(c"libnvidia-ml.so.1".as_ptr(), RTLD_LAZY);
            (!ptr.is_null()).then_some(ptr)
        };

        let lib = lib_handle?;

        unsafe fn resolve_sym(lib: *mut c_void, name: &CStr) -> Option<*const c_void> {
            #[cfg(target_os = "windows")]
            unsafe {
                use windows::Win32::Foundation::HMODULE;
                use windows::Win32::System::LibraryLoader::GetProcAddress;
                use windows::core::PCSTR;
                GetProcAddress(HMODULE(lib), PCSTR(name.as_ptr().cast::<u8>()))
                    .map(|f| f as *const c_void)
            }
            #[cfg(target_os = "linux")]
            unsafe {
                unsafe extern "C" {
                    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
                }
                let ptr = dlsym(lib, name.as_ptr());
                (!ptr.is_null()).then_some(ptr as *const c_void)
            }
        }

        let init: NvmlInitV2Fn = std::mem::transmute(resolve_sym(lib, c"nvmlInit_v2")?);
        if init() != 0 {
            return None;
        }
        let get_count: NvmlDeviceGetCountV2Fn =
            std::mem::transmute(resolve_sym(lib, c"nvmlDeviceGetCount_v2")?);
        let get_handle: NvmlDeviceGetHandleByIndexV2Fn =
            std::mem::transmute(resolve_sym(lib, c"nvmlDeviceGetHandleByIndex_v2")?);
        let get_name: Option<NvmlDeviceGetNameFn> =
            resolve_sym(lib, c"nvmlDeviceGetName").map(|p| std::mem::transmute(p));
        let get_compute_procs: Option<NvmlDeviceGetRunningProcessesV3Fn> =
            resolve_sym(lib, c"nvmlDeviceGetComputeRunningProcesses_v3")
                .map(|p| std::mem::transmute(p));
        let get_graphics_procs: Option<NvmlDeviceGetRunningProcessesV3Fn> =
            resolve_sym(lib, c"nvmlDeviceGetGraphicsRunningProcesses_v3")
                .map(|p| std::mem::transmute(p));

        Some(NvmlApi {
            get_count,
            get_handle,
            get_name,
            get_compute_procs,
            get_graphics_procs,
        })
    });

    let api = api.as_ref()?;
    let current_pid = std::process::id();

    let mut device_count: c_uint = 0;
    if unsafe { (api.get_count)(&mut device_count) } != 0 || device_count == 0 {
        return None;
    }

    const NVML_ERROR_INSUFFICIENT_SIZE: c_int = 7;

    unsafe fn query_pid_bytes(
        query_fn: Option<NvmlDeviceGetRunningProcessesV3Fn>,
        handle: *mut c_void,
        pid: c_uint,
    ) -> Option<u64> {
        let query_fn = query_fn?;
        let mut count: c_uint = 64;
        let mut infos = vec![
            NvmlProcessInfoV2 {
                pid: 0,
                used_gpu_memory: 0,
                gpu_instance_id: 0,
                compute_instance_id: 0,
            };
            count as usize
        ];
        let mut rc = unsafe { query_fn(handle, &mut count, infos.as_mut_ptr()) };
        if rc == NVML_ERROR_INSUFFICIENT_SIZE && count > 0 {
            infos.resize(
                count as usize,
                NvmlProcessInfoV2 {
                    pid: 0,
                    used_gpu_memory: 0,
                    gpu_instance_id: 0,
                    compute_instance_id: 0,
                },
            );
            rc = unsafe { query_fn(handle, &mut count, infos.as_mut_ptr()) };
        }
        if rc != 0 {
            return None;
        }
        let mut max_bytes: Option<u64> = None;
        for info in infos.into_iter().take(count as usize) {
            if info.pid == pid
                && let Some(valid) = filter_nvml_used_bytes(info.used_gpu_memory)
            {
                max_bytes = Some(max_bytes.map_or(valid, |prev| prev.max(valid)));
            }
        }
        max_bytes
    }

    let mut adapters = Vec::new();
    for idx in 0..device_count {
        let mut handle: *mut c_void = std::ptr::null_mut();
        if unsafe { (api.get_handle)(idx, &mut handle) } != 0 || handle.is_null() {
            continue;
        }

        let compute_bytes = unsafe { query_pid_bytes(api.get_compute_procs, handle, current_pid) };
        let graphics_bytes =
            unsafe { query_pid_bytes(api.get_graphics_procs, handle, current_pid) };

        let best_bytes = match (compute_bytes, graphics_bytes) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        let Some(used_bytes) = best_bytes else {
            continue;
        };

        let mut name_buf = [0 as c_char; 96];
        let name = if let Some(get_name) = api.get_name
            && unsafe { get_name(handle, name_buf.as_mut_ptr(), name_buf.len() as c_uint) } == 0
        {
            unsafe { CStr::from_ptr(name_buf.as_ptr()) }
                .to_string_lossy()
                .trim()
                .to_string()
        } else {
            format!("NVIDIA GPU #{idx}")
        };

        adapters.push(GpuAdapterMemoryReading {
            name,
            dedicated_used_mb: used_bytes as f64 / BYTES_PER_MB,
            shared_used_mb: None,
            budget_mb: None,
            source: "nvml".to_string(),
        });
    }

    (!adapters.is_empty()).then_some(adapters)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvml_filters_wddm_unavailable_sentinel() {
        assert_eq!(filter_nvml_used_bytes(u64::MAX), None);
        assert_eq!(filter_nvml_used_bytes(0), None);
        assert_eq!(
            filter_nvml_used_bytes(512 * 1024 * 1024),
            Some(512 * 1024 * 1024)
        );
    }

    #[test]
    fn nvml_fallback_runs_only_when_dxgi_vram_missing_or_zero() {
        assert!(should_fallback_to_nvml(None));
        assert!(should_fallback_to_nvml(Some(0.0)));
        assert!(should_fallback_to_nvml(Some(f64::NAN)));
        assert!(!should_fallback_to_nvml(Some(128.0)));
    }

    #[test]
    fn linux_smaps_rollup_and_statm_parsers_extract_expected_mb() {
        let smaps = "\
00400000-7ffffffff000 ---p 00000000 00:00 0                                [rollup]
Rss:              204800 kB
Pss:              153600 kB
Private_Dirty:     65536 kB
";
        let parsed = parse_linux_smaps_rollup(smaps);
        assert_eq!(parsed.private_commit_mb, Some(64.0));
        assert_eq!(parsed.resident_working_set_mb, Some(150.0));

        assert_eq!(
            parse_linux_statm("10000 4096 1024 0 0 0 0", 4096),
            Some(16.0)
        );
    }

    #[test]
    fn linux_drm_fdinfo_deduplicates_by_drm_client_id() {
        let fd1 = "\
drm-driver:\tamdgpu
drm-client-id:\t42
drm-resident-vram:\t256 MiB
";
        let fd2_dup = "\
drm-driver:\tamdgpu
drm-client-id:\t42
drm-resident-vram:\t256 MiB
";
        let fd3_other = "\
drm-driver:\tamdgpu
drm-client-id:\t43
drm-memory-vram:\t131072 KiB
";
        let mb = parse_linux_drm_fdinfo([fd1, fd2_dup, fd3_other]).unwrap();
        assert!((mb - 384.0).abs() < 0.001, "expected 384 MB, got {mb}");
    }

    #[test]
    fn desktop_memory_probe_returns_finite_current_process_reading() {
        let probe = DesktopMemoryProbe::new();
        let reading = probe.sample_process_memory();
        if let Some(ws) = reading.resident_working_set_mb {
            assert!(ws.is_finite() && ws > 0.0);
        }
        if let Some(vram) = reading.process_vram_mb {
            assert!(vram.is_finite() && vram >= 0.0);
        }
    }
}
