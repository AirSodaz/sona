use serde_json::Value;

use crate::config::service::app_config_stored_state_from_value;
use sona_core::config::{
    compose_portable_backup_config, extract_config_credentials, migrate_app_config,
    split_flat_app_config,
};
use sona_core::ports::time::ClockPort;

use sona_core::backup::{
    BackupApplyPreparedImportRequest, BackupApplyResult, BackupArchivePort, BackupDataset,
    BackupError, BackupExportRequest, BackupImportRequest, BackupInspectRequest, BackupManifest,
    BackupPrepareImportRequest, BackupRestoreDataset, BackupStateRepository, PreparedBackupImport,
    PreparedBackupSession, build_backup_manifest_v5, validate_backup_manifest,
};
use sona_core::sync::{LocalCredentialRecord, SyncCredentialScopes};

pub struct BackupService<'a> {
    archive: &'a dyn BackupArchivePort,
    state: &'a dyn BackupStateRepository,
    clock: &'a dyn ClockPort,
}

impl<'a> BackupService<'a> {
    pub fn new(
        archive: &'a dyn BackupArchivePort,
        state: &'a dyn BackupStateRepository,
        clock: &'a dyn ClockPort,
    ) -> Self {
        Self {
            archive,
            state,
            clock,
        }
    }

    pub fn export_archive(
        &self,
        request: BackupExportRequest,
    ) -> Result<BackupManifest, BackupError> {
        require_non_empty(&request.archive_path, "archive_path")?;
        require_non_empty(&request.app_version, "app_version")?;
        let encryption_password = request
            .encryption_password
            .as_deref()
            .map(str::trim)
            .filter(|password| !password.is_empty());
        if request.include_credentials && encryption_password.is_none() {
            return Err(BackupError::InvalidRequest(
                "An encryption password is required when exporting credentials.".to_string(),
            ));
        }

        let mut dataset = self
            .state
            .snapshot_for_export(request.include_credentials)
            .map_err(|err| {
                log::error!("[BackupService] export_archive failed to snapshot state: {err:?}");
                err
            })?;
        let now_ms = self.now_ms()?;
        if request.include_credentials {
            let scopes = request
                .credential_scopes
                .unwrap_or_else(SyncCredentialScopes::all);
            let extracted = extract_config_credentials(&dataset.config, now_ms.max(0) as u64);
            let mut merged = std::collections::BTreeMap::<String, LocalCredentialRecord>::new();
            for record in extracted.into_iter().chain(dataset.credentials.drain(..)) {
                if scopes.allows_category(record.payload.category) {
                    merged.insert(record.entity_id.clone(), record);
                }
            }
            dataset.credentials = merged.into_values().collect();
        } else {
            dataset.credentials.clear();
        }
        sona_core::config::strip_config_credentials(&mut dataset.config);
        // Backup v6 exports PortableConfig + Library only (never DeviceConfig).
        dataset.config = strip_device_fields_for_portable_backup(&dataset.config)?;
        validate_dataset(&dataset).map_err(|err| {
            log::error!("[BackupService] export_archive dataset validation failed: {err:?}");
            err
        })?;
        let manifest = manifest_for_dataset(
            now_ms,
            request.app_version,
            &dataset,
            encryption_password.is_some(),
        )?;
        self.archive
            .write_archive(
                &request.archive_path,
                &manifest,
                &dataset,
                encryption_password,
            )
            .map_err(|err| {
                log::error!("[BackupService] export_archive failed to write archive: {err:?}");
                err
            })?;
        log::info!(
            "[BackupService] export_archive completed: {}",
            request.archive_path
        );
        Ok(manifest)
    }

    pub fn prepare_import(
        &self,
        request: BackupPrepareImportRequest,
    ) -> Result<PreparedBackupImport, BackupError> {
        require_non_empty(&request.archive_path, "archive_path")?;
        let preview = self
            .archive
            .prepare_import(&request.archive_path, request.password.as_deref())
            .map_err(|err| {
                log::error!(
                    "[BackupService] prepare_import failed for {}: {err:?}",
                    request.archive_path
                );
                err
            })?;
        let import_id = preview.import_id.clone();
        match validate_preview(&preview) {
            Ok(()) => Ok(preview),
            Err(primary) if import_id.trim().is_empty() => Err(primary),
            Err(primary) => self.finish_prepared(&import_id, Err(primary)),
        }
    }

    pub fn apply_prepared_import(
        &self,
        request: BackupApplyPreparedImportRequest,
    ) -> Result<BackupApplyResult, BackupError> {
        require_non_empty(&request.import_id, "import_id")?;
        require_non_empty(&request.default_rule_set_name, "default_rule_set_name")?;
        let import_id = request.import_id.clone();
        let primary_result = self.apply_prepared(&request);
        if let Err(ref err) = primary_result {
            log::error!(
                "[BackupService] apply_prepared_import failed for import_id {}: {err:?}",
                request.import_id
            );
        } else {
            log::info!(
                "[BackupService] apply_prepared_import succeeded for import_id {}",
                request.import_id
            );
        }
        self.finish_prepared(&import_id, primary_result)
    }

    pub fn dispose_prepared_import(&self, import_id: &str) -> Result<(), BackupError> {
        require_non_empty(import_id, "import_id")?;
        self.archive.dispose_prepared(import_id)
    }

    pub fn inspect_archive(
        &self,
        request: BackupInspectRequest,
    ) -> Result<PreparedBackupImport, BackupError> {
        require_non_empty(&request.archive_path, "archive_path")?;
        let preview = self.prepare_import(BackupPrepareImportRequest {
            archive_path: request.archive_path,
            password: request.password,
        })?;
        let import_id = preview.import_id.clone();
        self.finish_prepared(&import_id, Ok(preview))
    }

    pub fn import_archive(
        &self,
        request: BackupImportRequest,
    ) -> Result<BackupApplyResult, BackupError> {
        require_non_empty(&request.archive_path, "archive_path")?;
        require_non_empty(&request.default_rule_set_name, "default_rule_set_name")?;
        if !request.confirm_replace {
            return Err(BackupError::ConfirmationRequired);
        }

        let preview = self.prepare_import(BackupPrepareImportRequest {
            archive_path: request.archive_path,
            password: request.password,
        })?;
        self.apply_prepared_import(BackupApplyPreparedImportRequest {
            import_id: preview.import_id,
            default_rule_set_name: request.default_rule_set_name,
            restore_credentials: request.restore_credentials,
        })
    }

    fn apply_prepared(
        &self,
        request: &BackupApplyPreparedImportRequest,
    ) -> Result<BackupApplyResult, BackupError> {
        let session = self.archive.load_prepared(&request.import_id)?;
        validate_session(&session, &request.import_id)?;

        let PreparedBackupSession {
            import_id,
            manifest,
            dataset,
        } = session;
        let BackupDataset {
            config,
            tags,
            history,
            automation,
            analytics_content,
            credentials,
        } = dataset;
        let now_ms = self.now_ms()?;
        let restored_credentials = if request.restore_credentials {
            let inline = extract_config_credentials(&config, now_ms.max(0) as u64);
            let mut merged = std::collections::BTreeMap::<String, LocalCredentialRecord>::new();
            for record in inline.into_iter().chain(credentials) {
                merged.insert(record.entity_id.clone(), record);
            }
            merged.into_values().collect()
        } else {
            Vec::new()
        };
        let should_restore_credentials =
            request.restore_credentials && !restored_credentials.is_empty();
        let unwrapped = config
            .get("sona-config")
            .filter(|v| v.is_object())
            .or_else(|| config.get("sona_config").filter(|v| v.is_object()))
            .or_else(|| config.get("config").filter(|v| v.is_object()))
            .unwrap_or(&config);
        let needs_legacy_migration = manifest.schema_version
            < sona_core::backup::BACKUP_SCHEMA_VERSION
            || unwrapped
                .get("configVersion")
                .and_then(Value::as_i64)
                .is_some_and(|v| v < sona_core::config::CURRENT_CONFIG_VERSION)
            || unwrapped.get("textReplacements").is_some()
            || unwrapped.get("hotwords").is_some();
        let portable_only = if needs_legacy_migration {
            let migration = migrate_app_config(
                Some(unwrapped.clone()),
                request.default_rule_set_name.clone(),
            );
            // Restoring v4/v5 backups never overwrites target DeviceConfig: extract Portable + Library only.
            strip_device_fields_for_portable_backup(&migration.config)?
        } else {
            strip_device_fields_for_portable_backup(&config)?
        };
        let config_state = app_config_stored_state_from_value(&portable_only, now_ms)
            .map_err(|error| BackupError::Config(error.to_string()))?;
        self.state.replace_all(BackupRestoreDataset {
            import_id,
            manifest,
            config_state,
            tags,
            history,
            automation,
            analytics_content,
            credentials: restored_credentials,
            restore_credentials: should_restore_credentials,
        })
    }

    fn finish_prepared<T>(
        &self,
        import_id: &str,
        primary_result: Result<T, BackupError>,
    ) -> Result<T, BackupError> {
        match (primary_result, self.archive.dispose_prepared(import_id)) {
            (Err(primary), _) => Err(primary),
            (Ok(value), Ok(())) => Ok(value),
            (Ok(_), Err(cleanup)) => Err(cleanup),
        }
    }

    fn now_ms(&self) -> Result<i64, BackupError> {
        let now_ms = self
            .clock
            .now_ms()
            .map_err(|error| BackupError::State(format!("Backup clock: {error}")))?;
        i64::try_from(now_ms).map_err(|error| {
            BackupError::State(format!("Backup clock milliseconds exceed i64: {error}"))
        })
    }
}

fn manifest_for_dataset(
    created_at_ms: i64,
    app_version: String,
    dataset: &BackupDataset,
    encrypted: bool,
) -> Result<BackupManifest, BackupError> {
    build_backup_manifest_v5(
        created_at_ms,
        app_version,
        dataset.tags.len(),
        dataset.history.items.len(),
        dataset.history.transcript_files.len(),
        dataset.history.summary_files.len(),
        dataset.automation.rules.len(),
        dataset.automation.processed_entries.len(),
        dataset.credentials.len(),
        encrypted,
    )
}

fn validate_session(session: &PreparedBackupSession, import_id: &str) -> Result<(), BackupError> {
    if session.import_id.trim().is_empty() {
        return Err(BackupError::InvalidBackup(
            "Prepared backup import ID is required.".to_string(),
        ));
    }
    if session.import_id != import_id {
        return Err(BackupError::InvalidBackup(
            "Prepared backup import ID does not match the requested session.".to_string(),
        ));
    }
    validate_backup_manifest(&session.manifest)?;
    validate_dataset(&session.dataset)?;
    validate_manifest_counts(&session.manifest, &session.dataset)
}

fn validate_preview(preview: &PreparedBackupImport) -> Result<(), BackupError> {
    if preview.import_id.trim().is_empty() {
        return Err(BackupError::InvalidBackup(
            "Prepared backup import ID is required.".to_string(),
        ));
    }
    validate_backup_manifest(&preview.manifest)?;
    ensure_config_object(&preview.config)?;
    ensure_analytics_json(&preview.analytics_content)?;
    ensure_count(preview.manifest.counts.tags, preview.tags.len(), "tag")?;
    if preview.manifest.schema_version >= sona_core::backup::BACKUP_LEGACY_SCHEMA_VERSION_V4 {
        ensure_count(
            preview.manifest.counts.automation_rules,
            preview.automation_rules.len(),
            "automation-rule",
        )?;
    }
    ensure_count(
        preview.manifest.counts.automation_processed_entries,
        preview.automation_processed_entries.len(),
        "processed-entry",
    )?;
    ensure_count(preview.manifest.counts.analytics_files, 1, "analytics")
}

fn validate_dataset(dataset: &BackupDataset) -> Result<(), BackupError> {
    ensure_config_object(&dataset.config)?;
    ensure_analytics_json(&dataset.analytics_content)
}

fn validate_manifest_counts(
    manifest: &BackupManifest,
    dataset: &BackupDataset,
) -> Result<(), BackupError> {
    ensure_count(manifest.counts.tags, dataset.tags.len(), "tag")?;
    ensure_count(
        manifest.counts.history_items,
        dataset.history.items.len(),
        "history",
    )?;
    ensure_count(
        manifest.counts.transcript_files,
        dataset.history.transcript_files.len(),
        "transcript",
    )?;
    ensure_count(
        manifest.counts.summary_files,
        dataset.history.summary_files.len(),
        "summary",
    )?;
    if manifest.schema_version >= sona_core::backup::BACKUP_LEGACY_SCHEMA_VERSION_V4 {
        ensure_count(
            manifest.counts.automation_rules,
            dataset.automation.rules.len(),
            "automation-rule",
        )?;
    }
    ensure_count(
        manifest.counts.automation_processed_entries,
        dataset.automation.processed_entries.len(),
        "processed-entry",
    )?;
    ensure_count(
        manifest.counts.credentials,
        dataset.credentials.len(),
        "credential",
    )?;
    ensure_count(manifest.counts.analytics_files, 1, "analytics")
}

fn ensure_count(expected: u64, actual: usize, label: &str) -> Result<(), BackupError> {
    if expected == actual as u64 {
        return Ok(());
    }
    Err(BackupError::InvalidBackup(format!(
        "Backup {label} count does not match the manifest."
    )))
}

fn ensure_config_object(config: &Value) -> Result<(), BackupError> {
    if config.is_object() {
        return Ok(());
    }
    Err(BackupError::InvalidBackup(
        "Backup config must be an object.".to_string(),
    ))
}

fn ensure_analytics_json(content: &str) -> Result<(), BackupError> {
    let value: Value = serde_json::from_str(content).map_err(|error| {
        BackupError::InvalidBackup(format!("Backup analytics is not valid JSON: {error}"))
    })?;
    if value.is_object() || value.is_array() {
        return Ok(());
    }
    Err(BackupError::InvalidBackup(
        "Backup analytics must be an object or an array.".to_string(),
    ))
}

fn strip_device_fields_for_portable_backup(config: &Value) -> Result<Value, BackupError> {
    let (portable, _) =
        split_flat_app_config(config).map_err(|error| BackupError::Config(error.to_string()))?;
    let mut out = compose_portable_backup_config(&portable);
    let source_payload = config
        .get("sona-config")
        .filter(|v| v.is_object())
        .or_else(|| config.get("sona_config").filter(|v| v.is_object()))
        .or_else(|| config.get("config").filter(|v| v.is_object()))
        .unwrap_or(config);
    if let (Some(target_map), Some(source_map)) = (out.as_object_mut(), source_payload.as_object())
    {
        for library_key in [
            "summaryCustomTemplates",
            "polishCustomPresets",
            "textReplacementSets",
            "hotwordSets",
            "polishKeywordSets",
            "speakerProfiles",
        ] {
            if let Some(value) = source_map.get(library_key) {
                target_map.insert(library_key.to_string(), value.clone());
            }
        }
    }
    Ok(out)
}

fn require_non_empty(value: &str, field: &str) -> Result<(), BackupError> {
    if !value.trim().is_empty() {
        return Ok(());
    }
    Err(BackupError::InvalidRequest(format!(
        "{field} must not be empty."
    )))
}
