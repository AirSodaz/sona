package com.sona.android.application.recording

import com.sona.android.application.library.CommitTranscriptEditResult
import com.sona.android.application.library.TranscriptSnapshotReason
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AudioImportTest {
    @Test
    fun `batch import uses one configuration keeps order and continues past a staging failure`() = runTest {
        val model = localModel("local")
        val settings = FakeRecognitionSettings(RecognitionSettings(
            batchSelection = AsrModelSelection.Local(model.id), installedModels = listOf(model),
        ))
        val jobs = FakeJobs().apply { rejectId = "job-2" }
        var next = 0
        val scheduler = ScheduleAudioImport(settings, FakeBatchSettings(), RecordingIdPort { "job-${++next}" }, jobs)
        val outcomes = scheduler.scheduleAll(
            listOf("one", "two", "one", "three").map(::AudioImportSource), "project", "Meeting",
        )
        assertEquals(1, settings.loads)
        assertEquals(listOf(
            ScheduleAudioImportOutcome.Scheduled("job-1"), ScheduleAudioImportOutcome.Failed,
            ScheduleAudioImportOutcome.Scheduled("job-3"),
        ), outcomes)
        assertEquals(listOf("one", "three"), jobs.enqueued.map { (it.target as AudioImportTarget.NewImport).source.locator })
        assertTrue(jobs.enqueued.all { it.projectId == "project" && it.projectName == "Meeting" && it.engine == AudioImportEngine.Local("local") })
    }

    @Test
    fun `schedule snapshots selected local model`() = runTest {
        val model = localModel("model-a")
        val jobs = FakeJobs()
        val outcome = ScheduleAudioImport(
            recognitionSettings = FakeRecognitionSettings(
                RecognitionSettings(
                    batchSelection = AsrModelSelection.Local(model.id),
                    installedModels = listOf(model),
                ),
            ),
            batchCredentials = FakeBatchSettings(),
            recordingIds = RecordingIdPort { "import-1" },
            jobs = jobs,
        )(AudioImportSource("content://audio/one"))

        assertEquals(ScheduleAudioImportOutcome.Scheduled("import-1"), outcome)
        assertEquals(
            AudioImportJob(
                id = "import-1",
                target = AudioImportTarget.NewImport(AudioImportSource("content://audio/one")),
                engine = AudioImportEngine.Local("model-a"),
            ),
            jobs.enqueued.single(),
        )
    }

    @Test
    fun `online import uploads original and stores normalized wav`() = runTest {
        val fixture = Fixture()
        fixture.onlineResult = listOf(segment("cloud"))

        val outcome = fixture.run(
            job = newJob(AudioImportEngine.Online(OnlineAsrProviderIds.GROQ_WHISPER)),
            allowWarning = false,
        )

        assertEquals(RunAudioImportOutcome.Completed("import-1", false), outcome)
        assertEquals("/jobs/source.m4a", fixture.onlineRequests.single().audioPath)
        assertEquals("/jobs/normalized.wav", fixture.history.saved.single().normalizedWavPath)
        assertEquals(listOf(segment("cloud")), fixture.history.saved.single().segments)
        assertEquals(listOf("import-1"), fixture.transcoder.cleaned)
    }

    @Test
    fun `local import sends normalized wav through batch transcription`() = runTest {
        val fixture = Fixture()
        fixture.localResult = listOf(segment("local"))

        val outcome = fixture.run(
            job = newJob(AudioImportEngine.Local("model-a")),
            allowWarning = false,
        )

        assertEquals(RunAudioImportOutcome.Completed("import-1", false), outcome)
        assertEquals("/jobs/normalized.wav", fixture.localRequests.single().audioPath)
        assertEquals(listOf(segment("local")), fixture.history.saved.single().segments)
    }

    @Test
    fun `final transcription failure saves audio with warning`() = runTest {
        val fixture = Fixture()
        fixture.onlineFailure = IllegalStateException("provider detail")

        val outcome = fixture.run(
            job = newJob(AudioImportEngine.Online(OnlineAsrProviderIds.VOLCENGINE_DOUBAO)),
            allowWarning = true,
        )

        assertEquals(RunAudioImportOutcome.Completed("import-1", true), outcome)
        assertTrue(fixture.history.saved.single().segments.isEmpty())
        assertEquals(listOf("import-1"), fixture.transcoder.cleaned)
    }

    @Test
    fun `local batch failure retries before saving warning`() = runTest {
        val fixture = Fixture()
        fixture.localFailure = IllegalStateException("runtime")

        val retry = fixture.run(
            job = newJob(AudioImportEngine.Local("model-a")),
            allowWarning = false,
        )
        val exhausted = fixture.run(
            job = newJob(AudioImportEngine.Local("model-a")),
            allowWarning = true,
        )

        assertEquals(
            RunAudioImportOutcome.RetryableFailure(AudioImportFailure.TRANSCRIPTION),
            retry,
        )
        assertEquals(RunAudioImportOutcome.Completed("import-1", true), exhausted)
        assertTrue(fixture.history.saved.single().segments.isEmpty())
    }

    @Test
    fun `existing deterministic history completes without repeating import`() = runTest {
        val fixture = Fixture()
        fixture.history.existing = true

        val outcome = fixture.run(
            job = newJob(AudioImportEngine.Local("model-a")),
            allowWarning = false,
        )

        assertEquals(RunAudioImportOutcome.Completed("import-1", false), outcome)
        assertTrue(fixture.history.saved.isEmpty())
        assertEquals(listOf("import-1"), fixture.transcoder.cleaned)
    }

    @Test
    fun `terminal transcode failure cleans task files`() = runTest {
        val fixture = Fixture()
        fixture.transcoder.prepareFailure = AudioImportPortException(
            AudioImportFailure.UNSUPPORTED_AUDIO,
        )

        val outcome = fixture.run(
            job = newJob(AudioImportEngine.Local("model-a")),
            allowWarning = false,
        )

        assertEquals(
            RunAudioImportOutcome.TerminalFailure(AudioImportFailure.UNSUPPORTED_AUDIO),
            outcome,
        )
        assertEquals(listOf("import-1"), fixture.transcoder.cleaned)
    }

    @Test
    fun `retryable transcode failure preserves checkpoint until final attempt`() = runTest {
        val fixture = Fixture()
        fixture.transcoder.prepareFailure = AudioImportPortException(
            AudioImportFailure.INVALID_SOURCE,
            retryable = true,
        )

        val retry = fixture.run(
            job = newJob(AudioImportEngine.Local("model-a")),
            allowWarning = false,
        )
        val exhausted = fixture.run(
            job = newJob(AudioImportEngine.Local("model-a")),
            allowWarning = true,
        )

        assertEquals(
            RunAudioImportOutcome.RetryableFailure(AudioImportFailure.INVALID_SOURCE),
            retry,
        )
        assertEquals(
            RunAudioImportOutcome.RetryableFailure(AudioImportFailure.INVALID_SOURCE),
            exhausted,
        )
        assertEquals(listOf("import-1"), fixture.transcoder.cleaned)
    }

    @Test
    fun `history failure cleans files after retries are exhausted`() = runTest {
        val fixture = Fixture()
        fixture.history.saveFailure = IllegalStateException("database unavailable")

        val retry = fixture.run(
            job = newJob(AudioImportEngine.Local("model-a")),
            allowWarning = false,
        )
        val exhausted = fixture.run(
            job = newJob(AudioImportEngine.Local("model-a")),
            allowWarning = true,
        )

        assertEquals(
            RunAudioImportOutcome.RetryableFailure(AudioImportFailure.PERSISTENCE),
            retry,
        )
        assertEquals(
            RunAudioImportOutcome.TerminalFailure(AudioImportFailure.PERSISTENCE),
            exhausted,
        )
        assertEquals(listOf("import-1"), fixture.transcoder.cleaned)
    }

    @Test
    fun `cancellation during prepare cleans task files and propagates`() = runTest {
        val fixture = Fixture()
        fixture.transcoder.prepareFailure = CancellationException("cancelled")

        var cancelled = false
        try {
            fixture.run(
                job = newJob(AudioImportEngine.Local("model-a")),
                allowWarning = false,
            )
        } catch (_: CancellationException) {
            cancelled = true
        }

        assertTrue(cancelled)
        assertEquals(listOf("import-1"), fixture.transcoder.cleaned)
    }

    @Test
    fun `existing recording retranscription updates transcript without copying audio`() = runTest {
        val fixture = Fixture()
        fixture.history.baseline = listOf(segment("initial").copy(id = "old"), segment("second").copy(id = "old2"))
        fixture.onlineResult = listOf(segment("replacement"))
        val job = AudioImportJob(
            id = "retry-1",
            target = AudioImportTarget.ExistingRecording(
                historyId = "history-1",
                audioPath = "/history/audio.wav",
                displayName = "Meeting",
                durationMillis = 4_000,
            ),
            engine = AudioImportEngine.Online(OnlineAsrProviderIds.MISTRAL_VOXTRAL),
        )

        val outcome = fixture.run(job, allowWarning = false)

        assertEquals(RunAudioImportOutcome.Completed("history-1", false), outcome)
        assertTrue(fixture.history.saved.isEmpty())
        assertEquals("history-1", fixture.history.updated.single().first)
        assertEquals(listOf(segment("replacement")), fixture.history.updated.single().second)
        fixture.history.conflict = true
        assertEquals(RunAudioImportOutcome.TerminalFailure(AudioImportFailure.PERSISTENCE), fixture.run(job, allowWarning = false))
        assertEquals(1, fixture.history.updated.size)
        assertTrue(fixture.transcoder.cleaned.isEmpty())
    }

    @Test
    fun `new import preserves target displayName and forwards projectId`() = runTest {
        val fixture = Fixture()
        fixture.localResult = listOf(segment("ok"))
        val job = AudioImportJob(
            id = "import-proj",
            target = AudioImportTarget.NewImport(
                source = AudioImportSource("/recovery/import-proj/source.m4a"),
                displayName = "Board Meeting.m4a",
            ),
            engine = AudioImportEngine.Local("model-a"),
            projectId = "project-42",
        )

        val outcome = fixture.run(job, allowWarning = false)

        assertEquals(RunAudioImportOutcome.Completed("import-proj", false), outcome)
        val saved = fixture.history.saved.single()
        assertEquals("Board Meeting.m4a", saved.displayName)
        assertEquals("project-42", saved.projectId)
    }

    private class Fixture {
        val transcoder = FakeTranscoder()
        val history = FakeHistory()
        val localRequests = mutableListOf<LocalBatchTranscriptionRequest>()
        var localResult = emptyList<TranscriptSegment>()
        var localFailure: Throwable? = null
        val onlineRequests = mutableListOf<OnlineBatchTranscriptionRequest>()
        var onlineResult = emptyList<TranscriptSegment>()
        var onlineFailure: Throwable? = null
        private val model = localModel("model-a")

        suspend fun run(job: AudioImportJob, allowWarning: Boolean): RunAudioImportOutcome =
            RunAudioImport(
                transcoder = transcoder,
                recognitionSettings = FakeRecognitionSettings(
                    RecognitionSettings(
                        batchSelection = AsrModelSelection.Local(model.id),
                        installedModels = listOf(model),
                    ),
                ),
                batchCredentials = object : BatchCredentialResolverPort {
                    override suspend fun loadActive() = null
                    override suspend fun load(providerId: String) =
                        OnlineBatchCredential("secret")
                },
                localTranscription = LocalBatchTranscriptionPort { request ->
                    localRequests += request
                    localFailure?.let { throw it }
                    LocalBatchTranscriptionResult(localResult)
                },
                onlineTranscription = OnlineBatchTranscriptionPort { request ->
                    onlineRequests += request
                    onlineFailure?.let { throw it }
                    OnlineBatchTranscriptionResult(onlineResult, 1_000.0, 0u, "complete")
                },
                history = history,
            )(job, AudioImportProgressListener { _, _ -> }, allowWarning)
    }

    private class FakeTranscoder : AudioTranscoderPort {
        val cleaned = mutableListOf<String>()
        var prepareFailure: Throwable? = null

        override suspend fun prepare(
            jobId: String,
            source: AudioImportSource,
            progress: AudioImportProgressListener,
        ): PreparedImportedAudio {
            prepareFailure?.let { throw it }
            return PreparedImportedAudio(
                sourcePath = "/jobs/source.m4a",
                normalizedWavPath = "/jobs/normalized.wav",
                displayName = "Meeting.m4a",
                durationMillis = 1_000,
            )
        }

        override suspend fun cleanup(jobId: String) {
            cleaned += jobId
        }
    }

    private class FakeHistory : ImportedRecordingHistoryPort {
        val saved = mutableListOf<SaveImportedRecordingRequest>()
        val updated = mutableListOf<Pair<String, List<TranscriptSegment>>>()
        var existing = false
        var saveFailure: Throwable? = null

        override suspend fun contains(historyId: String) = existing

        override suspend fun saveImported(request: SaveImportedRecordingRequest): HistoryRecordingSummary {
            saveFailure?.let { throw it }
            saved += request
            return HistoryRecordingSummary(request.historyId)
        }

        var baseline = emptyList<TranscriptSegment>()
        var conflict = false
        override suspend fun loadTranscript(historyId: String) = baseline
        override suspend fun commitTranscriptChange(
            historyId: String,
            reason: TranscriptSnapshotReason,
            baseSegments: List<TranscriptSegment>,
            segments: List<TranscriptSegment>,
        ): CommitTranscriptEditResult {
            assertEquals(TranscriptSnapshotReason.RETRANSCRIBE, reason)
            assertEquals(baseline, baseSegments)
            if (conflict) return CommitTranscriptEditResult.Conflict(baseline)
            updated += historyId to segments
            return CommitTranscriptEditResult.Unchanged
        }
    }

    private class FakeJobs : AudioImportJobPort {
        override val state = flowOf<AudioImportJobState>(AudioImportJobState.Idle)
        val enqueued = mutableListOf<AudioImportJob>()
        var rejectId: String? = null
        override suspend fun enqueue(job: AudioImportJob) {
            check(job.id != rejectId)
            enqueued += job
        }
        override suspend fun cancel(jobId: String) = Unit
    }

    private class FakeBatchSettings : BatchCredentialSettingsPort {
        override val configuration = MutableStateFlow(BatchCredentialConfiguration())
        override suspend fun selectProvider(providerId: String) = Unit
        override suspend fun save(providerId: String, credential: OnlineBatchCredential) = Unit
        override suspend fun clear(providerId: String) = Unit
    }

    private class FakeRecognitionSettings(
        private val value: RecognitionSettings,
    ) : RecognitionSettingsPort {
        override val settings = MutableStateFlow(value)
        var loads = 0
        override suspend fun load() = value.also { loads++ }
        override suspend fun selectModel(slot: AsrSelectionSlot, selection: AsrModelSelection?) = Unit
        override suspend fun downloadLocalModel(
            model: LocalAsrCatalogModel,
            progress: LocalAsrDownloadProgressListener,
        ) = error("unused")
        override suspend fun validateLocalModel(modelId: String) = error("unused")
        override suspend fun deleteLocalModel(modelId: String) = Unit
    }
}

private fun newJob(engine: AudioImportEngine) = AudioImportJob(
    id = "import-1",
    target = AudioImportTarget.NewImport(AudioImportSource("content://audio/one")),
    engine = engine,
)

private fun localModel(id: String) = LocalAsrModel(
    id = id,
    displayName = id,
    config = LocalSherpaConfig(
        modelPath = "/models/$id",
        numThreads = 2,
        modelType = "sense_voice",
    ),
)

private fun segment(text: String) = TranscriptSegment(
    id = text,
    text = text,
    startSeconds = 0.0,
    endSeconds = 1.0,
    isFinal = true,
)
