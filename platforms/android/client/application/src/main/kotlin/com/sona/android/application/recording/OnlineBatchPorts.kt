package com.sona.android.application.recording

import com.sona.android.application.speaker.SpeakerProcessingRequest
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.Flow

object OnlineAsrProviderIds {
    const val VOLCENGINE_DOUBAO = "volcengine-doubao"
    const val GROQ_WHISPER = "groq-whisper"
    const val MISTRAL_VOXTRAL = "mistral-voxtral"
    private val VALID_PROVIDER_ID = Regex("[a-z0-9]+(?:-[a-z0-9]+)*")
    private val CONNECTION_TEST_SUPPORTED_PROVIDERS = setOf(
        VOLCENGINE_DOUBAO,
        "openai-whisper",
        GROQ_WHISPER,
        MISTRAL_VOXTRAL,
        "deepgram",
        "assemblyai",
        "elevenlabs",
    )

    fun normalizeLegacyId(raw: String?): String? = when (val trimmed = raw?.trim()) {
        null, "" -> null
        "VOLCENGINE_DOUBAO", "volcengineDoubao", VOLCENGINE_DOUBAO -> VOLCENGINE_DOUBAO
        "GROQ_WHISPER", "groqWhisper", GROQ_WHISPER -> GROQ_WHISPER
        "MISTRAL_VOXTRAL", "mistralVoxtral", MISTRAL_VOXTRAL -> MISTRAL_VOXTRAL
        else -> trimmed.takeIf { VALID_PROVIDER_ID.matches(it) }
    }

    fun supportsConnectionTest(providerId: String): Boolean =
        (normalizeLegacyId(providerId) ?: providerId) in CONNECTION_TEST_SUPPORTED_PROVIDERS
}

data class OnlineAsrField(
    val name: String,
    val type: String,
)

data class OnlineAsrSupportedModel(
    val id: String,
    val name: String,
    val supportedModes: Set<AsrMode>,
    val tags: List<String> = emptyList(),
    val isDefault: Boolean = false,
) {
    fun supports(mode: AsrMode): Boolean = mode in supportedModes
}

data class OnlineAsrProviderDescriptor(
    val id: String,
    val profileId: String,
    val languages: List<String> = emptyList(),
    val languageMode: LanguageMode = LanguageMode.SELECTABLE,
    val supportsStreaming: Boolean,
    val supportsBatch: Boolean,
    val modelName: String = id,
    val consoleUrl: String? = null,
    val defaults: Map<String, String> = emptyMap(),
    val fields: List<OnlineAsrField> = emptyList(),
    val models: List<OnlineAsrSupportedModel> = emptyList(),
    val defaultSpeakerDiarization: Boolean? = null,
) {
    fun supports(mode: AsrMode): Boolean = when (mode) {
        AsrMode.STREAMING -> supportsStreaming
        AsrMode.BATCH -> supportsBatch
    }

    fun defaultModelId(mode: AsrMode? = null): String? {
        val candidates = if (mode == null) models else models.filter { it.supports(mode) }
        return candidates.firstOrNull { it.isDefault }?.id
            ?: candidates.firstOrNull()?.id
            ?: defaults["model"]?.takeIf { it.isNotBlank() }
    }
}

data class OnlineAsrProviderConfig(
    val model: String? = null,
    val batchEndpoint: String? = null,
    val streamingEndpoint: String? = null,
    val batchResourceId: String? = null,
    val streamingResourceId: String? = null,
    val addedModels: List<String>? = null,
    val extraFields: Map<String, String> = emptyMap(),
    val speakerDiarization: Boolean? = null,
) {
    fun resolvedAddedModels(
        provider: OnlineAsrProviderDescriptor,
        hasApiKey: Boolean,
    ): List<String> {
        addedModels?.let { return it }
        if (!hasApiKey) return emptyList()
        val defaults = provider.models.filter { it.isDefault }.map { it.id }
        return if (defaults.isNotEmpty()) {
            defaults
        } else {
            provider.models.take(1).map { it.id }
        }
    }

    fun fieldValue(name: String, provider: OnlineAsrProviderDescriptor): String = when (name) {
        "model" -> model?.takeIf { it.isNotBlank() } ?: provider.defaults["model"].orEmpty()
        "batchEndpoint" -> batchEndpoint?.takeIf { it.isNotBlank() }
            ?: provider.defaults["batchEndpoint"].orEmpty()
        "streamingEndpoint" -> streamingEndpoint?.takeIf { it.isNotBlank() }
            ?: provider.defaults["streamingEndpoint"].orEmpty()
        "batchResourceId" -> batchResourceId?.takeIf { it.isNotBlank() }
            ?: provider.defaults["batchResourceId"].orEmpty()
        "streamingResourceId" -> streamingResourceId?.takeIf { it.isNotBlank() }
            ?: provider.defaults["streamingResourceId"].orEmpty()
        else -> extraFields[name]?.takeIf { it.isNotBlank() } ?: provider.defaults[name].orEmpty()
    }

    fun withFieldUpdated(name: String, value: String): OnlineAsrProviderConfig {
        val trimmed = value.trim()
        val normalized = trimmed.takeIf { it.isNotEmpty() }
        return when (name) {
            "model" -> copy(model = normalized)
            "batchEndpoint" -> copy(batchEndpoint = normalized)
            "streamingEndpoint" -> copy(streamingEndpoint = normalized)
            "batchResourceId" -> copy(batchResourceId = normalized)
            "streamingResourceId" -> copy(streamingResourceId = normalized)
            else -> copy(
                extraFields = if (normalized == null) {
                    extraFields - name
                } else {
                    extraFields + (name to normalized)
                },
            )
        }
    }
}

class OnlineBatchCredential(
    val apiKey: String,
) {
    override fun equals(other: Any?): Boolean =
        other is OnlineBatchCredential && apiKey == other.apiKey

    override fun hashCode(): Int = apiKey.hashCode()

    override fun toString(): String = "OnlineBatchCredential(apiKey=<redacted>)"
}

data class OnlineBatchTranscriptionRequest(
    val audioPath: String,
    val providerId: String,
    val credential: OnlineBatchCredential,
    val language: String,
    val config: OnlineAsrProviderConfig = OnlineAsrProviderConfig(),
    val enableItn: Boolean = false,
    val hotwords: String? = null,
    val speakerProcessing: SpeakerProcessingRequest? = null,
)

data class OnlineBatchTranscriptionResult(
    val segments: List<TranscriptSegment>,
    val audioDurationMillis: Double,
    val bufferedSamples: ULong,
    val stage: String,
)

fun interface OnlineBatchTranscriptionPort {
    suspend fun transcribe(request: OnlineBatchTranscriptionRequest): OnlineBatchTranscriptionResult
}

fun interface OnlineAsrCatalogPort {
    suspend fun loadProviders(): List<OnlineAsrProviderDescriptor>
}

fun interface OnlineAsrConnectionTestPort {
    suspend fun testConnection(
        providerId: String,
        credential: OnlineBatchCredential,
        config: OnlineAsrProviderConfig,
    ): Long
}

interface OnlineAsrConfigPort {
    val configsByProvider: Flow<Map<String, OnlineAsrProviderConfig>>

    suspend fun loadAll(): Map<String, OnlineAsrProviderConfig>

    suspend fun updateProviderConfig(
        providerId: String,
        transform: (OnlineAsrProviderConfig) -> OnlineAsrProviderConfig,
    )

    suspend fun refreshFromStore()
}

/**
 * Loads the persisted config for [providerId], rethrowing cancellation and
 * applying [modelId] when explicitly selected for a transcription request.
 */
suspend fun OnlineAsrConfigPort?.loadProviderConfigOrDefault(
    providerId: String,
    modelId: String? = null,
): OnlineAsrProviderConfig {
    val stored = try {
        this?.loadAll()?.get(providerId)
    } catch (error: CancellationException) {
        throw error
    } catch (_: Exception) {
        null
    } ?: OnlineAsrProviderConfig()
    return if (!modelId.isNullOrBlank()) {
        stored.copy(model = modelId)
    } else {
        stored
    }
}
