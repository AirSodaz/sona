package com.sona.android.app.feature.settings.sync

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SonaSettingsBadge
import com.sona.android.app.ui.liquid.SonaConfirmSheet
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.app.ui.liquid.raisedSonaSurfaceColor
import com.sona.android.application.sync.SyncConflict
import com.sona.android.application.sync.SyncConflictDetail
import com.sona.android.application.sync.SyncConflictResolution
import org.json.JSONArray
import org.json.JSONObject
import org.json.JSONTokener
import com.composables.icons.lucide.CircleCheck
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.TriangleAlert

/**
 * Compact settings row opening the Conflict Center [SonaSnapSheet] drawer.
 */
@Composable
internal fun SyncConflictCenterEntryRow(
    conflicts: List<SyncConflict>,
    conflictDetail: SyncConflictDetail?,
    busy: Boolean,
    onLoadConflict: (String) -> Unit,
    onResolveConflict: (String, SyncConflictResolution) -> Unit,
    onResolveAllConflicts: ((SyncConflictResolution) -> Unit)? = null,
) {
    var sheetOpen by rememberSaveable { mutableStateOf(false) }

    SingleLineSettingRow(
        headline = stringResource(R.string.sync_conflict_center_title, conflicts.size),
        trailingValue = if (conflicts.isEmpty()) stringResource(R.string.sync_no_conflicts) else "${conflicts.size}",
        leadingContent = {
            SonaSettingsBadge(
                icon = if (conflicts.isEmpty()) Lucide.CircleCheck else Lucide.TriangleAlert,
                tint = if (conflicts.isEmpty()) {
                    MaterialTheme.colorScheme.onSurfaceVariant
                } else {
                    MaterialTheme.colorScheme.tertiary
                },
            )
        },
        onClick = { sheetOpen = true },
    )

    if (sheetOpen) {
        SyncConflictCenterSheet(
            conflicts = conflicts,
            conflictDetail = conflictDetail,
            busy = busy,
            onLoadConflict = onLoadConflict,
            onResolveConflict = onResolveConflict,
            onResolveAllConflicts = onResolveAllConflicts,
            onDismiss = { sheetOpen = false },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun SyncConflictCenterSheet(
    conflicts: List<SyncConflict>,
    conflictDetail: SyncConflictDetail?,
    busy: Boolean,
    onLoadConflict: (String) -> Unit,
    onResolveConflict: (String, SyncConflictResolution) -> Unit,
    onResolveAllConflicts: ((SyncConflictResolution) -> Unit)? = null,
    onDismiss: () -> Unit,
) {
    var pendingBatchResolution by remember { mutableStateOf<SyncConflictResolution?>(null) }

    LaunchedEffect(conflicts) {
        if (conflicts.isNotEmpty() && (conflictDetail == null || conflicts.none { it.id == conflictDetail.summary.id })) {
            onLoadConflict(conflicts.first().id)
        }
    }

    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = stringResource(R.string.sync_conflict_center_title, conflicts.size),
    ) {
        if (conflicts.isEmpty()) {
            InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                Text(
                    text = stringResource(R.string.sync_no_conflicts),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 14.dp),
                )
            }
        } else {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f, fill = false)
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                if (conflicts.size > 1 && onResolveAllConflicts != null) {
                    InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                        Column(
                            modifier = Modifier.padding(14.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(
                                text = stringResource(R.string.sync_batch_resolve_label),
                                style = MaterialTheme.typography.labelMedium,
                                fontWeight = FontWeight.SemiBold,
                            )
                            FlowRow(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                OutlinedButton(
                                    onClick = { pendingBatchResolution = SyncConflictResolution.KEEP_CURRENT },
                                    enabled = !busy,
                                ) {
                                    Text(stringResource(R.string.sync_keep_all_current))
                                }
                                OutlinedButton(
                                    onClick = { pendingBatchResolution = SyncConflictResolution.USE_CONFLICTING },
                                    enabled = !busy,
                                ) {
                                    Text(stringResource(R.string.sync_use_all_remote))
                                }
                            }
                        }
                    }
                }

                conflicts.forEach { conflict ->
                    val detail = conflictDetail?.takeIf { it.summary.id == conflict.id }
                    InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                        Column(
                            modifier = Modifier.padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(
                                        text = conflict.entityTitle?.takeIf { it.isNotBlank() } ?: conflict.entityId,
                                        style = MaterialTheme.typography.titleSmall,
                                        fontWeight = FontWeight.SemiBold,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Text(
                                        text = buildString {
                                            append(conflict.entityKind)
                                            conflict.field?.let { append(" · ").append(stringResource(R.string.sync_diff_field_label, it)) }
                                        },
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                                if (detail == null) {
                                    TextButton(
                                        onClick = { onLoadConflict(conflict.id) },
                                        enabled = !busy,
                                    ) {
                                        Text(stringResource(R.string.sync_inspect_conflict))
                                    }
                                }
                            }

                            if (detail != null) {
                                val emptyLabel = stringResource(R.string.sync_diff_empty_value)
                                val currentFormatted = remember(detail.current.valueJson, detail.current.kind, emptyLabel) {
                                    formatOperationDiffPreview(detail.current.kind, detail.current.valueJson, emptyLabel)
                                }
                                val remoteFormatted = remember(detail.conflicting.valueJson, detail.conflicting.kind, emptyLabel) {
                                    formatOperationDiffPreview(detail.conflicting.kind, detail.conflicting.valueJson, emptyLabel)
                                }

                                Surface(
                                    shape = RoundedCornerShape(12.dp),
                                    color = raisedSonaSurfaceColor(),
                                    modifier = Modifier.fillMaxWidth(),
                                ) {
                                    Column(
                                        modifier = Modifier.padding(12.dp),
                                        verticalArrangement = Arrangement.spacedBy(8.dp),
                                    ) {
                                        Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                                            Text(
                                                text = "${stringResource(R.string.sync_diff_current_version)} · ${detail.currentDeviceName ?: detail.current.sourceDeviceId}",
                                                style = MaterialTheme.typography.labelMedium,
                                                fontWeight = FontWeight.SemiBold,
                                                color = MaterialTheme.colorScheme.primary,
                                            )
                                            Text(
                                                text = currentFormatted,
                                                style = MaterialTheme.typography.bodySmall,
                                                fontFamily = FontFamily.Monospace,
                                                color = MaterialTheme.colorScheme.onSurface,
                                            )
                                        }
                                        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))
                                        Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                                            Text(
                                                text = "${stringResource(R.string.sync_diff_remote_version)} · ${detail.conflictingDeviceName ?: detail.conflicting.sourceDeviceId}",
                                                style = MaterialTheme.typography.labelMedium,
                                                fontWeight = FontWeight.SemiBold,
                                                color = MaterialTheme.colorScheme.tertiary,
                                            )
                                            Text(
                                                text = remoteFormatted,
                                                style = MaterialTheme.typography.bodySmall,
                                                fontFamily = FontFamily.Monospace,
                                                color = MaterialTheme.colorScheme.onSurface,
                                            )
                                        }
                                    }
                                }
                            }

                            FlowRow(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                OutlinedButton(
                                    onClick = { onResolveConflict(conflict.id, SyncConflictResolution.KEEP_CURRENT) },
                                    enabled = !busy,
                                ) {
                                    Text(stringResource(R.string.sync_keep_current))
                                }
                                OutlinedButton(
                                    onClick = { onResolveConflict(conflict.id, SyncConflictResolution.USE_CONFLICTING) },
                                    enabled = !busy,
                                ) {
                                    Text(stringResource(R.string.sync_use_remote))
                                }
                                if ((conflict.entityKind.equals("HISTORY_TRANSCRIPT", ignoreCase = true) &&
                                        !conflict.field.equals("segmentOrder", ignoreCase = true)) ||
                                    conflict.entityKind.equals("TRANSCRIPT_SEGMENT", ignoreCase = true)
                                ) {
                                    OutlinedButton(
                                        onClick = { onResolveConflict(conflict.id, SyncConflictResolution.KEEP_BOTH) },
                                        enabled = !busy,
                                    ) {
                                        Text(stringResource(R.string.sync_keep_both))
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    pendingBatchResolution?.let { resolution ->
        val isLocal = resolution == SyncConflictResolution.KEEP_CURRENT
        SonaConfirmSheet(
            title = stringResource(R.string.sync_batch_resolve_label),
            message = stringResource(
                if (isLocal) R.string.sync_keep_all_current else R.string.sync_use_all_remote,
            ),
            confirmText = stringResource(if (isLocal) R.string.sync_keep_all_current else R.string.sync_use_all_remote),
            onConfirm = {
                pendingBatchResolution = null
                onResolveAllConflicts?.invoke(resolution)
            },
            onDismiss = { pendingBatchResolution = null },
        )
    }
}

private fun formatOperationDiffPreview(
    kind: String,
    valueJson: String?,
    emptyLabel: String,
): String {
    if (kind == "DELETE_ENTITY" || valueJson.isNullOrBlank()) {
        return emptyLabel
    }
    return runCatching {
        val elem = JSONTokener(valueJson).nextValue()
        formatJsonPreview(elem, emptyLabel)
    }.getOrElse { valueJson.take(400) }
}

private fun formatJsonPreview(element: Any?, emptyLabel: String): String = when (element) {
    null, JSONObject.NULL -> emptyLabel
    is String -> element.takeIf { it.isNotBlank() } ?: emptyLabel
    is Boolean, is Number -> element.toString()
    is JSONArray -> {
        if (element.length() == 0) {
            emptyLabel
        } else {
            val count = minOf(6, element.length())
            val lines = (0 until count).map { index ->
                val item = element.opt(index)
                if (item is JSONObject) {
                    val text = item.optString("text", "")
                    val speaker = item.optString("speaker", "")
                    when {
                        speaker.isNotBlank() && text.isNotBlank() -> "[$speaker] $text"
                        text.isNotBlank() -> "${index + 1}. $text"
                        else -> item.toString()
                    }
                } else {
                    "${index + 1}. ${item ?: ""}"
                }
            }
            lines.joinToString("\n") + if (element.length() > 6) "\n… (+${element.length() - 6})" else ""
        }
    }
    is JSONObject -> {
        val segments = element.optJSONArray("segments")
        if (segments != null) {
            formatJsonPreview(segments, emptyLabel)
        } else {
            val keys = mutableListOf<String>()
            val iter = element.keys()
            while (iter.hasNext() && keys.size < 8) {
                keys.add(iter.next())
            }
            if (keys.isEmpty()) {
                emptyLabel
            } else {
                keys.joinToString("\n") { k ->
                    val v = element.opt(k)
                    "$k: ${v ?: emptyLabel}"
                }
            }
        }
    }
    else -> element.toString()
}
