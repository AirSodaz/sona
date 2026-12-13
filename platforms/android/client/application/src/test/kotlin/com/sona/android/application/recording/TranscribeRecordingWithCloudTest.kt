package com.sona.android.application.recording

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

class TranscribeRecordingWithCloudTest {
    @Test
    fun `a saved recording keeps its duration and only replaces the transcript`() = runTest {
        val calls = mutableListOf<String>()
        val history = RecordingFakes.FakeRecordingHistory(calls)
        val segments = listOf(segment("cloud-1"))
        val transcribe = TranscribeRecordingWithCloud(
            credentials = { activeCredential() },
            transcription = { result(segments) },
            history = history,
        )

        val outcome = transcribe(request())

        assertEquals(
            CloudTranscriptionOutcome.Completed(
                historyId = "history-1",
                providerId = OnlineAsrProviderIds.GROQ_WHISPER,
                segments = segments,
            ),
            outcome,
        )
        assertEquals(listOf("history.retranscribe"), calls)
        assertEquals(listOf(segments), history.checkpointRequests)
    }

    @Test
    fun `a draft is completed with the reported audio duration`() = runTest {
        val calls = mutableListOf<String>()
        val history = RecordingFakes.FakeRecordingHistory(calls)
        val segments = listOf(segment("cloud-1"))
        val transcribe = TranscribeRecordingWithCloud(
            credentials = { activeCredential() },
            transcription = { result(segments, audioDurationMillis = 4_200.6) },
            history = history,
        )

        transcribe(request(isDraft = true))

        assertEquals(listOf("history.complete"), calls)
        assertEquals(
            CompleteLiveDraftRequest(
                historyId = "history-1",
                segments = segments,
                durationMillis = 4_201,
            ),
            history.completedRequest,
        )
    }

    @Test
    fun `a non-finite duration completes a draft at zero instead of failing`() = runTest {
        val history = RecordingFakes.FakeRecordingHistory(mutableListOf())
        val transcribe = TranscribeRecordingWithCloud(
            credentials = { activeCredential() },
            transcription = { result(listOf(segment("cloud-1")), Double.NaN) },
            history = history,
        )

        transcribe(request(isDraft = true))

        assertEquals(0L, history.completedRequest?.durationMillis)
    }

    @Test
    fun `the request is forwarded with the active provider and language`() = runTest {
        var forwarded: OnlineBatchTranscriptionRequest? = null
        val transcribe = TranscribeRecordingWithCloud(
            credentials = {
                ActiveBatchCredential(
                    providerId = OnlineAsrProviderIds.MISTRAL_VOXTRAL,
                    credential = OnlineBatchCredential("temporary-secret"),
                )
            },
            transcription = { request ->
                forwarded = request
                result(listOf(segment("cloud-1")))
            },
            history = RecordingFakes.FakeRecordingHistory(mutableListOf()),
        )

        transcribe(request(audioPath = "relative-history-path.wav"))

        assertEquals(
            OnlineBatchTranscriptionRequest(
                audioPath = "/recordings/history-1.wav",
                providerId = OnlineAsrProviderIds.MISTRAL_VOXTRAL,
                credential = OnlineBatchCredential("temporary-secret"),
                language = "auto",
            ),
            forwarded,
        )
    }

    @Test
    fun `missing audio is rejected before any credential is resolved`() = runTest {
        val calls = mutableListOf<String>()
        val transcribe = TranscribeRecordingWithCloud(
            credentials = { throw AssertionError("must not resolve a credential") },
            transcription = { throw AssertionError("must not transcribe") },
            history = RecordingFakes.FakeRecordingHistory(calls),
        )

        val missing = TranscribeRecordingWithCloud(
            credentials = { error("must not resolve a credential") },
            transcription = { error("must not transcribe") },
            history = RecordingFakes.FakeRecordingHistory(calls).apply { retainedAudio = null },
        )
        assertEquals(failed(CloudTranscriptionFailure.MISSING_AUDIO), missing(request()))
        val missingFlag = transcribe(request(audioAvailable = false))
        val blankPath = transcribe(request(audioPath = "  "))

        assertEquals(failed(CloudTranscriptionFailure.MISSING_AUDIO), missingFlag)
        assertEquals(failed(CloudTranscriptionFailure.MISSING_AUDIO), blankPath)
        assertEquals(emptyList<String>(), calls)
    }

    @Test
    fun `an absent blank or failing credential never reaches the provider`() = runTest {
        val calls = mutableListOf<String>()
        val resolvers = listOf<BatchCredentialResolverPort>(
            BatchCredentialResolverPort { null },
            BatchCredentialResolverPort {
                ActiveBatchCredential(
                    providerId = OnlineAsrProviderIds.GROQ_WHISPER,
                    credential = OnlineBatchCredential("   "),
                )
            },
            BatchCredentialResolverPort { throw IllegalStateException("keystore detail") },
        )

        resolvers.forEach { credentials ->
            val transcribe = TranscribeRecordingWithCloud(
                credentials = credentials,
                transcription = { throw AssertionError("must not transcribe") },
                history = RecordingFakes.FakeRecordingHistory(calls),
            )

            assertEquals(failed(CloudTranscriptionFailure.MISSING_CREDENTIAL), transcribe(request()))
        }
        assertEquals(emptyList<String>(), calls)
    }

    @Test
    fun `a provider failure is categorized and leaves history untouched`() = runTest {
        val calls = mutableListOf<String>()
        val transcribe = TranscribeRecordingWithCloud(
            credentials = { activeCredential() },
            transcription = { throw IllegalStateException("Bearer sk-live-secret") },
            history = RecordingFakes.FakeRecordingHistory(calls),
        )

        val outcome = transcribe(request())

        assertEquals(failed(CloudTranscriptionFailure.TRANSCRIPTION_FAILED), outcome)
        assertEquals(emptyList<String>(), calls)
        assertFalse(outcome.toString().contains("sk-live-secret"))
    }

    @Test
    fun `an empty cloud result never overwrites a stored transcript`() = runTest {
        val calls = mutableListOf<String>()
        val transcribe = TranscribeRecordingWithCloud(
            credentials = { activeCredential() },
            transcription = { result(emptyList()) },
            history = RecordingFakes.FakeRecordingHistory(calls),
        )

        val saved = transcribe(request())
        val draft = transcribe(request(isDraft = true))

        assertEquals(failed(CloudTranscriptionFailure.EMPTY_TRANSCRIPT), saved)
        assertEquals(failed(CloudTranscriptionFailure.EMPTY_TRANSCRIPT), draft)
        assertEquals(emptyList<String>(), calls)
    }

    @Test
    fun `a persistence failure is reported without a completed outcome`() = runTest {
        val history = RecordingFakes.FakeRecordingHistory(mutableListOf()).apply {
            checkpointFailuresRemaining = 1
        }
        val transcribe = TranscribeRecordingWithCloud(
            credentials = { activeCredential() },
            transcription = { result(listOf(segment("cloud-1"))) },
            history = history,
        )

        assertEquals(failed(CloudTranscriptionFailure.PERSISTENCE_FAILED), transcribe(request()))
    }

    @Test
    fun `cancellation propagates instead of becoming a failure outcome`() {
        val cancellation = CancellationException("cancelled")
        val transcribe = TranscribeRecordingWithCloud(
            credentials = { activeCredential() },
            transcription = { throw cancellation },
            history = RecordingFakes.FakeRecordingHistory(mutableListOf()),
        )

        val thrown = assertThrows(CancellationException::class.java) {
            runBlocking { transcribe(request()) }
        }

        assertEquals(cancellation, thrown)
        assertNull(thrown.cause)
    }

    @Test
    fun `a blank history id is a programming error`() {
        val transcribe = TranscribeRecordingWithCloud(
            credentials = { activeCredential() },
            transcription = { result(listOf(segment("cloud-1"))) },
            history = RecordingFakes.FakeRecordingHistory(mutableListOf()),
        )

        assertThrows(IllegalArgumentException::class.java) {
            runBlocking { transcribe(request(historyId = " ")) }
        }
    }

    @Test
    fun `configured online batch selection overrides active credential provider and forwards modelId`() = runTest {
        var forwarded: OnlineBatchTranscriptionRequest? = null
        val requestedProviders = mutableListOf<String>()
        val credentials = object : BatchCredentialResolverPort {
            override suspend fun loadActive(): ActiveBatchCredential =
                throw AssertionError("must prefer explicit online batchSelection over loadActive()")

            override suspend fun load(providerId: String): OnlineBatchCredential {
                requestedProviders += providerId
                return OnlineBatchCredential("groq-secret")
            }
        }
        val onlineConfigs = object : OnlineAsrConfigPort {
            override val configsByProvider: Flow<Map<String, OnlineAsrProviderConfig>> =
                MutableStateFlow(emptyMap())

            override suspend fun loadAll(): Map<String, OnlineAsrProviderConfig> = mapOf(
                OnlineAsrProviderIds.GROQ_WHISPER to OnlineAsrProviderConfig(
                    batchEndpoint = "https://proxy.example/audio/transcriptions",
                ),
            )

            override suspend fun updateProviderConfig(
                providerId: String,
                transform: (OnlineAsrProviderConfig) -> OnlineAsrProviderConfig,
            ) = Unit

            override suspend fun refreshFromStore() = Unit
        }
        val recognitionSettings = FakeRecognitionSettingsPort(
            RecognitionSettings(
                batchSelection = AsrModelSelection.Online(
                    providerId = OnlineAsrProviderIds.GROQ_WHISPER,
                    modelId = "whisper-large-v3",
                ),
            ),
        )
        val transcribe = TranscribeRecordingWithCloud(
            credentials = credentials,
            transcription = { request ->
                forwarded = request
                result(listOf(segment("cloud-1")))
            },
            history = RecordingFakes.FakeRecordingHistory(mutableListOf()),
            onlineConfigs = onlineConfigs,
            recognitionSettings = recognitionSettings,
        )

        val outcome = transcribe(request())

        assertEquals(listOf(OnlineAsrProviderIds.GROQ_WHISPER), requestedProviders)
        assertEquals(
            OnlineBatchTranscriptionRequest(
                audioPath = "/recordings/history-1.wav",
                providerId = OnlineAsrProviderIds.GROQ_WHISPER,
                credential = OnlineBatchCredential("groq-secret"),
                language = "auto",
                config = OnlineAsrProviderConfig(
                    model = "whisper-large-v3",
                    batchEndpoint = "https://proxy.example/audio/transcriptions",
                ),
            ),
            forwarded,
        )
        assertEquals(
            CloudTranscriptionOutcome.Completed(
                historyId = "history-1",
                providerId = OnlineAsrProviderIds.GROQ_WHISPER,
                segments = listOf(segment("cloud-1")),
            ),
            outcome,
        )
    }

    @Test
    fun `falls back to active credential when batch selection is local`() = runTest {
        var forwarded: OnlineBatchTranscriptionRequest? = null
        val transcribe = TranscribeRecordingWithCloud(
            credentials = { activeCredential() },
            transcription = { request ->
                forwarded = request
                result(listOf(segment("cloud-1")))
            },
            history = RecordingFakes.FakeRecordingHistory(mutableListOf()),
            recognitionSettings = FakeRecognitionSettingsPort(
                RecognitionSettings(
                    batchSelection = AsrModelSelection.Local("local-sherpa-1"),
                ),
            ),
        )

        transcribe(request())

        assertEquals(OnlineAsrProviderIds.GROQ_WHISPER, forwarded?.providerId)
    }

    @Test
    fun `config load cancellation propagates instead of falling back to defaults`() {
        val cancellation = CancellationException("cancelled config load")
        val onlineConfigs = object : OnlineAsrConfigPort {
            override val configsByProvider: Flow<Map<String, OnlineAsrProviderConfig>> =
                MutableStateFlow(emptyMap())

            override suspend fun loadAll(): Map<String, OnlineAsrProviderConfig> = throw cancellation

            override suspend fun updateProviderConfig(
                providerId: String,
                transform: (OnlineAsrProviderConfig) -> OnlineAsrProviderConfig,
            ) = Unit

            override suspend fun refreshFromStore() = Unit
        }
        val transcribe = TranscribeRecordingWithCloud(
            credentials = { activeCredential() },
            transcription = { throw AssertionError("must not transcribe after cancellation") },
            history = RecordingFakes.FakeRecordingHistory(mutableListOf()),
            onlineConfigs = onlineConfigs,
        )

        val thrown = assertThrows(CancellationException::class.java) {
            runBlocking { transcribe(request()) }
        }

        assertEquals(cancellation, thrown)
    }

    private class FakeRecognitionSettingsPort(
        private val current: RecognitionSettings,
    ) : RecognitionSettingsPort {
        override val settings: Flow<RecognitionSettings> = MutableStateFlow(current)
        override suspend fun load(): RecognitionSettings = current
        override suspend fun selectModel(slot: AsrSelectionSlot, selection: AsrModelSelection?) = Unit
        override suspend fun downloadLocalModel(
            model: LocalAsrCatalogModel,
            progress: LocalAsrDownloadProgressListener,
        ): LocalAsrModel = throw UnsupportedOperationException()
        override suspend fun validateLocalModel(modelId: String): LocalAsrModelValidation =
            throw UnsupportedOperationException()
        override suspend fun deleteLocalModel(modelId: String) = Unit
    }

    private fun request(
        historyId: String = "history-1",
        audioPath: String = "/recordings/history-1.wav",
        audioAvailable: Boolean = true,
        isDraft: Boolean = false,
    ) = CloudTranscriptionRequest(
        historyId = historyId,
        audioPath = audioPath,
        audioAvailable = audioAvailable,
        isDraft = isDraft,
    )

    private fun failed(reason: CloudTranscriptionFailure) =
        CloudTranscriptionOutcome.Failed(historyId = "history-1", reason = reason)

    private fun activeCredential() = ActiveBatchCredential(
        providerId = OnlineAsrProviderIds.GROQ_WHISPER,
        credential = OnlineBatchCredential("temporary-secret"),
    )

    private fun result(
        segments: List<TranscriptSegment>,
        audioDurationMillis: Double = 1_000.0,
    ) = OnlineBatchTranscriptionResult(
        segments = segments,
        audioDurationMillis = audioDurationMillis,
        bufferedSamples = 16_000uL,
        stage = "batch_complete",
    )

    private fun segment(id: String) = TranscriptSegment(
        id = id,
        text = "Hello",
        startSeconds = 0.0,
        endSeconds = 1.0,
        isFinal = true,
    )
}
