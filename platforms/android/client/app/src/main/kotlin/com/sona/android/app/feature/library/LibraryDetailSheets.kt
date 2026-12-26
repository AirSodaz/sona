package com.sona.android.app.feature.library

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.settings.labelRes
import com.sona.android.app.ui.component.SingleLineSwitchRow
import com.sona.android.app.ui.liquid.LiquidChip
import com.sona.android.app.ui.liquid.LiquidSegmentedControl
import com.sona.android.app.ui.liquid.SonaFormSheet
import com.sona.android.app.ui.liquid.SonaLiquidSheetDefaults
import com.sona.android.app.ui.liquid.SonaSheetOptionCard
import com.sona.android.app.ui.liquid.SonaSheetOptionDefaults
import com.sona.android.app.ui.liquid.SonaSheetSectionLabel
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.app.ui.liquid.SonaTagTone
import com.sona.android.app.ui.liquid.SonaTonalTag
import com.sona.android.app.ui.liquid.raisedSonaSurfaceColor
import com.sona.android.application.data.TranscriptExportFormat
import com.sona.android.application.data.TranscriptExportMode
import com.sona.android.application.library.HistoryItem
import com.sona.android.application.library.HistoryItemStatus
import com.sona.android.application.library.ProjectRecord
import com.sona.android.application.library.TranscriptDiffStatus
import com.sona.android.application.library.TranscriptSnapshot
import com.sona.android.application.library.TranscriptSnapshotReason
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.settings.ReadingLineSpacing
import com.sona.android.application.settings.ReadingPreferences
import com.sona.android.application.settings.ReadingTextSize
import com.sona.android.application.settings.TranscriptDisplayMode
import com.composables.icons.lucide.BookmarkPlus
import com.composables.icons.lucide.Clock
import com.composables.icons.lucide.Copy
import com.composables.icons.lucide.Download
import com.composables.icons.lucide.FolderOpen
import com.composables.icons.lucide.History
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Pencil
import com.composables.icons.lucide.Pin
import com.composables.icons.lucide.PinOff
import com.composables.icons.lucide.Plus
import com.composables.icons.lucide.Replace
import com.composables.icons.lucide.Trash2
import com.composables.icons.lucide.RotateCcw
import com.composables.icons.lucide.Share2
import com.composables.icons.lucide.Users

@Composable
internal fun DetailMoreActionsSheet(
    item: HistoryItem?,
    isTranscriptReady: Boolean,
    isTranscriptLoaded: Boolean,
    operationInProgress: Boolean,
    editorDirty: Boolean,
    retranscribeRunning: Boolean = false,
    canEditTranscript: Boolean = false,
    onEditTranscript: (() -> Unit)? = null,
    onEditTitle: () -> Unit,
    onCopyFullTranscript: () -> Unit = {},
    onShareTranscript: () -> Unit = {},
    onExport: () -> Unit,
    onExportAudio: () -> Unit,
    onExportSummary: (() -> Unit)?,
    onOpenProjects: () -> Unit,
    onOpenSnapshots: () -> Unit,
    onReviewSpeakers: (() -> Unit)?,
    onPreviewReplacements: (() -> Unit)?,
    onRetranscribeCurrent: () -> Unit,
    onDismiss: () -> Unit,
) {
    var pendingAfterDismiss by remember { mutableStateOf<(() -> Unit)?>(null) }
    val actionsReady = pendingAfterDismiss == null
    SonaSnapSheet(
        onDismissRequest = {
            val followUp = pendingAfterDismiss
            pendingAfterDismiss = null
            onDismiss()
            followUp?.invoke()
        },
        title = stringResource(R.string.action_more_options),
        bodyHorizontalPadding = 0.dp,
    ) { dismissWithAnimation ->
        val dispatchAfterDismiss: (() -> Unit) -> Unit = { action ->
            if (pendingAfterDismiss == null) {
                pendingAfterDismiss = action
                dismissWithAnimation()
            }
        }
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(
                    horizontal = SonaLiquidSheetDefaults.ContentHorizontalPadding,
                    vertical = 4.dp,
                ),
            verticalArrangement = Arrangement.spacedBy(SonaSheetOptionDefaults.ItemSpacing),
        ) {
            if (canEditTranscript && onEditTranscript != null) {
                DetailActionRow(
                    icon = Lucide.Pencil,
                    label = stringResource(R.string.transcript_edit),
                    enabled = actionsReady && isTranscriptReady && !operationInProgress,
                    onClick = { dispatchAfterDismiss(onEditTranscript) },
                )
            }
            DetailActionRow(
                icon = Lucide.Pencil,
                label = stringResource(R.string.history_edit_title),
                enabled = actionsReady && item != null && !operationInProgress,
                onClick = { dispatchAfterDismiss(onEditTitle) },
            )
            DetailActionRow(
                icon = Lucide.Copy,
                label = stringResource(R.string.transcript_copy_all),
                enabled = actionsReady && isTranscriptReady && !operationInProgress,
                onClick = { dispatchAfterDismiss(onCopyFullTranscript) },
            )
            DetailActionRow(
                icon = Lucide.Share2,
                label = stringResource(R.string.transcript_share_all),
                enabled = actionsReady && isTranscriptReady && !operationInProgress,
                onClick = { dispatchAfterDismiss(onShareTranscript) },
            )
            DetailActionRow(
                icon = Lucide.Download,
                label = stringResource(R.string.history_export_transcript),
                enabled = actionsReady && isTranscriptReady && !operationInProgress,
                onClick = { dispatchAfterDismiss(onExport) },
            )
            if (item?.audioAvailable == true && item.status == HistoryItemStatus.COMPLETE) {
                DetailActionRow(
                    icon = Lucide.Download,
                    label = stringResource(R.string.history_export_audio),
                    enabled = actionsReady && !operationInProgress && isTranscriptLoaded,
                    onClick = { dispatchAfterDismiss(onExportAudio) },
                )
            }
            if (onExportSummary != null) {
                DetailActionRow(
                    icon = Lucide.Download,
                    label = stringResource(R.string.history_export_summary),
                    enabled = actionsReady && !operationInProgress,
                    onClick = { dispatchAfterDismiss(onExportSummary) },
                )
            }
            DetailActionRow(
                icon = Lucide.FolderOpen,
                label = stringResource(R.string.history_projects),
                enabled = actionsReady && item != null && !operationInProgress,
                onClick = { dispatchAfterDismiss(onOpenProjects) },
            )
            DetailActionRow(
                icon = Lucide.History,
                label = stringResource(R.string.history_snapshots),
                enabled = actionsReady,
                onClick = { dispatchAfterDismiss(onOpenSnapshots) },
            )
            if (onReviewSpeakers != null) {
                DetailActionRow(
                    icon = Lucide.Users,
                    label = stringResource(R.string.speaker_review),
                    enabled = actionsReady,
                    onClick = { dispatchAfterDismiss(onReviewSpeakers) },
                )
            }
            if (onPreviewReplacements != null) {
                DetailActionRow(
                    icon = Lucide.Replace,
                    label = stringResource(R.string.history_apply_dictionary),
                    enabled = actionsReady && isTranscriptReady && !operationInProgress,
                    onClick = { dispatchAfterDismiss(onPreviewReplacements) },
                )
            }
            if (item != null &&
                item.audioAvailable &&
                item.status == HistoryItemStatus.COMPLETE &&
                item.deletedAtEpochMillis == null
            ) {
                DetailActionRow(
                    icon = Lucide.RotateCcw,
                    label = stringResource(R.string.retranscribe_title),
                    enabled = actionsReady && !editorDirty && !retranscribeRunning && !operationInProgress,
                    onClick = { dispatchAfterDismiss(onRetranscribeCurrent) },
                )
            }
        }
    }
}

@Composable
private fun DetailActionRow(
    icon: ImageVector,
    label: String,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    SonaSheetOptionCard(
        title = label,
        selected = false,
        selectableRole = false,
        enabled = enabled,
        leadingContent = {
            Icon(
                imageVector = icon,
                contentDescription = null,
                tint = if (enabled) {
                    MaterialTheme.colorScheme.primary
                } else {
                    MaterialTheme.colorScheme.onSurface.copy(alpha = 0.38f)
                },
                modifier = Modifier.size(20.dp),
            )
        },
        onClick = onClick,
    )
}

@Composable
internal fun DetailProjectPickerSheet(
    selectedProjectId: String?,
    projects: List<ProjectRecord>,
    enabled: Boolean,
    onSelectProject: (String?) -> Unit,
    onCreateProject: () -> Unit,
    onDismiss: () -> Unit,
) {
    val entries = listOf<ProjectRecord?>(null) + projects

    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = stringResource(R.string.history_projects),
        bodyHorizontalPadding = 0.dp,
        footer = { dismissWithAnimation ->
            FilledTonalButton(
                onClick = {
                    dismissWithAnimation()
                    onCreateProject()
                },
                enabled = enabled,
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Icon(Lucide.Plus, contentDescription = null, modifier = Modifier.size(18.dp))
                Spacer(modifier = Modifier.width(6.dp))
                Text(stringResource(R.string.history_create_project))
            }
        },
    ) { dismissWithAnimation ->
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .selectableGroup()
                .padding(
                    horizontal = SonaLiquidSheetDefaults.ContentHorizontalPadding,
                    vertical = 4.dp,
                ),
            verticalArrangement = Arrangement.spacedBy(SonaSheetOptionDefaults.ItemSpacing),
        ) {
            entries.forEach { project ->
                val projectId = project?.id
                val label = project?.name ?: stringResource(R.string.history_scope_inbox)
                val selected = selectedProjectId == projectId
                SonaSheetOptionCard(
                    title = label,
                    selected = selected,
                    enabled = enabled,
                    leadingContent = project?.let { { ProjectVisual(it) } },
                    onClick = {
                        if (!selected) {
                            onSelectProject(projectId)
                        }
                        dismissWithAnimation()
                    },
                )
            }
        }
    }
}

@Composable
internal fun DetailSnapshotsSheet(
    snapshots: List<TranscriptSnapshot>,
    canCreateSnapshot: Boolean = false,
    canManageSnapshots: Boolean = true,
    busy: Boolean = false,
    failed: Boolean = false,
    onSelectSnapshot: (String) -> Unit,
    onCreateSnapshot: (String?) -> Unit = {},
    onTogglePin: (TranscriptSnapshot) -> Unit = {},
    onUpdateLabel: (String, String?) -> Unit = { _, _ -> },
    onDeleteSnapshot: (String) -> Unit = {},
    onDismiss: () -> Unit,
) {
    var createDialogOpen by remember { mutableStateOf(false) }
    var createLabelInput by remember { mutableStateOf("") }
    var renameTarget by remember { mutableStateOf<TranscriptSnapshot?>(null) }
    var renameInput by remember { mutableStateOf("") }
    var deleteTarget by remember { mutableStateOf<TranscriptSnapshot?>(null) }

    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = stringResource(R.string.history_snapshots),
        bodyHorizontalPadding = 0.dp,
    ) { dismissWithAnimation ->
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(
                    horizontal = SonaLiquidSheetDefaults.ContentHorizontalPadding,
                    vertical = 4.dp,
                ),
            verticalArrangement = Arrangement.spacedBy(SonaSheetOptionDefaults.ItemSpacing),
        ) {
            if (failed) {
                Text(
                    text = stringResource(R.string.history_operation_failed),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.error,
                )
            }

            if (canCreateSnapshot) {
                FilledTonalButton(
                    onClick = {
                        createLabelInput = ""
                        createDialogOpen = true
                    },
                    enabled = !busy,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(
                        imageVector = Lucide.BookmarkPlus,
                        contentDescription = null,
                        modifier = Modifier.size(16.dp),
                    )
                    Spacer(Modifier.width(6.dp))
                    Text(stringResource(R.string.history_snapshot_create))
                }
            }

            if (snapshots.isEmpty()) {
                Text(
                    text = stringResource(R.string.history_snapshot_empty),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(vertical = 8.dp),
                )
            } else {
                snapshots.forEach { snapshot ->
                    val isInitial = snapshot.reason == TranscriptSnapshotReason.INITIAL
                    val reasonText = stringResource(snapshot.reason.labelRes())
                    val customLabel = snapshot.label?.trim()?.takeIf(String::isNotEmpty)
                    val title = customLabel ?: reasonText
                    val subtitleParts = buildList {
                        if (customLabel != null) add(reasonText)
                        add(formatLibraryTimestamp(snapshot.createdAtEpochMillis))
                        add(
                            pluralStringResource(
                                R.plurals.history_snapshot_segment_count,
                                snapshot.segmentCount.toInt(),
                                snapshot.segmentCount.toInt(),
                            ),
                        )
                    }
                    Surface(
                        onClick = {
                            dismissWithAnimation()
                            onSelectSnapshot(snapshot.id)
                        },
                        enabled = !busy,
                        shape = RoundedCornerShape(18.dp),
                        color = raisedSonaSurfaceColor(),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(start = 16.dp, top = 12.dp, bottom = 12.dp, end = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Column(
                                modifier = Modifier.weight(1f),
                                verticalArrangement = Arrangement.spacedBy(3.dp),
                            ) {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    Text(
                                        text = title,
                                        style = MaterialTheme.typography.bodyLarge,
                                        fontWeight = FontWeight.Medium,
                                        color = MaterialTheme.colorScheme.onSurface,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                        modifier = Modifier.weight(1f, fill = false),
                                    )
                                    if (snapshot.matchesCurrent) {
                                        SonaTonalTag(
                                            text = stringResource(R.string.history_snapshot_current),
                                            tone = SonaTagTone.Primary,
                                        )
                                    }
                                    if (snapshot.pinned) {
                                        Icon(
                                            imageVector = Lucide.Pin,
                                            contentDescription = stringResource(R.string.history_snapshot_pinned),
                                            tint = MaterialTheme.colorScheme.primary,
                                            modifier = Modifier.size(14.dp),
                                        )
                                    }
                                }
                                Text(
                                    text = subtitleParts.joinToString(" · "),
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            if (canManageSnapshots) {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    if (!isInitial) {
                                        IconButton(
                                            onClick = { onTogglePin(snapshot) },
                                            enabled = !busy,
                                        ) {
                                            Icon(
                                                imageVector = if (snapshot.pinned) Lucide.PinOff else Lucide.Pin,
                                                contentDescription = stringResource(
                                                    if (snapshot.pinned) R.string.history_snapshot_unpin
                                                    else R.string.history_snapshot_pin,
                                                ),
                                                modifier = Modifier.size(18.dp),
                                            )
                                        }
                                    }
                                    IconButton(
                                        onClick = {
                                            renameInput = snapshot.label.orEmpty()
                                            renameTarget = snapshot
                                        },
                                        enabled = !busy,
                                    ) {
                                        Icon(
                                            imageVector = Lucide.Pencil,
                                            contentDescription = stringResource(R.string.history_snapshot_rename),
                                            modifier = Modifier.size(18.dp),
                                        )
                                    }
                                    if (!isInitial) {
                                        IconButton(
                                            onClick = { deleteTarget = snapshot },
                                            enabled = !busy,
                                        ) {
                                            Icon(
                                                imageVector = Lucide.Trash2,
                                                contentDescription = stringResource(R.string.history_snapshot_delete),
                                                tint = MaterialTheme.colorScheme.error,
                                                modifier = Modifier.size(18.dp),
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if (createDialogOpen) {
        AlertDialog(
            onDismissRequest = { createDialogOpen = false },
            title = { Text(stringResource(R.string.history_snapshot_create)) },
            text = {
                OutlinedTextField(
                    value = createLabelInput,
                    onValueChange = { if (it.length <= 120) createLabelInput = it },
                    placeholder = { Text(stringResource(R.string.history_snapshot_label_placeholder)) },
                    singleLine = true,
                    shape = RoundedCornerShape(14.dp),
                    modifier = Modifier.fillMaxWidth(),
                )
            },
            confirmButton = {
                TextButton(
                    enabled = !busy,
                    onClick = {
                        createDialogOpen = false
                        onCreateSnapshot(createLabelInput.trim().takeIf(String::isNotEmpty))
                    },
                ) {
                    Text(stringResource(R.string.history_snapshot_save))
                }
            },
            dismissButton = {
                TextButton(onClick = { createDialogOpen = false }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }

    renameTarget?.let { target ->
        AlertDialog(
            onDismissRequest = { renameTarget = null },
            title = { Text(stringResource(R.string.history_snapshot_rename)) },
            text = {
                OutlinedTextField(
                    value = renameInput,
                    onValueChange = { if (it.length <= 120) renameInput = it },
                    placeholder = { Text(stringResource(R.string.history_snapshot_label_placeholder)) },
                    singleLine = true,
                    shape = RoundedCornerShape(14.dp),
                    modifier = Modifier.fillMaxWidth(),
                )
            },
            confirmButton = {
                TextButton(
                    enabled = !busy,
                    onClick = {
                        val id = target.id
                        val nextLabel = renameInput.trim().takeIf(String::isNotEmpty)
                        renameTarget = null
                        onUpdateLabel(id, nextLabel)
                    },
                ) {
                    Text(stringResource(R.string.history_snapshot_save))
                }
            },
            dismissButton = {
                TextButton(onClick = { renameTarget = null }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }

    deleteTarget?.let { target ->
        AlertDialog(
            onDismissRequest = { deleteTarget = null },
            title = { Text(stringResource(R.string.history_snapshot_delete)) },
            text = { Text(stringResource(R.string.history_snapshot_delete_confirm)) },
            confirmButton = {
                TextButton(
                    enabled = !busy,
                    onClick = {
                        val id = target.id
                        deleteTarget = null
                        onDeleteSnapshot(id)
                    },
                ) {
                    Text(
                        text = stringResource(R.string.action_delete),
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            },
            dismissButton = {
                TextButton(onClick = { deleteTarget = null }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }
}

@Composable
internal fun DetailSnapshotPreviewSheet(
    preview: TranscriptChangePreview,
    canRestore: Boolean,
    busy: Boolean,
    failed: Boolean,
    onRestore: (Set<String>?) -> Unit,
    readingPreferences: ReadingPreferences,
    onDismiss: () -> Unit,
) {
    val snapshot = preview.sourceSnapshot
    val replacing = snapshot == null
    var compare by remember(preview) { mutableStateOf(replacing || preview.changes.isNotEmpty()) }
    var selected by remember(preview) { mutableStateOf(emptySet<String>()) }
    var confirming by remember(preview) { mutableStateOf(false) }
    val restoreLabel = when {
        replacing && compare -> stringResource(R.string.history_replace_rows, selected.size)
        replacing -> stringResource(R.string.history_replace_all)
        compare -> stringResource(R.string.history_restore_rows, selected.size)
        else -> stringResource(R.string.history_restore_all)
    }
    val canSubmit = canRestore && !busy && (!compare || selected.isNotEmpty()) && preview.changes.isNotEmpty()
    val snapshotDisplayName = snapshot?.label?.trim()?.takeIf(String::isNotEmpty)
        ?: snapshot?.reason?.let { stringResource(it.labelRes()) }
    SonaSnapSheet(
        onDismissRequest = onDismiss,
        dismissible = !busy,
        title = if (snapshotDisplayName == null) stringResource(R.string.history_apply_dictionary)
            else stringResource(R.string.history_snapshot_title, snapshotDisplayName),
        footer = {
            if (failed) Text(stringResource(R.string.history_operation_failed), color = MaterialTheme.colorScheme.error)
            Button(
                enabled = canSubmit,
                onClick = { confirming = true },
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(restoreLabel)
            }
        },
    ) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            TextButton(onClick = { compare = !compare }, enabled = !busy) {
                Text(if (compare) stringResource(if (replacing) R.string.history_replacement_preview else R.string.history_snapshot_preview)
                    else stringResource(R.string.history_snapshot_changes, preview.changes.size))
            }
            if (compare && preview.changes.isNotEmpty()) {
                val all = selected.size == preview.changes.size
                TextButton(onClick = {
                    selected = if (all) emptySet() else preview.changes.mapTo(mutableSetOf()) { it.id }
                }, enabled = !busy) {
                    Text(stringResource(if (all) R.string.history_clear_selection else R.string.history_select_all))
                }
            }
        }
        if (compare) {
            LazyColumn(
                modifier = Modifier.fillMaxWidth().weight(1f, fill = false),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                if (preview.changes.isEmpty()) item {
                    Text(if (replacing) stringResource(R.string.history_no_replacements)
                        else stringResource(R.string.history_snapshot_changes, 0))
                }
                items(preview.changes, key = { it.id }) { row ->
                    val checked = row.id in selected
                    Row(Modifier.fillMaxWidth().toggleable(checked, enabled = !busy, role = Role.Checkbox) {
                        selected = if (it) selected + row.id else selected - row.id
                    }) {
                        Checkbox(checked = checked, onCheckedChange = null, modifier = Modifier.padding(10.dp))
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            val (statusRes, tone) = when (row.status) {
                                TranscriptDiffStatus.MODIFIED -> R.string.history_diff_modified to SonaTagTone.Primary
                                TranscriptDiffStatus.ADDED -> R.string.history_diff_added to SonaTagTone.Secondary
                                TranscriptDiffStatus.REMOVED -> R.string.history_diff_removed to SonaTagTone.Error
                                TranscriptDiffStatus.UNCHANGED -> return@items
                            }
                            SonaTonalTag(text = stringResource(statusRes), tone = tone)
                            row.current?.let { SnapshotSegment(R.string.history_diff_current, it) }
                            row.snapshot?.let { SnapshotSegment(if (replacing) R.string.history_after_replacement else R.string.history_diff_snapshot, it) }
                        }
                    }
                }
            }
        } else {
            androidx.compose.foundation.layout.Box(Modifier.fillMaxWidth().weight(1f, fill = false)) {
                TranscriptStream(segments = preview.proposed, readingPreferences = readingPreferences)
            }
        }
    }
    if (confirming) {
        AlertDialog(
            onDismissRequest = { confirming = false },
            title = { Text(restoreLabel) },
            text = {
                Text(
                    stringResource(
                        if (replacing) R.string.history_replace_confirm
                        else R.string.history_snapshot_confirm,
                    ),
                )
            },
            confirmButton = {
                TextButton(enabled = canSubmit, onClick = {
                    confirming = false
                    onRestore(if (compare) selected else null)
                }) { Text(if (replacing) restoreLabel else stringResource(R.string.history_restore)) }
            },
            dismissButton = {
                TextButton(onClick = { confirming = false }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }
}

@Composable
private fun SnapshotSegment(@androidx.annotation.StringRes label: Int, segment: TranscriptSegment) {
    val time = formatMediaTime((segment.startSeconds * 1000).toLong())
    val heading = listOfNotNull(stringResource(label), time, segment.speaker?.label).joinToString(" · ")
    Text(heading, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    Text(segment.text, style = MaterialTheme.typography.bodyMedium)
    segment.translation?.takeIf(String::isNotBlank)?.let { Text(it, style = MaterialTheme.typography.bodySmall) }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun DetailExportSheet(
    title: String = stringResource(R.string.history_export_transcript),
    format: TranscriptExportFormat,
    mode: TranscriptExportMode,
    enabled: Boolean,
    onFormatChanged: (TranscriptExportFormat) -> Unit,
    onModeChanged: (TranscriptExportMode) -> Unit,
    onDismiss: () -> Unit,
    onExport: () -> Unit,
) {
    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = title,
        footer = { dismissWithAnimation ->
            Button(
                enabled = enabled,
                onClick = {
                    dismissWithAnimation()
                    onExport()
                },
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(R.string.action_export))
            }
        },
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            SonaSheetSectionLabel(title = stringResource(R.string.history_export_format))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                TranscriptExportFormat.entries.forEach { value ->
                    LiquidChip(
                        label = value.name.lowercase(),
                        selected = format == value,
                        onClick = { onFormatChanged(value) },
                        role = Role.RadioButton,
                    )
                }
            }

            SonaSheetSectionLabel(title = stringResource(R.string.history_export_content))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                TranscriptExportMode.entries.forEach { value ->
                    LiquidChip(
                        label = stringResource(
                            when (value) {
                                TranscriptExportMode.ORIGINAL -> R.string.history_export_original
                                TranscriptExportMode.TRANSLATION -> R.string.history_export_translation
                                TranscriptExportMode.BILINGUAL -> R.string.history_export_bilingual
                            },
                        ),
                        selected = mode == value,
                        onClick = { onModeChanged(value) },
                        role = Role.RadioButton,
                    )
                }
            }
        }
    }
}

@Composable
internal fun DetailTitleFormSheet(
    value: String,
    onValueChange: (String) -> Unit,
    confirmEnabled: Boolean,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    SonaFormSheet(
        title = stringResource(R.string.history_edit_title),
        value = value,
        onValueChange = onValueChange,
        confirmText = stringResource(R.string.action_save),
        confirmEnabled = confirmEnabled,
        onConfirm = onConfirm,
        onDismiss = onDismiss,
    )
}

@Composable
internal fun DetailUnsavedChangesDialog(
    editor: TranscriptEditorUiState,
    onSave: () -> Unit,
    onDiscard: () -> Unit,
    onCancel: () -> Unit,
) {
    val exitErrorMessage = when (editor.error) {
        TranscriptEditorError.INVALID_EDIT -> stringResource(R.string.transcript_edit_invalid)
        TranscriptEditorError.SAVE_FAILED -> stringResource(R.string.transcript_edit_save_failed)
        TranscriptEditorError.STALE_TRANSCRIPT -> stringResource(R.string.transcript_edit_conflict)
        null -> null
    }
    SonaSnapSheet(
        onDismissRequest = onCancel,
        title = stringResource(R.string.transcript_unsaved_title),
        footer = { dismissWithAnimation ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TextButton(
                    enabled = !editor.saving,
                    onClick = onDiscard,
                ) {
                    Text(stringResource(R.string.action_discard), color = MaterialTheme.colorScheme.error)
                }
                Spacer(Modifier.weight(1f))
                OutlinedButton(
                    onClick = dismissWithAnimation,
                    shape = RoundedCornerShape(16.dp),
                ) {
                    Text(stringResource(R.string.action_cancel))
                }
                Button(
                    enabled = !editor.saving && editor.error != TranscriptEditorError.STALE_TRANSCRIPT,
                    onClick = onSave,
                    shape = RoundedCornerShape(16.dp),
                ) {
                    Text(stringResource(R.string.action_save))
                }
            }
        },
    ) {
        Text(
            text = stringResource(R.string.transcript_unsaved_body),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        if (exitErrorMessage != null) {
            Text(
                text = exitErrorMessage,
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
}

@Composable
internal fun DetailLlmNotConfiguredDialog(
    onConfigure: () -> Unit,
    onCancel: () -> Unit,
) {
    var pendingConfigure by remember { mutableStateOf(false) }
    SonaSnapSheet(
        onDismissRequest = {
            if (pendingConfigure) {
                pendingConfigure = false
                onConfigure()
            } else {
                onCancel()
            }
        },
        title = stringResource(R.string.llm_not_configured),
        footer = { dismissWithAnimation ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                OutlinedButton(
                    onClick = dismissWithAnimation,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(R.string.action_cancel))
                }
                Button(
                    onClick = {
                        pendingConfigure = true
                        dismissWithAnimation()
                    },
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(R.string.action_configure))
                }
            }
        },
    ) {
        Text(
            text = stringResource(R.string.llm_configure_prompt),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
internal fun DetailReadingSettingsSheet(
    preferences: ReadingPreferences,
    hasTranslations: Boolean,
    wordCount: Int,
    controlsEnabled: Boolean = true,
    onUpdatePreferences: ((ReadingPreferences) -> ReadingPreferences) -> Unit,
    onDismiss: () -> Unit,
) {
    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = stringResource(R.string.reading_settings_title),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            SonaSheetSectionLabel(title = stringResource(R.string.reading_text_size_label))
            LiquidSegmentedControl(
                items = ReadingTextSize.entries,
                selectedItem = preferences.textSize,
                onItemSelected = { size ->
                    onUpdatePreferences { it.copy(textSize = size) }
                },
                labelProvider = { stringResource(it.labelRes()) },
                enabled = controlsEnabled,
                modifier = Modifier.fillMaxWidth(),
            )

            SonaSheetSectionLabel(title = stringResource(R.string.reading_line_spacing_label))
            LiquidSegmentedControl(
                items = ReadingLineSpacing.entries,
                selectedItem = preferences.lineSpacing,
                onItemSelected = { spacing ->
                    onUpdatePreferences { it.copy(lineSpacing = spacing) }
                },
                labelProvider = { stringResource(it.labelRes()) },
                enabled = controlsEnabled,
                modifier = Modifier.fillMaxWidth(),
            )

            SingleLineSwitchRow(
                headline = stringResource(R.string.reading_show_timestamps_label),
                checked = preferences.showTimestamps,
                onCheckedChange = { show ->
                    onUpdatePreferences { it.copy(showTimestamps = show) }
                },
                enabled = controlsEnabled,
            )

            SonaSheetSectionLabel(title = stringResource(R.string.reading_display_mode_label))
            LiquidSegmentedControl(
                items = TranscriptDisplayMode.entries,
                selectedItem = if (hasTranslations) preferences.displayMode else TranscriptDisplayMode.ORIGINAL,
                onItemSelected = { mode ->
                    onUpdatePreferences { it.copy(displayMode = mode) }
                },
                labelProvider = { stringResource(it.labelRes()) },
                enabled = controlsEnabled && hasTranslations,
                modifier = Modifier.fillMaxWidth(),
            )
            if (!hasTranslations) {
                Text(
                    text = stringResource(R.string.reading_display_mode_no_translation_hint),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            if (wordCount > 0) {
                Text(
                    text = pluralStringResource(R.plurals.reading_word_count, wordCount, wordCount),
                    style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
internal fun DetailSegmentActionsSheet(
    segment: TranscriptSegment,
    hasAudio: Boolean,
    canEdit: Boolean,
    onCopyPlain: () -> Unit,
    onCopyWithTimestamp: () -> Unit,
    onShare: () -> Unit,
    onPlayFromHere: () -> Unit,
    onSetSpeaker: (() -> Unit)?,
    onEditSegment: () -> Unit,
    onDismiss: () -> Unit,
) {
    var pendingAfterDismiss by remember { mutableStateOf<(() -> Unit)?>(null) }
    val actionsReady = pendingAfterDismiss == null
    SonaSnapSheet(
        onDismissRequest = {
            val followUp = pendingAfterDismiss
            pendingAfterDismiss = null
            onDismiss()
            followUp?.invoke()
        },
        title = stringResource(R.string.segment_actions_title),
    ) { dismissWithAnimation ->
        val dispatchAfterDismiss: (() -> Unit) -> Unit = { action ->
            if (pendingAfterDismiss == null) {
                pendingAfterDismiss = action
                dismissWithAnimation()
            }
        }
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                SonaTonalTag(
                    text = formatMediaTime((segment.startSeconds * 1_000).toLong()),
                    tone = SonaTagTone.Primary,
                    tabularNumbers = true,
                )
                segment.speaker?.label?.trim()?.takeIf(String::isNotEmpty)?.let { speaker ->
                    SonaTonalTag(
                        text = speaker,
                        tone = SonaTagTone.Secondary,
                    )
                }
            }

            Surface(
                shape = RoundedCornerShape(16.dp),
                color = raisedSonaSurfaceColor(),
                modifier = Modifier.fillMaxWidth(),
            ) {
                SelectionContainer {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        if (segment.text.isNotBlank()) {
                            Text(
                                text = segment.text,
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurface,
                            )
                        }
                        segment.translation?.takeIf(String::isNotBlank)?.let { translation ->
                            Text(
                                text = translation,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }

            DetailActionRow(
                icon = Lucide.Copy,
                label = stringResource(R.string.segment_copy),
                enabled = actionsReady,
                onClick = { dispatchAfterDismiss(onCopyPlain) },
            )
            DetailActionRow(
                icon = Lucide.Clock,
                label = stringResource(R.string.segment_copy_with_timestamp),
                enabled = actionsReady,
                onClick = { dispatchAfterDismiss(onCopyWithTimestamp) },
            )
            DetailActionRow(
                icon = Lucide.Share2,
                label = stringResource(R.string.segment_share),
                enabled = actionsReady,
                onClick = { dispatchAfterDismiss(onShare) },
            )
            if (hasAudio) {
                DetailActionRow(
                    icon = Icons.Rounded.PlayArrow,
                    label = stringResource(R.string.segment_play_from_here),
                    enabled = actionsReady,
                    onClick = { dispatchAfterDismiss(onPlayFromHere) },
                )
            }
            if (onSetSpeaker != null) {
                DetailActionRow(
                    icon = Lucide.Users,
                    label = stringResource(R.string.speaker_set),
                    enabled = actionsReady,
                    onClick = { dispatchAfterDismiss(onSetSpeaker) },
                )
            }
            if (canEdit) {
                DetailActionRow(
                    icon = Lucide.Pencil,
                    label = stringResource(R.string.segment_edit_this),
                    enabled = actionsReady,
                    onClick = { dispatchAfterDismiss(onEditSegment) },
                )
            }
        }
    }
}
