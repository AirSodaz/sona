package com.sona.android.app.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.application.data.FileTransferPort
import com.sona.android.application.sync.DiscoveredVaultSummary
import com.sona.android.application.sync.PairingBundle
import com.sona.android.application.sync.PairingSecretMode
import com.sona.android.application.sync.SyncConflict
import com.sona.android.application.sync.SyncConflictDetail
import com.sona.android.application.sync.SyncConflictResolution
import com.sona.android.application.sync.SyncJoinPreview
import com.sona.android.application.sync.SyncLifecycleState
import com.sona.android.application.sync.SyncPairingInfo
import com.sona.android.application.sync.SyncPairingPayload
import com.sona.android.application.sync.SyncPort
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncProviderConfig
import com.sona.android.application.sync.SyncSchedulerPort
import com.sona.android.application.sync.SyncScopeConfig
import com.sona.android.application.sync.SyncStatus
import com.sona.android.application.sync.decodeSyncPairingToken
import com.sona.android.application.sync.encodeS3SyncPairingToken
import com.sona.android.application.sync.encodeSyncPairingToken
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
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
    val conflictDetail: SyncConflictDetail? = null,
    val pairingInfo: SyncPairingInfo? = null,
    val discoveredVaults: List<DiscoveredVaultSummary>? = null,
    val pairingSuccessNotice: String? = null,
    val pairingImportedVaultId: String? = null,
    val testSuccessProviderName: String? = null,
    val testFailed: Boolean = false,
    val passwordChangedSuccess: Boolean = false,
    val hasSavedProviderCredential: Boolean = false,
    val upgradeRequiredVaultId: String? = null,
    val vaultUpgradedNotice: Boolean = false,
    val pairingBundle: PairingBundle? = null,
    val busy: Boolean = false,
    val busyAction: String? = null,
    val error: String? = null,
    val errorCategory: SyncUiError? = null,
)

class SyncSettingsViewModel(
    private val sync: SyncPort,
    private val scheduler: SyncSchedulerPort,
    private val files: FileTransferPort,
) : ViewModel() {
    private val mutableState = MutableStateFlow(SyncSettingsUiState())
    val state: StateFlow<SyncSettingsUiState> = mutableState.asStateFlow()

    fun refresh() = launchAction("refresh") {
        val status = sync.status()
        val pairing = if (status.state != SyncLifecycleState.DISABLED) sync.getPairingInfo() else null
        val savedCred = if (status.state != SyncLifecycleState.DISABLED) {
            runCatching { sync.hasSavedProviderCredential() }.getOrDefault(false)
        } else {
            false
        }
        mutableState.update {
            it.copy(
                status = status,
                conflicts = sync.listConflicts(),
                pairingInfo = pairing,
                hasSavedProviderCredential = savedCred,
            )
        }
        if (status.state !in setOf(SyncLifecycleState.DISABLED, SyncLifecycleState.PAUSED)) {
            scheduler.schedulePeriodic()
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
        scheduler.schedulePeriodic()
        val pairing = sync.getPairingInfo()
        val savedCred = runCatching { sync.hasSavedProviderCredential() }.getOrDefault(true)
        mutableState.update {
            it.copy(
                status = result.status,
                recoveryKey = result.recoveryKey,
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

    fun getPairingToken(includePassword: Boolean = false, password: String = ""): String? {
        val info = mutableState.value.pairingInfo ?: return null
        if (info.providerId == "s3" || info.endpoint != null) {
            val endpoint = info.endpoint ?: return null
            val bucket = info.bucket ?: return null
            val accessKeyId = info.accessKeyId ?: return null
            return encodeS3SyncPairingToken(
                endpoint = endpoint,
                region = info.region ?: "us-east-1",
                bucket = bucket,
                remoteRoot = info.remoteRoot ?: "sona",
                accessKeyId = accessKeyId,
                vaultId = info.vaultId,
                secretAccessKey = if (includePassword && password.isNotEmpty()) password else null,
                forcePathStyle = info.forcePathStyle ?: false,
            )
        }
        val serverUrl = info.serverUrl ?: return null
        val remoteRoot = info.remoteRoot ?: "Sona"
        val username = info.username ?: ""
        return encodeSyncPairingToken(
            serverUrl = serverUrl,
            remoteRoot = remoteRoot,
            username = username,
            vaultId = info.vaultId,
            providerPassword = if (includePassword && password.isNotEmpty()) password else null,
        )
    }

    fun previewJoin(provider: SyncProviderConfig, vaultId: String, password: String) = launchAction("preview_join") {
        mutableState.update { it.copy(joinPreview = sync.previewJoin(provider, vaultId, password)) }
    }

    fun join(
        provider: SyncProviderConfig,
        vaultId: String,
        password: String,
        scope: SyncScopeConfig? = null,
    ) = launchAction("join", upgradeVaultIdHint = vaultId) {
        if (scope != null) {
            sync.join(provider, vaultId, password, scope)
        } else {
            sync.join(provider, vaultId, password)
        }
        scheduler.schedulePeriodic()
        mutableState.update {
            it.copy(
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
        sync.joinWithPairingToken(token, secret, providerPassword, scope)
        scheduler.schedulePeriodic()
        mutableState.update {
            it.copy(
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
        scheduler.schedulePeriodic()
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

    fun unlock(providerPassword: String, masterPassword: String) = launchAction("unlock") {
        val status = sync.unlock(providerPassword, masterPassword)
        val pairing = sync.getPairingInfo()
        val savedCred = runCatching { sync.hasSavedProviderCredential() }.getOrDefault(false)
        mutableState.update {
            it.copy(
                status = status,
                pairingInfo = pairing,
                hasSavedProviderCredential = savedCred,
            )
        }
        scheduler.schedulePeriodic()
    }

    fun unlockWithRecovery(providerPassword: String, recoveryKey: String) = launchAction("unlockWithRecovery") {
        val status = sync.unlockWithRecovery(providerPassword, recoveryKey)
        val pairing = sync.getPairingInfo()
        val savedCred = runCatching { sync.hasSavedProviderCredential() }.getOrDefault(false)
        mutableState.update {
            it.copy(
                status = status,
                pairingInfo = pairing,
                hasSavedProviderCredential = savedCred,
            )
        }
        scheduler.schedulePeriodic()
    }

    fun runNow() = launchAction("run") {
        scheduler.scheduleImmediate()
        refreshState()
    }

    fun setPaused(paused: Boolean) = launchAction(if (paused) "pause" else "resume") {
        val status = sync.setPaused(paused)
        mutableState.update { it.copy(status = status) }
        if (paused) scheduler.cancelAll() else scheduler.schedulePeriodic()
    }

    fun lock() = launchAction("lock") {
        sync.lock()
        scheduler.cancelAll()
        refreshState()
    }

    fun disconnect() = launchAction("disconnect") {
        mutableState.update {
            it.copy(
                status = sync.disconnect(),
                conflicts = emptyList(),
                joinPreview = null,
                pairingInfo = null,
                discoveredVaults = null,
                pairingSuccessNotice = null,
                pairingImportedVaultId = null,
                testSuccessProviderName = null,
                testFailed = false,
                recoveryKey = null,
                conflictDetail = null,
                passwordChangedSuccess = false,
                hasSavedProviderCredential = false,
                upgradeRequiredVaultId = null,
                vaultUpgradedNotice = false,
                pairingBundle = null,
            )
        }
        scheduler.cancelAll()
    }

    fun changePreset(preset: SyncPreset) = launchAction("change_preset") {
        mutableState.update { it.copy(status = sync.changePreset(preset, confirmShrink = true)) }
    }

    fun updateScope(scope: SyncScopeConfig) = launchAction("update_scope") {
        mutableState.update { it.copy(status = sync.updateScope(scope)) }
    }

    fun changePassword(current: String, next: String) = launchAction("change_password") {
        mutableState.update { it.copy(passwordChangedSuccess = false) }
        sync.changeMasterPassword(current, next)
        mutableState.update { it.copy(passwordChangedSuccess = true) }
    }

    fun generateRecoveryKey() = launchAction("generate_recovery_key") {
        mutableState.update { it.copy(recoveryKey = sync.generateRecoveryKey()) }
    }

    fun consumeRecoveryKey() = mutableState.update { it.copy(recoveryKey = null) }

    fun exportRecoveryKey(destinationUri: String) = launchAction("export_recovery_key") {
        val key = checkNotNull(mutableState.value.recoveryKey)
        files.publishText(key, destinationUri)
        mutableState.update { it.copy(recoveryKey = null) }
    }

    fun resolveConflict(id: String, resolution: SyncConflictResolution) = launchAction("resolve_conflict") {
        sync.resolveConflict(id, resolution)
        mutableState.update { it.copy(conflictDetail = null) }
        refreshState()
    }

    fun loadConflict(id: String) = launchAction("load_conflict") {
        mutableState.update { it.copy(conflictDetail = sync.conflictDetail(id)) }
    }

    private suspend fun refreshState() {
        val status = sync.status()
        val pairing = if (status.state != SyncLifecycleState.DISABLED) sync.getPairingInfo() else null
        val savedCred = if (status.state != SyncLifecycleState.DISABLED) {
            runCatching { sync.hasSavedProviderCredential() }.getOrDefault(false)
        } else {
            false
        }
        mutableState.update {
            it.copy(
                status = status,
                conflicts = sync.listConflicts(),
                pairingInfo = pairing,
                hasSavedProviderCredential = savedCred,
            )
        }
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
                val needsUpgrade = upgradeVaultIdHint != null &&
                    (msg.contains("VaultUpgradeRequired") || msg.contains("protocol v2", ignoreCase = true))
                mutableState.update {
                    it.copy(
                        error = if (needsUpgrade) null else "Sync operation failed.",
                        errorCategory = if (needsUpgrade) null else SyncUiError.OPERATION_FAILED,
                        upgradeRequiredVaultId = if (needsUpgrade) upgradeVaultIdHint else it.upgradeRequiredVaultId,
                    )
                }
            } finally {
                mutableState.update { it.copy(busy = false, busyAction = null) }
            }
            if (succeeded) {
                onCompleted?.invoke()
            }
        }
    }

    companion object {
        fun factory(sync: SyncPort, scheduler: SyncSchedulerPort, files: FileTransferPort): ViewModelProvider.Factory =
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T =
                    SyncSettingsViewModel(sync, scheduler, files) as T
            }
    }
}

private val DISABLED_SYNC_STATUS = SyncStatus(
    SyncLifecycleState.DISABLED, null, null, null, null, 0, 0, null, null,
)
