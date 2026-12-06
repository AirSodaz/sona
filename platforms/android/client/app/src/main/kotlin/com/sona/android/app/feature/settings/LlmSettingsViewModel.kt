package com.sona.android.app.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.application.llm.LlmConfig
import com.sona.android.application.llm.LlmConfigurationPort
import com.sona.android.application.llm.LlmProvider
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

data class LlmSettingsUiState(
    val providers: List<LlmProvider> = emptyList(),
    val providerId: String = "open_ai_compatible",
    val strategy: String = "OPEN_AI_COMPATIBLE",
    val model: String = "gpt-4o-mini",
    val baseUrl: String = "https://api.openai.com",
    val apiPath: String = "",
    val apiVersion: String = "",
    val apiKeyInput: String = "",
    val hasApiKey: Boolean = false,
    val configured: Boolean = false,
    val saving: Boolean = false,
    val saved: Boolean = false,
    val error: Boolean = false,
) {
    override fun toString(): String =
        "LlmSettingsUiState(" +
            "providers=$providers, " +
            "providerId=$providerId, " +
            "strategy=$strategy, " +
            "model=$model, " +
            "baseUrl=$baseUrl, " +
            "apiPath=$apiPath, " +
            "apiVersion=$apiVersion, " +
            "apiKeyInput=<redacted>, " +
            "hasApiKey=$hasApiKey, " +
            "configured=$configured, " +
            "saving=$saving, " +
            "saved=$saved, " +
            "error=$error)"
}

class LlmSettingsViewModel(private val repository: LlmConfigurationPort) : ViewModel() {
    private val mutableState = MutableStateFlow(LlmSettingsUiState())
    val state: StateFlow<LlmSettingsUiState> = mutableState.asStateFlow()
    private var apiKeyDraft = ""

    init {
        viewModelScope.launch {
            val providers = repository.providers.first()
            mutableState.update { it.copy(providers = providers) }
            val initialConfig = repository.configuration.first()
            val initialProvider = providers.firstOrNull { it.id == initialConfig.providerId }
            val initialStrategy = initialConfig.strategy.ifBlank {
                initialProvider?.strategy ?: "OPEN_AI_COMPATIBLE"
            }
            mutableState.update {
                it.copy(
                    providerId = initialConfig.providerId,
                    strategy = initialStrategy,
                    model = initialConfig.model,
                    baseUrl = initialConfig.baseUrl,
                    apiPath = initialConfig.apiPath ?: initialProvider?.apiPath.orEmpty(),
                    apiVersion = initialConfig.apiVersion ?: initialProvider?.apiVersion.orEmpty(),
                    configured = initialConfig.configured,
                )
            }
            mutableState.update {
                it.copy(hasApiKey = !repository.loadApiKey(initialConfig.providerId).isNullOrBlank())
            }
            viewModelScope.launch {
                repository.credentialChanges.drop(1).collect {
                    val activeProviderId = mutableState.value.providerId
                    val hasStoredKey = !repository.loadApiKey(activeProviderId).isNullOrBlank()
                    mutableState.update { current ->
                        if (current.providerId == activeProviderId) {
                            current.copy(hasApiKey = hasStoredKey)
                        } else {
                            current
                        }
                    }
                }
            }
            repository.configuration.drop(1).collect { config ->
                val provider = providers.firstOrNull { it.id == config.providerId }
                val strategy = config.strategy.ifBlank { provider?.strategy ?: "OPEN_AI_COMPATIBLE" }
                val storedKeyPresent = !repository.loadApiKey(config.providerId).isNullOrBlank()
                mutableState.update {
                    it.copy(
                        providerId = config.providerId,
                        strategy = strategy,
                        model = config.model,
                        baseUrl = config.baseUrl,
                        apiPath = config.apiPath ?: provider?.apiPath.orEmpty(),
                        apiVersion = config.apiVersion ?: provider?.apiVersion.orEmpty(),
                        hasApiKey = storedKeyPresent,
                        configured = config.configured,
                    )
                }
            }
        }
    }

    fun provider(value: String) {
        mutableState.update {
            val provider = it.providers.firstOrNull { candidate -> candidate.id == value }
            it.copy(
                providerId = value,
                strategy = provider?.strategy ?: it.strategy,
                baseUrl = provider?.apiHost?.ifBlank { it.baseUrl } ?: it.baseUrl,
                apiPath = provider?.apiPath ?: it.apiPath,
                apiVersion = provider?.apiVersion ?: it.apiVersion,
                hasApiKey = false,
                saved = false,
            )
        }
        viewModelScope.launch {
            val hasStoredKey = !repository.loadApiKey(value).isNullOrBlank()
            mutableState.update {
                if (it.providerId == value) it.copy(hasApiKey = hasStoredKey) else it
            }
        }
    }
    fun model(value: String) = mutableState.update { it.copy(model = value, saved = false) }
    fun baseUrl(value: String) = mutableState.update { it.copy(baseUrl = value, saved = false) }
    fun apiPath(value: String) = mutableState.update { it.copy(apiPath = value, saved = false) }
    fun apiVersion(value: String) = mutableState.update { it.copy(apiVersion = value, saved = false) }
    fun apiKey(value: String) {
        apiKeyDraft = value
        mutableState.update { it.copy(apiKeyInput = value, saved = false) }
    }
    fun save() {
        val current = state.value
        if (current.saving) return
        val effectiveKey = current.apiKeyInput.ifBlank { apiKeyDraft }
        val candidateConfig = LlmConfig(
            providerId = current.providerId,
            strategy = current.strategy,
            baseUrl = current.baseUrl.trim(),
            model = current.model.trim(),
            apiPath = current.apiPath.ifBlank { null },
            apiVersion = current.apiVersion.ifBlank { null },
            configured = true,
        )
        val requiresKey = candidateConfig.requiresApiKey()
        if (current.model.isBlank() || current.baseUrl.isBlank() || (requiresKey && effectiveKey.isBlank() && !current.hasApiKey)) {
            mutableState.update { it.copy(error = true) }
            return
        }
        viewModelScope.launch {
            mutableState.update { it.copy(saving = true, error = false) }
            try {
                val resolvedKey = when {
                    effectiveKey.isNotBlank() -> effectiveKey
                    current.hasApiKey -> repository.loadApiKey(current.providerId).orEmpty()
                    else -> ""
                }
                repository.save(candidateConfig, resolvedKey)
                apiKeyDraft = ""
                mutableState.update {
                    it.copy(
                        apiKeyInput = "",
                        saving = false,
                        hasApiKey = resolvedKey.isNotBlank(),
                        configured = true,
                        saved = true,
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableState.update { it.copy(saving = false, error = true) }
            }
        }
    }
    fun clear() {
        val current = state.value
        if (current.saving) return
        viewModelScope.launch {
            mutableState.update { it.copy(saving = true, error = false) }
            try {
                repository.clear()
                apiKeyDraft = ""
                mutableState.value = LlmSettingsUiState(providers = state.value.providers)
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableState.update { it.copy(saving = false, error = true) }
            }
        }
    }

    override fun onCleared() {
        apiKeyDraft = ""
        mutableState.update { it.copy(apiKeyInput = "") }
    }

    companion object {
        fun factory(repository: LlmConfigurationPort) = object : ViewModelProvider.Factory {
            @Suppress("UNCHECKED_CAST") override fun <T : ViewModel> create(modelClass: Class<T>): T = LlmSettingsViewModel(repository) as T
        }
    }
}
