package com.sona.android.adapters.android.sync

import com.sona.android.application.llm.LlmConfig
import com.sona.android.application.llm.LlmConfigurationPort
import com.sona.android.application.llm.LlmProvider
import com.sona.android.application.recording.ActiveBatchCredential
import com.sona.android.application.recording.BatchCredentialConfiguration
import com.sona.android.application.recording.BatchCredentialResolverPort
import com.sona.android.application.recording.BatchCredentialSettingsPort
import com.sona.android.application.recording.OnlineBatchCredential
import com.sona.android.application.sync.AppCredentialRecord
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AndroidAppCredentialBridgeTest {
    @Test
    fun `lists configured LLM and batch ASR secrets cleanly`() = runTest {
        val llm = FakeLlmConfigurationPort(
            initial = LlmConfig(providerId = "openai", baseUrl = "https://api.openai.com", model = "gpt-4o", configured = true),
            initialKeys = mutableMapOf("openai" to "sk-llm-123", "anthropic" to "sk-ant-456"),
        )
        val batch = FakeBatchCredentialStore(
            selectedProviderId = "volcengine-doubao",
            initialKeys = mutableMapOf("volcengine-doubao" to "volc-secret", "deepgram" to "dg-secret"),
        )
        val bridge = AndroidAppCredentialBridge(llm, batch, batch, clockMillis = { 9_000L })

        val listed = bridge.listLocalCredentials().associateBy { it.entityId }
        assertEquals(4, listed.size)
        assertEquals("llm_provider", listed.getValue("llm_provider::openai").category)
        assertEquals("sk-llm-123", listed.getValue("llm_provider::openai").fields["apiKey"])
        assertEquals("sk-ant-456", listed.getValue("llm_provider::anthropic").fields["apiKey"])
        assertEquals("asr_online", listed.getValue("asr_online::volcengine-doubao").category)
        assertEquals("volc-secret", listed.getValue("asr_online::volcengine-doubao").fields["apiKey"])
        assertEquals("dg-secret", listed.getValue("asr_online::deepgram").fields["apiKey"])
    }

    @Test
    fun `upserts and deletes LLM and ASR credentials without failing on Desktop-only categories`() = runTest {
        val llm = FakeLlmConfigurationPort(
            initial = LlmConfig(providerId = "open_ai_compatible", configured = false),
            providerList = listOf(LlmProvider(id = "anthropic", apiHost = "https://api.anthropic.com", strategy = "ANTHROPIC")),
        )
        val batch = FakeBatchCredentialStore()
        val bridge = AndroidAppCredentialBridge(llm, batch, batch)

        assertTrue(
            bridge.upsertLocalCredential(
                AppCredentialRecord(
                    entityId = "llm_provider::anthropic",
                    category = "llm_provider",
                    targetId = "anthropic",
                    fields = mapOf("apiKey" to "sk-ant-999"),
                    updatedAtMs = 100L,
                ),
            ),
        )
        // Storing a remote credential never overwrites the local active LLM provider selection.
        assertEquals("open_ai_compatible", llm.state.value.providerId)
        assertFalse(llm.state.value.configured)
        assertEquals("sk-ant-999", llm.loadApiKey("anthropic"))

        assertTrue(
            bridge.upsertLocalCredential(
                AppCredentialRecord(
                    entityId = "asr_online::groqWhisper",
                    category = "asr_online",
                    targetId = "groqWhisper",
                    fields = mapOf("apiKey" to "gsk-abc"),
                    updatedAtMs = 100L,
                ),
            ),
        )
        assertEquals("gsk-abc", batch.load("groq-whisper")?.apiKey)

        // Desktop-only or unmapped categories are safely ignored on legacy split bridge without marking applied.
        assertFalse(
            bridge.upsertLocalCredential(
                AppCredentialRecord(
                    entityId = "media_server::0",
                    category = "media_server",
                    targetId = "0",
                    fields = mapOf("apiKey" to "emby-token"),
                    updatedAtMs = 100L,
                ),
            ),
        )
        assertFalse(
            bridge.upsertLocalCredential(
                AppCredentialRecord(
                    entityId = "asr_batch::deepgram",
                    category = "asr_batch",
                    targetId = "deepgram",
                    fields = mapOf("apiKey" to "dg-batch"),
                    updatedAtMs = 100L,
                ),
            ),
        )

        bridge.deleteLocalCredential("llm_provider::anthropic")
        bridge.deleteLocalCredential("asr_online::groq-whisper")
        assertNull(llm.loadApiKey("anthropic"))
        assertNull(batch.load("groq-whisper"))
    }

    @Test
    fun `preserves active LLM selection and existing keys when remote sync delivers another provider`() = runTest {
        val llm = FakeLlmConfigurationPort(
            initial = LlmConfig(
                providerId = "openai",
                baseUrl = "https://api.openai.com",
                model = "gpt-4o",
                configured = true,
            ),
            initialKeys = mutableMapOf("openai" to "sk-openai-1"),
            providerList = listOf(
                LlmProvider(id = "openai", apiHost = "https://api.openai.com", strategy = "OPENAI"),
                LlmProvider(id = "anthropic", apiHost = "https://api.anthropic.com", strategy = "ANTHROPIC"),
            ),
        )
        val batch = FakeBatchCredentialStore()
        val bridge = AndroidAppCredentialBridge(llm, batch, batch)

        assertTrue(
            bridge.upsertLocalCredential(
                AppCredentialRecord(
                    entityId = "llm_provider::anthropic",
                    category = "llm_provider",
                    targetId = "anthropic",
                    fields = mapOf("apiKey" to "sk-ant-switched"),
                    updatedAtMs = 200L,
                ),
            ),
        )
        assertEquals("openai", llm.state.value.providerId)
        assertEquals("https://api.openai.com", llm.state.value.baseUrl)
        assertEquals("sk-openai-1", llm.loadApiKey())
        assertEquals("sk-ant-switched", llm.loadApiKey("anthropic"))
        assertEquals(setOf("openai", "anthropic"), llm.listConfiguredProviderIds())
    }

    private class FakeLlmConfigurationPort(
        initial: LlmConfig,
        private val initialKeys: MutableMap<String, String> = mutableMapOf(),
        private val providerList: List<LlmProvider> = emptyList(),
    ) : LlmConfigurationPort {
        val state = MutableStateFlow(initial)
        override val providers: Flow<List<LlmProvider>> = flowOf(providerList)
        override val configuration: Flow<LlmConfig> = state
        override suspend fun save(config: LlmConfig, apiKey: String) {
            state.value = config
            if (apiKey.isNotBlank()) initialKeys[config.providerId] = apiKey else initialKeys.remove(config.providerId)
        }
        override suspend fun loadApiKey(): String? = initialKeys[state.value.providerId]
        override suspend fun loadApiKey(providerId: String): String? = initialKeys[providerId]
        override suspend fun listConfiguredProviderIds(): Set<String> = initialKeys.keys.toSet()
        override suspend fun saveProviderApiKey(providerId: String, apiKey: String) {
            initialKeys[providerId] = apiKey
        }
        override suspend fun clearProviderApiKey(providerId: String) {
            initialKeys.remove(providerId)
            if (state.value.providerId == providerId) {
                state.value = state.value.copy(configured = false)
            }
        }
        override suspend fun clear() {
            initialKeys.remove(state.value.providerId)
            state.value = LlmConfig(configured = false)
        }
    }

    private class FakeBatchCredentialStore(
        private var selectedProviderId: String = "volcengine-doubao",
        private val initialKeys: MutableMap<String, String> = mutableMapOf(),
    ) : BatchCredentialSettingsPort, BatchCredentialResolverPort {
        private val flow = MutableStateFlow(BatchCredentialConfiguration(selectedProviderId, initialKeys.keys.toSet()))
        override val configuration: Flow<BatchCredentialConfiguration> = flow
        override suspend fun selectProvider(providerId: String) {
            selectedProviderId = providerId
            emit()
        }
        override suspend fun save(providerId: String, credential: OnlineBatchCredential) {
            initialKeys[providerId] = credential.apiKey
            emit()
        }
        override suspend fun clear(providerId: String) {
            initialKeys.remove(providerId)
            emit()
        }
        override suspend fun loadActive(): ActiveBatchCredential? =
            initialKeys[selectedProviderId]?.let { ActiveBatchCredential(selectedProviderId, OnlineBatchCredential(it)) }
        override suspend fun load(providerId: String): OnlineBatchCredential? =
            initialKeys[providerId]?.let(::OnlineBatchCredential)
        private fun emit() {
            flow.value = BatchCredentialConfiguration(selectedProviderId, initialKeys.keys.toSet())
        }
    }
}
