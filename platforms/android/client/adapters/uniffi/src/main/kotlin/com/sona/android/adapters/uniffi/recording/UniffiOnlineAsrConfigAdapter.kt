package com.sona.android.adapters.uniffi.recording

import com.sona.android.adapters.uniffi.config.UniffiAppConfigStore
import com.sona.android.adapters.uniffi.config.UniffiUnifiedConfigRepository
import com.sona.android.application.recording.OnlineAsrConfigPort
import com.sona.android.application.recording.OnlineAsrProviderConfig
import com.sona.android.application.recording.OnlineAsrProviderIds
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

internal typealias UniffiAppConfigBindings = com.sona.android.adapters.uniffi.config.UniffiAppConfigBindings

class UniffiOnlineAsrConfigAdapter internal constructor(
    private val appConfigStore: UniffiAppConfigStore?,
    private val unifiedConfig: UniffiUnifiedConfigRepository?,
) : OnlineAsrConfigPort {

    constructor(appConfigStore: UniffiAppConfigStore) : this(
        appConfigStore = appConfigStore,
        unifiedConfig = null,
    )

    constructor(unifiedConfig: UniffiUnifiedConfigRepository) : this(
        appConfigStore = null,
        unifiedConfig = unifiedConfig,
    )

    internal constructor(
        appDataDir: String,
        onLocalChange: () -> Unit,
        bindings: UniffiAppConfigBindings,
    ) : this(UniffiAppConfigStore(appDataDir, onLocalChange, bindings))

    constructor(
        appDataDir: String,
        onLocalChange: () -> Unit = {},
    ) : this(UniffiAppConfigStore(appDataDir, onLocalChange))

    override val configsByProvider: Flow<Map<String, OnlineAsrProviderConfig>> =
        unifiedConfig?.portableFlow?.map { parseOnlineMap(it.asrProviders.online) }
            ?: requireNotNull(appConfigStore).configFlow.map(::extractOnlineConfigs)

    override suspend fun loadAll(): Map<String, OnlineAsrProviderConfig> =
        unifiedConfig?.currentPortable()?.let { parseOnlineMap(it.asrProviders.online) }
            ?: extractOnlineConfigs(requireNotNull(appConfigStore).current())

    override suspend fun refreshFromStore() {
        unifiedConfig?.reload() ?: requireNotNull(appConfigStore).reload()
    }

    override suspend fun updateProviderConfig(
        providerId: String,
        transform: (OnlineAsrProviderConfig) -> OnlineAsrProviderConfig,
    ) {
        val normalizedId = OnlineAsrProviderIds.normalizeLegacyId(providerId) ?: return
        if (unifiedConfig != null) {
            unifiedConfig.updatePortable { current ->
                val updatedOnline = transformOnlineMap(
                    existingOnline = JsonObject(current.asrProviders.online),
                    normalizedId = normalizedId,
                    emitNullDeletions = true,
                    transform = transform,
                )
                buildJsonObject {
                    put("asrProviders", buildJsonObject { put("online", updatedOnline) })
                }
            }
            return
        }
        val legacyStore = requireNotNull(appConfigStore)
        legacyStore.update { rawConfig ->
            val sonaConfig = if (rawConfig.isNotEmpty()) {
                rawConfig
            } else {
                buildJsonObject { put("configVersion", 10) }
            }
            val existingAsr = sonaConfig["asr"] as? JsonObject ?: defaultAsrObject()
            val existingProviders = existingAsr["providers"] as? JsonObject ?: buildJsonObject {}
            val existingOnline = existingProviders["online"] as? JsonObject ?: buildJsonObject {}
            val updatedOnline = transformOnlineMap(
                existingOnline = existingOnline,
                normalizedId = normalizedId,
                emitNullDeletions = false,
                transform = transform,
            )
            val updatedProviders = buildJsonObject {
                existingProviders.forEach { (key, value) ->
                    if (key != "online") put(key, value)
                }
                put("online", updatedOnline)
            }
            val updatedAsr = buildJsonObject {
                existingAsr.forEach { (key, value) ->
                    if (key != "providers") put(key, value)
                }
                if ("selections" !in existingAsr) {
                    put("selections", defaultSelectionsObject())
                }
                put("providers", updatedProviders)
            }
            buildJsonObject {
                sonaConfig.forEach { (key, value) ->
                    if (key != "asr") put(key, value)
                }
                put("asr", updatedAsr)
            }
        }
    }

    private fun transformOnlineMap(
        existingOnline: JsonObject,
        normalizedId: String,
        emitNullDeletions: Boolean,
        transform: (OnlineAsrProviderConfig) -> OnlineAsrProviderConfig,
    ): JsonObject {
        val legacyEntry = existingOnline.entries
            .firstOrNull { (key, value) ->
                value is JsonObject &&
                    key != normalizedId &&
                    OnlineAsrProviderIds.normalizeLegacyId(key) == normalizedId
            }
        val existingProviderObj = (existingOnline[normalizedId] as? JsonObject)
            ?: (legacyEntry?.value as? JsonObject)
        val currentConfig = existingProviderObj
            ?.let(::parseProviderConfig)
            ?: OnlineAsrProviderConfig()
        val updatedConfig = transform(currentConfig)

        return buildJsonObject {
            existingOnline.forEach { (key, value) ->
                if (key != normalizedId &&
                    OnlineAsrProviderIds.normalizeLegacyId(key) != normalizedId
                ) {
                    put(key, value)
                }
            }
            put(
                normalizedId,
                serializeProviderConfig(
                    existingObj = existingProviderObj,
                    config = updatedConfig,
                    emitNullDeletions = emitNullDeletions,
                ),
            )
        }
    }

    private fun extractOnlineConfigs(sonaConfig: JsonObject): Map<String, OnlineAsrProviderConfig> {
        val asr = sonaConfig["asr"] as? JsonObject ?: return emptyMap()
        val providers = asr["providers"] as? JsonObject ?: return emptyMap()
        val online = providers["online"] as? JsonObject ?: return emptyMap()
        return parseAllOnlineConfigs(online)
    }

    private fun parseOnlineMap(online: Map<String, JsonObject>): Map<String, OnlineAsrProviderConfig> =
        parseAllOnlineConfigs(JsonObject(online))
}

private fun parseAllOnlineConfigs(online: JsonObject): Map<String, OnlineAsrProviderConfig> {
    val result = linkedMapOf<String, OnlineAsrProviderConfig>()
    online.forEach { (rawId, value) ->
        val obj = value as? JsonObject ?: return@forEach
        val normalizedId = OnlineAsrProviderIds.normalizeLegacyId(rawId) ?: return@forEach
        val parsed = parseProviderConfig(obj)
        val existing = result[normalizedId]
        result[normalizedId] = if (existing == null || rawId == normalizedId) {
            parsed
        } else {
            existing
        }
    }
    return result
}

private val KNOWN_ONLINE_ASR_KEYS = setOf(
    "apiKey",
    "addedModels",
    "model",
    "batchEndpoint",
    "streamingEndpoint",
    "batchResourceId",
    "streamingResourceId",
    "speakerDiarization",
)

private fun parseProviderConfig(obj: JsonObject): OnlineAsrProviderConfig {
    val addedModels = (obj["addedModels"] as? JsonArray)
        ?.mapNotNull { it.stringOrNull()?.trim()?.takeIf(String::isNotEmpty) }
    val speakerDiarization = (obj["speakerDiarization"] as? JsonPrimitive)?.booleanOrNull
        ?: obj["speakerDiarization"]?.stringOrNull()?.toBooleanStrictOrNull()
    val extraFields = linkedMapOf<String, String>()
    obj.forEach { (key, value) ->
        if (key in KNOWN_ONLINE_ASR_KEYS) return@forEach
        value.stringOrNull()?.trim()?.takeIf(String::isNotEmpty)?.let { extraFields[key] = it }
    }
    return OnlineAsrProviderConfig(
        model = obj["model"]?.stringOrNull()?.trim()?.takeIf(String::isNotEmpty),
        batchEndpoint = obj["batchEndpoint"]?.stringOrNull()?.trim()?.takeIf(String::isNotEmpty),
        streamingEndpoint = obj["streamingEndpoint"]?.stringOrNull()?.trim()?.takeIf(String::isNotEmpty),
        batchResourceId = obj["batchResourceId"]?.stringOrNull()?.trim()?.takeIf(String::isNotEmpty),
        streamingResourceId = obj["streamingResourceId"]?.stringOrNull()?.trim()?.takeIf(String::isNotEmpty),
        addedModels = addedModels,
        extraFields = extraFields,
        speakerDiarization = speakerDiarization,
    )
}

private fun serializeProviderConfig(
    existingObj: JsonObject?,
    config: OnlineAsrProviderConfig,
    emitNullDeletions: Boolean,
): JsonObject = buildJsonObject {
    existingObj?.forEach { (key, value) ->
        if (
            key !in KNOWN_ONLINE_ASR_KEYS &&
            key !in config.extraFields &&
            value !is JsonNull &&
            !(value is JsonPrimitive && value.isString)
        ) {
            put(key, value)
        } else if (
            emitNullDeletions &&
            key !in KNOWN_ONLINE_ASR_KEYS &&
            value !is JsonNull &&
            value is JsonPrimitive &&
            value.isString &&
            config.extraFields[key]?.trim().isNullOrEmpty()
        ) {
            put(key, JsonNull)
        }
    }
    config.model?.trim()?.takeIf(String::isNotEmpty)?.let { put("model", it) }
    config.batchEndpoint?.trim()?.takeIf(String::isNotEmpty)?.let { put("batchEndpoint", it) }
    config.streamingEndpoint?.trim()?.takeIf(String::isNotEmpty)?.let { put("streamingEndpoint", it) }
    config.batchResourceId?.trim()?.takeIf(String::isNotEmpty)?.let { put("batchResourceId", it) }
    config.streamingResourceId?.trim()?.takeIf(String::isNotEmpty)?.let { put("streamingResourceId", it) }
    config.speakerDiarization?.let { put("speakerDiarization", it) }
    config.addedModels
        ?.mapNotNull { it.trim().takeIf(String::isNotEmpty) }
        ?.let { models ->
            put(
                "addedModels",
                buildJsonArray {
                    models.forEach { add(JsonPrimitive(it)) }
                },
            )
        }
    config.extraFields.forEach { (key, value) ->
        val trimmed = value.trim()
        if (key !in KNOWN_ONLINE_ASR_KEYS && trimmed.isNotEmpty()) {
            put(key, trimmed)
        }
    }
}

private fun JsonElement.stringOrNull(): String? =
    (this as? JsonPrimitive)?.takeIf { it.isString }?.contentOrNull

private fun defaultAsrObject(): JsonObject = buildJsonObject {
    put("selections", defaultSelectionsObject())
    put("providers", buildJsonObject { put("online", buildJsonObject {}) })
}

private fun defaultSelectionsObject(): JsonObject = buildJsonObject {
    put("live", defaultSelection("streaming"))
    put("caption", defaultSelection("streaming"))
    put("voiceTyping", defaultSelection("streaming"))
    put("batch", defaultSelection("batch"))
}

private fun defaultSelection(mode: String): JsonObject = buildJsonObject {
    put("engine", "local")
    put("mode", mode)
    put("modelId", JsonPrimitive(null as String?))
    put("modelPath", "")
}
