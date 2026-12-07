package com.sona.android.app.feature.settings

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SingleLineSwitchRow
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.application.library.ProjectRecord
import com.sona.android.application.vocabulary.BUILTIN_POLISH_PRESETS
import com.sona.android.application.vocabulary.BUILTIN_SUMMARY_TEMPLATES
import com.sona.android.application.vocabulary.DictionaryDiagnosticSeverity
import com.sona.android.application.vocabulary.DictionaryScopeTarget
import com.sona.android.application.vocabulary.DictionaryTermInput
import com.sona.android.application.vocabulary.DictionaryTermTarget
import com.sona.android.application.vocabulary.PolishCustomPreset
import com.sona.android.application.vocabulary.PolishKeywordSet
import com.sona.android.application.vocabulary.SummaryCustomTemplate
import com.sona.android.application.vocabulary.VOICE_TYPING_SCOPE_ID
import com.sona.android.application.vocabulary.YamlDictionaryCodec
import com.sona.android.application.vocabulary.findTranslationLanguage

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
internal fun VocabularySettingsPane(
    state: VocabularySettingsUiState,
    actions: VocabularySettingsActions,
    modifier: Modifier = Modifier,
    extraBottomPadding: Dp = 0.dp,
) {
    var editingVisualTerm by remember { mutableStateOf<VisualDictionaryTerm?>(null) }
    var addTermDialogOpen by remember { mutableStateOf(false) }
    var polishPresetsSheetOpen by remember { mutableStateOf(false) }
    var keywordSetsSheetOpen by remember { mutableStateOf(false) }
    var languagePickerOpen by remember { mutableStateOf(false) }
    var summaryTemplatesSheetOpen by remember { mutableStateOf(false) }

    val settings = state.settings
    val terms = state.visualTerms
    val resolvedPolish = settings.resolvePolishPreset()
    val resolvedSummary = settings.resolveSummaryTemplate()
    val resolvedLanguage = findTranslationLanguage(settings.translationLanguage)

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp),
    ) {
        Spacer(Modifier.height(8.dp))

        state.errorMessage?.takeIf { it.isNotBlank() }?.let { message ->
            SettingsErrorBanner(message = message, onDismiss = actions.onDismissError)
            Spacer(Modifier.height(12.dp))
        }

        // Section 1: Unified Dictionary
        SettingsCategoryHeader(title = stringResource(R.string.vocabulary_dictionary_header))
        InsetGroupedCard {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 14.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    FilterChip(
                        selected = false,
                        onClick = { addTermDialogOpen = true },
                        label = { Text(stringResource(R.string.vocabulary_add_term)) },
                        leadingIcon = { Icon(Icons.Rounded.Add, null, Modifier.size(16.dp)) },
                    )
                    FilterChip(
                        selected = false,
                        onClick = actions.onOpenYamlEditor,
                        label = { Text(stringResource(R.string.vocabulary_yaml_editor)) },
                        leadingIcon = { Icon(Icons.Rounded.Code, null, Modifier.size(16.dp)) },
                    )
                    FilterChip(
                        selected = false,
                        onClick = actions.onOpenReplacementTester,
                        label = { Text(stringResource(R.string.vocabulary_replacement_tester)) },
                        leadingIcon = { Icon(Icons.Rounded.PlayArrow, null, Modifier.size(16.dp)) },
                    )
                }

                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    FilterChip(
                        selected = state.scopeFilter is VocabularyScopeFilter.All,
                        onClick = { actions.onSelectScopeFilter(VocabularyScopeFilter.All) },
                        label = { Text(stringResource(R.string.vocabulary_scope_all)) },
                    )
                    FilterChip(
                        selected = state.scopeFilter is VocabularyScopeFilter.Global,
                        onClick = { actions.onSelectScopeFilter(VocabularyScopeFilter.Global) },
                        label = { Text(stringResource(R.string.vocabulary_scope_global)) },
                    )
                    FilterChip(
                        selected = state.scopeFilter is VocabularyScopeFilter.VoiceTyping,
                        onClick = { actions.onSelectScopeFilter(VocabularyScopeFilter.VoiceTyping) },
                        label = { Text(stringResource(R.string.vocabulary_scope_voice_typing)) },
                    )
                    state.projects.forEach { project ->
                        FilterChip(
                            selected = (state.scopeFilter as? VocabularyScopeFilter.Project)?.id == project.id,
                            onClick = {
                                actions.onSelectScopeFilter(VocabularyScopeFilter.Project(project.id, project.name))
                            },
                            label = { Text(project.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        )
                    }
                }
            }

            if (state.diagnostics.any { it.severity == DictionaryDiagnosticSeverity.ERROR }) {
                Card(
                    shape = RoundedCornerShape(10.dp),
                    colors = CardDefaults.cardColors(
                        containerColor = MaterialTheme.colorScheme.errorContainer,
                        contentColor = MaterialTheme.colorScheme.onErrorContainer,
                    ),
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 4.dp),
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(Icons.Rounded.WarningAmber, null, Modifier.size(18.dp))
                        Spacer(Modifier.width(8.dp))
                        Text(
                            text = state.diagnostics.first {
                                it.severity == DictionaryDiagnosticSeverity.ERROR
                            }.message,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                }
            }

            if (terms.isEmpty()) {
                Text(
                    text = stringResource(R.string.vocabulary_empty_terms),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 18.dp, vertical = 14.dp),
                )
            } else {
                terms.forEach { item ->
                    TwoLineItemDivider(startIndent = 18.dp)
                    DictionaryTermRow(
                        item = item,
                        onClick = { editingVisualTerm = item },
                    )
                }
            }
        }

        Spacer(Modifier.height(22.dp))

        // Section 2: Polish Prompts & Keyword Sets
        SettingsCategoryHeader(title = stringResource(R.string.vocabulary_polish_header))
        InsetGroupedCard {
            val presetDisplay = polishPresetDisplayName(resolvedPolish.id, resolvedPolish.name)
            SingleLineSettingRow(
                headline = stringResource(R.string.vocabulary_polish_preset),
                trailingValue = presetDisplay,
                onClick = { polishPresetsSheetOpen = true },
            )
            TwoLineItemDivider(startIndent = 18.dp)
            val keywordCount = settings.polishKeywordSets.count { it.enabled }
            SingleLineSettingRow(
                headline = stringResource(R.string.vocabulary_polish_keyword_sets),
                trailingValue = keywordCount.toString(),
                onClick = { keywordSetsSheetOpen = true },
            )
        }

        Spacer(Modifier.height(22.dp))

        // Section 3: Translation & Summary Templates
        SettingsCategoryHeader(title = stringResource(R.string.vocabulary_translation_summary_header))
        InsetGroupedCard {
            SingleLineSettingRow(
                headline = stringResource(R.string.vocabulary_default_target_language),
                trailingValue = resolvedLanguage?.englishName ?: settings.translationLanguage,
                onClick = { languagePickerOpen = true },
            )
            TwoLineItemDivider(startIndent = 18.dp)
            SingleLineSwitchRow(
                headline = stringResource(R.string.vocabulary_summary_enabled),
                checked = settings.summaryEnabled,
                onCheckedChange = actions.onSetSummaryEnabled,
            )
            TwoLineItemDivider(startIndent = 18.dp)
            val summaryDisplay = summaryTemplateDisplayName(resolvedSummary.id, resolvedSummary.name)
            SingleLineSettingRow(
                headline = stringResource(R.string.vocabulary_default_summary_template),
                trailingValue = summaryDisplay,
                onClick = { summaryTemplatesSheetOpen = true },
                enabled = settings.summaryEnabled,
            )
        }

        Spacer(Modifier.height(24.dp + extraBottomPadding))
    }

    if (addTermDialogOpen || editingVisualTerm != null) {
        DictionaryTermEditorSheet(
            editingItem = editingVisualTerm,
            projects = state.projects,
            defaultScope = when (val filter = state.scopeFilter) {
                VocabularyScopeFilter.VoiceTyping -> DictionaryScopeTarget.VoiceTyping
                is VocabularyScopeFilter.Project -> DictionaryScopeTarget.Project(filter.id, filter.name)
                else -> DictionaryScopeTarget.Global
            },
            onSave = { input, scope ->
                val editing = editingVisualTerm
                if (editing == null) {
                    actions.onAddTerm(input, scope)
                } else {
                    val target = DictionaryTermTarget(
                        text = editing.term.text,
                        from = editing.term.from,
                        to = editing.term.to,
                        isReplacement = editing.term.isReplacement,
                        line = editing.term.line,
                        raw = editing.term.raw,
                    )
                    actions.onUpdateTerm(target, editing.scope, input, scope)
                }
                addTermDialogOpen = false
                editingVisualTerm = null
            },
            onDelete = editingVisualTerm?.let { editing ->
                {
                    actions.onRemoveTerm(
                        DictionaryTermTarget(
                            text = editing.term.text,
                            from = editing.term.from,
                            to = editing.term.to,
                            isReplacement = editing.term.isReplacement,
                            line = editing.term.line,
                            raw = editing.term.raw,
                        ),
                        editing.scope,
                    )
                    editingVisualTerm = null
                }
            },
            onDismiss = {
                addTermDialogOpen = false
                editingVisualTerm = null
            },
        )
    }

    if (state.yamlEditorVisible) {
        YamlDictionaryEditorSheet(
            draft = state.yamlDraft,
            diagnostics = state.yamlDraftDiagnostics,
            saving = state.saving,
            errorMessage = state.errorMessage,
            onDismissError = actions.onDismissError,
            onDraftChanged = actions.onYamlDraftChanged,
            onFormat = actions.onFormatYamlDraft,
            onSave = actions.onSaveYamlDraft,
            onDismiss = actions.onDismissYamlEditor,
        )
    }

    if (state.replacementTesterVisible) {
        ReplacementTesterSheet(
            input = state.replacementTestInput,
            output = state.replacementTestOutput,
            selectedProjectId = state.replacementTestScopeProjectId,
            projects = state.projects,
            errorMessage = state.errorMessage,
            onDismissError = actions.onDismissError,
            onInputChanged = actions.onReplacementTestInputChanged,
            onScopeChanged = actions.onReplacementTestScopeChanged,
            onRun = actions.onRunReplacementTest,
            onDismiss = actions.onDismissReplacementTester,
        )
    }

    if (polishPresetsSheetOpen) {
        PolishPresetsSheet(
            selectedPresetId = settings.polishPresetId,
            customPresets = settings.polishCustomPresets,
            onSelect = {
                actions.onSelectPolishPreset(it)
                polishPresetsSheetOpen = false
            },
            onUpsertCustom = actions.onUpsertPolishCustomPreset,
            onDeleteCustom = actions.onDeletePolishCustomPreset,
            onDismiss = { polishPresetsSheetOpen = false },
        )
    }

    if (keywordSetsSheetOpen) {
        PolishKeywordSetsSheet(
            keywordSets = settings.polishKeywordSets,
            onUpsertSet = actions.onUpsertPolishKeywordSet,
            onDeleteSet = actions.onDeletePolishKeywordSet,
            onDismiss = { keywordSetsSheetOpen = false },
        )
    }

    if (languagePickerOpen) {
        TranslationLanguagePickerSheet(
            title = stringResource(R.string.vocabulary_default_target_language),
            selectedCode = settings.translationLanguage,
            includeAutoOption = false,
            onSelect = { option ->
                if (option != null) {
                    actions.onSelectTranslationLanguage(option.code)
                }
                languagePickerOpen = false
            },
            onDismiss = { languagePickerOpen = false },
        )
    }

    if (summaryTemplatesSheetOpen) {
        SummaryTemplatesSheet(
            selectedTemplateId = settings.summaryTemplateId,
            customTemplates = settings.summaryCustomTemplates,
            onSelect = {
                actions.onSelectSummaryTemplate(it)
                summaryTemplatesSheetOpen = false
            },
            onUpsertCustom = actions.onUpsertSummaryCustomTemplate,
            onDeleteCustom = actions.onDeleteSummaryCustomTemplate,
            onDismiss = { summaryTemplatesSheetOpen = false },
        )
    }
}

@Composable
private fun DictionaryTermRow(
    item: VisualDictionaryTerm,
    onClick: () -> Unit,
) {
    val term = item.term
    val scopeBadge = when (item.scope) {
        DictionaryScopeTarget.Global -> stringResource(R.string.vocabulary_scope_global)
        DictionaryScopeTarget.VoiceTyping -> stringResource(R.string.vocabulary_scope_voice_typing)
        is DictionaryScopeTarget.Project -> item.scopeLabel
    }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(horizontal = 18.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            if (term.isReplacement) {
                Text(
                    text = "${term.from.orEmpty()} -> ${term.to.orEmpty()}",
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.Medium,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            } else {
                val (word, weight) = YamlDictionaryCodec.extractHotwordWeight(term.text)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        text = word,
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (weight != null) {
                        Surface(
                            shape = RoundedCornerShape(8.dp),
                            color = MaterialTheme.colorScheme.secondaryContainer,
                        ) {
                            Text(
                                text = ":${"%.1f".format(java.util.Locale.US, weight)}",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSecondaryContainer,
                                modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                            )
                        }
                    }
                }
            }
            Text(
                text = if (term.isReplacement) {
                    stringResource(R.string.vocabulary_type_replacement)
                } else {
                    stringResource(R.string.vocabulary_type_hotword)
                },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Spacer(Modifier.width(8.dp))
        Surface(
            shape = RoundedCornerShape(10.dp),
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
        ) {
            Text(
                text = scopeBadge,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
            )
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun DictionaryTermEditorSheet(
    editingItem: VisualDictionaryTerm?,
    projects: List<ProjectRecord>,
    defaultScope: DictionaryScopeTarget,
    onSave: (DictionaryTermInput, DictionaryScopeTarget) -> Unit,
    onDelete: (() -> Unit)?,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val initialTerm = editingItem?.term
    val (initialWord, initialWeight) = remember(editingItem) {
        if (initialTerm != null && !initialTerm.isReplacement) {
            YamlDictionaryCodec.extractHotwordWeight(initialTerm.text)
        } else {
            "" to null
        }
    }

    var isReplacement by remember(editingItem) { mutableStateOf(initialTerm?.isReplacement ?: false) }
    var hotwordText by remember(editingItem) { mutableStateOf(initialWord) }
    var weightText by remember(editingItem) { mutableStateOf(initialWeight?.toString().orEmpty()) }
    var fromText by remember(editingItem) { mutableStateOf(initialTerm?.from.orEmpty()) }
    var toText by remember(editingItem) { mutableStateOf(initialTerm?.to.orEmpty()) }
    var selectedScope by remember(editingItem) { mutableStateOf(editingItem?.scope ?: defaultScope) }

    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheetState) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = stringResource(
                    if (editingItem == null) R.string.vocabulary_add_term else R.string.vocabulary_edit_term,
                ),
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.SemiBold,
            )

            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(
                    selected = !isReplacement,
                    onClick = { isReplacement = false },
                    label = { Text(stringResource(R.string.vocabulary_type_hotword)) },
                )
                FilterChip(
                    selected = isReplacement,
                    onClick = { isReplacement = true },
                    label = { Text(stringResource(R.string.vocabulary_type_replacement)) },
                )
            }

            Text(
                text = stringResource(R.string.vocabulary_scope_label),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.primary,
            )
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                FilterChip(
                    selected = selectedScope is DictionaryScopeTarget.Global,
                    onClick = { selectedScope = DictionaryScopeTarget.Global },
                    label = { Text(stringResource(R.string.vocabulary_scope_global)) },
                )
                FilterChip(
                    selected = selectedScope is DictionaryScopeTarget.VoiceTyping,
                    onClick = { selectedScope = DictionaryScopeTarget.VoiceTyping },
                    label = { Text(stringResource(R.string.vocabulary_scope_voice_typing)) },
                )
                projects.forEach { project ->
                    FilterChip(
                        selected = (selectedScope as? DictionaryScopeTarget.Project)?.id == project.id,
                        onClick = { selectedScope = DictionaryScopeTarget.Project(project.id, project.name) },
                        label = { Text(project.name) },
                    )
                }
            }

            val trimmedWeight = weightText.trim()
            val parsedWeight = trimmedWeight.toDoubleOrNull()
            val isWeightValid = isReplacement ||
                trimmedWeight.isEmpty() ||
                (parsedWeight != null && parsedWeight.isFinite() && parsedWeight > 0.0)

            if (!isReplacement) {
                OutlinedTextField(
                    value = hotwordText,
                    onValueChange = { hotwordText = it },
                    label = { Text(stringResource(R.string.vocabulary_hotword_label)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = weightText,
                    onValueChange = { weightText = it },
                    label = { Text(stringResource(R.string.vocabulary_hotword_weight_label)) },
                    placeholder = { Text("2.0") },
                    isError = !isWeightValid,
                    supportingText = if (!isWeightValid) {
                        { Text(stringResource(R.string.vocabulary_invalid_weight)) }
                    } else {
                        null
                    },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal),
                    modifier = Modifier.fillMaxWidth(),
                )
            } else {
                OutlinedTextField(
                    value = fromText,
                    onValueChange = { fromText = it },
                    label = { Text(stringResource(R.string.vocabulary_replace_from)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = toText,
                    onValueChange = { toText = it },
                    label = { Text(stringResource(R.string.vocabulary_replace_to)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            }

            val canSave = if (isReplacement) {
                fromText.isNotBlank() && toText.isNotBlank()
            } else {
                hotwordText.isNotBlank() && isWeightValid
            }
            Button(
                onClick = {
                    val weight = parsedWeight?.takeIf { it.isFinite() && it > 0.0 }
                    onSave(
                        DictionaryTermInput(
                            text = hotwordText.trim(),
                            from = fromText.trim(),
                            to = toText.trim(),
                            isReplacement = isReplacement,
                            weight = weight,
                        ),
                        selectedScope,
                    )
                },
                enabled = canSave,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(R.string.llm_save))
            }

            if (onDelete != null) {
                OutlinedButton(
                    onClick = onDelete,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(Icons.Rounded.DeleteOutline, null, Modifier.size(18.dp), tint = MaterialTheme.colorScheme.error)
                    Spacer(Modifier.width(6.dp))
                    Text(stringResource(R.string.action_delete), color = MaterialTheme.colorScheme.error)
                }
            }
            Spacer(Modifier.height(12.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun YamlDictionaryEditorSheet(
    draft: String,
    diagnostics: List<com.sona.android.application.vocabulary.DictionaryDiagnostic>,
    saving: Boolean,
    errorMessage: String?,
    onDismissError: () -> Unit,
    onDraftChanged: (String) -> Unit,
    onFormat: () -> Unit,
    onSave: () -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheetState) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = stringResource(R.string.vocabulary_yaml_editor),
                    style = MaterialTheme.typography.titleLarge,
                    fontWeight = FontWeight.SemiBold,
                )
                TextButton(onClick = onFormat) {
                    Text(stringResource(R.string.vocabulary_yaml_format))
                }
            }

            errorMessage?.takeIf { it.isNotBlank() }?.let { message ->
                SettingsErrorBanner(message = message, onDismiss = onDismissError)
            }

            OutlinedTextField(
                value = draft,
                onValueChange = onDraftChanged,
                placeholder = { Text(stringResource(R.string.vocabulary_yaml_placeholder)) },
                textStyle = TextStyle(fontFamily = FontFamily.Monospace),
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 220.dp, max = 360.dp),
            )

            if (diagnostics.isEmpty()) {
                Text(
                    text = stringResource(R.string.vocabulary_yaml_valid),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.primary,
                )
            } else {
                diagnostics.take(4).forEach { diag ->
                    Text(
                        text = "L${diag.line}: ${diag.message}",
                        style = MaterialTheme.typography.bodySmall,
                        color = if (diag.severity == DictionaryDiagnosticSeverity.ERROR) {
                            MaterialTheme.colorScheme.error
                        } else {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        },
                    )
                }
            }

            Button(
                onClick = onSave,
                enabled = !saving,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(R.string.llm_save))
            }
            Spacer(Modifier.height(12.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ReplacementTesterSheet(
    input: String,
    output: String,
    selectedProjectId: String?,
    projects: List<ProjectRecord>,
    errorMessage: String?,
    onDismissError: () -> Unit,
    onInputChanged: (String) -> Unit,
    onScopeChanged: (String?) -> Unit,
    onRun: () -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheetState) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = stringResource(R.string.vocabulary_replacement_tester),
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.SemiBold,
            )

            errorMessage?.takeIf { it.isNotBlank() }?.let { message ->
                SettingsErrorBanner(message = message, onDismiss = onDismissError)
            }

            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                FilterChip(
                    selected = selectedProjectId == null,
                    onClick = { onScopeChanged(null) },
                    label = { Text(stringResource(R.string.vocabulary_scope_global)) },
                )
                FilterChip(
                    selected = selectedProjectId == VOICE_TYPING_SCOPE_ID,
                    onClick = { onScopeChanged(VOICE_TYPING_SCOPE_ID) },
                    label = { Text(stringResource(R.string.vocabulary_scope_voice_typing)) },
                )
                projects.forEach { project ->
                    FilterChip(
                        selected = selectedProjectId == project.id,
                        onClick = { onScopeChanged(project.id) },
                        label = { Text(project.name) },
                    )
                }
            }

            OutlinedTextField(
                value = input,
                onValueChange = onInputChanged,
                label = { Text(stringResource(R.string.vocabulary_test_input_label)) },
                minLines = 3,
                maxLines = 6,
                modifier = Modifier.fillMaxWidth(),
            )

            OutlinedTextField(
                value = output,
                onValueChange = {},
                readOnly = true,
                label = { Text(stringResource(R.string.vocabulary_test_output_label)) },
                minLines = 3,
                maxLines = 6,
                modifier = Modifier.fillMaxWidth(),
            )

            Button(onClick = onRun, modifier = Modifier.fillMaxWidth()) {
                Text(stringResource(R.string.vocabulary_test_run))
            }
            Spacer(Modifier.height(12.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PolishPresetsSheet(
    selectedPresetId: String,
    customPresets: List<PolishCustomPreset>,
    onSelect: (String) -> Unit,
    onUpsertCustom: (PolishCustomPreset) -> Unit,
    onDeleteCustom: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var editingPreset by remember { mutableStateOf<PolishCustomPreset?>(null) }
    var draftName by remember { mutableStateOf("") }
    var draftContext by remember { mutableStateOf("") }

    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheetState) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text(
                text = stringResource(R.string.vocabulary_polish_preset),
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.SemiBold,
            )

            BUILTIN_POLISH_PRESETS.forEach { preset ->
                val selected = preset.id == selectedPresetId
                PresetRow(
                    title = polishPresetDisplayName(preset.id, preset.defaultName),
                    subtitle = null,
                    selected = selected,
                    onClick = { onSelect(preset.id) },
                )
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))
            }

            customPresets.forEach { preset ->
                val selected = preset.id == selectedPresetId
                PresetRow(
                    title = preset.name,
                    subtitle = preset.context,
                    selected = selected,
                    onClick = { onSelect(preset.id) },
                    onEdit = {
                        editingPreset = preset
                        draftName = preset.name
                        draftContext = preset.context
                    },
                    onDelete = {
                        if (editingPreset?.id == preset.id) {
                            editingPreset = null
                        }
                        onDeleteCustom(preset.id)
                    },
                )
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))
            }

            if (editingPreset != null) {
                OutlinedTextField(
                    value = draftName,
                    onValueChange = { draftName = it },
                    label = { Text(stringResource(R.string.vocabulary_polish_preset_name)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = draftContext,
                    onValueChange = { draftContext = it },
                    label = { Text(stringResource(R.string.vocabulary_polish_preset_context)) },
                    minLines = 3,
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(onClick = { editingPreset = null }, modifier = Modifier.weight(1f)) {
                        Text(stringResource(R.string.action_cancel))
                    }
                    Button(
                        onClick = {
                            val current = editingPreset ?: return@Button
                            onUpsertCustom(current.copy(name = draftName.trim(), context = draftContext.trim()))
                            editingPreset = null
                        },
                        enabled = draftName.isNotBlank() && draftContext.isNotBlank(),
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(stringResource(R.string.llm_save))
                    }
                }
            } else {
                OutlinedButton(
                    onClick = {
                        editingPreset = PolishCustomPreset(id = "", name = "", context = "")
                        draftName = ""
                        draftContext = ""
                    },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(Icons.Rounded.Add, null, Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(stringResource(R.string.vocabulary_polish_add_preset))
                }
            }
            Spacer(Modifier.height(12.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PolishKeywordSetsSheet(
    keywordSets: List<PolishKeywordSet>,
    onUpsertSet: (PolishKeywordSet) -> Unit,
    onDeleteSet: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var editingSet by remember { mutableStateOf<PolishKeywordSet?>(null) }
    var draftName by remember { mutableStateOf("") }
    var draftKeywords by remember { mutableStateOf("") }

    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheetState) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text(
                text = stringResource(R.string.vocabulary_polish_keyword_sets),
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.SemiBold,
            )

            keywordSets.forEach { set ->
                PresetRow(
                    title = set.name,
                    subtitle = set.keywords,
                    selected = false,
                    enabled = set.enabled,
                    onEnabledChanged = { enabled -> onUpsertSet(set.copy(enabled = enabled)) },
                    onClick = {
                        editingSet = set
                        draftName = set.name
                        draftKeywords = set.keywords
                    },
                    onEdit = {
                        editingSet = set
                        draftName = set.name
                        draftKeywords = set.keywords
                    },
                    onDelete = {
                        if (editingSet?.id == set.id) {
                            editingSet = null
                        }
                        onDeleteSet(set.id)
                    },
                )
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))
            }

            if (editingSet != null) {
                OutlinedTextField(
                    value = draftName,
                    onValueChange = { draftName = it },
                    label = { Text(stringResource(R.string.vocabulary_polish_keywords_name)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = draftKeywords,
                    onValueChange = { draftKeywords = it },
                    label = { Text(stringResource(R.string.vocabulary_polish_keywords_hint)) },
                    minLines = 2,
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(onClick = { editingSet = null }, modifier = Modifier.weight(1f)) {
                        Text(stringResource(R.string.action_cancel))
                    }
                    Button(
                        onClick = {
                            val current = editingSet ?: return@Button
                            onUpsertSet(current.copy(name = draftName.trim(), keywords = draftKeywords.trim()))
                            editingSet = null
                        },
                        enabled = draftName.isNotBlank() && draftKeywords.isNotBlank(),
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(stringResource(R.string.llm_save))
                    }
                }
            } else {
                OutlinedButton(
                    onClick = {
                        editingSet = PolishKeywordSet(id = "", name = "", keywords = "", enabled = true)
                        draftName = ""
                        draftKeywords = ""
                    },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(Icons.Rounded.Add, null, Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(stringResource(R.string.vocabulary_polish_add_keywords))
                }
            }
            Spacer(Modifier.height(12.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SummaryTemplatesSheet(
    selectedTemplateId: String,
    customTemplates: List<SummaryCustomTemplate>,
    onSelect: (String) -> Unit,
    onUpsertCustom: (SummaryCustomTemplate) -> Unit,
    onDeleteCustom: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var editingTemplate by remember { mutableStateOf<SummaryCustomTemplate?>(null) }
    var draftName by remember { mutableStateOf("") }
    var draftInstructions by remember { mutableStateOf("") }

    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheetState) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text(
                text = stringResource(R.string.vocabulary_default_summary_template),
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.SemiBold,
            )

            BUILTIN_SUMMARY_TEMPLATES.forEach { tpl ->
                PresetRow(
                    title = summaryTemplateDisplayName(tpl.id, tpl.defaultName),
                    subtitle = tpl.instructions,
                    selected = tpl.id == selectedTemplateId,
                    onClick = { onSelect(tpl.id) },
                )
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))
            }

            customTemplates.forEach { tpl ->
                PresetRow(
                    title = tpl.name,
                    subtitle = tpl.instructions,
                    selected = tpl.id == selectedTemplateId,
                    onClick = { onSelect(tpl.id) },
                    onEdit = {
                        editingTemplate = tpl
                        draftName = tpl.name
                        draftInstructions = tpl.instructions
                    },
                    onDelete = {
                        if (editingTemplate?.id == tpl.id) {
                            editingTemplate = null
                        }
                        onDeleteCustom(tpl.id)
                    },
                )
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))
            }

            if (editingTemplate != null) {
                OutlinedTextField(
                    value = draftName,
                    onValueChange = { draftName = it },
                    label = { Text(stringResource(R.string.vocabulary_summary_template_name)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = draftInstructions,
                    onValueChange = { draftInstructions = it },
                    label = { Text(stringResource(R.string.vocabulary_summary_template_instructions)) },
                    minLines = 3,
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(onClick = { editingTemplate = null }, modifier = Modifier.weight(1f)) {
                        Text(stringResource(R.string.action_cancel))
                    }
                    Button(
                        onClick = {
                            val current = editingTemplate ?: return@Button
                            onUpsertCustom(
                                current.copy(
                                    name = draftName.trim(),
                                    instructions = draftInstructions.trim(),
                                ),
                            )
                            editingTemplate = null
                        },
                        enabled = draftName.isNotBlank() && draftInstructions.isNotBlank(),
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(stringResource(R.string.llm_save))
                    }
                }
            } else {
                OutlinedButton(
                    onClick = {
                        editingTemplate = SummaryCustomTemplate(id = "", name = "", instructions = "")
                        draftName = ""
                        draftInstructions = ""
                    },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(Icons.Rounded.Add, null, Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(stringResource(R.string.vocabulary_summary_add_template))
                }
            }
            Spacer(Modifier.height(12.dp))
        }
    }
}

@Composable
private fun PresetRow(
    title: String,
    subtitle: String?,
    selected: Boolean,
    onClick: () -> Unit,
    enabled: Boolean? = null,
    onEnabledChanged: ((Boolean) -> Unit)? = null,
    onEdit: (() -> Unit)? = null,
    onDelete: (() -> Unit)? = null,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                text = title,
                style = MaterialTheme.typography.titleSmall,
                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                color = if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
            )
            if (!subtitle.isNullOrBlank()) {
                Text(
                    text = subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (enabled != null && onEnabledChanged != null) {
            Switch(
                checked = enabled,
                onCheckedChange = onEnabledChanged,
                modifier = Modifier.padding(end = 4.dp),
            )
        }
        if (selected) {
            Icon(Icons.Rounded.Check, null, tint = MaterialTheme.colorScheme.primary)
        }
        if (onEdit != null) {
            IconButton(onClick = onEdit) {
                Icon(
                    Icons.Rounded.Edit,
                    contentDescription = stringResource(R.string.action_edit),
                    modifier = Modifier.size(18.dp),
                )
            }
        }
        if (onDelete != null) {
            IconButton(onClick = onDelete) {
                Icon(
                    Icons.Rounded.DeleteOutline,
                    contentDescription = stringResource(R.string.action_delete),
                    tint = MaterialTheme.colorScheme.error,
                    modifier = Modifier.size(18.dp),
                )
            }
        }
    }
}

@Composable
internal fun polishPresetDisplayName(id: String, fallback: String): String = when (id) {
    "clean" -> stringResource(R.string.vocabulary_polish_preset_clean)
    "verbatim" -> stringResource(R.string.vocabulary_polish_preset_verbatim)
    "formal" -> stringResource(R.string.vocabulary_polish_preset_formal)
    else -> fallback
}

@Composable
internal fun summaryTemplateDisplayName(id: String, fallback: String): String = when (id) {
    "general" -> stringResource(R.string.vocabulary_summary_template_general)
    "meeting" -> stringResource(R.string.vocabulary_summary_template_meeting)
    "lecture" -> stringResource(R.string.vocabulary_summary_template_lecture)
    else -> fallback
}
