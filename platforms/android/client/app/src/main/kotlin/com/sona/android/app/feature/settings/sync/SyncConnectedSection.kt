package com.sona.android.app.feature.settings.sync

import android.content.ClipboardManager
import android.content.Context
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
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Layers
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.QrCode
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Schedule
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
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
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.theme.LocalSonaSemanticColors
import com.sona.android.application.sync.SyncConflictResolution
import com.sona.android.application.sync.SyncLifecycleState
import com.sona.android.application.sync.SyncPreset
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
    onGenerateRecoveryKey: () -> Unit,
    onExportRecoveryKey: (String) -> Unit,
    onConsumeRecoveryKey: () -> Unit,
    onChangePassword: (String, String) -> Unit,
    onClearPasswordChangedSuccess: () -> Unit,
    onLoadConflict: (String) -> Unit,
    onResolveConflict: (String, SyncConflictResolution) -> Unit,
    onRequestDisconnect: () -> Unit,
) {
    val context = LocalContext.current
    val clipboard = remember(context) {
        context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
    }
    val keyExporter = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("text/plain"),
    ) { uri -> uri?.let { onExportRecoveryKey(it.toString()) } }

    var pendingShrinkPreset by remember { mutableStateOf<SyncPreset?>(null) }
    val committedScope = remember(state.status.scope, state.status.preset) {
        state.status.scope ?: SyncScopeConfig.fromPreset(state.status.preset ?: SyncPreset.STANDARD)
    }
    var draftScope by remember(committedScope) { mutableStateOf(committedScope) }
    val hasPendingScopeChanges = draftScope != committedScope
    var securityExpanded by rememberSaveable(state.recoveryKey != null) {
        mutableStateOf(state.recoveryKey != null)
    }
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
                Surface(
                    shape = RoundedCornerShape(12.dp),
                    color = MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.45f),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(
                        modifier = Modifier.padding(10.dp),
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
                                text = lastErr.message,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onErrorContainer,
                            )
                        }
                    }
                }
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

    // 2. Granular Sync Scope Matrix (Non-Destructive Per-Device Control)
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
                onChange = { draftScope = it },
                enabled = !state.busy && !isSyncing,
                hasPendingChanges = hasPendingScopeChanges,
                onApply = { onUpdateScope(draftScope) },
                onCancel = { draftScope = committedScope },
            )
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
                            formatPartiallyMaskedKey(key)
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

        OutlinedButton(
            onClick = submitPasswordChange,
            enabled = canUpdatePassword,
        ) {
            Text(stringResource(R.string.sync_change_master_password))
        }
    }

    // 4. Conflict Center Accordion
    SyncConflictCenterSection(
        conflicts = state.conflicts,
        conflictDetail = state.conflictDetail,
        busy = state.busy || isSyncing,
        onLoadConflict = onLoadConflict,
        onResolveConflict = onResolveConflict,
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

    pendingShrinkPreset?.let { targetPreset ->
        ShrinkPresetConfirmDialog(
            targetPreset = targetPreset,
            onDismiss = { pendingShrinkPreset = null },
            onConfirm = {
                pendingShrinkPreset = null
                onChangePreset(targetPreset)
            },
        )
    }
}
