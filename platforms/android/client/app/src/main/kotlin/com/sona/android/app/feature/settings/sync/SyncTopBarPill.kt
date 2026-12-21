package com.sona.android.app.feature.settings.sync

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CloudDone
import androidx.compose.material.icons.rounded.CloudOff
import androidx.compose.material.icons.rounded.CloudSync
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.PauseCircleOutline
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.settings.SyncSettingsUiState
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.application.sync.SyncLifecycleState

@Composable
internal fun SyncTopBarPill(
    syncState: SyncSettingsUiState,
    onRunNow: () -> Unit,
    onOpenSyncSettings: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val status = syncState.status
    if (status.state == SyncLifecycleState.DISABLED) {
        return
    }

    var dialogVisible by remember { mutableStateOf(false) }

    val hasConflicts = status.conflictCount > 0
    val isSyncing = status.state == SyncLifecycleState.SYNCING
    val isError = status.state == SyncLifecycleState.ERROR
    val isLocked = status.state == SyncLifecycleState.LOCKED
    val isPaused = status.state == SyncLifecycleState.PAUSED
    val needsAttention = hasConflicts || isError || isLocked

    if (!needsAttention && !isSyncing) {
        IconButton(
            onClick = { dialogVisible = true },
            modifier = modifier,
        ) {
            Icon(
                imageVector = if (isPaused) Icons.Rounded.PauseCircleOutline else Icons.Rounded.CloudDone,
                contentDescription = stringResource(R.string.settings_sync_heading),
                tint = if (isPaused) {
                    MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.7f)
                } else {
                    MaterialTheme.colorScheme.onSurfaceVariant
                },
            )
        }
    } else {
        val containerColor = when {
            isError || isLocked -> MaterialTheme.colorScheme.errorContainer
            hasConflicts -> MaterialTheme.colorScheme.tertiaryContainer
            else -> MaterialTheme.colorScheme.secondaryContainer
        }
        val contentColor = when {
            isError || isLocked -> MaterialTheme.colorScheme.onErrorContainer
            hasConflicts -> MaterialTheme.colorScheme.onTertiaryContainer
            else -> MaterialTheme.colorScheme.onSecondaryContainer
        }
        Surface(
            onClick = { dialogVisible = true },
            shape = RoundedCornerShape(999.dp),
            color = containerColor,
            contentColor = contentColor,
            modifier = modifier.padding(end = 6.dp),
        ) {
            Row(
                modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                when {
                    isSyncing -> CircularProgressIndicator(
                        modifier = Modifier.size(14.dp),
                        strokeWidth = 2.dp,
                        color = contentColor,
                    )
                    hasConflicts -> Icon(
                        imageVector = Icons.Rounded.WarningAmber,
                        contentDescription = null,
                        modifier = Modifier.size(15.dp),
                    )
                    isLocked -> Icon(
                        imageVector = Icons.Rounded.Lock,
                        contentDescription = null,
                        modifier = Modifier.size(15.dp),
                    )
                    else -> Icon(
                        imageVector = Icons.Rounded.ErrorOutline,
                        contentDescription = null,
                        modifier = Modifier.size(15.dp),
                    )
                }
                Text(
                    text = when {
                        hasConflicts -> pluralStringResource(
                            R.plurals.sync_pill_conflicts_short,
                            status.conflictCount.toInt(),
                            status.conflictCount.toInt(),
                        )
                        isSyncing -> stringResource(R.string.sync_state_syncing)
                        isLocked -> stringResource(R.string.sync_state_locked)
                        else -> stringResource(R.string.sync_state_error)
                    },
                    style = MaterialTheme.typography.labelMedium,
                    fontWeight = FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }

    if (dialogVisible) {
        val lastErr = status.lastError
        val isAuthErr = lastErr != null && (
            lastErr.code.equals("provider_auth_error", ignoreCase = true) ||
                lastErr.code.contains("auth", ignoreCase = true) ||
                lastErr.message.contains("401", ignoreCase = true) ||
                lastErr.message.contains("403", ignoreCase = true)
            )
        val sheetTitle = if (hasConflicts) {
            pluralStringResource(
                R.plurals.sync_pill_conflicts_short,
                status.conflictCount.toInt(),
                status.conflictCount.toInt(),
            )
        } else {
            stringResource(status.state.labelRes())
        }
        var pendingAction by remember { mutableStateOf<(() -> Unit)?>(null) }
        SonaSnapSheet(
            onDismissRequest = {
                dialogVisible = false
                val action = pendingAction
                pendingAction = null
                action?.invoke()
            },
            title = sheetTitle,
            trailingAction = {
                Icon(
                    imageVector = when {
                        isError -> Icons.Rounded.CloudOff
                        isLocked -> Icons.Rounded.Lock
                        hasConflicts -> Icons.Rounded.WarningAmber
                        else -> Icons.Rounded.CloudSync
                    },
                    contentDescription = null,
                    tint = if (isError || isLocked) {
                        MaterialTheme.colorScheme.error
                    } else {
                        MaterialTheme.colorScheme.primary
                    },
                )
            },
            footer = { dismissWithAnimation ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    if (status.state != SyncLifecycleState.LOCKED && !isPaused) {
                        OutlinedButton(
                            onClick = {
                                pendingAction = onRunNow
                                dismissWithAnimation()
                            },
                            enabled = !syncState.busy && !isSyncing,
                            shape = RoundedCornerShape(16.dp),
                            modifier = Modifier.weight(1f),
                        ) {
                            Icon(Icons.Rounded.Refresh, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(modifier = Modifier.width(4.dp))
                            Text(stringResource(R.string.sync_now))
                        }
                    } else {
                        OutlinedButton(
                            onClick = dismissWithAnimation,
                            shape = RoundedCornerShape(16.dp),
                            modifier = Modifier.weight(1f),
                        ) {
                            Text(stringResource(R.string.action_close))
                        }
                    }
                    Button(
                        onClick = {
                            pendingAction = onOpenSyncSettings
                            dismissWithAnimation()
                        },
                        shape = RoundedCornerShape(16.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(Icons.Rounded.Settings, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(modifier = Modifier.width(6.dp))
                        Text(stringResource(R.string.sync_open_settings_action))
                    }
                }
            },
        ) {
            Text(
                text = stringResource(
                    R.string.sync_quick_status_summary,
                    formatFriendlySyncTime(status.lastSuccessAtEpochMillis, R.string.sync_never),
                    status.pendingOperationCount.toInt(),
                ),
                style = MaterialTheme.typography.bodyMedium,
            )
            if (hasConflicts) {
                Text(
                    text = stringResource(R.string.sync_quick_conflicts_hint),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.tertiary,
                )
            }
            if (lastErr != null) {
                Surface(
                    shape = RoundedCornerShape(14.dp),
                    color = MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.6f),
                    modifier = Modifier.fillMaxWidth(),
                ) {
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
                        modifier = Modifier.padding(12.dp),
                    )
                }
            }
        }
    }
}
