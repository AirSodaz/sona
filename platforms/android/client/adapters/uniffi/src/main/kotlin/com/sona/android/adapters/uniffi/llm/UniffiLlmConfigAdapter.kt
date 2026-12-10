package com.sona.android.adapters.uniffi.llm

import com.sona.android.adapters.uniffi.config.DeviceConfigDto
import com.sona.android.adapters.uniffi.config.PortableConfigDto
import com.sona.android.adapters.uniffi.config.UniffiAppConfigStore
import com.sona.android.adapters.uniffi.config.UniffiUnifiedConfigRepository
import com.sona.android.application.llm.DEFAULT_LLM_PROVIDER_ID
import com.sona.android.application.llm.DEFAULT_LLM_TEMPERATURE
import com.sona.android.application.llm.DEFAULT_LLM_TIMEOUT_SECONDS
import com.sona.android.application.llm.LlmConfig
import com.sona.android.application.llm.LlmConfigurationPort
import com.sona.android.application.llm.LlmCredentialStorePort
import com.sona.android.application.llm.LlmCustomProvider
import com.sona.android.application.llm.LlmCustomProviderStrategy
import com.sona.android.application.llm.LlmFeatureBinding
import com.sona.android.application.llm.LlmFeatureSelections
import com.sona.android.application.llm.LlmFeatureSlot
import com.sona.android.application.llm.LlmModelCapabilities
import com.sona.android.application.llm.LlmModelEntry
import com.sona.android.application.llm.LlmModelMetadata
import com.sona.android.application.llm.LlmProvider
import com.sona.android.application.llm.LlmProviderCatalog
import com.sona.android.application.llm.LlmProviderSetting
import com.sona.android.application.llm.LlmReasoningMode
import com.sona.android.application.llm.LlmServiceSettings
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.map
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.floatOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

internal fun interface UniffiLlmProviderCatalogLoader {
    fun loadProviders(): List<LlmProvider>
}

internal object GeneratedUniffiLlmProviderCatalogLoader : UniffiLlmProviderCatalogLoader {
    override fun loadProviders(): List<LlmProvider> = loadLlmProviders()
}

/**
 * Multi-provider LLM configuration repository backed by UniFFI SQLite `AppConfig` + Android Keystore secrets.
 * Keeps `apiKey` exclusively inside `LlmCredentialStorePort` and persists non-secret `llmSettings` and
 * `llmRequestTimeoutSeconds` into `AppConfig` JSON with cross-device sync scheduling.
 */
class UniffiLlmConfigAdapter internal constructor(
    private val appConfigStore: UniffiAppConfigStore?,
    private val unifiedConfig: UniffiUnifiedConfigRepository?,
    private val credentialStore: LlmCredentialStorePort,
    private val catalogLoader: UniffiLlmProviderCatalogLoader,
    private val nowIsoString: () -> String = { com.sona.android.application.llm.currentUtcIsoTimestamp() },
) : LlmConfigurationPort {

    internal constructor(
        appConfigStore: UniffiAppConfigStore,
        credentialStore: LlmCredentialStorePort,
        catalogLoader: UniffiLlmProviderCatalogLoader,
        nowIsoString: () -> String = { com.sona.android.application.llm.currentUtcIsoTimestamp() },
    ) : this(
        appConfigStore = appConfigStore,
        unifiedConfig = null,
        credentialStore = credentialStore,
        catalogLoader = catalogLoader,
        nowIsoString = nowIsoString,
    )

    constructor(
        appConfigStore: UniffiAppConfigStore,
        credentialStore: LlmCredentialStorePort,
    ) : this(
        appConfigStore = appConfigStore,
        unifiedConfig = null,
        credentialStore = credentialStore,
        catalogLoader = GeneratedUniffiLlmProviderCatalogLoader,
    )

    constructor(
        unifiedConfig: UniffiUnifiedConfigRepository,
        credentialStore: LlmCredentialStorePort,
    ) : this(
        appConfigStore = null,
        unifiedConfig = unifiedConfig,
        credentialStore = credentialStore,
        catalogLoader = GeneratedUniffiLlmProviderCatalogLoader,
    )

    internal constructor(
        unifiedConfig: UniffiUnifiedConfigRepository,
        credentialStore: LlmCredentialStorePort,
        catalogLoader: UniffiLlmProviderCatalogLoader,
        nowIsoString: () -> String = { com.sona.android.application.llm.currentUtcIsoTimestamp() },
    ) : this(
        appConfigStore = null,
        unifiedConfig = unifiedConfig,
        credentialStore = credentialStore,
        catalogLoader = catalogLoader,
        nowIsoString = nowIsoString,
    )

    private val cachedBuiltinProviders: List<LlmProvider> by lazy {
        catalogLoader.loadProviders()
    }

    override val providers: Flow<List<LlmProvider>> = flow {
        emit(cachedBuiltinProviders)
    }

    override val credentialChanges: Flow<Long>
        get() = credentialStore.credentialChanges

    override val serviceSettings: Flow<LlmServiceSettings> =
        if (unifiedConfig != null) {
            combine(unifiedConfig.portableFlow, unifiedConfig.deviceFlow) { portable, device ->
                parseServiceSettings(layeredToRootJson(portable, device))
            }
        } else {
            requireNotNull(appConfigStore).configFlow.map(::parseServiceSettings)
        }

    override val configuration: Flow<LlmConfig> = combine(
        serviceSettings,
        credentialStore.credentialChanges,
    ) { settings, _ ->
        deriveLegacySingleConfig(settings)
    }

    suspend fun refreshFromStore() {
        unifiedConfig?.reload() ?: requireNotNull(appConfigStore).reload()
    }

    override suspend fun currentServiceSettings(): LlmServiceSettings {
        val repo = unifiedConfig
        return if (repo != null) {
            parseServiceSettings(layeredToRootJson(repo.currentPortable(), repo.currentDevice()))
        } else {
            parseServiceSettings(requireNotNull(appConfigStore).current())
        }
    }

    override suspend fun resolveConfigForFeature(slot: LlmFeatureSlot): LlmConfig? {
        val settings = currentServiceSettings()
        return buildFeatureLlmConfig(settings, slot)
    }

    override suspend fun save(config: LlmConfig, apiKey: String) {
        val normalizedId = canonicalProviderId(config.providerId)
        require(normalizedId.isNotEmpty()) { "Provider ID must not be empty." }
        if (apiKey.isBlank()) {
            credentialStore.clearProviderApiKey(normalizedId)
        } else {
            credentialStore.saveProviderApiKey(normalizedId, apiKey.trim())
        }
        val sanitizedSetting = sanitizeProviderSetting(
            normalizedId,
            LlmProviderSetting(
                apiHost = config.baseUrl.trim(),
                apiPath = config.apiPath?.trim()?.takeIf { it.isNotEmpty() },
                apiVersion = config.apiVersion?.trim()?.takeIf { it.isNotEmpty() },
                appId = config.appId?.trim()?.takeIf { it.isNotEmpty() },
                apiRegion = config.apiRegion?.trim()?.takeIf { it.isNotEmpty() },
            ),
        )
        val trimmedModel = config.model.trim()
        mutateLlmSettings { current ->
            val canonical = canonicalProviderId(config.providerId, current.customProviders)
            val nextProviders = current.providers.toMutableMap().apply {
                put(canonical, sanitizedSetting)
            }
            val nextModels = current.models.toMutableMap()
            val nextOrder = current.modelOrder.toMutableList()
            var nextSelections = current.selections
            val targetEntryId = when {
                trimmedModel.isNotEmpty() -> {
                    val entryId = modelEntryId(canonical, trimmedModel)
                    val existingMeta = nextModels[entryId]?.metadata
                    nextModels[entryId] = LlmModelEntry(
                        id = entryId,
                        provider = canonical,
                        model = trimmedModel,
                        metadata = existingMeta,
                    )
                    if (entryId !in nextOrder) {
                        nextOrder += entryId
                    }
                    entryId
                }
                LlmProviderCatalog.isTranslationOnlyProvider(canonical) &&
                    current.modelsForProvider(canonical).isEmpty() -> {
                    val entryId = modelEntryId(canonical, canonical)
                    nextModels[entryId] = LlmModelEntry(
                        id = entryId,
                        provider = canonical,
                        model = canonical,
                        source = "builtin",
                    )
                    if (entryId !in nextOrder) {
                        nextOrder += entryId
                    }
                    entryId
                }
                else -> null
            }
            if (targetEntryId != null) {
                val descriptor = LlmProviderCatalog.findDescriptor(
                    canonical,
                    cachedBuiltinProviders,
                    current.customProviders,
                )
                LlmFeatureSlot.entries.forEach { slot ->
                    if (descriptor == null || descriptor.supportsFeature(slot)) {
                        val currentBinding = nextSelections.bindingFor(slot)
                        nextSelections = nextSelections.withBinding(slot, currentBinding.copy(modelId = targetEntryId))
                    }
                }
            }
            current.copy(
                activeProvider = canonical,
                providers = nextProviders,
                models = nextModels,
                modelOrder = nextOrder,
                selections = nextSelections,
            )
        }
    }

    override suspend fun saveProviderConfiguration(
        providerId: String,
        setting: LlmProviderSetting,
        apiKey: String?,
        clearApiKey: Boolean,
    ) {
        val normalizedId = canonicalProviderId(providerId)
        require(normalizedId.isNotEmpty()) { "Provider ID must not be empty." }

        if (clearApiKey) {
            credentialStore.clearProviderApiKey(normalizedId)
        } else if (!apiKey.isNullOrBlank()) {
            credentialStore.saveProviderApiKey(normalizedId, apiKey.trim())
        }

        val sanitizedSetting = sanitizeProviderSetting(normalizedId, setting)
        mutateLlmSettings { current ->
            val canonical = canonicalProviderId(providerId, current.customProviders)
            val updatedProviders = current.providers.toMutableMap().apply {
                put(canonical, sanitizedSetting)
            }
            val updatedModels = if (LlmProviderCatalog.isTranslationOnlyProvider(canonical) &&
                current.modelsForProvider(canonical).isEmpty()
            ) {
                val entryId = modelEntryId(canonical, canonical)
                current.models + (entryId to LlmModelEntry(
                    id = entryId,
                    provider = canonical,
                    model = canonical,
                    source = "builtin",
                ))
            } else {
                current.models
            }
            val updatedOrder = if (updatedModels.size > current.models.size) {
                val addedId = modelEntryId(canonical, canonical)
                (current.modelOrder + addedId).distinct()
            } else {
                current.modelOrder
            }
            current.copy(
                activeProvider = canonical,
                providers = updatedProviders,
                models = updatedModels,
                modelOrder = updatedOrder,
            )
        }
    }

    override suspend fun saveFeatureBinding(slot: LlmFeatureSlot, binding: LlmFeatureBinding) {
        mutateLlmSettings { current ->
            current.copy(selections = current.selections.withBinding(slot, binding))
        }
    }

    override suspend fun setActiveProvider(providerId: String) {
        val normalized = canonicalProviderId(providerId)
        if (normalized.isEmpty()) return
        mutateLlmSettings { current ->
            val canonical = canonicalProviderId(providerId, current.customProviders)
            current.copy(activeProvider = canonical)
        }
    }

    override suspend fun upsertProviderModels(providerId: String, entries: List<LlmModelEntry>) {
        val trimmed = providerId.trim()
        if (trimmed.isEmpty()) return
        mutateLlmSettings { current ->
            val canonical = canonicalProviderId(trimmed, current.customProviders)
            val nextModels = current.models.toMutableMap()
            val nextOrder = current.modelOrder.toMutableList()
            entries.forEach { rawEntry ->
                val modelName = rawEntry.model.trim()
                if (modelName.isNotEmpty()) {
                    val id = rawEntry.id.trim().ifEmpty { modelEntryId(canonical, modelName) }
                    val existingMeta = nextModels[id]?.metadata
                    nextModels[id] = rawEntry.copy(
                        id = id,
                        provider = canonical,
                        model = modelName,
                        metadata = rawEntry.metadata?.mergeWith(existingMeta) ?: existingMeta,
                    )
                    if (id !in nextOrder) {
                        nextOrder += id
                    }
                }
            }
            current.copy(models = nextModels, modelOrder = nextOrder)
        }
    }

    override suspend fun removeModel(entryId: String) {
        val target = entryId.trim()
        if (target.isEmpty()) return
        mutateLlmSettings { current ->
            val nextModels = current.models - target
            val nextOrder = current.modelOrder.filterNot { it == target }
            var nextSelections = current.selections
            LlmFeatureSlot.entries.forEach { slot ->
                val binding = nextSelections.bindingFor(slot)
                if (binding.modelId == target) {
                    nextSelections = nextSelections.withBinding(slot, binding.copy(modelId = null))
                }
            }
            current.copy(
                models = nextModels,
                modelOrder = nextOrder,
                selections = nextSelections,
            )
        }
    }

    override suspend fun addCustomProvider(
        name: String,
        strategy: LlmCustomProviderStrategy,
        setting: LlmProviderSetting,
        apiKey: String?,
    ): LlmCustomProvider {
        val trimmedName = name.trim().ifEmpty { "Custom Provider" }
        val baseSlug = trimmedName.lowercase()
            .replace(Regex("[^a-z0-9]+"), "-")
            .trim('-')
            .ifEmpty { "provider" }
        val defaultSetting = setting.copy(
            apiPath = setting.apiPath ?: defaultApiPathForStrategy(strategy),
        )
        var createdProvider: LlmCustomProvider? = null
        mutateLlmSettings { current ->
            var candidateId = "custom-$baseSlug"
            var suffix = 2
            while (current.customProviders.containsKey(candidateId) ||
                current.providers.containsKey(candidateId)
            ) {
                candidateId = "custom-$baseSlug-$suffix"
                suffix += 1
            }
            val custom = LlmCustomProvider(
                id = candidateId,
                name = trimmedName,
                strategy = strategy,
                createdAt = nowIsoString(),
            )
            createdProvider = custom
            current.copy(
                activeProvider = candidateId,
                customProviders = current.customProviders + (candidateId to custom),
                providers = current.providers + (candidateId to sanitizeProviderSetting(candidateId, defaultSetting)),
            )
        }
        val custom = checkNotNull(createdProvider)
        if (!apiKey.isNullOrBlank()) {
            credentialStore.saveProviderApiKey(custom.id, apiKey.trim())
        }
        return custom
    }

    override suspend fun updateCustomProvider(
        id: String,
        name: String,
        strategy: LlmCustomProviderStrategy,
    ) {
        val normalizedId = id.trim()
        val trimmedName = name.trim()
        if (normalizedId.isEmpty() || trimmedName.isEmpty()) return
        mutateLlmSettings { current ->
            val existing = current.customProviders[normalizedId] ?: return@mutateLlmSettings current
            val updated = existing.copy(name = trimmedName, strategy = strategy)
            val currentSetting = current.providers[normalizedId] ?: LlmProviderSetting()
            val updatedProviders = if (existing.strategy != strategy) {
                val oldDefaultPath = defaultApiPathForStrategy(existing.strategy)
                val newDefaultPath = defaultApiPathForStrategy(strategy)
                val currentPath = currentSetting.apiPath?.trim()?.takeIf { it.isNotEmpty() }
                val nextPath = if (currentPath == null || currentPath == oldDefaultPath) {
                    newDefaultPath
                } else {
                    currentPath
                }
                current.providers + (normalizedId to currentSetting.copy(apiPath = nextPath))
            } else {
                current.providers
            }
            current.copy(
                customProviders = current.customProviders + (normalizedId to updated),
                providers = updatedProviders,
            )
        }
    }

    override suspend fun removeCustomProvider(id: String) {
        val normalizedId = id.trim()
        if (normalizedId.isEmpty()) return
        credentialStore.clearProviderApiKey(normalizedId)
        mutateLlmSettings { current ->
            val removedModelIds = current.models.values
                .filter { it.provider == normalizedId }
                .map { it.id }
                .toSet()
            var nextSelections = current.selections
            LlmFeatureSlot.entries.forEach { slot ->
                val binding = nextSelections.bindingFor(slot)
                if (binding.modelId in removedModelIds) {
                    nextSelections = nextSelections.withBinding(slot, binding.copy(modelId = null))
                }
            }
            current.copy(
                activeProvider = if (current.activeProvider == normalizedId) {
                    DEFAULT_LLM_PROVIDER_ID
                } else {
                    current.activeProvider
                },
                customProviders = current.customProviders - normalizedId,
                providers = current.providers - normalizedId,
                models = current.models.filterKeys { it !in removedModelIds },
                modelOrder = current.modelOrder.filterNot { it in removedModelIds },
                selections = nextSelections,
            )
        }
    }

    override suspend fun saveRequestTimeoutSeconds(timeoutSeconds: Int) {
        val clamped = timeoutSeconds.coerceIn(10, 600)
        val repo = unifiedConfig
        if (repo != null) {
            repo.patchDevice(
                buildJsonObject {
                    put(
                        "transcription",
                        buildJsonObject { put("llmRequestTimeoutSeconds", clamped.toDouble()) },
                    )
                },
            )
            return
        }
        requireNotNull(appConfigStore).update { root ->
            buildJsonObject {
                root.forEach { (key, value) ->
                    if (key != "llmRequestTimeoutSeconds") put(key, value)
                }
                put("llmRequestTimeoutSeconds", clamped)
            }
        }
    }

    override suspend fun loadApiKey(): String? {
        val config = deriveLegacySingleConfig(currentServiceSettings())
        return loadApiKey(config.providerId)
    }

    override suspend fun loadApiKey(providerId: String): String? =
        credentialStore.loadApiKey(canonicalProviderId(providerId))

    override suspend fun listConfiguredProviderIds(): Set<String> =
        credentialStore.listConfiguredProviderIds()

    override suspend fun saveProviderApiKey(providerId: String, apiKey: String) {
        credentialStore.saveProviderApiKey(canonicalProviderId(providerId), apiKey)
    }

    override suspend fun clearProviderApiKey(providerId: String) {
        credentialStore.clearProviderApiKey(canonicalProviderId(providerId))
    }

    override suspend fun clear() {
        credentialStore.clearAll()
        val repo = unifiedConfig
        if (repo != null) {
            repo.patchPortable(
                buildJsonObject {
                    put("llmCatalog", kotlinx.serialization.json.JsonNull)
                },
            )
            repo.patchDevice(
                buildJsonObject {
                    put(
                        "transcription",
                        buildJsonObject {
                            put("llmRequestTimeoutSeconds", kotlinx.serialization.json.JsonNull)
                        },
                    )
                    put(
                        "engineSelections",
                        buildJsonObject {
                            put("llmActiveProvider", kotlinx.serialization.json.JsonNull)
                            put("llmSelections", buildJsonObject {})
                        },
                    )
                },
            )
            return
        }
        requireNotNull(appConfigStore).update { root ->
            buildJsonObject {
                root.forEach { (key, value) ->
                    if (key != "llmSettings" && key != "llmRequestTimeoutSeconds") {
                        put(key, value)
                    }
                }
            }
        }
    }

    private suspend fun mutateLlmSettings(
        transform: (LlmServiceSettings) -> LlmServiceSettings,
    ) {
        val repo = unifiedConfig
        if (repo != null) {
            repo.updateLayered { portable, device ->
                val root = layeredToRootJson(portable, device)
                val currentSettings = parseServiceSettings(root)
                val updated = transform(currentSettings)
                val catalogChanged = updated.customProviders != currentSettings.customProviders ||
                    updated.providers != currentSettings.providers ||
                    updated.models != currentSettings.models ||
                    updated.modelOrder != currentSettings.modelOrder
                val activeChanged = updated.activeProvider != currentSettings.activeProvider
                val selectionsChanged = updated.selections != currentSettings.selections

                val portablePatch = if (catalogChanged) {
                    val serializedLlmObj = serializeLlmSettings(portable.llmCatalog, updated)
                    val catalogObj = buildJsonObject {
                        serializedLlmObj.forEach { (key, value) ->
                            if (key != "activeProvider" && key != "selections") {
                                put(key, value)
                            }
                        }
                    }
                    buildJsonObject { put("llmCatalog", catalogObj) }
                } else {
                    null
                }

                val devicePatch = if (activeChanged || selectionsChanged) {
                    val enginePatch = buildJsonObject {
                        if (activeChanged) {
                            put("llmActiveProvider", updated.activeProvider)
                        }
                        if (selectionsChanged) {
                            val existingSel = device.engineSelections.llmSelections
                            val serializedSel = serializeSelections(existingSel, updated.selections)
                            put("llmSelections", serializedSel)
                        }
                    }
                    buildJsonObject { put("engineSelections", enginePatch) }
                } else {
                    null
                }

                portablePatch to devicePatch
            }
            return
        }
        requireNotNull(appConfigStore).update { root ->
            val currentSettings = parseServiceSettings(root)
            val updated = transform(currentSettings)
            val existingLlmObj = (root["llmSettings"] as? JsonObject) ?: buildJsonObject {}
            val serializedLlmObj = serializeLlmSettings(existingLlmObj, updated)
            buildJsonObject {
                root.forEach { (key, value) ->
                    if (key != "llmSettings") put(key, value)
                }
                put("llmSettings", serializedLlmObj)
            }
        }
    }

    private fun layeredToRootJson(
        portable: PortableConfigDto,
        device: DeviceConfigDto,
    ): JsonObject = buildJsonObject {
        put(
            "llmSettings",
            buildJsonObject {
                portable.llmCatalog.forEach { (key, value) -> put(key, value) }
                device.engineSelections.llmActiveProvider?.takeIf { it.isNotBlank() }?.let {
                    put("activeProvider", it)
                }
                put("selections", device.engineSelections.llmSelections)
            },
        )
        device.transcription.llmRequestTimeoutSeconds?.let {
            put("llmRequestTimeoutSeconds", it)
        }
        put("summaryEnabled", portable.textProcessing.summaryEnabled)
    }

    private fun serializeSelections(
        existingSel: JsonObject,
        selections: LlmFeatureSelections,
    ): JsonObject = buildJsonObject {
        existingSel.forEach { (key, value) ->
            if (key !in KNOWN_SELECTION_KEYS) put(key, value)
        }
        writeFeatureBinding("polish", selections.polish)
        writeFeatureBinding("translation", selections.translation)
        writeFeatureBinding("summary", selections.summary)
    }

    private fun buildFeatureLlmConfig(
        settings: LlmServiceSettings,
        slot: LlmFeatureSlot,
    ): LlmConfig? {
        val binding = settings.selections.bindingFor(slot)
        val modelId = binding.modelId?.trim().takeIf { !it.isNullOrEmpty() } ?: return null
        val entry = settings.models[modelId] ?: return null
        val descriptor = LlmProviderCatalog.findDescriptor(
            entry.provider,
            cachedBuiltinProviders,
            settings.customProviders,
        )
        if (descriptor != null && !descriptor.supportsFeature(slot)) {
            return null
        }
        val providerSetting = settings.providers[entry.provider]
            ?: descriptor?.let(LlmProviderCatalog::createDefaultProviderSetting)
            ?: LlmProviderSetting()

        val effectiveBaseUrl = when {
            entry.provider == "google_translate_free" ->
                "https://translate.googleapis.com/translate_a/single"
            descriptor != null && !descriptor.editableApiHost -> descriptor.defaultApiHost
            else -> providerSetting.apiHost.ifBlank { descriptor?.defaultApiHost.orEmpty() }
        }
        val supportsReasoning = LlmModelCapabilities.supportsReasoning(entry)
        val reasoningMode = entry.metadata?.reasoningMode
        val effectiveReasoningEnabled = if (supportsReasoning) binding.reasoningEnabled else null
        val effectiveReasoningLevel = if (effectiveReasoningEnabled == true) {
            when (reasoningMode?.type) {
                "none" -> null
                "budget" -> (binding.reasoningBudget?.takeIf { it > 0 } ?: reasoningMode.defaultBudget)
                    ?.toString()
                    ?: binding.reasoningLevel?.takeIf { it.isNotBlank() }
                    ?: LlmModelCapabilities.defaultReasoningLevel(entry)
                else -> binding.reasoningLevel?.takeIf { it.isNotBlank() }
                    ?: LlmModelCapabilities.defaultReasoningLevel(entry)
            }
        } else {
            null
        }
        val effectiveTemperature = if (!LlmModelCapabilities.supportsTemperature(entry)) {
            null
        } else {
            binding.temperature ?: DEFAULT_LLM_TEMPERATURE
        }

        return LlmConfig(
            providerId = entry.provider,
            strategy = descriptor?.strategy ?: "open_ai_compatible",
            baseUrl = effectiveBaseUrl,
            model = entry.model,
            apiPath = providerSetting.apiPath ?: descriptor?.defaultApiPath,
            apiVersion = providerSetting.apiVersion ?: descriptor?.defaultApiVersion,
            configured = true,
            appId = providerSetting.appId,
            apiRegion = providerSetting.apiRegion,
            temperature = effectiveTemperature,
            reasoningEnabled = effectiveReasoningEnabled,
            reasoningLevel = effectiveReasoningLevel,
            timeoutSeconds = settings.requestTimeoutSeconds.toLong(),
        )
    }

    private suspend fun deriveLegacySingleConfig(settings: LlmServiceSettings): LlmConfig {
        for (slot in listOf(LlmFeatureSlot.SUMMARY, LlmFeatureSlot.POLISH, LlmFeatureSlot.TRANSLATION)) {
            val resolved = buildFeatureLlmConfig(settings, slot)
            if (resolved != null) {
                val apiKey = credentialStore.loadApiKey(resolved.providerId)
                if (resolved.validate(apiKey)) {
                    return resolved.copy(configured = true)
                }
            }
        }
        val activeId = settings.activeProvider
        val descriptor = LlmProviderCatalog.findDescriptor(
            activeId,
            cachedBuiltinProviders,
            settings.customProviders,
        )
        val providerSetting = settings.providers[activeId]
            ?: descriptor?.let(LlmProviderCatalog::createDefaultProviderSetting)
            ?: LlmProviderSetting()
        val firstModel = LlmProviderCatalog.defaultModelForProvider(activeId, settings)
        val effectiveBaseUrl = when {
            activeId == "google_translate_free" ->
                "https://translate.googleapis.com/translate_a/single"
            descriptor != null && !descriptor.editableApiHost -> descriptor.defaultApiHost
            else -> providerSetting.apiHost.ifBlank { descriptor?.defaultApiHost.orEmpty() }
        }
        return LlmConfig(
            providerId = activeId,
            strategy = descriptor?.strategy ?: "open_ai_compatible",
            baseUrl = effectiveBaseUrl,
            model = firstModel,
            apiPath = providerSetting.apiPath ?: descriptor?.defaultApiPath,
            apiVersion = providerSetting.apiVersion ?: descriptor?.defaultApiVersion,
            configured = false,
            appId = providerSetting.appId,
            apiRegion = providerSetting.apiRegion,
            timeoutSeconds = settings.requestTimeoutSeconds.toLong(),
        )
    }

    private fun sanitizeProviderSetting(
        providerId: String,
        setting: LlmProviderSetting,
    ): LlmProviderSetting {
        if (providerId == "google_translate_free") {
            return LlmProviderSetting(apiHost = "https://translate.googleapis.com/translate_a/single")
        }
        return LlmProviderSetting(
            apiHost = setting.apiHost.trim(),
            apiPath = setting.apiPath?.trim()?.takeIf { it.isNotEmpty() },
            apiVersion = setting.apiVersion?.trim()?.takeIf { it.isNotEmpty() },
            appId = setting.appId?.trim()?.takeIf { it.isNotEmpty() },
            apiRegion = setting.apiRegion?.trim()?.takeIf { it.isNotEmpty() },
        )
    }

    private fun parseServiceSettings(root: JsonObject): LlmServiceSettings {
        val llmObj = root["llmSettings"] as? JsonObject ?: buildJsonObject {}
        val timeout = root["llmRequestTimeoutSeconds"]?.jsonPrimitive?.doubleOrNull?.toInt()
            ?.coerceIn(10, 600) ?: DEFAULT_LLM_TIMEOUT_SECONDS
        val summaryEnabled = root["summaryEnabled"]?.jsonPrimitive?.booleanOrNull ?: true

        val activeProvider = llmObj["activeProvider"]?.jsonPrimitive?.contentOrNull
            ?.trim()?.takeIf { it.isNotEmpty() } ?: DEFAULT_LLM_PROVIDER_ID

        val customProviders = mutableMapOf<String, LlmCustomProvider>()
        fun parseCustomProviderObj(obj: JsonObject, fallbackId: String? = null) {
            val id = obj["id"]?.jsonPrimitive?.contentOrNull?.trim()?.ifEmpty { null }
                ?: fallbackId?.trim()?.ifEmpty { null }
                ?: return
            val name = obj["name"]?.jsonPrimitive?.contentOrNull?.trim()?.ifEmpty { null } ?: id
            val strategy = LlmCustomProviderStrategy.fromWire(obj["strategy"]?.jsonPrimitive?.contentOrNull)
            val createdAt = obj["createdAt"]?.jsonPrimitive?.contentOrNull.orEmpty()
            customProviders[id] = LlmCustomProvider(
                id = id,
                name = name,
                strategy = strategy,
                createdAt = createdAt,
            )
        }
        when (val customElem = llmObj["customProviders"]) {
            is JsonObject -> customElem.forEach { (key, value) ->
                (value as? JsonObject)?.let { parseCustomProviderObj(it, fallbackId = key) }
            }
            is JsonArray -> customElem.forEach { value ->
                (value as? JsonObject)?.let { parseCustomProviderObj(it) }
            }
            else -> Unit
        }

        val providers = mutableMapOf<String, LlmProviderSetting>()
        (llmObj["providers"] as? JsonObject)?.forEach { (providerId, value) ->
            val obj = value as? JsonObject ?: return@forEach
            providers[providerId] = LlmProviderSetting(
                apiHost = obj["apiHost"]?.jsonPrimitive?.contentOrNull.orEmpty(),
                apiPath = obj["apiPath"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() },
                apiVersion = obj["apiVersion"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() },
                appId = obj["appId"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() },
                apiRegion = obj["apiRegion"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() },
            )
        }

        val models = mutableMapOf<String, LlmModelEntry>()
        (llmObj["models"] as? JsonObject)?.forEach { (key, value) ->
            val obj = value as? JsonObject ?: return@forEach
            val id = obj["id"]?.jsonPrimitive?.contentOrNull?.trim()?.ifEmpty { null } ?: key
            val provider = obj["provider"]?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
            val model = obj["model"]?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
            if (provider.isNotEmpty() && model.isNotEmpty()) {
                models[id] = LlmModelEntry(
                    id = id,
                    provider = provider,
                    model = model,
                    source = obj["source"]?.jsonPrimitive?.contentOrNull ?: "manual",
                    metadata = parseMetadata(obj["metadata"] as? JsonObject),
                )
            }
        }

        val modelOrder = (llmObj["modelOrder"] as? JsonArray)
            ?.mapNotNull { it.jsonPrimitive.contentOrNull?.trim()?.takeIf(String::isNotEmpty) }
            .orEmpty()

        val selObj = llmObj["selections"] as? JsonObject ?: buildJsonObject {}
        val selections = LlmFeatureSelections(
            polish = parseFeatureBinding(selObj, "polish"),
            translation = parseFeatureBinding(selObj, "translation"),
            summary = parseFeatureBinding(selObj, "summary"),
        )

        return LlmServiceSettings(
            activeProvider = activeProvider,
            providers = providers,
            customProviders = customProviders,
            models = models,
            modelOrder = modelOrder,
            selections = selections,
            requestTimeoutSeconds = timeout,
            summaryEnabled = summaryEnabled,
        )
    }

    private fun parseFeatureBinding(selObj: JsonObject, prefix: String): LlmFeatureBinding =
        LlmFeatureBinding(
            modelId = selObj["${prefix}ModelId"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() },
            temperature = selObj["${prefix}Temperature"]?.jsonPrimitive?.floatOrNull,
            reasoningEnabled = selObj["${prefix}ReasoningEnabled"]?.jsonPrimitive?.booleanOrNull,
            reasoningLevel = selObj["${prefix}ReasoningLevel"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() },
            reasoningBudget = selObj["${prefix}ReasoningBudget"]?.jsonPrimitive?.intOrNull,
        )

    private fun parseMetadata(obj: JsonObject?): LlmModelMetadata? {
        if (obj == null) return null
        val reasoningModeObj = obj["reasoningMode"] as? JsonObject
        val reasoningMode = reasoningModeObj?.get("type")?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
            ?.let { type ->
                LlmReasoningMode(
                    type = type,
                    defaultLevel = (reasoningModeObj["default_level"] ?: reasoningModeObj["defaultLevel"])
                        ?.jsonPrimitive?.contentOrNull,
                    defaultBudget = (reasoningModeObj["default_budget"] ?: reasoningModeObj["defaultBudget"])
                        ?.jsonPrimitive?.intOrNull,
                    minBudget = (reasoningModeObj["min_budget"] ?: reasoningModeObj["minBudget"])
                        ?.jsonPrimitive?.intOrNull,
                    maxBudget = (reasoningModeObj["max_budget"] ?: reasoningModeObj["maxBudget"])
                        ?.jsonPrimitive?.intOrNull,
                    supportedLevels = parseThinkingLevelList(
                        reasoningModeObj["supported_levels"] ?: reasoningModeObj["supportedLevels"],
                    ),
                )
            }
        return LlmModelMetadata(
            displayName = obj["displayName"]?.jsonPrimitive?.contentOrNull,
            inputPrice = obj["inputPrice"]?.jsonPrimitive?.doubleOrNull,
            outputPrice = obj["outputPrice"]?.jsonPrimitive?.doubleOrNull,
            cacheReadPrice = obj["cacheReadPrice"]?.jsonPrimitive?.doubleOrNull,
            cacheWritePrice = obj["cacheWritePrice"]?.jsonPrimitive?.doubleOrNull,
            contextWindow = obj["contextWindow"]?.jsonPrimitive?.longOrNull,
            maxOutputTokens = obj["maxOutputTokens"]?.jsonPrimitive?.longOrNull,
            knowledgeCutoff = obj["knowledgeCutoff"]?.jsonPrimitive?.contentOrNull,
            releaseDate = obj["releaseDate"]?.jsonPrimitive?.contentOrNull,
            lastUpdated = obj["lastUpdated"]?.jsonPrimitive?.contentOrNull,
            supportsMultimodal = obj["supportsMultimodal"]?.jsonPrimitive?.booleanOrNull,
            supportsTools = obj["supportsTools"]?.jsonPrimitive?.booleanOrNull,
            supportsReasoning = obj["supportsReasoning"]?.jsonPrimitive?.booleanOrNull,
            supportsStructuredOutput = obj["supportsStructuredOutput"]?.jsonPrimitive?.booleanOrNull,
            supportsPromptCaching = obj["supportsPromptCaching"]?.jsonPrimitive?.booleanOrNull,
            supportsTemperature = obj["supportsTemperature"]?.jsonPrimitive?.booleanOrNull,
            reasoningMode = reasoningMode,
            tokenLimitKey = obj["tokenLimitKey"]?.jsonPrimitive?.contentOrNull,
            supportedThinkingLevels = parseThinkingLevelList(obj["supportedThinkingLevels"]),
            inputModalities = (obj["inputModalities"] as? JsonArray)
                ?.mapNotNull { it.jsonPrimitive.contentOrNull?.takeIf(String::isNotBlank) },
            outputModalities = (obj["outputModalities"] as? JsonArray)
                ?.mapNotNull { it.jsonPrimitive.contentOrNull?.takeIf(String::isNotBlank) },
        )
    }

    private fun parseThinkingLevelList(element: kotlinx.serialization.json.JsonElement?): List<String>? {
        val array = element as? JsonArray ?: return null
        return array.mapNotNull { item ->
            when (item) {
                is JsonPrimitive -> item.contentOrNull?.trim()?.takeIf(String::isNotEmpty)
                is JsonObject -> item["mode"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf(String::isNotEmpty)
                else -> null
            }
        }
    }

    private fun serializeLlmSettings(
        existingObj: JsonObject,
        settings: LlmServiceSettings,
    ): JsonObject = buildJsonObject {
        existingObj.forEach { (key, value) ->
            if (key !in KNOWN_LLM_SETTINGS_KEYS) put(key, value)
        }
        put("activeProvider", settings.activeProvider)
        val existingCustomProviders = existingObj["customProviders"] as? JsonObject
        put(
            "customProviders",
            buildJsonObject {
                settings.customProviders.forEach { (id, custom) ->
                    val existingEntry = existingCustomProviders?.get(id) as? JsonObject
                    put(
                        id,
                        buildJsonObject {
                            existingEntry?.forEach { (key, value) ->
                                if (key !in KNOWN_CUSTOM_PROVIDER_KEYS) put(key, value)
                            }
                            put("id", custom.id)
                            put("name", custom.name)
                            put("strategy", custom.strategy.wireValue)
                            if (custom.createdAt.isNotBlank()) put("createdAt", custom.createdAt)
                        },
                    )
                }
            },
        )
        val existingProviders = existingObj["providers"] as? JsonObject
        put(
            "providers",
            buildJsonObject {
                settings.providers.forEach { (providerId, setting) ->
                    val existingEntry = existingProviders?.get(providerId) as? JsonObject
                    put(
                        providerId,
                        buildJsonObject {
                            existingEntry?.forEach { (key, value) ->
                                if (key !in KNOWN_PROVIDER_SETTING_KEYS) put(key, value)
                            }
                            put("apiHost", setting.apiHost)
                            setting.apiPath?.let { put("apiPath", it) }
                            setting.apiVersion?.let { put("apiVersion", it) }
                            setting.appId?.let { put("appId", it) }
                            setting.apiRegion?.let { put("apiRegion", it) }
                        },
                    )
                }
            },
        )
        val existingModels = existingObj["models"] as? JsonObject
        put(
            "models",
            buildJsonObject {
                settings.models.forEach { (entryId, entry) ->
                    val existingEntry = existingModels?.get(entryId) as? JsonObject
                    val existingMeta = existingEntry?.get("metadata") as? JsonObject
                    put(
                        entryId,
                        buildJsonObject {
                            existingEntry?.forEach { (key, value) ->
                                if (key !in KNOWN_MODEL_ENTRY_KEYS) put(key, value)
                            }
                            put("id", entry.id)
                            put("provider", entry.provider)
                            put("model", entry.model)
                            put("source", entry.source)
                            entry.metadata?.let { meta ->
                                put("metadata", serializeMetadata(existingMeta, meta))
                            }
                        },
                    )
                }
            },
        )
        put(
            "modelOrder",
            buildJsonArray {
                settings.modelOrder.forEach { add(JsonPrimitive(it)) }
            },
        )
        put(
            "selections",
            buildJsonObject {
                val existingSel = (existingObj["selections"] as? JsonObject) ?: buildJsonObject {}
                existingSel.forEach { (key, value) ->
                    if (key !in KNOWN_SELECTION_KEYS) put(key, value)
                }
                writeFeatureBinding("polish", settings.selections.polish)
                writeFeatureBinding("translation", settings.selections.translation)
                writeFeatureBinding("summary", settings.selections.summary)
            },
        )
    }

    private fun kotlinx.serialization.json.JsonObjectBuilder.writeFeatureBinding(
        prefix: String,
        binding: LlmFeatureBinding,
    ) {
        binding.modelId?.let { put("${prefix}ModelId", it) }
        binding.temperature?.let { put("${prefix}Temperature", it) }
        binding.reasoningEnabled?.let { put("${prefix}ReasoningEnabled", it) }
        binding.reasoningLevel?.let { put("${prefix}ReasoningLevel", it) }
        binding.reasoningBudget?.let { put("${prefix}ReasoningBudget", it) }
    }

    private fun serializeMetadata(
        existingObj: JsonObject?,
        meta: LlmModelMetadata,
    ): JsonObject = buildJsonObject {
        existingObj?.forEach { (key, value) ->
            if (key !in KNOWN_METADATA_KEYS) put(key, value)
        }
        meta.displayName?.let { put("displayName", it) }
        meta.inputPrice?.let { put("inputPrice", it) }
        meta.outputPrice?.let { put("outputPrice", it) }
        meta.cacheReadPrice?.let { put("cacheReadPrice", it) }
        meta.cacheWritePrice?.let { put("cacheWritePrice", it) }
        meta.contextWindow?.let { put("contextWindow", it) }
        meta.maxOutputTokens?.let { put("maxOutputTokens", it) }
        meta.knowledgeCutoff?.let { put("knowledgeCutoff", it) }
        meta.releaseDate?.let { put("releaseDate", it) }
        meta.lastUpdated?.let { put("lastUpdated", it) }
        meta.supportsMultimodal?.let { put("supportsMultimodal", it) }
        meta.supportsTools?.let { put("supportsTools", it) }
        meta.supportsReasoning?.let { put("supportsReasoning", it) }
        meta.supportsStructuredOutput?.let { put("supportsStructuredOutput", it) }
        meta.supportsPromptCaching?.let { put("supportsPromptCaching", it) }
        meta.supportsTemperature?.let { put("supportsTemperature", it) }
        meta.reasoningMode?.let { rm ->
            val existingRm = existingObj?.get("reasoningMode") as? JsonObject
            put(
                "reasoningMode",
                buildJsonObject {
                    existingRm?.forEach { (key, value) ->
                        if (key !in KNOWN_REASONING_MODE_KEYS) put(key, value)
                    }
                    put("type", rm.type)
                    rm.defaultLevel?.let { put("default_level", it) }
                    rm.defaultBudget?.let { put("default_budget", it) }
                    rm.minBudget?.let { put("min_budget", it) }
                    rm.maxBudget?.let { put("max_budget", it) }
                    rm.supportedLevels?.let { levels ->
                        put("supported_levels", serializeThinkingLevelList(levels))
                    }
                },
            )
        }
        meta.tokenLimitKey?.let { put("tokenLimitKey", it) }
        meta.supportedThinkingLevels?.let { levels ->
            put("supportedThinkingLevels", serializeThinkingLevelList(levels))
        }
        meta.inputModalities?.let { list ->
            put("inputModalities", buildJsonArray { list.forEach { add(JsonPrimitive(it)) } })
        }
        meta.outputModalities?.let { list ->
            put("outputModalities", buildJsonArray { list.forEach { add(JsonPrimitive(it)) } })
        }
    }

    private fun serializeThinkingLevelList(levels: List<String>): JsonArray = buildJsonArray {
        levels.forEach { level ->
            add(buildJsonObject { put("mode", level) })
        }
    }

    private fun canonicalProviderId(
        rawProviderId: String,
        customProviders: Map<String, LlmCustomProvider> = emptyMap(),
    ): String {
        val trimmed = rawProviderId.trim()
        if (trimmed.isEmpty()) return ""
        return LlmProviderCatalog.findDescriptor(
            providerId = trimmed,
            builtinProviders = cachedBuiltinProviders,
            customProviders = customProviders,
        )?.id ?: trimmed
    }

    private fun defaultApiPathForStrategy(strategy: LlmCustomProviderStrategy): String? = when (strategy) {
        LlmCustomProviderStrategy.OPENAI_RESPONSES -> "/v1/responses"
        LlmCustomProviderStrategy.OPENAI_COMPATIBLE -> "/v1/chat/completions"
        else -> null
    }

    companion object {
        fun modelEntryId(providerId: String, model: String): String =
            "${providerId.trim()}::${model.trim()}"

        private val KNOWN_LLM_SETTINGS_KEYS = setOf(
            "activeProvider",
            "customProviders",
            "providers",
            "models",
            "modelOrder",
            "selections",
        )

        private val KNOWN_CUSTOM_PROVIDER_KEYS = setOf("id", "name", "strategy", "createdAt")

        private val KNOWN_PROVIDER_SETTING_KEYS = setOf(
            "apiHost",
            "apiKey",
            "apiPath",
            "apiVersion",
            "appId",
            "apiRegion",
        )

        private val KNOWN_MODEL_ENTRY_KEYS = setOf("id", "provider", "model", "source", "metadata")

        private val KNOWN_METADATA_KEYS = setOf(
            "displayName",
            "inputPrice",
            "outputPrice",
            "cacheReadPrice",
            "cacheWritePrice",
            "contextWindow",
            "maxOutputTokens",
            "knowledgeCutoff",
            "releaseDate",
            "lastUpdated",
            "supportsMultimodal",
            "supportsTools",
            "supportsReasoning",
            "supportsStructuredOutput",
            "supportsPromptCaching",
            "supportsTemperature",
            "reasoningMode",
            "tokenLimitKey",
            "supportedThinkingLevels",
            "inputModalities",
            "outputModalities",
        )

        private val KNOWN_REASONING_MODE_KEYS = setOf(
            "type",
            "default_level",
            "defaultLevel",
            "default_budget",
            "defaultBudget",
            "min_budget",
            "minBudget",
            "max_budget",
            "maxBudget",
            "supported_levels",
            "supportedLevels",
        )

        private val KNOWN_SELECTION_KEYS = setOf(
            "polishModelId",
            "translationModelId",
            "summaryModelId",
            "polishTemperature",
            "translationTemperature",
            "summaryTemperature",
            "polishReasoningEnabled",
            "translationReasoningEnabled",
            "summaryReasoningEnabled",
            "polishReasoningLevel",
            "translationReasoningLevel",
            "summaryReasoningLevel",
            "polishReasoningBudget",
            "translationReasoningBudget",
            "summaryReasoningBudget",
        )
    }
}
