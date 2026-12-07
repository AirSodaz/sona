package com.sona.android.app.feature.library

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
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
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.AutoFixHigh
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Translate
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.settings.AppLanguage
import com.sona.android.app.feature.settings.TranslationLanguagePickerSheet
import com.sona.android.app.feature.settings.polishPresetDisplayName
import com.sona.android.app.feature.settings.summaryTemplateDisplayName
import com.sona.android.application.llm.LlmFailureCategory
import com.sona.android.application.llm.LlmTaskState
import com.sona.android.application.vocabulary.BUILTIN_POLISH_PRESETS
import com.sona.android.application.vocabulary.BUILTIN_SUMMARY_TEMPLATES
import com.sona.android.application.vocabulary.findTranslationLanguage

@OptIn(ExperimentalLayoutApi::class, ExperimentalMaterial3Api::class)
@Composable
internal fun AiWorkspacePane(
    llm: LibraryLlmUiState,
    editorDirty: Boolean,
    appLanguage: AppLanguage,
    onSummarize: () -> Unit,
    onTranslate: (String, String?) -> Unit,
    onPolish: () -> Unit,
    onRetryLlm: () -> Unit,
    modifier: Modifier = Modifier,
    optionsActions: AiWorkspaceOptionsActions = AiWorkspaceOptionsActions(),
    extraBottomPadding: Dp = 0.dp,
) {
    var targetPickerOpen by remember { mutableStateOf(false) }
    var sourcePickerOpen by remember { mutableStateOf(false) }
    var summaryEditOpen by remember { mutableStateOf(false) }

    val running = llm.task is LlmTaskState.Running
    val actionsEnabled = !editorDirty && !running

    val currentTargetName = findTranslationLanguage(llm.targetLanguage)?.englishName
        ?: llm.targetLanguageName
        ?: (appLanguage.takeUnless { it == AppLanguage.SYSTEM }?.let { stringResource(it.labelRes) }
            ?: llm.targetLanguage.orEmpty())
    val currentSourceName = findTranslationLanguage(llm.sourceLanguage)?.englishName
        ?: stringResource(R.string.llm_translate_source_auto)
    val summary = llm.summary?.content?.takeIf(String::isNotBlank)

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        // Primary AI Actions Row
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val buttonPadding = PaddingValues(horizontal = 12.dp, vertical = 10.dp)
            if (llm.summaryEnabled) {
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
                onClick = { targetPickerOpen = true },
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

        // Execution Options Card (Template, Polish Mode/Preset, Source Language)
        Surface(
            shape = RoundedCornerShape(20.dp),
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(
                modifier = Modifier.padding(14.dp),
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
                            FilterChip(
                                selected = llm.selectedSummaryTemplateId == tpl.id,
                                onClick = { optionsActions.onSelectSummaryTemplate(tpl.id) },
                                enabled = actionsEnabled,
                                label = { Text(summaryTemplateDisplayName(tpl.id, tpl.defaultName)) },
                            )
                        }
                        llm.summaryCustomTemplates.forEach { tpl ->
                            FilterChip(
                                selected = llm.selectedSummaryTemplateId == tpl.id,
                                onClick = { optionsActions.onSelectSummaryTemplate(tpl.id) },
                                enabled = actionsEnabled,
                                label = { Text(tpl.name) },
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
                        FilterChip(
                            selected = llm.selectedPolishPresetId == preset.id,
                            onClick = { optionsActions.onSelectPolishPreset(preset.id) },
                            enabled = actionsEnabled,
                            label = { Text(polishPresetDisplayName(preset.id, preset.defaultName)) },
                        )
                    }
                    llm.polishCustomPresets.forEach { preset ->
                        FilterChip(
                            selected = llm.selectedPolishPresetId == preset.id,
                            onClick = { optionsActions.onSelectPolishPreset(preset.id) },
                            enabled = actionsEnabled,
                            label = { Text(preset.name) },
                        )
                    }
                }

                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    FilterChip(
                        selected = llm.sourceLanguage != null,
                        onClick = { sourcePickerOpen = true },
                        enabled = actionsEnabled,
                        label = {
                            Text(
                                stringResource(
                                    R.string.llm_source_language_value,
                                    stringResource(R.string.llm_translate_source_language),
                                    currentSourceName,
                                ),
                            )
                        },
                    )
                }
            }
        }

        when (val task = llm.task) {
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
                        Text(
                            text = stringResource(R.string.llm_progress, task.progress.percent),
                            style = MaterialTheme.typography.bodyMedium,
                            fontWeight = FontWeight.Medium,
                        )
                        LinearProgressIndicator(
                            progress = { (task.progress.percent / 100f).coerceIn(0f, 1f) },
                            modifier = Modifier.fillMaxWidth(),
                        )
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

        if (summary != null) {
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
                            )
                        }
                        val context = LocalContext.current
                        val clipboardManager = remember(context) {
                            context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                        }
                        Row {
                            IconButton(onClick = { summaryEditOpen = true }) {
                                Icon(
                                    imageVector = Icons.Rounded.Edit,
                                    contentDescription = stringResource(R.string.llm_summary_edit),
                                    modifier = Modifier.size(20.dp),
                                )
                            }
                            IconButton(
                                onClick = {
                                    clipboardManager?.setPrimaryClip(
                                        ClipData.newPlainText("Sona Summary", summary),
                                    )
                                },
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.ContentCopy,
                                    contentDescription = stringResource(R.string.action_copy),
                                    modifier = Modifier.size(20.dp),
                                )
                            }
                        }
                    }
                    Text(
                        text = summary,
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurface,
                    )
                }
            }
        } else if (llm.task !is LlmTaskState.Running) {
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
                }
            }
        }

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

    if (summaryEditOpen && summary != null) {
        val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
        var draftContent by remember(summary) { mutableStateOf(summary) }
        ModalBottomSheet(
            onDismissRequest = { summaryEditOpen = false },
            sheetState = sheetState,
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .imePadding()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 20.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(
                    text = stringResource(R.string.llm_summary_edit_title),
                    style = MaterialTheme.typography.titleLarge,
                    fontWeight = FontWeight.SemiBold,
                )
                OutlinedTextField(
                    value = draftContent,
                    onValueChange = { draftContent = it },
                    minLines = 6,
                    maxLines = 14,
                    modifier = Modifier.fillMaxWidth(),
                )
                Button(
                    onClick = {
                        optionsActions.onEditSummaryContent(draftContent)
                        summaryEditOpen = false
                    },
                    enabled = draftContent.isNotBlank(),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(stringResource(R.string.llm_save))
                }
                Spacer(Modifier.height(12.dp))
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
