package com.sona.android.app.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.BatchCredentialResolverPort
import com.sona.android.application.recording.BatchCredentialSettingsPort
import com.sona.android.application.recording.CredentialStatus
import com.sona.android.application.recording.OnlineAsrCatalogPort
import com.sona.android.application.recording.OnlineAsrConfigPort
import com.sona.android.application.recording.OnlineAsrConnectionTestPort
import com.sona.android.application.recording.OnlineAsrProviderConfig
import com.sona.android.application.recording.OnlineAsrProviderDescriptor
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.OnlineBatchCredential
import com.sona.android.application.recording.RecognitionSettingsPort
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

sealed interface OnlineModelTestState {
    data object Testing : OnlineModelTestState
    data class Success(val latencyMs: Long) : OnlineModelTestState
    data class Error(val message: String?) : OnlineModelTestState
}

data class OnlineModelsUiState(
    val providers: List<OnlineAsrProviderDescriptor> = emptyList(),
    val catalogLoading: Boolean = true,
    val selectedProviderId: String = OnlineAsrProviderIds.VOLCENGINE_DOUBAO,
    val configuredProviderIds: Set<String> = emptySet(),
    val configsByProvider: Map<String, OnlineAsrProviderConfig> = emptyMap(),
    val apiKeyInput: String = "",
    val operationInProgress: Boolean = false,
    val operationFailed: Boolean = false,
    val testStates: Map<String, OnlineModelTestState> = emptyMap(),
) {
    val selectedStatus: CredentialStatus
        get() = if (selectedProviderId in configuredProviderIds) {
            CredentialStatus.CONFIGURED
        } else {
            CredentialStatus.NOT_CONFIGURED
        }

    fun providerById(id: String): OnlineAsrProviderDescriptor? =
        providers.firstOrNull { it.id == id }

    fun configFor(providerId: String): OnlineAsrProviderConfig =
        configsByProvider[providerId] ?: OnlineAsrProviderConfig()

    override fun toString(): String =
        "OnlineModelsUiState(" +
            "providers=${providers.size}, " +
            "selectedProviderId=$selectedProviderId, " +
            "configuredProviderIds=$configuredProviderIds, " +
            "apiKeyInput=<redacted>, " +
            "operationInProgress=$operationInProgress, " +
            "operationFailed=$operationFailed)"
}

class OnlineModelsViewModel(
    private val credentialSettings: BatchCredentialSettingsPort,
    private val credentialResolver: BatchCredentialResolverPort,
    private val catalogPort: OnlineAsrCatalogPort,
    private val configPort: OnlineAsrConfigPort,
    private val connectionTestPort: OnlineAsrConnectionTestPort,
    private val recognitionSettings: RecognitionSettingsPort? = null,
) : ViewModel() {
    private val mutableUiState = MutableStateFlow(OnlineModelsUiState())
    val uiState: StateFlow<OnlineModelsUiState> = mutableUiState.asStateFlow()

    init {
        viewModelScope.launch {
            try {
                val providers = catalogPort.loadProviders()
                mutableUiState.update { it.copy(providers = providers, catalogLoading = false) }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(catalogLoading = false, operationFailed = true) }
            }
        }
        viewModelScope.launch {
            try {
                credentialSettings.configuration.collect { configuration ->
                    mutableUiState.update {
                        it.copy(
                            selectedProviderId = configuration.selectedProviderId,
                            configuredProviderIds = configuration.configuredProviderIds,
                        )
                    }
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationFailed = true) }
            }
        }
        viewModelScope.launch {
            try {
                configPort.configsByProvider.collect { configs ->
                    mutableUiState.update { it.copy(configsByProvider = configs) }
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationFailed = true) }
            }
        }
    }

    fun onApiKeyInputChanged(value: String) {
        mutableUiState.update { it.copy(apiKeyInput = value, operationFailed = false) }
    }

    fun selectProvider(providerId: String) {
        val current = mutableUiState.value
        if (current.operationInProgress) return
        val normalizedId = OnlineAsrProviderIds.normalizeLegacyId(providerId) ?: return
        if (current.selectedProviderId == normalizedId) {
            mutableUiState.update { it.copy(apiKeyInput = "", operationFailed = false) }
            return
        }
        val previousProviderId = current.selectedProviderId
        mutableUiState.value = current.copy(
            selectedProviderId = normalizedId,
            apiKeyInput = "",
            operationInProgress = true,
            operationFailed = false,
        )
        viewModelScope.launch {
            try {
                credentialSettings.selectProvider(normalizedId)
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update {
                    it.copy(selectedProviderId = previousProviderId, operationFailed = true)
                }
            } finally {
                mutableUiState.update { it.copy(operationInProgress = false) }
            }
        }
    }

    fun saveApiKey() {
        val current = mutableUiState.value
        if (current.operationInProgress || current.apiKeyInput.isBlank()) return
        val providerId = current.selectedProviderId
        val key = current.apiKeyInput.trim()
        mutableUiState.value = current.copy(operationInProgress = true, operationFailed = false)
        viewModelScope.launch {
            try {
                credentialSettings.save(providerId, OnlineBatchCredential(key))
                mutableUiState.update { it.copy(apiKeyInput = "") }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationFailed = true) }
            } finally {
                mutableUiState.update { it.copy(operationInProgress = false) }
            }
        }
    }

    fun clearApiKey() {
        val current = mutableUiState.value
        if (current.operationInProgress) return
        val providerId = current.selectedProviderId
        mutableUiState.value = current.copy(operationInProgress = true, operationFailed = false)
        viewModelScope.launch {
            try {
                credentialSettings.clear(providerId)
                mutableUiState.update { it.copy(apiKeyInput = "") }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationFailed = true) }
            } finally {
                mutableUiState.update { it.copy(operationInProgress = false) }
            }
        }
    }

    fun updateProviderField(providerId: String, fieldName: String, value: String) {
        viewModelScope.launch {
            try {
                configPort.updateProviderConfig(providerId) { existing ->
                    existing.withFieldUpdated(fieldName, value)
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationFailed = true) }
            }
        }
    }

    fun setModelAdded(providerId: String, modelId: String, added: Boolean) {
        val state = mutableUiState.value
        val descriptor = state.providerById(providerId) ?: return
        val hasApiKey = providerId in state.configuredProviderIds
        viewModelScope.launch {
            try {
                configPort.updateProviderConfig(providerId) { existing ->
                    val currentAdded = existing.resolvedAddedModels(descriptor, hasApiKey)
                    val nextAdded = if (added) {
                        (currentAdded + modelId).distinct()
                    } else {
                        currentAdded.filterNot { it == modelId }
                    }
                    existing.copy(addedModels = nextAdded)
                }
                if (!added && recognitionSettings != null) {
                    val currentRec = recognitionSettings.load()
                    val isDefaultModel = descriptor.models.firstOrNull { it.id == modelId }?.isDefault == true
                    val remaining = (state.configFor(providerId).resolvedAddedModels(descriptor, hasApiKey) - modelId)
                    AsrSelectionSlot.entries.forEach { slot ->
                        val sel = currentRec.selectionFor(slot)
                        if (sel is AsrModelSelection.Online && sel.providerId == providerId) {
                            val matchesModel = sel.modelId == modelId ||
                                (sel.modelId == null && isDefaultModel) ||
                                remaining.isEmpty()
                            if (matchesModel) {
                                recognitionSettings.selectModel(slot, null)
                            }
                        }
                    }
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationFailed = true) }
            }
        }
    }

    fun testModelConnection(providerId: String, modelId: String) {
        val key = "$providerId::$modelId"
        mutableUiState.update {
            it.copy(testStates = it.testStates + (key to OnlineModelTestState.Testing))
        }
        viewModelScope.launch {
            try {
                val draftInput = mutableUiState.value.apiKeyInput
                    .takeIf { mutableUiState.value.selectedProviderId == providerId && it.isNotBlank() }
                    ?.let(::OnlineBatchCredential)
                val credential = draftInput ?: credentialResolver.load(providerId)
                if (credential == null || credential.apiKey.isBlank()) {
                    mutableUiState.update {
                        it.copy(
                            testStates = it.testStates + (key to OnlineModelTestState.Error(null)),
                        )
                    }
                    return@launch
                }
                val storedConfig = mutableUiState.value.configFor(providerId)
                val testConfig = storedConfig.copy(model = modelId)
                val latency = connectionTestPort.testConnection(providerId, credential, testConfig)
                mutableUiState.update {
                    it.copy(
                        testStates = it.testStates + (key to OnlineModelTestState.Success(latency)),
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                mutableUiState.update {
                    it.copy(
                        testStates = it.testStates + (key to OnlineModelTestState.Error(error.message)),
                    )
                }
            }
        }
    }

    fun refresh() {
        viewModelScope.launch {
            runCatching { configPort.refreshFromStore() }
            runCatching { catalogPort.loadProviders() }.onSuccess { providers ->
                mutableUiState.update { it.copy(providers = providers, catalogLoading = false) }
            }
        }
    }

    override fun onCleared() {
        mutableUiState.update { it.copy(apiKeyInput = "") }
    }

    companion object {
        fun factory(
            credentialSettings: BatchCredentialSettingsPort,
            credentialResolver: BatchCredentialResolverPort,
            catalogPort: OnlineAsrCatalogPort,
            configPort: OnlineAsrConfigPort,
            connectionTestPort: OnlineAsrConnectionTestPort,
            recognitionSettings: RecognitionSettingsPort? = null,
        ): ViewModelProvider.Factory = object : ViewModelProvider.Factory {
            @Suppress("UNCHECKED_CAST")
            override fun <T : ViewModel> create(modelClass: Class<T>): T {
                require(modelClass.isAssignableFrom(OnlineModelsViewModel::class.java))
                return OnlineModelsViewModel(
                    credentialSettings = credentialSettings,
                    credentialResolver = credentialResolver,
                    catalogPort = catalogPort,
                    configPort = configPort,
                    connectionTestPort = connectionTestPort,
                    recognitionSettings = recognitionSettings,
                ) as T
            }
        }
    }
}
