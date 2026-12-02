package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.OnlineAsrConfigPort
import com.sona.android.application.recording.OnlineAsrProviderConfig
import com.sona.android.application.recording.OnlineAsrProviderIds
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import uniffi.sona_uniffi_bind.loadAppConfigJson
import uniffi.sona_uniffi_bind.saveAppConfigJson

internal interface UniffiAppConfigBindings {
    fun loadConfigJson(appDataDir: String): String?
    fun saveConfigJson(appDataDir: String, configJson: String)
}

internal object GeneratedUniffiAppConfigBindings : UniffiAppConfigBindings {
    override fun loadConfigJson(appDataDir: String): String? = loadAppConfigJson(appDataDir)

    override fun saveConfigJson(appDataDir: String, configJson: String) =
        saveAppConfigJson(appDataDir, configJson)
}

class UniffiOnlineAsrConfigAdapter internal constructor(
    private val appDataDir: String,
    private val onLocalChange: () -> Unit,
    private val bindings: UniffiAppConfigBindings,
) : OnlineAsrConfigPort {
    constructor(
        appDataDir: String,
        onLocalChange: () -> Unit = {},
    ) : this(appDataDir, onLocalChange, GeneratedUniffiAppConfigBindings)

    private val mutex = Mutex()
    private val state = MutableStateFlow<Map<String, OnlineAsrProviderConfig>?>(null)

    override val configsByProvider: Flow<Map<String, OnlineAsrProviderConfig>> = flow {
        val current = state.value ?: loadAll()
        if (state.value == null) {
            state.value = current
        }
        emitAll(
            flow {
                state.asStateFlow().collect { snapshot ->
                    if (snapshot != null) emit(snapshot)
                }
            },
        )
    }

    override suspend fun loadAll(): Map<String, OnlineAsrProviderConfig> = withContext(Dispatchers.IO) {
        mutex.withLock {
            val loaded = readConfigsLocked()
            state.value = loaded
            loaded
        }
    }

    override suspend fun refreshFromStore() {
        withContext(Dispatchers.IO) {
            mutex.withLock {
                state.value = readConfigsLocked()
            }
        }
    }

    override suspend fun updateProviderConfig(
        providerId: String,
        transform: (OnlineAsrProviderConfig) -> OnlineAsrProviderConfig,
    ) {
        val normalizedId = OnlineAsrProviderIds.normalizeLegacyId(providerId) ?: return
        withContext(Dispatchers.IO) {
            mutex.withLock {
                val rootObj = loadRootObjectLocked()
                val containerKey = resolveContainerKey(rootObj)
                val sonaConfig = when {
                    containerKey != null -> rootObj[containerKey] as? JsonObject
                    rootObj.isNotEmpty() -> rootObj
                    else -> null
                } ?: buildJsonObject {
                    put("configVersion", 7)
                }
                val existingAsr = sonaConfig["asr"] as? JsonObject ?: defaultAsrObject()
                val existingProviders = existingAsr["providers"] as? JsonObject ?: buildJsonObject {}
                val existingOnline = existingProviders["online"] as? JsonObject ?: buildJsonObject {}

                val currentConfig = existingOnline[normalizedId]
                    ?.let { it as? JsonObject }
                    ?.let(::parseProviderConfig)
                    ?: OnlineAsrProviderConfig()
                val updatedConfig = transform(currentConfig)

                val updatedOnline = buildJsonObject {
                    existingOnline.forEach { (key, value) ->
                        if (key != normalizedId) put(key, value)
                    }
                    put(
                        normalizedId,
                        serializeProviderConfig(
                            existingObj = existingOnline[normalizedId] as? JsonObject,
                            config = updatedConfig,
                        ),
                    )
                }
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
                val updatedSonaConfig = buildJsonObject {
                    sonaConfig.forEach { (key, value) ->
                        if (key != "asr") put(key, value)
                    }
                    put("asr", updatedAsr)
                }
                val updatedRoot = if (containerKey == null) {
                    updatedSonaConfig
                } else {
                    buildJsonObject {
                        rootObj.forEach { (key, value) ->
                            if (key != containerKey) put(key, value)
                        }
                        put(containerKey, updatedSonaConfig)
                    }
                }
                bindings.saveConfigJson(appDataDir, updatedRoot.toString())
                state.value = parseAllOnlineConfigs(updatedOnline)
            }
            onLocalChange()
        }
    }

    private fun readConfigsLocked(): Map<String, OnlineAsrProviderConfig> {
        val rootObj = loadRootObjectLocked()
        val containerKey = resolveContainerKey(rootObj)
        val sonaConfig = if (containerKey != null) {
            rootObj[containerKey] as? JsonObject
        } else {
            rootObj
        } ?: return emptyMap()
        val asr = sonaConfig["asr"] as? JsonObject ?: return emptyMap()
        val providers = asr["providers"] as? JsonObject ?: return emptyMap()
        val online = providers["online"] as? JsonObject ?: return emptyMap()
        return parseAllOnlineConfigs(online)
    }

    private fun loadRootObjectLocked(): JsonObject {
        val raw = bindings.loadConfigJson(appDataDir)?.takeIf { it.isNotBlank() }
            ?: return buildJsonObject {}
        return runCatching {
            recordingJson.parseToJsonElement(raw) as? JsonObject
        }.getOrNull() ?: buildJsonObject {}
    }

    private fun resolveContainerKey(rootObj: JsonObject): String? = when {
        rootObj["sona-config"] is JsonObject -> "sona-config"
        rootObj["sona_config"] is JsonObject -> "sona_config"
        rootObj["config"] is JsonObject -> "config"
        else -> null
    }
}

private fun parseAllOnlineConfigs(online: JsonObject): Map<String, OnlineAsrProviderConfig> =
    buildMap {
        online.forEach { (providerId, value) ->
            val obj = value as? JsonObject ?: return@forEach
            val normalizedId = OnlineAsrProviderIds.normalizeLegacyId(providerId) ?: providerId
            put(normalizedId, parseProviderConfig(obj))
        }
    }

private val ONLINE_PROVIDER_KNOWN_KEYS = setOf(
    "apiKey",
    "model",
    "batchEndpoint",
    "streamingEndpoint",
    "batchResourceId",
    "streamingResourceId",
    "addedModels",
)

private fun parseProviderConfig(obj: JsonObject): OnlineAsrProviderConfig {
    val addedModels = (obj["addedModels"] as? JsonArray)
        ?.mapNotNull { it.jsonPrimitive.contentOrNull?.takeIf(String::isNotBlank) }
    val extraFields = buildMap {
        obj.forEach { (key, value) ->
            if (key !in ONLINE_PROVIDER_KNOWN_KEYS && value is JsonPrimitive && value.isString) {
                value.contentOrNull?.takeIf { it.isNotBlank() }?.let { put(key, it) }
            }
        }
    }
    return OnlineAsrProviderConfig(
        model = obj["model"]?.stringOrNull(),
        batchEndpoint = obj["batchEndpoint"]?.stringOrNull(),
        streamingEndpoint = obj["streamingEndpoint"]?.stringOrNull(),
        batchResourceId = obj["batchResourceId"]?.stringOrNull(),
        streamingResourceId = obj["streamingResourceId"]?.stringOrNull(),
        addedModels = addedModels,
        extraFields = extraFields,
    )
}

private fun serializeProviderConfig(
    existingObj: JsonObject?,
    config: OnlineAsrProviderConfig,
): JsonObject {
    return buildJsonObject {
        existingObj?.forEach { (key, value) ->
            // Non-known string fields are managed via config.extraFields, so omitting
            // them from extraFields removes them while preserving booleans/objects.
            val isManagedStringExtra = value is JsonPrimitive && value.isString
            if (key !in ONLINE_PROVIDER_KNOWN_KEYS && !isManagedStringExtra) {
                put(key, value)
            }
        }
        config.model?.takeIf { it.isNotBlank() }?.let { put("model", it) }
        config.batchEndpoint?.takeIf { it.isNotBlank() }?.let { put("batchEndpoint", it) }
        config.streamingEndpoint?.takeIf { it.isNotBlank() }?.let { put("streamingEndpoint", it) }
        config.batchResourceId?.takeIf { it.isNotBlank() }?.let { put("batchResourceId", it) }
        config.streamingResourceId?.takeIf { it.isNotBlank() }?.let { put("streamingResourceId", it) }
        config.addedModels?.let { models ->
            put("addedModels", JsonArray(models.map(::JsonPrimitive)))
        }
        config.extraFields.forEach { (key, value) ->
            if (key != "apiKey" && value.isNotBlank()) {
                put(key, value)
            }
        }
    }
}

private fun JsonElement.stringOrNull(): String? =
    (this as? JsonPrimitive)?.takeIf { it.isString }?.contentOrNull?.takeIf { it.isNotBlank() }

private fun defaultAsrObject(): JsonObject = buildJsonObject {
    put("selections", defaultSelectionsObject())
    put("providers", buildJsonObject {})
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
    put("modelId", JsonNull)
    put("modelPath", "")
}
