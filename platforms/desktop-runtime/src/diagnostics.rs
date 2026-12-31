use serde::{Deserialize, Serialize};

use crate::network::extract_network_settings_from_config;
use crate::runtime::DesktopRuntime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticSeverity {
    Ok,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticCheckItem {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub severity: DiagnosticSeverity,
    pub suggested_settings_tab: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopDiagnosticsReport {
    pub generated_at: String,
    pub platform: String,
    pub checks: Vec<DiagnosticCheckItem>,
}

impl DesktopDiagnosticsReport {
    pub fn collect(runtime: &DesktopRuntime) -> Self {
        let mut checks = Vec::new();

        // 1. SQLite health
        match runtime.list_projects() {
            Ok(projects) => {
                let history_count = runtime.list_history_items().map(|h| h.len()).unwrap_or(0);
                checks.push(DiagnosticCheckItem {
                    id: "sqlite".into(),
                    title: "SQLite Database".into(),
                    summary: format!(
                        "Schema v12 healthy ({} projects, {} history items).",
                        projects.len(),
                        history_count
                    ),
                    severity: DiagnosticSeverity::Ok,
                    suggested_settings_tab: Some("storage".into()),
                });
            }
            Err(err) => {
                checks.push(DiagnosticCheckItem {
                    id: "sqlite".into(),
                    title: "SQLite Database".into(),
                    summary: format!("Database access error: {err}"),
                    severity: DiagnosticSeverity::Error,
                    suggested_settings_tab: Some("storage".into()),
                });
            }
        }

        // 2. Active directories
        let data_dir = runtime.paths().active_data_dir();
        let models_dir = runtime.paths().active_models_dir();
        let data_ok = data_dir.is_dir();
        checks.push(DiagnosticCheckItem {
            id: "directories".into(),
            title: "Storage Directories".into(),
            summary: format!(
                "Data: {} · Models: {}",
                data_dir.display(),
                models_dir.display()
            ),
            severity: if data_ok {
                DiagnosticSeverity::Ok
            } else {
                DiagnosticSeverity::Error
            },
            suggested_settings_tab: Some("storage".into()),
        });

        // 3. Local ASR models
        let models = runtime.list_preset_models();
        let installed = models.iter().filter(|m| m.installed).count();
        checks.push(DiagnosticCheckItem {
            id: "models".into(),
            title: "Local ASR Models".into(),
            summary: if installed > 0 {
                format!("{installed} / {} preset models installed.", models.len())
            } else {
                "No local ASR models installed yet. Download a model or configure Cloud ASR.".into()
            },
            severity: if installed > 0 {
                DiagnosticSeverity::Ok
            } else {
                DiagnosticSeverity::Warning
            },
            suggested_settings_tab: Some("models".into()),
        });

        // 4. Audio capture devices
        let devices = runtime.list_audio_devices();
        checks.push(DiagnosticCheckItem {
            id: "audio".into(),
            title: "Audio Capture Devices".into(),
            summary: format!(
                "{} microphone(s), {} system output loopback device(s) detected.",
                devices.microphones.len(),
                devices.system_outputs.len()
            ),
            severity: if devices.microphones.is_empty() {
                DiagnosticSeverity::Warning
            } else {
                DiagnosticSeverity::Ok
            },
            suggested_settings_tab: Some("microphone".into()),
        });

        // 5. Network & Proxy
        let config = runtime.load_app_config().ok().flatten();
        let (proxy, mirrors, metered_policy) =
            extract_network_settings_from_config(config.as_ref());
        checks.push(DiagnosticCheckItem {
            id: "network".into(),
            title: "Network & Proxy".into(),
            summary: format!(
                "Proxy mode: {:?} · GitHub mirror: {:?} · Metered policy: {:?}",
                proxy.mode, mirrors.github_mirror, metered_policy
            ),
            severity: DiagnosticSeverity::Ok,
            suggested_settings_tab: Some("network".into()),
        });

        Self {
            generated_at: crate::time::utc_now_rfc3339(),
            platform: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
            checks,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::DesktopPaths;

    #[test]
    fn collects_diagnostics_report_for_fresh_runtime() {
        let temp = tempfile::tempdir().unwrap();
        let runtime = DesktopRuntime::builder()
            .with_paths(DesktopPaths::from_root(temp.path().to_path_buf()))
            .build()
            .unwrap();

        let report = DesktopDiagnosticsReport::collect(&runtime);
        assert_eq!(report.checks.len(), 5);
        assert_eq!(report.checks[0].id, "sqlite");
        assert_eq!(report.checks[0].severity, DiagnosticSeverity::Ok);
    }
}
