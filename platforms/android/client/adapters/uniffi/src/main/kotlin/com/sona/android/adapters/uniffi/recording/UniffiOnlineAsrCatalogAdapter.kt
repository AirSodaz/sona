package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.LanguageMode
import com.sona.android.application.recording.OnlineAsrCatalogPort
import com.sona.android.application.recording.OnlineAsrConnectionTestPort
import com.sona.android.application.recording.OnlineAsrField
import com.sona.android.application.recording.OnlineAsrProviderConfig
import com.sona.android.application.recording.OnlineAsrProviderDescriptor
import com.sona.android.application.recording.OnlineAsrSupportedModel
import com.sona.android.application.recording.OnlineBatchCredential
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.put
import uniffi.sona_uniffi_bind.FfiLanguageMode
import uniffi.sona_uniffi_bind.FfiOnlineAsrApiKey
import uniffi.sona_uniffi_bind.FfiOnlineAsrProvider
import uniffi.sona_uniffi_bind.onlineAsrProviders
import uniffi.sona_uniffi_bind.testOnlineAsrProvider

internal interface UniffiOnlineCatalogBindings {
    fun listProviders(): List<FfiOnlineAsrProvider>
    suspend fun testProvider(
        providerId: String,
        apiKey: String,
        configJson: String,
    ): Long
}

internal object GeneratedUniffiOnlineCatalogBindings : UniffiOnlineCatalogBindings {
    override fun listProviders(): List<FfiOnlineAsrProvider> = onlineAsrProviders()

    override suspend fun testProvider(
        providerId: String,
        apiKey: String,
        configJson: String,
    ): Long {
        val handle = FfiOnlineAsrApiKey(apiKey)
        return try {
            testOnlineAsrProvider(providerId, handle, configJson).toLong()
        } finally {
            handle.close()
        }
    }
}

class UniffiOnlineAsrCatalogAdapter internal constructor(
    private val bindings: UniffiOnlineCatalogBindings,
) : OnlineAsrCatalogPort, OnlineAsrConnectionTestPort {
    constructor() : this(GeneratedUniffiOnlineCatalogBindings)

    override suspend fun loadProviders(): List<OnlineAsrProviderDescriptor> =
        withContext(Dispatchers.IO) {
            bindings.listProviders().map(::toApplication)
        }

    override suspend fun testConnection(
        providerId: String,
        credential: OnlineBatchCredential,
        config: OnlineAsrProviderConfig,
    ): Long = withContext(Dispatchers.IO) {
        bindings.testProvider(
            providerId = providerId,
            apiKey = credential.apiKey,
            configJson = onlineProviderConfigOverridesJson(config),
        )
    }
}

private fun toApplication(provider: FfiOnlineAsrProvider): OnlineAsrProviderDescriptor {
    val defaults = parseStringDefaults(provider.defaultsJson)
    return OnlineAsrProviderDescriptor(
        id = provider.id,
        profileId = provider.profileId,
        languages = provider.languages,
        languageMode = provider.languageMode.toApplication(),
        supportsStreaming = provider.streaming.supported ?: false,
        supportsBatch = provider.batch.localFileMode.supported,
        modelName = provider.spec?.modelName ?: provider.id,
        consoleUrl = provider.spec?.consoleUrl,
        defaults = defaults,
        fields = provider.fields.map { OnlineAsrField(name = it.name, type = it.fieldType) },
        models = provider.models.map { model ->
            OnlineAsrSupportedModel(
                id = model.id,
                name = model.name,
                supportedModes = model.modes.mapNotNull(::parseMode).toSet(),
                tags = model.tags,
                isDefault = model.isDefault,
            )
        },
        defaultSpeakerDiarization = parseBooleanDefault(provider.defaultsJson, "speakerDiarization"),
    )
}

private fun parseMode(raw: String): AsrMode? = when (raw.lowercase()) {
    "streaming" -> AsrMode.STREAMING
    "batch" -> AsrMode.BATCH
    else -> null
}

private fun FfiLanguageMode.toApplication(): LanguageMode = when (this) {
    FfiLanguageMode.SELECTABLE -> LanguageMode.SELECTABLE
    FfiLanguageMode.AUTO -> LanguageMode.AUTO
    FfiLanguageMode.FIXED -> LanguageMode.FIXED
    FfiLanguageMode.NONE -> LanguageMode.NONE
}

private fun parseStringDefaults(defaultsJson: String): Map<String, String> = runCatching {
    val element = recordingJson.parseToJsonElement(defaultsJson) as? JsonObject ?: return emptyMap()
    buildMap {
        element.forEach { (key, value) ->
            if (key != "apiKey" && value is JsonPrimitive && value.isString) {
                value.contentOrNull?.let { put(key, it) }
            }
        }
    }
}.getOrDefault(emptyMap())

private fun parseBooleanDefault(defaultsJson: String, key: String): Boolean? = runCatching {
    val element = recordingJson.parseToJsonElement(defaultsJson) as? JsonObject ?: return null
    (element[key] as? JsonPrimitive)?.booleanOrNull
}.getOrNull()

internal fun onlineProviderConfigOverridesJson(config: OnlineAsrProviderConfig): String =
    buildJsonObject {
        config.model?.takeIf { it.isNotBlank() }?.let { put("model", it) }
        config.batchEndpoint?.takeIf { it.isNotBlank() }?.let { put("batchEndpoint", it) }
        config.streamingEndpoint?.takeIf { it.isNotBlank() }?.let { put("streamingEndpoint", it) }
        config.batchResourceId?.takeIf { it.isNotBlank() }?.let { put("batchResourceId", it) }
        config.streamingResourceId?.takeIf { it.isNotBlank() }?.let { put("streamingResourceId", it) }
        config.speakerDiarization?.let { put("speakerDiarization", it) }
        config.extraFields.forEach { (key, value) ->
            if (key != "apiKey" && key != "speakerDiarization" && value.isNotBlank()) {
                put(key, value)
            }
        }
    }.toString()
