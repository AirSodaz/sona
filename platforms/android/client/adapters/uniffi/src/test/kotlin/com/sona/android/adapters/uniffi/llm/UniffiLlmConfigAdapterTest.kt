package com.sona.android.adapters.uniffi.llm

import com.sona.android.adapters.uniffi.config.UniffiAppConfigBindings
import com.sona.android.adapters.uniffi.config.UniffiAppConfigStore
import com.sona.android.application.llm.LlmCredentialStorePort
import com.sona.android.application.llm.LlmCustomProviderStrategy
import com.sona.android.application.llm.LlmFeatureBinding
import com.sona.android.application.llm.LlmFeatureSlot
import com.sona.android.application.llm.LlmModelEntry
import com.sona.android.application.llm.LlmModelMetadata
import com.sona.android.application.llm.LlmProvider
import com.sona.android.application.llm.LlmProviderSetting
import com.sona.android.application.llm.LlmReasoningMode
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UniffiLlmConfigAdapterTest {

    private class FakeCredentialStore : LlmCredentialStorePort {
        val keys = mutableMapOf<String, String>()
        override val credentialChanges = MutableStateFlow(0L)

        override suspend fun loadApiKey(providerId: String): String? = keys[providerId]
        override suspend fun listConfiguredProviderIds(): Set<String> = keys.keys.toSet()
        override suspend fun saveProviderApiKey(providerId: String, apiKey: String) {
            keys[providerId] = apiKey
            credentialChanges.value += 1
        }
        override suspend fun clearProviderApiKey(providerId: String) {
            keys.remove(providerId)
            credentialChanges.value += 1
        }
        override suspend fun clearAll() {
            keys.clear()
            credentialChanges.value += 1
        }
    }

    @Test
    fun `persists provider configs feature bindings custom providers and preserves unrelated appConfig`() =
        runTest {
            var storedJson: String? = """
                {
                  "sona-config": {
                    "configVersion": 10,
                    "language": "zh",
                    "llmSettings": {
                      "selections": {
                        "summaryReasoningBudget": 4096
                      }
                    }
                  }
                }
            """.trimIndent()
            var syncNotifications = 0
            val store = UniffiAppConfigStore(
                appDataDir = "/data/test",
                onLocalChange = { syncNotifications += 1 },
                bindings = object : UniffiAppConfigBindings {
                    override fun loadConfigJson(appDataDir: String): String? = storedJson
                    override fun saveConfigJson(appDataDir: String, configJson: String) {
                        storedJson = configJson
                    }
                },
            )
            val credStore = FakeCredentialStore()
            val adapter = UniffiLlmConfigAdapter(
                appConfigStore = store,
                credentialStore = credStore,
                catalogLoader = UniffiLlmProviderCatalogLoader {
                    listOf(
                        LlmProvider(id = "open_ai", apiHost = "https://api.openai.com", strategy = "OPEN_AI"),
                        LlmProvider(id = "deep_seek", apiHost = "https://api.deepseek.com", strategy = "DEEP_SEEK"),
                    )
                },
                nowIsoString = { "2026-12-07T00:00:00Z" },
            )

            adapter.saveProviderConfiguration(
                providerId = "open_ai",
                setting = LlmProviderSetting(apiHost = "https://api.openai.com"),
                apiKey = "sk-openai-123",
            )
            adapter.upsertProviderModels(
                providerId = "open_ai",
                entries = listOf(
                    LlmModelEntry(
                        id = UniffiLlmConfigAdapter.modelEntryId("open_ai", "gpt-4.1"),
                        provider = "open_ai",
                        model = "gpt-4.1",
                        source = "provider",
                        metadata = LlmModelMetadata(supportsReasoning = true),
                    ),
                ),
            )
            val custom = adapter.addCustomProvider(
                name = "Local Gateway",
                strategy = LlmCustomProviderStrategy.OPENAI_RESPONSES,
                setting = LlmProviderSetting(apiHost = "https://gw.example.com"),
                apiKey = "sk-custom",
            )
            adapter.upsertProviderModels(
                providerId = custom.id,
                entries = listOf(
                    LlmModelEntry(
                        id = UniffiLlmConfigAdapter.modelEntryId(custom.id, "o3-mini"),
                        provider = custom.id,
                        model = "o3-mini",
                    ),
                ),
            )
            adapter.saveFeatureBinding(
                slot = LlmFeatureSlot.SUMMARY,
                binding = LlmFeatureBinding(
                    modelId = UniffiLlmConfigAdapter.modelEntryId(custom.id, "o3-mini"),
                    temperature = 0.2f,
                    reasoningEnabled = true,
                    reasoningLevel = "high",
                    reasoningBudget = 4096,
                ),
            )
            adapter.saveRequestTimeoutSeconds(90)

            val summaryCfg = adapter.resolveConfigForFeature(LlmFeatureSlot.SUMMARY)
            assertNotNull(summaryCfg)
            assertEquals(custom.id, summaryCfg!!.providerId)
            assertEquals("o3-mini", summaryCfg.model)
            assertEquals("openai_responses", summaryCfg.strategy)
            assertEquals("/v1/responses", summaryCfg.apiPath)
            assertEquals(0.2f, summaryCfg.temperature)
            assertEquals(true, summaryCfg.reasoningEnabled)
            assertEquals("high", summaryCfg.reasoningLevel)
            assertEquals(90L, summaryCfg.timeoutSeconds)
            assertEquals("sk-custom", credStore.loadApiKey(custom.id))

            // Secrets must never be written into SQLite AppConfig JSON
            val root = Json.parseToJsonElement(storedJson!!).jsonObject["sona-config"]!!.jsonObject
            assertEquals("zh", root["language"]!!.jsonPrimitive.content)
            val providersJson = root["llmSettings"]!!.jsonObject["providers"]!!.jsonObject
            assertEquals("", providersJson["open_ai"]!!.jsonObject["apiKey"]!!.jsonPrimitive.content)
            assertTrue(syncNotifications >= 4)

            // Deleting custom provider clears bindings & credentials cleanly
            adapter.removeCustomProvider(custom.id)
            assertNull(adapter.resolveConfigForFeature(LlmFeatureSlot.SUMMARY))
            assertNull(credStore.loadApiKey(custom.id))
            assertFalse(adapter.serviceSettings.first().customProviders.containsKey(custom.id))
        }

    @Test
    fun `respects reasoningMode effort vs budget and preserves desktop model metadata`() =
        runTest {
            var storedJson: String? = """
                {
                  "llmSettings": {
                    "providers": {
                      "anthropic": { "apiHost": "https://api.anthropic.com", "desktopExtra": "keep-me" }
                    },
                    "models": {
                      "anthropic::claude-3-7": {
                        "id": "anthropic::claude-3-7",
                        "provider": "anthropic",
                        "model": "claude-3-7",
                        "source": "provider",
                        "metadataOverrides": { "contextWindow": 200000 },
                        "metadata": {
                          "supportsReasoning": true,
                          "reasoningMode": { "type": "budget", "defaultBudget": 2048 },
                          "metadataSources": ["models.dev"]
                        }
                      }
                    }
                  }
                }
            """.trimIndent()
            val store = UniffiAppConfigStore(
                appDataDir = "/data/test",
                onLocalChange = {},
                bindings = object : UniffiAppConfigBindings {
                    override fun loadConfigJson(appDataDir: String): String? = storedJson
                    override fun saveConfigJson(appDataDir: String, configJson: String) {
                        storedJson = configJson
                    }
                },
            )
            val credStore = FakeCredentialStore()
            val adapter = UniffiLlmConfigAdapter(
                appConfigStore = store,
                credentialStore = credStore,
                catalogLoader = UniffiLlmProviderCatalogLoader {
                    listOf(LlmProvider(id = "anthropic", apiHost = "https://api.anthropic.com", strategy = "ANTHROPIC"))
                },
            )
            adapter.saveFeatureBinding(
                slot = LlmFeatureSlot.SUMMARY,
                binding = LlmFeatureBinding(
                    modelId = "anthropic::claude-3-7",
                    reasoningEnabled = true,
                    reasoningLevel = "high",
                    reasoningBudget = 4096,
                ),
            )
            val resolved = adapter.resolveConfigForFeature(LlmFeatureSlot.SUMMARY)
            assertEquals("4096", resolved?.reasoningLevel)

            val savedRoot = Json.parseToJsonElement(storedJson!!).jsonObject["llmSettings"]!!.jsonObject
            assertEquals(
                "keep-me",
                savedRoot["providers"]!!.jsonObject["anthropic"]!!.jsonObject["desktopExtra"]!!.jsonPrimitive.content,
            )
            val savedModel = savedRoot["models"]!!.jsonObject["anthropic::claude-3-7"]!!.jsonObject
            assertTrue(savedModel.containsKey("metadataOverrides"))
            assertTrue(savedModel["metadata"]!!.jsonObject.containsKey("metadataSources"))
        }

    @Test
    fun `unconfigured install reports legacy configuration false even with google_translate_free default`() =
        runTest {
            var storedJson: String? = null
            val store = UniffiAppConfigStore(
                appDataDir = "/data/test",
                onLocalChange = {},
                bindings = object : UniffiAppConfigBindings {
                    override fun loadConfigJson(appDataDir: String): String? = storedJson
                    override fun saveConfigJson(appDataDir: String, configJson: String) {
                        storedJson = configJson
                    }
                },
            )
            val adapter = UniffiLlmConfigAdapter(
                appConfigStore = store,
                credentialStore = FakeCredentialStore(),
                catalogLoader = UniffiLlmProviderCatalogLoader { emptyList() },
            )
            assertFalse(adapter.configuration.first().configured)
            assertNull(adapter.resolveConfigForFeature(LlmFeatureSlot.SUMMARY))
            assertNull(adapter.resolveConfigForFeature(LlmFeatureSlot.TRANSLATION))
            assertNull(adapter.resolveConfigForFeature(LlmFeatureSlot.POLISH))
        }
}
