package com.sona.android.app.feature.settings

import androidx.annotation.StringRes
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Bolt
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.CloudDownload
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.component.SonaSingleChoiceDialog
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.application.llm.DEFAULT_LLM_TEMPERATURE
import com.sona.android.application.llm.LlmConfig
import com.sona.android.application.llm.LlmCustomProvider
import com.sona.android.application.llm.LlmCustomProviderStrategy
import com.sona.android.application.llm.LlmFailureCategory
import com.sona.android.application.llm.LlmFeatureBinding
import com.sona.android.application.llm.LlmFeatureSlot
import com.sona.android.application.llm.LlmModelCapabilities
import com.sona.android.application.llm.LlmModelMetadata
import com.sona.android.application.llm.LlmProviderCatalog
import com.sona.android.application.llm.LlmProviderCategory
import com.sona.android.application.llm.LlmProviderDescriptor
import com.sona.android.application.llm.LlmReasoningLevel
import kotlin.math.roundToInt

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
internal fun LlmSettingsPane(
    state: LlmSettingsUiState,
    actions: LlmSettingsActions,
    modifier: Modifier = Modifier,
    extraBottomPadding: Dp = 0.dp,
) {
    var timeoutDialogOpen by remember { mutableStateOf(false) }
    var clearAllConfirmOpen by remember { mutableStateOf(false) }

    val catalog = state.catalog
    val configuredProviders = remember(catalog, state.serviceSettings, state.configuredCredentialIds) {
        catalog.filter { it.id != "google_translate_free" && state.isProviderConfigured(it) }
    }
    val configuredIds = remember(configuredProviders) {
        configuredProviders.mapTo(mutableSetOf()) { it.id }
    }
    val customCatalog = remember(catalog, configuredIds) {
        catalog.filter { it.isCustom && it.id !in configuredIds }
    }
    val unconfiguredBuiltinLlm = remember(catalog, configuredIds) {
        catalog.filter {
            !it.isCustom && it.category == LlmProviderCategory.LLM && it.id !in configuredIds
        }
    }
    val translationProviders = remember(catalog, configuredIds) {
        catalog.filter {
            !it.isCustom && it.category == LlmProviderCategory.TRANSLATION && it.id !in configuredIds
        }
    }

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

        // Group 1: Feature Bindings (Polish, Translation, Summary)
        SettingsCategoryHeader(title = stringResource(R.string.llm_bindings_header))
        InsetGroupedCard {
            LlmFeatureSlot.entries.forEachIndexed { idx, slot ->
                if (idx > 0) TwoLineItemDivider(startIndent = 18.dp)
                val binding = state.serviceSettings.selections.bindingFor(slot)
                val entry = binding.modelId?.let { state.serviceSettings.models[it] }
                val summaryValue = if (entry != null) {
                    val descriptor = state.descriptorFor(entry.provider)
                    val providerLabel = llmProviderDisplayName(entry.provider, descriptor?.displayName ?: entry.provider)
                    val isTranslationOnly = LlmProviderCatalog.isTranslationOnlyProvider(entry.provider)
                    if (isTranslationOnly) {
                        providerLabel
                    } else if (!LlmModelCapabilities.supportsTemperature(entry)) {
                        "${entry.model} ($providerLabel)"
                    } else {
                        val temp = binding.temperature ?: DEFAULT_LLM_TEMPERATURE
                        val tempText = "%.1f".format(java.util.Locale.US, temp)
                        "${entry.model} ($providerLabel · $tempText)"
                    }
                } else {
                    stringResource(R.string.llm_not_bound)
                }
                SingleLineSettingRow(
                    headline = featureSlotTitle(slot),
                    trailingValue = summaryValue,
                    onClick = { actions.onOpenFeatureBinding(slot) },
                )
            }
        }

        Spacer(Modifier.height(22.dp))

        // Group 2: Configured Providers
        if (configuredProviders.isNotEmpty()) {
            SettingsCategoryHeader(title = stringResource(R.string.llm_providers_configured_header))
            InsetGroupedCard {
                configuredProviders.forEachIndexed { index, descriptor ->
                    if (index > 0) TwoLineItemDivider(startIndent = 18.dp)
                    ProviderSummaryRow(
                        descriptor = descriptor,
                        modelCount = state.serviceSettings.modelsForProvider(descriptor.id).size,
                        testState = state.testStates[descriptor.id],
                        onClick = { actions.onOpenProvider(descriptor.id) },
                    )
                }
            }
            Spacer(Modifier.height(22.dp))
        }

        // Group 3: Custom Providers
        SettingsCategoryHeader(title = stringResource(R.string.llm_providers_custom_header))
        InsetGroupedCard {
            customCatalog.forEachIndexed { index, descriptor ->
                if (index > 0) TwoLineItemDivider(startIndent = 18.dp)
                ProviderSummaryRow(
                    descriptor = descriptor,
                    modelCount = state.serviceSettings.modelsForProvider(descriptor.id).size,
                    testState = state.testStates[descriptor.id],
                    onClick = { actions.onOpenProvider(descriptor.id) },
                )
            }
            if (customCatalog.isNotEmpty()) {
                TwoLineItemDivider(startIndent = 18.dp)
            }
            SingleLineSettingRow(
                headline = stringResource(R.string.llm_add_custom_provider),
                leadingContent = {
                    Icon(
                        imageVector = Icons.Rounded.Add,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.primary,
                    )
                },
                onClick = { actions.onOpenAddCustomProvider(null) },
            )
        }

        Spacer(Modifier.height(22.dp))

        // Group 4: Translation-only Providers
        if (translationProviders.isNotEmpty()) {
            SettingsCategoryHeader(title = stringResource(R.string.llm_providers_translation_header))
            InsetGroupedCard {
                translationProviders.forEachIndexed { index, descriptor ->
                    if (index > 0) TwoLineItemDivider(startIndent = 18.dp)
                    ProviderSummaryRow(
                        descriptor = descriptor,
                        modelCount = if (state.isProviderConfigured(descriptor)) 1 else 0,
                        testState = state.testStates[descriptor.id],
                        onClick = { actions.onOpenProvider(descriptor.id) },
                    )
                }
            }

            Spacer(Modifier.height(22.dp))
        }

        // Group 5: Built-in Remote LLM Providers
        if (unconfiguredBuiltinLlm.isNotEmpty()) {
            SettingsCategoryHeader(title = stringResource(R.string.llm_providers_builtin_header))
            InsetGroupedCard {
                unconfiguredBuiltinLlm.forEachIndexed { index, descriptor ->
                    if (index > 0) TwoLineItemDivider(startIndent = 18.dp)
                    ProviderSummaryRow(
                        descriptor = descriptor,
                        modelCount = state.serviceSettings.modelsForProvider(descriptor.id).size,
                        testState = state.testStates[descriptor.id],
                        onClick = { actions.onOpenProvider(descriptor.id) },
                    )
                }
            }
            Spacer(Modifier.height(22.dp))
        }

        // Group 6: Global LLM Parameters
        SettingsCategoryHeader(title = stringResource(R.string.llm_global_settings_header))
        InsetGroupedCard {
            val timeoutSeconds = state.serviceSettings.requestTimeoutSeconds
            SingleLineSettingRow(
                headline = stringResource(R.string.llm_request_timeout),
                trailingValue = stringResource(R.string.llm_request_timeout_seconds, timeoutSeconds),
                onClick = { timeoutDialogOpen = true },
            )
            TwoLineItemDivider(startIndent = 18.dp)
            SingleLineSettingRow(
                headline = stringResource(R.string.llm_clear_all),
                trailingContent = {
                    Icon(
                        imageVector = Icons.Rounded.DeleteOutline,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.error,
                    )
                },
                showDefaultTrailingChevron = false,
                onClick = { clearAllConfirmOpen = true },
            )
        }

        Spacer(Modifier.height(24.dp + extraBottomPadding))
    }

    // BottomSheet 1: Feature Binding & Inference Parameters
    state.editingFeatureSlot?.let { slot ->
        FeatureBindingSheet(
            slot = slot,
            binding = state.serviceSettings.selections.bindingFor(slot),
            availableModels = state.availableModelsForFeature(slot),
            saving = state.saving,
            errorMessage = state.errorMessage,
            onDismissError = actions.onDismissError,
            providerLabel = { providerId ->
                state.descriptorFor(providerId)?.displayName ?: providerId
            },
            onSave = { updated -> actions.onSaveFeatureBinding(slot, updated) },
            onDismiss = actions.onDismissFeatureBinding,
        )
    }

    // BottomSheet 2: Provider Configuration, Models & Connection Test
    state.editingProviderId?.let { providerId ->
        val descriptor = state.descriptorFor(providerId) ?: LlmProviderDescriptor(id = providerId)
        val configuredModels = state.serviceSettings.modelsForProvider(providerId)
        val customMeta = state.serviceSettings.customProviders[providerId]
        ProviderConfigSheet(
            descriptor = descriptor,
            customProvider = customMeta,
            state = state,
            configuredModels = configuredModels,
            actions = actions,
        )
    }

    // BottomSheet 3: Add/Edit Custom Provider
    if (state.addCustomProviderSheetVisible) {
        CustomProviderSheet(
            existing = state.editingCustomProvider,
            existingSetting = state.editingCustomProvider?.id?.let { state.serviceSettings.providers[it] },
            hasStoredApiKey = state.editingCustomProvider?.id?.let { it in state.configuredCredentialIds } == true,
            saving = state.saving,
            errorMessage = state.errorMessage,
            onDismissError = actions.onDismissError,
            onSave = actions.onSaveCustomProvider,
            onDelete = state.editingCustomProvider?.let { custom ->
                { actions.onDeleteCustomProvider(custom.id) }
            },
            onDismiss = actions.onDismissCustomProviderSheet,
        )
    }

    if (timeoutDialogOpen) {
        val options = listOf(30, 60, 120, 180, 300, 600)
        val current = state.serviceSettings.requestTimeoutSeconds
        SonaSingleChoiceDialog(
            title = stringResource(R.string.llm_request_timeout),
            options = options.map { SonaOptionItem(value = it, label = "${it}s") },
            selectedValue = current,
            onSelect = {
                actions.onSaveTimeoutSeconds(it)
                timeoutDialogOpen = false
            },
            onDismiss = { timeoutDialogOpen = false },
        )
    }

    if (clearAllConfirmOpen) {
        AlertDialog(
            onDismissRequest = { clearAllConfirmOpen = false },
            title = { Text(stringResource(R.string.llm_clear_confirm_title)) },
            text = { Text(stringResource(R.string.llm_clear_confirm_message)) },
            confirmButton = {
                TextButton(
                    onClick = {
                        clearAllConfirmOpen = false
                        actions.onClearAll()
                    },
                ) {
                    Text(stringResource(R.string.action_delete), color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = {
                TextButton(onClick = { clearAllConfirmOpen = false }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }
}

@Composable
private fun ProviderSummaryRow(
    descriptor: LlmProviderDescriptor,
    modelCount: Int,
    testState: LlmConnectionTestState?,
    onClick: () -> Unit,
) {
    val label = llmProviderDisplayName(descriptor.id, descriptor.displayName)
    val trailing = when (testState) {
        LlmConnectionTestState.Testing -> stringResource(R.string.llm_testing_connection)
        is LlmConnectionTestState.Success -> stringResource(R.string.llm_test_success_latency, testState.latencyMs)
        is LlmConnectionTestState.Error -> stringResource(llmFailureStringRes(testState.category))
        null -> if (modelCount > 0) {
            pluralStringResource(R.plurals.llm_configured_models_count, modelCount, modelCount)
        } else {
            null
        }
    }
    SingleLineSettingRow(
        headline = label,
        trailingValue = trailing,
        onClick = onClick,
    )
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun FeatureBindingSheet(
    slot: LlmFeatureSlot,
    binding: LlmFeatureBinding,
    availableModels: List<com.sona.android.application.llm.LlmModelEntry>,
    saving: Boolean,
    errorMessage: String?,
    onDismissError: () -> Unit,
    providerLabel: (String) -> String,
    onSave: (LlmFeatureBinding) -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var selectedModelId by remember(binding) { mutableStateOf(binding.modelId) }
    var temperatureEnabled by remember(binding) { mutableStateOf(binding.temperature != null) }
    var temperatureValue by remember(binding) {
        mutableFloatStateOf(binding.temperature ?: DEFAULT_LLM_TEMPERATURE)
    }
    var reasoningEnabled by remember(binding) { mutableStateOf(binding.reasoningEnabled == true) }
    var reasoningLevel by remember(binding) {
        mutableStateOf(binding.reasoningLevel ?: LlmReasoningLevel.MEDIUM.wireValue)
    }
    var reasoningBudgetText by remember(binding) {
        mutableStateOf(binding.reasoningBudget?.toString().orEmpty())
    }

    val selectedEntry = selectedModelId?.let { id -> availableModels.firstOrNull { it.id == id } }
    val supportsTemperature = LlmModelCapabilities.supportsTemperature(selectedEntry)
    val supportsReasoning = LlmModelCapabilities.supportsReasoning(selectedEntry)
    val reasoningMode = selectedEntry?.metadata?.reasoningMode
    val supportedLevels = LlmModelCapabilities.supportedReasoningLevels(selectedEntry)
    val isBudgetMode = reasoningMode?.type == "budget"
    val minBudget = reasoningMode?.minBudget ?: 1024
    val maxBudget = reasoningMode?.maxBudget ?: 65536
    val defaultBudget = reasoningMode?.defaultBudget ?: 8192
    val trimmedBudget = reasoningBudgetText.trim()
    val parsedBudget = trimmedBudget.toIntOrNull()
    val isBudgetValid = !supportsReasoning || !reasoningEnabled || !isBudgetMode ||
        trimmedBudget.isEmpty() ||
        (parsedBudget != null && parsedBudget in minBudget..maxBudget)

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
                text = featureSlotTitle(slot),
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.SemiBold,
            )

            errorMessage?.takeIf { it.isNotBlank() }?.let { message ->
                SettingsErrorBanner(message = message, onDismiss = onDismissError)
            }

            if (availableModels.isEmpty()) {
                Text(
                    text = stringResource(R.string.llm_configure_prompt),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            } else {
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    FilterChip(
                        selected = selectedModelId == null,
                        onClick = {
                            selectedModelId = null
                            temperatureEnabled = false
                            reasoningEnabled = false
                        },
                        label = { Text(stringResource(R.string.llm_not_bound)) },
                    )
                    availableModels.forEach { entry ->
                        val pName = llmProviderDisplayName(entry.provider, providerLabel(entry.provider))
                        val label = if (entry.model == entry.provider) pName else "${entry.model} · $pName"
                        FilterChip(
                            selected = selectedModelId == entry.id,
                            onClick = {
                                if (selectedModelId != entry.id) {
                                    selectedModelId = entry.id
                                    if (!LlmModelCapabilities.supportsTemperature(entry)) {
                                        temperatureEnabled = false
                                    }
                                    if (!LlmModelCapabilities.supportsReasoning(entry)) {
                                        reasoningEnabled = false
                                    } else {
                                        val nextSupported = LlmModelCapabilities.supportedReasoningLevels(entry)
                                        if (nextSupported.none { it.wireValue == reasoningLevel }) {
                                            reasoningLevel = LlmModelCapabilities.defaultReasoningLevel(entry)
                                        }
                                        val nextMode = entry.metadata?.reasoningMode
                                        if (nextMode?.type == "budget") {
                                            val currentBudget = reasoningBudgetText.trim().toIntOrNull()
                                            val nextMin = nextMode.minBudget ?: 1024
                                            val nextMax = nextMode.maxBudget ?: 65536
                                            if (currentBudget == null || currentBudget !in nextMin..nextMax) {
                                                reasoningBudgetText = (nextMode.defaultBudget ?: 8192).toString()
                                            }
                                        }
                                    }
                                }
                            },
                            label = { Text(label, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        )
                    }
                }
            }

            if (supportsTemperature) {
                // Temperature
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = if (temperatureEnabled) {
                            "${stringResource(R.string.llm_temperature)}: ${"%.1f".format(java.util.Locale.US, temperatureValue)}"
                        } else {
                            "${stringResource(R.string.llm_temperature)}: ${stringResource(R.string.llm_temperature_auto)}"
                        },
                        style = MaterialTheme.typography.titleSmall,
                    )
                    Switch(
                        checked = temperatureEnabled,
                        onCheckedChange = { temperatureEnabled = it },
                    )
                }
                if (temperatureEnabled) {
                    Slider(
                        value = temperatureValue,
                        onValueChange = { temperatureValue = (it * 10f).roundToInt() / 10f },
                        valueRange = 0f..2f,
                        steps = 19,
                    )
                }
            }

            if (supportsReasoning) {
                // Reasoning
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = stringResource(R.string.llm_reasoning_enabled),
                        style = MaterialTheme.typography.titleSmall,
                    )
                    Switch(
                        checked = reasoningEnabled,
                        onCheckedChange = { enabled ->
                            reasoningEnabled = enabled
                            if (enabled && isBudgetMode && reasoningBudgetText.isBlank()) {
                                reasoningBudgetText = defaultBudget.toString()
                            }
                        },
                    )
                }
                if (reasoningEnabled) {
                    when (reasoningMode?.type) {
                        "none" -> {
                            Surface(
                                shape = RoundedCornerShape(10.dp),
                                color = MaterialTheme.colorScheme.surfaceContainerHigh,
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                Text(
                                    text = stringResource(R.string.llm_builtin_reasoning_hint),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                                )
                            }
                        }
                        "budget" -> {
                            OutlinedTextField(
                                value = reasoningBudgetText,
                                onValueChange = { reasoningBudgetText = it },
                                label = { Text(stringResource(R.string.llm_reasoning_budget)) },
                                placeholder = { Text(defaultBudget.toString()) },
                                isError = !isBudgetValid,
                                supportingText = {
                                    Text(stringResource(R.string.llm_reasoning_budget_range, minBudget, maxBudget))
                                },
                                singleLine = true,
                                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                        else -> {
                            val activeLevel = if (supportedLevels.any { it.wireValue == reasoningLevel }) {
                                reasoningLevel
                            } else {
                                LlmModelCapabilities.defaultReasoningLevel(selectedEntry)
                            }
                            Text(
                                text = stringResource(R.string.llm_reasoning_level),
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            FlowRow(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                supportedLevels.forEach { level ->
                                    FilterChip(
                                        selected = activeLevel == level.wireValue,
                                        onClick = { reasoningLevel = level.wireValue },
                                        label = { Text(reasoningLevelLabel(level)) },
                                    )
                                }
                            }
                        }
                    }
                }
            }

            Button(
                onClick = {
                    val effectiveTemp = if (supportsTemperature && temperatureEnabled) temperatureValue else null
                    val effectiveReasoning = if (supportsReasoning) reasoningEnabled else null
                    val effectiveBudget = if (effectiveReasoning == true && isBudgetMode) {
                        parsedBudget?.takeIf { it > 0 } ?: defaultBudget
                    } else {
                        null
                    }
                    val effectiveLevel = if (effectiveReasoning == true && reasoningMode?.type != "none" && !isBudgetMode) {
                        if (supportedLevels.any { it.wireValue == reasoningLevel }) {
                            reasoningLevel
                        } else {
                            LlmModelCapabilities.defaultReasoningLevel(selectedEntry)
                        }
                    } else {
                        null
                    }
                    onSave(
                        binding.copy(
                            modelId = selectedModelId,
                            temperature = effectiveTemp,
                            reasoningEnabled = effectiveReasoning,
                            reasoningLevel = effectiveLevel,
                            reasoningBudget = effectiveBudget,
                        ),
                    )
                },
                enabled = !saving && isBudgetValid,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(R.string.llm_save))
            }
            Spacer(Modifier.height(12.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun ProviderConfigSheet(
    descriptor: LlmProviderDescriptor,
    customProvider: LlmCustomProvider?,
    state: LlmSettingsUiState,
    configuredModels: List<com.sona.android.application.llm.LlmModelEntry>,
    actions: LlmSettingsActions,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var apiKeyVisible by rememberSaveable(descriptor.id) { mutableStateOf(false) }
    var discoveredModelSearch by rememberSaveable(descriptor.id) { mutableStateOf("") }
    var showAllDiscovered by rememberSaveable(descriptor.id) { mutableStateOf(false) }
    val setting = state.draftProviderSetting
    val testState = state.testStates[descriptor.id]

    ModalBottomSheet(onDismissRequest = actions.onDismissProvider, sheetState = sheetState) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = llmProviderDisplayName(descriptor.id, descriptor.displayName),
                    style = MaterialTheme.typography.titleLarge,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.weight(1f),
                )
                if (customProvider != null) {
                    IconButton(onClick = { actions.onOpenAddCustomProvider(customProvider) }) {
                        Icon(
                            Icons.Rounded.Edit,
                            contentDescription = stringResource(R.string.llm_edit_custom_provider),
                        )
                    }
                }
            }

            state.errorMessage?.takeIf { it.isNotBlank() }?.let { message ->
                SettingsErrorBanner(message = message, onDismiss = actions.onDismissError)
            }

            if (descriptor.editableApiHost) {
                val effectiveHost = setting.apiHost.trim().ifEmpty { descriptor.defaultApiHost }
                val showBaseUrlError = (setting.apiHost.isNotBlank() || descriptor.defaultApiHost.isNotBlank()) &&
                    !LlmConfig.isEndpointValid(
                        providerId = descriptor.id,
                        strategy = descriptor.strategy,
                        baseUrl = effectiveHost,
                        apiRegion = setting.apiRegion,
                    )
                OutlinedTextField(
                    value = setting.apiHost,
                    onValueChange = { actions.onUpdateProviderSetting(setting.copy(apiHost = it)) },
                    label = { Text(stringResource(R.string.llm_base_url)) },
                    placeholder = {
                        descriptor.apiHostPlaceholder.takeIf { it.isNotBlank() }?.let { Text(it) }
                    },
                    isError = showBaseUrlError,
                    supportingText = if (showBaseUrlError) {
                        { Text(stringResource(R.string.llm_invalid_base_url)) }
                    } else {
                        null
                    },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                    modifier = Modifier.fillMaxWidth(),
                )
            }

            if (descriptor.category == LlmProviderCategory.LLM) {
                OutlinedTextField(
                    value = setting.apiPath.orEmpty(),
                    onValueChange = {
                        actions.onUpdateProviderSetting(setting.copy(apiPath = it.takeIf(String::isNotBlank)))
                    },
                    label = { Text(stringResource(R.string.llm_api_path)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                if (descriptor.defaultApiVersion != null || !setting.apiVersion.isNullOrBlank()) {
                    OutlinedTextField(
                        value = setting.apiVersion.orEmpty(),
                        onValueChange = {
                            actions.onUpdateProviderSetting(setting.copy(apiVersion = it.takeIf(String::isNotBlank)))
                        },
                        label = { Text(stringResource(R.string.llm_api_version)) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }

            if (descriptor.requiresAppId) {
                OutlinedTextField(
                    value = setting.appId.orEmpty(),
                    onValueChange = {
                        actions.onUpdateProviderSetting(setting.copy(appId = it.takeIf(String::isNotBlank)))
                    },
                    label = { Text(stringResource(R.string.llm_app_id)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            }

            if (descriptor.supportsRegion) {
                OutlinedTextField(
                    value = setting.apiRegion.orEmpty(),
                    onValueChange = {
                        actions.onUpdateProviderSetting(setting.copy(apiRegion = it.takeIf(String::isNotBlank)))
                    },
                    label = { Text(stringResource(R.string.llm_api_region)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            }

            if (descriptor.requiresApiKey) {
                OutlinedTextField(
                    value = state.draftApiKey,
                    onValueChange = actions.onDraftApiKeyChanged,
                    label = {
                        Text(
                            stringResource(
                                if (state.hasStoredApiKey && state.draftApiKey.isEmpty()) {
                                    R.string.llm_api_key_stored
                                } else {
                                    R.string.llm_api_key
                                },
                            ),
                        )
                    },
                    visualTransformation = if (apiKeyVisible) VisualTransformation.None else PasswordVisualTransformation(),
                    trailingIcon = {
                        Row {
                            IconButton(onClick = { apiKeyVisible = !apiKeyVisible }) {
                                Icon(
                                    imageVector = if (apiKeyVisible) Icons.Rounded.VisibilityOff else Icons.Rounded.Visibility,
                                    contentDescription = stringResource(
                                        if (apiKeyVisible) R.string.llm_hide_api_key else R.string.llm_show_api_key,
                                    ),
                                )
                            }
                            if (state.hasStoredApiKey) {
                                IconButton(onClick = actions.onClearStoredApiKey) {
                                    Icon(
                                        imageVector = Icons.Rounded.DeleteOutline,
                                        contentDescription = stringResource(R.string.action_delete),
                                        tint = MaterialTheme.colorScheme.error,
                                    )
                                }
                            }
                        }
                    },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            } else {
                Text(
                    text = stringResource(R.string.llm_keyless_provider_hint),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            // Models management for LLM providers
            if (descriptor.category == LlmProviderCategory.LLM) {
                HorizontalDividerCompact()
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = stringResource(R.string.llm_models_section),
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                    )
                    if (descriptor.supportsModelListing) {
                        TextButton(
                            onClick = actions.onFetchModels,
                            enabled = !state.fetchingModels,
                        ) {
                            if (state.fetchingModels) {
                                CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                                Spacer(Modifier.width(6.dp))
                                Text(stringResource(R.string.llm_fetching_models))
                            } else {
                                Icon(Icons.Rounded.CloudDownload, null, Modifier.size(16.dp))
                                Spacer(Modifier.width(6.dp))
                                Text(stringResource(R.string.llm_fetch_models))
                            }
                        }
                    }
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    OutlinedTextField(
                        value = state.manualModelInput,
                        onValueChange = actions.onManualModelInputChanged,
                        label = { Text(stringResource(R.string.llm_add_model_hint)) },
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )
                    OutlinedButton(
                        onClick = actions.onAddManualModel,
                        enabled = state.manualModelInput.isNotBlank(),
                    ) {
                        Text(stringResource(R.string.llm_add_model_action))
                    }
                }

                if (state.fetchModelsError != null) {
                    Text(
                        text = stringResource(llmFailureStringRes(state.fetchModelsError)),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                    )
                }

                if (configuredModels.isNotEmpty()) {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        configuredModels.forEach { entry ->
                            val badges = capabilitySummary(entry.metadata)
                            FilterChip(
                                selected = true,
                                onClick = { actions.onTestModelChanged(entry.model) },
                                label = {
                                    Text(
                                        text = if (badges.isNotEmpty()) "${entry.model} ($badges)" else entry.model,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                },
                                trailingIcon = {
                                    Icon(
                                        imageVector = Icons.Rounded.DeleteOutline,
                                        contentDescription = stringResource(R.string.action_delete_model),
                                        modifier = Modifier
                                            .size(18.dp)
                                            .clickable { actions.onRemoveModel(entry.id) },
                                    )
                                },
                            )
                        }
                    }
                }

                if (state.discoveredModels.isNotEmpty()) {
                    val configuredSet = configuredModels.mapTo(mutableSetOf()) { it.model }
                    if (state.discoveredModels.size > 8) {
                        OutlinedTextField(
                            value = discoveredModelSearch,
                            onValueChange = { discoveredModelSearch = it },
                            leadingIcon = { Icon(Icons.Rounded.Search, contentDescription = null) },
                            placeholder = { Text(stringResource(R.string.llm_search_models)) },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                    val query = discoveredModelSearch.trim().lowercase()
                    val filteredDiscovered = if (query.isEmpty()) {
                        state.discoveredModels
                    } else {
                        state.discoveredModels.filter { item ->
                            item.model.lowercase().contains(query) ||
                                item.metadata?.displayName?.lowercase()?.contains(query) == true
                        }
                    }
                    val visibleDiscovered = if (showAllDiscovered || query.isNotEmpty()) {
                        filteredDiscovered
                    } else {
                        filteredDiscovered.take(30)
                    }
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        visibleDiscovered.forEach { discovered ->
                            val enabled = discovered.model in configuredSet
                            FilterChip(
                                selected = enabled,
                                onClick = { actions.onToggleDiscoveredModel(discovered, !enabled) },
                                label = { Text(discovered.model, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                                leadingIcon = if (enabled) {
                                    { Icon(Icons.Rounded.Check, null, Modifier.size(14.dp)) }
                                } else {
                                    null
                                },
                            )
                        }
                    }
                    if (!showAllDiscovered && query.isEmpty() && filteredDiscovered.size > 30) {
                        TextButton(onClick = { showAllDiscovered = true }) {
                            Text(stringResource(R.string.llm_show_all_models, filteredDiscovered.size))
                        }
                    }
                }

                OutlinedTextField(
                    value = state.testModelDraft,
                    onValueChange = actions.onTestModelChanged,
                    label = { Text(stringResource(R.string.llm_test_model_label)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            }

            // Test status card
            if (testState != null) {
                ConnectionTestBanner(testState)
            }

            val hasTestTarget = descriptor.category == LlmProviderCategory.TRANSLATION ||
                descriptor.supportsModelListing ||
                state.testModelDraft.isNotBlank() ||
                configuredModels.isNotEmpty()
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedButton(
                    onClick = { actions.onTestProviderConnection(descriptor.id) },
                    enabled = hasTestTarget && testState !is LlmConnectionTestState.Testing,
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(Icons.Rounded.Bolt, null, Modifier.size(18.dp))
                    Spacer(Modifier.width(4.dp))
                    Text(
                        stringResource(
                            if (testState is LlmConnectionTestState.Testing) {
                                R.string.llm_testing_connection
                            } else {
                                R.string.llm_test_connection
                            },
                        ),
                    )
                }
                Button(
                    onClick = actions.onSaveProvider,
                    enabled = !state.saving,
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(if (state.saved) R.string.llm_saved else R.string.llm_save))
                }
            }
            Spacer(Modifier.height(12.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun CustomProviderSheet(
    existing: LlmCustomProvider?,
    existingSetting: com.sona.android.application.llm.LlmProviderSetting?,
    hasStoredApiKey: Boolean,
    saving: Boolean,
    errorMessage: String?,
    onDismissError: () -> Unit,
    onSave: (id: String?, name: String, strategy: LlmCustomProviderStrategy, apiHost: String, apiKey: String) -> Unit,
    onDelete: (() -> Unit)?,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var name by remember(existing) { mutableStateOf(existing?.name.orEmpty()) }
    var strategy by remember(existing) {
        mutableStateOf(existing?.strategy ?: LlmCustomProviderStrategy.OPENAI_COMPATIBLE)
    }
    var apiHost by remember(existing) { mutableStateOf(existingSetting?.apiHost.orEmpty()) }
    var apiKey by remember(existing) { mutableStateOf("") }
    var apiKeyVisible by rememberSaveable(existing?.id ?: "new") { mutableStateOf(false) }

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
                    if (existing == null) R.string.llm_add_custom_provider else R.string.llm_edit_custom_provider,
                ),
                style = MaterialTheme.typography.titleLarge,
                fontWeight = FontWeight.SemiBold,
            )

            errorMessage?.takeIf { it.isNotBlank() }?.let { message ->
                SettingsErrorBanner(message = message, onDismiss = onDismissError)
            }

            OutlinedTextField(
                value = name,
                onValueChange = { name = it },
                label = { Text(stringResource(R.string.llm_custom_provider_name)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )

            Text(
                text = stringResource(R.string.llm_custom_provider_strategy),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.primary,
            )
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                LlmCustomProviderStrategy.entries.forEach { option ->
                    FilterChip(
                        selected = strategy == option,
                        onClick = { strategy = option },
                        label = { Text(customStrategyLabel(option)) },
                    )
                }
            }

            val customHostInvalid = apiHost.isNotBlank() &&
                !LlmConfig.isEndpointValid(
                    providerId = existing?.id ?: "custom",
                    strategy = strategy.wireValue,
                    baseUrl = apiHost,
                )
            OutlinedTextField(
                value = apiHost,
                onValueChange = { apiHost = it },
                label = { Text(stringResource(R.string.llm_base_url)) },
                placeholder = { Text("https://api.example.com/v1") },
                isError = customHostInvalid,
                supportingText = if (customHostInvalid) {
                    { Text(stringResource(R.string.llm_invalid_base_url)) }
                } else {
                    null
                },
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                modifier = Modifier.fillMaxWidth(),
            )

            OutlinedTextField(
                value = apiKey,
                onValueChange = { apiKey = it },
                label = {
                    Text(
                        stringResource(
                            if (hasStoredApiKey && apiKey.isEmpty()) {
                                R.string.llm_api_key_stored
                            } else {
                                R.string.llm_api_key
                            },
                        ),
                    )
                },
                visualTransformation = if (apiKeyVisible) VisualTransformation.None else PasswordVisualTransformation(),
                trailingIcon = {
                    IconButton(onClick = { apiKeyVisible = !apiKeyVisible }) {
                        Icon(
                            imageVector = if (apiKeyVisible) Icons.Rounded.VisibilityOff else Icons.Rounded.Visibility,
                            contentDescription = stringResource(
                                if (apiKeyVisible) R.string.llm_hide_api_key else R.string.llm_show_api_key,
                            ),
                        )
                    }
                },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )

            Button(
                onClick = { onSave(existing?.id, name.trim(), strategy, apiHost.trim(), apiKey) },
                enabled = !saving && name.isNotBlank() && apiHost.isNotBlank(),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(R.string.llm_save))
            }
            if (onDelete != null) {
                OutlinedButton(onClick = onDelete, modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(R.string.llm_delete_custom_provider), color = MaterialTheme.colorScheme.error)
                }
            }
            Spacer(Modifier.height(12.dp))
        }
    }
}

@Composable
internal fun SettingsErrorBanner(
    message: String,
    onDismiss: () -> Unit,
) {
    Card(
        shape = RoundedCornerShape(12.dp),
        colors = CardDefaults.cardColors(
            containerColor = MaterialTheme.colorScheme.errorContainer,
            contentColor = MaterialTheme.colorScheme.onErrorContainer,
        ),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier.padding(start = 14.dp, top = 8.dp, bottom = 8.dp, end = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Rounded.ErrorOutline, contentDescription = null, modifier = Modifier.size(18.dp))
            Spacer(Modifier.width(8.dp))
            Text(
                text = message,
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.weight(1f),
            )
            IconButton(onClick = onDismiss) {
                Icon(
                    Icons.Rounded.Close,
                    contentDescription = stringResource(R.string.action_dismiss),
                    modifier = Modifier.size(18.dp),
                )
            }
        }
    }
}

@Composable
private fun ConnectionTestBanner(state: LlmConnectionTestState) {
    when (state) {
        LlmConnectionTestState.Testing -> Unit
        is LlmConnectionTestState.Success -> {
            Card(
                shape = RoundedCornerShape(10.dp),
                colors = CardDefaults.cardColors(
                    containerColor = MaterialTheme.colorScheme.primaryContainer,
                    contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                ),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(Icons.Rounded.Check, null, Modifier.size(18.dp))
                    Spacer(Modifier.width(8.dp))
                    Text(
                        text = stringResource(R.string.llm_test_success_latency, state.latencyMs),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            }
        }
        is LlmConnectionTestState.Error -> {
            Card(
                shape = RoundedCornerShape(10.dp),
                colors = CardDefaults.cardColors(
                    containerColor = MaterialTheme.colorScheme.errorContainer,
                    contentColor = MaterialTheme.colorScheme.onErrorContainer,
                ),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(Icons.Rounded.ErrorOutline, null, Modifier.size(18.dp))
                    Spacer(Modifier.width(8.dp))
                    Text(
                        text = stringResource(llmFailureStringRes(state.category)),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            }
        }
    }
}

@Composable
private fun HorizontalDividerCompact() {
    Surface(
        modifier = Modifier
            .fillMaxWidth()
            .height(0.8.dp),
        color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f),
    ) {}
}

@Composable
private fun featureSlotTitle(slot: LlmFeatureSlot): String = when (slot) {
    LlmFeatureSlot.POLISH -> stringResource(R.string.llm_feature_polish)
    LlmFeatureSlot.TRANSLATION -> stringResource(R.string.llm_feature_translation)
    LlmFeatureSlot.SUMMARY -> stringResource(R.string.llm_feature_summary)
}

@Composable
private fun customStrategyLabel(strategy: LlmCustomProviderStrategy): String = when (strategy) {
    LlmCustomProviderStrategy.OPENAI_COMPATIBLE -> stringResource(R.string.llm_strategy_openai_compatible)
    LlmCustomProviderStrategy.OPENAI_RESPONSES -> stringResource(R.string.llm_strategy_openai_responses)
    LlmCustomProviderStrategy.ANTHROPIC -> stringResource(R.string.llm_strategy_anthropic)
    LlmCustomProviderStrategy.GEMINI -> stringResource(R.string.llm_strategy_gemini)
}

@Composable
private fun reasoningLevelLabel(level: LlmReasoningLevel): String = when (level) {
    LlmReasoningLevel.MINIMAL -> stringResource(R.string.llm_reasoning_minimal)
    LlmReasoningLevel.LOW -> stringResource(R.string.llm_reasoning_low)
    LlmReasoningLevel.MEDIUM -> stringResource(R.string.llm_reasoning_medium)
    LlmReasoningLevel.HIGH -> stringResource(R.string.llm_reasoning_high)
    LlmReasoningLevel.XHIGH -> stringResource(R.string.llm_reasoning_xhigh)
    LlmReasoningLevel.MAX -> stringResource(R.string.llm_reasoning_max)
}

@StringRes
private fun llmFailureStringRes(category: LlmFailureCategory): Int = when (category) {
    LlmFailureCategory.NOT_CONFIGURED -> R.string.llm_not_configured
    LlmFailureCategory.AUTHENTICATION -> R.string.llm_error_authentication
    LlmFailureCategory.NETWORK -> R.string.llm_error_network
    LlmFailureCategory.RATE_LIMITED -> R.string.llm_error_rate_limited
    LlmFailureCategory.INVALID_RESPONSE -> R.string.llm_error_invalid_response
    LlmFailureCategory.UNSUPPORTED -> R.string.llm_error_unsupported
    LlmFailureCategory.UNKNOWN -> R.string.llm_error_unknown
}

@Composable
private fun capabilitySummary(meta: LlmModelMetadata?): String {
    if (meta == null) return ""
    val parts = buildList {
        if (meta.supportsReasoning == true) add(stringResource(R.string.llm_badge_reasoning))
        if (meta.supportsTools == true) add(stringResource(R.string.llm_badge_tools))
        if (meta.supportsMultimodal == true) add(stringResource(R.string.llm_badge_multimodal))
    }
    return parts.joinToString("·")
}

@StringRes
internal fun llmProviderLabelRes(providerId: String): Int? = when (providerId) {
    "open_ai_compatible" -> R.string.llm_provider_open_ai_compatible
    "open_ai" -> R.string.llm_provider_open_ai
    "open_ai_responses" -> R.string.llm_provider_open_ai_responses
    "azure_openai" -> R.string.llm_provider_azure_openai
    "anthropic" -> R.string.llm_provider_anthropic
    "gemini" -> R.string.llm_provider_gemini
    "ollama" -> R.string.llm_provider_ollama
    "deep_seek" -> R.string.llm_provider_deep_seek
    "moonshot_ai" -> R.string.llm_provider_moonshot_ai
    "local" -> R.string.llm_provider_local
    else -> null
}

@Composable
internal fun llmProviderDisplayName(providerId: String, fallback: String = providerId): String {
    val res = llmProviderLabelRes(providerId)
    return if (res != null) stringResource(res) else fallback
}
