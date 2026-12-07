package com.sona.android.app.feature.settings

import com.sona.android.app.MainDispatcherRule
import com.sona.android.application.llm.LlmConfig
import com.sona.android.application.llm.LlmConfigurationPort
import com.sona.android.application.llm.LlmCustomProvider
import com.sona.android.application.llm.LlmCustomProviderStrategy
import com.sona.android.application.llm.LlmDiscoveredModel
import com.sona.android.application.llm.LlmFailureCategory
import com.sona.android.application.llm.LlmFeatureBinding
import com.sona.android.application.llm.LlmFeatureSlot
import com.sona.android.application.llm.LlmModelEntry
import com.sona.android.application.llm.LlmModelMetadata
import com.sona.android.application.llm.LlmProvider
import com.sona.android.application.llm.LlmProviderSetting
import com.sona.android.application.llm.LlmRuntimeCatalogPort
import com.sona.android.application.llm.LlmServiceSettings
import com.sona.android.application.llm.LlmTaskException
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class LlmSettingsViewModelTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    private val defaultProviders = listOf(
        LlmProvider(
            id = "open_ai",
            aliases = listOf("openai"),
            apiHost = "https://api.openai.com",
            strategy = "OPEN_AI",
        ),
        LlmProvider(
            id = "anthropic",
            aliases = listOf("claude"),
            apiHost = "https://api.anthropic.com",
            strategy = "ANTHROPIC",
        ),
    )

    @Test
    fun `initial state loads catalog with remote builtins translation providers and credentials`() =
        runTest(mainDispatcherRule.dispatcher) {
            val repo = FakeLlmConfigurationPort(defaultProviders)
            repo.saveProviderConfiguration(
                providerId = "open_ai",
                setting = LlmProviderSetting(apiHost = "https://api.openai.com"),
                apiKey = "sk-test",
            )
            val vm = LlmSettingsViewModel(repo)
            advanceUntilIdle()

            val state = vm.state.value
            assertTrue(state.catalog.any { it.id == "open_ai" })
            assertTrue(state.catalog.any { it.id == "google_translate_free" })
            assertTrue("open_ai" in state.configuredCredentialIds)
        }

    @Test
    fun `fetches provider models tests connection and binds feature slot with parameters`() =
        runTest(mainDispatcherRule.dispatcher) {
            val repo = FakeLlmConfigurationPort(defaultProviders)
            val runtime = FakeRuntimeCatalogPort()
            val vm = LlmSettingsViewModel(repo, runtime)
            advanceUntilIdle()

            vm.openProvider("open_ai")
            advanceUntilIdle()
            vm.updateDraftApiKey("sk-openai")
            vm.saveEditingProvider()
            advanceUntilIdle()

            vm.fetchModelsForEditingProvider()
            advanceUntilIdle()
            assertEquals(1, vm.state.value.discoveredModels.size)

            vm.toggleDiscoveredModel(vm.state.value.discoveredModels.single(), enabled = true)
            advanceUntilIdle()
            assertTrue(vm.state.value.serviceSettings.models.containsKey("open_ai::gpt-4.1"))

            vm.testProviderConnection("open_ai")
            advanceUntilIdle()
            assertEquals(LlmConnectionTestState.Success(42L), vm.state.value.testStates["open_ai"])

            vm.saveFeatureBinding(
                slot = LlmFeatureSlot.POLISH,
                binding = LlmFeatureBinding(
                    modelId = "open_ai::gpt-4.1",
                    temperature = 0.4f,
                    reasoningEnabled = true,
                    reasoningLevel = "high",
                ),
            )
            advanceUntilIdle()

            val bound = vm.state.value.serviceSettings.selections.polish
            assertEquals("open_ai::gpt-4.1", bound.modelId)
            assertEquals(0.4f, bound.temperature)
            assertEquals(true, bound.reasoningEnabled)
            assertEquals("high", bound.reasoningLevel)
        }

    @Test
    fun `creates custom provider and maps connection failure state`() =
        runTest(mainDispatcherRule.dispatcher) {
            val repo = FakeLlmConfigurationPort(defaultProviders)
            val runtime = FakeRuntimeCatalogPort(failConnection = true)
            val vm = LlmSettingsViewModel(repo, runtime)
            advanceUntilIdle()

            vm.saveCustomProvider(
                id = null,
                name = "My Proxy",
                strategy = LlmCustomProviderStrategy.OPENAI_RESPONSES,
                apiHost = "https://proxy.example.com",
                apiKey = "sk-proxy",
            )
            advanceUntilIdle()

            val customId = vm.state.value.serviceSettings.customProviders.keys.single()
            assertNotNull(vm.state.value.descriptorFor(customId))

            vm.testProviderConnection(customId)
            advanceUntilIdle()
            assertTrue(vm.state.value.testStates[customId] is LlmConnectionTestState.Error)

            vm.deleteCustomProvider(customId)
            advanceUntilIdle()
            assertTrue(vm.state.value.serviceSettings.customProviders.isEmpty())
            assertNull(vm.state.value.editingProviderId)
        }

    @Test
    fun `updates request timeout and resets all settings on clearAll`() =
        runTest(mainDispatcherRule.dispatcher) {
            val repo = FakeLlmConfigurationPort(defaultProviders)
            val vm = LlmSettingsViewModel(repo)
            advanceUntilIdle()

            vm.saveRequestTimeoutSeconds(300)
            advanceUntilIdle()
            assertEquals(300, vm.state.value.serviceSettings.requestTimeoutSeconds)

            vm.clearAll()
            advanceUntilIdle()
            assertFalse("open_ai" in vm.state.value.configuredCredentialIds)
            assertEquals(180, vm.state.value.serviceSettings.requestTimeoutSeconds)
        }

    @Test
    fun `checks appId requirement and resets default apiPath when custom provider strategy changes`() =
        runTest(mainDispatcherRule.dispatcher) {
            val repo = FakeLlmConfigurationPort(defaultProviders)
            val vm = LlmSettingsViewModel(repo)
            advanceUntilIdle()

            vm.openProvider("baidu_translate")
            advanceUntilIdle()
            vm.updateDraftApiKey("secret-only")
            vm.saveEditingProvider()
            advanceUntilIdle()
            val baidu = vm.state.value.descriptorFor("baidu_translate")!!
            assertFalse(vm.state.value.isProviderConfigured(baidu))

            vm.updateProviderSetting(vm.state.value.draftProviderSetting.copy(appId = "app-1"))
            vm.saveEditingProvider()
            advanceUntilIdle()
            assertTrue(vm.state.value.isProviderConfigured(baidu))

            vm.saveCustomProvider(
                id = null,
                name = "GW",
                strategy = LlmCustomProviderStrategy.OPENAI_COMPATIBLE,
                apiHost = "https://gw.example.com",
                apiKey = "sk-gw",
            )
            advanceUntilIdle()
            val customId = vm.state.value.serviceSettings.customProviders.keys.single()
            assertEquals("/v1/chat/completions", vm.state.value.serviceSettings.providers[customId]?.apiPath)

            vm.openProvider(customId)
            advanceUntilIdle()
            vm.saveCustomProvider(
                id = customId,
                name = "GW",
                strategy = LlmCustomProviderStrategy.OPENAI_RESPONSES,
                apiHost = "https://gw2.example.com",
                apiKey = "",
            )
            advanceUntilIdle()
            assertEquals("/v1/responses", vm.state.value.serviceSettings.providers[customId]?.apiPath)
            assertEquals("/v1/responses", vm.state.value.draftProviderSetting.apiPath)
            assertEquals("https://gw2.example.com", vm.state.value.draftProviderSetting.apiHost)
        }

    @Test
    fun `persists draft host and api key when adding model directly`() =
        runTest(mainDispatcherRule.dispatcher) {
            val repo = FakeLlmConfigurationPort(defaultProviders)
            val runtime = FakeRuntimeCatalogPort()
            val vm = LlmSettingsViewModel(repo, runtime)
            advanceUntilIdle()

            vm.openProvider("open_ai")
            advanceUntilIdle()
            vm.updateProviderSetting(LlmProviderSetting(apiHost = "https://custom-oa.example.com"))
            vm.updateDraftApiKey("sk-draft-1")
            vm.updateManualModelInput("gpt-4.1")
            vm.addManualModel()
            advanceUntilIdle()

            assertEquals("https://custom-oa.example.com", vm.state.value.serviceSettings.providers["open_ai"]?.apiHost)
            assertEquals("sk-draft-1", repo.loadApiKey("open_ai"))
            assertEquals("", vm.state.value.draftApiKey)
            assertTrue(vm.state.value.hasStoredApiKey)
            assertTrue(vm.state.value.serviceSettings.models.containsKey("open_ai::gpt-4.1"))
        }

    @Test
    fun `rejects placeholder base urls like cloudflare account_id in isProviderConfigured`() =
        runTest(mainDispatcherRule.dispatcher) {
            val providers = defaultProviders + LlmProvider(
                id = "cloudflare_workers_ai",
                apiHost = "https://api.cloudflare.com/client/v4/accounts/{account_id}/ai/v1",
                strategy = "CLOUDFLARE_WORKERS_AI",
            )
            val repo = FakeLlmConfigurationPort(providers)
            val vm = LlmSettingsViewModel(repo)
            advanceUntilIdle()

            vm.openProvider("cloudflare_workers_ai")
            advanceUntilIdle()
            vm.updateDraftApiKey("cf-secret")
            vm.saveEditingProvider()
            advanceUntilIdle()

            val descriptor = vm.state.value.descriptorFor("cloudflare_workers_ai")!!
            assertFalse(vm.state.value.isProviderConfigured(descriptor))

            vm.updateProviderSetting(
                vm.state.value.draftProviderSetting.copy(
                    apiHost = "https://api.cloudflare.com/client/v4/accounts/acct-123/ai/v1",
                ),
            )
            vm.saveEditingProvider()
            advanceUntilIdle()
            assertTrue(vm.state.value.isProviderConfigured(descriptor))
        }
}

private class FakeLlmConfigurationPort(
    initialProviders: List<LlmProvider>,
) : LlmConfigurationPort {
    override val providers: Flow<List<LlmProvider>> = MutableStateFlow(initialProviders)
    override val configuration: Flow<LlmConfig> = MutableStateFlow(LlmConfig())
    private val mutableSettings = MutableStateFlow(LlmServiceSettings())
    override val serviceSettings: Flow<LlmServiceSettings> = mutableSettings
    private val changes = MutableStateFlow(0L)
    override val credentialChanges: Flow<Long> = changes
    private val keys = mutableMapOf<String, String>()

    override suspend fun save(config: LlmConfig, apiKey: String) {}
    override suspend fun loadApiKey(): String? = null
    override suspend fun loadApiKey(providerId: String): String? = keys[providerId]
    override suspend fun listConfiguredProviderIds(): Set<String> = keys.keys.toSet()
    override suspend fun saveProviderApiKey(providerId: String, apiKey: String) {
        keys[providerId] = apiKey
        changes.value += 1
    }
    override suspend fun clearProviderApiKey(providerId: String) {
        keys.remove(providerId)
        changes.value += 1
    }
    override suspend fun clear() {
        keys.clear()
        mutableSettings.value = LlmServiceSettings()
        changes.value += 1
    }
    override suspend fun currentServiceSettings(): LlmServiceSettings = mutableSettings.value
    override suspend fun saveProviderConfiguration(
        providerId: String,
        setting: LlmProviderSetting,
        apiKey: String?,
        clearApiKey: Boolean,
    ) {
        if (clearApiKey) keys.remove(providerId) else if (!apiKey.isNullOrBlank()) keys[providerId] = apiKey
        mutableSettings.value = mutableSettings.value.copy(
            activeProvider = providerId,
            providers = mutableSettings.value.providers + (providerId to setting),
        )
        changes.value += 1
    }
    override suspend fun saveFeatureBinding(slot: LlmFeatureSlot, binding: LlmFeatureBinding) {
        mutableSettings.value = mutableSettings.value.copy(
            selections = mutableSettings.value.selections.withBinding(slot, binding),
        )
    }
    override suspend fun upsertProviderModels(providerId: String, entries: List<LlmModelEntry>) {
        val next = mutableSettings.value.models.toMutableMap()
        val order = mutableSettings.value.modelOrder.toMutableList()
        entries.forEach { entry ->
            next[entry.id] = entry
            if (entry.id !in order) order += entry.id
        }
        mutableSettings.value = mutableSettings.value.copy(models = next, modelOrder = order)
    }
    override suspend fun removeModel(entryId: String) {
        mutableSettings.value = mutableSettings.value.copy(
            models = mutableSettings.value.models - entryId,
            modelOrder = mutableSettings.value.modelOrder - entryId,
        )
    }
    override suspend fun addCustomProvider(
        name: String,
        strategy: LlmCustomProviderStrategy,
        setting: LlmProviderSetting,
        apiKey: String?,
    ): LlmCustomProvider {
        val id = "custom-${mutableSettings.value.customProviders.size + 1}"
        val custom = LlmCustomProvider(id = id, name = name, strategy = strategy)
        val defaultPath = setting.apiPath ?: when (strategy) {
            LlmCustomProviderStrategy.OPENAI_RESPONSES -> "/v1/responses"
            LlmCustomProviderStrategy.OPENAI_COMPATIBLE -> "/v1/chat/completions"
            else -> null
        }
        if (!apiKey.isNullOrBlank()) keys[id] = apiKey
        mutableSettings.value = mutableSettings.value.copy(
            customProviders = mutableSettings.value.customProviders + (id to custom),
            providers = mutableSettings.value.providers + (id to setting.copy(apiPath = defaultPath)),
        )
        changes.value += 1
        return custom
    }
    override suspend fun updateCustomProvider(
        id: String,
        name: String,
        strategy: LlmCustomProviderStrategy,
    ) {
        val existing = mutableSettings.value.customProviders[id] ?: return
        mutableSettings.value = mutableSettings.value.copy(
            customProviders = mutableSettings.value.customProviders + (id to existing.copy(name = name, strategy = strategy)),
        )
    }
    override suspend fun removeCustomProvider(id: String) {
        keys.remove(id)
        mutableSettings.value = mutableSettings.value.copy(
            customProviders = mutableSettings.value.customProviders - id,
            providers = mutableSettings.value.providers - id,
        )
        changes.value += 1
    }
    override suspend fun saveRequestTimeoutSeconds(timeoutSeconds: Int) {
        mutableSettings.value = mutableSettings.value.copy(requestTimeoutSeconds = timeoutSeconds)
    }
}

private class FakeRuntimeCatalogPort(
    private val failConnection: Boolean = false,
) : LlmRuntimeCatalogPort {
    override suspend fun fetchProviderModels(
        providerId: String,
        setting: LlmProviderSetting,
        apiKey: String,
    ): List<LlmDiscoveredModel> = listOf(
        LlmDiscoveredModel(
            model = "gpt-4.1",
            metadata = LlmModelMetadata(supportsReasoning = true, supportsTools = true),
        ),
    )

    override suspend fun describeModel(
        providerId: String,
        setting: LlmProviderSetting,
        model: String,
        apiKey: String,
    ): LlmModelMetadata? = LlmModelMetadata(supportsReasoning = true)

    override suspend fun testProviderConnection(
        providerId: String,
        setting: LlmProviderSetting,
        model: String,
        apiKey: String,
    ): Long {
        if (failConnection) throw LlmTaskException(LlmFailureCategory.AUTHENTICATION)
        return 42L
    }
}
