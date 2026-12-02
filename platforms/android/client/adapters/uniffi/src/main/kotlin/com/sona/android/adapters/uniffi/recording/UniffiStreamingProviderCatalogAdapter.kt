package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.OnlineAsrConfigPort
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.StreamingProviderCatalogPort
import com.sona.android.application.recording.StreamingProviderProfile
import com.sona.android.application.recording.UnsupportedStreamingProviderException
import com.sona.android.application.recording.loadProviderConfigOrDefault
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull

class UniffiStreamingProviderCatalogAdapter internal constructor(
    private val bindings: UniffiProviderBindings,
    private val onlineConfigs: OnlineAsrConfigPort? = null,
) : StreamingProviderCatalogPort {
    constructor(onlineConfigs: OnlineAsrConfigPort? = null) : this(
        GeneratedUniffiProviderBindings,
        onlineConfigs,
    )

    override suspend fun loadStreamingProfile(
        providerId: String,
        modelId: String?,
    ): StreamingProviderProfile {
        val normalizedId = OnlineAsrProviderIds.normalizeLegacyId(providerId) ?: providerId
        val provider = checkNotNull(bindings.findProvider(normalizedId)) {
            "Streaming provider $normalizedId is unavailable."
        }
        if (provider.streamingSupported != true) {
            throw UnsupportedStreamingProviderException(
                "Streaming provider $normalizedId does not support live transcription.",
            )
        }
        val storedConfig = onlineConfigs.loadProviderConfigOrDefault(normalizedId)
        val defaults = parseDefaults(provider.defaultsJson)
        val knownKeys = setOf(
            "apiKey",
            "model",
            "batchEndpoint",
            "streamingEndpoint",
            "batchResourceId",
            "streamingResourceId",
        )
        val extraFields = buildMap {
            defaults.forEach { (key, value) ->
                if (key !in knownKeys && value.isNotBlank()) {
                    put(key, value)
                }
            }
            storedConfig.extraFields.forEach { (key, value) ->
                if (key !in knownKeys && value.isNotBlank()) {
                    put(key, value)
                }
            }
        }

        val resolvedEndpoint = storedConfig.streamingEndpoint?.takeIf { it.isNotBlank() }
            ?: defaults["streamingEndpoint"].orEmpty()
        val resolvedResourceId = storedConfig.streamingResourceId?.takeIf { it.isNotBlank() }
            ?: defaults["streamingResourceId"].orEmpty()
        val resolvedModel = modelId?.takeIf { it.isNotBlank() }
            ?: storedConfig.model?.takeIf { it.isNotBlank() }
            ?: defaults["model"]

        return if (normalizedId == OnlineAsrProviderIds.VOLCENGINE_DOUBAO) {
            val volcConfig = bindings.parseVolcengineConfig(provider.defaultsJson)
            StreamingProviderProfile(
                providerId = provider.providerId,
                profileId = provider.profileId,
                streamingEndpoint = storedConfig.streamingEndpoint?.takeIf { it.isNotBlank() }
                    ?: volcConfig.streamingEndpoint.ifBlank { resolvedEndpoint },
                streamingResourceId = storedConfig.streamingResourceId?.takeIf { it.isNotBlank() }
                    ?: volcConfig.streamingResourceId.ifBlank { resolvedResourceId },
                modelId = resolvedModel,
                extraFields = extraFields,
            )
        } else {
            StreamingProviderProfile(
                providerId = provider.providerId,
                profileId = provider.profileId,
                streamingEndpoint = resolvedEndpoint,
                streamingResourceId = resolvedResourceId,
                modelId = resolvedModel,
                extraFields = extraFields,
            )
        }
    }

    private fun parseDefaults(defaultsJson: String): Map<String, String> = runCatching {
        val obj = recordingJson.parseToJsonElement(defaultsJson) as? JsonObject ?: return emptyMap()
        buildMap {
            obj.forEach { (key, value) ->
                if (value is JsonPrimitive && value.isString) {
                    value.contentOrNull?.let { put(key, it) }
                }
            }
        }
    }.getOrDefault(emptyMap())
}
