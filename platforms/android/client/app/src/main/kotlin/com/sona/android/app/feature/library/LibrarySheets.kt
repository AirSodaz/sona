package com.sona.android.app.feature.library

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.liquid.LiquidChip
import com.sona.android.app.ui.liquid.SonaConfirmSheet
import com.sona.android.app.ui.liquid.SonaFormSheet
import com.sona.android.app.ui.liquid.SonaOptionSheet
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.application.library.HistoryDateFilter
import com.sona.android.application.library.HistoryFilterType
import com.sona.android.application.library.HistorySortOrder
import com.sona.android.application.library.ProjectRecord

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun LibraryFilterSheet(
    filterType: HistoryFilterType,
    dateFilter: HistoryDateFilter,
    sortOrder: HistorySortOrder,
    onFilterChanged: (HistoryFilterType) -> Unit,
    onDateChanged: (HistoryDateFilter) -> Unit,
    onSortChanged: (HistorySortOrder) -> Unit,
    onReset: () -> Unit,
    onDismiss: () -> Unit,
) {
    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = stringResource(R.string.library_filter_and_sort),
        trailingAction = {
            TextButton(onClick = onReset) {
                Text(stringResource(R.string.action_reset))
            }
        },
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(max = 440.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = stringResource(R.string.library_filter_source),
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.primary,
                )
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    HistoryFilterType.entries.forEach { value ->
                        LiquidChip(
                            label = stringResource(value.labelRes()),
                            selected = filterType == value,
                            onClick = { onFilterChanged(value) },
                            role = Role.RadioButton,
                        )
                    }
                }
            }

            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = stringResource(R.string.library_filter_date),
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.primary,
                )
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    HistoryDateFilter.entries.forEach { value ->
                        LiquidChip(
                            label = stringResource(value.labelRes()),
                            selected = dateFilter == value,
                            onClick = { onDateChanged(value) },
                            role = Role.RadioButton,
                        )
                    }
                }
            }

            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = stringResource(R.string.library_filter_sort),
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.primary,
                )
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    HistorySortOrder.entries.forEach { value ->
                        LiquidChip(
                            label = stringResource(value.labelRes()),
                            selected = sortOrder == value,
                            onClick = { onSortChanged(value) },
                            role = Role.RadioButton,
                        )
                    }
                }
            }
        }
    }
}

@Composable
internal fun LibraryMoveToProjectSheet(
    projects: List<ProjectRecord>,
    onSelectProject: (String?) -> Unit,
    onDismiss: () -> Unit,
) {
    val projectOptions = listOf(
        SonaOptionItem<String?>(
            value = null,
            label = stringResource(R.string.history_move_to_inbox),
        ),
    ) + projects.map { project ->
        SonaOptionItem<String?>(
            value = project.id,
            label = stringResource(R.string.history_move_to_project, project.name),
        )
    }

    SonaOptionSheet(
        title = stringResource(R.string.history_manage_selected_project),
        options = projectOptions,
        selectedValue = null,
        hasSelection = false,
        onSelect = onSelectProject,
        onDismiss = onDismiss,
    )
}

@Composable
internal fun LibraryProjectFormSheet(
    title: String,
    value: String,
    onValueChange: (String) -> Unit,
    confirmText: String,
    confirmEnabled: Boolean,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
    onRequestDelete: (() -> Unit)? = null,
    onMoveEarlier: (() -> Unit)? = null,
    onMoveLater: (() -> Unit)? = null,
) {
    var pendingDeleteAfterDismiss by remember { mutableStateOf<(() -> Unit)?>(null) }
    SonaFormSheet(
        title = title,
        value = value,
        onValueChange = onValueChange,
        label = stringResource(R.string.history_project_name),
        confirmText = confirmText,
        confirmEnabled = confirmEnabled && pendingDeleteAfterDismiss == null,
        onConfirm = onConfirm,
        onDismiss = {
            val followUp = pendingDeleteAfterDismiss
            pendingDeleteAfterDismiss = null
            onDismiss()
            followUp?.invoke()
        },
        extraContent = onRequestDelete?.let { deleteAction ->
            { dismissWithAnimation ->
                if (onMoveEarlier != null || onMoveLater != null) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                        TextButton(enabled = onMoveEarlier != null, onClick = { onMoveEarlier?.invoke() }) {
                            Text(stringResource(R.string.project_move_earlier))
                        }
                        TextButton(enabled = onMoveLater != null, onClick = { onMoveLater?.invoke() }) {
                            Text(stringResource(R.string.project_move_later))
                        }
                    }
                }
                TextButton(
                    enabled = pendingDeleteAfterDismiss == null,
                    onClick = {
                        if (pendingDeleteAfterDismiss == null) {
                            pendingDeleteAfterDismiss = deleteAction
                            dismissWithAnimation()
                        }
                    },
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Delete,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.error,
                        modifier = Modifier.size(18.dp),
                    )
                    Spacer(Modifier.width(6.dp))
                    Text(
                        text = stringResource(R.string.action_delete),
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            }
        },
    )
}

@Composable
internal fun LibraryPurgeConfirmationDialog(
    selectedCount: Int,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    SonaConfirmSheet(
        title = stringResource(R.string.history_delete_confirm_title),
        message = pluralStringResource(
            R.plurals.history_delete_confirm_body,
            selectedCount,
            selectedCount,
        ),
        confirmText = stringResource(R.string.history_delete_forever),
        destructive = true,
        onConfirm = onConfirm,
        onDismiss = onDismiss,
    )
}

@Composable
internal fun LibraryDeleteProjectDialog(
    project: ProjectRecord,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    SonaConfirmSheet(
        title = stringResource(R.string.project_delete_confirm_title, project.name),
        message = stringResource(R.string.project_delete_confirm_body),
        confirmText = stringResource(R.string.action_delete),
        destructive = true,
        onConfirm = onConfirm,
        onDismiss = onDismiss,
    )
}
