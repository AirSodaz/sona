//! Capability checks run in a child. Only a request to load a model registers
//! a GPU backend in the process which owns that model.
use crate::{
    backend_loader,
    batch::{self, LlamaGpuBackend as Backend},
    vulkan_probe,
};
use sona_core::runtime::{
    cuda_addon,
    gpu::{EngineGpuBackends, VulkanUnavailableReason as Failure},
};
use std::{
    path::PathBuf,
    sync::{Mutex, RwLock, RwLockReadGuard},
};

type Discovery = Result<PathBuf, Failure>;

#[derive(Default)]
struct ProbeCache {
    result: Mutex<Option<(u64, Discovery)>>,
}

impl ProbeCache {
    const fn new() -> Self {
        Self {
            result: Mutex::new(None),
        }
    }

    // Hold only this backend's lock during the subprocess wait. Other probes,
    // CPU loads and reads of the live ggml registry remain independent.
    fn get(&self, epoch: u64, discover: impl FnOnce() -> Discovery) -> Discovery {
        let mut slot = self.result.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((generation, result)) = &*slot
            && *generation == epoch
        {
            return result.clone();
        }
        let result = discover();
        *slot = Some((epoch, result.clone()));
        result
    }

    fn reject(&self, epoch: u64, failure: Failure) {
        let mut slot = self.result.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((generation, result)) = &mut *slot
            && *generation == epoch
        {
            *result = Err(failure);
        }
    }

    fn invalidate(&self) {
        *self.result.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

static CUDA: ProbeCache = ProbeCache::new();
static METAL: ProbeCache = ProbeCache::new();
static VULKAN: ProbeCache = ProbeCache::new();

fn cache_for(kind: Backend) -> (&'static ProbeCache, u64) {
    match kind {
        Backend::Cpu => unreachable!("CPU requires no probe"),
        Backend::Cuda => (&CUDA, cuda_addon::cuda_addon_epoch()),
        Backend::Metal => (&METAL, 0),
        Backend::Vulkan => (&VULKAN, 0),
    }
}

fn discover(kind: Backend) -> Discovery {
    let (cache, epoch) = cache_for(kind);
    cache.get(epoch, || {
        let module = match kind {
            Backend::Vulkan if !cfg!(feature = "vulkan") => return Err(Failure::NotCompiled),
            Backend::Vulkan if vulkan_probe::is_vulkan_disabled_by_env() => {
                return Err(Failure::DisabledByEnv);
            }
            Backend::Vulkan => backend_loader::find_vulkan_backend_module(
                &backend_loader::collect_backend_search_dirs(),
            )
            .ok_or(Failure::BackendLibraryMissing)?,
            Backend::Cuda => {
                let name = batch::cuda_ggml_backend_library_name().ok_or(Failure::NotCompiled)?;
                cuda_addon::active_cuda_addon_dir()
                    .map(|dir| dir.join(name))
                    .filter(|file| file.is_file())
                    .ok_or(Failure::BackendLibraryMissing)?
            }
            Backend::Metal if cfg!(all(target_os = "macos", feature = "metal")) => {
                backend_loader::collect_backend_search_dirs()
                    .into_iter()
                    .map(|dir| dir.join("libggml-metal.so"))
                    .find(|file| file.is_file())
                    .ok_or(Failure::BackendLibraryMissing)?
            }
            _ => return Err(Failure::NotCompiled),
        };
        vulkan_probe::probe(kind, &module).inspect_err(|err| {
            log::warn!("[llama-cpp] {} probe failed: {err:?}", kind.as_str());
        })?;
        Ok(module)
    })
}

pub(crate) fn vulkan_unavailable_reason() -> Option<Failure> {
    discover(Backend::Vulkan).err()
}

pub(crate) fn available(kind: Backend) -> bool {
    let _lease = (kind == Backend::Cuda).then(batch::begin_cuda_model_load);
    discover(kind).is_ok()
}

/// Called under the addon's mutation guard. Never recursively take a load lease here.
pub(crate) fn refresh_cuda() -> bool {
    discover(Backend::Cuda).is_ok()
}

pub(crate) fn capabilities() -> EngineGpuBackends {
    EngineGpuBackends {
        cuda: available(Backend::Cuda),
        metal: available(Backend::Metal),
        vulkan: available(Backend::Vulkan),
    }
}

#[derive(Default)]
pub(crate) struct Registry {
    // None prevents a concurrent retry after failed registration.
    backends: std::collections::HashMap<Backend, Option<RegisteredBackend>>,
}

struct RegisteredBackend {
    registration: backend_loader::Registration,
    indices: Vec<usize>,
}

impl Registry {
    fn has_devices(&self, kind: Backend) -> bool {
        self.backends.get(&kind).is_some_and(Option::is_some)
    }
}

static REGISTRY: std::sync::LazyLock<RwLock<Registry>> = std::sync::LazyLock::new(Default::default);

// Pin the registry during native model creation. ggml can iterate its global
// device array even for CPU models.
pub(crate) fn registry_read() -> RwLockReadGuard<'static, Registry> {
    REGISTRY.read().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn registered_capabilities() -> EngineGpuBackends {
    let registry = registry_read();
    EngineGpuBackends {
        cuda: registry.has_devices(Backend::Cuda),
        metal: registry.has_devices(Backend::Metal),
        vulkan: registry.has_devices(Backend::Vulkan),
    }
}

/// The caller holds a CUDA load lease from parameter binding through model registration.
pub(crate) fn bind_devices<T>(
    kind: Backend,
    bind: impl FnOnce(&[usize]) -> Result<T, batch::LlamaRuntimeError>,
) -> Result<Option<T>, batch::LlamaRuntimeError> {
    let (cache, epoch) = cache_for(kind);
    let Ok(module) = discover(kind) else {
        return Ok(None);
    };
    {
        let registry = registry_read();
        if let Some(registered) = registry.backends.get(&kind) {
            return registered
                .as_ref()
                .map(|backend| bind(&backend.indices))
                .transpose();
        }
    }
    batch::get_llama_backend().map_err(batch::LlamaRuntimeError::new)?;
    let mut registry = REGISTRY.write().unwrap_or_else(|e| e.into_inner());
    if let std::collections::hash_map::Entry::Vacant(entry) = registry.backends.entry(kind) {
        let Some(registration) = backend_loader::load_ggml_backend_file(&module) else {
            log::warn!("[llama-cpp] failed to register {}", module.display());
            entry.insert(None);
            cache.reject(epoch, Failure::LoadFailed);
            return Ok(None);
        };
        let indices = registration.device_indices();
        if indices.is_empty() {
            registration.unload();
            entry.insert(None);
            cache.reject(epoch, Failure::NoCompatibleDevice);
            return Ok(None);
        }
        // ggml appends new devices. Existing indices only shift on removal.
        entry.insert(Some(RegisteredBackend {
            registration,
            indices,
        }));
    }
    registry.backends[&kind]
        .as_ref()
        .map(|backend| bind(&backend.indices))
        .transpose()
}

pub(crate) fn unload_cuda() {
    let mut registry = REGISTRY.write().unwrap_or_else(|e| e.into_inner());
    if let Some(Some(cuda)) = registry.backends.remove(&Backend::Cuda) {
        cuda.registration.unload();
        for backend in registry.backends.values_mut().flatten() {
            backend.indices = backend.registration.device_indices();
        }
    }
    drop(registry);
    CUDA.invalidate();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn concurrent_calls_share_failure_until_epoch_change_or_unload() {
        let cache = ProbeCache::new();
        let invocations = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..16 {
                scope.spawn(|| {
                    let result = cache.get(3, || {
                        invocations.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(10));
                        Err(Failure::ProbeTimedOut)
                    });
                    assert_eq!(result, Err(Failure::ProbeTimedOut));
                });
            }
        });
        assert_eq!(invocations.load(Ordering::SeqCst), 1);
        assert_eq!(
            cache.get(4, || Ok(PathBuf::from("module"))),
            Ok(PathBuf::from("module"))
        );
        assert_eq!(
            cache.get(4, || panic!("repeated successful probe")),
            Ok(PathBuf::from("module"))
        );
        cache.reject(3, Failure::LoadFailed);
        assert_eq!(cache.get(4, || unreachable!()), Ok(PathBuf::from("module")));
        cache.reject(4, Failure::NoCompatibleDevice);
        assert_eq!(
            cache.get(4, || unreachable!()),
            Err(Failure::NoCompatibleDevice)
        );
        cache.invalidate();
        assert_eq!(
            cache.get(4, || Err(Failure::ProbeCrashed)),
            Err(Failure::ProbeCrashed)
        );
        assert_eq!(
            cache.get(4, || panic!("retried crash")),
            Err(Failure::ProbeCrashed)
        );
    }
}
