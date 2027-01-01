use std::future::Future;
use std::sync::Arc;

use gpui_kit::{App, Entity, Global, SharedString};
use serde_json::Value;
use sona_core::history::HistoryItemRecord;
use sona_core::ports::event::{EventEmitterPort, EventError};
use sona_core::project::ProjectRecord;
use sona_desktop_runtime::{DesktopRuntime, StorageDirectoriesInfo};

use crate::i18n::{Locale, LocalePreference};
use crate::theme::ThemePreference;

/// Structured event forwarded from `sona-desktop-runtime` into the GPUI main
/// loop via `async_channel`.
#[derive(Debug, Clone)]
pub struct DesktopEvent {
    pub name: String,
    pub payload: Value,
}

/// Bridges `EventEmitterPort` calls from Tokio/worker threads into GPUI's
/// foreground event loop without blocking callers.
#[derive(Clone)]
pub struct GpuiEventBus {
    sender: async_channel::Sender<DesktopEvent>,
    receiver: async_channel::Receiver<DesktopEvent>,
}

impl Default for GpuiEventBus {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuiEventBus {
    pub fn new() -> Self {
        let (sender, receiver) = async_channel::unbounded();
        Self { sender, receiver }
    }

    pub fn receiver(&self) -> async_channel::Receiver<DesktopEvent> {
        self.receiver.clone()
    }
}

impl EventEmitterPort for GpuiEventBus {
    fn emit(&self, event: &str, payload: Value) -> Result<(), EventError> {
        self.sender
            .try_send(DesktopEvent {
                name: event.to_string(),
                payload,
            })
            .map_err(|err| EventError::new(event, err.to_string()))?;

        if matches!(
            event,
            "transcript-updated"
                | "history-item-deleted"
                | "history-item-updated"
                | "history-item-restored"
                | "summary-updated"
                | "app-setting-updated"
        ) {
            let _ = self.sender.try_send(DesktopEvent {
                name: "sync:local-change".to_string(),
                payload: serde_json::json!({}),
            });
        }
        Ok(())
    }
}

/// Global handle to the shared multi-thread Tokio runtime used for SQLite,
/// HTTP, Sync, ASR, and LLM background operations.
#[derive(Clone)]
pub struct TokioRuntimeGlobal {
    runtime: Arc<tokio::runtime::Runtime>,
}

impl Global for TokioRuntimeGlobal {}

impl TokioRuntimeGlobal {
    pub fn new() -> Result<Self, std::io::Error> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .thread_name("sona-gpui-tokio")
            .build()?;
        Ok(Self {
            runtime: Arc::new(runtime),
        })
    }

    pub fn handle(&self) -> tokio::runtime::Handle {
        self.runtime.handle().clone()
    }

    pub fn spawn<F>(&self, future: F) -> tokio::task::JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.runtime.spawn(future)
    }
}

/// Global handle to the shared UI-agnostic `DesktopRuntime` and event bus.
#[derive(Clone)]
pub struct RuntimeGlobal {
    pub runtime: Arc<DesktopRuntime>,
    pub events: GpuiEventBus,
}

impl Global for RuntimeGlobal {}

/// Primary top-level workspace modes mirroring Sona Desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppMode {
    #[default]
    Create,
    Projects,
    Tools,
}

/// Sub-panels inside the `Tools` workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolId {
    #[default]
    Subtitles,
    VoiceTyping,
    ApiServer,
    Automation,
    Mcp,
    Cli,
    MediaServer,
}

impl ToolId {
    pub const ALL: [Self; 7] = [
        Self::Subtitles,
        Self::VoiceTyping,
        Self::ApiServer,
        Self::Automation,
        Self::Mcp,
        Self::Cli,
        Self::MediaServer,
    ];
}

/// Reactive application-level state owned by the main window shell.
pub struct AppState {
    pub mode: AppMode,
    pub active_tool: ToolId,
    pub projects: Vec<ProjectRecord>,
    pub active_project_id: Option<String>,
    pub history_items: Vec<HistoryItemRecord>,
    pub active_history_id: Option<String>,
    pub theme_preference: ThemePreference,
    pub locale_preference: LocalePreference,
    pub locale: Locale,
    pub storage_info: Option<StorageDirectoriesInfo>,
    pub build_version: SharedString,
    pub build_channel: SharedString,
    pub sync_status_label: SharedString,
    pub notification_count: usize,
    pub settings_open: bool,
    pub last_event_name: Option<SharedString>,
}

impl AppState {
    pub fn from_runtime(runtime: Option<&DesktopRuntime>) -> Self {
        let initial_config = runtime.and_then(|rt| rt.load_app_config().ok().flatten());
        let theme_preference = initial_config
            .as_ref()
            .and_then(|cfg| cfg.get("theme").and_then(Value::as_str))
            .map(ThemePreference::parse)
            .unwrap_or(ThemePreference::Auto);
        let locale_preference = initial_config
            .as_ref()
            .and_then(|cfg| {
                cfg.get("appLanguage")
                    .or_else(|| cfg.get("language"))
                    .or_else(|| cfg.get("locale"))
                    .and_then(Value::as_str)
            })
            .map(LocalePreference::parse)
            .unwrap_or(LocalePreference::Auto);
        let locale = locale_preference.resolve();
        let projects = runtime
            .and_then(|rt| rt.list_projects().ok())
            .unwrap_or_default();
        let history_items = runtime
            .and_then(|rt| rt.list_history_items().ok())
            .unwrap_or_default();
        let storage_info = runtime.map(|rt| rt.paths().storage_directories_info());

        Self {
            mode: AppMode::Create,
            active_tool: ToolId::Subtitles,
            projects,
            active_project_id: None,
            history_items,
            active_history_id: None,
            theme_preference,
            locale_preference,
            locale,
            storage_info,
            build_version: env!("SONA_DISPLAY_VERSION").into(),
            build_channel: env!("SONA_BUILD_CHANNEL").into(),
            sync_status_label: "Local".into(),
            notification_count: 0,
            settings_open: false,
            last_event_name: None,
        }
    }

    pub fn active_project_name(&self) -> Option<&str> {
        let id = self.active_project_id.as_deref()?;
        self.projects
            .iter()
            .find(|project| project.id == id)
            .map(|project| project.name.as_str())
    }
}

/// Starts a foreground GPUI task that drains `GpuiEventBus` and routes events
/// into the owning `AppState` entity.
pub fn attach_event_pump(
    bus: &GpuiEventBus,
    app_state: Entity<AppState>,
    cx: &mut App,
) -> gpui_kit::Task<()> {
    let receiver = bus.receiver();
    cx.spawn(async move |cx| {
        while let Ok(event) = receiver.recv().await {
            let weak = app_state.downgrade();
            cx.update(|cx| {
                let _ = weak.update(cx, |state, cx| {
                    state.last_event_name = Some(SharedString::from(event.name.clone()));
                    cx.notify();
                });
            });
            if weak.upgrade().is_none() {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_bus_forwards_events_and_sync_local_change() {
        let bus = GpuiEventBus::new();
        bus.emit("transcript-updated", serde_json::json!({"id": "1"}))
            .unwrap();
        let first = bus.receiver().try_recv().unwrap();
        let second = bus.receiver().try_recv().unwrap();
        assert_eq!(first.name, "transcript-updated");
        assert_eq!(second.name, "sync:local-change");
    }
}
