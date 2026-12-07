package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.OnlineBatchTranscriptionPort
import com.sona.android.application.recording.OnlineBatchTranscriptionRequest
import com.sona.android.application.recording.OnlineBatchTranscriptionResult
import uniffi.sona_uniffi_bind.FfiTranscriptSegment

class UniffiOnlineBatchTranscriptionAdapter internal constructor(
    private val bindings: UniffiOnlineBatchBindings,
) : OnlineBatchTranscriptionPort {
    constructor() : this(GeneratedUniffiOnlineBatchBindings)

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
            ),
        )
        return OnlineBatchTranscriptionResult(
            segments = result.segments.map(FfiTranscriptSegment::toApplication),
            audioDurationMillis = result.audioDurationMillis,
            bufferedSamples = result.bufferedSamples,
            stage = result.stage,
        )
    }
}
