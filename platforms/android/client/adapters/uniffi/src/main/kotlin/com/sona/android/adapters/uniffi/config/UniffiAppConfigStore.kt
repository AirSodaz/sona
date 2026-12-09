package com.sona.android.adapters.uniffi.config

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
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

/**
 * Shared mutex-serialized AppConfig JSON store backed by UniFFI SQLite `AppConfig` repository.
 * Unwraps optional desktop container envelopes (`sona-config` / `sona_config` / `config`) transparently
 * and re-wraps on write, preventing lost-update races across ASR, LLM, and Vocabulary adapters.
 */
class UniffiAppConfigStore internal constructor(
    private val appDataDir: String,
    private val onLocalChange: () -> Unit,
    private val bindings: UniffiAppConfigBindings,
) {
    constructor(
        appDataDir: String,
        onLocalChange: () -> Unit = {},
    ) : this(appDataDir, onLocalChange, GeneratedUniffiAppConfigBindings)

    private val mutex = Mutex()
    private val state = MutableStateFlow<JsonObject?>(null)
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    internal val configFlow: Flow<JsonObject> = flow {
        ensureLoaded()
        state.collect { latest ->
            if (latest != null) {
                emit(latest)
            }
        }
    }

    internal suspend fun current(): JsonObject = ensureLoaded()

    private suspend fun ensureLoaded(): JsonObject {
        state.value?.let { return it }
        return withContext(Dispatchers.IO) {
            mutex.withLock {
                state.value?.let { return@withLock it }
                val loaded = unwrapContainer(loadRootObject()).second
                state.value = loaded
                loaded
            }
        }
    }

    suspend fun reloadConfig() {
        reload()
    }

    internal suspend fun reload(): JsonObject = withContext(Dispatchers.IO) {
        mutex.withLock {
            val loaded = unwrapContainer(loadRootObject()).second
            state.value = loaded
            loaded
        }
    }

    internal suspend fun update(transform: (JsonObject) -> JsonObject): JsonObject =
        mutateConfig(notifyLocalChange = true, transform = transform)

    internal suspend fun updateLocalOnly(transform: (JsonObject) -> JsonObject): JsonObject =
        mutateConfig(notifyLocalChange = false, transform = transform)

    private suspend fun mutateConfig(
        notifyLocalChange: Boolean,
        transform: (JsonObject) -> JsonObject,
    ): JsonObject = withContext(Dispatchers.IO) {
        val persisted = mutex.withLock {
            val root = loadRootObject()
            val (containerKey, inner) = unwrapContainer(root)
            val updatedInner = transform(inner)
            if (updatedInner == inner) {
                state.value = inner
                return@withLock inner
            }
            val updatedRoot = if (containerKey != null) {
                buildJsonObject {
                    root.forEach { (key, value) ->
                        if (key != containerKey) put(key, value)
                    }
                    put(containerKey, updatedInner)
                }
            } else {
                updatedInner
            }
            bindings.saveConfigJson(appDataDir, updatedRoot.toString())
            state.value = updatedInner
            updatedInner
        }
        if (notifyLocalChange) {
            onLocalChange()
        }
        persisted
    }

    private fun loadRootObject(): JsonObject {
        val raw = bindings.loadConfigJson(appDataDir)?.trim().orEmpty()
        if (raw.isEmpty()) return buildJsonObject {}
        val element = json.parseToJsonElement(raw)
        require(element is JsonObject) { "AppConfig JSON root must be a JSON object." }
        return element
    }

    private fun unwrapContainer(rootObj: JsonObject): Pair<String?, JsonObject> = when {
        rootObj["sona-config"] is JsonObject -> "sona-config" to rootObj["sona-config"]!!.jsonObject
        rootObj["sona_config"] is JsonObject -> "sona_config" to rootObj["sona_config"]!!.jsonObject
        rootObj["config"] is JsonObject -> "config" to rootObj["config"]!!.jsonObject
        else -> null to rootObj
    }
}
