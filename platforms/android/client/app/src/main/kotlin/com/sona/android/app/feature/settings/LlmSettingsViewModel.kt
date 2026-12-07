package com.sona.android.app.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.application.llm.DEFAULT_LLM_PROVIDER_ID
import com.sona.android.application.llm.DEFAULT_LLM_TEMPERATURE
import com.sona.android.application.llm.DEFAULT_LLM_TIMEOUT_SECONDS
import com.sona.android.application.llm.LlmConfig
import com.sona.android.application.llm.LlmConfigurationPort
import com.sona.android.application.llm.LlmCustomProvider
import com.sona.android.application.llm.LlmCustomProviderStrategy
import com.sona.android.application.llm.LlmDiscoveredModel
import com.sona.android.application.llm.LlmFailureCategory
import com.sona.android.application.llm.LlmFeatureBinding
import com.sona.android.application.llm.LlmFeatureSlot
import com.sona.android.application.llm.LlmModelEntry
import com.sona.android.application.llm.LlmProvider
import com.sona.android.application.llm.LlmProviderCatalog
import com.sona.android.application.llm.LlmProviderDescriptor
import com.sona.android.application.llm.LlmProviderSetting
import com.sona.android.application.llm.LlmRuntimeCatalogPort
import com.sona.android.application.llm.LlmServiceSettings
import com.sona.android.application.llm.LlmTaskException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

sealed interface LlmConnectionTestState {
    data object Testing : LlmConnectionTestState
    data class Success(val latencyMs: Long) : LlmConnectionTestState
    data class Error(val category: LlmFailureCategory, val detail: String? = null) : LlmConnectionTestState
}

data class LlmSettingsUiState(
    val builtinProviders: List<LlmProvider> = emptyList(),
    val serviceSettings: LlmServiceSettings = LlmServiceSettings(),
    val configuredCredentialIds: Set<String> = emptySet(),
    val editingProviderId: String? = null,
    val draftProviderSetting: LlmProviderSetting = LlmProviderSetting(),
    val draftApiKey: String = "",
    val hasStoredApiKey: Boolean = false,
    val clearStoredApiKey: Boolean = false,
    val manualModelInput: String = "",
    val fetchingModels: Boolean = false,
    val discoveredModels: List<LlmDiscoveredModel> = emptyList(),
    val fetchModelsError: LlmFailureCategory? = null,
    val testStates: Map<String, LlmConnectionTestState> = emptyMap(),
    val testModelDraft: String = "",
    val editingFeatureSlot: LlmFeatureSlot? = null,
    val addCustomProviderSheetVisible: Boolean = false,
    val editingCustomProvider: LlmCustomProvider? = null,
    val saving: Boolean = false,
    val saved: Boolean = false,
    val errorMessage: String? = null,
) {
    val catalog: List<LlmProviderDescriptor>
        get() = LlmProviderCatalog.buildCatalog(builtinProviders, serviceSettings.customProviders)

    fun descriptorFor(providerId: String): LlmProviderDescriptor? =
        LlmProviderCatalog.findDescriptor(providerId, builtinProviders, serviceSettings.customProviders)

    fun isProviderConfigured(descriptor: LlmProviderDescriptor): Boolean {
        val setting = serviceSettings.providers[descriptor.id]
        val hasSecret = !descriptor.requiresApiKey || descriptor.id in configuredCredentialIds
        val hasAppId = !descriptor.requiresAppId || !setting?.appId.isNullOrBlank()
        val hasModels = descriptor.category == com.sona.android.application.llm.LlmProviderCategory.TRANSLATION ||
            serviceSettings.modelsForProvider(descriptor.id).isNotEmpty()
        val effectiveHost = if (!descriptor.editableApiHost) {
            descriptor.defaultApiHost
        } else {
            setting?.apiHost?.trim()?.ifEmpty { descriptor.defaultApiHost } ?: descriptor.defaultApiHost
        }
        val hasEndpoint = LlmConfig.isEndpointValid(
            providerId = descriptor.id,
            strategy = descriptor.strategy,
            baseUrl = effectiveHost,
            apiRegion = setting?.apiRegion,
        )
        return hasSecret && hasAppId && hasEndpoint && (setting != null || descriptor.id == "google_translate_free" || hasModels)
    }

    fun availableModelsForFeature(slot: LlmFeatureSlot): List<LlmModelEntry> {
        val baseModels = serviceSettings.orderedModels().filter { entry ->
            val descriptor = descriptorFor(entry.provider)
            descriptor == null || descriptor.supportsFeature(slot)
        }.toMutableList()
        if (slot == LlmFeatureSlot.TRANSLATION) {
            LlmProviderCatalog.TRANSLATION_ONLY_DESCRIPTORS.forEach { descriptor ->
                val alreadyPresent = baseModels.any { it.provider == descriptor.id }
                val ready = isProviderConfigured(descriptor)
                if (!alreadyPresent && ready) {
                    baseModels += LlmModelEntry(
                        id = "${descriptor.id}::${descriptor.id}",
                        provider = descriptor.id,
                        model = descriptor.id,
                        source = "builtin",
                    )
                }
            }
        }
        return baseModels
    }

    override fun toString(): String =
        "LlmSettingsUiState(" +
            "builtin=${builtinProviders.size}, " +
            "models=${serviceSettings.models.size}, " +
            "editingProviderId=$editingProviderId, " +
            "editingFeatureSlot=$editingFeatureSlot, " +
            "draftApiKey=<redacted>, " +
            "saving=$saving)"
}

data class LlmSettingsActions(
    val onOpenFeatureBinding: (LlmFeatureSlot) -> Unit = {},
    val onDismissFeatureBinding: () -> Unit = {},
    val onSaveFeatureBinding: (LlmFeatureSlot, LlmFeatureBinding) -> Unit = { _, _ -> },
    val onOpenProvider: (String) -> Unit = {},
    val onDismissProvider: () -> Unit = {},
    val onUpdateProviderSetting: (LlmProviderSetting) -> Unit = {},
    val onDraftApiKeyChanged: (String) -> Unit = {},
    val onClearStoredApiKey: () -> Unit = {},
    val onSaveProvider: () -> Unit = {},
    val onManualModelInputChanged: (String) -> Unit = {},
    val onAddManualModel: () -> Unit = {},
    val onToggleDiscoveredModel: (LlmDiscoveredModel, Boolean) -> Unit = { _, _ -> },
    val onRemoveModel: (String) -> Unit = {},
    val onFetchModels: () -> Unit = {},
    val onTestModelChanged: (String) -> Unit = {},
    val onTestProviderConnection: (String) -> Unit = {},
    val onOpenAddCustomProvider: (LlmCustomProvider?) -> Unit = {},
    val onDismissCustomProviderSheet: () -> Unit = {},
    val onSaveCustomProvider: (id: String?, name: String, strategy: LlmCustomProviderStrategy, apiHost: String, apiKey: String) -> Unit = { _, _, _, _, _ -> },
    val onDeleteCustomProvider: (String) -> Unit = {},
    val onSaveTimeoutSeconds: (Int) -> Unit = {},
    val onClearAll: () -> Unit = {},
    val onDismissError: () -> Unit = {},
)

class LlmSettingsViewModel(
    private val repository: LlmConfigurationPort,
    private val runtimeCatalog: LlmRuntimeCatalogPort? = null,
) : ViewModel() {

    private val mutableState = MutableStateFlow(LlmSettingsUiState())
    val state: StateFlow<LlmSettingsUiState> = mutableState.asStateFlow()

    init {
        viewModelScope.launch {
            combine(
                repository.providers,
                repository.serviceSettings,
                repository.credentialChanges,
            ) { providers, settings, _ ->
                providers to settings
            }.collect { (providers, settings) ->
                val credIds = runCatching { repository.listConfiguredProviderIds() }
                    .getOrDefault(emptySet())
                mutableState.update { current ->
                    current.copy(
                        builtinProviders = providers,
                        serviceSettings = settings,
                        configuredCredentialIds = credIds,
                    )
                }
            }
        }
    }

    fun actions(): LlmSettingsActions = LlmSettingsActions(
        onOpenFeatureBinding = ::openFeatureBinding,
        onDismissFeatureBinding = ::dismissFeatureBinding,
        onSaveFeatureBinding = ::saveFeatureBinding,
        onOpenProvider = ::openProvider,
        onDismissProvider = ::dismissProvider,
        onUpdateProviderSetting = ::updateProviderSetting,
        onDraftApiKeyChanged = ::updateDraftApiKey,
        onClearStoredApiKey = ::clearEditingProviderApiKey,
        onSaveProvider = ::saveEditingProvider,
        onManualModelInputChanged = ::updateManualModelInput,
        onAddManualModel = ::addManualModel,
        onToggleDiscoveredModel = ::toggleDiscoveredModel,
        onRemoveModel = ::removeModel,
        onFetchModels = ::fetchModelsForEditingProvider,
        onTestModelChanged = ::updateTestModelDraft,
        onTestProviderConnection = ::testProviderConnection,
        onOpenAddCustomProvider = ::openCustomProviderSheet,
        onDismissCustomProviderSheet = ::dismissCustomProviderSheet,
        onSaveCustomProvider = ::saveCustomProvider,
        onDeleteCustomProvider = ::deleteCustomProvider,
        onSaveTimeoutSeconds = ::saveRequestTimeoutSeconds,
        onClearAll = ::clearAll,
        onDismissError = ::dismissError,
    )

    fun dismissError() {
        mutableState.update { it.copy(errorMessage = null) }
    }

    fun openFeatureBinding(slot: LlmFeatureSlot) {
        mutableState.update { it.copy(editingFeatureSlot = slot, errorMessage = null) }
    }

    fun dismissFeatureBinding() {
        mutableState.update { it.copy(editingFeatureSlot = null) }
    }

    fun saveFeatureBinding(slot: LlmFeatureSlot, binding: LlmFeatureBinding) {
        viewModelScope.launch {
            mutableState.update { it.copy(saving = true, errorMessage = null) }
            try {
                // Ensure translation-only provider virtual model entries are persisted when bound.
                val modelId = binding.modelId
                val currentSettings = mutableState.value.serviceSettings
                if (!modelId.isNullOrBlank() && !currentSettings.models.containsKey(modelId)) {
                    val providerId = modelId.substringBefore("::")
                    val descriptor = LlmProviderCatalog.TRANSLATION_ONLY_DESCRIPTORS.firstOrNull {
                        it.id == providerId
                    }
                    if (descriptor != null) {
                        if (!currentSettings.providers.containsKey(descriptor.id)) {
                            repository.saveProviderConfiguration(
                                providerId = descriptor.id,
                                setting = LlmProviderCatalog.createDefaultProviderSetting(descriptor),
                            )
                        }
                        repository.upsertProviderModels(
                            providerId = descriptor.id,
                            entries = listOf(
                                LlmModelEntry(
                                    id = modelId,
                                    provider = descriptor.id,
                                    model = descriptor.id,
                                    source = "builtin",
                                ),
                            ),
                        )
                    }
                }
                repository.saveFeatureBinding(slot, binding)
                mutableState.update { it.copy(saving = false, editingFeatureSlot = null, saved = true) }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                mutableState.update { it.copy(saving = false, errorMessage = error.message) }
            }
        }
    }

    fun openProvider(providerId: String) {
        val current = mutableState.value
        val descriptor = current.descriptorFor(providerId)
        val existingSetting = current.serviceSettings.providers[providerId]
            ?: descriptor?.let(LlmProviderCatalog::createDefaultProviderSetting)
            ?: LlmProviderSetting()
        val firstModel = LlmProviderCatalog.defaultModelForProvider(providerId, current.serviceSettings)
        mutableState.update {
            it.copy(
                editingProviderId = providerId,
                draftProviderSetting = existingSetting,
                draftApiKey = "",
                clearStoredApiKey = false,
                hasStoredApiKey = providerId in current.configuredCredentialIds,
                manualModelInput = "",
                discoveredModels = emptyList(),
                fetchModelsError = null,
                testModelDraft = firstModel,
                saved = false,
                errorMessage = null,
            )
        }
        viewModelScope.launch {
            val hasStored = !repository.loadApiKey(providerId).isNullOrBlank()
            mutableState.update {
                if (it.editingProviderId == providerId) it.copy(hasStoredApiKey = hasStored) else it
            }
        }
    }

    fun dismissProvider() {
        mutableState.update {
            it.copy(
                editingProviderId = null,
                draftApiKey = "",
                discoveredModels = emptyList(),
                fetchModelsError = null,
            )
        }
    }

    fun updateProviderSetting(setting: LlmProviderSetting) {
        mutableState.update { it.copy(draftProviderSetting = setting, saved = false) }
    }

    fun updateDraftApiKey(value: String) {
        mutableState.update {
            it.copy(
                draftApiKey = value,
                clearStoredApiKey = if (value.isNotBlank()) false else it.clearStoredApiKey,
                saved = false,
            )
        }
    }

    fun clearEditingProviderApiKey() {
        val providerId = mutableState.value.editingProviderId ?: return
        viewModelScope.launch {
            try {
                repository.clearProviderApiKey(providerId)
                mutableState.update {
                    it.copy(
                        draftApiKey = "",
                        hasStoredApiKey = false,
                        clearStoredApiKey = false,
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                mutableState.update { it.copy(errorMessage = error.message) }
            }
        }
    }

    fun saveEditingProvider() {
        val current = mutableState.value
        val providerId = current.editingProviderId ?: return
        viewModelScope.launch {
            mutableState.update { it.copy(saving = true, saved = false, errorMessage = null) }
            try {
                persistDraftProviderConfiguration(current, providerId, forceSave = true)
                mutableState.update { it.copy(saving = false, saved = true) }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                mutableState.update { it.copy(saving = false, errorMessage = error.message) }
            }
        }
    }

    fun updateManualModelInput(value: String) {
        mutableState.update { it.copy(manualModelInput = value) }
    }

    fun addManualModel() {
        val current = mutableState.value
        val providerId = current.editingProviderId ?: return
        val modelName = current.manualModelInput.trim()
        if (modelName.isEmpty()) return
        val entry = LlmModelEntry(
            id = "${providerId}::$modelName",
            provider = providerId,
            model = modelName,
            source = "manual",
        )
        viewModelScope.launch {
            try {
                val effectiveApiKey = current.draftApiKey.ifBlank { repository.loadApiKey(providerId).orEmpty() }
                persistDraftProviderConfiguration(current, providerId, forceSave = false)
                repository.upsertProviderModels(providerId, listOf(entry))
                val updatedMeta = runtimeCatalog?.let { catalog ->
                    runCatching {
                        catalog.describeModel(providerId, current.draftProviderSetting, modelName, effectiveApiKey)
                    }.getOrNull()
                }
                if (updatedMeta != null) {
                    repository.upsertProviderModels(providerId, listOf(entry.copy(metadata = updatedMeta)))
                }
                mutableState.update {
                    it.copy(
                        manualModelInput = "",
                        testModelDraft = it.testModelDraft.ifBlank { modelName },
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                mutableState.update { it.copy(errorMessage = error.message) }
            }
        }
    }

    fun toggleDiscoveredModel(discovered: LlmDiscoveredModel, enabled: Boolean) {
        val current = mutableState.value
        val providerId = current.editingProviderId ?: return
        val entryId = "${providerId}::${discovered.model}"
        viewModelScope.launch {
            try {
                if (enabled) {
                    persistDraftProviderConfiguration(current, providerId, forceSave = false)
                    repository.upsertProviderModels(
                        providerId,
                        listOf(
                            LlmModelEntry(
                                id = entryId,
                                provider = providerId,
                                model = discovered.model,
                                source = "provider",
                                metadata = discovered.metadata,
                            ),
                        ),
                    )
                    mutableState.update { it.copy(testModelDraft = it.testModelDraft.ifBlank { discovered.model }) }
                } else {
                    repository.removeModel(entryId)
                }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                mutableState.update { it.copy(errorMessage = error.message) }
            }
        }
    }

    private suspend fun persistDraftProviderConfiguration(
        current: LlmSettingsUiState,
        providerId: String,
        forceSave: Boolean,
    ) {
        val existingSetting = current.serviceSettings.providers[providerId]
        val hasPendingChanges = existingSetting == null ||
            existingSetting != current.draftProviderSetting ||
            current.draftApiKey.isNotBlank() ||
            current.clearStoredApiKey
        if (!forceSave && !hasPendingChanges) {
            return
        }
        val keyInput = current.draftApiKey.takeIf { it.isNotBlank() }
        val cleared = current.clearStoredApiKey && keyInput == null
        repository.saveProviderConfiguration(
            providerId = providerId,
            setting = current.draftProviderSetting,
            apiKey = keyInput,
            clearApiKey = current.clearStoredApiKey,
        )
        mutableState.update {
            if (it.editingProviderId == providerId) {
                it.copy(
                    draftApiKey = "",
                    clearStoredApiKey = false,
                    hasStoredApiKey = when {
                        keyInput != null -> true
                        cleared -> false
                        else -> it.hasStoredApiKey
                    },
                )
            } else {
                it
            }
        }
    }

    fun removeModel(entryId: String) {
        viewModelScope.launch {
            try {
                repository.removeModel(entryId)
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                mutableState.update { it.copy(errorMessage = error.message) }
            }
        }
    }

    fun fetchModelsForEditingProvider() {
        val current = mutableState.value
        val providerId = current.editingProviderId ?: return
        val catalog = runtimeCatalog ?: return
        viewModelScope.launch {
            mutableState.update { it.copy(fetchingModels = true, fetchModelsError = null) }
            try {
                val apiKey = current.draftApiKey.ifBlank { repository.loadApiKey(providerId).orEmpty() }
                val models = catalog.fetchProviderModels(providerId, current.draftProviderSetting, apiKey)
                mutableState.update {
                    if (it.editingProviderId == providerId) {
                        it.copy(
                            fetchingModels = false,
                            discoveredModels = models,
                            testModelDraft = it.testModelDraft.ifBlank { models.firstOrNull()?.model.orEmpty() },
                        )
                    } else {
                        it
                    }
                }
            } catch (error: CancellationException) {
                throw error
            } catch (error: LlmTaskException) {
                mutableState.update {
                    if (it.editingProviderId == providerId) {
                        it.copy(fetchingModels = false, fetchModelsError = error.category)
                    } else {
                        it
                    }
                }
            } catch (_: Exception) {
                mutableState.update {
                    if (it.editingProviderId == providerId) {
                        it.copy(fetchingModels = false, fetchModelsError = LlmFailureCategory.UNKNOWN)
                    } else {
                        it
                    }
                }
            }
        }
    }

    fun updateTestModelDraft(model: String) {
        mutableState.update { it.copy(testModelDraft = model) }
    }

    fun testProviderConnection(providerId: String) {
        val catalog = runtimeCatalog ?: return
        val current = mutableState.value
        val isEditingTarget = current.editingProviderId == providerId
        val setting = if (isEditingTarget) {
            current.draftProviderSetting
        } else {
            current.serviceSettings.providers[providerId]
                ?: current.descriptorFor(providerId)?.let(LlmProviderCatalog::createDefaultProviderSetting)
                ?: LlmProviderSetting()
        }
        val model = if (isEditingTarget && current.testModelDraft.isNotBlank()) {
            current.testModelDraft
        } else {
            LlmProviderCatalog.defaultModelForProvider(providerId, current.serviceSettings)
        }
        viewModelScope.launch {
            mutableState.update {
                it.copy(testStates = it.testStates + (providerId to LlmConnectionTestState.Testing))
            }
            try {
                val apiKey = if (isEditingTarget && current.draftApiKey.isNotBlank()) {
                    current.draftApiKey
                } else {
                    repository.loadApiKey(providerId).orEmpty()
                }
                val latency = catalog.testProviderConnection(providerId, setting, model, apiKey)
                mutableState.update {
                    it.copy(testStates = it.testStates + (providerId to LlmConnectionTestState.Success(latency)))
                }
            } catch (error: CancellationException) {
                throw error
            } catch (error: LlmTaskException) {
                mutableState.update {
                    it.copy(
                        testStates = it.testStates + (
                            providerId to LlmConnectionTestState.Error(error.category, error.message)
                            ),
                    )
                }
            } catch (error: Exception) {
                mutableState.update {
                    it.copy(
                        testStates = it.testStates + (
                            providerId to LlmConnectionTestState.Error(LlmFailureCategory.UNKNOWN, error.message)
                            ),
                    )
                }
            }
        }
    }

    fun openCustomProviderSheet(existing: LlmCustomProvider? = null) {
        mutableState.update {
            it.copy(
                addCustomProviderSheetVisible = true,
                editingCustomProvider = existing,
                errorMessage = null,
            )
        }
    }

    fun dismissCustomProviderSheet() {
        mutableState.update {
            it.copy(addCustomProviderSheetVisible = false, editingCustomProvider = null)
        }
    }

    fun saveCustomProvider(
        id: String?,
        name: String,
        strategy: LlmCustomProviderStrategy,
        apiHost: String,
        apiKey: String,
    ) {
        viewModelScope.launch {
            mutableState.update { it.copy(saving = true, errorMessage = null) }
            try {
                val targetId = if (id.isNullOrBlank()) {
                    val created = repository.addCustomProvider(
                        name = name,
                        strategy = strategy,
                        setting = LlmProviderSetting(apiHost = apiHost),
                        apiKey = apiKey.takeIf { it.isNotBlank() },
                    )
                    created.id
                } else {
                    val oldCustom = mutableState.value.serviceSettings.customProviders[id]
                    val existing = mutableState.value.serviceSettings.providers[id] ?: LlmProviderSetting()
                    val oldDefaultPath = when (oldCustom?.strategy) {
                        LlmCustomProviderStrategy.OPENAI_RESPONSES -> "/v1/responses"
                        LlmCustomProviderStrategy.OPENAI_COMPATIBLE -> "/v1/chat/completions"
                        else -> null
                    }
                    val newDefaultPath = when (strategy) {
                        LlmCustomProviderStrategy.OPENAI_RESPONSES -> "/v1/responses"
                        LlmCustomProviderStrategy.OPENAI_COMPATIBLE -> "/v1/chat/completions"
                        else -> null
                    }
                    val updatedApiPath = if (oldCustom != null && oldCustom.strategy != strategy &&
                        (existing.apiPath.isNullOrBlank() || existing.apiPath == oldDefaultPath)
                    ) {
                        newDefaultPath
                    } else {
                        existing.apiPath
                    }
                    val updatedSetting = existing.copy(
                        apiHost = apiHost.ifBlank { existing.apiHost },
                        apiPath = updatedApiPath,
                    )
                    repository.updateCustomProvider(id, name, strategy)
                    repository.saveProviderConfiguration(
                        providerId = id,
                        setting = updatedSetting,
                        apiKey = apiKey.takeIf { it.isNotBlank() },
                    )
                    mutableState.update {
                        if (it.editingProviderId == id) {
                            it.copy(
                                draftProviderSetting = updatedSetting,
                                hasStoredApiKey = it.hasStoredApiKey || apiKey.isNotBlank(),
                            )
                        } else {
                            it
                        }
                    }
                    id
                }
                mutableState.update {
                    it.copy(
                        saving = false,
                        addCustomProviderSheetVisible = false,
                        editingCustomProvider = null,
                    )
                }
                if (id.isNullOrBlank() && targetId.isNotBlank()) {
                    openProvider(targetId)
                }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                mutableState.update { it.copy(saving = false, errorMessage = error.message) }
            }
        }
    }

    fun deleteCustomProvider(id: String) {
        viewModelScope.launch {
            mutableState.update { it.copy(saving = true) }
            try {
                repository.removeCustomProvider(id)
                mutableState.update {
                    it.copy(
                        saving = false,
                        editingProviderId = if (it.editingProviderId == id) null else it.editingProviderId,
                        addCustomProviderSheetVisible = false,
                        editingCustomProvider = null,
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                mutableState.update { it.copy(saving = false, errorMessage = error.message) }
            }
        }
    }

    fun saveRequestTimeoutSeconds(seconds: Int) {
        viewModelScope.launch {
            val clamped = seconds.coerceIn(10, 600)
            try {
                repository.saveRequestTimeoutSeconds(clamped)
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                mutableState.update { it.copy(errorMessage = error.message) }
            }
        }
    }

    fun clearAll() {
        viewModelScope.launch {
            mutableState.update { it.copy(saving = true, errorMessage = null) }
            try {
                repository.clear()
                mutableState.update {
                    it.copy(
                        saving = false,
                        editingProviderId = null,
                        editingFeatureSlot = null,
                        addCustomProviderSheetVisible = false,
                        editingCustomProvider = null,
                        draftProviderSetting = LlmProviderSetting(),
                        draftApiKey = "",
                        clearStoredApiKey = false,
                        discoveredModels = emptyList(),
                        fetchModelsError = null,
                        manualModelInput = "",
                        testModelDraft = "",
                        testStates = emptyMap(),
                        hasStoredApiKey = false,
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                mutableState.update { it.copy(saving = false, errorMessage = error.message) }
            }
        }
    }

    companion object {
        fun factory(
            repository: LlmConfigurationPort,
            runtimeCatalog: LlmRuntimeCatalogPort? = null,
        ): ViewModelProvider.Factory = object : ViewModelProvider.Factory {
            @Suppress("UNCHECKED_CAST")
            override fun <T : ViewModel> create(modelClass: Class<T>): T =
                LlmSettingsViewModel(repository, runtimeCatalog) as T
        }
    }
}
