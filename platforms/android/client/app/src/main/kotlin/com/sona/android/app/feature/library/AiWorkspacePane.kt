package com.sona.android.app.feature.library

import androidx.compose.material3.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.AutoFixHigh
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Translate
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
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
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.settings.AppLanguage
import com.sona.android.app.feature.settings.TranslationLanguagePickerSheet
import com.sona.android.app.feature.settings.polishPresetDisplayName
import com.sona.android.app.feature.settings.summaryTemplateDisplayName
import com.sona.android.app.ui.component.SonaMarkdownText
import com.sona.android.app.ui.liquid.LiquidChip
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.application.llm.LlmFailureCategory
import com.sona.android.application.llm.LlmTaskState
import com.sona.android.application.settings.ReadingPreferences
import com.sona.android.application.vocabulary.BUILTIN_POLISH_PRESETS
import com.sona.android.application.vocabulary.BUILTIN_SUMMARY_TEMPLATES
import com.sona.android.application.vocabulary.findTranslationLanguage
import java.util.Locale

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun AiWorkspacePane(
    llm: LibraryLlmUiState,
    hasSegments: Boolean,
    historyId: String,
    canWrite: Boolean,
    operationError: Boolean,
    appLanguage: AppLanguage,
    onSummarize: () -> Unit,
    onTranslate: (String, String?) -> Unit,
    onPolish: () -> Unit,
    onCancelLlm: () -> Unit,
    onRetryLlm: () -> Unit,
    modifier: Modifier = Modifier,
    scrollState: ScrollState = rememberScrollState(),
    readingPreferences: ReadingPreferences = ReadingPreferences(),
    title: String? = null,
    optionsActions: AiWorkspaceOptionsActions = AiWorkspaceOptionsActions(),
    extraBottomPadding: Dp = 0.dp,
) {
    var targetPickerOpen by remember { mutableStateOf(false) }
    var sourcePickerOpen by remember { mutableStateOf(false) }
    var summaryEditOpen by rememberSaveable(historyId) { mutableStateOf(false) }
    var savingDraft by remember(historyId) { mutableStateOf(false) }
    var confirmDelete by remember { mutableStateOf(false) }
    var summaryCopied by remember { mutableStateOf(false) }

    LaunchedEffect(summaryCopied) {
        if (summaryCopied) {
            kotlinx.coroutines.delay(2_500L)
            summaryCopied = false
        }
    }

    val running = llm.task is LlmTaskState.Running
    val canEditSummary = canWrite && !running && !llm.summarySaving
    val actionsEnabled = hasSegments && canEditSummary

    val currentTargetName = localizedLanguageName(llm.targetLanguage)
        ?: findTranslationLanguage(llm.targetLanguage)?.englishName
        ?: llm.targetLanguageName
        ?: (appLanguage.takeUnless { it == AppLanguage.SYSTEM }?.let { stringResource(it.labelRes) }
            ?: llm.targetLanguage.orEmpty())
    val currentSourceName = localizedLanguageName(llm.sourceLanguage)
        ?: findTranslationLanguage(llm.sourceLanguage)?.englishName
        ?: stringResource(R.string.llm_translate_source_auto)
    val summary = llm.summary?.content?.takeIf(String::isNotBlank)
    var optionsExpanded by rememberSaveable(summary != null) { mutableStateOf(summary == null) }

    val context = LocalContext.current
    val shareTitle = stringResource(R.string.action_share)

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(scrollState)
            .padding(vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        if (llm.summaryConflict) {
            Text(stringResource(R.string.llm_summary_conflict), color = MaterialTheme.colorScheme.error)
        }
        if (summary != null) {
            AiTaskStatusCard(
                task = llm.task,
                readingPreferences = readingPreferences,
                onCancelLlm = onCancelLlm,
                onRetryLlm = onRetryLlm,
            )

            if (llm.summaryStale) {
                Text(
                    text = stringResource(R.string.llm_summary_stale),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.error,
                )
            }
            SummaryReadingCard(
                summary = summary,
                readingPreferences = readingPreferences,
                summaryCopied = summaryCopied,
                onEdit = if (canEditSummary) ({ summaryEditOpen = true }) else null,
                onCopy = {
                    val clipboardManager =
                        context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                    clipboardManager?.setPrimaryClip(
                        ClipData.newPlainText("Sona Summary", summary),
                    )
                    summaryCopied = true
                },
                onShare = {
                    val shareBody = title?.trim()?.takeIf(String::isNotEmpty)?.let {
                        "$it\n\n$summary"
                    } ?: summary
                    sharePlainText(
                        context = context,
                        text = shareBody,
                        chooserTitle = shareTitle,
                        subject = title,
                    )
                },
            )

            PrimaryAiActionsRow(
                summaryEnabled = llm.summaryEnabled,
                actionsEnabled = actionsEnabled,
                currentTargetName = currentTargetName,
                onSummarize = onSummarize,
                onOpenTranslatePicker = { targetPickerOpen = true },
                onPolish = onPolish,
            )
        } else {
            PrimaryAiActionsRow(
                summaryEnabled = llm.summaryEnabled,
                actionsEnabled = actionsEnabled,
                currentTargetName = currentTargetName,
                onSummarize = onSummarize,
                onOpenTranslatePicker = { targetPickerOpen = true },
                onPolish = onPolish,
            )

            AiTaskStatusCard(
                task = llm.task,
                readingPreferences = readingPreferences,
                onCancelLlm = onCancelLlm,
                onRetryLlm = onRetryLlm,
            )

            if (llm.task !is LlmTaskState.Running) {
                Surface(
                    shape = RoundedCornerShape(22.dp),
                    color = MaterialTheme.colorScheme.surfaceContainerLow,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(
                        modifier = Modifier.padding(24.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.AutoAwesome,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f),
                            modifier = Modifier.size(28.dp),
                        )
                        Text(
                            text = stringResource(R.string.ai_workspace_empty_title),
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.SemiBold,
                        )
                        Text(
                            text = stringResource(R.string.ai_workspace_empty_hint),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        TextButton(enabled = canEditSummary, onClick = { summaryEditOpen = true }) {
                            Text(stringResource(R.string.llm_summary_write))
                        }
                    }
                }
            }
        }

        CollapsibleAiOptionsCard(
            llm = llm,
            currentSourceName = currentSourceName,
            actionsEnabled = actionsEnabled,
            expanded = optionsExpanded,
            onToggleExpanded = { optionsExpanded = !optionsExpanded },
            optionsActions = optionsActions,
            onOpenSourcePicker = { sourcePickerOpen = true },
        )

        if (extraBottomPadding > 0.dp) {
            Spacer(Modifier.height(extraBottomPadding))
        }
    }

    if (targetPickerOpen) {
        TranslationLanguagePickerSheet(
            title = stringResource(R.string.llm_translate_title),
            selectedCode = llm.targetLanguage,
            includeAutoOption = false,
            onSelect = { option ->
                targetPickerOpen = false
                if (option != null) {
                    onTranslate(option.code, option.englishName)
                }
            },
            onDismiss = { targetPickerOpen = false },
        )
    }

    if (sourcePickerOpen) {
        TranslationLanguagePickerSheet(
            title = stringResource(R.string.llm_translate_source_language),
            selectedCode = llm.sourceLanguage,
            includeAutoOption = true,
            onSelect = { option ->
                sourcePickerOpen = false
                optionsActions.onSelectSourceLanguage(option?.code)
            },
            onDismiss = { sourcePickerOpen = false },
        )
    }

    if (confirmDelete && summary != null) {
        AlertDialog(
            onDismissRequest = { confirmDelete = false },
            title = { Text(stringResource(R.string.llm_summary_delete)) },
            text = { Text(stringResource(R.string.llm_summary_delete_hint)) },
            confirmButton = {
                TextButton(enabled = canEditSummary, onClick = {
                    confirmDelete = false
                    optionsActions.onDeleteSummary()
                }) { Text(stringResource(R.string.action_delete), color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = {
                TextButton(onClick = { confirmDelete = false }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }
    if (summaryEditOpen) {
        val initialSummary by rememberSaveable(historyId) { mutableStateOf(summary) }
        var draftContent by rememberSaveable(historyId) { mutableStateOf(summary.orEmpty()) }
        val changedElsewhere = !savingDraft && initialSummary != summary
        LaunchedEffect(savingDraft, llm.summarySaving, llm.summaryConflict, summary, operationError) {
            if (savingDraft && !llm.summarySaving) {
                savingDraft = false
                if (!operationError && !llm.summaryConflict && draftContent.trim() == summary) summaryEditOpen = false
            }
        }
        SonaSnapSheet(
            onDismissRequest = {
                summaryEditOpen = false
                savingDraft = false
            },
            title = stringResource(if (summary == null) R.string.llm_summary_write else R.string.llm_summary_edit_title),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(max = 460.dp)
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                OutlinedTextField(
                    value = draftContent,
                    enabled = !llm.summarySaving,
                    onValueChange = { draftContent = it },
                    minLines = 6,
                    maxLines = 14,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.fillMaxWidth(),
                )
                if (operationError || changedElsewhere) {
                    Text(
                        stringResource(if (changedElsewhere) R.string.llm_summary_conflict else R.string.history_operation_failed),
                        color = MaterialTheme.colorScheme.error,
                    )
                }
                Button(
                    onClick = {
                        savingDraft = true
                        optionsActions.onEditSummaryContent(draftContent)
                    },
                    enabled = draftContent.isNotBlank() && canEditSummary && !savingDraft && !changedElsewhere &&
                        (draftContent.trim() != summary || llm.summaryStale),
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(stringResource(R.string.llm_save))
                }
                if (summary != null) TextButton(
                    enabled = canEditSummary && !changedElsewhere,
                    onClick = {
                        summaryEditOpen = false
                        confirmDelete = true
                    },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(stringResource(R.string.llm_summary_delete), color = MaterialTheme.colorScheme.error)
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun PrimaryAiActionsRow(
    summaryEnabled: Boolean,
    actionsEnabled: Boolean,
    currentTargetName: String,
    onSummarize: () -> Unit,
    onOpenTranslatePicker: () -> Unit,
    onPolish: () -> Unit,
) {
    FlowRow(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val buttonPadding = PaddingValues(horizontal = 12.dp, vertical = 10.dp)
        if (summaryEnabled) {
            FilledTonalButton(
                onClick = onSummarize,
                enabled = actionsEnabled,
                shape = RoundedCornerShape(18.dp),
                contentPadding = buttonPadding,
            ) {
                Icon(Icons.Rounded.AutoAwesome, null, modifier = Modifier.size(16.dp))
                Spacer(Modifier.width(4.dp))
                Text(text = stringResource(R.string.llm_summarize))
            }
        }
        FilledTonalButton(
            onClick = onOpenTranslatePicker,
            enabled = actionsEnabled,
            shape = RoundedCornerShape(18.dp),
            contentPadding = buttonPadding,
        ) {
            Icon(Icons.Rounded.Translate, null, modifier = Modifier.size(16.dp))
            Spacer(Modifier.width(4.dp))
            Text(
                text = if (currentTargetName.isNotBlank()) {
                    stringResource(
                        R.string.llm_translate_with_target,
                        stringResource(R.string.llm_translate),
                        currentTargetName,
                    )
                } else {
                    stringResource(R.string.llm_translate)
                },
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        FilledTonalButton(
            onClick = onPolish,
            enabled = actionsEnabled,
            shape = RoundedCornerShape(18.dp),
            contentPadding = buttonPadding,
        ) {
            Icon(Icons.Rounded.AutoFixHigh, null, modifier = Modifier.size(16.dp))
            Spacer(Modifier.width(4.dp))
            Text(text = stringResource(R.string.llm_polish))
        }
    }
}

@Composable
private fun AiTaskStatusCard(
    task: LlmTaskState,
    readingPreferences: ReadingPreferences,
    onCancelLlm: () -> Unit,
    onRetryLlm: () -> Unit,
) {
    when (task) {
        is LlmTaskState.Running -> {
            Surface(
                shape = RoundedCornerShape(20.dp),
                color = MaterialTheme.colorScheme.secondaryContainer,
                contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier.padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            text = if (task.progress.totalChunks > 0L) {
                                stringResource(R.string.llm_progress, task.progress.percent)
                            } else {
                                stringResource(R.string.status_loading)
                            },
                            style = MaterialTheme.typography.bodyMedium,
                            fontWeight = FontWeight.Medium,
                            modifier = Modifier.weight(1f),
                        )
                        TextButton(onClick = onCancelLlm) {
                            Text(stringResource(R.string.action_cancel))
                        }
                    }
                    if (task.progress.totalChunks > 0L) {
                        LinearProgressIndicator(
                            progress = { (task.progress.percent / 100f).coerceIn(0f, 1f) },
                            modifier = Modifier.fillMaxWidth(),
                        )
                    } else {
                        LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                    }
                    if (task.text.isNotBlank()) {
                        val streamScrollState = rememberScrollState()
                        var userDraggedStream by remember { mutableStateOf(false) }
                        LaunchedEffect(streamScrollState.interactionSource) {
                            streamScrollState.interactionSource.interactions.collect { interaction ->
                                if (interaction is DragInteraction.Start) {
                                    userDraggedStream = true
                                }
                            }
                        }
                        LaunchedEffect(streamScrollState) {
                            snapshotFlow {
                                !streamScrollState.isScrollInProgress &&
                                    streamScrollState.maxValue - streamScrollState.value <= 40
                            }.collect { nearBottom ->
                                if (nearBottom) {
                                    userDraggedStream = false
                                }
                            }
                        }
                        LaunchedEffect(task.text.length, userDraggedStream) {
                            if (!userDraggedStream && streamScrollState.maxValue > streamScrollState.value) {
                                streamScrollState.animateScrollTo(streamScrollState.maxValue)
                            }
                        }
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .heightIn(max = 260.dp)
                                .verticalScroll(streamScrollState),
                        ) {
                            SonaMarkdownText(
                                markdown = task.text,
                                readingPreferences = readingPreferences,
                                textColor = MaterialTheme.colorScheme.onSecondaryContainer,
                                selectable = false,
                            )
                        }
                    }
                }
            }
        }

        is LlmTaskState.Failed -> {
            Surface(
                shape = RoundedCornerShape(20.dp),
                color = MaterialTheme.colorScheme.errorContainer,
                contentColor = MaterialTheme.colorScheme.onErrorContainer,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Row(
                    modifier = Modifier.padding(16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Text(
                        text = stringResource(task.category.toStringResource()),
                        style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.weight(1f),
                    )
                    FilledTonalButton(onClick = onRetryLlm) {
                        Text(stringResource(R.string.llm_retry))
                    }
                }
            }
        }

        else -> Unit
    }
}

@Composable
private fun SummaryReadingCard(
    summary: String,
    readingPreferences: ReadingPreferences,
    summaryCopied: Boolean,
    onEdit: (() -> Unit)?,
    onCopy: () -> Unit,
    onShare: () -> Unit,
) {
    Surface(
        shape = RoundedCornerShape(22.dp),
        color = MaterialTheme.colorScheme.surfaceContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    modifier = Modifier.weight(1f),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.AutoAwesome,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.size(18.dp),
                    )
                    Text(
                        text = stringResource(R.string.llm_summarize),
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.Bold,
                        color = MaterialTheme.colorScheme.primary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Row {
                    if (onEdit != null) IconButton(onClick = onEdit) {
                        Icon(
                            imageVector = Icons.Rounded.Edit,
                            contentDescription = stringResource(R.string.llm_summary_edit),
                            modifier = Modifier.size(20.dp),
                        )
                    }
                    IconButton(onClick = onCopy) {
                        Icon(
                            imageVector = if (summaryCopied) Icons.Rounded.Check else Icons.Rounded.ContentCopy,
                            contentDescription = stringResource(
                                if (summaryCopied) R.string.sync_copied else R.string.action_copy,
                            ),
                            tint = if (summaryCopied) {
                                MaterialTheme.colorScheme.primary
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant
                            },
                            modifier = Modifier.size(20.dp),
                        )
                    }
                    IconButton(onClick = onShare) {
                        Icon(
                            imageVector = Icons.Rounded.Share,
                            contentDescription = stringResource(R.string.action_share),
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(20.dp),
                        )
                    }
                }
            }
            SonaMarkdownText(
                markdown = summary,
                readingPreferences = readingPreferences,
                selectable = true,
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun CollapsibleAiOptionsCard(
    llm: LibraryLlmUiState,
    currentSourceName: String,
    actionsEnabled: Boolean,
    expanded: Boolean,
    onToggleExpanded: () -> Unit,
    optionsActions: AiWorkspaceOptionsActions,
    onOpenSourcePicker: () -> Unit,
) {
    val activeTemplateLabel = BUILTIN_SUMMARY_TEMPLATES
        .firstOrNull { it.id == llm.selectedSummaryTemplateId }
        ?.let { summaryTemplateDisplayName(it.id, it.defaultName) }
        ?: llm.summaryCustomTemplates.firstOrNull { it.id == llm.selectedSummaryTemplateId }?.name
    val activePolishLabel = BUILTIN_POLISH_PRESETS
        .firstOrNull { it.id == llm.selectedPolishPresetId }
        ?.let { polishPresetDisplayName(it.id, it.defaultName) }
        ?: llm.polishCustomPresets.firstOrNull { it.id == llm.selectedPolishPresetId }?.name
    val collapsedSummary = buildList {
        if (llm.summaryEnabled && !activeTemplateLabel.isNullOrBlank()) add(activeTemplateLabel)
        if (!activePolishLabel.isNullOrBlank()) add(activePolishLabel)
        add(currentSourceName)
    }.joinToString(" · ")

    Surface(
        shape = RoundedCornerShape(20.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(20.dp)),
    ) {
        Column(modifier = Modifier.fillMaxWidth()) {
            val optionsStateDescription = stringResource(
                if (expanded) R.string.ai_options_expanded else R.string.ai_options_collapsed,
            )
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(
                        role = Role.Button,
                        onClick = onToggleExpanded,
                    )
                    .semantics {
                        stateDescription = optionsStateDescription
                    }
                    .padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    text = stringResource(R.string.ai_options_title),
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.onSurface,
                )
                if (!expanded && collapsedSummary.isNotBlank()) {
                    Text(
                        text = collapsedSummary,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                } else {
                    Spacer(Modifier.weight(1f))
                }
                Icon(
                    imageVector = if (expanded) Icons.Rounded.KeyboardArrowUp else Icons.Rounded.KeyboardArrowDown,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            AnimatedVisibility(visible = expanded) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(start = 14.dp, end = 14.dp, bottom = 14.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    if (llm.summaryEnabled) {
                        Text(
                            text = stringResource(R.string.llm_summary_template_label),
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            BUILTIN_SUMMARY_TEMPLATES.forEach { tpl ->
                                LiquidChip(
                                    label = summaryTemplateDisplayName(tpl.id, tpl.defaultName),
                                    selected = llm.selectedSummaryTemplateId == tpl.id,
                                    onClick = { optionsActions.onSelectSummaryTemplate(tpl.id) },
                                    enabled = actionsEnabled,
                                )
                            }
                            llm.summaryCustomTemplates.forEach { tpl ->
                                LiquidChip(
                                    label = tpl.name,
                                    selected = llm.selectedSummaryTemplateId == tpl.id,
                                    onClick = { optionsActions.onSelectSummaryTemplate(tpl.id) },
                                    enabled = actionsEnabled,
                                )
                            }
                        }
                    }

                    Text(
                        text = stringResource(R.string.llm_polish_mode_label),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        BUILTIN_POLISH_PRESETS.forEach { preset ->
                            LiquidChip(
                                label = polishPresetDisplayName(preset.id, preset.defaultName),
                                selected = llm.selectedPolishPresetId == preset.id,
                                onClick = { optionsActions.onSelectPolishPreset(preset.id) },
                                enabled = actionsEnabled,
                            )
                        }
                        llm.polishCustomPresets.forEach { preset ->
                            LiquidChip(
                                label = preset.name,
                                selected = llm.selectedPolishPresetId == preset.id,
                                onClick = { optionsActions.onSelectPolishPreset(preset.id) },
                                enabled = actionsEnabled,
                            )
                        }
                    }

                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        LiquidChip(
                            label = stringResource(
                                R.string.llm_source_language_value,
                                stringResource(R.string.llm_translate_source_language),
                                currentSourceName,
                            ),
                            selected = llm.sourceLanguage != null,
                            onClick = onOpenSourcePicker,
                            enabled = actionsEnabled,
                        )
                    }
                }
            }
        }
    }
}

private fun LlmFailureCategory.toStringResource(): Int = when (this) {
    LlmFailureCategory.NOT_CONFIGURED -> R.string.llm_not_configured
    LlmFailureCategory.AUTHENTICATION -> R.string.llm_error_authentication
    LlmFailureCategory.NETWORK -> R.string.llm_error_network
    LlmFailureCategory.RATE_LIMITED -> R.string.llm_error_rate_limited
    LlmFailureCategory.INVALID_RESPONSE -> R.string.llm_error_invalid_response
    LlmFailureCategory.UNSUPPORTED -> R.string.llm_error_unsupported
    LlmFailureCategory.UNKNOWN -> R.string.llm_error_unknown
}

private fun localizedLanguageName(code: String?): String? {
    val trimmed = code?.trim()?.takeIf(String::isNotBlank) ?: return null
    val parsed = Locale.forLanguageTag(trimmed)
    val display = parsed.getDisplayName(Locale.getDefault())
        ?.takeIf { it.isNotBlank() && !it.equals(trimmed, ignoreCase = true) }
    return display ?: findTranslationLanguage(trimmed)?.englishName ?: trimmed
}
