use serde::Deserialize;
use sona_core::dashboard::models::{
    DashboardProjectScope, DashboardSnapshotDomainModel, DashboardTimeRange,
};
use std::sync::Arc;
use tauri::State;

pub use crate::platform::dashboard::AppDashboardService;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardSnapshotRequest {
    pub deep: bool,
    #[serde(default)]
    pub range: DashboardTimeRange,
    #[serde(default)]
    pub scope: DashboardProjectScope,
}

pub async fn get_dashboard_snapshot_with_service(
    service: &Arc<AppDashboardService>,
    request: DashboardSnapshotRequest,
) -> Result<DashboardSnapshotDomainModel, String> {
    let time = sona_runtime_fs::dashboard_snapshot_time_now();
    let snapshot = service
        .build_snapshot_with_options_at(request.deep, request.range, request.scope, time)
        .await
        .map_err(|error| error.to_string())?;
    sona_ts_bind::validate_dashboard_snapshot_for_typescript(&snapshot)
        .map_err(|error| error.to_string())?;
    Ok(snapshot)
}

pub async fn get_dashboard_snapshot(
    dashboard_state: State<'_, crate::platform::dashboard::DesktopDashboardState>,
    request: DashboardSnapshotRequest,
) -> Result<DashboardSnapshotDomainModel, String> {
    let service = dashboard_state.current_service()?;
    get_dashboard_snapshot_with_service(&service, request).await
}
