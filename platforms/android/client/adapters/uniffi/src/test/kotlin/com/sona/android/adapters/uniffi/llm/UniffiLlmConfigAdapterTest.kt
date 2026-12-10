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
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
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
                    override suspend fun saveConfigJson(appDataDir: String, configJson: String) {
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
                        id = UniffiLlmConfigAdapter.modelEntryId(custom.id, "gemini-2.5-pro"),
                        provider = custom.id,
                        model = "gemini-2.5-pro",
                    ),
                ),
            )
            adapter.saveFeatureBinding(
                slot = LlmFeatureSlot.SUMMARY,
                binding = LlmFeatureBinding(
                    modelId = UniffiLlmConfigAdapter.modelEntryId(custom.id, "gemini-2.5-pro"),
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
            assertEquals("gemini-2.5-pro", summaryCfg.model)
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
            assertFalse(providersJson["open_ai"]!!.jsonObject.containsKey("apiKey"))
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
                          "supportsTemperature": false,
                          "reasoningMode": {
                            "type": "budget",
                            "min_budget": 1024,
                            "max_budget": 32000,
                            "default_budget": 2048,
                            "extraRmField": "keep-rm"
                          },
                          "supportedThinkingLevels": [{"mode": "low"}, {"mode": "high"}],
                          "tokenLimitKey": "max_tokens",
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
                    override suspend fun saveConfigJson(appDataDir: String, configJson: String) {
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
                    temperature = 0.7f,
                    reasoningEnabled = true,
                    reasoningLevel = "high",
                    reasoningBudget = 4096,
                ),
            )
            // Partial refresh without reasoningMode/supportsTemperature must merge, not wipe synced fields
            adapter.upsertProviderModels(
                providerId = "anthropic",
                entries = listOf(
                    LlmModelEntry(
                        id = "anthropic::claude-3-7",
                        provider = "anthropic",
                        model = "claude-3-7",
                        source = "provider",
                        metadata = LlmModelMetadata(contextWindow = 200_000L),
                    ),
                ),
            )
            val resolved = adapter.resolveConfigForFeature(LlmFeatureSlot.SUMMARY)
            assertEquals("4096", resolved?.reasoningLevel)
            assertNull(resolved?.temperature)

            val savedRoot = Json.parseToJsonElement(storedJson!!).jsonObject["llmSettings"]!!.jsonObject
            assertEquals(
                "keep-me",
                savedRoot["providers"]!!.jsonObject["anthropic"]!!.jsonObject["desktopExtra"]!!.jsonPrimitive.content,
            )
            val savedModel = savedRoot["models"]!!.jsonObject["anthropic::claude-3-7"]!!.jsonObject
            assertTrue(savedModel.containsKey("metadataOverrides"))
            val savedMeta = savedModel["metadata"]!!.jsonObject
            assertTrue(savedMeta.containsKey("metadataSources"))
            val savedRm = savedMeta["reasoningMode"]!!.jsonObject
            assertEquals("budget", savedRm["type"]!!.jsonPrimitive.content)
            assertEquals(1024, savedRm["min_budget"]!!.jsonPrimitive.intOrNull)
            assertEquals(32000, savedRm["max_budget"]!!.jsonPrimitive.intOrNull)
            assertEquals(2048, savedRm["default_budget"]!!.jsonPrimitive.intOrNull)
            assertEquals("keep-rm", savedRm["extraRmField"]!!.jsonPrimitive.content)
            assertEquals(
                "low",
                savedMeta["supportedThinkingLevels"]!!.jsonArray.first().jsonObject["mode"]!!.jsonPrimitive.content,
            )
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
                    override suspend fun saveConfigJson(appDataDir: String, configJson: String) {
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

    @Test
    fun `gates unsupported reasoning or temperature and handles builtin none reasoning mode`() =
        runTest {
            var storedJson: String? = null
            val store = UniffiAppConfigStore(
                appDataDir = "/data/test",
                onLocalChange = {},
                bindings = object : UniffiAppConfigBindings {
                    override fun loadConfigJson(appDataDir: String): String? = storedJson
                    override suspend fun saveConfigJson(appDataDir: String, configJson: String) {
                        storedJson = configJson
                    }
                },
            )
            val adapter = UniffiLlmConfigAdapter(
                appConfigStore = store,
                credentialStore = FakeCredentialStore(),
                catalogLoader = UniffiLlmProviderCatalogLoader {
                    listOf(
                        LlmProvider("open_ai", apiHost = "https://api.openai.com", strategy = "OPEN_AI"),
                        LlmProvider("deep_seek", apiHost = "https://api.deepseek.com", strategy = "DEEP_SEEK"),
                    )
                },
            )
            adapter.upsertProviderModels(
                providerId = "open_ai",
                entries = listOf(
                    LlmModelEntry(id = "open_ai::gpt-4o", provider = "open_ai", model = "gpt-4o"),
                ),
            )
            adapter.saveFeatureBinding(
                slot = LlmFeatureSlot.POLISH,
                binding = LlmFeatureBinding(
                    modelId = "open_ai::gpt-4o",
                    temperature = 0.5f,
                    reasoningEnabled = true,
                    reasoningLevel = "high",
                ),
            )
            val polishCfg = adapter.resolveConfigForFeature(LlmFeatureSlot.POLISH)
            assertEquals(0.5f, polishCfg?.temperature)
            assertNull(polishCfg?.reasoningEnabled)
            assertNull(polishCfg?.reasoningLevel)

            adapter.upsertProviderModels(
                providerId = "deep_seek",
                entries = listOf(
                    LlmModelEntry(
                        id = "deep_seek::deepseek-reasoner",
                        provider = "deep_seek",
                        model = "deepseek-reasoner",
                        metadata = LlmModelMetadata(
                            supportsReasoning = true,
                            supportsTemperature = false,
                            reasoningMode = com.sona.android.application.llm.LlmReasoningMode(type = "none"),
                        ),
                    ),
                ),
            )
            adapter.saveFeatureBinding(
                slot = LlmFeatureSlot.SUMMARY,
                binding = LlmFeatureBinding(
                    modelId = "deep_seek::deepseek-reasoner",
                    temperature = 0.9f,
                    reasoningEnabled = true,
                    reasoningLevel = "high",
                ),
            )
            val summaryCfg = adapter.resolveConfigForFeature(LlmFeatureSlot.SUMMARY)
            assertNull(summaryCfg?.temperature)
            assertEquals(true, summaryCfg?.reasoningEnabled)
            assertNull(summaryCfg?.reasoningLevel)
        }

    @Test
    fun `parses customProviders in JsonArray wire form`() = runTest {
        val storedJson = """
            {
              "llmSettings": {
                "activeProvider": "custom-arr-1",
                "customProviders": [
                  {
                    "id": "custom-arr-1",
                    "name": "Array Custom",
                    "strategy": "openai_compatible",
                    "createdAt": "2026-01-01T00:00:00Z"
                  }
                ],
                "providers": {
                  "custom-arr-1": { "apiHost": "https://arr.example.com/v1" }
                }
              }
            }
        """.trimIndent()
        val store = UniffiAppConfigStore(
            appDataDir = "/data/test",
            onLocalChange = {},
            bindings = object : UniffiAppConfigBindings {
                override fun loadConfigJson(appDataDir: String): String = storedJson
                override suspend fun saveConfigJson(appDataDir: String, configJson: String) = Unit
            },
        )
        val adapter = UniffiLlmConfigAdapter(
            appConfigStore = store,
            credentialStore = FakeCredentialStore(),
            catalogLoader = UniffiLlmProviderCatalogLoader { emptyList() },
        )
        val settings = adapter.currentServiceSettings()
        val parsed = settings.customProviders["custom-arr-1"]
        assertEquals("Array Custom", parsed?.name)
        assertEquals("openai_compatible", parsed?.strategy?.wireValue)
    }
}
