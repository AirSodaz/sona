package com.sona.android.app.feature.settings

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.SizeTransform
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.navigation.SonaNavMotion
import com.sona.android.app.navigation.sonaFadeThroughTransition
import com.sona.android.app.feature.settings.sync.DisconnectConfirmDialog
import com.sona.android.app.feature.settings.sync.ImportPairingCodeDialog
import com.sona.android.app.feature.settings.sync.JoinPreviewConfirmDialog
import com.sona.android.app.feature.settings.sync.MultiVaultSelectionDialog
import com.sona.android.app.feature.settings.sync.PairNewDeviceDialog
import com.sona.android.app.feature.settings.sync.RecoveryKeyBackupDialog
import com.sona.android.app.feature.settings.sync.SyncConnectedSection
import com.sona.android.app.feature.settings.sync.SyncLockedSection
import com.sona.android.app.feature.settings.sync.SyncSetupFormState
import com.sona.android.app.feature.settings.sync.SyncSetupSection
import com.sona.android.application.sync.DiscoveredVaultSummary
import com.sona.android.application.sync.PairingSecretMode
import com.sona.android.application.sync.SyncConflictResolution
import com.sona.android.application.sync.SyncLifecycleState
import com.sona.android.application.sync.SyncPairingPayload
import com.sona.android.application.sync.SyncPolicy
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncProtocolType
import com.sona.android.application.sync.SyncProviderConfig
import com.sona.android.application.sync.SyncScopeConfig
import com.sona.android.application.sync.detectProviderPresetId
import com.sona.android.application.sync.detectS3ProviderPresetId

data class SyncExtendedActions(
    val onPreviewJoin: ((SyncProviderConfig, String, String) -> Unit)? = null,
    val onClearJoinPreview: () -> Unit = {},
    val onAcknowledgeRecoveryBackup: () -> Unit = {},
    val onUpdateSyncPolicy: (SyncPolicy) -> Unit = {},
    val onUpdateProviderConfig: (SyncProviderConfig) -> Unit = {},
    val onRefreshDevices: () -> Unit = {},
    val onRenameCurrentDevice: (String) -> Unit = {},
    val onRemoveDevice: (String) -> Unit = {},
    val onResolveAllConflicts: (SyncConflictResolution) -> Unit = {},
    val onClearProviderUpdatedNotice: () -> Unit = {},
)

@Composable
internal fun SyncSettingsPane(
    state: SyncSettingsUiState,
    onRefresh: () -> Unit,
    onTestProvider: (SyncProviderConfig) -> Unit,
    onCreate: (SyncProviderConfig, SyncPreset, String) -> Unit,
    onJoin: (SyncProviderConfig, String, String) -> Unit,
    onUnlock: (String, String) -> Unit,
    onUnlockWithRecovery: (String, String) -> Unit,
    onRunNow: () -> Unit,
    onSetPaused: (Boolean) -> Unit,
    onLock: () -> Unit,
    onDisconnect: () -> Unit,
    onGenerateRecoveryKey: () -> Unit,
    onExportRecoveryKey: (String) -> Unit,
    onConsumeRecoveryKey: () -> Unit,
    onResolveConflict: (String, SyncConflictResolution) -> Unit,
    onLoadConflict: (String) -> Unit,
    onChangePreset: (SyncPreset) -> Unit,
    onChangePassword: (String, String) -> Unit,
    modifier: Modifier = Modifier,
    extraBottomPadding: Dp = 0.dp,
    onDiscoverVaults: ((SyncProviderConfig, ((List<DiscoveredVaultSummary>) -> Unit)?) -> Unit)? = null,
    onCreateWithVaultId: ((SyncProviderConfig, SyncPreset, String, String?, Boolean) -> Unit)? = null,
    onApplyPairingToken: ((String) -> SyncPairingPayload?)? = null,
    onClearPairingNotice: (() -> Unit)? = null,
    onGetPairingToken: ((Boolean, String) -> String?)? = null,
    onClearTestStatus: () -> Unit = {},
    onClearPasswordChangedSuccess: () -> Unit = {},
    onCreateWithScope: ((SyncProviderConfig, SyncPreset, String, String?, Boolean, SyncScopeConfig?) -> Unit)? = null,
    onJoinWithScope: ((SyncProviderConfig, String, String, SyncScopeConfig?) -> Unit)? = null,
    onUpdateScope: ((SyncScopeConfig) -> Unit)? = null,
    onCreatePairingBundle: ((PairingSecretMode, Boolean, String?) -> Unit)? = null,
    onConsumePairingBundle: (() -> Unit)? = null,
    onJoinWithPairingToken: ((String, String, String?, SyncScopeConfig?) -> Unit)? = null,
    onUpgradeRemoteVault: ((SyncProviderConfig, String, String, SyncScopeConfig?) -> Unit)? = null,
    onClearUpgradePrompt: () -> Unit = {},
    extendedActions: SyncExtendedActions = SyncExtendedActions(),
) {
    LaunchedEffect(Unit) {
        onRefresh()
    }

    var setupForm by remember { mutableStateOf(SyncSetupFormState()) }
    var externalSetupErrorRes by remember { mutableStateOf<Int?>(null) }
    var showImportPairingDialog by remember { mutableStateOf(false) }
    var showPairDeviceModal by remember { mutableStateOf(false) }
    var showDisconnectConfirm by remember { mutableStateOf(false) }
    var discoveredVaultsToResolve by remember { mutableStateOf<List<DiscoveredVaultSummary>?>(null) }
    var pendingConnectProvider by remember { mutableStateOf<SyncProviderConfig?>(null) }
    var pendingJoinPreviewTarget by remember { mutableStateOf<Triple<SyncProviderConfig, String, SyncScopeConfig>?>(null) }

    LaunchedEffect(state.upgradeRequiredVaultId) {
        if (state.upgradeRequiredVaultId != null) {
            pendingJoinPreviewTarget = null
        }
    }

    LaunchedEffect(state.status.state) {
        if (state.status.state != SyncLifecycleState.DISABLED) {
            setupForm = SyncSetupFormState()
            externalSetupErrorRes = null
            showImportPairingDialog = false
            pendingConnectProvider = null
            discoveredVaultsToResolve = null
            pendingJoinPreviewTarget = null
        }
    }

    val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val imeVisible = WindowInsets.ime.getBottom(LocalDensity.current) > 0

    val createVaultHelper: (SyncProviderConfig, String?, SyncPreset, String, Boolean, SyncScopeConfig) -> Unit =
        { provider, targetVaultId, presetScope, master, createRecovery, scope ->
            when {
                onCreateWithScope != null ->
                    onCreateWithScope(provider, presetScope, master, targetVaultId, createRecovery, scope)
                onCreateWithVaultId != null ->
                    onCreateWithVaultId(provider, presetScope, master, targetVaultId, createRecovery)
                else -> onCreate(provider, presetScope, master)
            }
        }
    val joinVaultHelper: (SyncProviderConfig, String, String, SyncScopeConfig) -> Unit =
        { provider, vaultId, master, scope ->
            if (onJoinWithScope != null) {
                onJoinWithScope(provider, vaultId, master, scope)
            } else {
                onJoin(provider, vaultId, master)
            }
        }

    val syncErrorText = when (state.errorCategory) {
        SyncUiError.INVALID_PAIRING_TOKEN -> stringResource(R.string.sync_invalid_pairing_token)
        SyncUiError.OPERATION_FAILED -> stringResource(R.string.sync_operation_failed)
        null -> state.error
    }

    Box(modifier = modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
                .align(Alignment.TopCenter)
                .widthIn(max = 720.dp)
                .fillMaxWidth()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(
                    start = 24.dp,
                    end = 24.dp,
                    top = 20.dp,
                    bottom = if (imeVisible) {
                        16.dp
                    } else {
                        maxOf(navBarBottom + 16.dp, extraBottomPadding + 12.dp)
                    },
                ),
            verticalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            val pairingNoticeText = state.pairingImportedVaultId?.let { vault ->
                stringResource(R.string.sync_pairing_imported_notice, vault)
            } ?: state.pairingSuccessNotice
                ?: if (state.vaultUpgradedNotice) stringResource(R.string.sync_vault_upgraded) else null
            pairingNoticeText?.let { notice ->
                Surface(
                    shape = RoundedCornerShape(18.dp),
                    color = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.65f),
                    contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(
                        modifier = Modifier.padding(start = 16.dp, end = 6.dp, top = 10.dp, bottom = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Icon(
                            Icons.Rounded.CheckCircle,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.size(20.dp),
                        )
                        Text(
                            text = notice,
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onPrimaryContainer,
                            modifier = Modifier.weight(1f),
                        )
                        IconButton(
                            onClick = {
                                onClearPairingNotice?.invoke()
                                onClearUpgradePrompt()
                            },
                        ) {
                            Icon(
                                Icons.Rounded.Close,
                                contentDescription = stringResource(R.string.action_close),
                                modifier = Modifier.size(18.dp),
                            )
                        }
                    }
                }
            }

            syncErrorText?.let { err ->
                Surface(
                    shape = RoundedCornerShape(18.dp),
                    color = MaterialTheme.colorScheme.errorContainer,
                    contentColor = MaterialTheme.colorScheme.onErrorContainer,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Icon(
                            Icons.Rounded.Warning,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.error,
                            modifier = Modifier.size(20.dp),
                        )
                        Text(
                            text = err,
                            color = MaterialTheme.colorScheme.onErrorContainer,
                            style = MaterialTheme.typography.bodyMedium,
                            modifier = Modifier.weight(1f),
                        )
                    }
                }
            }

            val syncSectionGroup = when (state.status.state) {
                SyncLifecycleState.DISABLED -> 0
                SyncLifecycleState.LOCKED -> 1
                else -> 2
            }
            AnimatedContent(
                targetState = syncSectionGroup,
                transitionSpec = {
                    sonaFadeThroughTransition() using SizeTransform(clip = true) { _, _ ->
                        SonaNavMotion.fastSpatialSpringSpec()
                    }
                },
                label = "syncLifecycleSection",
                modifier = Modifier.fillMaxWidth(),
            ) { group ->
                when (group) {
                    0 -> SyncSetupSection(
                        form = setupForm,
                        onFormChange = {
                            externalSetupErrorRes = null
                            setupForm = it
                        },
                        state = state,
                        externalErrorRes = externalSetupErrorRes,
                        onOpenImportPairing = { showImportPairingDialog = true },
                        onTestProvider = onTestProvider,
                        onDetectVaults = onDiscoverVaults?.let { discoverFn ->
                            { providerConfig ->
                                externalSetupErrorRes = null
                                discoverFn(providerConfig) { vaults ->
                                    when {
                                        vaults.isEmpty() -> {
                                            externalSetupErrorRes = R.string.sync_no_vaults_found
                                        }
                                        vaults.size == 1 -> {
                                            setupForm = setupForm.copy(vaultId = vaults.first().vaultId)
                                        }
                                        else -> {
                                            pendingConnectProvider = providerConfig
                                            discoveredVaultsToResolve = vaults
                                        }
                                    }
                                }
                            }
                        },
                        onClearTestStatus = onClearTestStatus,
                        onUpgradeRemoteVault = onUpgradeRemoteVault?.let { upgradeHandler ->
                            { provider, vaultId, master, scope ->
                                upgradeHandler(provider, vaultId, master, scope)
                            }
                        },
                        onClearUpgradePrompt = onClearUpgradePrompt,
                        onSubmitConnect = { providerConfig ->
                            externalSetupErrorRes = null
                            val isJoinMode = setupForm.setupMode == "join"
                            val trimmedVault = setupForm.vaultId.trim()
                            val triggerPreviewOrJoin: (String) -> Unit = { targetVaultId ->
                                val previewHandler = extendedActions.onPreviewJoin
                                if (previewHandler != null) {
                                    pendingJoinPreviewTarget = Triple(providerConfig, targetVaultId, setupForm.scope)
                                    previewHandler(providerConfig, targetVaultId, setupForm.masterPassword)
                                } else {
                                    joinVaultHelper(providerConfig, targetVaultId, setupForm.masterPassword, setupForm.scope)
                                }
                            }
                            if (isJoinMode) {
                                when {
                                    trimmedVault.isNotEmpty() -> triggerPreviewOrJoin(trimmedVault)
                                    onDiscoverVaults != null -> {
                                        onDiscoverVaults(providerConfig) { vaults ->
                                            when {
                                                vaults.isEmpty() -> {
                                                    externalSetupErrorRes = R.string.sync_no_vaults_found
                                                }
                                                vaults.size == 1 -> triggerPreviewOrJoin(vaults.first().vaultId)
                                                else -> {
                                                    pendingConnectProvider = providerConfig
                                                    discoveredVaultsToResolve = vaults
                                                }
                                            }
                                        }
                                    }
                                    else -> triggerPreviewOrJoin("default")
                                }
                            } else {
                                // Create New Vault mode
                                when {
                                    trimmedVault.isNotEmpty() -> createVaultHelper(
                                        providerConfig,
                                        trimmedVault,
                                        setupForm.selectedPresetScope,
                                        setupForm.masterPassword,
                                        setupForm.createRecoveryKey,
                                        setupForm.scope,
                                    )
                                    onDiscoverVaults != null -> {
                                        onDiscoverVaults(providerConfig) { vaults ->
                                            if (vaults.isEmpty()) {
                                                createVaultHelper(
                                                    providerConfig,
                                                    "default",
                                                    setupForm.selectedPresetScope,
                                                    setupForm.masterPassword,
                                                    setupForm.createRecoveryKey,
                                                    setupForm.scope,
                                                )
                                            } else {
                                                pendingConnectProvider = providerConfig
                                                discoveredVaultsToResolve = vaults
                                            }
                                        }
                                    }
                                    else -> createVaultHelper(
                                        providerConfig,
                                        "default",
                                        setupForm.selectedPresetScope,
                                        setupForm.masterPassword,
                                        setupForm.createRecoveryKey,
                                        setupForm.scope,
                                    )
                                }
                            }
                        },
                    )

                    1 -> SyncLockedSection(
                        state = state,
                        onUnlock = onUnlock,
                        onUnlockWithRecovery = onUnlockWithRecovery,
                        onRequestDisconnect = { showDisconnectConfirm = true },
                    )

                    else -> SyncConnectedSection(
                        state = state,
                        onRunNow = onRunNow,
                        onSetPaused = onSetPaused,
                        onLock = onLock,
                        onOpenPairDevice = { showPairDeviceModal = true },
                        onChangePreset = onChangePreset,
                        onUpdateScope = { scope ->
                            if (onUpdateScope != null) {
                                onUpdateScope(scope)
                            } else {
                                onChangePreset(scope.matchedPreset() ?: SyncPreset.STANDARD)
                            }
                        },
                        onUpdateSyncPolicy = extendedActions.onUpdateSyncPolicy,
                        onUpdateProviderConfig = extendedActions.onUpdateProviderConfig,
                        onRefreshDevices = extendedActions.onRefreshDevices,
                        onRenameCurrentDevice = extendedActions.onRenameCurrentDevice,
                        onRemoveDevice = extendedActions.onRemoveDevice,
                        onGenerateRecoveryKey = onGenerateRecoveryKey,
                        onExportRecoveryKey = onExportRecoveryKey,
                        onConsumeRecoveryKey = onConsumeRecoveryKey,
                        onChangePassword = onChangePassword,
                        onClearPasswordChangedSuccess = onClearPasswordChangedSuccess,
                        onLoadConflict = onLoadConflict,
                        onResolveConflict = onResolveConflict,
                        onResolveAllConflicts = extendedActions.onResolveAllConflicts,
                        onRequestDisconnect = { showDisconnectConfirm = true },
                    )
                }
            }
        }
    }

    if (showImportPairingDialog) {
        ImportPairingCodeDialog(
            onDismiss = { showImportPairingDialog = false },
            onApplyPairingToken = onApplyPairingToken,
            onJoinWithPairingToken = onJoinWithPairingToken?.let { joinHandler ->
                { token, secret, overridePassword ->
                    joinHandler(token, secret, overridePassword, setupForm.scope)
                }
            },
            busy = state.busy,
            externalError = if (!state.busy) syncErrorText else null,
            onImported = { payload ->
                onClearTestStatus()
                setupForm = when (payload) {
                    is SyncPairingPayload.S3 -> setupForm.copy(
                        setupMode = "join",
                        protocolType = SyncProtocolType.S3,
                        selectedS3Preset = detectS3ProviderPresetId(payload.endpoint),
                        s3Endpoint = payload.endpoint,
                        s3Region = payload.region,
                        s3Bucket = payload.bucket,
                        s3RemoteRoot = payload.remoteRoot,
                        s3AccessKeyId = payload.accessKeyId,
                        s3SecretAccessKey = payload.secretAccessKey ?: setupForm.s3SecretAccessKey,
                        s3ForcePathStyle = payload.forcePathStyle,
                        vaultId = payload.vaultId,
                    )

                    is SyncPairingPayload.WebDav -> setupForm.copy(
                        setupMode = "join",
                        protocolType = SyncProtocolType.WEBDAV,
                        selectedWebDavPreset = detectProviderPresetId(payload.serverUrl),
                        serverUrl = payload.serverUrl,
                        webDavRemoteRoot = payload.remoteRoot,
                        username = payload.username,
                        webDavPassword = payload.providerPassword ?: setupForm.webDavPassword,
                        vaultId = payload.vaultId,
                    )
                }
            },
        )
    }

    if (showPairDeviceModal) {
        PairNewDeviceDialog(
            pairingInfo = state.pairingInfo,
            vaultId = state.status.vaultId,
            onGetPairingToken = onGetPairingToken,
            pairingBundle = state.pairingBundle,
            busy = state.busy,
            onCreatePairingBundle = onCreatePairingBundle,
            onConsumePairingBundle = { onConsumePairingBundle?.invoke() },
            onDismiss = { showPairDeviceModal = false },
        )
    }

    discoveredVaultsToResolve?.let { vaults ->
        val provider = pendingConnectProvider ?: setupForm.activeProviderConfig()
        MultiVaultSelectionDialog(
            vaults = vaults,
            allowCreateNew = setupForm.setupMode == "create",
            onDismiss = {
                discoveredVaultsToResolve = null
                pendingConnectProvider = null
            },
            onCreateNew = {
                discoveredVaultsToResolve = null
                pendingConnectProvider = null
                createVaultHelper(
                    provider,
                    null,
                    setupForm.selectedPresetScope,
                    setupForm.masterPassword,
                    setupForm.createRecoveryKey,
                    setupForm.scope,
                )
            },
            onJoinSelected = { selectedVaultId ->
                discoveredVaultsToResolve = null
                pendingConnectProvider = null
                if (setupForm.setupMode == "join") {
                    setupForm = setupForm.copy(vaultId = selectedVaultId)
                    val previewHandler = extendedActions.onPreviewJoin
                    if (previewHandler != null) {
                        pendingJoinPreviewTarget = Triple(provider, selectedVaultId, setupForm.scope)
                        previewHandler(provider, selectedVaultId, setupForm.masterPassword)
                    } else {
                        joinVaultHelper(provider, selectedVaultId, setupForm.masterPassword, setupForm.scope)
                    }
                } else {
                    joinVaultHelper(provider, selectedVaultId, setupForm.masterPassword, setupForm.scope)
                }
            },
        )
    }

    val activePreview = state.joinPreview
    val previewTarget = pendingJoinPreviewTarget
    if (activePreview != null && previewTarget != null) {
        JoinPreviewConfirmDialog(
            vaultId = previewTarget.second,
            preview = activePreview,
            busy = state.busy,
            onDismiss = {
                pendingJoinPreviewTarget = null
                extendedActions.onClearJoinPreview()
            },
            onConfirm = {
                val (provider, vId, scope) = previewTarget
                pendingJoinPreviewTarget = null
                extendedActions.onClearJoinPreview()
                joinVaultHelper(provider, vId, setupForm.masterPassword, scope)
            },
        )
    }

    if (state.requireRecoveryBackupConfirm && state.recoveryKey != null) {
        RecoveryKeyBackupDialog(
            recoveryKey = state.recoveryKey,
            onExport = onExportRecoveryKey,
            onAcknowledge = extendedActions.onAcknowledgeRecoveryBackup,
        )
    }

    if (showDisconnectConfirm) {
        DisconnectConfirmDialog(
            onDismiss = { showDisconnectConfirm = false },
            onConfirm = {
                showDisconnectConfirm = false
                onDisconnect()
            },
        )
    }
}
