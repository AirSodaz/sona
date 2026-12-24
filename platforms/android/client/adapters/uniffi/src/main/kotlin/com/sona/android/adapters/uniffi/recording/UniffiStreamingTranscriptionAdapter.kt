package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.Pcm16Frame
import com.sona.android.application.recording.StreamingEngineConfig
import com.sona.android.application.recording.StreamingTranscriptionEvent
import com.sona.android.application.recording.StreamingTranscriptionPort
import com.sona.android.application.recording.StreamingTranscriptionRequest
import com.sona.android.application.recording.StreamingTranscriptionSession
import com.sona.android.application.speaker.SpeakerProfilePort
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.receiveAsFlow
import uniffi.sona_uniffi_bind.FfiAsrInferenceMetric
import uniffi.sona_uniffi_bind.FfiAsrModelLoadMetric
import uniffi.sona_uniffi_bind.FfiAsrStreamingErrorEvent
import uniffi.sona_uniffi_bind.FfiAsrStreamingObserver
import uniffi.sona_uniffi_bind.FfiAsrTranscriptUpdateEvent

class UniffiStreamingTranscriptionAdapter internal constructor(
    private val bindings: UniffiStreamingBindings,
    private val speakerProfiles: SpeakerProfilePort? = null,
) : StreamingTranscriptionPort {
    constructor(
        speakerProfiles: SpeakerProfilePort? = null,
    ) : this(
        bindings = GeneratedUniffiStreamingBindings,
        speakerProfiles = speakerProfiles,
    )

    override suspend fun open(
        request: StreamingTranscriptionRequest,
    ): StreamingTranscriptionSession {
        val requestJson = when (val engine = request.engine) {
            is StreamingEngineConfig.Online -> {
                val providerRequest = bindings.resolveProviderRequest(
                    providerId = engine.profile.providerId,
                    profileId = engine.profile.profileId,
                    configJson = buildStreamingConfigJson(engine),
                )
                buildOnlineStreamingRequestJson(request, providerRequest)
            }
            is StreamingEngineConfig.LocalSherpa -> {
                val profiles = if (request.speakerProcessing != null && speakerProfiles != null) {
                    try {
                        speakerProfiles.load()
                    } catch (error: CancellationException) {
                        throw error
                    } catch (_: Exception) {
                        emptyList()
                    }
                } else {
                    emptyList()
                }
                buildLocalStreamingRequestJson(request, engine, profiles)
            }
        }
        val events = Channel<StreamingTranscriptionEvent>(Channel.UNLIMITED)
        val observer = StreamingObserver(request.recordingId, events)
        val handle = try {
            bindings.createSession(request.recordingId, requestJson, observer)
        } catch (error: Throwable) {
            events.close()
            throw error
        }
        return UniffiStreamingTranscriptionSession(handle, events)
    }
}
private class UniffiStreamingTranscriptionSession(
    private val handle: UniffiStreamingSessionHandle,
    private val eventChannel: Channel<StreamingTranscriptionEvent>,
) : StreamingTranscriptionSession {
    private val stopped = AtomicBoolean()
    private val closed = AtomicBoolean()
    private var nextSequence = 0uL
    private var nextSample = 0uL

    override val events: Flow<StreamingTranscriptionEvent> = eventChannel.receiveAsFlow()

    override suspend fun start() {
        check(!closed.get()) { "Streaming transcription session is closed." }
        handle.start()
    }

    override suspend fun feed(frame: Pcm16Frame) {
        check(!closed.get()) { "Streaming transcription session is closed." }
        require(frame.bytes.size % 2 == 0) { "PCM16 frame must contain complete samples." }
        handle.feedPcm16Frame(nextSequence, nextSample, frame.bytes)
        nextSequence += 1u
        nextSample += (frame.bytes.size / 2).toULong()
    }

    override suspend fun flush() {
        check(!closed.get()) { "Streaming transcription session is closed." }
        handle.flush()
    }

    override suspend fun stop() {
        if (!stopped.compareAndSet(false, true)) {
            eventChannel.close()
            return
        }
        try {
            handle.stop()
        } finally {
            eventChannel.close()
        }
    }

    override fun close() {
        stopped.set(true)
        eventChannel.close()
        if (closed.compareAndSet(false, true)) {
            handle.close()
        }
    }
}

private class StreamingObserver(
    private val recordingId: String,
    private val events: Channel<StreamingTranscriptionEvent>,
) : FfiAsrStreamingObserver {
    private val terminal = AtomicBoolean()

    override fun onTranscriptUpdate(event: FfiAsrTranscriptUpdateEvent) {
        if (event.instanceId != recordingId) {
            fail(
                code = "UNEXPECTED_STREAM_INSTANCE",
                message = "Streaming callback instance did not match the active recording.",
            )
            return
        }
        val update = try {
            event.update.toApplication()
        } catch (_: Exception) {
            fail(
                code = "INVALID_STREAM_EVENT",
                message = "Streaming callback payload was invalid.",
            )
            return
        }
        if (!terminal.get()) {
            events.trySend(StreamingTranscriptionEvent.Transcript(update))
        }
    }

    override fun onModelLoad(metric: FfiAsrModelLoadMetric) = Unit

    override fun onLiveInference(metric: FfiAsrInferenceMetric) = Unit

    override fun onStreamingError(event: FfiAsrStreamingErrorEvent) {
        if (event.instanceId != recordingId) {
            fail(
                code = "UNEXPECTED_STREAM_INSTANCE",
                message = "Streaming callback instance did not match the active recording.",
            )
        } else {
            fail(event.code, event.message)
        }
    }

    private fun fail(code: String, message: String) {
        if (terminal.compareAndSet(false, true)) {
            events.trySend(StreamingTranscriptionEvent.Failure(code, message))
            events.close()
        }
    }
}
