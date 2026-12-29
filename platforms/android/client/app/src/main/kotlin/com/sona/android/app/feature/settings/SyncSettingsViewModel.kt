package com.sona.android.app.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.application.data.FileTransferPort
import com.sona.android.application.sync.DiscoveredVaultSummary
import com.sona.android.application.sync.PairingBundle
import com.sona.android.application.sync.PairingSecretMode
import com.sona.android.application.sync.SyncActivityEntry
import com.sona.android.application.sync.SyncConflict
import com.sona.android.application.sync.SyncConflictDetail
import com.sona.android.application.sync.SyncConflictResolution
import com.sona.android.application.sync.SyncDeviceRecord
import com.sona.android.application.sync.SyncExecutionEvent
import com.sona.android.application.sync.SyncJoinPreview
import com.sona.android.application.sync.SyncLifecycleState
import com.sona.android.application.sync.SyncPairingInfo
import com.sona.android.application.sync.SyncPairingPayload
import com.sona.android.application.sync.SyncPolicy
import com.sona.android.application.sync.SyncPolicyPort
import com.sona.android.application.sync.SyncPort
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncProviderConfig
import com.sona.android.application.sync.SyncRunResult
import com.sona.android.application.sync.SyncSchedulerPort
import com.sona.android.application.sync.SyncScopeConfig
import com.sona.android.application.sync.SyncStatus
import com.sona.android.application.sync.decodeSyncPairingToken
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.launchIn
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

enum class SyncUiError {
    INVALID_PAIRING_TOKEN,
    OPERATION_FAILED,
}

data class SyncSettingsUiState(
    val status: SyncStatus = DISABLED_SYNC_STATUS,
    val conflicts: List<SyncConflict> = emptyList(),
    val joinPreview: SyncJoinPreview? = null,
    val recoveryKey: String? = null,
    val requireRecoveryBackupConfirm: Boolean = false,
    val conflictDetail: SyncConflictDetail? = null,
    val pairingInfo: SyncPairingInfo? = null,
    val discoveredVaults: List<DiscoveredVaultSummary>? = null,
    val pairingSuccessNotice: String? = null,
    val pairingImportedVaultId: String? = null,
    val testSuccessProviderName: String? = null,
    val testFailed: Boolean = false,
    val passwordChangedSuccess: Boolean = false,
    val providerUpdatedNotice: Boolean = false,
    val hasSavedProviderCredential: Boolean = false,
    val upgradeRequiredVaultId: String? = null,
    val vaultUpgradedNotice: Boolean = false,
    val pairingBundle: PairingBundle? = null,
    val syncPolicy: SyncPolicy = SyncPolicy(),
    val devices: List<SyncDeviceRecord> = emptyList(),
    val activityLogs: List<SyncActivityEntry> = emptyList(),
    val lastRunResult: SyncRunResult? = null,
    val busy: Boolean = false,
    val busyAction: String? = null,
    val error: String? = null,
    val errorCategory: SyncUiError? = null,
)

class SyncSettingsViewModel(
    private val sync: SyncPort,
    private val scheduler: SyncSchedulerPort,
    private val files: FileTransferPort,
    private val policyPort: SyncPolicyPort? = null,
) : ViewModel() {
    private val mutableState = MutableStateFlow(SyncSettingsUiState())
    private val pendingSilentRefresh = AtomicBoolean(false)
    private val refreshGeneration = AtomicLong(0L)
    private val silentRefreshJob = AtomicReference<Job?>(null)
    val state: StateFlow<SyncSettingsUiState> = mutableState.asStateFlow()

    init {
        policyPort?.policy
            ?.onEach { policy -> mutableState.update { it.copy(syncPolicy = policy) } }
            ?.launchIn(viewModelScope)
    }

    fun refresh() = launchAction("refresh") {
        val loadedPolicy = policyPort?.let { runCatching { it.load() }.getOrNull() }
        if (loadedPolicy != null) {
            mutableState.update { it.copy(syncPolicy = loadedPolicy) }
        }
        refreshState()
        val currentState = mutableState.value.status.state
        if (currentState !in setOf(SyncLifecycleState.DISABLED, SyncLifecycleState.PAUSED)) {
            scheduler.schedulePeriodic(mutableState.value.syncPolicy)
        }
    }

    fun clearTestStatus() = mutableState.update {
        if (it.testSuccessProviderName == null && !it.testFailed) {
            it
        } else {
            it.copy(testSuccessProviderName = null, testFailed = false)
        }
    }

    fun clearPasswordChangedSuccess() = mutableState.update {
        if (!it.passwordChangedSuccess) it else it.copy(passwordChangedSuccess = false)
    }

    fun testProvider(provider: SyncProviderConfig) {
        if (mutableState.value.busy) return
        mutableState.update {
            it.copy(
                busy = true,
                busyAction = "test_provider",
                testSuccessProviderName = null,
                testFailed = false,
                error = null,
                errorCategory = null,
            )
        }
        viewModelScope.launch {
            try {
                val displayName = sync.testProvider(provider)
                mutableState.update { it.copy(testSuccessProviderName = displayName, testFailed = false) }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableState.update { it.copy(testSuccessProviderName = null, testFailed = true) }
            } finally {
                mutableState.update { it.copy(busy = false, busyAction = null) }
                drainPendingSilentRefresh()
            }
        }
    }

    fun create(
        provider: SyncProviderConfig,
        preset: SyncPreset,
        password: String,
        vaultId: String? = null,
        createRecoveryKey: Boolean = true,
        scope: SyncScopeConfig? = null,
    ) = launchAction("create") {
        val result = if (scope != null) {
            sync.createVault(provider, preset, scope, password, vaultId, createRecoveryKey)
        } else {
            sync.createVault(provider, preset, password, vaultId, createRecoveryKey)
        }
        scheduler.schedulePeriodic(mutableState.value.syncPolicy)
        val pairing = sync.getPairingInfo()
        val savedCred = runCatching { sync.hasSavedProviderCredential() }.getOrDefault(true)
        mutableState.update {
            it.copy(
                status = result.status,
                recoveryKey = result.recoveryKey,
                requireRecoveryBackupConfirm = result.recoveryKey != null,
                pairingInfo = pairing,
                hasSavedProviderCredential = savedCred,
                upgradeRequiredVaultId = null,
                discoveredVaults = null,
                joinPreview = null,
                pairingSuccessNotice = null,
                pairingImportedVaultId = null,
                testSuccessProviderName = null,
                testFailed = false,
            )
        }
        refreshDevicesAndLogs(result.status.state, includeDevices = false)
    }

    fun acknowledgeRecoveryBackup() = mutableState.update {
        it.copy(requireRecoveryBackupConfirm = false)
    }

    fun discoverVaults(
        provider: SyncProviderConfig,
        onResult: ((List<DiscoveredVaultSummary>) -> Unit)? = null,
    ) {
        var discovered = emptyList<DiscoveredVaultSummary>()
        launchAction(
            action = "discover",
            onCompleted = { onResult?.invoke(discovered) },
        ) {
            discovered = sync.discoverVaults(provider)
            mutableState.update { it.copy(discoveredVaults = discovered) }
        }
    }

    fun clearDiscoveredVaults() = mutableState.update { it.copy(discoveredVaults = null) }

    fun applyPairingToken(token: String): SyncPairingPayload? {
        val payload = decodeSyncPairingToken(token)
        if (payload == null) {
            mutableState.update {
                it.copy(
                    error = "Invalid pairing token format.",
                    errorCategory = SyncUiError.INVALID_PAIRING_TOKEN,
                )
            }
            return null
        }
        mutableState.update {
            it.copy(
                error = null,
                errorCategory = null,
                testSuccessProviderName = null,
                testFailed = false,
                pairingSuccessNotice = "Imported connection parameters (Vault: ${payload.vaultId})",
                pairingImportedVaultId = payload.vaultId,
            )
        }
        return payload
    }

    fun clearPairingNotice() = mutableState.update {
        it.copy(pairingSuccessNotice = null, pairingImportedVaultId = null)
    }

    fun clearJoinPreview() = mutableState.update { it.copy(joinPreview = null) }

    fun previewJoin(provider: SyncProviderConfig, vaultId: String, password: String) =
        launchAction("preview_join", upgradeVaultIdHint = vaultId) {
            mutableState.update { it.copy(joinPreview = sync.previewJoin(provider, vaultId, password)) }
        }

    fun join(
        provider: SyncProviderConfig,
        vaultId: String,
        password: String,
        scope: SyncScopeConfig? = null,
    ) = launchAction("join", upgradeVaultIdHint = vaultId) {
        val runResult = try {
            if (scope != null) {
                sync.join(provider, vaultId, password, scope)
            } else {
                sync.join(provider, vaultId, password)
            }
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            runCatching { refreshState() }
            throw error
        }
        scheduler.schedulePeriodic(mutableState.value.syncPolicy)
        mutableState.update {
            it.copy(
                lastRunResult = runResult,
                upgradeRequiredVaultId = null,
                discoveredVaults = null,
                joinPreview = null,
                pairingSuccessNotice = null,
                pairingImportedVaultId = null,
                testSuccessProviderName = null,
                testFailed = false,
            )
        }
        refreshState()
    }

    fun joinWithPairingToken(
        token: String,
        secret: String,
        providerPassword: String? = null,
        scope: SyncScopeConfig? = null,
    ) = launchAction("join_pairing") {
        val runResult = try {
            sync.joinWithPairingToken(token, secret, providerPassword, scope)
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            runCatching { refreshState() }
            throw error
        }
        scheduler.schedulePeriodic(mutableState.value.syncPolicy)
        mutableState.update {
            it.copy(
                lastRunResult = runResult,
                upgradeRequiredVaultId = null,
                discoveredVaults = null,
                joinPreview = null,
                pairingSuccessNotice = null,
                pairingImportedVaultId = null,
                testSuccessProviderName = null,
                testFailed = false,
            )
        }
        refreshState()
    }

    fun generatePairingBundle(
        mode: PairingSecretMode,
        includeProviderSecret: Boolean,
        masterPassword: String? = null,
    ) = launchAction("create_pairing_bundle") {
        val bundle = sync.createPairingBundle(mode, includeProviderSecret, masterPassword)
        mutableState.update { it.copy(pairingBundle = bundle) }
    }

    fun consumePairingBundle() = mutableState.update { it.copy(pairingBundle = null) }

    fun upgradeRemoteVault(
        provider: SyncProviderConfig,
        vaultId: String,
        password: String,
        scope: SyncScopeConfig? = null,
    ) = launchAction("upgrade_vault") {
        sync.upgradeRemoteVault(provider, vaultId, password, scope)
        if (scope != null) {
            sync.join(provider, vaultId, password, scope)
        } else {
            sync.join(provider, vaultId, password)
        }
        scheduler.schedulePeriodic(mutableState.value.syncPolicy)
        mutableState.update {
            it.copy(
                upgradeRequiredVaultId = null,
                vaultUpgradedNotice = true,
                discoveredVaults = null,
                joinPreview = null,
            )
        }
        refreshState()
    }

    fun clearUpgradePrompt() = mutableState.update {
        it.copy(upgradeRequiredVaultId = null, vaultUpgradedNotice = false)
    }

    fun upgradeCurrentVault(password: String) = launchAction("upgrade_current_vault") {
        val next = sync.upgradeCurrentVault(password)
        val policy = mutableState.value.syncPolicy
        scheduler.schedulePeriodic(policy)
        scheduler.scheduleImmediate(policy)
        mutableState.update {
            it.copy(
                status = next,
                vaultUpgradedNotice = true,
            )
        }
        refreshState()
    }

    fun upgradeLockedVault(providerPassword: String, passwordOrRecoveryKey: String) =
        launchAction("upgrade_current_vault") {
            val next = sync.upgradeCurrentVault(providerPassword, passwordOrRecoveryKey)
            val policy = mutableState.value.syncPolicy
            scheduler.schedulePeriodic(policy)
            scheduler.scheduleImmediate(policy)
            mutableState.update {
                it.copy(
                    status = next,
                    vaultUpgradedNotice = true,
                )
            }
            refreshState()
        }

    fun unlock(providerPassword: String, masterPassword: String) = launchAction("unlock") {
        completeUnlock { sync.unlock(providerPassword, masterPassword) }
    }

    fun unlockWithRecovery(providerPassword: String, recoveryKey: String) = launchAction("unlockWithRecovery") {
        completeUnlock { sync.unlockWithRecovery(providerPassword, recoveryKey) }
    }

    private suspend fun completeUnlock(runUnlock: suspend () -> SyncStatus) {
        val status = try {
            runUnlock()
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            runCatching { refreshState() }
            throw error
        }
        val pairing = sync.getPairingInfo()
        val savedCred = runCatching { sync.hasSavedProviderCredential() }.getOrDefault(false)
        mutableState.update {
            it.copy(
                status = status,
                pairingInfo = pairing,
                hasSavedProviderCredential = savedCred,
            )
        }
        scheduler.schedulePeriodic(mutableState.value.syncPolicy)
        scheduler.scheduleImmediate(mutableState.value.syncPolicy)
    }

    private fun cancelSilentRefresh() {
        refreshGeneration.incrementAndGet()
        silentRefreshJob.getAndSet(null)?.cancel()
    }

    fun refreshStatusSilently() {
        if (mutableState.value.busy) {
            pendingSilentRefresh.set(true)
            return
        }
        pendingSilentRefresh.set(false)
        cancelSilentRefresh()
        val generation = refreshGeneration.get()
        val job = viewModelScope.launch {
            runCatching { refreshState(expectedGeneration = generation) }
        }
        if (refreshGeneration.get() == generation) {
            silentRefreshJob.set(job)
        } else {
            job.cancel()
        }
    }

    private fun drainPendingSilentRefresh() {
        if (pendingSilentRefresh.compareAndSet(true, false)) {
            refreshStatusSilently()
        }
    }

    fun onSyncQueueTerminated() {
        val hasActiveSilentRefresh = silentRefreshJob.get()?.isActive == true
        val hasPendingSilentRefresh = pendingSilentRefresh.get()
        if (!hasActiveSilentRefresh &&
            !hasPendingSilentRefresh &&
            mutableState.value.status.state == SyncLifecycleState.SYNCING
        ) {
            refreshStatusSilently()
        }
    }

    fun onSyncExecutionEvent(event: SyncExecutionEvent) {
        when (event) {
            is SyncExecutionEvent.Started -> {
                cancelSilentRefresh()
                mutableState.update { state ->
                    if (state.status.state in setOf(
                            SyncLifecycleState.DISABLED,
                            SyncLifecycleState.LOCKED,
                            SyncLifecycleState.PAUSED,
                        )
                    ) {
                        state
                    } else {
                        state.copy(status = state.status.copy(state = SyncLifecycleState.SYNCING))
                    }
                }
            }
            is SyncExecutionEvent.Finished -> {
                if (event.result != null) {
                    mutableState.update { state ->
                        if (state.status.state == SyncLifecycleState.DISABLED) {
                            state
                        } else {
                            state.copy(lastRunResult = event.result)
                        }
                    }
                }
                refreshStatusSilently()
            }
        }
    }

    fun pollForegroundIfIdle(canPoll: Boolean = true) {
        val current = mutableState.value
        if (current.status.state == SyncLifecycleState.SYNCING && !current.busy) {
            refreshStatusSilently()
            return
        }
        if (!canPoll) return
        if (current.busy || !current.syncPolicy.autoSyncEnabled) return
        val canTrigger = current.status.state == SyncLifecycleState.IDLE ||
            (current.status.state == SyncLifecycleState.ERROR && current.status.lastError?.retryable == true)
        if (!canTrigger) return
        scheduler.scheduleForegroundPoll(current.syncPolicy)
    }

    fun runNow() = launchAction("run") {
        scheduler.scheduleImmediate(mutableState.value.syncPolicy)
        refreshState()
    }

    fun setPaused(paused: Boolean) = launchAction(if (paused) "pause" else "resume") {
        cancelSilentRefresh()
        val status = sync.setPaused(paused)
        cancelSilentRefresh()
        mutableState.update { it.copy(status = status) }
        if (paused) scheduler.cancelAll() else scheduler.schedulePeriodic(mutableState.value.syncPolicy)
    }

    fun lock() = launchAction("lock") {
        sync.lock()
        scheduler.cancelAll()
        refreshState()
    }

    fun disconnect() = launchAction("disconnect") {
        cancelSilentRefresh()
        val status = sync.disconnect()
        cancelSilentRefresh()
        mutableState.update {
            it.copy(
                status = status,
                conflicts = emptyList(),
                joinPreview = null,
                pairingInfo = null,
                discoveredVaults = null,
                pairingSuccessNotice = null,
                pairingImportedVaultId = null,
                testSuccessProviderName = null,
                testFailed = false,
                recoveryKey = null,
                requireRecoveryBackupConfirm = false,
                conflictDetail = null,
                passwordChangedSuccess = false,
                providerUpdatedNotice = false,
                hasSavedProviderCredential = false,
                upgradeRequiredVaultId = null,
                vaultUpgradedNotice = false,
                pairingBundle = null,
                devices = emptyList(),
                activityLogs = emptyList(),
                lastRunResult = null,
            )
        }
        scheduler.cancelAll()
    }

    fun updateSyncPolicy(policy: SyncPolicy) = launchAction("update_policy") {
        policyPort?.update(policy)
        mutableState.update { it.copy(syncPolicy = policy) }
        val status = mutableState.value.status.state
        if (status !in setOf(SyncLifecycleState.DISABLED, SyncLifecycleState.PAUSED, SyncLifecycleState.LOCKED)) {
            scheduler.schedulePeriodic(policy)
        }
    }

    fun clearProviderUpdatedNotice() = mutableState.update {
        if (!it.providerUpdatedNotice) it else it.copy(providerUpdatedNotice = false)
    }

    fun updateProviderConfig(provider: SyncProviderConfig) = launchAction("update_provider") {
        val updatedPairing = sync.updateProviderConfig(provider)
        val savedCred = runCatching { sync.hasSavedProviderCredential() }.getOrDefault(true)
        mutableState.update {
            it.copy(
                pairingInfo = updatedPairing,
                hasSavedProviderCredential = savedCred,
                providerUpdatedNotice = true,
            )
        }
        refreshState()
    }

    fun refreshDevices() = launchAction("list_devices") {
        val devices = sync.listDevices()
        val logs = runCatching { sync.listActivityLogs(50) }.getOrDefault(mutableState.value.activityLogs)
        mutableState.update { it.copy(devices = devices, activityLogs = logs) }
    }

    fun renameCurrentDevice(displayName: String) = launchAction("rename_device") {
        val updated = sync.renameCurrentDevice(displayName)
        mutableState.update { state ->
            val replaced = if (state.devices.any { it.deviceId == updated.deviceId }) {
                state.devices.map { if (it.deviceId == updated.deviceId) updated else it }
            } else {
                listOf(updated) + state.devices
            }
            state.copy(devices = replaced)
        }
    }

    fun removeDevice(deviceId: String) = launchAction("remove_device") {
        sync.removeDevice(deviceId)
        val devices = runCatching { sync.listDevices() }.getOrDefault(
            mutableState.value.devices.filterNot { it.deviceId == deviceId },
        )
        mutableState.update { it.copy(devices = devices) }
    }

    fun refreshActivityLogs(limit: Int = 50) = launchAction("list_activity_logs") {
        val logs = sync.listActivityLogs(limit)
        mutableState.update { it.copy(activityLogs = logs) }
    }

    fun changePreset(preset: SyncPreset) = launchAction("change_preset") {
        mutableState.update { it.copy(status = sync.changePreset(preset, confirmShrink = true)) }
        scheduler.scheduleImmediate(mutableState.value.syncPolicy)
        refreshState()
    }

    fun updateScope(scope: SyncScopeConfig) = launchAction("update_scope") {
        mutableState.update { it.copy(status = sync.updateScope(scope)) }
        scheduler.scheduleImmediate(mutableState.value.syncPolicy)
        refreshState()
    }

    fun changePassword(current: String, next: String) = launchAction("change_password") {
        mutableState.update { it.copy(passwordChangedSuccess = false) }
        sync.changeMasterPassword(current, next)
        mutableState.update { it.copy(passwordChangedSuccess = true) }
    }

    fun generateRecoveryKey() = launchAction("generate_recovery_key") {
        mutableState.update { it.copy(recoveryKey = sync.generateRecoveryKey()) }
    }

    fun consumeRecoveryKey() = mutableState.update {
        it.copy(recoveryKey = null, requireRecoveryBackupConfirm = false)
    }

    fun exportRecoveryKey(destinationUri: String) = launchAction("export_recovery_key") {
        val key = checkNotNull(mutableState.value.recoveryKey)
        files.publishText(key, destinationUri)
        mutableState.update {
            it.copy(recoveryKey = null, requireRecoveryBackupConfirm = false)
        }
    }

    fun resolveConflict(id: String, resolution: SyncConflictResolution) = launchAction("resolve_conflict") {
        sync.resolveConflict(id, resolution)
        mutableState.update { it.copy(conflictDetail = null) }
        scheduler.scheduleImmediate(mutableState.value.syncPolicy)
        refreshState()
    }

    fun resolveAllConflicts(resolution: SyncConflictResolution) = launchAction("resolve_all_conflicts") {
        val ids = mutableState.value.conflicts.map { it.id }
        var resolvedAny = false
        try {
            for (conflictId in ids) {
                sync.resolveConflict(conflictId, resolution)
                resolvedAny = true
            }
        } finally {
            mutableState.update { it.copy(conflictDetail = null) }
            if (resolvedAny) {
                scheduler.scheduleImmediate(mutableState.value.syncPolicy)
            }
            refreshState()
        }
    }

    fun loadConflict(id: String) = launchAction("load_conflict") {
        mutableState.update { it.copy(conflictDetail = sync.conflictDetail(id)) }
    }

    private suspend fun refreshDevicesAndLogs(
        state: SyncLifecycleState,
        includeDevices: Boolean = false,
        expectedGeneration: Long? = null,
    ) {
        if (state in setOf(SyncLifecycleState.DISABLED, SyncLifecycleState.LOCKED)) return
        val devices = if (includeDevices) runCatching { sync.listDevices() }.getOrNull() else null
        val logs = runCatching { sync.listActivityLogs(50) }.getOrNull()
        if (expectedGeneration != null && refreshGeneration.get() != expectedGeneration) return
        mutableState.update {
            it.copy(
                devices = devices ?: it.devices,
                activityLogs = logs ?: it.activityLogs,
            )
        }
    }

    private suspend fun refreshState(
        includeDevices: Boolean = false,
        expectedGeneration: Long? = null,
    ) {
        if (expectedGeneration == null) {
            cancelSilentRefresh()
        }
        val effectiveGeneration = expectedGeneration ?: refreshGeneration.get()
        val status = sync.status()
        if (expectedGeneration != null && refreshGeneration.get() != expectedGeneration) return
        val pairing = if (status.state != SyncLifecycleState.DISABLED) sync.getPairingInfo() else null
        if (expectedGeneration != null && refreshGeneration.get() != expectedGeneration) return
        val savedCred = if (status.state != SyncLifecycleState.DISABLED) {
            runCatching { sync.hasSavedProviderCredential() }.getOrDefault(false)
        } else {
            false
        }
        val conflicts = if (status.state != SyncLifecycleState.DISABLED) sync.listConflicts() else emptyList()
        val currentSelectedId = mutableState.value.conflictDetail?.summary?.id
        val nextConflictDetail = when {
            conflicts.isEmpty() -> null
            currentSelectedId != null && conflicts.any { it.id == currentSelectedId } ->
                runCatching { sync.conflictDetail(currentSelectedId) }.getOrNull()
            else -> runCatching { sync.conflictDetail(conflicts.first().id) }.getOrNull()
        }
        if (expectedGeneration != null && refreshGeneration.get() != expectedGeneration) return
        val invalidatedByNewerEvent =
            expectedGeneration == null && refreshGeneration.get() != effectiveGeneration
        mutableState.update {
            val nextStatus = if (
                invalidatedByNewerEvent &&
                it.status.state == SyncLifecycleState.SYNCING
            ) {
                it.status
            } else {
                status
            }
            it.copy(
                status = nextStatus,
                conflicts = conflicts,
                conflictDetail = nextConflictDetail,
                pairingInfo = pairing,
                hasSavedProviderCredential = savedCred,
            )
        }
        refreshDevicesAndLogs(
            mutableState.value.status.state,
            includeDevices = includeDevices,
            expectedGeneration = expectedGeneration,
        )
    }

    private fun launchAction(
        action: String? = null,
        upgradeVaultIdHint: String? = null,
        onCompleted: (() -> Unit)? = null,
        block: suspend () -> Unit,
    ) {
        if (mutableState.value.busy) return
        mutableState.update {
            it.copy(
                busy = true,
                busyAction = action,
                error = null,
                errorCategory = null,
                upgradeRequiredVaultId = if (action == "join") null else it.upgradeRequiredVaultId,
            )
        }
        viewModelScope.launch {
            var succeeded = false
            try {
                block()
                succeeded = true
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                val msg = error.message.orEmpty()
                val needsUpgrade = upgradeVaultIdHint != null && (
                    msg.contains("VaultUpgradeRequired") ||
                        msg.contains("protocol v2", ignoreCase = true) ||
                        msg.contains("protocol version 2", ignoreCase = true) ||
                        msg.contains("vault version 2", ignoreCase = true) ||
                        msg.contains("protocol v3", ignoreCase = true) ||
                        msg.contains("protocol version 3", ignoreCase = true) ||
                        msg.contains("vault version 3", ignoreCase = true) ||
                        msg.contains("legacy protocol version", ignoreCase = true)
                    )
                mutableState.update {
                    it.copy(
                        error = if (needsUpgrade) null else "Sync operation failed.",
                        errorCategory = if (needsUpgrade) null else SyncUiError.OPERATION_FAILED,
                        upgradeRequiredVaultId = if (needsUpgrade) upgradeVaultIdHint else it.upgradeRequiredVaultId,
                    )
                }
            } finally {
                mutableState.update { it.copy(busy = false, busyAction = null) }
                drainPendingSilentRefresh()
            }
            if (succeeded) {
                onCompleted?.invoke()
            }
        }
    }

    companion object {
        fun factory(
            sync: SyncPort,
            scheduler: SyncSchedulerPort,
            files: FileTransferPort,
            policyPort: SyncPolicyPort? = null,
        ): ViewModelProvider.Factory =
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T =
                    SyncSettingsViewModel(sync, scheduler, files, policyPort) as T
            }
    }
}

private val DISABLED_SYNC_STATUS = SyncStatus(
    SyncLifecycleState.DISABLED, null, null, null, null, 0, 0, null, null,
)
