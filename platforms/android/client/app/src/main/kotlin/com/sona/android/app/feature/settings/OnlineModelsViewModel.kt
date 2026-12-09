package com.sona.android.app.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.application.recording.AsrMode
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
import java.io.IOException
import java.net.ConnectException
import java.net.SocketTimeoutException
import java.net.UnknownHostException
import java.util.Locale
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

enum class OnlineModelTestFailureCategory {
    MISSING_CREDENTIAL,
    AUTHENTICATION,
    NETWORK,
    CONFIGURATION,
    UNKNOWN,
}

sealed interface OnlineModelTestState {
    data object Testing : OnlineModelTestState
    data class Success(val latencyMs: Long) : OnlineModelTestState
    data class Error(val category: OnlineModelTestFailureCategory) : OnlineModelTestState
}

internal fun classifyOnlineModelTestError(error: Throwable): OnlineModelTestFailureCategory {
    if (error is UnknownHostException || error is SocketTimeoutException || error is ConnectException) {
        return OnlineModelTestFailureCategory.NETWORK
    }
    val msg = error.message?.lowercase(Locale.ROOT).orEmpty()
    if (
        "401" in msg ||
        "403" in msg ||
        "unauthorized" in msg ||
        "forbidden" in msg ||
        "invalid api key" in msg ||
        "invalid_api_key" in msg ||
        "api key" in msg ||
        "authentication" in msg ||
        Regex("\\bauth\\b").containsMatchIn(msg)
    ) {
        return OnlineModelTestFailureCategory.AUTHENTICATION
    }
    if (
        error is IOException ||
        "timeout" in msg ||
        "timed out" in msg ||
        "network" in msg ||
        "connect" in msg ||
        "unreachable" in msg ||
        "dns" in msg ||
        "ssl" in msg ||
        "tls" in msg ||
        "socket" in msg ||
        "502" in msg ||
        "503" in msg ||
        "504" in msg ||
        "网络连接" in msg ||
        "网络" in msg
    ) {
        return OnlineModelTestFailureCategory.NETWORK
    }
    if (
        error is IllegalArgumentException ||
        "400" in msg ||
        "404" in msg ||
        "not found" in msg ||
        "model" in msg ||
        "endpoint" in msg ||
        "url" in msg ||
        "resource" in msg ||
        "config" in msg ||
        "invalid" in msg
    ) {
        return OnlineModelTestFailureCategory.CONFIGURATION
    }
    return OnlineModelTestFailureCategory.UNKNOWN
}

data class OnlineModelsUiState(
    val providers: List<OnlineAsrProviderDescriptor> = emptyList(),
    val catalogLoading: Boolean = true,
    val selectedProviderId: String = OnlineAsrProviderIds.VOLCENGINE_DOUBAO,
    val editingProviderId: String? = null,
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
            "editingProviderId=$editingProviderId, " +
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
    deferInitialLoad: Boolean = false,
) : ViewModel() {
    private val mutableUiState = MutableStateFlow(OnlineModelsUiState())
    val uiState: StateFlow<OnlineModelsUiState> = mutableUiState.asStateFlow()
    private var catalogLoadStarted = false

    init {
        if (!deferInitialLoad) {
            ensureCatalogLoaded()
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

    fun ensureCatalogLoaded() {
        if (catalogLoadStarted) return
        catalogLoadStarted = true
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
    }

    fun onApiKeyInputChanged(value: String) {
        mutableUiState.update { it.copy(apiKeyInput = value, operationFailed = false) }
    }

    fun openProvider(providerId: String) {
        val normalizedId = OnlineAsrProviderIds.normalizeLegacyId(providerId) ?: return
        mutableUiState.update {
            it.copy(
                editingProviderId = normalizedId,
                apiKeyInput = "",
                operationFailed = false,
            )
        }
    }

    fun selectProvider(providerId: String) {
        val current = mutableUiState.value
        if (current.operationInProgress) return
        val normalizedId = OnlineAsrProviderIds.normalizeLegacyId(providerId) ?: return
        if (current.selectedProviderId == normalizedId) {
            mutableUiState.update {
                it.copy(
                    editingProviderId = normalizedId,
                    apiKeyInput = "",
                    operationFailed = false,
                )
            }
            return
        }
        val previousProviderId = current.selectedProviderId
        mutableUiState.value = current.copy(
            selectedProviderId = normalizedId,
            editingProviderId = normalizedId,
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

    fun saveApiKey(
        providerId: String = mutableUiState.value.editingProviderId ?: mutableUiState.value.selectedProviderId,
    ) {
        val current = mutableUiState.value
        if (current.operationInProgress || current.apiKeyInput.isBlank()) return
        val targetProviderId = OnlineAsrProviderIds.normalizeLegacyId(providerId) ?: return
        val key = current.apiKeyInput.trim()
        mutableUiState.value = current.copy(operationInProgress = true, operationFailed = false)
        viewModelScope.launch {
            try {
                credentialSettings.save(targetProviderId, OnlineBatchCredential(key))
                if (current.selectedProviderId !in current.configuredProviderIds) {
                    credentialSettings.selectProvider(targetProviderId)
                }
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

    fun clearApiKey(
        providerId: String = mutableUiState.value.editingProviderId ?: mutableUiState.value.selectedProviderId,
    ) {
        val current = mutableUiState.value
        if (current.operationInProgress) return
        val targetProviderId = OnlineAsrProviderIds.normalizeLegacyId(providerId) ?: return
        mutableUiState.value = current.copy(operationInProgress = true, operationFailed = false)
        viewModelScope.launch {
            try {
                credentialSettings.clear(targetProviderId)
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
                var updatedAdded: List<String> = emptyList()
                configPort.updateProviderConfig(providerId) { existing ->
                    val currentAdded = existing.resolvedAddedModels(descriptor, hasApiKey)
                    val nextAdded = if (added) {
                        (currentAdded + modelId).distinct()
                    } else {
                        currentAdded.filterNot { it == modelId }
                    }
                    updatedAdded = nextAdded
                    existing.copy(addedModels = nextAdded)
                }
                if (!added && recognitionSettings != null) {
                    val currentRec = recognitionSettings.load()
                    val targetModel = descriptor.models.firstOrNull { it.id == modelId }
                    val isDefaultModel = targetModel?.isDefault == true
                    AsrSelectionSlot.entries.forEach { slot ->
                        val sel = currentRec.selectionFor(slot)
                        if (sel is AsrModelSelection.Online && sel.providerId == providerId) {
                            val slotMode = when (slot) {
                                AsrSelectionSlot.LIVE -> AsrMode.STREAMING
                                AsrSelectionSlot.BATCH -> AsrMode.BATCH
                            }
                            val targetSupportsSlot = targetModel?.supports(slotMode) != false
                            val remainingSupportsSlot = updatedAdded.any { candidateId ->
                                descriptor.models.firstOrNull { it.id == candidateId }
                                    ?.supports(slotMode) != false
                            }
                            val matchesModel = sel.modelId == modelId ||
                                (sel.modelId == null && isDefaultModel && targetSupportsSlot) ||
                                !remainingSupportsSlot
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
                val snapshot = mutableUiState.value
                val activeDraftProvider = snapshot.editingProviderId ?: snapshot.selectedProviderId
                val draftInput = snapshot.apiKeyInput
                    .takeIf { activeDraftProvider == providerId && it.isNotBlank() }
                    ?.let(::OnlineBatchCredential)
                val credential = draftInput ?: credentialResolver.load(providerId)
                if (credential == null || credential.apiKey.isBlank()) {
                    mutableUiState.update {
                        it.copy(
                            testStates = it.testStates + (key to OnlineModelTestState.Error(OnlineModelTestFailureCategory.MISSING_CREDENTIAL)),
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
                        testStates = it.testStates + (key to OnlineModelTestState.Error(classifyOnlineModelTestError(error))),
                    )
                }
            }
        }
    }

    fun refresh() {
        catalogLoadStarted = true
        viewModelScope.launch {
            try {
                configPort.refreshFromStore()
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
            }
            try {
                val providers = catalogPort.loadProviders()
                mutableUiState.update { it.copy(providers = providers, catalogLoading = false) }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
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
            deferInitialLoad: Boolean = false,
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
                    deferInitialLoad = deferInitialLoad,
                ) as T
            }
        }
    }
}
