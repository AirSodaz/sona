package com.sona.android.application.llm

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LlmCatalogTest {

    @Test
    fun catalogIncludesRemoteBuiltinsTranslationProvidersAndCustomProvidersWithoutLocal() {
        val builtins = listOf(
            LlmProvider(id = "local", strategy = "LOCAL"),
            LlmProvider(id = "open_ai", strategy = "OPEN_AI", apiHost = "https://api.openai.com"),
            LlmProvider(id = "anthropic", strategy = "ANTHROPIC", apiHost = "https://api.anthropic.com"),
        )
        val custom = mapOf(
            "custom-1" to LlmCustomProvider(
                id = "custom-1",
                name = "My Proxy",
                strategy = LlmCustomProviderStrategy.OPENAI_COMPATIBLE,
            ),
        )

        val catalog = LlmProviderCatalog.buildCatalog(builtins, custom)
        assertFalse(catalog.any { it.id == "local" })
        assertEquals(11, catalog.size) // 2 remote builtins + 8 translation + 1 custom

        val anthropic = catalog.first { it.id == "anthropic" }
        assertFalse(anthropic.supportsModelListing)
        assertTrue(anthropic.supportsFeature(LlmFeatureSlot.POLISH))

        val freeTranslate = catalog.first { it.id == "google_translate_free" }
        assertEquals(LlmProviderCategory.TRANSLATION, freeTranslate.category)
        assertFalse(freeTranslate.requiresApiKey)
        assertFalse(freeTranslate.supportsFeature(LlmFeatureSlot.POLISH))
        assertTrue(freeTranslate.supportsFeature(LlmFeatureSlot.TRANSLATION))

        val baidu = catalog.first { it.id == "baidu_translate" }
        assertTrue(baidu.requiresAppId)
        assertFalse(
            LlmConfig(
                providerId = "baidu_translate",
                strategy = "BAIDU_TRANSLATE",
                baseUrl = baidu.defaultApiHost,
                model = "baidu_translate",
                appId = null,
            ).validate("secret"),
        )
        assertTrue(
            LlmConfig(
                providerId = "baidu_translate",
                strategy = "BAIDU_TRANSLATE",
                baseUrl = baidu.defaultApiHost,
                model = "baidu_translate",
                appId = "app-123",
            ).validate("secret"),
        )
        assertNotNull(LlmProviderCatalog.findDescriptor("custom-1", builtins, custom))
    }

    @Test
    fun infersModelCapabilitiesAndMergesMetadataPreservingSyncedFields() {
        val reasoningEntry = LlmModelEntry(
            id = "open_ai::o3-mini",
            provider = "open_ai",
            model = "o3-mini",
        )
        assertTrue(LlmModelCapabilities.supportsReasoning(reasoningEntry))
        assertFalse(LlmModelCapabilities.supportsTemperature(reasoningEntry))
        assertEquals(
            listOf(LlmReasoningLevel.LOW, LlmReasoningLevel.MEDIUM, LlmReasoningLevel.HIGH),
            LlmModelCapabilities.supportedReasoningLevels(reasoningEntry),
        )

        val chatEntry = LlmModelEntry(
            id = "open_ai::gpt-4o",
            provider = "open_ai",
            model = "gpt-4o",
        )
        assertFalse(LlmModelCapabilities.supportsReasoning(chatEntry))
        assertTrue(LlmModelCapabilities.supportsTemperature(chatEntry))

        val synced = LlmModelMetadata(
            supportsTemperature = false,
            reasoningMode = LlmReasoningMode(type = "budget", minBudget = 1024, maxBudget = 32000, defaultBudget = 4096),
            tokenLimitKey = "max_completion_tokens",
        )
        val refreshed = LlmModelMetadata(contextWindow = 200_000L)
        val merged = refreshed.mergeWith(synced)
        assertEquals(200_000L, merged.contextWindow)
        assertEquals(false, merged.supportsTemperature)
        assertEquals(4096, merged.reasoningMode?.defaultBudget)
        assertEquals("max_completion_tokens", merged.tokenLimitKey)
    }
}
