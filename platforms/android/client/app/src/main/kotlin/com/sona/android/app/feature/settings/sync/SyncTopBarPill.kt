package com.sona.android.app.feature.settings.sync

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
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
import com.sona.android.app.ui.liquid.raisedSonaSurfaceColor
import com.sona.android.application.sync.SyncLifecycleState
import com.composables.icons.lucide.ArrowUp
import com.composables.icons.lucide.CircleAlert
import com.composables.icons.lucide.CirclePause
import com.composables.icons.lucide.Clock
import com.composables.icons.lucide.Cloud
import com.composables.icons.lucide.CloudOff
import com.composables.icons.lucide.Lock
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.RefreshCw
import com.composables.icons.lucide.Settings
import com.composables.icons.lucide.TriangleAlert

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
                imageVector = if (isPaused) Lucide.CirclePause else Lucide.Cloud,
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
                        imageVector = Lucide.TriangleAlert,
                        contentDescription = null,
                        modifier = Modifier.size(15.dp),
                    )
                    isLocked -> Icon(
                        imageVector = Lucide.Lock,
                        contentDescription = null,
                        modifier = Modifier.size(15.dp),
                    )
                    else -> Icon(
                        imageVector = Lucide.CircleAlert,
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
                        isError -> Lucide.CloudOff
                        isLocked -> Lucide.Lock
                        hasConflicts -> Lucide.TriangleAlert
                        else -> Lucide.RefreshCw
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
                val buttonPadding = PaddingValues(horizontal = 12.dp, vertical = 10.dp)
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
                            contentPadding = buttonPadding,
                            modifier = Modifier.weight(1f),
                        ) {
                            Icon(Lucide.RefreshCw, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(modifier = Modifier.width(6.dp))
                            Text(
                                text = stringResource(R.string.sync_now),
                                maxLines = 1,
                                softWrap = false,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    } else {
                        OutlinedButton(
                            onClick = dismissWithAnimation,
                            shape = RoundedCornerShape(16.dp),
                            contentPadding = buttonPadding,
                            modifier = Modifier.weight(1f),
                        ) {
                            Text(
                                text = stringResource(R.string.action_close),
                                maxLines = 1,
                                softWrap = false,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                    Button(
                        onClick = {
                            pendingAction = onOpenSyncSettings
                            dismissWithAnimation()
                        },
                        shape = RoundedCornerShape(16.dp),
                        contentPadding = buttonPadding,
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(Lucide.Settings, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(modifier = Modifier.width(6.dp))
                        Text(
                            text = stringResource(R.string.sync_open_settings_action),
                            maxLines = 1,
                            softWrap = false,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            },
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f, fill = false)
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                val tileColor = raisedSonaSurfaceColor()
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    SyncMetricTile(
                        icon = Lucide.Clock,
                        label = stringResource(R.string.sync_metric_last_sync),
                        value = formatFriendlySyncTime(status.lastSuccessAtEpochMillis, R.string.sync_never),
                        containerColor = tileColor,
                        modifier = Modifier.weight(1f),
                    )
                    SyncMetricTile(
                        icon = Lucide.ArrowUp,
                        label = stringResource(R.string.sync_metric_pending),
                        value = status.pendingOperationCount.toString(),
                        valueColor = if (status.pendingOperationCount > 0) {
                            MaterialTheme.colorScheme.primary
                        } else {
                            MaterialTheme.colorScheme.onSurface
                        },
                        containerColor = tileColor,
                        modifier = Modifier.weight(1f),
                    )
                }
                if (hasConflicts) {
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = MaterialTheme.colorScheme.tertiaryContainer.copy(alpha = 0.72f),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            modifier = Modifier.padding(12.dp),
                            verticalAlignment = Alignment.Top,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(
                                imageVector = Lucide.TriangleAlert,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.onTertiaryContainer,
                                modifier = Modifier
                                    .padding(top = 1.dp)
                                    .size(16.dp),
                            )
                            Text(
                                text = stringResource(R.string.sync_quick_conflicts_hint),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onTertiaryContainer,
                                modifier = Modifier.weight(1f),
                            )
                        }
                    }
                }
                if (lastErr != null) {
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.6f),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            modifier = Modifier.padding(12.dp),
                            verticalAlignment = Alignment.Top,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(
                                imageVector = Lucide.CircleAlert,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.error,
                                modifier = Modifier
                                    .padding(top = 1.dp)
                                    .size(16.dp),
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
                                modifier = Modifier.weight(1f),
                            )
                        }
                    }
                }
            }
        }
    }
}
