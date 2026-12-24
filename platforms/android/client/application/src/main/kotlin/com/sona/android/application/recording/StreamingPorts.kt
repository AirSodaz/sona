package com.sona.android.application.recording

import com.sona.android.application.speaker.SpeakerProcessingRequest
import com.sona.android.application.vocabulary.TextReplacementSet
import kotlinx.coroutines.flow.Flow

data class StreamingProviderProfile(
    val providerId: String,
    val profileId: String,
    val streamingEndpoint: String,
    val streamingResourceId: String = "",
    val modelId: String? = null,
    val extraFields: Map<String, String> = emptyMap(),
)

class UnsupportedStreamingProviderException(
    message: String,
) : IllegalStateException(message)

class StreamingCredential(
    val apiKey: String,
) {
    override fun equals(other: Any?): Boolean =
        other is StreamingCredential && apiKey == other.apiKey

    override fun hashCode(): Int = apiKey.hashCode()

    override fun toString(): String = "StreamingCredential(apiKey=<redacted>)"
}

data class LocalSherpaConfig(
    val modelPath: String,
    val numThreads: Int,
    val modelType: String,
    val punctuationModel: String? = null,
    val vadModel: String? = null,
    val vadBuffer: Float = 5f,
    val fileConfig: LocalSherpaModelFiles? = null,
    val hotwords: String? = null,
    val gpuAcceleration: String? = null,
)

data class LocalSherpaModelFiles(
    val encoder: String? = null,
    val decoder: String? = null,
    val model: String? = null,
    val joiner: String? = null,
    val tokens: String? = null,
    val convFrontend: String? = null,
    val encoderAdaptor: String? = null,
    val llm: String? = null,
    val embedding: String? = null,
    val tokenizer: String? = null,
    val mmproj: String? = null,
    val preprocessor: String? = null,
    val uncachedDecoder: String? = null,
    val cachedDecoder: String? = null,
    val mergedDecoder: String? = null,
)

sealed interface StreamingEngineConfig {
    data class Online(
        val credential: StreamingCredential,
        val profile: StreamingProviderProfile,
    ) : StreamingEngineConfig

    data class LocalSherpa(
        val config: LocalSherpaConfig,
    ) : StreamingEngineConfig
}

data class StreamingTranscriptionRequest(
    val recordingId: String,
    val engine: StreamingEngineConfig,
    val language: String,
    val enableItn: Boolean,
    val hotwords: String? = null,
    val textReplacementSets: List<TextReplacementSet> = emptyList(),
    val speakerProcessing: SpeakerProcessingRequest? = null,
)

sealed interface StreamingTranscriptionEvent {
    data class Transcript(
        val update: TranscriptUpdate,
    ) : StreamingTranscriptionEvent

    data class Failure(
        val code: String,
        val message: String,
    ) : StreamingTranscriptionEvent
}

interface StreamingProviderCatalogPort {
    suspend fun loadStreamingProfile(
        providerId: String,
        modelId: String? = null,
    ): StreamingProviderProfile

    suspend fun loadVolcengineStreamingProfile(): StreamingProviderProfile =
        loadStreamingProfile(OnlineAsrProviderIds.VOLCENGINE_DOUBAO)
}

interface StreamingTranscriptionPort {
    suspend fun open(request: StreamingTranscriptionRequest): StreamingTranscriptionSession
}

interface StreamingTranscriptionSession : AutoCloseable {
    val events: Flow<StreamingTranscriptionEvent>

    suspend fun start()
    suspend fun feed(frame: Pcm16Frame)
    suspend fun flush()
    suspend fun stop()
}
