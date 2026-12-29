package com.sona.android.adapters.uniffi.sync

import com.sona.android.application.sync.DiscoveredVaultSummary
import com.sona.android.application.sync.PairingBundle
import com.sona.android.application.sync.PairingSecretMode
import com.sona.android.application.sync.S3SyncProvider
import com.sona.android.application.sync.SyncActivityEntry
import com.sona.android.application.sync.SyncActivityOutcome
import com.sona.android.application.sync.SyncActivityTrigger
import com.sona.android.application.sync.SyncConflict
import com.sona.android.application.sync.SyncConflictDetail
import com.sona.android.application.sync.SyncConflictResolution
import com.sona.android.application.sync.SyncContentionException
import com.sona.android.application.sync.SyncContentionKind
import com.sona.android.application.sync.SyncCreateResult
import com.sona.android.application.sync.SyncCredentialScopes
import com.sona.android.application.sync.SyncDevicePlatform
import com.sona.android.application.sync.SyncDeviceRecord
import com.sona.android.application.sync.SyncError
import com.sona.android.application.sync.SyncExecutionEvent
import com.sona.android.application.sync.SyncJoinPreview
import com.sona.android.application.sync.SyncLifecycleState
import com.sona.android.application.sync.SyncOperation
import com.sona.android.application.sync.SyncPairingInfo
import com.sona.android.application.sync.SyncPort
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncProviderConfig
import com.sona.android.application.sync.SyncRunResult
import com.sona.android.application.sync.SyncScopeConfig
import com.sona.android.application.sync.SyncStatus
import com.sona.android.application.sync.SyncUrlValidationError
import com.sona.android.application.sync.WebDavSyncProvider
import com.sona.android.application.sync.validateSyncServerUrl
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import uniffi.sona_uniffi_bind.FfiDiscoveredVaultSummaryV1
import uniffi.sona_uniffi_bind.FfiPairingBundleV1
import uniffi.sona_uniffi_bind.FfiPairingSecretModeV1
import uniffi.sona_uniffi_bind.FfiSecret
import uniffi.sona_uniffi_bind.FfiSyncActivityEntryV1
import uniffi.sona_uniffi_bind.FfiSyncActivityOutcomeV1
import uniffi.sona_uniffi_bind.FfiSyncActivityTriggerV1
import uniffi.sona_uniffi_bind.FfiSyncChangePasswordRequestV1
import uniffi.sona_uniffi_bind.FfiSyncConflictResolutionV1
import uniffi.sona_uniffi_bind.FfiSyncCreatePairingBundleRequestV1
import uniffi.sona_uniffi_bind.FfiSyncCreateRequestV1
import uniffi.sona_uniffi_bind.FfiSyncCredentialScopesV1
import uniffi.sona_uniffi_bind.FfiSyncDevicePlatformV1
import uniffi.sona_uniffi_bind.FfiSyncDeviceRecordV1
import uniffi.sona_uniffi_bind.FfiSyncJoinRequestV1
import uniffi.sona_uniffi_bind.FfiSyncJoinWithPairingTokenRequestV1
import uniffi.sona_uniffi_bind.FfiSyncLifecycleStateV1
import uniffi.sona_uniffi_bind.FfiSyncOperationKindV1
import uniffi.sona_uniffi_bind.FfiSyncPairingInfoV1
import uniffi.sona_uniffi_bind.FfiSyncPresetV1
import uniffi.sona_uniffi_bind.FfiSyncProviderInputV1
import uniffi.sona_uniffi_bind.FfiSyncRunResultV1
import uniffi.sona_uniffi_bind.FfiSyncScopeConfigV1
import uniffi.sona_uniffi_bind.FfiSyncStatusSnapshotV1
import uniffi.sona_uniffi_bind.FfiSyncUnlockRequestV1
import uniffi.sona_uniffi_bind.SonaCoreBindingException
import uniffi.sona_uniffi_bind.syncChangeMasterPasswordV1
import uniffi.sona_uniffi_bind.syncChangePresetV1
import uniffi.sona_uniffi_bind.syncCreatePairingBundleV1
import uniffi.sona_uniffi_bind.syncCreateVaultV1
import uniffi.sona_uniffi_bind.syncDiscoverVaultsV1
import uniffi.sona_uniffi_bind.syncDisconnectV1
import uniffi.sona_uniffi_bind.syncGenerateRecoveryKey
import uniffi.sona_uniffi_bind.syncGetConflictV1
import uniffi.sona_uniffi_bind.syncGetPairingInfoV1
import uniffi.sona_uniffi_bind.syncGetStatusV1
import uniffi.sona_uniffi_bind.syncHasSavedProviderCredential
import uniffi.sona_uniffi_bind.syncJoinVaultV1
import uniffi.sona_uniffi_bind.syncJoinWithPairingTokenV1
import uniffi.sona_uniffi_bind.syncListActivityLogsV1
import uniffi.sona_uniffi_bind.syncListConflictsV1
import uniffi.sona_uniffi_bind.syncListDevicesV1
import uniffi.sona_uniffi_bind.syncLock
import uniffi.sona_uniffi_bind.syncPreviewJoinV1
import uniffi.sona_uniffi_bind.syncRemoveDeviceV1
import uniffi.sona_uniffi_bind.syncRenameCurrentDeviceV1
import uniffi.sona_uniffi_bind.syncResolveConflictV1
import uniffi.sona_uniffi_bind.syncRunNowV1
import uniffi.sona_uniffi_bind.syncRunWithTriggerV1
import uniffi.sona_uniffi_bind.syncSetPausedV1
import uniffi.sona_uniffi_bind.syncTestProviderV1
import uniffi.sona_uniffi_bind.syncUnlockV1
import uniffi.sona_uniffi_bind.syncUnlockWithRecoveryV1
import uniffi.sona_uniffi_bind.syncUpdateProviderConfigV1
import uniffi.sona_uniffi_bind.syncUpdateScopeV1
import uniffi.sona_uniffi_bind.syncUpgradeCurrentVaultV1
import uniffi.sona_uniffi_bind.syncUpgradeLockedVaultV1
import uniffi.sona_uniffi_bind.syncUpgradeRemoteVaultV1

class UniffiSyncAdapter internal constructor(
    private val appDataDir: String,
    private val onSyncDataChanged: suspend () -> Unit = {},
    private val onSyncExecutionEvent: (SyncExecutionEvent) -> Unit = {},
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val runSyncFfi: suspend (String, FfiSyncActivityTriggerV1) -> FfiSyncRunResultV1 = ::syncRunWithTriggerV1,
) : SyncPort {
    constructor(
        appDataDir: String,
        onSyncDataChanged: suspend () -> Unit = {},
        onSyncExecutionEvent: (SyncExecutionEvent) -> Unit = {},
        ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    ) : this(
        appDataDir = appDataDir,
        onSyncDataChanged = onSyncDataChanged,
        onSyncExecutionEvent = onSyncExecutionEvent,
        ioDispatcher = ioDispatcher,
        runSyncFfi = ::syncRunWithTriggerV1,
    )

    init { require(appDataDir.isNotBlank()) { "Sync app data directory must not be blank." } }

    override suspend fun testProvider(provider: SyncProviderConfig): String = withContext(ioDispatcher) {
        syncTestProviderV1(provider.toFfi()).displayName
    }

    override suspend fun status(): SyncStatus = withContext(ioDispatcher) {
        syncGetStatusV1(appDataDir).toApplication()
    }

    override suspend fun discoverVaults(provider: SyncProviderConfig): List<DiscoveredVaultSummary> =
        withContext(ioDispatcher) {
            syncDiscoverVaultsV1(appDataDir, provider.toFfi()).map { it.toApplication() }
        }

    override suspend fun getPairingInfo(): SyncPairingInfo? = withContext(ioDispatcher) {
        syncGetPairingInfoV1(appDataDir)?.toApplication()
    }

    override suspend fun createVault(
        provider: SyncProviderConfig,
        preset: SyncPreset,
        masterPassword: String,
        vaultId: String?,
        createRecoveryKey: Boolean,
    ): SyncCreateResult = createVault(
        provider = provider,
        preset = preset,
        scope = null,
        masterPassword = masterPassword,
        vaultId = vaultId,
        createRecoveryKey = createRecoveryKey,
    )

    override suspend fun createVault(
        provider: SyncProviderConfig,
        preset: SyncPreset,
        scope: SyncScopeConfig?,
        masterPassword: String,
        vaultId: String?,
        createRecoveryKey: Boolean,
    ): SyncCreateResult = withContext(ioDispatcher) {
        val request = FfiSyncCreateRequestV1(
            provider = provider.toFfi(),
            preset = preset.toFfi(),
            scope = scope?.toFfi(),
            masterPassword = FfiSecret(masterPassword),
            createRecoveryKey = createRecoveryKey,
            vaultId = vaultId?.takeIf { it.isNotBlank() },
        )
        try {
            val created = syncCreateVaultV1(appDataDir, request)
            try {
                val recoveryKey = created.recoveryKey?.reveal()
                SyncCreateResult(created.vaultId, created.deviceId, recoveryKey, created.status.toApplication())
            } finally {
                created.destroy()
            }
        } finally {
            request.destroy()
        }
    }

    override suspend fun previewJoin(
        provider: SyncProviderConfig,
        vaultId: String,
        masterPassword: String,
    ): SyncJoinPreview = withContext(ioDispatcher) {
        joinRequest(provider, vaultId, masterPassword, null) { request ->
            syncPreviewJoinV1(appDataDir, request).let {
                SyncJoinPreview(
                    it.localOperationCount.toLongChecked("Local operation count"),
                    it.remoteOperationCount.toLongChecked("Remote operation count"),
                    it.projectedConflictCount.toLongChecked("Projected conflict count"),
                )
            }
        }
    }

    override suspend fun join(
        provider: SyncProviderConfig,
        vaultId: String,
        masterPassword: String,
    ): SyncRunResult = join(provider, vaultId, masterPassword, null)

    override suspend fun join(
        provider: SyncProviderConfig,
        vaultId: String,
        masterPassword: String,
        scope: SyncScopeConfig?,
    ): SyncRunResult {
        return try {
            withContext(ioDispatcher) {
                joinRequest(provider, vaultId, masterPassword, scope) {
                    syncJoinVaultV1(appDataDir, it).toApplication()
                }
            }
        } finally {
            onSyncDataChanged()
        }
    }

    override suspend fun hasSavedProviderCredential(): Boolean = withContext(ioDispatcher) {
        syncHasSavedProviderCredential(appDataDir)
    }

    override suspend fun unlock(providerPassword: String, masterPassword: String): SyncStatus =
        withContext(ioDispatcher) {
            unlockRequest(providerPassword, masterPassword, null) {
                syncUnlockV1(appDataDir, it).toApplication()
            }
        }

    override suspend fun unlockWithRecovery(providerPassword: String, recoveryKey: String): SyncStatus =
        withContext(ioDispatcher) {
            unlockRequest(providerPassword, null, recoveryKey) {
                syncUnlockWithRecoveryV1(appDataDir, it).toApplication()
            }
        }

    override suspend fun lock() = withContext(ioDispatcher) { syncLock(appDataDir) }

    override suspend fun setPaused(paused: Boolean): SyncStatus = withContext(ioDispatcher) {
        syncSetPausedV1(appDataDir, paused).toApplication()
    }

    override suspend fun disconnect(): SyncStatus = withContext(ioDispatcher) {
        syncDisconnectV1(appDataDir).toApplication()
    }

    override suspend fun runNow(): SyncRunResult = runWithTrigger(SyncActivityTrigger.MANUAL)

    override suspend fun runWithTrigger(trigger: SyncActivityTrigger): SyncRunResult {
        var notified = false
        var completedResult: SyncRunResult? = null
        var succeeded = false
        onSyncExecutionEvent(SyncExecutionEvent.Started(trigger))
        return try {
            val runResult = withContext(ioDispatcher) {
                runSyncFfi(appDataDir, trigger.toFfi()).toApplication()
            }
            completedResult = runResult
            succeeded = true
            if (runResult.appliedOperationCount > 0 || runResult.conflictCount > 0) {
                notified = true
                onSyncDataChanged()
            }
            runResult
        } catch (error: Throwable) {
            val contention = mapSyncContention(error)
            if (contention != null) {
                throw contention
            }
            if (error !is CancellationException && !notified) {
                onSyncDataChanged()
            }
            throw error
        } finally {
            onSyncExecutionEvent(
                SyncExecutionEvent.Finished(
                    trigger = trigger,
                    result = completedResult,
                    succeeded = succeeded,
                ),
            )
        }
    }

    override suspend fun updateProviderConfig(provider: SyncProviderConfig): SyncPairingInfo =
        withContext(ioDispatcher) {
            syncUpdateProviderConfigV1(appDataDir, provider.toFfi()).toApplication()
        }

    override suspend fun changePreset(preset: SyncPreset, confirmShrink: Boolean): SyncStatus {
        val status = withContext(ioDispatcher) {
            syncChangePresetV1(appDataDir, preset.toFfi(), confirmShrink).toApplication()
        }
        onSyncDataChanged()
        return status
    }

    override suspend fun changeMasterPassword(currentPassword: String, nextPassword: String) {
        withContext(ioDispatcher) {
            val request = FfiSyncChangePasswordRequestV1(FfiSecret(currentPassword), FfiSecret(nextPassword))
            try {
                syncChangeMasterPasswordV1(appDataDir, request)
            } finally {
                request.destroy()
            }
        }
    }

    override suspend fun generateRecoveryKey(): String = withContext(ioDispatcher) {
        syncGenerateRecoveryKey(appDataDir)
    }

    override suspend fun listConflicts(): List<SyncConflict> = withContext(ioDispatcher) {
        syncListConflictsV1(appDataDir).map { it.toApplication() }
    }

    override suspend fun conflictDetail(conflictId: String): SyncConflictDetail? {
        require(conflictId.isNotBlank()) { "Conflict ID must not be blank." }
        return withContext(ioDispatcher) {
            syncGetConflictV1(appDataDir, conflictId)?.let { detail ->
                SyncConflictDetail(
                    summary = detail.summary.toApplication(),
                    current = detail.current.toApplication(),
                    conflicting = detail.conflicting.toApplication(),
                    currentDeviceName = detail.currentDeviceName,
                    conflictingDeviceName = detail.conflictingDeviceName,
                )
            }
        }
    }

    override suspend fun listDevices(): List<SyncDeviceRecord> = withContext(ioDispatcher) {
        syncListDevicesV1(appDataDir).map { it.toApplication() }
    }

    override suspend fun renameCurrentDevice(displayName: String): SyncDeviceRecord =
        withContext(ioDispatcher) {
            syncRenameCurrentDeviceV1(appDataDir, displayName).toApplication()
        }

    override suspend fun removeDevice(deviceId: String) = withContext(ioDispatcher) {
        syncRemoveDeviceV1(appDataDir, deviceId)
    }

    override suspend fun listActivityLogs(limit: Int): List<SyncActivityEntry> =
        withContext(ioDispatcher) {
            syncListActivityLogsV1(appDataDir, limit.coerceAtLeast(1).toUInt()).map { it.toApplication() }
        }

    override suspend fun updateScope(scope: SyncScopeConfig): SyncStatus {
        val status = withContext(ioDispatcher) {
            syncUpdateScopeV1(appDataDir, scope.toFfi()).toApplication()
        }
        onSyncDataChanged()
        return status
    }

    override suspend fun upgradeRemoteVault(
        provider: SyncProviderConfig,
        vaultId: String,
        masterPassword: String,
        scope: SyncScopeConfig?,
    ): SyncPreset = withContext(ioDispatcher) {
        joinRequest(provider, vaultId, masterPassword, scope) { request ->
            SyncPreset.valueOf(syncUpgradeRemoteVaultV1(appDataDir, request).name)
        }
    }

    override suspend fun upgradeCurrentVault(
        masterPassword: String,
    ): SyncStatus = withContext(ioDispatcher) {
        val secret = FfiSecret(masterPassword)
        try {
            syncUpgradeCurrentVaultV1(appDataDir, secret).toApplication()
        } finally {
            secret.destroy()
        }
    }

    override suspend fun upgradeCurrentVault(
        providerPassword: String,
        masterPasswordOrRecoveryKey: String,
    ): SyncStatus = withContext(ioDispatcher) {
        unlockRequest(providerPassword, masterPasswordOrRecoveryKey, null) { request ->
            syncUpgradeLockedVaultV1(appDataDir, request).toApplication()
        }
    }

    override suspend fun createPairingBundle(
        mode: PairingSecretMode,
        includeProviderSecret: Boolean,
        masterPassword: String?,
    ): PairingBundle = withContext(ioDispatcher) {
        val request = FfiSyncCreatePairingBundleRequestV1(
            mode = when (mode) {
                PairingSecretMode.PIN -> FfiPairingSecretModeV1.PIN
                PairingSecretMode.MASTER_PASSWORD -> FfiPairingSecretModeV1.MASTER_PASSWORD
            },
            includeProviderSecret = includeProviderSecret,
            masterPassword = masterPassword?.takeIf { it.isNotBlank() }?.let(::FfiSecret),
        )
        var bundle: FfiPairingBundleV1? = null
        try {
            bundle = syncCreatePairingBundleV1(appDataDir, request)
            bundle.toApplication()
        } finally {
            bundle?.destroy()
            request.destroy()
        }
    }

    override suspend fun joinWithPairingToken(
        token: String,
        secret: String,
        providerPassword: String?,
        scope: SyncScopeConfig?,
    ): SyncRunResult {
        return try {
            withContext(ioDispatcher) {
                val request = FfiSyncJoinWithPairingTokenRequestV1(
                    token = FfiSecret(token),
                    secret = FfiSecret(secret),
                    providerPassword = providerPassword?.takeIf { it.isNotBlank() }?.let(::FfiSecret),
                    scope = scope?.toFfi(),
                )
                try {
                    syncJoinWithPairingTokenV1(appDataDir, request).toApplication()
                } finally {
                    request.destroy()
                }
            }
        } finally {
            onSyncDataChanged()
        }
    }

    override suspend fun resolveConflict(conflictId: String, resolution: SyncConflictResolution) {
        withContext(ioDispatcher) {
            syncResolveConflictV1(
                appDataDir,
                conflictId,
                when (resolution) {
                    SyncConflictResolution.KEEP_CURRENT -> FfiSyncConflictResolutionV1.KEEP_CURRENT
                    SyncConflictResolution.USE_CONFLICTING -> FfiSyncConflictResolutionV1.USE_CONFLICTING
                    SyncConflictResolution.KEEP_BOTH -> FfiSyncConflictResolutionV1.KEEP_BOTH
                },
            )
        }
        onSyncDataChanged()
    }

    private suspend fun <T> joinRequest(
        provider: SyncProviderConfig,
        vaultId: String,
        masterPassword: String,
        scope: SyncScopeConfig?,
        block: suspend (FfiSyncJoinRequestV1) -> T,
    ): T {
        val request = FfiSyncJoinRequestV1(
            provider = provider.toFfi(),
            vaultId = vaultId,
            masterPassword = FfiSecret(masterPassword),
            scope = scope?.toFfi(),
        )
        return try { block(request) } finally { request.destroy() }
    }

    private suspend fun <T> unlockRequest(
        providerPassword: String,
        masterPassword: String?,
        recoveryKey: String?,
        block: suspend (FfiSyncUnlockRequestV1) -> T,
    ): T {
        val request = FfiSyncUnlockRequestV1(
            FfiSecret(providerPassword),
            masterPassword?.let(::FfiSecret),
            recoveryKey?.let(::FfiSecret),
        )
        return try { block(request) } finally { request.destroy() }
    }
}

internal fun SyncProviderConfig.toFfi(): FfiSyncProviderInputV1 = when (this) {
    is WebDavSyncProvider -> toFfi()
    is S3SyncProvider -> toFfi()
}

internal fun WebDavSyncProvider.toFfi(): FfiSyncProviderInputV1 {
    val trimmed = serverUrl.trim()
    requireValidSyncUrl(trimmed, "WebDAV server URL")
    val configuration = buildJsonObject {
        put("serverUrl", trimmed)
        put("remoteRoot", remoteRoot.trim())
        put("username", username.trim())
        put("password", password)
    }
    return FfiSyncProviderInputV1("webdav", configuration.toString())
}

internal fun S3SyncProvider.toFfi(): FfiSyncProviderInputV1 {
    val trimmedEndpoint = endpoint.trim()
    requireValidSyncUrl(trimmedEndpoint, "S3 endpoint URL")
    require(bucket.isNotBlank()) { "S3 bucket name is required." }
    require(region.isNotBlank()) { "S3 region is required." }
    require(accessKeyId.isNotBlank()) { "S3 Access Key ID is required." }
    require(secretAccessKey.isNotBlank()) { "S3 Secret Access Key is required." }
    val configuration = buildJsonObject {
        put("endpoint", trimmedEndpoint)
        put("region", region.trim())
        put("bucket", bucket.trim())
        put("remoteRoot", remoteRoot.trim())
        put("accessKeyId", accessKeyId.trim())
        put("secretAccessKey", secretAccessKey)
        put("forcePathStyle", forcePathStyle)
    }
    return FfiSyncProviderInputV1("s3", configuration.toString())
}

private fun requireValidSyncUrl(url: String, label: String) {
    val result = validateSyncServerUrl(url)
    require(result.valid) {
        when (result.error) {
            SyncUrlValidationError.HTTP_NOT_LOCAL -> "$label must use https:// unless it points to a local or LAN address."
            SyncUrlValidationError.UNSUPPORTED_SCHEME,
            SyncUrlValidationError.INVALID_URL,
            null,
            -> "$label must start with https://, or http:// for local and LAN addresses."
        }
    }
}

private fun SyncPreset.toFfi() = when (this) {
    SyncPreset.CONTENT -> FfiSyncPresetV1.CONTENT
    SyncPreset.STANDARD -> FfiSyncPresetV1.STANDARD
    SyncPreset.FULL -> FfiSyncPresetV1.FULL
}

internal fun SyncScopeConfig.toFfi() = FfiSyncScopeConfigV1(
    projectsAndHistory = projectsAndHistory,
    vocabularies = vocabularies,
    templatesAndPrompts = templatesAndPrompts,
    speakerProfiles = speakerProfiles,
    generalSettings = generalSettings,
    aiAndAsrConfigs = aiAndAsrConfigs,
    syncActiveEngineSelections = syncActiveEngineSelections,
    automationRules = automationRules,
    mediaServers = mediaServers,
    credentials = FfiSyncCredentialScopesV1(
        llmProviders = credentials.llmProviders,
        asrProviders = credentials.asrProviders,
        mediaServers = credentials.mediaServers,
        httpApiServer = credentials.httpApiServer,
    ),
)

internal fun FfiSyncScopeConfigV1.toApplication() = SyncScopeConfig(
    projectsAndHistory = projectsAndHistory,
    vocabularies = vocabularies,
    templatesAndPrompts = templatesAndPrompts,
    speakerProfiles = speakerProfiles,
    generalSettings = generalSettings,
    aiAndAsrConfigs = aiAndAsrConfigs,
    syncActiveEngineSelections = syncActiveEngineSelections,
    automationRules = automationRules,
    mediaServers = mediaServers,
    credentials = SyncCredentialScopes(
        llmProviders = credentials.llmProviders,
        asrProviders = credentials.asrProviders,
        mediaServers = credentials.mediaServers,
        httpApiServer = credentials.httpApiServer,
    ),
)

internal fun FfiPairingBundleV1.toApplication() = PairingBundle(
    token = token(),
    pin = pin(),
    includesProviderSecret = includesProviderSecret(),
    includesVaultKey = includesVaultKey(),
    vaultId = vaultId(),
    providerId = providerId(),
)

internal fun FfiSyncStatusSnapshotV1.toApplication() = SyncStatus(
    state = when (state) {
        FfiSyncLifecycleStateV1.DISABLED -> SyncLifecycleState.DISABLED
        FfiSyncLifecycleStateV1.LOCKED -> SyncLifecycleState.LOCKED
        FfiSyncLifecycleStateV1.IDLE -> SyncLifecycleState.IDLE
        FfiSyncLifecycleStateV1.SYNCING -> SyncLifecycleState.SYNCING
        FfiSyncLifecycleStateV1.PAUSED -> SyncLifecycleState.PAUSED
        FfiSyncLifecycleStateV1.ERROR -> SyncLifecycleState.ERROR
    },
    providerId = providerId,
    vaultId = vaultId,
    preset = preset?.let { SyncPreset.valueOf(it.name) },
    lastSuccessAtEpochMillis = lastSuccessAtMs?.toLongChecked("Last success timestamp"),
    pendingOperationCount = pendingOperationCount.toLongChecked("Pending operation count"),
    conflictCount = conflictCount.toLongChecked("Conflict count"),
    nextRetryAtEpochMillis = nextRetryAtMs?.toLongChecked("Next retry timestamp"),
    lastError = lastError?.let { SyncError(it.code, it.message, it.retryable) },
    scope = scope?.toApplication(),
    protocolVersion = protocolVersion?.toLongChecked("Vault protocol version"),
    upgradeAvailable = upgradeAvailable,
    recommendedPollIntervalMs = recommendedPollIntervalMs?.toLongChecked("Recommended poll interval"),
)

internal fun FfiSyncRunResultV1.toApplication() = SyncRunResult(
    pulledSegmentCount.toLongChecked("Pulled segment count"),
    pushedSegmentCount.toLongChecked("Pushed segment count"),
    appliedOperationCount.toLongChecked("Applied operation count"),
    publishedOperationCount.toLongChecked("Published operation count"),
    conflictCount.toLongChecked("Conflict count"),
)

internal fun FfiDiscoveredVaultSummaryV1.toApplication() = DiscoveredVaultSummary(
    vaultId = vaultId,
    preset = SyncPreset.valueOf(preset.name),
    protocolVersion = protocolVersion.toLongChecked("Vault protocol version"),
    needsUpgrade = needsUpgrade,
)

internal fun FfiSyncPairingInfoV1.toApplication() = SyncPairingInfo(
    providerId = providerId,
    vaultId = vaultId,
    serverUrl = serverUrl,
    remoteRoot = remoteRoot,
    username = username,
    endpoint = endpoint,
    region = region,
    bucket = bucket,
    accessKeyId = accessKeyId,
    forcePathStyle = forcePathStyle,
)

private fun uniffi.sona_uniffi_bind.FfiSyncConflictSummaryV1.toApplication() = SyncConflict(
    id = conflictId,
    kind = kind.name,
    entityKind = entity.kind.name,
    entityId = entity.id,
    field = field,
    createdAtEpochMillis = createdAtMs.toLongChecked("Conflict timestamp"),
    entityTitle = entityTitle,
)

private fun uniffi.sona_uniffi_bind.FfiSyncOperationV1.toApplication() = SyncOperation(
    id = operationId,
    sourceDeviceId = sourceDeviceId,
    sourceSequence = sourceSequence.toLongChecked("Operation source sequence"),
    entityKind = entity.kind.name,
    entityId = entity.id,
    kind = kind.toApplicationLabel(),
    field = (kind as? FfiSyncOperationKindV1.SetField)?.field,
    valueJson = (kind as? FfiSyncOperationKindV1.SetField)?.valueJson,
    versionTimestampEpochMillis = version.clock.physicalMs.toLongChecked("Version timestamp"),
)

private fun FfiSyncOperationKindV1.toApplicationLabel() = when (this) {
    is FfiSyncOperationKindV1.SetField -> "SET_FIELD:$field"
    FfiSyncOperationKindV1.DeleteEntity -> "DELETE_ENTITY"
}

private fun SyncActivityTrigger.toFfi() = when (this) {
    SyncActivityTrigger.MANUAL -> FfiSyncActivityTriggerV1.MANUAL
    SyncActivityTrigger.AUTO -> FfiSyncActivityTriggerV1.AUTO
    SyncActivityTrigger.LOCAL_CHANGE -> FfiSyncActivityTriggerV1.LOCAL_CHANGE
    SyncActivityTrigger.FOREGROUND -> FfiSyncActivityTriggerV1.FOREGROUND
    SyncActivityTrigger.INITIAL_JOIN -> FfiSyncActivityTriggerV1.INITIAL_JOIN
}

private fun FfiSyncActivityTriggerV1.toApplication() = when (this) {
    FfiSyncActivityTriggerV1.MANUAL -> SyncActivityTrigger.MANUAL
    FfiSyncActivityTriggerV1.AUTO -> SyncActivityTrigger.AUTO
    FfiSyncActivityTriggerV1.LOCAL_CHANGE -> SyncActivityTrigger.LOCAL_CHANGE
    FfiSyncActivityTriggerV1.FOREGROUND -> SyncActivityTrigger.FOREGROUND
    FfiSyncActivityTriggerV1.INITIAL_JOIN -> SyncActivityTrigger.INITIAL_JOIN
}

private fun FfiSyncActivityOutcomeV1.toApplication() = when (this) {
    FfiSyncActivityOutcomeV1.SUCCESS -> SyncActivityOutcome.SUCCESS
    FfiSyncActivityOutcomeV1.PARTIAL -> SyncActivityOutcome.PARTIAL
    FfiSyncActivityOutcomeV1.ERROR -> SyncActivityOutcome.ERROR
}

private fun FfiSyncDevicePlatformV1.toApplication() = when (this) {
    FfiSyncDevicePlatformV1.DESKTOP_WINDOWS -> SyncDevicePlatform.DESKTOP_WINDOWS
    FfiSyncDevicePlatformV1.DESKTOP_MACOS -> SyncDevicePlatform.DESKTOP_MACOS
    FfiSyncDevicePlatformV1.DESKTOP_LINUX -> SyncDevicePlatform.DESKTOP_LINUX
    FfiSyncDevicePlatformV1.ANDROID -> SyncDevicePlatform.ANDROID
    FfiSyncDevicePlatformV1.CLI -> SyncDevicePlatform.CLI
    FfiSyncDevicePlatformV1.UNKNOWN -> SyncDevicePlatform.UNKNOWN
}

internal fun FfiSyncDeviceRecordV1.toApplication() = SyncDeviceRecord(
    deviceId = deviceId,
    displayName = displayName,
    platform = platform.toApplication(),
    lastSyncedAtEpochMillis = lastSyncedAtMs?.toLongChecked("Last synced timestamp"),
    appVersion = appVersion,
    isCurrentDevice = isCurrentDevice,
    revokedAtEpochMillis = revokedAtMs?.toLongChecked("Revoked timestamp"),
)

internal fun FfiSyncActivityEntryV1.toApplication() = SyncActivityEntry(
    id = id,
    timestampEpochMillis = timestampMs.toLongChecked("Activity timestamp"),
    trigger = trigger.toApplication(),
    outcome = outcome.toApplication(),
    pulledCount = pulledCount.toLongChecked("Pulled count"),
    pushedCount = pushedCount.toLongChecked("Pushed count"),
    appliedCount = appliedCount.toLongChecked("Applied count"),
    publishedCount = publishedCount.toLongChecked("Published count"),
    conflictCount = conflictCount.toLongChecked("Conflict count"),
    durationMillis = durationMs.toLongChecked("Duration ms"),
    errorCode = errorCode,
    errorMessage = errorMessage,
)

private const val SYNC_RUN_IN_PROGRESS_CODE = "sync_run_in_progress"
private const val SYNC_LIFECYCLE_IN_PROGRESS_CODE = "sync_lifecycle_in_progress"

internal fun mapSyncContention(error: Throwable): SyncContentionException? {
    if (error !is SonaCoreBindingException.Sync) return null
    return when (error.code) {
        SYNC_RUN_IN_PROGRESS_CODE -> SyncContentionException(
            kind = SyncContentionKind.RUN_IN_PROGRESS,
            message = error.reason,
            cause = error,
        )
        SYNC_LIFECYCLE_IN_PROGRESS_CODE -> SyncContentionException(
            kind = SyncContentionKind.LIFECYCLE_IN_PROGRESS,
            message = error.reason,
            cause = error,
        )
        else -> null
    }
}

private fun ULong.toLongChecked(label: String): Long {
    require(this <= Long.MAX_VALUE.toULong()) { "$label exceeds the Android Long range." }
    return toLong()
}
