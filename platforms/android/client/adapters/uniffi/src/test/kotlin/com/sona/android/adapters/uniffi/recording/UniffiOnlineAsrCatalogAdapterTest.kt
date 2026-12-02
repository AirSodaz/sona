package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.LanguageMode
import com.sona.android.application.recording.OnlineAsrField
import com.sona.android.application.recording.OnlineAsrProviderConfig
import com.sona.android.application.recording.OnlineAsrSupportedModel
import com.sona.android.application.recording.OnlineBatchCredential
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.sona_uniffi_bind.FfiLanguageMode
import uniffi.sona_uniffi_bind.FfiOnlineAsrBatchCapability
import uniffi.sona_uniffi_bind.FfiOnlineAsrCapability
import uniffi.sona_uniffi_bind.FfiOnlineAsrLocalFileBatchMode
import uniffi.sona_uniffi_bind.FfiOnlineAsrProvider
import uniffi.sona_uniffi_bind.FfiOnlineAsrProviderSpec
import uniffi.sona_uniffi_bind.FfiOnlineAsrSupportedModel
import uniffi.sona_uniffi_bind.FfiOnlineAsrUiField

class UniffiOnlineAsrCatalogAdapterTest {
    @Test
    fun `maps provider descriptors fields models and filters apiKey from defaults`() = runTest {
        val adapter = UniffiOnlineAsrCatalogAdapter(
            object : UniffiOnlineCatalogBindings {
                override fun listProviders(): List<FfiOnlineAsrProvider> = listOf(
                    FfiOnlineAsrProvider(
                        id = "deepgram",
                        languages = listOf("en", "zh"),
                        languageMode = FfiLanguageMode.SELECTABLE,
                        profileId = "deepgram-default",
                        defaultsJson = "{\"apiKey\":\"must-drop\",\"model\":\"nova-3\",\"batchEndpoint\":\"https://api.deepgram.com/v1/listen\"}",
                        streaming = FfiOnlineAsrCapability(
                            supported = true,
                            requiresApiKey = true,
                            requiredConfigFields = emptyList(),
                        ),
                        batch = FfiOnlineAsrBatchCapability(
                            requiresApiKey = true,
                            requiredConfigFields = emptyList(),
                            localFileMode = FfiOnlineAsrLocalFileBatchMode(
                                supported = true,
                                endpoint = "https://api.deepgram.com/v1/listen",
                                resourceId = "",
                                unsupportedMessage = "",
                            ),
                        ),
                        spec = FfiOnlineAsrProviderSpec(
                            modelName = "Deepgram Nova",
                            consoleUrl = "https://console.deepgram.com/",
                        ),
                        models = listOf(
                            FfiOnlineAsrSupportedModel(
                                id = "nova-3",
                                name = "Nova-3",
                                modes = listOf("streaming", "batch"),
                                tags = listOf("realtime", "multilingual"),
                                isDefault = true,
                            ),
                        ),
                        fields = listOf(
                            FfiOnlineAsrUiField(name = "apiKey", fieldType = "password"),
                            FfiOnlineAsrUiField(name = "batchEndpoint", fieldType = "text"),
                        ),
                    ),
                )

                override suspend fun testProvider(
                    providerId: String,
                    apiKey: String,
                    configJson: String,
                ): Long = 0L
            },
        )

        val descriptor = adapter.loadProviders().single()

        assertEquals("deepgram", descriptor.id)
        assertEquals("Deepgram Nova", descriptor.modelName)
        assertEquals("https://console.deepgram.com/", descriptor.consoleUrl)
        assertEquals(LanguageMode.SELECTABLE, descriptor.languageMode)
        assertTrue(descriptor.supportsStreaming)
        assertTrue(descriptor.supportsBatch)
        assertFalse(descriptor.defaults.containsKey("apiKey"))
        assertEquals("nova-3", descriptor.defaults["model"])
        assertEquals(
            listOf(
                OnlineAsrField(name = "apiKey", type = "password"),
                OnlineAsrField(name = "batchEndpoint", type = "text"),
            ),
            descriptor.fields,
        )
        assertEquals(
            listOf(
                OnlineAsrSupportedModel(
                    id = "nova-3",
                    name = "Nova-3",
                    supportedModes = setOf(AsrMode.STREAMING, AsrMode.BATCH),
                    tags = listOf("realtime", "multilingual"),
                    isDefault = true,
                ),
            ),
            descriptor.models,
        )
    }

    @Test
    fun `testConnection forwards non-secret overrides without persisting secrets`() = runTest {
        var capturedProviderId: String? = null
        var capturedApiKey: String? = null
        var capturedConfigJson: String? = null

        val adapter = UniffiOnlineAsrCatalogAdapter(
            object : UniffiOnlineCatalogBindings {
                override fun listProviders(): List<FfiOnlineAsrProvider> = emptyList()

                override suspend fun testProvider(
                    providerId: String,
                    apiKey: String,
                    configJson: String,
                ): Long {
                    capturedProviderId = providerId
                    capturedApiKey = apiKey
                    capturedConfigJson = configJson
                    return 88L
                }
            },
        )

        val latency = adapter.testConnection(
            providerId = "openai-whisper",
            credential = OnlineBatchCredential("temp-secret"),
            config = OnlineAsrProviderConfig(
                model = "whisper-1",
                batchEndpoint = "https://proxy.example/v1/audio/transcriptions",
                extraFields = mapOf("apiKey" to "should-not-serialize"),
            ),
        )

        assertEquals(88L, latency)
        assertEquals("openai-whisper", capturedProviderId)
        assertEquals("temp-secret", capturedApiKey)
        assertTrue(capturedConfigJson?.contains("\"whisper-1\"") == true)
        assertTrue(capturedConfigJson?.contains("\"https://proxy.example/v1/audio/transcriptions\"") == true)
        assertFalse(capturedConfigJson?.contains("should-not-serialize") == true)
    }
}
