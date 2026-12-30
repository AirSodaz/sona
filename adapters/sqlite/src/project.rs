use crate::DatabaseError;
use crate::ports::Database as DatabasePort;
use rusqlite::OptionalExtension;
use rusqlite::types::Type;
use serde_json::{Map, Value, json};
use sona_core::backup::LegacyBackupProjectRecord;
use sona_core::dashboard::error::DashboardError;
use sona_core::dashboard::ports::ProjectRepository as DashboardProjectRepository;
use sona_core::ports::time::ClockPort;
use sona_core::project::ports::ProjectIdGenerator;
use sona_core::project::ports::ProjectRepository;
use sona_core::project::{
    ProjectCascadeAction, ProjectCreateInput, ProjectError, ProjectPipelineConfig, ProjectRecord,
    ProjectRepositorySnapshot, ProjectUpdateInput,
};
use sona_core::sync::SyncEntityKind;
use std::sync::Arc;

use crate::sync_repository::{
    record_local_delete_in_transaction, record_local_field_change_if_changed_in_transaction,
    record_local_field_change_in_transaction,
};

pub const ACTIVE_PROJECT_SETTINGS_KEY: &str = "sona-active-project-id";

#[derive(Clone)]
pub struct SqliteProjectRepository<D = crate::Database>
where
    D: DatabasePort,
{
    db: Arc<D>,
}

crate::impl_db_repository!(SqliteProjectRepository);

pub struct SqliteProjectAdapter<D = crate::Database>
where
    D: DatabasePort,
{
    repository: SqliteProjectRepository<D>,
    ids: Arc<dyn ProjectIdGenerator>,
    clock: Arc<dyn ClockPort>,
}

impl<D> SqliteProjectAdapter<D>
where
    D: DatabasePort,
{
    pub fn new(db: Arc<D>, ids: Arc<dyn ProjectIdGenerator>, clock: Arc<dyn ClockPort>) -> Self {
        Self {
            repository: SqliteProjectRepository::new(db),
            ids,
            clock,
        }
    }

    pub fn load_project_state(&self) -> Result<ProjectRepositorySnapshot, ProjectError>
    where
        D: 'static,
    {
        let projects = self.list_projects()?;
        let active_project_id = self.get_active_project_id()?;
        Ok(ProjectRepositorySnapshot {
            projects,
            active_project_id,
        })
    }

    pub fn replace_projects(&self, projects: Vec<ProjectRecord>) -> Result<(), ProjectError> {
        let stored_projects = projects
            .iter()
            .map(|project| LegacyBackupProjectRecord {
                id: project.id.clone(),
                name: project.name.clone(),
                description: project.description.clone(),
                icon: project.icon.clone().unwrap_or_default(),
                color: project.color.clone().unwrap_or_default(),
                sort_order: project.sort_order,
                created_at: project.created_at,
                updated_at: project.updated_at,
            })
            .collect::<Vec<_>>();
        let now_ms = self
            .clock
            .now_ms()
            .map_err(|error| ProjectError::Repository(error.to_string()))?;
        self.repository
            .get_db()
            .and_then(|db| {
                db.with_rw_transaction(|tx| {
                    let existing_ids: std::collections::BTreeSet<String> = {
                        let mut stmt = tx.prepare_cached("SELECT id FROM projects")?;
                        let rows = stmt.query_map([], |row| row.get(0))?;
                        rows.collect::<Result<_, _>>()?
                    };
                    let removed_ids = existing_ids
                        .iter()
                        .filter(|id| !projects.iter().any(|project| &project.id == *id))
                        .cloned()
                        .collect::<std::collections::BTreeSet<_>>();
                    let affected_history_ids = load_affected_project_ids(
                        tx,
                        "SELECT id, project_id FROM history_items WHERE project_id IS NOT NULL AND status = 'complete'",
                        &removed_ids,
                    )?;
                    let affected_rule_ids = load_affected_project_ids(
                        tx,
                        "SELECT id, project_id FROM automation_rules WHERE project_id != ''",
                        &removed_ids,
                    )?;
                    replace_projects_in_transaction(tx, &stored_projects)?;
                    for item_id in &affected_history_ids {
                        record_history_project_clear_in_transaction(tx, item_id, now_ms)?;
                    }
                    for rule_id in &affected_rule_ids {
                        record_rule_project_clear_in_transaction(tx, rule_id, now_ms)?;
                    }
                    for project_id in &removed_ids {
                        tx.execute(
                            "DELETE FROM app_settings WHERE key = ?1 AND (value = ?2 OR json_extract(value, '$') = ?2)",
                            rusqlite::params![ACTIVE_PROJECT_SETTINGS_KEY, project_id],
                        )?;
                        record_local_delete_in_transaction(
                            tx,
                            SyncEntityKind::Project,
                            project_id,
                            now_ms,
                        )?;
                    }
                    for (project, stored_project) in projects.iter().zip(&stored_projects) {
                        record_project_sync_fields(tx, stored_project, Some(project.sort_order))?;
                        if let Some(pipeline) = project.pipeline.as_ref() {
                            let payload = serde_json::to_string(pipeline)
                                .map_err(DatabaseError::SerializationError)?;
                            tx.execute(
                                "INSERT INTO project_pipelines (project_id, pipeline_json, updated_at) VALUES (?1, ?2, ?3) ON CONFLICT(project_id) DO UPDATE SET pipeline_json = excluded.pipeline_json, updated_at = excluded.updated_at",
                                rusqlite::params![project.id, payload, project.updated_at as i64],
                            )?;
                            record_local_field_change_if_changed_in_transaction(
                                tx,
                                SyncEntityKind::Project,
                                &project.id,
                                "pipeline",
                                serde_json::to_value(pipeline)
                                    .map_err(DatabaseError::SerializationError)?,
                                now_ms,
                            )?;
                        } else {
                            tx.execute(
                                "DELETE FROM project_pipelines WHERE project_id = ?1",
                                [&project.id],
                            )?;
                        }
                    }
                    Ok(())
                })
            })
            .map_err(|error| ProjectError::Repository(error.to_string()))
    }

    pub fn replace_projects_json(&self, values: Vec<Value>) -> Result<(), ProjectError> {
        let projects = values
            .into_iter()
            .enumerate()
            .map(|(index, mut value)| {
                if let Some(obj) = value.as_object_mut() {
                    obj.entry("sortOrder").or_insert_with(|| json!(index));
                    obj.entry("createdAt").or_insert_with(|| json!(0));
                    obj.entry("updatedAt").or_insert_with(|| json!(0));
                }
                serde_json::from_value(value)
            })
            .collect::<Result<Vec<ProjectRecord>, _>>()?;
        self.replace_projects(projects)
    }

    pub fn delete_project_with_cascade(
        &self,
        project_id: &str,
        cascade_action: ProjectCascadeAction,
    ) -> Result<(), ProjectError> {
        let now_ms = self
            .clock
            .now_ms()
            .map_err(|error| ProjectError::Repository(error.to_string()))?;
        self.repository
            .get_db()
            .and_then(|db| {
                db.with_rw_transaction(|tx| {
                    let affected_items: Vec<(String, Option<i64>)> = {
                        let mut stmt = tx.prepare(
                            "SELECT id, deleted_at FROM history_items WHERE project_id = ?1 AND status = 'complete'",
                        )?;
                        let rows = stmt.query_map([project_id], |row| {
                            Ok((row.get::<_, String>(0)?, row.get::<_, Option<i64>>(1)?))
                        })?;
                        rows.collect::<Result<Vec<_>, _>>()?
                    };
                    if cascade_action == ProjectCascadeAction::DeleteItems {
                        tx.execute(
                            "UPDATE history_items SET project_id = NULL, deleted_at = COALESCE(deleted_at, ?1) WHERE project_id = ?2",
                            rusqlite::params![now_ms as i64, project_id],
                        )?;
                    } else {
                        tx.execute(
                            "UPDATE history_items SET project_id = NULL WHERE project_id = ?1",
                            [project_id],
                        )?;
                    }
                    for (item_id, existing_deleted_at) in &affected_items {
                        record_local_field_change_in_transaction(
                            tx,
                            SyncEntityKind::HistoryItem,
                            item_id,
                            "projectId",
                            Value::Null,
                            now_ms,
                        )?;
                        if cascade_action == ProjectCascadeAction::DeleteItems && existing_deleted_at.is_none() {
                            record_local_field_change_in_transaction(
                                tx,
                                SyncEntityKind::HistoryItem,
                                item_id,
                                "deletedAt",
                                json!(now_ms as i64),
                                now_ms,
                            )?;
                        }
                    }
                    tx.execute(
                        "DELETE FROM project_pipelines WHERE project_id = ?1",
                        [project_id],
                    )?;
                    tx.execute(
                        "DELETE FROM app_settings WHERE key = ?1 AND (value = ?2 OR json_extract(value, '$') = ?2)",
                        rusqlite::params![ACTIVE_PROJECT_SETTINGS_KEY, project_id],
                    )?;
                    let affected_rule_ids: Vec<String> = {
                        let mut stmt = tx.prepare(
                            "SELECT id FROM automation_rules WHERE project_id = ?1",
                        )?;
                        let rows = stmt.query_map([project_id], |row| row.get::<_, String>(0))?;
                        rows.collect::<Result<Vec<_>, _>>()?
                    };
                    tx.execute(
                        "UPDATE automation_rules SET project_id = '', enabled = 0 WHERE project_id = ?1",
                        [project_id],
                    )?;
                    for rule_id in &affected_rule_ids {
                        record_rule_project_clear_in_transaction(tx, rule_id, now_ms)?;
                    }
                    tx.execute("DELETE FROM projects WHERE id = ?1", [project_id])?;
                    crate::llm_usage::clear_llm_usage_project_id_in_transaction(tx, project_id)?;
                    record_local_delete_in_transaction(
                        tx,
                        SyncEntityKind::Project,
                        project_id,
                        now_ms,
                    )?;
                    Ok(())
                })
            })
            .map_err(|error| ProjectError::Repository(error.to_string()))
    }

    /// Loads the deterministic pipeline attached to a project. Pipelines are
    /// stored separately so project rows remain schema-compatible.
    pub fn get_project_pipeline(
        &self,
        project_id: &str,
    ) -> Result<Option<ProjectPipelineConfig>, ProjectError> {
        self.repository
            .get_db()
            .and_then(|db| {
                db.with_read_connection(|conn| {
                    let json: Option<String> = conn
                        .query_row(
                            "SELECT pipeline_json FROM project_pipelines WHERE project_id = ?1",
                            [project_id],
                            |row| row.get(0),
                        )
                        .optional()?;
                    json.map(|value| {
                        serde_json::from_str(&value).map_err(DatabaseError::SerializationError)
                    })
                    .transpose()
                })
            })
            .map_err(|error| ProjectError::Repository(error.to_string()))
    }

    /// Persists (or replaces) a project's pipeline snapshot.
    pub fn set_project_pipeline(
        &self,
        project_id: &str,
        pipeline: &ProjectPipelineConfig,
    ) -> Result<(), ProjectError> {
        let payload = serde_json::to_string(pipeline)
            .map_err(|error| ProjectError::Repository(error.to_string()))?;
        let now_ms = self
            .clock
            .now_ms()
            .map_err(|error| ProjectError::Repository(error.to_string()))?;
        self.repository
            .get_db()
            .and_then(|db| {
                db.with_rw_transaction(|tx| {
                    tx.execute(
                        "INSERT INTO project_pipelines (project_id, pipeline_json, updated_at) VALUES (?1, ?2, ?3) ON CONFLICT(project_id) DO UPDATE SET pipeline_json = excluded.pipeline_json, updated_at = excluded.updated_at",
                        rusqlite::params![project_id, payload, now_ms as i64],
                    )?;
                    let val = serde_json::to_value(pipeline)
                        .map_err(DatabaseError::SerializationError)?;
                    record_local_field_change_in_transaction(
                        tx,
                        SyncEntityKind::Project,
                        project_id,
                        "pipeline",
                        val,
                        now_ms,
                    )?;
                    Ok(())
                })
            })
            .map_err(|error| ProjectError::Repository(error.to_string()))
    }
}

/// Merges a legacy rule export target into a project's pipeline JSON.
///
/// Returns `false` when the pipeline already exports somewhere (the caller keeps
/// the rule directory untouched). `enabled` is only inserted when absent so a
/// disabled pipeline is never re-enabled by the backfill.
pub(crate) fn merge_rule_export_into_pipeline(
    tx: &rusqlite::Transaction<'_>,
    project_id: &str,
    directory: &str,
    format: &str,
    prefix: &str,
) -> Result<bool, rusqlite::Error> {
    let mut map = {
        let mut stmt =
            tx.prepare("SELECT pipeline_json FROM project_pipelines WHERE project_id = ?1")?;
        let mut rows = stmt.query([project_id])?;
        match rows.next()? {
            Some(row) => {
                let raw: String = row.get(0)?;
                match serde_json::from_str::<Value>(&raw) {
                    Ok(Value::Object(map)) => map,
                    _ => Map::new(),
                }
            }
            None => Map::new(),
        }
    };

    let already_configured = map.get("autoExport") == Some(&Value::Bool(true))
        && map
            .get("exportDirectory")
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty());
    if already_configured {
        return Ok(false);
    }

    map.entry("enabled".to_string()).or_insert(json!(true));
    map.insert("autoExport".to_string(), json!(true));
    map.insert("exportDirectory".to_string(), json!(directory));
    map.insert("exportFormat".to_string(), json!(format));
    map.insert("exportFileNamePrefix".to_string(), json!(prefix));

    tx.execute(
        "INSERT INTO project_pipelines (project_id, pipeline_json, updated_at)
         VALUES (?1, ?2, 0)
         ON CONFLICT(project_id) DO UPDATE SET pipeline_json = excluded.pipeline_json",
        rusqlite::params![project_id, Value::Object(map).to_string()],
    )?;
    Ok(true)
}

const PROJECT_COLUMNS: [&str; 8] = [
    "id",
    "name",
    "description",
    "icon",
    "color",
    "sort_order",
    "created_at",
    "updated_at",
];

const PROJECT_UPDATE_COLUMNS: [&str; 5] = ["name", "icon", "color", "description", "updated_at"];

fn project_column_list(columns: &[&str]) -> String {
    columns.join(", ")
}

fn project_named_param_list(columns: &[&str]) -> String {
    columns
        .iter()
        .map(|column| format!(":{column}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn project_select_columns() -> String {
    project_column_list(&PROJECT_COLUMNS)
}

fn project_insert_sql() -> String {
    format!(
        "INSERT INTO projects ({}) VALUES ({})",
        project_column_list(&PROJECT_COLUMNS),
        project_named_param_list(&PROJECT_COLUMNS)
    )
}

fn project_update_sql() -> String {
    let assignments = PROJECT_UPDATE_COLUMNS
        .iter()
        .map(|column| format!("{column} = :{column}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("UPDATE projects SET {assignments} WHERE id = :id")
}

fn load_projects(
    conn: &rusqlite::Connection,
) -> Result<Vec<LegacyBackupProjectRecord>, DatabaseError> {
    let columns = project_select_columns();
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {columns} FROM projects ORDER BY sort_order, id"
    ))?;
    let rows = stmt.query_map([], map_row_to_project)?;
    let mut projects = Vec::new();
    for row in rows {
        projects.push(row?);
    }
    Ok(projects)
}

pub(crate) fn load_projects_in_transaction(
    tx: &rusqlite::Transaction<'_>,
) -> Result<Vec<LegacyBackupProjectRecord>, DatabaseError> {
    load_projects(tx)
}

pub(crate) fn insert_projects_in_transaction(
    tx: &rusqlite::Transaction<'_>,
    projects: &[LegacyBackupProjectRecord],
) -> Result<(), DatabaseError> {
    let sql = project_insert_sql();
    for project in projects {
        write_project_row(tx, &sql, project)?;
    }
    Ok(())
}

pub(crate) fn delete_projects_in_transaction(
    tx: &rusqlite::Transaction<'_>,
) -> Result<(), DatabaseError> {
    tx.execute(
        "UPDATE automation_rules SET project_id = '', enabled = 0 WHERE project_id != ''",
        [],
    )?;
    tx.execute("DELETE FROM projects", [])?;
    crate::llm_usage::clear_all_llm_usage_project_ids_in_transaction(tx)?;
    Ok(())
}

fn replace_projects_in_transaction(
    tx: &rusqlite::Transaction<'_>,
    projects: &[LegacyBackupProjectRecord],
) -> Result<(), DatabaseError> {
    tx.execute(
        "CREATE TEMPORARY TABLE keep_projects (id TEXT PRIMARY KEY)",
        [],
    )?;
    {
        let mut keep = tx.prepare_cached("INSERT INTO keep_projects (id) VALUES (?1)")?;
        for project in projects.iter().filter(|project| !project.id.is_empty()) {
            keep.execute([project.id.as_str()])?;
        }
    }
    tx.execute(
        "DELETE FROM projects WHERE id NOT IN (SELECT id FROM keep_projects)",
        [],
    )?;
    tx.execute(
        "UPDATE automation_rules SET project_id = '', enabled = 0
         WHERE project_id != ''
           AND project_id NOT IN (SELECT id FROM keep_projects)",
        [],
    )?;
    crate::llm_usage::clear_llm_usage_project_ids_not_in_keep_table_in_transaction(tx)?;
    tx.execute("DROP TABLE keep_projects", [])?;

    let assignments = PROJECT_COLUMNS
        .iter()
        .filter(|&&column| column != "id")
        .map(|column| format!("{column} = excluded.{column}"))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "INSERT INTO projects ({}) VALUES ({}) ON CONFLICT(id) DO UPDATE SET {assignments}",
        project_column_list(&PROJECT_COLUMNS),
        project_named_param_list(&PROJECT_COLUMNS)
    );
    for project in projects {
        write_project_row(tx, &sql, project)?;
    }
    Ok(())
}

fn load_affected_project_ids(
    tx: &rusqlite::Transaction<'_>,
    query: &str,
    removed_project_ids: &std::collections::BTreeSet<String>,
) -> Result<Vec<String>, DatabaseError> {
    let mut stmt = tx.prepare(query)?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut affected_ids = Vec::new();
    for row in rows {
        let (entity_id, project_id) = row?;
        if removed_project_ids.contains(&project_id) {
            affected_ids.push(entity_id);
        }
    }
    Ok(affected_ids)
}

fn record_history_project_clear_in_transaction(
    tx: &rusqlite::Transaction<'_>,
    item_id: &str,
    now_ms: u64,
) -> Result<(), DatabaseError> {
    record_local_field_change_in_transaction(
        tx,
        SyncEntityKind::HistoryItem,
        item_id,
        "projectId",
        Value::Null,
        now_ms,
    )
}

impl<D> SqliteProjectRepository<D>
where
    D: DatabasePort,
{
    fn get_by_id_from_conn(
        conn: &rusqlite::Connection,
        project_id: &str,
    ) -> Result<Option<LegacyBackupProjectRecord>, DatabaseError> {
        let columns = project_select_columns();
        let mut stmt =
            conn.prepare_cached(&format!("SELECT {columns} FROM projects WHERE id = ?1"))?;
        let mut rows = stmt.query([project_id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(map_row_to_project(row)?))
        } else {
            Ok(None)
        }
    }
}

fn record_rule_project_clear_in_transaction(
    tx: &rusqlite::Transaction<'_>,
    rule_id: &str,
    now_ms: u64,
) -> Result<(), DatabaseError> {
    record_local_field_change_in_transaction(
        tx,
        SyncEntityKind::AutomationRule,
        rule_id,
        "projectId",
        json!(""),
        now_ms,
    )
}

pub(crate) fn record_project_sync_fields(
    tx: &rusqlite::Transaction<'_>,
    project: &LegacyBackupProjectRecord,
    sort_order: Option<usize>,
) -> Result<(), DatabaseError> {
    let now_ms = project.updated_at.max(project.created_at);
    let mut fields = vec![
        ("name", serde_json::json!(project.name)),
        ("description", serde_json::json!(project.description)),
        ("icon", serde_json::json!(project.icon)),
        ("color", serde_json::json!(project.color)),
        ("createdAt", serde_json::json!(project.created_at)),
        ("updatedAt", serde_json::json!(project.updated_at)),
    ];
    if let Some(sort_order) = sort_order {
        fields.push(("sortOrder", serde_json::json!(sort_order)));
    }
    for (field, value) in fields {
        record_local_field_change_if_changed_in_transaction(
            tx,
            SyncEntityKind::Project,
            &project.id,
            field,
            value,
            now_ms,
        )?;
    }
    Ok(())
}

fn write_project_row(
    conn: &rusqlite::Connection,
    sql: &str,
    project: &LegacyBackupProjectRecord,
) -> Result<(), rusqlite::Error> {
    conn.execute(
        sql,
        rusqlite::named_params! {
            ":id": &project.id,
            ":name": &project.name,
            ":description": &project.description,
            ":icon": &project.icon,
            ":color": &project.color,
            ":sort_order": project.sort_order as i64,
            ":created_at": project.created_at as i64,
            ":updated_at": project.updated_at as i64,
        },
    )?;
    Ok(())
}

fn update_project_row(
    conn: &rusqlite::Connection,
    project: &LegacyBackupProjectRecord,
) -> Result<(), rusqlite::Error> {
    conn.execute(
        &project_update_sql(),
        rusqlite::named_params! {
            ":name": &project.name,
            ":icon": &project.icon,
            ":color": &project.color,
            ":description": &project.description,
            ":updated_at": project.updated_at as i64,
            ":id": &project.id,
        },
    )?;
    Ok(())
}

fn apply_project_update(project: &mut LegacyBackupProjectRecord, updates: ProjectUpdateInput) {
    if let Some(value) = updates.name {
        project.name = value;
    }
    if let Some(value) = updates.icon {
        project.icon = value;
    }
    if let Some(value) = updates.color {
        project.color = value;
    }
    if let Some(value) = updates.description {
        project.description = value;
    }
}

fn map_row_to_project(row: &rusqlite::Row) -> rusqlite::Result<LegacyBackupProjectRecord> {
    let id: String = row.get("id")?;
    let name: String = row.get("name")?;
    let description: String = row.get("description")?;
    let icon: Option<String> = row.get("icon")?;
    let color: Option<String> = row.get("color")?;
    let sort_order: i64 = row.get("sort_order")?;
    let created_at: i64 = row.get("created_at")?;
    let updated_at: i64 = row.get("updated_at")?;
    Ok(LegacyBackupProjectRecord {
        id,
        name,
        description,
        icon: icon.unwrap_or_default(),
        color: color.unwrap_or_default(),
        sort_order: checked_usize_column(row, "sort_order", sort_order)?,
        created_at: checked_u64_column(row, "created_at", created_at)?,
        updated_at: checked_u64_column(row, "updated_at", updated_at)?,
    })
}

fn project_record_from_legacy(
    legacy_project: LegacyBackupProjectRecord,
    pipeline: Option<ProjectPipelineConfig>,
) -> ProjectRecord {
    ProjectRecord {
        id: legacy_project.id,
        name: legacy_project.name,
        description: legacy_project.description,
        icon: (!legacy_project.icon.is_empty()).then_some(legacy_project.icon),
        color: (!legacy_project.color.is_empty()).then_some(legacy_project.color),
        sort_order: legacy_project.sort_order,
        created_at: legacy_project.created_at,
        updated_at: legacy_project.updated_at,
        pipeline,
    }
}

fn checked_u64_column(row: &rusqlite::Row<'_>, column: &str, value: i64) -> rusqlite::Result<u64> {
    let column_index = row.as_ref().column_index(column)?;
    u64::try_from(value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column_index, Type::Integer, Box::new(error))
    })
}

fn checked_usize_column(
    row: &rusqlite::Row<'_>,
    column: &str,
    value: i64,
) -> rusqlite::Result<usize> {
    let column_index = row.as_ref().column_index(column)?;
    usize::try_from(value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column_index, Type::Integer, Box::new(error))
    })
}

#[async_trait::async_trait]
impl<D> DashboardProjectRepository for SqliteProjectRepository<D>
where
    D: DatabasePort,
{
    async fn count_projects(&self) -> Result<u64, DashboardError> {
        let count: i64 = self
            .get_db()
            .and_then(|db| {
                db.with_read_connection(|conn| {
                    conn.query_row("SELECT COUNT(*) FROM projects", [], |row| row.get(0))
                        .map_err(DatabaseError::QueryError)
                })
            })
            .map_err(|error| DashboardError::ProjectRepository(error.to_string()))?;
        Ok(count as u64)
    }

    async fn list_projects_meta(
        &self,
    ) -> Result<Vec<sona_core::dashboard::models::DashboardProjectMeta>, DashboardError> {
        self.get_db()
            .and_then(|db| {
                db.with_read_connection(|conn| {
                    let mut stmt = conn.prepare_cached(
                        "SELECT id, name, icon, color FROM projects ORDER BY sort_order, id",
                    )?;
                    let rows = stmt.query_map([], |row| {
                        Ok(sona_core::dashboard::models::DashboardProjectMeta {
                            id: row.get(0)?,
                            name: row.get(1)?,
                            icon: row.get(2)?,
                            color: row.get(3)?,
                        })
                    })?;
                    let mut items = Vec::new();
                    for row in rows {
                        items.push(row?);
                    }
                    Ok(items)
                })
            })
            .map_err(|error| DashboardError::ProjectRepository(error.to_string()))
    }
}

impl<D> ProjectRepository for SqliteProjectAdapter<D>
where
    D: DatabasePort + 'static,
{
    fn list_projects(&self) -> Result<Vec<ProjectRecord>, ProjectError> {
        self.repository
            .get_db()
            .and_then(|db| {
                db.with_read_connection(|conn| {
                    let mut stmt = conn.prepare_cached(
                        "SELECT p.id, p.name, p.description, p.icon, p.color, p.sort_order, p.created_at, p.updated_at, pp.pipeline_json
                         FROM projects p
                         LEFT JOIN project_pipelines pp ON pp.project_id = p.id
                         ORDER BY p.sort_order, p.id",
                    )?;
                    let rows = stmt.query_map([], |row| {
                        let id: String = row.get(0)?;
                        let name: String = row.get(1)?;
                        let description: String = row.get(2)?;
                        let icon: Option<String> = row.get(3)?;
                        let color: Option<String> = row.get(4)?;
                        let sort_order: i64 = row.get(5)?;
                        let created_at: i64 = row.get(6)?;
                        let updated_at: i64 = row.get(7)?;
                        let pipeline_json: Option<String> = row.get(8)?;

                        let pipeline = pipeline_json
                            .map(|s| serde_json::from_str::<ProjectPipelineConfig>(&s))
                            .transpose()
                            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;

                        let sort_order = usize::try_from(sort_order).map_err(|e| {
                            rusqlite::Error::FromSqlConversionFailure(5, Type::Integer, Box::new(e))
                        })?;
                        let created_at = u64::try_from(created_at).map_err(|e| {
                            rusqlite::Error::FromSqlConversionFailure(6, Type::Integer, Box::new(e))
                        })?;
                        let updated_at = u64::try_from(updated_at).map_err(|e| {
                            rusqlite::Error::FromSqlConversionFailure(7, Type::Integer, Box::new(e))
                        })?;

                        Ok(ProjectRecord {
                            id,
                            name,
                            description,
                            icon: icon.filter(|s| !s.is_empty()),
                            color: color.filter(|s| !s.is_empty()),
                            sort_order,
                            created_at,
                            updated_at,
                            pipeline,
                        })
                    })?;
                    let mut projects = Vec::new();
                    for row in rows {
                        projects.push(row?);
                    }
                    Ok(projects)
                })
            })
            .map_err(|e| ProjectError::Repository(e.to_string()))
    }

    fn create_project(&self, input: ProjectCreateInput) -> Result<ProjectRecord, ProjectError> {
        let pipeline = input.pipeline;
        let now_ms = self
            .clock
            .now_ms()
            .map_err(|error| ProjectError::Repository(error.to_string()))?;
        let mut project = LegacyBackupProjectRecord {
            id: self.ids.generate_id(),
            name: input.name,
            description: input.description.unwrap_or_default(),
            icon: input.icon.unwrap_or_default(),
            color: input.color.unwrap_or_default(),
            sort_order: 0,
            created_at: now_ms,
            updated_at: now_ms,
        };
        self.repository
            .get_db()
            .and_then(|db| {
                db.with_rw_transaction(|tx| {
                    project.sort_order = usize::try_from(
                        tx.query_row("SELECT COUNT(*) FROM projects", [], |row| row.get::<_, i64>(0))?,
                    )
                    .map_err(|error| DatabaseError::Internal(error.to_string()))?;
                    write_project_row(tx, &project_insert_sql(), &project)?;
                    record_project_sync_fields(tx, &project, Some(project.sort_order))?;
                    if let Some(pipeline) = pipeline.as_ref() {
                        let payload = serde_json::to_string(pipeline)
                            .map_err(DatabaseError::SerializationError)?;
                        tx.execute(
                            "INSERT INTO project_pipelines (project_id, pipeline_json, updated_at) VALUES (?1, ?2, ?3)",
                            rusqlite::params![project.id, payload, now_ms as i64],
                        )?;
                        record_local_field_change_in_transaction(
                            tx,
                            SyncEntityKind::Project,
                            &project.id,
                            "pipeline",
                            serde_json::to_value(pipeline)
                                .map_err(DatabaseError::SerializationError)?,
                            now_ms,
                        )?;
                    }
                    Ok(())
                })
            })
            .map_err(|error| ProjectError::Repository(error.to_string()))?;
        Ok(project_record_from_legacy(project, pipeline))
    }

    fn update_project(
        &self,
        project_id: &str,
        updates: ProjectUpdateInput,
    ) -> Result<Option<ProjectRecord>, ProjectError> {
        let now_ms = self
            .clock
            .now_ms()
            .map_err(|error| ProjectError::Repository(error.to_string()))?;
        self.repository
            .get_db()
            .and_then(|db| {
                db.with_rw_transaction(|tx| {
                    let Some(mut project) = SqliteProjectRepository::<D>::get_by_id_from_conn(tx, project_id)? else {
                        return Ok(None);
                    };
                    apply_project_update(&mut project, updates.clone());
                    project.updated_at = now_ms;
                    update_project_row(tx, &project)?;
                    record_project_sync_fields(tx, &project, None)?;
                    if let Some(pipeline) = updates.pipeline.as_ref() {
                        let payload = serde_json::to_string(pipeline)
                            .map_err(DatabaseError::SerializationError)?;
                        tx.execute(
                            "INSERT INTO project_pipelines (project_id, pipeline_json, updated_at) VALUES (?1, ?2, ?3) ON CONFLICT(project_id) DO UPDATE SET pipeline_json = excluded.pipeline_json, updated_at = excluded.updated_at",
                            rusqlite::params![project_id, payload, now_ms as i64],
                        )?;
                        record_local_field_change_in_transaction(
                            tx,
                            SyncEntityKind::Project,
                            project_id,
                            "pipeline",
                            serde_json::to_value(pipeline)
                                .map_err(DatabaseError::SerializationError)?,
                            now_ms,
                        )?;
                    }
                    let pipeline = if updates.pipeline.is_some() {
                        updates.pipeline.clone()
                    } else {
                        tx.query_row(
                            "SELECT pipeline_json FROM project_pipelines WHERE project_id = ?1",
                            [project_id],
                            |row| row.get::<_, String>(0),
                        )
                        .optional()?
                        .map(|value| serde_json::from_str(&value))
                        .transpose()
                        .map_err(DatabaseError::SerializationError)?
                    };
                    Ok(Some(project_record_from_legacy(project, pipeline)))
                })
            })
            .map_err(|error| ProjectError::Repository(error.to_string()))
    }

    fn delete_project(&self, project_id: &str) -> Result<(), ProjectError> {
        SqliteProjectAdapter::delete_project_with_cascade(
            self,
            project_id,
            ProjectCascadeAction::MoveToInbox,
        )
    }

    fn delete_project_with_cascade(
        &self,
        project_id: &str,
        cascade_action: ProjectCascadeAction,
    ) -> Result<(), ProjectError> {
        SqliteProjectAdapter::delete_project_with_cascade(self, project_id, cascade_action)
    }

    fn reorder_projects(
        &self,
        project_ids: Vec<String>,
    ) -> Result<Vec<ProjectRecord>, ProjectError> {
        let existing = self.list_projects()?;
        let expected = existing
            .iter()
            .map(|project| project.id.as_str())
            .collect::<std::collections::HashSet<_>>();
        let actual = project_ids
            .iter()
            .map(String::as_str)
            .collect::<std::collections::HashSet<_>>();
        if actual.len() != project_ids.len() || actual != expected {
            return Err(ProjectError::InvalidInput(
                "Project reorder must contain every project exactly once.".to_string(),
            ));
        }
        let now_ms = self
            .clock
            .now_ms()
            .map_err(|error| ProjectError::Repository(error.to_string()))?;
        self.repository
            .get_db()
            .and_then(|db| {
                db.with_rw_transaction(|tx| {
                    let mut stmt =
                        tx.prepare_cached("UPDATE projects SET sort_order = ?1 WHERE id = ?2")?;
                    for (sort_order, project_id) in project_ids.iter().enumerate() {
                        stmt.execute(rusqlite::params![sort_order as i64, project_id])?;
                    }
                    drop(stmt);
                    for (sort_order, project_id) in project_ids.iter().enumerate() {
                        record_local_field_change_if_changed_in_transaction(
                            tx,
                            SyncEntityKind::Project,
                            project_id,
                            "sortOrder",
                            serde_json::json!(sort_order),
                            now_ms,
                        )?;
                    }
                    Ok(())
                })
            })
            .map_err(|error| ProjectError::Repository(error.to_string()))?;
        self.list_projects()
    }

    fn get_active_project_id(&self) -> Result<Option<String>, ProjectError> {
        self.repository
            .get_db()
            .and_then(|db| {
                db.with_read_connection(|conn| {
                    let value = conn
                        .query_row(
                            "SELECT value FROM app_settings WHERE key = ?1",
                            [ACTIVE_PROJECT_SETTINGS_KEY],
                            |row| row.get::<_, String>(0),
                        )
                        .optional()?;
                    value
                        .map(|value| serde_json::from_str::<Value>(&value))
                        .transpose()
                        .map(|value| value.as_ref().and_then(Value::as_str).map(str::to_owned))
                        .map_err(DatabaseError::SerializationError)
                })
            })
            .map_err(|error| ProjectError::Repository(error.to_string()))
    }

    fn set_active_project_id(&self, project_id: Option<String>) -> Result<(), ProjectError> {
        let value = serde_json::to_string(&project_id)
            .map_err(|error| ProjectError::Repository(error.to_string()))?;
        self.repository
            .get_db()
            .and_then(|db| {
                db.with_transaction(|tx| {
                    tx.execute(
                        "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
                         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                        rusqlite::params![ACTIVE_PROJECT_SETTINGS_KEY, value],
                    )?;
                    Ok(())
                })
            })
            .map_err(|error| ProjectError::Repository(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[test]
    fn replace_and_delete_projects_clear_removed_llm_usage_project_ids() {
        let db = Database::open_in_memory().unwrap();
        let make_project = |id: &str, name: &str| LegacyBackupProjectRecord {
            id: id.to_string(),
            name: name.to_string(),
            description: String::new(),
            icon: String::new(),
            color: String::new(),
            created_at: 0,
            updated_at: 0,
            sort_order: 0,
        };

        db.with_rw_transaction(|tx| {
            insert_projects_in_transaction(
                tx,
                &[make_project("proj-a", "A"), make_project("proj-b", "B")],
            )?;
            tx.execute(
                "INSERT INTO analytics.llm_usage (occurred_at, provider, category, prompt_tokens, completion_tokens, total_tokens, project_id)
                 VALUES
                   ('2026-07-01T00:00:00Z', 'open_ai', 'summary', 10, 5, 15, 'proj-a'),
                   ('2026-07-02T00:00:00Z', 'open_ai', 'summary', 10, 5, 15, 'proj-b')",
                [],
            )?;
            replace_projects_in_transaction(tx, &[make_project("proj-b", "B")])?;
            let after_replace: Vec<Option<String>> = {
                let mut stmt = tx.prepare(
                    "SELECT project_id FROM analytics.llm_usage ORDER BY occurred_at",
                )?;
                let rows = stmt.query_map([], |row| row.get(0))?;
                rows.collect::<Result<Vec<_>, _>>()?
            };
            assert_eq!(after_replace, vec![None, Some("proj-b".to_string())]);

            delete_projects_in_transaction(tx)?;
            let after_delete_all: Vec<Option<String>> = {
                let mut stmt = tx.prepare(
                    "SELECT project_id FROM analytics.llm_usage ORDER BY occurred_at",
                )?;
                let rows = stmt.query_map([], |row| row.get(0))?;
                rows.collect::<Result<Vec<_>, _>>()?
            };
            assert_eq!(after_delete_all, vec![None, None]);
            Ok(())
        })
        .unwrap();
    }
}
