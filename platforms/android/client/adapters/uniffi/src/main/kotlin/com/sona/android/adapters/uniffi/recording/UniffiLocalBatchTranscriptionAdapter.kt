package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.LocalBatchTranscriptionPort
import com.sona.android.application.recording.LocalBatchTranscriptionRequest
import com.sona.android.application.recording.LocalBatchTranscriptionResult
import com.sona.android.application.recording.LocalSherpaModelFiles
import com.sona.android.application.speaker.SpeakerProcessingRequest
import uniffi.sona_uniffi_bind.FfiLocalAsrBatchRequest
import uniffi.sona_uniffi_bind.FfiLocalAsrBatchResult
import uniffi.sona_uniffi_bind.FfiLocalAsrModelFiles
import uniffi.sona_uniffi_bind.FfiSpeakerProcessingConfig
import uniffi.sona_uniffi_bind.transcribeLocalAsrBatch

class UniffiLocalBatchTranscriptionAdapter internal constructor(
    private val appDataDir: String,
    private val onSpeakerWarning: (String) -> Unit,
    private val transcribe: suspend (FfiLocalAsrBatchRequest) -> FfiLocalAsrBatchResult,
) : LocalBatchTranscriptionPort {
    constructor(
        appDataDir: String = "",
        onSpeakerWarning: (String) -> Unit = {},
    ) : this(
        appDataDir = appDataDir,
        onSpeakerWarning = onSpeakerWarning,
        transcribe = ::transcribeLocalAsrBatch,
    )

    override suspend fun transcribe(
        request: LocalBatchTranscriptionRequest,
    ): LocalBatchTranscriptionResult {
        val config = request.config
        val result = transcribe(
            FfiLocalAsrBatchRequest(
                audioPath = request.audioPath,
                modelPath = config.modelPath,
                numThreads = config.numThreads,
                modelType = config.modelType,
                punctuationModel = config.punctuationModel,
                vadModel = config.vadModel,
                vadBuffer = config.vadBuffer,
                files = config.fileConfig?.toUniffi(),
                language = request.language,
                enableItn = request.enableItn,
                hotwords = config.hotwords,
                gpuAcceleration = config.gpuAcceleration,
                speakerProcessing = request.speakerProcessing?.toFfi(appDataDir),
            ),
        )
        result.speakerWarning?.takeIf { it.isNotBlank() }?.let { warning ->
            try {
                onSpeakerWarning(warning)
            } catch (_: Exception) {
                // Warning callback must not discard a completed transcription.
            }
        }
        return LocalBatchTranscriptionResult(result.segments.map { it.toApplication() })
    }
}

internal fun SpeakerProcessingRequest.toFfi(appDataDir: String): FfiSpeakerProcessingConfig =
    FfiSpeakerProcessingConfig(
        speakerSegmentationModelPath = segmentationModelPath?.takeIf { it.isNotBlank() },
        speakerEmbeddingModelPath = embeddingModelPath?.takeIf { it.isNotBlank() },
        sensitivity = sensitivity.configValue,
        appDataDir = appDataDir.takeIf { it.isNotBlank() },
        projectId = projectId?.takeIf { it.isNotBlank() },
    )

private fun LocalSherpaModelFiles.toUniffi() = FfiLocalAsrModelFiles(
    encoder = encoder,
    decoder = decoder,
    model = model,
    joiner = joiner,
    tokens = tokens,
    convFrontend = convFrontend,
    encoderAdaptor = encoderAdaptor,
    llm = llm,
    embedding = embedding,
    tokenizer = tokenizer,
    mmproj = mmproj,
    preprocessor = preprocessor,
    uncachedDecoder = uncachedDecoder,
    cachedDecoder = cachedDecoder,
    mergedDecoder = mergedDecoder,
)
