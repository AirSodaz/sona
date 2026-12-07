package com.sona.android.adapters.uniffi.llm

import com.sona.android.adapters.uniffi.config.UniffiAppConfigStore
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
import com.sona.android.application.llm.LlmModelEntry
import com.sona.android.application.llm.LlmModelMetadata
import com.sona.android.application.llm.LlmProvider
import com.sona.android.application.llm.LlmProviderCatalog
import com.sona.android.application.llm.LlmProviderSetting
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
    private val appConfigStore: UniffiAppConfigStore,
    private val credentialStore: LlmCredentialStorePort,
    private val catalogLoader: UniffiLlmProviderCatalogLoader,
    private val nowIsoString: () -> String = { com.sona.android.application.llm.currentUtcIsoTimestamp() },
) : LlmConfigurationPort {

    constructor(
        appConfigStore: UniffiAppConfigStore,
        credentialStore: LlmCredentialStorePort,
    ) : this(
        appConfigStore = appConfigStore,
        credentialStore = credentialStore,
        catalogLoader = GeneratedUniffiLlmProviderCatalogLoader,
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
        appConfigStore.configFlow.map(::parseServiceSettings)

    override val configuration: Flow<LlmConfig> = combine(
        serviceSettings,
        credentialStore.credentialChanges,
    ) { settings, _ ->
        deriveLegacySingleConfig(settings)
    }

    suspend fun refreshFromStore() {
        appConfigStore.reload()
    }

    override suspend fun currentServiceSettings(): LlmServiceSettings =
        parseServiceSettings(appConfigStore.current())

    override suspend fun resolveConfigForFeature(slot: LlmFeatureSlot): LlmConfig? {
        val settings = currentServiceSettings()
        return buildFeatureLlmConfig(settings, slot)
    }

    override suspend fun save(config: LlmConfig, apiKey: String) {
        val normalizedId = config.providerId.trim()
        require(normalizedId.isNotEmpty()) { "Provider ID must not be empty." }
        val setting = LlmProviderSetting(
            apiHost = config.baseUrl.trim(),
            apiPath = config.apiPath?.trim()?.takeIf { it.isNotEmpty() },
            apiVersion = config.apiVersion?.trim()?.takeIf { it.isNotEmpty() },
            appId = config.appId?.trim()?.takeIf { it.isNotEmpty() },
            apiRegion = config.apiRegion?.trim()?.takeIf { it.isNotEmpty() },
        )
        saveProviderConfiguration(
            providerId = normalizedId,
            setting = setting,
            apiKey = apiKey,
            clearApiKey = apiKey.isBlank(),
        )
        val trimmedModel = config.model.trim()
        if (trimmedModel.isNotEmpty()) {
            val entryId = modelEntryId(normalizedId, trimmedModel)
            upsertProviderModels(
                providerId = normalizedId,
                entries = listOf(LlmModelEntry(id = entryId, provider = normalizedId, model = trimmedModel)),
            )
            val existing = currentServiceSettings()
            LlmFeatureSlot.entries.forEach { slot ->
                val descriptor = LlmProviderCatalog.findDescriptor(
                    normalizedId,
                    cachedBuiltinProviders,
                    existing.customProviders,
                )
                if (descriptor == null || descriptor.supportsFeature(slot)) {
                    val currentBinding = existing.selections.bindingFor(slot)
                    saveFeatureBinding(slot, currentBinding.copy(modelId = entryId))
                }
            }
        }
        setActiveProvider(normalizedId)
    }

    override suspend fun saveProviderConfiguration(
        providerId: String,
        setting: LlmProviderSetting,
        apiKey: String?,
        clearApiKey: Boolean,
    ) {
        val normalizedId = providerId.trim()
        require(normalizedId.isNotEmpty()) { "Provider ID must not be empty." }

        if (clearApiKey) {
            credentialStore.clearProviderApiKey(normalizedId)
        } else if (!apiKey.isNullOrBlank()) {
            credentialStore.saveProviderApiKey(normalizedId, apiKey.trim())
        }

        val sanitizedSetting = sanitizeProviderSetting(normalizedId, setting)
        mutateLlmSettings { current ->
            val updatedProviders = current.providers.toMutableMap().apply {
                put(normalizedId, sanitizedSetting)
            }
            val updatedModels = if (LlmProviderCatalog.isTranslationOnlyProvider(normalizedId) &&
                current.modelsForProvider(normalizedId).isEmpty()
            ) {
                val entryId = modelEntryId(normalizedId, normalizedId)
                current.models + (entryId to LlmModelEntry(
                    id = entryId,
                    provider = normalizedId,
                    model = normalizedId,
                    source = "builtin",
                ))
            } else {
                current.models
            }
            val updatedOrder = if (updatedModels.size > current.models.size) {
                val addedId = modelEntryId(normalizedId, normalizedId)
                (current.modelOrder + addedId).distinct()
            } else {
                current.modelOrder
            }
            current.copy(
                activeProvider = normalizedId,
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
        val normalized = providerId.trim()
        if (normalized.isEmpty()) return
        mutateLlmSettings { current ->
            current.copy(activeProvider = normalized)
        }
    }

    override suspend fun upsertProviderModels(providerId: String, entries: List<LlmModelEntry>) {
        val normalizedId = providerId.trim()
        if (normalizedId.isEmpty()) return
        mutateLlmSettings { current ->
            val nextModels = current.models.toMutableMap()
            val nextOrder = current.modelOrder.toMutableList()
            entries.forEach { rawEntry ->
                val modelName = rawEntry.model.trim()
                if (modelName.isNotEmpty()) {
                    val id = rawEntry.id.trim().ifEmpty { modelEntryId(normalizedId, modelName) }
                    val existingMeta = nextModels[id]?.metadata
                    nextModels[id] = rawEntry.copy(
                        id = id,
                        provider = normalizedId,
                        model = modelName,
                        metadata = rawEntry.metadata ?: existingMeta,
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
        val existing = currentServiceSettings()
        var candidateId = "custom-$baseSlug"
        var suffix = 2
        while (existing.customProviders.containsKey(candidateId) ||
            existing.providers.containsKey(candidateId)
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
        if (!apiKey.isNullOrBlank()) {
            credentialStore.saveProviderApiKey(candidateId, apiKey.trim())
        }
        val defaultSetting = setting.copy(
            apiPath = setting.apiPath ?: when (strategy) {
                LlmCustomProviderStrategy.OPENAI_RESPONSES -> "/v1/responses"
                LlmCustomProviderStrategy.OPENAI_COMPATIBLE -> "/v1/chat/completions"
                else -> null
            },
        )
        mutateLlmSettings { current ->
            current.copy(
                activeProvider = candidateId,
                customProviders = current.customProviders + (candidateId to custom),
                providers = current.providers + (candidateId to defaultSetting),
            )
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
            current.copy(customProviders = current.customProviders + (normalizedId to updated))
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
        appConfigStore.update { root ->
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
        credentialStore.loadApiKey(providerId)

    override suspend fun listConfiguredProviderIds(): Set<String> =
        credentialStore.listConfiguredProviderIds()

    override suspend fun saveProviderApiKey(providerId: String, apiKey: String) {
        credentialStore.saveProviderApiKey(providerId, apiKey)
    }

    override suspend fun clearProviderApiKey(providerId: String) {
        credentialStore.clearProviderApiKey(providerId)
    }

    override suspend fun clear() {
        credentialStore.clearAll()
        appConfigStore.update { root ->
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
        appConfigStore.update { root ->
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
        val effectiveReasoningEnabled = binding.reasoningEnabled
        val effectiveReasoningLevel = if (effectiveReasoningEnabled == true) {
            binding.reasoningBudget?.takeIf { it > 0 }?.toString()
                ?: binding.reasoningLevel?.takeIf { it.isNotBlank() }
                ?: "medium"
        } else {
            null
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
            temperature = binding.temperature ?: DEFAULT_LLM_TEMPERATURE,
            reasoningEnabled = effectiveReasoningEnabled,
            reasoningLevel = effectiveReasoningLevel,
            timeoutSeconds = settings.requestTimeoutSeconds.toLong(),
        )
    }

    private suspend fun deriveLegacySingleConfig(settings: LlmServiceSettings): LlmConfig {
        for (slot in listOf(LlmFeatureSlot.SUMMARY, LlmFeatureSlot.POLISH, LlmFeatureSlot.TRANSLATION)) {
            val resolved = buildFeatureLlmConfig(settings, slot)
            if (resolved != null) {
                val hasSecret = !resolved.requiresApiKey() ||
                    !credentialStore.loadApiKey(resolved.providerId).isNullOrBlank()
                return resolved.copy(configured = hasSecret && resolved.model.isNotBlank())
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
        val hasSecret = if (descriptor == null) {
            !credentialStore.loadApiKey(activeId).isNullOrBlank()
        } else {
            !descriptor.requiresApiKey || !credentialStore.loadApiKey(activeId).isNullOrBlank()
        }
        return LlmConfig(
            providerId = activeId,
            strategy = descriptor?.strategy ?: "open_ai_compatible",
            baseUrl = providerSetting.apiHost.ifBlank { descriptor?.defaultApiHost.orEmpty() },
            model = firstModel,
            apiPath = providerSetting.apiPath ?: descriptor?.defaultApiPath,
            apiVersion = providerSetting.apiVersion ?: descriptor?.defaultApiVersion,
            configured = hasSecret && firstModel.isNotBlank(),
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
        val timeout = root["llmRequestTimeoutSeconds"]?.jsonPrimitive?.intOrNull
            ?.coerceIn(10, 600) ?: DEFAULT_LLM_TIMEOUT_SECONDS
        val summaryEnabled = root["summaryEnabled"]?.jsonPrimitive?.booleanOrNull ?: true

        val activeProvider = llmObj["activeProvider"]?.jsonPrimitive?.contentOrNull
            ?.trim()?.takeIf { it.isNotEmpty() } ?: DEFAULT_LLM_PROVIDER_ID

        val customProviders = mutableMapOf<String, LlmCustomProvider>()
        (llmObj["customProviders"] as? JsonObject)?.forEach { (key, value) ->
            val obj = value as? JsonObject ?: return@forEach
            val id = obj["id"]?.jsonPrimitive?.contentOrNull?.trim()?.ifEmpty { null } ?: key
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
        )
    }

    private fun serializeLlmSettings(
        existingObj: JsonObject,
        settings: LlmServiceSettings,
    ): JsonObject = buildJsonObject {
        existingObj.forEach { (key, value) ->
            if (key !in KNOWN_LLM_SETTINGS_KEYS) put(key, value)
        }
        put("activeProvider", settings.activeProvider)
        put(
            "customProviders",
            buildJsonObject {
                settings.customProviders.forEach { (id, custom) ->
                    put(
                        id,
                        buildJsonObject {
                            put("id", custom.id)
                            put("name", custom.name)
                            put("strategy", custom.strategy.wireValue)
                            if (custom.createdAt.isNotBlank()) put("createdAt", custom.createdAt)
                        },
                    )
                }
            },
        )
        put(
            "providers",
            buildJsonObject {
                settings.providers.forEach { (providerId, setting) ->
                    put(
                        providerId,
                        buildJsonObject {
                            put("apiHost", setting.apiHost)
                            put("apiKey", "")
                            setting.apiPath?.let { put("apiPath", it) }
                            setting.apiVersion?.let { put("apiVersion", it) }
                            setting.appId?.let { put("appId", it) }
                            setting.apiRegion?.let { put("apiRegion", it) }
                        },
                    )
                }
            },
        )
        put(
            "models",
            buildJsonObject {
                settings.models.forEach { (entryId, entry) ->
                    put(
                        entryId,
                        buildJsonObject {
                            put("id", entry.id)
                            put("provider", entry.provider)
                            put("model", entry.model)
                            put("source", entry.source)
                            entry.metadata?.let { meta ->
                                put("metadata", serializeMetadata(meta))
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

    private fun serializeMetadata(meta: LlmModelMetadata): JsonObject = buildJsonObject {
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
