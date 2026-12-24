package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.OnlineBatchTranscriptionPort
import com.sona.android.application.recording.OnlineBatchTranscriptionRequest
import com.sona.android.application.recording.OnlineBatchTranscriptionResult
import uniffi.sona_uniffi_bind.FfiTranscriptSegment

class UniffiOnlineBatchTranscriptionAdapter internal constructor(
    private val bindings: UniffiOnlineBatchBindings,
    private val appDataDir: String = "",
    private val onSpeakerWarning: (String) -> Unit = {},
) : OnlineBatchTranscriptionPort {
    constructor(
        appDataDir: String = "",
        onSpeakerWarning: (String) -> Unit = {},
    ) : this(
        bindings = GeneratedUniffiOnlineBatchBindings,
        appDataDir = appDataDir,
        onSpeakerWarning = onSpeakerWarning,
    )

    override suspend fun transcribe(
        request: OnlineBatchTranscriptionRequest,
    ): OnlineBatchTranscriptionResult {
        val result = bindings.transcribe(
            UniffiOnlineBatchRequest(
                audioPath = request.audioPath,
                providerId = request.providerId,
                configJson = onlineProviderConfigOverridesJson(request.config),
                credential = request.credential,
                language = request.language,
                enableItn = request.enableItn,
                hotwords = request.hotwords,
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
        return OnlineBatchTranscriptionResult(
            segments = result.segments.map(FfiTranscriptSegment::toApplication),
            audioDurationMillis = result.audioDurationMillis,
            bufferedSamples = result.bufferedSamples,
            stage = result.stage,
        )
    }
}
