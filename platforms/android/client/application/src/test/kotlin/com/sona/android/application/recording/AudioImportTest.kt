package com.sona.android.application.recording

import com.sona.android.application.library.CommitTranscriptEditResult
import com.sona.android.application.library.HistoryItem
import com.sona.android.application.library.HistoryItemKind
import com.sona.android.application.library.HistoryItemStatus
import com.sona.android.application.library.HistoryMediaSource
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
    fun `batch retranscription uses selected engine and options while rechecking each recording`() = runTest {
        val model = localModel("local")
        val original = RecognitionSettings(
            batchSelection = AsrModelSelection.Local(model.id), installedModels = listOf(model),
        )
        val settings = FakeRecognitionSettings(original)
        val jobs = FakeJobs().apply { rejectId = "job-2" }
        var next = 0
        val scheduler = ScheduleAudioRetranscription(
            ScheduleAudioImport(settings, FakeBatchSettings(), RecordingIdPort { "job-${++next}" }, jobs),
        )
        fun recording(id: String, project: String? = null) = HistoryItem(
            id, "Title $id", 0L, 100L, "", HistoryItemStatus.COMPLETE, HistoryItemKind.RECORDING,
            projectId = project, audioPath = "recordings/$id.wav", audioAvailable = true,
        )
        val items = listOf(
            recording("a", "one"), recording("rejected"), recording("b", "two"), recording("busy"),
            recording("moved"), recording("changed"), recording("started"), recording("gone"),
            recording("draft").copy(status = HistoryItemStatus.DRAFT),
            recording("trash").copy(deletedAtEpochMillis = 1L), recording("silent").copy(audioAvailable = false),
        ).associateBy(HistoryItem::historyId).toMutableMap()
        val plan = scheduler.preview({ items[it] }, items.keys + "missing", setOf("busy"))
        assertEquals(5, plan.skipped)
        assertEquals(AudioImportEngine.Local("local"), plan.engine)
        assertTrue(jobs.enqueued.isEmpty())
        val chosenEngine = AudioImportEngine.Online("groq-whisper", "whisper-large-v3")
        val chosenOptions = AudioTranscriptionOptions(language = "ja", enableItn = false, speakerDiarization = true)
        settings.settings.value = original.copy(batchSelection = null)
        items["moved"] = recording("moved", "other")
        items["changed"] = recording("changed").copy(audioPath = "different.wav")
        items.remove("gone")
        val result = scheduler.submit(
            plan,
            { items[it] },
            setOf("started"),
            mapOf("one" to "First", "two" to "Second"),
            selectedEngine = chosenEngine,
            options = chosenOptions,
        )
        assertEquals(RetranscriptionResult(queued = 2, skipped = 9, failed = 1), result)
        assertEquals(listOf("a", "b"), jobs.enqueued.map { (it.target as AudioImportTarget.ExistingRecording).historyId })
        assertEquals(listOf("one" to "First", "two" to "Second"), jobs.enqueued.map { it.projectId to it.projectName })
        assertTrue(jobs.enqueued.all { it.engine == chosenEngine && it.options == chosenOptions })
    }

    @Test
    fun `empty and blank results save audio only and retain the warning on recovery`() = runTest {
        val job = newJob(AudioImportEngine.Local("model-a"))
        for (segments in listOf(emptyList(), listOf(segment("   ")))) {
            val fixture = Fixture().apply { localResult = segments }
            val expected = RunAudioImportOutcome.Completed("import-1", true)
            assertEquals(expected, fixture.run(job, allowWarning = false))
            assertTrue(fixture.history.saved.single().segments.isEmpty())
            fixture.history.existing = true
            assertEquals(expected, fixture.run(job, allowWarning = false))
            assertEquals(1, fixture.localRequests.size)
        }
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
    fun `online retranscription sets typed speakerDiarization instead of extraFields string`() = runTest {
        val fixture = Fixture()
        fixture.onlineResult = listOf(segment("cloud"))

        val outcome = fixture.run(
            job = AudioImportJob(
                id = "import-diar",
                target = AudioImportTarget.NewImport(AudioImportSource("content://audio/1")),
                engine = AudioImportEngine.Online(OnlineAsrProviderIds.GROQ_WHISPER),
                options = AudioTranscriptionOptions(
                    language = "en",
                    enableItn = false,
                    speakerDiarization = false,
                ),
            ),
            allowWarning = false,
        )

        assertEquals(RunAudioImportOutcome.Completed("import-diar", false), outcome)
        val request = fixture.onlineRequests.single()
        assertEquals("en", request.language)
        assertEquals(false, request.enableItn)
        assertEquals(false, request.config.speakerDiarization)
        assertEquals(false, request.config.extraFields.containsKey("speakerDiarization"))
    }

    @Test
    fun `retranscription model options preserve explicit model id when only one non-default model is added`() {
        val provider = OnlineAsrProviderDescriptor(
            id = "deepgram",
            profileId = "deepgram",
            supportsStreaming = false,
            supportsBatch = true,
            models = listOf(
                OnlineAsrSupportedModel(
                    id = "nova-2",
                    name = "Nova 2",
                    supportedModes = setOf(AsrMode.BATCH),
                    isDefault = true,
                ),
                OnlineAsrSupportedModel(
                    id = "nova-3",
                    name = "Nova 3",
                    supportedModes = setOf(AsrMode.BATCH),
                    isDefault = false,
                ),
            ),
        )
        val options = buildRetranscriptionModelOptions(
            settings = RecognitionSettings(
                batchSelection = AsrModelSelection.Online("deepgram", "nova-3"),
            ),
            credentials = BatchCredentialConfiguration(
                configuredProviderIds = setOf("deepgram"),
            ),
            providers = listOf(provider),
            configsByProvider = mapOf(
                "deepgram" to OnlineAsrProviderConfig(addedModels = listOf("nova-3")),
            ),
        )
        val single = options.single()
        assertEquals("online::deepgram::nova-3", single.key)
        assertEquals(AudioImportEngine.Online("deepgram", "nova-3"), single.engine)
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
        fixture.history.baseline = listOf(segment("already saved"))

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
                audioPath = "history-relative.wav",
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
        assertEquals("/recordings/history-1.wav", fixture.onlineRequests.single().audioPath)
        fixture.history.retainedAudio = null
        assertEquals(RunAudioImportOutcome.TerminalFailure(AudioImportFailure.INVALID_SOURCE), fixture.run(job, allowWarning = false))
        assertEquals(1, fixture.onlineRequests.size)
        fixture.history.retainedAudio = HistoryMediaSource("/recordings/history-1.wav")
        fixture.history.conflict = true
        assertEquals(RunAudioImportOutcome.TerminalFailure(AudioImportFailure.TRANSCRIPT_CONFLICT), fixture.run(job, allowWarning = false))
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

    @Test
    fun `schedule and run batch import enforce custom companions and intercept missing required companions`() = runTest {
        val model = LocalAsrModel(
            id = "paraformer",
            displayName = "Paraformer",
            config = LocalSherpaConfig(modelPath = "/models/paraformer", numThreads = 2, modelType = "paraformer"),
            rules = LocalAsrModelRules(requiresVad = true, requiresPunctuation = true),
        )
        val settings = FakeRecognitionSettings(
            RecognitionSettings(
                batchSelection = AsrModelSelection.Local(model.id),
                installedModels = listOf(model),
            ),
        )
        val companionConfig = MutableStateFlow(
            LocalCompanionConfig(
                batchVadModelPath = "silero-v5-vad",
                batchPunctuationModelPath = "punct-pcs-47lang-int8",
            ),
        )
        val companionSettings = object : CompanionSettingsPort {
            override val settings: Flow<LocalCompanionConfig> = companionConfig
            override suspend fun load(): LocalCompanionConfig = companionConfig.value
            override suspend fun update(transform: (LocalCompanionConfig) -> LocalCompanionConfig): LocalCompanionConfig {
                companionConfig.value = transform(companionConfig.value)
                return companionConfig.value
            }
        }
        val installedCompanions = mutableListOf(
            InstalledCompanionModel("silero-v5-vad", "Silero v5", CompanionModelKind.VAD, "/models/silero_vad_v5.onnx", 2048L),
        )
        val companionStorage = object : CompanionModelStoragePort {
            override suspend fun listInstalledModels() = installedCompanions.toList()
            override suspend fun downloadModel(
                modelId: String,
                mirrorPreferences: com.sona.android.application.settings.MirrorPreferences,
                cancelHandle: LocalAsrDownloadCancelHandle?,
                progress: LocalAsrDownloadProgressListener,
            ) = error("unused")
            override suspend fun validateModel(modelId: String) = true
            override suspend fun deleteModel(modelId: String) = Unit
        }

        // Missing required punctuation -> ScheduleAudioImport returns NeedsConfiguration
        val scheduler = ScheduleAudioImport(
            recognitionSettings = settings,
            batchCredentials = FakeBatchSettings(),
            recordingIds = RecordingIdPort { "import-comp" },
            jobs = FakeJobs(),
            companionSettings = companionSettings,
            companionModels = companionStorage,
        )
        assertEquals(
            ScheduleAudioImportOutcome.NeedsConfiguration,
            scheduler(AudioImportSource("content://audio/one")),
        )

        // Missing required punctuation at execution time -> TerminalFailure(CONFIGURATION)
        val fixture = Fixture(
            modelOverride = model,
            companionSettings = companionSettings,
            companionModels = companionStorage,
        )
        assertEquals(
            RunAudioImportOutcome.TerminalFailure(AudioImportFailure.CONFIGURATION),
            fixture.run(newJob(AudioImportEngine.Local("paraformer")), allowWarning = true),
        )
        assertTrue(fixture.localRequests.isEmpty())

        // Install custom punctuation -> scheduling and execution succeed with configured paths
        installedCompanions += InstalledCompanionModel(
            "punct-pcs-47lang-int8",
            "PunctCapSeg",
            CompanionModelKind.PUNCTUATION,
            "/models/punct-pcs-47lang-int8",
            57_000_000L,
        )
        assertEquals(
            ScheduleAudioImportOutcome.Scheduled("import-comp"),
            scheduler(AudioImportSource("content://audio/one")),
        )
        fixture.localResult = listOf(segment("punctuated"))
        assertEquals(
            RunAudioImportOutcome.Completed("import-1", false),
            fixture.run(newJob(AudioImportEngine.Local("paraformer")), allowWarning = false),
        )
        val sentConfig = fixture.localRequests.single().config
        assertEquals("/models/silero_vad_v5.onnx", sentConfig.vadModel)
        assertEquals("/models/punct-pcs-47lang-int8", sentConfig.punctuationModel)
    }

    private class Fixture(
        modelOverride: LocalAsrModel? = null,
        private val companionSettings: CompanionSettingsPort? = null,
        private val companionModels: CompanionModelStoragePort? = null,
    ) {
        val transcoder = FakeTranscoder()
        val history = FakeHistory()
        val localRequests = mutableListOf<LocalBatchTranscriptionRequest>()
        var localResult = emptyList<TranscriptSegment>()
        var localFailure: Throwable? = null
        val onlineRequests = mutableListOf<OnlineBatchTranscriptionRequest>()
        var onlineResult = emptyList<TranscriptSegment>()
        var onlineFailure: Throwable? = null
        private val model = modelOverride ?: localModel("model-a")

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
                companionSettings = companionSettings,
                companionModels = companionModels,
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
        var retainedAudio: HistoryMediaSource? = HistoryMediaSource("/recordings/history-1.wav")
        override suspend fun resolve(historyId: String) = retainedAudio
        override suspend fun loadTranscript(historyId: String) = baseline
        override suspend fun commitTranscriptChange(
            historyId: String,
            reason: TranscriptSnapshotReason,
            baseSegments: List<TranscriptSegment>,
            segments: List<TranscriptSegment>,
            snapshotLabel: String?,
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
        override suspend fun retryFailedImport(jobId: String) = false
        override suspend fun cancel(jobId: String) = Unit
    }

    private class FakeBatchSettings : BatchCredentialSettingsPort {
        override val configuration = MutableStateFlow(BatchCredentialConfiguration())
        override suspend fun selectProvider(providerId: String) = Unit
        override suspend fun save(providerId: String, credential: OnlineBatchCredential) = Unit
        override suspend fun clear(providerId: String) = Unit
    }

    private class FakeRecognitionSettings(
        value: RecognitionSettings,
    ) : RecognitionSettingsPort {
        override val settings = MutableStateFlow(value)
        var loads = 0
        override suspend fun load() = settings.value.also { loads++ }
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
