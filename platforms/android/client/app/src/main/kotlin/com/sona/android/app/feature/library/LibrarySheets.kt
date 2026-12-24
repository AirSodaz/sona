package com.sona.android.app.feature.library

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ChevronDown
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Trash2
import com.sona.android.app.R
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.liquid.LiquidChip
import com.sona.android.app.ui.liquid.SonaConfirmSheet
import com.sona.android.app.ui.liquid.SonaFormSheet
import com.sona.android.app.ui.liquid.SonaOptionSheet
import com.sona.android.app.ui.liquid.SonaSheetOptionCard
import com.sona.android.app.ui.liquid.SonaSheetOptionDefaults
import com.sona.android.app.ui.liquid.SonaSheetSectionLabel
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.application.library.HistoryDateFilter
import com.sona.android.application.library.HistoryFilterType
import com.sona.android.application.library.HistorySortOrder
import com.sona.android.application.library.ProjectFields
import com.sona.android.application.library.ProjectRecord
import com.sona.android.application.recording.AudioImportEngine
import com.sona.android.application.recording.AudioTranscriptionOptions
import com.sona.android.application.recording.LanguageMode
import com.sona.android.application.recording.RetranscriptionModelOption
import com.sona.android.application.recording.SpeakerDiarizationUnavailableReason
import com.sona.android.application.recording.coerceRetranscriptionLanguage

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun RetranscriptionSheet(
    state: LibraryUiState,
    detailId: String?,
    onConfigureRecognition: () -> Unit,
    onConfirmRetranscription: (AudioImportEngine?, AudioTranscriptionOptions) -> Unit,
    onDismissRetranscription: () -> Unit,
    onConfigureLocalSpeakerModels: () -> Unit = onConfigureRecognition,
) {
    val request = state.retranscriptionRequest?.takeIf { it.detailId == detailId } ?: return
    val plan = request.plan
    val modelOptions = remember(request.availableModels, plan.engine) {
        if (request.availableModels.isNotEmpty()) {
            request.availableModels
        } else {
            val fallback = plan.engine ?: return@remember emptyList()
            listOf(
                RetranscriptionModelOption(
                    key = when (fallback) {
                        is AudioImportEngine.Local -> "local::${fallback.modelId}"
                        is AudioImportEngine.Online -> listOfNotNull("online", fallback.providerId, fallback.modelId).joinToString("::")
                    },
                    engine = fallback,
                    displayName = when (fallback) {
                        is AudioImportEngine.Local -> fallback.modelId
                        is AudioImportEngine.Online -> listOfNotNull(fallback.providerId, fallback.modelId).joinToString(" · ")
                    },
                    isOnline = fallback is AudioImportEngine.Online,
                    isDefault = true,
                ),
            )
        }
    }

    var selectedKey by remember(request) {
        mutableStateOf(
            request.defaultModelKey?.takeIf { key -> modelOptions.any { it.key == key } }
                ?: modelOptions.firstOrNull { it.isDefault }?.key
                ?: modelOptions.firstOrNull()?.key
                .orEmpty(),
        )
    }
    val selectedModel = modelOptions.firstOrNull { it.key == selectedKey }
    var selectedLanguage by remember(request) {
        mutableStateOf(coerceRetranscriptionLanguage(selectedModel, request.defaultLanguage))
    }
    var enableItn by remember(request) { mutableStateOf(request.defaultEnableItn) }
    var speakerDiarization by remember(request) {
        mutableStateOf(selectedModel?.defaultSpeakerDiarization ?: false)
    }
    var userSpeakerDiarizationChoice by remember(request) { mutableStateOf<Boolean?>(null) }
    var advancedExpanded by rememberSaveable { mutableStateOf(false) }
    var languagesExpanded by remember(request, selectedKey) { mutableStateOf(false) }
    var pendingAfterDismiss by remember(request) { mutableStateOf<(() -> Unit)?>(null) }

    val hasModels = modelOptions.isNotEmpty()
    val hasTargets = plan.targets.isNotEmpty()
    val canConfirm = !state.operationInProgress &&
        pendingAfterDismiss == null &&
        (!hasModels || (hasTargets && selectedModel != null))

    SonaSnapSheet(
        onDismissRequest = {
            val followUp = pendingAfterDismiss
            pendingAfterDismiss = null
            if (followUp != null) {
                followUp()
            }
            onDismissRetranscription()
        },
        title = stringResource(R.string.retranscribe_title),
        trailingAction = {
            TextButton(
                onClick = {
                    if (pendingAfterDismiss != null) return@TextButton
                    onDismissRetranscription()
                    onConfigureRecognition()
                },
            ) {
                Text(stringResource(R.string.retranscribe_open_settings))
            }
        },
        footer = { dismissWithAnimation ->
            Button(
                onClick = {
                    if (pendingAfterDismiss != null) return@Button
                    if (!hasModels) {
                        pendingAfterDismiss = onConfigureRecognition
                        dismissWithAnimation()
                    } else if (selectedModel != null) {
                        val chosenEngine = selectedModel.engine
                        val chosenOptions = AudioTranscriptionOptions(
                            language = coerceRetranscriptionLanguage(selectedModel, selectedLanguage),
                            enableItn = if (selectedModel.supportsItn) enableItn else false,
                            speakerDiarization = if (selectedModel.supportsSpeakerDiarization) speakerDiarization else null,
                        )
                        pendingAfterDismiss = {
                            onConfirmRetranscription(chosenEngine, chosenOptions)
                        }
                        dismissWithAnimation()
                    }
                },
                enabled = canConfirm,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(
                    stringResource(
                        if (!hasModels) R.string.action_configure else R.string.retranscribe_confirm,
                    ),
                )
            }
        },
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(
                text = when {
                    !hasModels -> stringResource(R.string.audio_import_error_configuration)
                    !hasTargets -> stringResource(R.string.history_retranscribe_none)
                    plan.skipped > 0 -> pluralStringResource(
                        R.plurals.retranscribe_target_summary,
                        plan.targets.size,
                        plan.targets.size,
                        plan.skipped,
                    )
                    else -> pluralStringResource(
                        R.plurals.retranscribe_target_summary_no_skip,
                        plan.targets.size,
                        plan.targets.size,
                    )
                },
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

            if (hasModels && hasTargets) {
                Column(verticalArrangement = Arrangement.spacedBy(SonaSheetOptionDefaults.ItemSpacing)) {
                    SonaSheetSectionLabel(title = stringResource(R.string.retranscribe_model_label))
                    modelOptions.forEach { option ->
                        val sourceLabel = stringResource(
                            if (option.isOnline) R.string.retranscribe_source_online else R.string.retranscribe_source_local,
                        )
                        val defaultBadge = if (option.isDefault) {
                            " · ${stringResource(R.string.retranscribe_badge_default)}"
                        } else {
                            ""
                        }
                        val subtitleParts = buildList {
                            add("$sourceLabel$defaultBadge")
                            option.providerLabel?.takeIf { it != option.displayName }?.let(::add)
                        }
                        SonaSheetOptionCard(
                            title = option.displayName,
                            subtitle = subtitleParts.joinToString(" · "),
                            selected = option.key == selectedKey,
                            onClick = {
                                selectedKey = option.key
                                selectedLanguage = coerceRetranscriptionLanguage(option, selectedLanguage)
                                if (!option.supportsSpeakerDiarization) {
                                    speakerDiarization = false
                                } else {
                                    speakerDiarization = userSpeakerDiarizationChoice
                                        ?: option.defaultSpeakerDiarization
                                }
                            },
                        )
                    }
                }

                if (selectedModel != null && selectedModel.languageMode != LanguageMode.AUTO && selectedModel.languageMode != LanguageMode.NONE) {
                    val languageChoices = when (selectedModel.languageMode) {
                        LanguageMode.FIXED -> selectedModel.languages.take(1)
                        LanguageMode.SELECTABLE -> listOf("auto") + selectedModel.languages
                        else -> listOf("auto")
                    }
                    if (languageChoices.isNotEmpty()) {
                        val maxCollapsedLanguages = 12
                        val canCollapseLanguages = languageChoices.size > maxCollapsedLanguages
                        val visibleLanguages = if (canCollapseLanguages && !languagesExpanded) {
                            buildList {
                                addAll(languageChoices.take(maxCollapsedLanguages))
                                languageChoices.firstOrNull {
                                    it.equals(selectedLanguage, ignoreCase = true)
                                }?.let { current ->
                                    if (none { it.equals(current, ignoreCase = true) }) {
                                        add(current)
                                    }
                                }
                            }
                        } else {
                            languageChoices
                        }
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            SonaSheetSectionLabel(title = stringResource(R.string.retranscribe_language_label))
                            FlowRow(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                visibleLanguages.forEach { code ->
                                    val label = if (code == "auto") {
                                        stringResource(R.string.retranscribe_language_auto)
                                    } else {
                                        code.uppercase()
                                    }
                                    LiquidChip(
                                        label = label,
                                        selected = selectedLanguage.equals(code, ignoreCase = true),
                                        onClick = { selectedLanguage = code },
                                        role = Role.RadioButton,
                                    )
                                }
                            }
                            if (canCollapseLanguages) {
                                TextButton(onClick = { languagesExpanded = !languagesExpanded }) {
                                    Text(
                                        text = if (languagesExpanded) {
                                            stringResource(R.string.retranscribe_show_fewer_languages)
                                        } else {
                                            pluralStringResource(
                                                R.plurals.retranscribe_show_all_languages,
                                                languageChoices.size,
                                                languageChoices.size,
                                            )
                                        },
                                    )
                                }
                            }
                        }
                    }
                }

                if (selectedModel != null && (selectedModel.supportsItn || selectedModel.supportsSpeakerDiarization || selectedModel.speakerDiarizationUnavailableReason != null)) {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable { advancedExpanded = !advancedExpanded },
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Icon(
                                imageVector = if (advancedExpanded) Lucide.ChevronDown else Lucide.ChevronRight,
                                contentDescription = null,
                                modifier = Modifier.size(18.dp),
                            )
                            Text(
                                text = stringResource(R.string.retranscribe_advanced_options),
                                style = MaterialTheme.typography.titleSmall,
                            )
                        }
                        if (advancedExpanded) {
                            if (selectedModel.supportsItn) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                ) {
                                    Text(
                                        text = stringResource(R.string.retranscribe_itn_label),
                                        style = MaterialTheme.typography.bodyMedium,
                                        modifier = Modifier.weight(1f),
                                    )
                                    Switch(checked = enableItn, onCheckedChange = { enableItn = it })
                                }
                            }
                            if (selectedModel.supportsSpeakerDiarization) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                ) {
                                    Text(
                                        text = stringResource(R.string.retranscribe_diarization_label),
                                        style = MaterialTheme.typography.bodyMedium,
                                        modifier = Modifier.weight(1f),
                                    )
                                    Switch(
                                        checked = speakerDiarization,
                                        onCheckedChange = {
                                            userSpeakerDiarizationChoice = it
                                            speakerDiarization = it
                                        },
                                    )
                                }
                            } else if (selectedModel.speakerDiarizationUnavailableReason == SpeakerDiarizationUnavailableReason.LOCAL_MODELS_MISSING) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                ) {
                                    Text(
                                        text = stringResource(R.string.retranscribe_local_speaker_models_missing),
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        modifier = Modifier.weight(1f),
                                    )
                                    TextButton(
                                        onClick = {
                                            onDismissRetranscription()
                                            onConfigureLocalSpeakerModels()
                                        },
                                    ) {
                                        Text(stringResource(R.string.retranscribe_open_settings))
                                    }
                                }
                            } else if (selectedModel.speakerDiarizationUnavailableReason == SpeakerDiarizationUnavailableReason.STATUS_UNAVAILABLE) {
                                Text(
                                    text = stringResource(R.string.retranscribe_local_speaker_status_unavailable),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                    }
                }

                Text(
                    text = stringResource(R.string.retranscribe_scope_note),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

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
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                SonaSheetSectionLabel(title = stringResource(R.string.library_filter_source))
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
                SonaSheetSectionLabel(title = stringResource(R.string.library_filter_date))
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
                SonaSheetSectionLabel(title = stringResource(R.string.library_filter_sort))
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
    project: ProjectRecord? = null,
    confirmText: String,
    confirmEnabled: Boolean,
    onConfirm: (ProjectFields) -> Unit,
    onDismiss: () -> Unit,
    onRequestDelete: (() -> Unit)? = null,
    onMoveEarlier: (() -> Unit)? = null,
    onMoveLater: (() -> Unit)? = null,
) {
    var name by rememberSaveable(project?.id) { mutableStateOf(project?.name.orEmpty()) }
    var description by rememberSaveable(project?.id) { mutableStateOf(project?.description.orEmpty()) }
    var icon by rememberSaveable(project?.id) { mutableStateOf(project?.icon.orEmpty()) }
    var color by rememberSaveable(project?.id) { mutableStateOf(project?.color.orEmpty()) }
    var pendingDeleteAfterDismiss by remember { mutableStateOf<(() -> Unit)?>(null) }
    SonaFormSheet(
        title = title,
        value = name,
        onValueChange = { name = it },
        label = stringResource(R.string.history_project_name),
        confirmText = confirmText,
        confirmEnabled = confirmEnabled && name.isNotBlank() && pendingDeleteAfterDismiss == null,
        onConfirm = { onConfirm(ProjectFields(name.trim(), description, icon, color)) },
        onDismiss = {
            val followUp = pendingDeleteAfterDismiss
            pendingDeleteAfterDismiss = null
            onDismiss()
            followUp?.invoke()
        },
        extraContent = { dismissWithAnimation ->
            Column(
                modifier = Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedTextField(
                    value = description,
                    onValueChange = { description = it },
                    label = { Text(stringResource(R.string.history_project_description)) },
                    modifier = Modifier.fillMaxWidth(),
                    maxLines = 4,
                )
                ProjectAppearancePicker(icon, color, onIcon = { icon = it }, onColor = { color = it })
                onRequestDelete?.let { deleteAction ->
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
                            imageVector = Lucide.Trash2,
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
