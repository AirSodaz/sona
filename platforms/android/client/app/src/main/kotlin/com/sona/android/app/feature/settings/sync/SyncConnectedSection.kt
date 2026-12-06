package com.sona.android.app.feature.settings.sync

import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.PowerManager
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Layers
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.QrCode
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Schedule
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material.icons.rounded.Storage
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.settings.SyncSettingsUiState
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.component.SonaSwitch
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.theme.LocalSonaSemanticColors
import com.sona.android.application.sync.SyncActivityOutcome
import com.sona.android.application.sync.SyncActivityTrigger
import com.sona.android.application.sync.SyncConflictResolution
import com.sona.android.application.sync.SyncDeviceRecord
import com.sona.android.application.sync.SyncLifecycleState
import com.sona.android.application.sync.SyncPolicy
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncProviderConfig
import com.sona.android.application.sync.SyncScopeConfig

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
internal fun SyncConnectedSection(
    state: SyncSettingsUiState,
    onRunNow: () -> Unit,
    onSetPaused: (Boolean) -> Unit,
    onLock: () -> Unit,
    onOpenPairDevice: () -> Unit,
    onChangePreset: (SyncPreset) -> Unit,
    onUpdateScope: (SyncScopeConfig) -> Unit = { scope ->
        onChangePreset(scope.matchedPreset() ?: SyncPreset.STANDARD)
    },
    onUpdateSyncPolicy: (SyncPolicy) -> Unit = {},
    onUpdateProviderConfig: (SyncProviderConfig) -> Unit = {},
    onRefreshDevices: () -> Unit = {},
    onRenameCurrentDevice: (String) -> Unit = {},
    onRemoveDevice: (String) -> Unit = {},
    onGenerateRecoveryKey: () -> Unit,
    onExportRecoveryKey: (String) -> Unit,
    onConsumeRecoveryKey: () -> Unit,
    onChangePassword: (String, String) -> Unit,
    onClearPasswordChangedSuccess: () -> Unit,
    onLoadConflict: (String) -> Unit,
    onResolveConflict: (String, SyncConflictResolution) -> Unit,
    onResolveAllConflicts: (SyncConflictResolution) -> Unit = {},
    onUpgradeCurrentVault: (String) -> Unit = {},
    onRequestDisconnect: () -> Unit,
) {
    val context = LocalContext.current
    val clipboard = remember(context) {
        context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
    }
    val keyExporter = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("text/plain"),
    ) { uri -> uri?.let { onExportRecoveryKey(it.toString()) } }

    val committedScope = remember(state.status.scope, state.status.preset) {
        state.status.scope ?: SyncScopeConfig.fromPreset(state.status.preset ?: SyncPreset.STANDARD)
    }
    var draftScope by remember(committedScope) { mutableStateOf(committedScope) }
    val hasPendingScopeChanges = draftScope != committedScope
    var securityExpanded by rememberSaveable(state.recoveryKey != null) {
        mutableStateOf(state.recoveryKey != null)
    }
    var devicesActivityExpanded by rememberSaveable { mutableStateOf(false) }
    var showEditStorageDialog by remember { mutableStateOf(false) }
    var showUpgradeVaultDialog by remember { mutableStateOf(false) }
    var upgradeSecretMode by rememberSaveable { mutableStateOf("password") }
    var upgradePasswordInput by remember { mutableStateOf("") }
    var showRenameDeviceDialog by remember { mutableStateOf(false) }
    var deviceToRevoke by remember { mutableStateOf<SyncDeviceRecord?>(null) }
    var isRecoveryKeyRevealed by remember { mutableStateOf(false) }
    var copiedRecoveryKey by remember { mutableStateOf(false) }

    var passwordChangeMode by remember { mutableStateOf("password") }
    var currentPasswordInput by remember { mutableStateOf("") }
    var nextPasswordInput by remember { mutableStateOf("") }
    var confirmPasswordInput by remember { mutableStateOf("") }
    var passwordError by remember { mutableStateOf<String?>(null) }

    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current
    val semanticColors = LocalSonaSemanticColors.current

    val isSyncing = state.status.state == SyncLifecycleState.SYNCING
    val isPaused = state.status.state == SyncLifecycleState.PAUSED
    val locationSummary = remember(state.pairingInfo) { pairingLocationSummary(state.pairingInfo) }
    val currentDevice = remember(state.devices) { state.devices.firstOrNull { it.isCurrentDevice } }
    val activeDevices = remember(state.devices) { state.devices.filter { it.revokedAtEpochMillis == null } }

    // NOTE: Wrap all top-level cards in a Column because SyncSettingsPane hosts
    // this section inside AnimatedContent (a Box-like container).
    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(20.dp),
    ) {
    // 1. Status Hero Card
    InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(horizontal = 18.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        val dotColor = when (state.status.state) {
                            SyncLifecycleState.IDLE -> semanticColors.statusIdle
                            SyncLifecycleState.SYNCING -> MaterialTheme.colorScheme.primary
                            SyncLifecycleState.PAUSED -> semanticColors.statusWarning
                            SyncLifecycleState.ERROR -> MaterialTheme.colorScheme.error
                            else -> MaterialTheme.colorScheme.outline
                        }
                        Surface(
                            modifier = Modifier.size(10.dp),
                            shape = CircleShape,
                            color = dotColor,
                        ) {}
                        Text(
                            text = stringResource(state.status.state.labelRes()),
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }

                    val vaultMeta = buildString {
                        state.status.vaultId?.let { append(it) }
                        if (!locationSummary.isNullOrBlank()) {
                            if (isNotEmpty()) append(" · ")
                            append(locationSummary)
                        }
                    }
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Surface(
                            shape = RoundedCornerShape(8.dp),
                            color = MaterialTheme.colorScheme.surfaceContainerHigh,
                        ) {
                            Text(
                                text = providerDisplayLabel(state.status.providerId),
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                                softWrap = false,
                                modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                            )
                        }
                        if (vaultMeta.isNotBlank()) {
                            Text(
                                text = vaultMeta,
                                style = MaterialTheme.typography.bodySmall,
                                fontFamily = FontFamily.Monospace,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f, fill = false),
                            )
                        }
                    }

                    currentDevice?.let { device ->
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Text(
                                text = device.displayName,
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.primary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            IconButton(
                                onClick = { showRenameDeviceDialog = true },
                                enabled = !state.busy && !isSyncing,
                                modifier = Modifier.size(24.dp),
                            ) {
                                Icon(
                                    Icons.Rounded.Edit,
                                    contentDescription = stringResource(R.string.sync_rename_device_title),
                                    modifier = Modifier.size(14.dp),
                                    tint = MaterialTheme.colorScheme.primary,
                                )
                            }
                        }
                    }
                }

                FilledTonalButton(
                    onClick = onOpenPairDevice,
                    enabled = !state.busy && !isSyncing,
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                ) {
                    Icon(Icons.Rounded.QrCode, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.width(6.dp))
                    Text(
                        text = stringResource(R.string.sync_pair_btn),
                        maxLines = 1,
                        softWrap = false,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            // 2x2 Metrics Grid
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    SyncMetricTile(
                        icon = Icons.Rounded.Schedule,
                        label = stringResource(R.string.sync_metric_last_sync),
                        value = formatFriendlySyncTime(state.status.lastSuccessAtEpochMillis, R.string.sync_never),
                        modifier = Modifier.weight(1f),
                    )
                    SyncMetricTile(
                        icon = Icons.Rounded.ArrowUpward,
                        label = stringResource(R.string.sync_metric_pending),
                        value = state.status.pendingOperationCount.toString(),
                        valueColor = if (state.status.pendingOperationCount > 0) {
                            MaterialTheme.colorScheme.primary
                        } else {
                            MaterialTheme.colorScheme.onSurface
                        },
                        modifier = Modifier.weight(1f),
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    SyncMetricTile(
                        icon = Icons.Rounded.Layers,
                        label = stringResource(R.string.sync_metric_scope),
                        value = committedScope.matchedPreset()?.let { stringResource(it.labelRes()) }
                            ?: if (state.status.scope != null) {
                                stringResource(R.string.sync_preset_custom)
                            } else {
                                "-"
                            },
                        modifier = Modifier.weight(1f),
                    )
                    SyncMetricTile(
                        icon = Icons.Rounded.WarningAmber,
                        label = stringResource(R.string.sync_metric_conflicts),
                        value = state.status.conflictCount.toString(),
                        valueColor = if (state.status.conflictCount > 0) {
                            MaterialTheme.colorScheme.tertiary
                        } else {
                            MaterialTheme.colorScheme.onSurface
                        },
                        modifier = Modifier.weight(1f),
                    )
                }

                if (state.status.state == SyncLifecycleState.ERROR && state.status.nextRetryAtEpochMillis != null) {
                    SyncMetricTile(
                        icon = Icons.Rounded.Refresh,
                        label = stringResource(R.string.sync_metric_next_retry),
                        value = formatFriendlySyncTime(state.status.nextRetryAtEpochMillis, R.string.sync_not_scheduled),
                        containerColor = MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.35f),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }

            state.status.lastError?.let { lastErr ->
                val msg = lastErr.message
                val isAuthErr = lastErr.code.equals("provider_auth_error", ignoreCase = true) ||
                    lastErr.code.contains("auth", ignoreCase = true) ||
                    lastErr.code.contains("unauthorized", ignoreCase = true) ||
                    msg.contains("401", ignoreCase = true) ||
                    msg.contains("403", ignoreCase = true) ||
                    msg.contains("unauthorized", ignoreCase = true) ||
                    msg.contains("forbidden", ignoreCase = true) ||
                    msg.contains("invalidaccesskeyid", ignoreCase = true) ||
                    msg.contains("signaturedoesnotmatch", ignoreCase = true) ||
                    msg.contains("accessdenied", ignoreCase = true) ||
                    msg.contains("authentication", ignoreCase = true)
                Surface(
                    shape = RoundedCornerShape(12.dp),
                    color = MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.45f),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(
                        modifier = Modifier.padding(10.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(
                                Icons.Rounded.ErrorOutline,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.error,
                                modifier = Modifier.size(16.dp),
                            )
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = lastErr.code,
                                    style = MaterialTheme.typography.labelMedium,
                                    fontWeight = FontWeight.SemiBold,
                                    color = MaterialTheme.colorScheme.error,
                                )
                                Text(
                                    text = if (isAuthErr) {
                                        stringResource(R.string.sync_auth_error_repair_hint)
                                    } else if (lastErr.code.equals("rate_limited", ignoreCase = true)) {
                                        stringResource(R.string.sync_rate_limit_hint)
                                    } else {
                                        lastErr.message
                                    },
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onErrorContainer,
                                )
                            }
                        }
                        if (isAuthErr) {
                            OutlinedButton(
                                onClick = { showEditStorageDialog = true },
                                enabled = !state.busy && !isSyncing,
                            ) {
                                Text(stringResource(R.string.sync_update_credentials_cta))
                            }
                        }
                    }
                }
            }

            if (state.status.upgradeAvailable) {
                Surface(
                    shape = RoundedCornerShape(12.dp),
                    color = MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.55f),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(
                        modifier = Modifier.padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = stringResource(R.string.sync_v4_upgrade_title),
                            style = MaterialTheme.typography.labelLarge,
                            fontWeight = FontWeight.SemiBold,
                            color = MaterialTheme.colorScheme.onSecondaryContainer,
                        )
                        Text(
                            text = stringResource(
                                R.string.sync_v4_upgrade_desc,
                                (state.status.protocolVersion ?: 3L).toInt(),
                            ),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSecondaryContainer,
                        )
                        FilledTonalButton(
                            onClick = {
                                upgradePasswordInput = ""
                                showUpgradeVaultDialog = true
                            },
                            enabled = !state.busy && !isSyncing,
                        ) {
                            Text(stringResource(R.string.sync_v4_upgrade_action))
                        }
                    }
                }
            }

            state.lastRunResult?.let { runResult ->
                val pulled = maxOf(runResult.appliedOperationCount, runResult.pulledSegmentCount)
                val pushed = maxOf(runResult.publishedOperationCount, runResult.pushedSegmentCount)
                Text(
                    text = stringResource(R.string.sync_last_transfer_value, pulled.toInt(), pushed.toInt()),
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(
                    onClick = onRunNow,
                    enabled = !state.busy && !isSyncing && !isPaused,
                    contentPadding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
                    modifier = Modifier.weight(1.15f),
                ) {
                    if (isSyncing) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(16.dp),
                            strokeWidth = 2.dp,
                            color = MaterialTheme.colorScheme.onPrimary,
                        )
                    } else {
                        Icon(Icons.Rounded.Sync, contentDescription = null, modifier = Modifier.size(16.dp))
                    }
                    Spacer(modifier = Modifier.width(5.dp))
                    Text(
                        text = stringResource(if (isSyncing) R.string.sync_state_syncing else R.string.sync_now),
                        maxLines = 1,
                        softWrap = false,
                        overflow = TextOverflow.Ellipsis,
                    )
                }

                FilledTonalButton(
                    onClick = { onSetPaused(!isPaused) },
                    enabled = !state.busy && !isSyncing,
                    contentPadding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
                    modifier = Modifier.weight(0.95f),
                ) {
                    Icon(
                        if (isPaused) Icons.Rounded.PlayArrow else Icons.Rounded.Pause,
                        contentDescription = null,
                        modifier = Modifier.size(16.dp),
                    )
                    Spacer(modifier = Modifier.width(4.dp))
                    Text(
                        text = stringResource(if (isPaused) R.string.sync_resume else R.string.sync_pause),
                        maxLines = 1,
                        softWrap = false,
                        overflow = TextOverflow.Ellipsis,
                    )
                }

                FilledTonalButton(
                    onClick = onLock,
                    enabled = !state.busy && !isSyncing,
                    contentPadding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
                    modifier = Modifier.weight(0.9f),
                ) {
                    Icon(Icons.Rounded.Lock, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.width(4.dp))
                    Text(
                        text = stringResource(R.string.sync_lock),
                        maxLines = 1,
                        softWrap = false,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }

    // 2. Storage & Sync Policy Card
    InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
        Column(modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 18.dp, vertical = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(Icons.Rounded.Storage, contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(20.dp))
                    Text(
                        text = stringResource(R.string.sync_policy_card_title),
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.primary,
                    )
                }
                OutlinedButton(
                    onClick = { showEditStorageDialog = true },
                    enabled = !state.busy && !isSyncing,
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                ) {
                    Text(stringResource(R.string.sync_edit_storage_title))
                }
            }

            if (state.providerUpdatedNotice) {
                Text(
                    text = stringResource(R.string.sync_provider_updated_notice),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.padding(horizontal = 18.dp, vertical = 4.dp),
                )
            }

            TwoLineItemDivider(startIndent = 18.dp)

            SingleLineSettingRow(
                headline = stringResource(R.string.sync_auto_sync_label),
                enabled = !state.busy,
                showDefaultTrailingChevron = false,
                onClick = {
                    onUpdateSyncPolicy(state.syncPolicy.copy(autoSyncEnabled = !state.syncPolicy.autoSyncEnabled))
                },
                trailingContent = {
                    SonaSwitch(
                        checked = state.syncPolicy.autoSyncEnabled,
                        onCheckedChange = null,
                        enabled = !state.busy,
                    )
                },
            )

            if (state.syncPolicy.autoSyncEnabled) {
                TwoLineItemDivider(startIndent = 18.dp)
                Column(
                    modifier = Modifier.padding(horizontal = 18.dp, vertical = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = stringResource(R.string.sync_interval_label),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        listOf(1L, 3L, 6L, 12L, 24L).forEach { hours ->
                            FilterChip(
                                selected = state.syncPolicy.periodicIntervalHours == hours,
                                onClick = {
                                    onUpdateSyncPolicy(state.syncPolicy.copy(periodicIntervalHours = hours))
                                },
                                enabled = !state.busy,
                                label = { Text(stringResource(R.string.sync_interval_hours_value, hours.toInt())) },
                            )
                        }
                    }
                }

                TwoLineItemDivider(startIndent = 18.dp)

                SingleLineSettingRow(
                    headline = stringResource(R.string.sync_wifi_only_label),
                    enabled = !state.busy,
                    showDefaultTrailingChevron = false,
                    onClick = {
                        onUpdateSyncPolicy(state.syncPolicy.copy(wifiOnly = !state.syncPolicy.wifiOnly))
                    },
                    trailingContent = {
                        SonaSwitch(
                            checked = state.syncPolicy.wifiOnly,
                            onCheckedChange = null,
                            enabled = !state.busy,
                        )
                    },
                )

                val powerManager = remember(context) {
                    context.getSystemService(Context.POWER_SERVICE) as? PowerManager
                }
                val isIgnoringBatteryOpt = remember(context, powerManager) {
                    powerManager?.isIgnoringBatteryOptimizations(context.packageName) ?: true
                }
                if (!isIgnoringBatteryOpt) {
                    TwoLineItemDivider(startIndent = 18.dp)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 18.dp, vertical = 12.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(
                            modifier = Modifier.weight(1f),
                            verticalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            Text(
                                text = stringResource(R.string.sync_battery_optimization_title),
                                style = MaterialTheme.typography.bodyMedium,
                                fontWeight = FontWeight.Medium,
                            )
                            Text(
                                text = stringResource(R.string.sync_battery_optimization_desc),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        OutlinedButton(
                            onClick = {
                                runCatching {
                                    context.startActivity(
                                        Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)
                                            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                                    )
                                }
                            },
                            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                        ) {
                            Text(stringResource(R.string.sync_battery_optimization_action))
                        }
                    }
                }
            }
        }
    }

    // 3. Sync Scope Card (4 Template Chips + Collapsible Granular Switches)
    InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(horizontal = 18.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = stringResource(R.string.sync_customize_modules_secrets),
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.primary,
            )

            SyncScopeMatrix(
                value = draftScope,
                collapsibleDetails = true,
                onChange = { draftScope = it },
                enabled = !state.busy && !isSyncing,
                hasPendingChanges = hasPendingScopeChanges,
                onApply = { onUpdateScope(draftScope) },
                onCancel = { draftScope = committedScope },
            )
        }
    }

    // 4. Devices & Activity Log Accordion
    LaunchedEffect(devicesActivityExpanded) {
        if (devicesActivityExpanded) {
            onRefreshDevices()
        }
    }

    SyncAccordionCard(
        title = stringResource(R.string.sync_devices_activity_title, activeDevices.size),
        expanded = devicesActivityExpanded,
        onToggleExpanded = { devicesActivityExpanded = !devicesActivityExpanded },
        leadingIcon = Icons.Rounded.Devices,
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(R.string.sync_registered_devices_header),
                style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.Medium,
            )
            TextButton(onClick = onRefreshDevices, enabled = !state.busy) {
                Icon(Icons.Rounded.Refresh, contentDescription = null, modifier = Modifier.size(16.dp))
                Spacer(modifier = Modifier.width(4.dp))
                Text(stringResource(R.string.sync_refresh_action))
            }
        }

        if (activeDevices.isEmpty()) {
            Text(
                text = stringResource(R.string.sync_no_devices_yet),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        } else {
            Column(modifier = Modifier.fillMaxWidth()) {
                activeDevices.forEachIndexed { idx, dev ->
                    if (idx > 0) {
                        TwoLineItemDivider(startIndent = 0.dp)
                    }
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Text(
                                    text = dev.displayName,
                                    style = MaterialTheme.typography.bodyMedium,
                                    fontWeight = FontWeight.Medium,
                                )
                                if (dev.isCurrentDevice) {
                                    Surface(
                                        shape = RoundedCornerShape(6.dp),
                                        color = MaterialTheme.colorScheme.primaryContainer,
                                    ) {
                                        Text(
                                            text = stringResource(R.string.sync_this_device_badge),
                                            style = MaterialTheme.typography.labelSmall,
                                            color = MaterialTheme.colorScheme.onPrimaryContainer,
                                            modifier = Modifier.padding(horizontal = 6.dp, vertical = 1.dp),
                                        )
                                    }
                                }
                            }
                            Text(
                                text = "${dev.platform.name} · ${formatFriendlySyncTime(dev.lastSyncedAtEpochMillis, R.string.sync_never)}",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        if (dev.isCurrentDevice) {
                            IconButton(
                                onClick = { showRenameDeviceDialog = true },
                                enabled = !state.busy,
                            ) {
                                Icon(Icons.Rounded.Edit, contentDescription = stringResource(R.string.sync_rename_device_title))
                            }
                        } else {
                            TextButton(
                                onClick = { deviceToRevoke = dev },
                                enabled = !state.busy,
                                colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error),
                            ) {
                                Icon(Icons.Rounded.DeleteOutline, contentDescription = null, modifier = Modifier.size(16.dp))
                                Spacer(modifier = Modifier.width(2.dp))
                                Text(stringResource(R.string.sync_remove_device_action))
                            }
                        }
                    }
                }
            }
        }

        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))

        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Icon(Icons.Rounded.History, contentDescription = null, modifier = Modifier.size(16.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(
                text = stringResource(R.string.sync_activity_log_header),
                style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.Medium,
            )
        }

        if (state.activityLogs.isEmpty()) {
            Text(
                text = stringResource(R.string.sync_no_activity_yet),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        } else {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                state.activityLogs.take(15).forEach { entry ->
                    val outcomeLabel = stringResource(
                        when (entry.outcome) {
                            SyncActivityOutcome.SUCCESS -> R.string.sync_activity_outcome_success
                            SyncActivityOutcome.PARTIAL -> R.string.sync_activity_outcome_partial
                            SyncActivityOutcome.ERROR -> R.string.sync_activity_outcome_error
                        },
                    )
                    val triggerLabel = stringResource(
                        when (entry.trigger) {
                            SyncActivityTrigger.MANUAL -> R.string.sync_activity_trigger_manual
                            SyncActivityTrigger.AUTO -> R.string.sync_activity_trigger_auto
                            SyncActivityTrigger.LOCAL_CHANGE -> R.string.sync_activity_trigger_local
                            SyncActivityTrigger.FOREGROUND -> R.string.sync_activity_trigger_foreground
                            SyncActivityTrigger.INITIAL_JOIN -> R.string.sync_activity_trigger_join
                        },
                    )
                    Surface(
                        shape = RoundedCornerShape(10.dp),
                        color = MaterialTheme.colorScheme.surfaceContainerHigh,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(
                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 8.dp),
                            verticalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Text(
                                    text = "$outcomeLabel · $triggerLabel",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = if (entry.outcome == SyncActivityOutcome.ERROR) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface,
                                    fontWeight = FontWeight.Medium,
                                )
                                Text(
                                    text = formatFriendlySyncTime(entry.timestampEpochMillis, R.string.sync_never),
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            Text(
                                text = entry.errorMessage ?: "↓${maxOf(entry.appliedCount, entry.pulledCount)} · ↑${maxOf(entry.publishedCount, entry.pushedCount)} · ${entry.durationMillis}ms",
                                style = MaterialTheme.typography.bodySmall,
                                color = if (entry.errorMessage != null) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }
        }
    }

    // 3. Vault Security & Recovery Accordion
    SyncAccordionCard(
        title = stringResource(R.string.sync_security_title),
        expanded = securityExpanded,
        onToggleExpanded = { securityExpanded = !securityExpanded },
        leadingIcon = Icons.Rounded.Shield,
    ) {
        Text(
            text = stringResource(R.string.sync_recovery_key_manage_title),
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.Medium,
        )

        OutlinedButton(
            onClick = {
                isRecoveryKeyRevealed = false
                copiedRecoveryKey = false
                onGenerateRecoveryKey()
            },
            enabled = !state.busy && !isSyncing,
        ) {
            Text(stringResource(R.string.sync_generate_recovery_key))
        }

        state.recoveryKey?.let { key ->
            Surface(
                modifier = Modifier.fillMaxWidth(),
                shape = SonaCardDefaults.SubGroupShape,
                color = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.25f),
                border = BorderStroke(1.dp, MaterialTheme.colorScheme.primary.copy(alpha = 0.3f)),
            ) {
                Column(
                    modifier = Modifier.padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = stringResource(R.string.sync_active_recovery_key),
                            style = MaterialTheme.typography.labelMedium,
                            fontWeight = FontWeight.SemiBold,
                        )
                        IconButton(
                            onClick = onConsumeRecoveryKey,
                            modifier = Modifier.size(28.dp),
                        ) {
                            Icon(
                                Icons.Rounded.Close,
                                contentDescription = stringResource(R.string.action_dismiss),
                                modifier = Modifier.size(16.dp),
                            )
                        }
                    }
                    Text(
                        text = if (isRecoveryKeyRevealed) {
                            key
                        } else {
                            "••••••••••••••••••••••••"
                        },
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontFamily.Monospace,
                    )
                    Text(
                        text = stringResource(R.string.sync_recovery_key_save_warning),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        OutlinedButton(onClick = { isRecoveryKeyRevealed = !isRecoveryKeyRevealed }) {
                            Icon(
                                if (isRecoveryKeyRevealed) Icons.Rounded.VisibilityOff else Icons.Rounded.Visibility,
                                contentDescription = null,
                                modifier = Modifier.size(16.dp),
                            )
                            Spacer(modifier = Modifier.width(4.dp))
                            Text(stringResource(if (isRecoveryKeyRevealed) R.string.sync_hide_key else R.string.sync_view_key))
                        }
                        OutlinedButton(
                            onClick = {
                                copyToClipboard(clipboard, "Sona Recovery Key", key, sensitive = true)
                                copiedRecoveryKey = true
                            },
                        ) {
                            Icon(
                                if (copiedRecoveryKey) Icons.Rounded.Check else Icons.Rounded.ContentCopy,
                                contentDescription = null,
                                modifier = Modifier.size(16.dp),
                            )
                            Spacer(modifier = Modifier.width(4.dp))
                            Text(stringResource(if (copiedRecoveryKey) R.string.sync_copied else R.string.action_copy))
                        }
                        OutlinedButton(onClick = { keyExporter.launch("sona-recovery-key.txt") }) {
                            Icon(Icons.Rounded.Download, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(modifier = Modifier.width(4.dp))
                            Text(stringResource(R.string.action_export))
                        }
                    }
                }
            }
        }

        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))

        Text(
            text = stringResource(R.string.sync_change_master_password),
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.Medium,
        )

        SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
            SegmentedButton(
                selected = passwordChangeMode == "password",
                onClick = { passwordChangeMode = "password" },
                enabled = !state.busy && !isSyncing,
                shape = SegmentedButtonDefaults.itemShape(index = 0, count = 2),
                contentPadding = SyncSegmentedButtonContentPadding,
                icon = {},
            ) {
                SyncSegmentedButtonLabel(stringResource(R.string.sync_change_password_mode_current))
            }
            SegmentedButton(
                selected = passwordChangeMode == "recovery",
                onClick = { passwordChangeMode = "recovery" },
                enabled = !state.busy && !isSyncing,
                shape = SegmentedButtonDefaults.itemShape(index = 1, count = 2),
                contentPadding = SyncSegmentedButtonContentPadding,
                icon = {},
            ) {
                SyncSegmentedButtonLabel(stringResource(R.string.sync_change_password_mode_recovery))
            }
        }

        val canUpdatePassword = currentPasswordInput.isNotBlank() &&
            nextPasswordInput.isNotBlank() &&
            confirmPasswordInput.isNotBlank() &&
            !state.busy &&
            !isSyncing

        LaunchedEffect(state.passwordChangedSuccess) {
            if (state.passwordChangedSuccess) {
                currentPasswordInput = ""
                nextPasswordInput = ""
                confirmPasswordInput = ""
                passwordError = null
            }
        }

        val mismatchMessage = stringResource(R.string.sync_password_mismatch)
        val submitPasswordChange = {
            if (nextPasswordInput != confirmPasswordInput) {
                passwordError = mismatchMessage
            } else {
                passwordError = null
                onChangePassword(currentPasswordInput, nextPasswordInput)
            }
        }

        SecretField(
            value = currentPasswordInput,
            onChange = {
                currentPasswordInput = it
                passwordError = null
                onClearPasswordChangedSuccess()
            },
            labelRes = if (passwordChangeMode == "password") R.string.sync_current_master_password else R.string.sync_recovery_key,
            enabled = !state.busy && !isSyncing,
            monospace = passwordChangeMode == "recovery",
            imeAction = ImeAction.Next,
            keyboardActions = KeyboardActions(
                onNext = { focusManager.moveFocus(FocusDirection.Down) },
            ),
        )

        SecretField(
            value = nextPasswordInput,
            onChange = {
                nextPasswordInput = it
                passwordError = null
                onClearPasswordChangedSuccess()
            },
            labelRes = R.string.sync_new_master_password,
            enabled = !state.busy && !isSyncing,
            imeAction = ImeAction.Next,
            keyboardActions = KeyboardActions(
                onNext = { focusManager.moveFocus(FocusDirection.Down) },
            ),
        )

        SecretField(
            value = confirmPasswordInput,
            onChange = {
                confirmPasswordInput = it
                passwordError = null
                onClearPasswordChangedSuccess()
            },
            labelRes = R.string.sync_confirm_new_password,
            enabled = !state.busy && !isSyncing,
            imeAction = ImeAction.Done,
            keyboardActions = KeyboardActions(
                onDone = {
                    keyboardController?.hide()
                    focusManager.clearFocus()
                    if (canUpdatePassword) submitPasswordChange()
                },
            ),
        )

        passwordError?.let { err ->
            Text(text = err, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
        }
        if (state.passwordChangedSuccess) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(
                    Icons.Rounded.CheckCircle,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(16.dp),
                )
                Text(
                    text = stringResource(R.string.sync_password_changed_success),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.primary,
                )
            }
        }

        Surface(
            shape = RoundedCornerShape(10.dp),
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier.padding(horizontal = 10.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.Top,
            ) {
                Icon(
                    Icons.Rounded.Info,
                    contentDescription = null,
                    modifier = Modifier.size(16.dp),
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    text = stringResource(R.string.sync_change_password_multidevice_note),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }

        OutlinedButton(
            onClick = submitPasswordChange,
            enabled = canUpdatePassword,
        ) {
            Text(stringResource(R.string.sync_change_master_password))
        }
    }

    // Conflict Center Accordion
    SyncConflictCenterSection(
        conflicts = state.conflicts,
        conflictDetail = state.conflictDetail,
        busy = state.busy || isSyncing,
        onLoadConflict = onLoadConflict,
        onResolveConflict = onResolveConflict,
        onResolveAllConflicts = onResolveAllConflicts,
    )

    // 5. Danger Zone
    InsetGroupedCard(
        modifier = Modifier.fillMaxWidth(),
        containerColor = MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.35f),
        elevation = 0.dp,
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 18.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                text = stringResource(R.string.sync_danger_zone),
                style = MaterialTheme.typography.titleMedium,
                color = MaterialTheme.colorScheme.error,
                fontWeight = FontWeight.SemiBold,
            )
            Text(
                text = stringResource(R.string.sync_disconnect_warning),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            OutlinedButton(
                onClick = onRequestDisconnect,
                enabled = !state.busy && !isSyncing,
                colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error),
            ) {
                Text(stringResource(R.string.sync_disconnect))
            }
        }
    }
    }

    if (showEditStorageDialog) {
        EditStorageProviderDialog(
            pairingInfo = state.pairingInfo,
            busy = state.busy,
            errorMessage = state.error,
            onDismiss = { showEditStorageDialog = false },
            onSave = onUpdateProviderConfig,
        )
    }

    if (showRenameDeviceDialog) {
        var nameDraft by remember(currentDevice?.displayName) {
            mutableStateOf(currentDevice?.displayName.orEmpty())
        }
        AlertDialog(
            onDismissRequest = { showRenameDeviceDialog = false },
            title = { Text(stringResource(R.string.sync_rename_device_title)) },
            text = {
                OutlinedTextField(
                    value = nameDraft,
                    onValueChange = { nameDraft = it },
                    label = { Text(stringResource(R.string.sync_device_name_label)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            },
            confirmButton = {
                Button(
                    onClick = {
                        val trimmed = nameDraft.trim()
                        if (trimmed.isNotEmpty()) {
                            onRenameCurrentDevice(trimmed)
                            showRenameDeviceDialog = false
                        }
                    },
                    enabled = nameDraft.trim().isNotEmpty() && !state.busy,
                ) {
                    Text(stringResource(R.string.action_save))
                }
            },
            dismissButton = {
                TextButton(onClick = { showRenameDeviceDialog = false }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }

    if (showUpgradeVaultDialog) {
        AlertDialog(
            onDismissRequest = { showUpgradeVaultDialog = false },
            title = { Text(stringResource(R.string.sync_v4_upgrade_title)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(
                        text = stringResource(R.string.sync_v4_upgrade_confirm_desc),
                        style = MaterialTheme.typography.bodySmall,
                    )
                    SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                        SegmentedButton(
                            selected = upgradeSecretMode == "password",
                            onClick = { upgradeSecretMode = "password" },
                            enabled = !state.busy,
                            shape = SegmentedButtonDefaults.itemShape(index = 0, count = 2),
                            contentPadding = SyncSegmentedButtonContentPadding,
                            icon = {},
                        ) {
                            SyncSegmentedButtonLabel(stringResource(R.string.sync_use_master_password))
                        }
                        SegmentedButton(
                            selected = upgradeSecretMode == "recovery",
                            onClick = { upgradeSecretMode = "recovery" },
                            enabled = !state.busy,
                            shape = SegmentedButtonDefaults.itemShape(index = 1, count = 2),
                            contentPadding = SyncSegmentedButtonContentPadding,
                            icon = {},
                        ) {
                            SyncSegmentedButtonLabel(stringResource(R.string.sync_recovery_key))
                        }
                    }
                    SecretField(
                        value = upgradePasswordInput,
                        onChange = { upgradePasswordInput = it },
                        labelRes = if (upgradeSecretMode == "recovery") R.string.sync_recovery_key else R.string.sync_master_password,
                        enabled = !state.busy,
                        monospace = upgradeSecretMode == "recovery",
                        imeAction = ImeAction.Done,
                    )
                }
            },
            confirmButton = {
                Button(
                    onClick = {
                        if (upgradePasswordInput.isNotEmpty()) {
                            val pwd = upgradePasswordInput
                            showUpgradeVaultDialog = false
                            onUpgradeCurrentVault(pwd)
                        }
                    },
                    enabled = upgradePasswordInput.isNotEmpty() && !state.busy,
                ) {
                    Text(stringResource(R.string.sync_v4_upgrade_action))
                }
            },
            dismissButton = {
                TextButton(onClick = { showUpgradeVaultDialog = false }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }

    deviceToRevoke?.let { dev ->
        AlertDialog(
            onDismissRequest = { deviceToRevoke = null },
            title = { Text(stringResource(R.string.sync_remove_device_action)) },
            text = { Text(stringResource(R.string.sync_remove_device_confirm, dev.displayName)) },
            confirmButton = {
                Button(
                    onClick = {
                        deviceToRevoke = null
                        onRemoveDevice(dev.deviceId)
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error),
                ) {
                    Text(stringResource(R.string.sync_remove_device_action))
                }
            },
            dismissButton = {
                TextButton(onClick = { deviceToRevoke = null }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }
}
