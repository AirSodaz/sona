package com.sona.android.adapters.uniffi.llm

import com.sona.android.adapters.uniffi.config.UniffiAppConfigBindings
import com.sona.android.adapters.uniffi.config.UniffiAppConfigStore
import com.sona.android.application.llm.LlmCredentialStorePort
import com.sona.android.application.llm.LlmFailureCategory
import com.sona.android.application.llm.LlmProvider
import com.sona.android.application.llm.LlmProviderSetting
import com.sona.android.application.llm.LlmTaskException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import uniffi.sona_uniffi_bind.FfiLlmCompletionRequestV1
import uniffi.sona_uniffi_bind.FfiLlmCompletionResponse
import uniffi.sona_uniffi_bind.FfiLlmConfig
import uniffi.sona_uniffi_bind.FfiLlmExecutionMetadata
import uniffi.sona_uniffi_bind.FfiLlmGenerateSourceV1
import uniffi.sona_uniffi_bind.FfiLlmModality
import uniffi.sona_uniffi_bind.FfiLlmModelSummary
import uniffi.sona_uniffi_bind.FfiLlmModelsRequestV1
import uniffi.sona_uniffi_bind.FfiLlmReasoningMode
import uniffi.sona_uniffi_bind.FfiLlmResponseFormatKind
import uniffi.sona_uniffi_bind.FfiLlmThinkingLevel
import uniffi.sona_uniffi_bind.FfiSecret
import uniffi.sona_uniffi_bind.NoHandle
import uniffi.sona_uniffi_bind.SonaCoreBindingException

class UniffiLlmCatalogAdapterTest {

    private class FakeCreds : LlmCredentialStorePort {
        override val credentialChanges = MutableStateFlow(0L)
        override suspend fun loadApiKey(providerId: String): String? = null
        override suspend fun listConfiguredProviderIds(): Set<String> = emptySet()
        override suspend fun saveProviderApiKey(providerId: String, apiKey: String) {}
        override suspend fun clearProviderApiKey(providerId: String) {}
        override suspend fun clearAll() {}
    }

    private fun createConfigAdapter(): UniffiLlmConfigAdapter {
        var json: String? = null
        val store = UniffiAppConfigStore(
            appDataDir = "/data/test",
            onLocalChange = {},
            bindings = object : UniffiAppConfigBindings {
                override fun loadConfigJson(appDataDir: String): String? = json
                override suspend fun saveConfigJson(appDataDir: String, configJson: String) {
                    json = configJson
                }
            },
        )
        return UniffiLlmConfigAdapter(
            appConfigStore = store,
            credentialStore = FakeCreds(),
            catalogLoader = UniffiLlmProviderCatalogLoader {
                listOf(LlmProvider("open_ai", apiHost = "https://api.openai.com", strategy = "OPEN_AI"))
            },
        )
    }

    @Test
    fun `fetches models describes capability and runs connection test`() = runTest {
        var capturedModelsReq: FfiLlmModelsRequestV1? = null
        var capturedCompletionReq: FfiLlmCompletionRequestV1? = null
        val catalogAdapter = UniffiLlmCatalogAdapter(
            configurationPort = createConfigAdapter(),
            bindings = object : UniffiLlmRuntimeBindings {
                override suspend fun listModels(request: FfiLlmModelsRequestV1): List<FfiLlmModelSummary> {
                    capturedModelsReq = request
                    return listOf(
                        FfiLlmModelSummary(
                            model = "gpt-4.1",
                            displayName = "GPT-4.1",
                            inputPrice = 2.0,
                            outputPrice = 8.0,
                            cacheReadPrice = null,
                            cacheWritePrice = null,
                            contextWindow = 1_000_000uL,
                            maxOutputTokens = 32_768uL,
                            knowledgeCutoff = null,
                            releaseDate = null,
                            lastUpdated = null,
                            inputModalities = listOf(FfiLlmModality.TEXT, FfiLlmModality.IMAGE),
                            outputModalities = listOf(FfiLlmModality.TEXT),
                            supportsMultimodal = true,
                            supportsTools = true,
                            supportsReasoning = false,
                            supportsTemperature = true,
                            supportsStructuredOutput = true,
                            supportsPromptCaching = true,
                            metadataSources = emptyList(),
                            reasoningMode = FfiLlmReasoningMode.Effort(
                                supportedLevels = listOf(FfiLlmThinkingLevel.Low, FfiLlmThinkingLevel.High),
                            ),
                            tokenLimitKey = "max_completion_tokens",
                            supportedThinkingLevels = listOf(FfiLlmThinkingLevel.Low, FfiLlmThinkingLevel.High),
                        ),
                    )
                }

                override suspend fun describeModel(config: FfiLlmConfig): FfiLlmModelSummary? = null

                override suspend fun complete(request: FfiLlmCompletionRequestV1): FfiLlmCompletionResponse {
                    capturedCompletionReq = request
                    return FfiLlmCompletionResponse(
                        text = "OK",
                        json = null,
                        usage = null,
                        execution = FfiLlmExecutionMetadata(
                            requestedFormat = FfiLlmResponseFormatKind.TEXT,
                            appliedFormat = FfiLlmResponseFormatKind.TEXT,
                            warnings = emptyList(),
                            attempts = 1u,
                        ),
                    )
                }
            },
            secretFactory = { FfiSecret(NoHandle) },
        )

        val models = catalogAdapter.fetchProviderModels(
            providerId = "open_ai",
            setting = LlmProviderSetting(apiHost = "https://api.openai.com"),
            apiKey = "sk-test",
        )
        assertEquals(1, models.size)
        assertEquals("gpt-4.1", models.single().model)
        val meta = models.single().metadata!!
        assertEquals(1_000_000L, meta.contextWindow)
        assertEquals(true, meta.supportsTemperature)
        assertEquals("max_completion_tokens", meta.tokenLimitKey)
        assertEquals("effort", meta.reasoningMode?.type)
        assertEquals(listOf("low", "high"), meta.reasoningMode?.supportedLevels)
        assertEquals(listOf("low", "high"), meta.supportedThinkingLevels)
        assertEquals(listOf("text", "image"), meta.inputModalities)
        assertEquals(listOf("text"), meta.outputModalities)
        assertEquals("open_ai", capturedModelsReq?.providerId)

        val elapsed = catalogAdapter.testProviderConnection(
            providerId = "open_ai",
            setting = LlmProviderSetting(apiHost = "https://api.openai.com"),
            model = "gpt-4.1",
            apiKey = "sk-test",
        )
        assertTrue(elapsed >= 0L)
        assertEquals(FfiLlmGenerateSourceV1.CONNECTION_TEST, capturedCompletionReq?.source)
        assertEquals("gpt-4.1", capturedCompletionReq?.config?.model)
    }

    @Test
    fun `maps runtime auth failures cleanly on connection test`() = runTest {
        val catalogAdapter = UniffiLlmCatalogAdapter(
            configurationPort = createConfigAdapter(),
            bindings = object : UniffiLlmRuntimeBindings {
                override suspend fun listModels(request: FfiLlmModelsRequestV1) = emptyList<FfiLlmModelSummary>()
                override suspend fun describeModel(config: FfiLlmConfig): FfiLlmModelSummary? = null
                override suspend fun complete(request: FfiLlmCompletionRequestV1): FfiLlmCompletionResponse {
                    throw SonaCoreBindingException.LlmRuntime("authentication", "Invalid key", null)
                }
            },
            secretFactory = { FfiSecret(NoHandle) },
        )

        try {
            catalogAdapter.testProviderConnection(
                providerId = "open_ai",
                setting = LlmProviderSetting(apiHost = "https://api.openai.com"),
                model = "gpt-4.1",
                apiKey = "sk-bad",
            )
            fail("Expected authentication failure")
        } catch (error: LlmTaskException) {
            assertEquals(LlmFailureCategory.AUTHENTICATION, error.category)
        }
    }

    @Test
    fun `connection test without model uses listModels when supported and rejects when unsupported`() = runTest {
        var listedModels = false
        val catalogAdapter = UniffiLlmCatalogAdapter(
            configurationPort = createConfigAdapter(),
            bindings = object : UniffiLlmRuntimeBindings {
                override suspend fun listModels(request: FfiLlmModelsRequestV1): List<FfiLlmModelSummary> {
                    listedModels = true
                    return emptyList()
                }
                override suspend fun describeModel(config: FfiLlmConfig): FfiLlmModelSummary? = null
                override suspend fun complete(request: FfiLlmCompletionRequestV1): FfiLlmCompletionResponse {
                    fail("complete should not be called without a model")
                    throw IllegalStateException()
                }
            },
            secretFactory = { FfiSecret(NoHandle) },
        )

        val latency = catalogAdapter.testProviderConnection(
            providerId = "open_ai",
            setting = LlmProviderSetting(apiHost = "https://api.openai.com"),
            model = "",
            apiKey = "sk-test",
        )
        assertTrue(listedModels)
        assertTrue(latency >= 0L)

        try {
            catalogAdapter.testProviderConnection(
                providerId = "anthropic",
                setting = LlmProviderSetting(apiHost = "https://api.anthropic.com"),
                model = "",
                apiKey = "sk-test",
            )
            fail("Expected NOT_CONFIGURED when model listing is unsupported and model is blank")
        } catch (error: LlmTaskException) {
            assertEquals(LlmFailureCategory.NOT_CONFIGURED, error.category)
        }
    }
}
