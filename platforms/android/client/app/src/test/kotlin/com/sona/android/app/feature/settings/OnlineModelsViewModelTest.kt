package com.sona.android.app.feature.settings

import com.sona.android.app.MainDispatcherRule
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.BatchCredentialConfiguration
import com.sona.android.application.recording.BatchCredentialResolverPort
import com.sona.android.application.recording.BatchCredentialSettingsPort
import com.sona.android.application.recording.CredentialStatus
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrModelValidation
import com.sona.android.application.recording.OnlineAsrCatalogPort
import com.sona.android.application.recording.OnlineAsrConfigPort
import com.sona.android.application.recording.OnlineAsrConnectionTestPort
import com.sona.android.application.recording.OnlineAsrProviderConfig
import com.sona.android.application.recording.OnlineAsrProviderDescriptor
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.OnlineAsrSupportedModel
import com.sona.android.application.recording.OnlineBatchCredential
import com.sona.android.application.recording.RecognitionSettings
import com.sona.android.application.recording.RecognitionSettingsPort
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class OnlineModelsViewModelTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @Test
    fun `collects catalog credentials and appconfig providers`() =
        runTest(mainDispatcherRule.dispatcher) {
            val credentials = TestOnlineBatchCredentialSettingsPort(
                BatchCredentialConfiguration(
                    selectedProviderId = OnlineAsrProviderIds.GROQ_WHISPER,
                    configuredProviderIds = setOf(OnlineAsrProviderIds.GROQ_WHISPER),
                ),
            )
            val configs = TestOnlineAsrConfigPort(
                mapOf(
                    OnlineAsrProviderIds.GROQ_WHISPER to OnlineAsrProviderConfig(
                        addedModels = listOf("whisper-large-v3-turbo"),
                    ),
                ),
            )

            val viewModel = createViewModel(credentials = credentials, configs = configs)
            advanceUntilIdle()

            assertFalse(viewModel.uiState.value.catalogLoading)
            assertEquals(2, viewModel.uiState.value.providers.size)
            assertEquals(OnlineAsrProviderIds.GROQ_WHISPER, viewModel.uiState.value.selectedProviderId)
            assertEquals(CredentialStatus.CONFIGURED, viewModel.uiState.value.selectedStatus)
            assertEquals(
                listOf("whisper-large-v3-turbo"),
                viewModel.uiState.value.configFor(OnlineAsrProviderIds.GROQ_WHISPER).addedModels,
            )
        }

    @Test
    fun `save sends trimmed key clears input and keeps it redacted`() =
        runTest(mainDispatcherRule.dispatcher) {
            val credentials = TestOnlineBatchCredentialSettingsPort(
                BatchCredentialConfiguration(selectedProviderId = OnlineAsrProviderIds.MISTRAL_VOXTRAL),
            )
            val viewModel = createViewModel(credentials = credentials)
            advanceUntilIdle()

            viewModel.onApiKeyInputChanged("  cloud-api-key  ")
            viewModel.saveApiKey()
            advanceUntilIdle()

            assertEquals(
                listOf(OnlineAsrProviderIds.MISTRAL_VOXTRAL to OnlineBatchCredential("cloud-api-key")),
                credentials.savedCredentials,
            )
            assertEquals("", viewModel.uiState.value.apiKeyInput)
            assertFalse(viewModel.uiState.value.operationFailed)
        }

    @Test
    fun `blank key is never sent and port errors remain redacted`() =
        runTest(mainDispatcherRule.dispatcher) {
            val sensitive = "sk-live-secret rejected by keystore"
            val credentials = TestOnlineBatchCredentialSettingsPort().apply {
                saveFailure = IllegalStateException(sensitive)
            }
            val viewModel = createViewModel(credentials = credentials)
            advanceUntilIdle()

            viewModel.onApiKeyInputChanged("   ")
            viewModel.saveApiKey()
            advanceUntilIdle()
            assertTrue(credentials.savedCredentials.isEmpty())

            viewModel.onApiKeyInputChanged("sk-live-secret")
            viewModel.saveApiKey()
            advanceUntilIdle()

            assertTrue(viewModel.uiState.value.operationFailed)
            assertFalse(viewModel.uiState.value.toString().contains("sk-live-secret"))
            assertFalse(viewModel.uiState.value.toString().contains(sensitive))
        }

    @Test
    fun `removing an active added model clears matching live and batch selections`() =
        runTest(mainDispatcherRule.dispatcher) {
            val providerId = OnlineAsrProviderIds.GROQ_WHISPER
            val credentials = TestOnlineBatchCredentialSettingsPort(
                BatchCredentialConfiguration(
                    selectedProviderId = providerId,
                    configuredProviderIds = setOf(providerId),
                ),
            )
            val configs = TestOnlineAsrConfigPort(
                mapOf(
                    providerId to OnlineAsrProviderConfig(
                        addedModels = listOf("whisper-large-v3", "whisper-large-v3-turbo"),
                    ),
                ),
            )
            val recognition = TestOnlineRecognitionSettingsPort(
                RecognitionSettings(
                    liveSelection = AsrModelSelection.Online(providerId, "whisper-large-v3"),
                    batchSelection = AsrModelSelection.Online(providerId, "whisper-large-v3"),
                ),
            )

            val viewModel = createViewModel(
                credentials = credentials,
                configs = configs,
                recognition = recognition,
            )
            advanceUntilIdle()

            viewModel.setModelAdded(providerId, "whisper-large-v3", false)
            advanceUntilIdle()

            assertEquals(
                listOf("whisper-large-v3-turbo"),
                configs.current[providerId]?.addedModels,
            )
            assertNull(recognition.current.liveSelection)
            assertNull(recognition.current.batchSelection)
        }

    @Test
    fun `testModelConnection records latency on success using draft or saved key`() =
        runTest(mainDispatcherRule.dispatcher) {
            var testedApiKey: String? = null
            var testedModel: String? = null
            val viewModel = OnlineModelsViewModel(
                credentialSettings = TestOnlineBatchCredentialSettingsPort(
                    BatchCredentialConfiguration(selectedProviderId = "openai-whisper"),
                ),
                credentialResolver = object : BatchCredentialResolverPort {
                    override suspend fun loadActive() = null
                    override suspend fun load(providerId: String) = null
                },
                catalogPort = OnlineAsrCatalogPort { defaultProviders() },
                configPort = TestOnlineAsrConfigPort(),
                connectionTestPort = OnlineAsrConnectionTestPort { _, cred, cfg ->
                    testedApiKey = cred.apiKey
                    testedModel = cfg.model
                    42L
                },
            )
            advanceUntilIdle()

            viewModel.selectProvider("openai-whisper")
            advanceUntilIdle()
            viewModel.onApiKeyInputChanged("draft-key")
            viewModel.testModelConnection("openai-whisper", "whisper-1")
            advanceUntilIdle()

            assertEquals("draft-key", testedApiKey)
            assertEquals("whisper-1", testedModel)
            assertEquals(
                OnlineModelTestState.Success(42L),
                viewModel.uiState.value.testStates["openai-whisper::whisper-1"],
            )
        }

    @Test
    fun `opening a provider sheet does not overwrite active selectedProviderId`() =
        runTest(mainDispatcherRule.dispatcher) {
            val credentials = TestOnlineBatchCredentialSettingsPort(
                BatchCredentialConfiguration(
                    selectedProviderId = OnlineAsrProviderIds.GROQ_WHISPER,
                    configuredProviderIds = setOf(OnlineAsrProviderIds.GROQ_WHISPER),
                ),
            )
            var testedProviderId: String? = null
            var testedApiKey: String? = null
            val viewModel = OnlineModelsViewModel(
                credentialSettings = credentials,
                credentialResolver = object : BatchCredentialResolverPort {
                    override suspend fun loadActive() = null
                    override suspend fun load(providerId: String) = null
                },
                catalogPort = OnlineAsrCatalogPort { defaultProviders() },
                configPort = TestOnlineAsrConfigPort(),
                connectionTestPort = OnlineAsrConnectionTestPort { pid, cred, _ ->
                    testedProviderId = pid
                    testedApiKey = cred.apiKey
                    25L
                },
            )
            advanceUntilIdle()

            viewModel.openProvider("openai-whisper")
            viewModel.onApiKeyInputChanged("open-ai-draft")
            viewModel.testModelConnection("openai-whisper", "whisper-1")
            advanceUntilIdle()

            assertEquals(OnlineAsrProviderIds.GROQ_WHISPER, viewModel.uiState.value.selectedProviderId)
            assertEquals("openai-whisper", viewModel.uiState.value.editingProviderId)
            assertEquals("openai-whisper", testedProviderId)
            assertEquals("open-ai-draft", testedApiKey)
        }

    @Test
    fun `removing a batch-only default model preserves live default selection on another mode`() =
        runTest(mainDispatcherRule.dispatcher) {
            val providerId = OnlineAsrProviderIds.VOLCENGINE_DOUBAO
            val volcProvider = OnlineAsrProviderDescriptor(
                id = providerId,
                profileId = "volcengine-doubao-default",
                supportsStreaming = true,
                supportsBatch = true,
                models = listOf(
                    OnlineAsrSupportedModel(
                        id = "volc.bigasr.auc_turbo",
                        name = "Batch Model",
                        supportedModes = setOf(AsrMode.BATCH),
                        isDefault = true,
                    ),
                    OnlineAsrSupportedModel(
                        id = "volc.seedasr.sauc.duration",
                        name = "Live Model",
                        supportedModes = setOf(AsrMode.STREAMING),
                        isDefault = true,
                    ),
                ),
            )
            val credentials = TestOnlineBatchCredentialSettingsPort(
                BatchCredentialConfiguration(
                    selectedProviderId = providerId,
                    configuredProviderIds = setOf(providerId),
                ),
            )
            val configs = TestOnlineAsrConfigPort(
                mapOf(
                    providerId to OnlineAsrProviderConfig(
                        addedModels = listOf("volc.bigasr.auc_turbo", "volc.seedasr.sauc.duration"),
                    ),
                ),
            )
            val recognition = TestOnlineRecognitionSettingsPort(
                RecognitionSettings(
                    liveSelection = AsrModelSelection.Online(providerId, modelId = null),
                    batchSelection = AsrModelSelection.Online(providerId, modelId = null),
                ),
            )
            val viewModel = OnlineModelsViewModel(
                credentialSettings = credentials,
                credentialResolver = object : BatchCredentialResolverPort {
                    override suspend fun loadActive() = null
                    override suspend fun load(providerId: String) = OnlineBatchCredential("saved-key")
                },
                catalogPort = OnlineAsrCatalogPort { listOf(volcProvider) },
                configPort = configs,
                connectionTestPort = OnlineAsrConnectionTestPort { _, _, _ -> 10L },
                recognitionSettings = recognition,
            )
            advanceUntilIdle()

            viewModel.setModelAdded(providerId, "volc.bigasr.auc_turbo", false)
            advanceUntilIdle()

            assertEquals(
                AsrModelSelection.Online(providerId, modelId = null),
                recognition.current.liveSelection,
            )
            assertNull(recognition.current.batchSelection)
        }

    @Test
    fun `testModelConnection classifies errors without exposing raw exception text`() =
        runTest(mainDispatcherRule.dispatcher) {
            val credentials = TestOnlineBatchCredentialSettingsPort()
            val secretLeakError = IllegalStateException("HTTP 401 Unauthorized for secret sk-live-secret")
            val viewModel = OnlineModelsViewModel(
                credentialSettings = credentials,
                credentialResolver = object : BatchCredentialResolverPort {
                    override suspend fun loadActive() = null
                    override suspend fun load(providerId: String) = null
                },
                catalogPort = OnlineAsrCatalogPort { defaultProviders() },
                configPort = TestOnlineAsrConfigPort(),
                connectionTestPort = OnlineAsrConnectionTestPort { _, _, _ -> throw secretLeakError },
            )
            advanceUntilIdle()

            viewModel.testModelConnection("openai-whisper", "whisper-1")
            advanceUntilIdle()
            assertEquals(
                OnlineModelTestState.Error(OnlineModelTestFailureCategory.MISSING_CREDENTIAL),
                viewModel.uiState.value.testStates["openai-whisper::whisper-1"],
            )

            viewModel.openProvider("openai-whisper")
            viewModel.onApiKeyInputChanged("sk-live-secret")
            viewModel.testModelConnection("openai-whisper", "whisper-1")
            advanceUntilIdle()
            assertEquals(
                OnlineModelTestState.Error(OnlineModelTestFailureCategory.AUTHENTICATION),
                viewModel.uiState.value.testStates["openai-whisper::whisper-1"],
            )
            assertEquals(
                OnlineModelTestFailureCategory.NETWORK,
                classifyOnlineModelTestError(java.net.SocketTimeoutException("connect timed out")),
            )
            assertEquals(
                OnlineModelTestFailureCategory.NETWORK,
                classifyOnlineModelTestError(IllegalStateException("网络连接失败: error sending request")),
            )
            assertEquals(
                OnlineModelTestFailureCategory.AUTHENTICATION,
                classifyOnlineModelTestError(java.io.IOException("HTTP 401 Unauthorized")),
            )
            assertEquals(
                OnlineModelTestFailureCategory.CONFIGURATION,
                classifyOnlineModelTestError(IllegalArgumentException("404 model not found")),
            )
            assertEquals(
                OnlineModelTestFailureCategory.UNKNOWN,
                classifyOnlineModelTestError(RuntimeException("unexpected failure")),
            )
        }

    private fun createViewModel(
        credentials: TestOnlineBatchCredentialSettingsPort = TestOnlineBatchCredentialSettingsPort(),
        configs: TestOnlineAsrConfigPort = TestOnlineAsrConfigPort(),
        recognition: TestOnlineRecognitionSettingsPort? = null,
    ) = OnlineModelsViewModel(
        credentialSettings = credentials,
        credentialResolver = object : BatchCredentialResolverPort {
            override suspend fun loadActive() = null
            override suspend fun load(providerId: String) = OnlineBatchCredential("saved-key")
        },
        catalogPort = OnlineAsrCatalogPort { defaultProviders() },
        configPort = configs,
        connectionTestPort = OnlineAsrConnectionTestPort { _, _, _ -> 10L },
        recognitionSettings = recognition,
    )

    private fun defaultProviders() = listOf(
        OnlineAsrProviderDescriptor(
            id = OnlineAsrProviderIds.GROQ_WHISPER,
            profileId = "groq-default",
            supportsStreaming = false,
            supportsBatch = true,
            models = listOf(
                OnlineAsrSupportedModel(
                    id = "whisper-large-v3-turbo",
                    name = "Whisper Large v3 Turbo",
                    supportedModes = setOf(AsrMode.BATCH),
                    isDefault = true,
                ),
            ),
        ),
        OnlineAsrProviderDescriptor(
            id = "openai-whisper",
            profileId = "openai-default",
            supportsStreaming = false,
            supportsBatch = true,
            models = listOf(
                OnlineAsrSupportedModel(
                    id = "whisper-1",
                    name = "Whisper-1",
                    supportedModes = setOf(AsrMode.BATCH),
                    isDefault = true,
                ),
            ),
        ),
    )
}

private class TestOnlineBatchCredentialSettingsPort(
    initial: BatchCredentialConfiguration = BatchCredentialConfiguration(),
) : BatchCredentialSettingsPort {
    private val state = MutableStateFlow(initial)
    override val configuration: Flow<BatchCredentialConfiguration> = state
    val savedCredentials = mutableListOf<Pair<String, OnlineBatchCredential>>()
    val clearedProviders = mutableListOf<String>()
    var saveFailure: RuntimeException? = null

    override suspend fun selectProvider(providerId: String) {
        state.value = state.value.copy(selectedProviderId = providerId)
    }

    override suspend fun save(providerId: String, credential: OnlineBatchCredential) {
        saveFailure?.let { throw it }
        savedCredentials += providerId to credential
        state.value = state.value.copy(
            configuredProviderIds = state.value.configuredProviderIds + providerId,
        )
    }

    override suspend fun clear(providerId: String) {
        clearedProviders += providerId
        state.value = state.value.copy(
            configuredProviderIds = state.value.configuredProviderIds - providerId,
        )
    }
}

private class TestOnlineAsrConfigPort(
    initial: Map<String, OnlineAsrProviderConfig> = emptyMap(),
) : OnlineAsrConfigPort {
    private val state = MutableStateFlow(initial)
    val current: Map<String, OnlineAsrProviderConfig> get() = state.value
    override val configsByProvider: Flow<Map<String, OnlineAsrProviderConfig>> = state

    override suspend fun loadAll(): Map<String, OnlineAsrProviderConfig> = state.value

    override suspend fun updateProviderConfig(
        providerId: String,
        transform: (OnlineAsrProviderConfig) -> OnlineAsrProviderConfig,
    ) {
        val next = transform(state.value[providerId] ?: OnlineAsrProviderConfig())
        state.value = state.value + (providerId to next)
    }

    override suspend fun refreshFromStore() = Unit
}

private class TestOnlineRecognitionSettingsPort(
    initial: RecognitionSettings = RecognitionSettings(),
) : RecognitionSettingsPort {
    private val state = MutableStateFlow(initial)
    val current: RecognitionSettings get() = state.value
    override val settings: Flow<RecognitionSettings> = state

    override suspend fun load(): RecognitionSettings = state.value

    override suspend fun selectModel(slot: AsrSelectionSlot, selection: AsrModelSelection?) {
        state.value = when (slot) {
            AsrSelectionSlot.LIVE -> state.value.copy(liveSelection = selection)
            AsrSelectionSlot.BATCH -> state.value.copy(batchSelection = selection)
        }
    }

    override suspend fun downloadLocalModel(
        model: LocalAsrCatalogModel,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = error("unused")

    override suspend fun validateLocalModel(modelId: String): LocalAsrModelValidation = error("unused")

    override suspend fun deleteLocalModel(modelId: String) = Unit
}
