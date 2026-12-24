package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.OnlineBatchCredential
import uniffi.sona_uniffi_bind.FfiOnlineAsrApiKey
import uniffi.sona_uniffi_bind.FfiOnlineAsrDynamicBatchRequest
import uniffi.sona_uniffi_bind.FfiSpeakerProcessingConfig
import uniffi.sona_uniffi_bind.FfiTranscriptSegment
import uniffi.sona_uniffi_bind.transcribeOnlineAsrBatchWithConfig

internal data class UniffiOnlineBatchRequest(
    val audioPath: String,
    val providerId: String,
    val configJson: String,
    val credential: OnlineBatchCredential,
    val language: String,
    val enableItn: Boolean = false,
    val hotwords: String? = null,
    val speakerProcessing: FfiSpeakerProcessingConfig? = null,
)

internal data class UniffiOnlineBatchResult(
    val segments: List<FfiTranscriptSegment>,
    val audioDurationMillis: Double,
    val bufferedSamples: ULong,
    val stage: String,
    val speakerWarning: String? = null,
)

internal fun interface UniffiOnlineBatchBindings {
    suspend fun transcribe(request: UniffiOnlineBatchRequest): UniffiOnlineBatchResult
}

internal object GeneratedUniffiOnlineBatchBindings : UniffiOnlineBatchBindings {
    override suspend fun transcribe(request: UniffiOnlineBatchRequest): UniffiOnlineBatchResult {
        val apiKey = FfiOnlineAsrApiKey(request.credential.apiKey)
        return try {
            transcribeOnlineAsrBatchWithConfig(
                FfiOnlineAsrDynamicBatchRequest(
                    audioPath = request.audioPath,
                    providerId = request.providerId,
                    configJson = request.configJson,
                    apiKey = apiKey,
                    language = request.language,
                    enableItn = request.enableItn,
                    hotwords = request.hotwords,
                    speakerProcessing = request.speakerProcessing,
                ),
            ).let { result ->
                UniffiOnlineBatchResult(
                    segments = result.segments,
                    audioDurationMillis = result.audioDurationMs,
                    bufferedSamples = result.bufferedSamples,
                    stage = result.stage,
                    speakerWarning = result.speakerWarning,
                )
            }
        } finally {
            apiKey.close()
        }
    }
}
