package com.sona.android.application.recording

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LiveRecordingCoordinatorTest {
    @Test
    fun `local engine starts without reading cloud credentials or provider metadata`() = runTest {
        val fakes = RecordingFakes()
        val localConfig = LocalSherpaConfig(
            modelPath = "/data/user/0/com.sona.android/files/models/sensevoice",
            numThreads = 2,
            modelType = "sensevoice",
            vadModel = "/data/user/0/com.sona.android/files/models/silero_vad.onnx",
            fileConfig = LocalSherpaModelFiles(model = "model.int8.onnx", tokens = "tokens.txt"),
        )
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
            recognitionSettings = {
                RecognitionSettings(
                    liveSelection = AsrModelSelection.Local("sensevoice"),
                    installedModels = listOf(LocalAsrModel("sensevoice", "SenseVoice", localConfig)),
                )
            },
        )

        coordinator.start(RecordingProject("project-a", "Meetings"))
        assertEquals("project-a", fakes.history.createdDraft?.projectId)

        val engine = fakes.transcription.openedRequests.single().engine
        assertEquals(StreamingEngineConfig.LocalSherpa(localConfig), engine)
        assertFalse(fakes.calls.contains("credential.load.volcengine-doubao"))
        assertFalse(fakes.calls.contains("provider.load"))
        coordinator.stop()
    }

    @Test
    fun `local engine without an installed model requests configuration before allocating resources`() =
        runTest {
            val fakes = RecordingFakes()
            val coordinator = LiveRecordingCoordinator(
                credentialResolver = fakes.credentialResolver,
                providerCatalog = fakes.providerCatalog,
                microphoneCapture = fakes.microphone,
                streamingTranscription = fakes.transcription,
                history = fakes.history,
                monotonicClock = fakes.monotonicClock,
                recordingIds = fakes.recordingIds,
                scope = backgroundScope,
                recognitionSettings = {
                    RecognitionSettings(liveSelection = AsrModelSelection.Local("missing"))
                },
            )

            coordinator.start()

            assertEquals(LiveRecordingState.NeedsConfiguration, coordinator.state.value)
            assertEquals(emptyList<String>(), fakes.calls)
        }

    @Test
    fun `local engine intercepts missing required companions and applies custom live companions`() = runTest {
        val fakes = RecordingFakes()
        val baseConfig = LocalSherpaConfig(
            modelPath = "/data/models/paraformer",
            numThreads = 2,
            modelType = "paraformer",
        )
        val model = LocalAsrModel(
            id = "paraformer",
            displayName = "Paraformer",
            config = baseConfig,
            rules = LocalAsrModelRules(requiresVad = true, requiresPunctuation = true),
        )
        val companionConfig = kotlinx.coroutines.flow.MutableStateFlow(
            LocalCompanionConfig(
                liveVadModelPath = "silero-v5-vad",
                livePunctuationModelPath = "punct-pcs-47lang-int8",
            ),
        )
        val companionSettings = object : CompanionSettingsPort {
            override val settings = companionConfig
            override suspend fun load() = companionConfig.value
            override suspend fun update(transform: (LocalCompanionConfig) -> LocalCompanionConfig): LocalCompanionConfig {
                companionConfig.value = transform(companionConfig.value)
                return companionConfig.value
            }
        }
        val installedCompanions = mutableListOf(
            InstalledCompanionModel("silero-v5-vad", "Silero v5", CompanionModelKind.VAD, "/data/models/silero_vad_v5.onnx", 2048L),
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
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
            recognitionSettings = {
                RecognitionSettings(
                    liveSelection = AsrModelSelection.Local("paraformer"),
                    installedModels = listOf(model),
                )
            },
            companionSettings = companionSettings,
            companionModels = companionStorage,
        )

        // Missing punctuation intercepts before opening draft or microphone
        coordinator.start()
        val failed = coordinator.state.value as LiveRecordingState.Failed
        assertEquals(RecordingFailureCategory.INVALID_CONFIGURATION, failed.failure.category)
        assertTrue(failed.failure.message.contains("punctuation", ignoreCase = true))
        assertTrue(fakes.calls.isEmpty())

        // Install punctuation -> starts with custom live paths
        installedCompanions += InstalledCompanionModel(
            "punct-pcs-47lang-int8",
            "PunctCapSeg",
            CompanionModelKind.PUNCTUATION,
            "/data/models/punct-pcs-47lang-int8",
            57_000_000L,
        )
        coordinator.start()
        val engine = fakes.transcription.openedRequests.single().engine as StreamingEngineConfig.LocalSherpa
        assertEquals("/data/models/silero_vad_v5.onnx", engine.config.vadModel)
        assertEquals("/data/models/punct-pcs-47lang-int8", engine.config.punctuationModel)
        coordinator.stop()
    }

    @Test
    fun `transcript buffered before microphone start appears in initial recording state`() = runTest {
        val fakes = RecordingFakes()
        fakes.transcription.emit(transcriptEvent(id = "early", text = "already here"))
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )

        coordinator.start()

        val recording = coordinator.state.value as LiveRecordingState.Recording
        assertEquals(listOf("already here"), recording.segments.map(TranscriptSegment::text))
        coordinator.stop()
    }

    @Test
    fun `input failure before microphone start appears in initial recording state`() = runTest {
        val fakes = RecordingFakes()
        fakes.microphone.failEvents(IllegalStateException("early input detail"))
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )

        coordinator.start()

        val recording = coordinator.state.value as LiveRecordingState.Recording
        assertEquals(AudioInputStatus.MonitoringUnavailable, recording.inputStatus)
        coordinator.stop()
    }

    @Test
    fun `feed failure before microphone start appears as audio only in initial state`() = runTest {
        val fakes = RecordingFakes()
        fakes.transcription.successfulFeedsBeforeFailure = 0
        fakes.transcription.eventOnStop = transcriptEvent(id = "final", text = "last words")
        fakes.microphone.emitFrame(Pcm16Frame(byteArrayOf(1, 2)))
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )

        coordinator.start()

        val recording = coordinator.state.value as LiveRecordingState.Recording
        assertEquals(
            StreamingStatus.AudioOnly(
                RecordingFailure(
                    category = RecordingFailureCategory.STREAMING,
                    message = "Live transcription stopped; audio recording continues.",
                ),
            ),
            recording.streamingStatus,
        )
        coordinator.stop()

        assertEquals(
            listOf("last words"),
            fakes.history.completedRequest?.segments?.map(TranscriptSegment::text),
        )
    }

    @Test
    fun `stop during credential loading cancels startup cleanly without starting capture`() = runTest {
        val fakes = RecordingFakes()
        val loadStarted = CompletableDeferred<Unit>()
        val releaseLoad = CompletableDeferred<Unit>()
        fakes.credentialResolver.loadBarrier = loadStarted to releaseLoad
        val coordinator = createCoordinator(fakes, backgroundScope)

        val startJob = launch { coordinator.start() }
        runCurrent()
        loadStarted.await()
        val stopJob = launch { coordinator.stop() }
        startJob.join()
        stopJob.join()

        assertEquals(LiveRecordingState.Idle, coordinator.state.value)
        assertEquals(null, fakes.history.completedRequest)
        assertTrue(fakes.calls.none { it.startsWith("microphone.") })
    }

    @Test
    fun `owner scope cancellation saves and closes an active recording`() = runTest {
        val fakes = RecordingFakes()
        val ownerJob = SupervisorJob()
        val ownerScope = CoroutineScope(ownerJob + StandardTestDispatcher(testScheduler))
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = ownerScope,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "saved before cancel"))
        runCurrent()

        ownerJob.cancel()
        runCurrent()

        assertEquals(LiveRecordingState.Completed("live-1"), coordinator.state.value)
        assertEquals(1, fakes.calls.count { it == "history.complete" })
        assertEquals(1, fakes.calls.count { it == "asr.close" })
        assertEquals(1, fakes.calls.count { it == "microphone.close" })
    }

    @Test
    fun `microphone frame stream failure automatically saves with an audio warning`() = runTest {
        val fakes = RecordingFakes()
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "captured before failure"))
        runCurrent()

        fakes.microphone.failFrames(IllegalStateException("audio read detail"))
        runCurrent()

        assertEquals(
            LiveRecordingState.Completed(
                historyId = "live-1",
                warning = RecordingFailure(
                    category = RecordingFailureCategory.AUDIO,
                    message = "Recording saved after microphone capture stopped unexpectedly.",
                ),
            ),
            coordinator.state.value,
        )
        assertEquals(1, fakes.calls.count { it == "history.complete" })
        assertEquals(1, fakes.calls.count { it == "microphone.close" })
    }

    @Test
    fun `frame failure during shutdown is included in the completion warning`() = runTest {
        val fakes = RecordingFakes()
        fakes.microphone.frameFailureOnStop = IllegalStateException("shutdown read detail")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "captured before shutdown"))
        runCurrent()

        coordinator.stop()

        assertEquals(
            LiveRecordingState.Completed(
                historyId = "live-1",
                warning = RecordingFailure(
                    category = RecordingFailureCategory.AUDIO,
                    message = "Recording saved after microphone capture stopped unexpectedly.",
                ),
            ),
            coordinator.state.value,
        )
    }

    @Test
    fun `microphone stop failure does not replace an earlier frame warning`() = runTest {
        val fakes = RecordingFakes()
        fakes.microphone.stopFailure = IllegalStateException("stop detail")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "captured before read detail"))
        runCurrent()

        fakes.microphone.failFrames(IllegalStateException("read detail"))
        runCurrent()

        assertEquals(
            RecordingFailure(
                category = RecordingFailureCategory.AUDIO,
                message = "Recording saved after microphone capture stopped unexpectedly.",
            ),
            (coordinator.state.value as LiveRecordingState.Completed).warning,
        )
    }

    @Test
    fun `frame warning wins when capture fails while microphone stop is suspended`() = runTest {
        val fakes = RecordingFakes()
        val stopStarted = CompletableDeferred<Unit>()
        val releaseStop = CompletableDeferred<Unit>()
        fakes.microphone.stopBarrier = stopStarted to releaseStop
        fakes.microphone.stopFailure = IllegalStateException("stop detail")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "captured while stopping"))
        runCurrent()

        val stopJob = launch { coordinator.stop() }
        stopStarted.await()
        fakes.microphone.failFrames(IllegalStateException("read detail"))
        runCurrent()
        releaseStop.complete(Unit)
        stopJob.join()

        assertEquals(
            RecordingFailure(
                category = RecordingFailureCategory.AUDIO,
                message = "Recording saved after microphone capture stopped unexpectedly.",
            ),
            (coordinator.state.value as LiveRecordingState.Completed).warning,
        )
    }

    @Test
    fun `microphone close failure does not replace an earlier streaming warning`() = runTest {
        val fakes = RecordingFakes()
        fakes.transcription.flushFailure = IllegalStateException("flush detail")
        fakes.microphone.closeFailure = IllegalStateException("close detail")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "captured before flush error"))
        runCurrent()

        coordinator.stop()

        assertEquals(
            RecordingFailure(
                category = RecordingFailureCategory.STREAMING,
                message = "Recording saved, but the final transcript could not be confirmed.",
            ),
            (coordinator.state.value as LiveRecordingState.Completed).warning,
        )
    }

    @Test
    fun `microphone close failure clears the active session and reports a saved warning`() = runTest {
        val fakes = RecordingFakes()
        fakes.microphone.closeFailure = IllegalStateException("audio close detail")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "captured before close error"))
        runCurrent()

        coordinator.stop()
        coordinator.stop()

        assertEquals(
            LiveRecordingState.Completed(
                historyId = "live-1",
                warning = RecordingFailure(
                    category = RecordingFailureCategory.AUDIO,
                    message = "Recording saved, but microphone resources did not close cleanly.",
                ),
            ),
            coordinator.state.value,
        )
        assertEquals(1, fakes.calls.count { it == "history.complete" })
        assertEquals(1, fakes.calls.count { it == "microphone.close" })
    }

    @Test
    fun `microphone stop failure drains capture collectors and still saves audio`() = runTest {
        val fakes = RecordingFakes()
        fakes.microphone.stopFailure = IllegalStateException("audio stop detail")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "captured before stop error"))
        runCurrent()

        coordinator.stop()

        assertEquals(
            LiveRecordingState.Completed(
                historyId = "live-1",
                warning = RecordingFailure(
                    category = RecordingFailureCategory.AUDIO,
                    message = "Recording saved after microphone shutdown reported an error.",
                ),
            ),
            coordinator.state.value,
        )
        assertEquals(1, fakes.calls.count { it == "microphone.finish" })
        assertEquals(1, fakes.calls.count { it == "history.complete" })
        assertEquals(1, fakes.calls.count { it == "asr.close" })
        assertEquals(1, fakes.calls.count { it == "microphone.close" })
    }

    @Test
    fun `ASR event stream failure degrades recording without waiting for another frame`() = runTest {
        val fakes = RecordingFakes()
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()

        fakes.transcription.failEvents(IllegalStateException("observer transport detail"))
        runCurrent()

        val recording = coordinator.state.value as LiveRecordingState.Recording
        assertEquals(
            StreamingStatus.AudioOnly(
                RecordingFailure(
                    category = RecordingFailureCategory.STREAMING,
                    message = "Live transcription stopped; audio recording continues.",
                ),
            ),
            recording.streamingStatus,
        )
        coordinator.stop()
        assertEquals(1, fakes.calls.count { it == "asr.stop" })
        assertEquals(1, fakes.calls.count { it == "asr.close" })
    }

    @Test
    fun `reported ASR failure degrades recording without exposing provider detail`() = runTest {
        val fakes = RecordingFakes()
        val coordinator = createCoordinator(fakes, backgroundScope)
        coordinator.start()

        fakes.transcription.emit(
            StreamingTranscriptionEvent.Failure(
                code = "VOLCENGINE_WEB_SOCKET_CLOSED",
                message = "provider request secret",
            ),
        )
        runCurrent()

        val recording = coordinator.state.value as LiveRecordingState.Recording
        assertEquals(
            StreamingStatus.AudioOnly(
                RecordingFailure(
                    category = RecordingFailureCategory.STREAMING,
                    message = "Live transcription stopped; audio recording continues.",
                ),
            ),
            recording.streamingStatus,
        )
        coordinator.stop()
    }

    @Test
    fun `startup cancellation propagates instead of becoming a business failure`() = runTest {
        val fakes = RecordingFakes()
        fakes.history.createFailure = CancellationException("cancel start")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )

        var cancellation: CancellationException? = null
        try {
            coordinator.start()
        } catch (error: CancellationException) {
            cancellation = error
        }

        assertEquals("cancel start", cancellation?.message)
        assertEquals(LiveRecordingState.Idle, coordinator.state.value)
        assertEquals(
            listOf("credential.load.volcengine-doubao", "provider.load", "id.next", "history.create"),
            fakes.calls,
        )
    }

    @Test
    fun `cancellation while draft creation is in flight deletes the acquired draft`() = runTest {
        val fakes = RecordingFakes()
        val createStarted = CompletableDeferred<Unit>()
        val releaseCreate = CompletableDeferred<Unit>()
        fakes.history.createBarrier = createStarted to releaseCreate
        val coordinator = createCoordinator(fakes, backgroundScope)

        val startJob = launch { coordinator.start() }
        createStarted.await()
        startJob.cancel()
        releaseCreate.complete(Unit)
        startJob.join()

        assertEquals(LiveRecordingState.Idle, coordinator.state.value)
        assertEquals(1, fakes.calls.count { it == "history.create" })
        assertEquals(1, fakes.calls.count { it == "history.delete" })
        assertFalse(fakes.calls.contains("microphone.open"))
    }

    @Test
    fun `provider catalog failure becomes a redacted startup failure`() = runTest {
        val fakes = RecordingFakes()
        fakes.providerCatalog.failure = IllegalStateException("manifest path detail")
        val coordinator = createCoordinator(fakes, backgroundScope)

        coordinator.start()

        assertEquals(
            LiveRecordingState.Failed(
                RecordingFailure(
                    category = RecordingFailureCategory.STARTUP,
                    message = "Unable to load streaming provider configuration.",
                ),
            ),
            coordinator.state.value,
        )
    }

    @Test
    fun `recording id failure becomes a redacted startup failure`() = runTest {
        val fakes = RecordingFakes()
        fakes.recordingIds.failure = IllegalStateException("uuid source detail")
        val coordinator = createCoordinator(fakes, backgroundScope)

        coordinator.start()

        assertEquals(
            LiveRecordingState.Failed(
                RecordingFailure(
                    category = RecordingFailureCategory.STARTUP,
                    message = "Unable to prepare a new recording.",
                ),
            ),
            coordinator.state.value,
        )
    }

    @Test
    fun `microphone start cancellation rolls back and restores idle`() = runTest {
        val fakes = RecordingFakes()
        fakes.microphone.startFailure = CancellationException("cancel microphone start")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )

        var cancellation: CancellationException? = null
        try {
            coordinator.start()
        } catch (error: CancellationException) {
            cancellation = error
        }

        assertEquals("cancel microphone start", cancellation?.message)
        assertEquals(LiveRecordingState.Idle, coordinator.state.value)
        assertEquals(1, fakes.calls.count { it == "history.delete" })
        assertEquals(1, fakes.calls.count { it == "asr.close" })
        assertEquals(1, fakes.calls.count { it == "microphone.close" })
    }

    @Test
    fun `WAV finalization failure preserves an incomplete draft and closes all resources`() = runTest {
        val fakes = RecordingFakes()
        fakes.microphone.finishFailure = IllegalStateException("storage path detail")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()

        coordinator.stop()

        assertEquals(
            LiveRecordingState.Failed(
                RecordingFailure(
                    category = RecordingFailureCategory.PERSISTENCE,
                    message = "Recording could not be finalized; incomplete draft preserved.",
                ),
            ),
            coordinator.state.value,
        )
        assertEquals(0, fakes.calls.count { it == "history.complete" })
        assertEquals(1, fakes.calls.count { it == "asr.flush" })
        assertEquals(1, fakes.calls.count { it == "asr.stop" })
        assertEquals(1, fakes.calls.count { it == "asr.close" })
        assertEquals(1, fakes.calls.count { it == "microphone.close" })
        assertEquals(0, fakes.calls.count { it == "history.delete" })
    }

    @Test
    fun `ASR stop failure closes its event stream and still persists history`() = runTest {
        val fakes = RecordingFakes()
        fakes.transcription.stopFailure = IllegalStateException("provider stop detail")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "captured before asr stop error"))
        runCurrent()

        coordinator.stop()

        assertEquals(
            LiveRecordingState.Completed(
                historyId = "live-1",
                warning = RecordingFailure(
                    category = RecordingFailureCategory.STREAMING,
                    message = "Recording saved, but the final transcript could not be confirmed.",
                ),
            ),
            coordinator.state.value,
        )
        assertEquals(1, fakes.calls.count { it == "history.complete" })
        assertEquals(1, fakes.calls.count { it == "asr.close" })
        assertEquals(1, fakes.calls.count { it == "microphone.close" })
    }

    @Test
    fun `flush failure still persists audio and completes with a transcript warning`() = runTest {
        val fakes = RecordingFakes()
        fakes.transcription.flushFailure = IllegalStateException("provider flush detail")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "captured before flush failure"))
        runCurrent()

        coordinator.stop()

        assertEquals(
            LiveRecordingState.Completed(
                historyId = "live-1",
                warning = RecordingFailure(
                    category = RecordingFailureCategory.STREAMING,
                    message = "Recording saved, but the final transcript could not be confirmed.",
                ),
            ),
            coordinator.state.value,
        )
        assertEquals(1, fakes.calls.count { it == "history.complete" })
        assertEquals(1, fakes.calls.count { it == "asr.stop" })
        assertEquals(1, fakes.calls.count { it == "asr.close" })
        assertEquals(1, fakes.calls.count { it == "microphone.close" })
    }

    @Test
    fun `microphone start failure cancels collectors and rolls back the started ASR`() = runTest {
        val fakes = RecordingFakes()
        fakes.microphone.startFailure = IllegalStateException("audio device detail")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )

        coordinator.start()

        assertEquals(
            LiveRecordingState.Failed(
                RecordingFailure(
                    category = RecordingFailureCategory.STARTUP,
                    message = "Unable to start microphone capture.",
                ),
            ),
            coordinator.state.value,
        )
        assertEquals(1, fakes.calls.count { it == "asr.stop" })
        assertEquals(1, fakes.calls.count { it == "asr.close" })
        assertEquals(1, fakes.calls.count { it == "microphone.close" })
        assertEquals(1, fakes.calls.count { it == "history.delete" })
        assertEquals(0, fakes.calls.count { it == "microphone.stop" })
    }

    @Test
    fun `history duration comes from captured audio rather than UI elapsed time`() = runTest {
        val fakes = RecordingFakes()
        fakes.microphone.capturedAudio = CapturedAudio(durationMillis = 250, bytesWritten = 8_000)
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "measured audio"))
        runCurrent()
        fakes.monotonicClock.nowMillis = 1_900

        coordinator.stop()

        assertEquals(250L, fakes.history.completedRequest?.durationMillis)
    }

    @Test
    fun `recording elapsed time follows the monotonic clock`() = runTest {
        val fakes = RecordingFakes()
        fakes.microphone.onStart = {
            fakes.monotonicClock.nowMillis = 5_000
        }
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()

        fakes.monotonicClock.nowMillis = 6_250
        advanceTimeBy(1_000)
        runCurrent()

        val recording = coordinator.state.value as LiveRecordingState.Recording
        assertEquals(1_250L, recording.elapsedMillis)
        coordinator.stop()
    }

    @Test
    fun `later transcript update retries a failed checkpoint with newest segments`() = runTest {
        val fakes = RecordingFakes()
        fakes.history.checkpointFailuresRemaining = 1
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
            checkpointIntervalMillis = 2_000,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "same", text = "first"))
        runCurrent()
        advanceTimeBy(2_000)
        runCurrent()

        assertEquals(1, fakes.history.checkpointRequests.size)
        assertTrue(coordinator.state.value is LiveRecordingState.Recording)

        fakes.transcription.emit(transcriptEvent(id = "same", text = "recovered"))
        runCurrent()
        advanceTimeBy(2_000)
        runCurrent()

        assertEquals(2, fakes.history.checkpointRequests.size)
        assertEquals(
            listOf("recovered"),
            fakes.history.checkpointRequests.last().map(TranscriptSegment::text),
        )
        coordinator.stop()
    }

    @Test
    fun `failed checkpoint retries on the next interval without a new transcript`() = runTest {
        val fakes = RecordingFakes()
        fakes.history.checkpointFailuresRemaining = 1
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
            checkpointIntervalMillis = 2_000,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "retry", text = "preserve me"))
        runCurrent()

        advanceTimeBy(2_000)
        runCurrent()
        assertEquals(1, fakes.history.checkpointRequests.size)

        advanceTimeBy(1_999)
        runCurrent()
        assertEquals(1, fakes.history.checkpointRequests.size)

        advanceTimeBy(1)
        runCurrent()
        assertEquals(2, fakes.history.checkpointRequests.size)
        assertEquals(
            listOf("preserve me"),
            fakes.history.checkpointRequests.last().map(TranscriptSegment::text),
        )
        coordinator.stop()
    }

    @Test
    fun `stop waits for an in-flight checkpoint before completing history`() = runTest {
        val fakes = RecordingFakes()
        val checkpointStarted = CompletableDeferred<Unit>()
        val releaseCheckpoint = CompletableDeferred<Unit>()
        fakes.history.checkpointBarrier = checkpointStarted to releaseCheckpoint
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
            checkpointIntervalMillis = 1,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "final", text = "final transcript"))
        runCurrent()
        advanceTimeBy(1)
        runCurrent()
        checkpointStarted.await()

        val stopJob = launch { coordinator.stop() }
        runCurrent()

        assertFalse(stopJob.isCompleted)
        assertFalse(fakes.calls.contains("history.complete"))
        releaseCheckpoint.complete(Unit)
        stopJob.join()

        assertEquals(
            listOf("final transcript"),
            fakes.history.checkpointRequests.single().map(TranscriptSegment::text),
        )
        assertEquals(
            listOf("final transcript"),
            fakes.history.completedRequest?.segments?.map(TranscriptSegment::text),
        )
    }

    @Test
    fun `input silencing changes status without fabricating transcript text`() = runTest {
        val fakes = RecordingFakes()
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()

        fakes.microphone.emitInput(AudioInputEvent.Silenced)
        runCurrent()

        val recording = coordinator.state.value as LiveRecordingState.Recording
        assertEquals(AudioInputStatus.Silenced, recording.inputStatus)
        assertTrue(recording.segments.isEmpty())
        coordinator.stop()
    }

    @Test
    fun `input status stream failure marks monitoring unavailable while capture continues`() =
        runTest {
            val fakes = RecordingFakes()
            val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
                providerCatalog = fakes.providerCatalog,
                microphoneCapture = fakes.microphone,
                streamingTranscription = fakes.transcription,
                history = fakes.history,
                monotonicClock = fakes.monotonicClock,
                recordingIds = fakes.recordingIds,
                scope = backgroundScope,
            )
            coordinator.start()
            fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "captured during monitoring issue"))
            runCurrent()

            fakes.microphone.failEvents(IllegalStateException("device callback detail"))
            runCurrent()

            val recording = coordinator.state.value as LiveRecordingState.Recording
            assertEquals(
                AudioInputStatus.MonitoringUnavailable,
                recording.inputStatus,
            )
            assertEquals(0, fakes.calls.count { it == "microphone.stop" })

            coordinator.stop()
            assertEquals(1, fakes.calls.count { it == "history.complete" })
        }

    @Test
    fun `repeated start and stop commands do not duplicate session resources`() = runTest {
        val fakes = RecordingFakes()
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )

        coordinator.start()
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "single session"))
        runCurrent()
        coordinator.stop()
        coordinator.stop()

        for (call in listOf("history.create", "microphone.open", "asr.open", "history.complete")) {
            assertEquals(1, fakes.calls.count { it == call })
        }
        assertEquals(1, fakes.calls.count { it == "asr.close" })
        assertEquals(1, fakes.calls.count { it == "microphone.close" })
    }

    @Test
    fun `history completion failure still closes resources and preserves the draft`() = runTest {
        val fakes = RecordingFakes()
        fakes.history.completeFailure = IllegalStateException("database path detail")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "persisted draft"))
        runCurrent()

        coordinator.stop()

        assertEquals(
            LiveRecordingState.Failed(
                RecordingFailure(
                    category = RecordingFailureCategory.PERSISTENCE,
                    message = "Recording was preserved as an incomplete draft.",
                ),
            ),
            coordinator.state.value,
        )
        assertEquals(1, fakes.calls.count { it == "asr.close" })
        assertEquals(1, fakes.calls.count { it == "microphone.close" })
        assertEquals(0, fakes.calls.count { it == "history.delete" })
    }

    @Test
    fun `blank stored credential is treated as not configured`() = runTest {
        val fakes = RecordingFakes()
        fakes.credentialResolver.credential = OnlineBatchCredential("   ")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )

        coordinator.start()

        assertEquals(LiveRecordingState.NeedsConfiguration, coordinator.state.value)
        assertEquals(listOf("credential.load.volcengine-doubao"), fakes.calls)
    }

    @Test
    fun `transcript checkpoints are throttled and use the newest snapshot`() = runTest {
        val fakes = RecordingFakes()
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
            checkpointIntervalMillis = 2_000,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "same", text = "first"))
        runCurrent()

        advanceTimeBy(1_999)
        runCurrent()
        assertTrue(fakes.history.checkpointRequests.isEmpty())

        fakes.transcription.emit(transcriptEvent(id = "same", text = "newest"))
        runCurrent()
        advanceTimeBy(1)
        runCurrent()

        assertEquals(1, fakes.history.checkpointRequests.size)
        assertEquals(
            listOf("newest"),
            fakes.history.checkpointRequests.single().map(TranscriptSegment::text),
        )
        coordinator.stop()
    }

    @Test
    fun `streaming feed failure degrades to audio only and still completes history`() = runTest {
        val fakes = RecordingFakes()
        fakes.transcription.successfulFeedsBeforeFailure = 1
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()
        fakes.transcription.emit(
            StreamingTranscriptionEvent.Transcript(
                TranscriptUpdate(
                    removeIds = emptyList(),
                    upsertSegments = listOf(segment("partial", "partial transcript")),
                ),
            ),
        )
        fakes.microphone.emitFrame(Pcm16Frame(byteArrayOf(1, 2)))
        runCurrent()

        fakes.microphone.emitFrame(Pcm16Frame(byteArrayOf(3, 4)))
        runCurrent()

        val degraded = coordinator.state.value as LiveRecordingState.Recording
        assertEquals(
            StreamingStatus.AudioOnly(
                RecordingFailure(
                    category = RecordingFailureCategory.STREAMING,
                    message = "Live transcription stopped; audio recording continues.",
                ),
            ),
            degraded.streamingStatus,
        )
        fakes.microphone.emitFrame(Pcm16Frame(byteArrayOf(5, 6)))
        runCurrent()
        assertEquals(1, fakes.transcription.fedFrames.size)

        coordinator.stop()

        assertEquals(
            listOf("partial transcript"),
            fakes.history.completedRequest?.segments?.map(TranscriptSegment::text),
        )
        assertEquals(1, fakes.calls.count { it == "asr.stop" })
        assertEquals(1, fakes.calls.count { it == "asr.close" })
        assertEquals(
            LiveRecordingState.Completed(
                historyId = "live-1",
                warning = RecordingFailure(
                    category = RecordingFailureCategory.STREAMING,
                    message = "Live transcription stopped; audio recording continues.",
                ),
            ),
            coordinator.state.value,
        )
    }

    @Test
    fun `feed degradation drains the event collector when ASR cleanup fails`() = runTest {
        val fakes = RecordingFakes()
        fakes.transcription.successfulFeedsBeforeFailure = 0
        fakes.transcription.stopFailure = IllegalStateException("provider stop detail")
        fakes.transcription.closeFailure = IllegalStateException("provider close detail")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "captured before feed failure"))
        runCurrent()

        fakes.microphone.emitFrame(Pcm16Frame(byteArrayOf(1, 2)))
        runCurrent()

        assertEquals(1, fakes.transcription.eventCollectorCompletions)
        coordinator.stop()
        assertEquals(
            LiveRecordingState.Completed(
                historyId = "live-1",
                warning = RecordingFailure(
                    category = RecordingFailureCategory.STREAMING,
                    message = "Live transcription stopped; audio recording continues.",
                ),
            ),
            coordinator.state.value,
        )
    }

    @Test
    fun `ASR startup failure rolls back opened resources without starting capture`() = runTest {
        val fakes = RecordingFakes()
        fakes.transcription.startFailure = IllegalStateException("secret provider detail")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )

        coordinator.start()

        assertEquals(
            LiveRecordingState.Failed(
                RecordingFailure(
                    category = RecordingFailureCategory.STARTUP,
                    message = "Unable to start live transcription.",
                ),
            ),
            coordinator.state.value,
        )
        assertEquals(
            listOf(
                "credential.load.volcengine-doubao",
                "provider.load",
                "id.next",
                "history.create",
                "microphone.open",
                "asr.open",
                "asr.start",
                "asr.close",
                "microphone.close",
                "history.delete",
            ),
            fakes.calls,
        )
    }

    @Test
    fun `invalid provider configuration fails before allocating a recording`() = runTest {
        val fakes = RecordingFakes()
        fakes.providerCatalog.profile = fakes.providerCatalog.profile.copy(
            streamingEndpoint = "   ",
        )
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )

        coordinator.start()

        assertEquals(
            LiveRecordingState.Failed(
                RecordingFailure(
                    category = RecordingFailureCategory.INVALID_CONFIGURATION,
                    message = "Streaming provider configuration is incomplete.",
                ),
            ),
            coordinator.state.value,
        )
        assertEquals(listOf("credential.load.volcengine-doubao", "provider.load"), fakes.calls)
    }

    @Test
    fun `missing credential stops before creating recording resources`() = runTest {
        val fakes = RecordingFakes()
        fakes.credentialResolver.credential = null
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )

        coordinator.start()

        assertEquals(LiveRecordingState.NeedsConfiguration, coordinator.state.value)
        assertEquals(listOf("credential.load.volcengine-doubao"), fakes.calls)
    }

    @Test
    fun `batch-only online provider transitions to NeedsConfiguration before creating recording resources`() =
        runTest {
            val fakes = RecordingFakes()
            fakes.providerCatalog.failure = UnsupportedStreamingProviderException("batch only")
            val coordinator = LiveRecordingCoordinator(
                credentialResolver = fakes.credentialResolver,
                providerCatalog = fakes.providerCatalog,
                microphoneCapture = fakes.microphone,
                streamingTranscription = fakes.transcription,
                history = fakes.history,
                monotonicClock = fakes.monotonicClock,
                recordingIds = fakes.recordingIds,
                scope = backgroundScope,
                recognitionSettings = {
                    RecognitionSettings(
                        liveSelection = AsrModelSelection.Online(OnlineAsrProviderIds.GROQ_WHISPER),
                    )
                },
            )

            coordinator.start()

            assertEquals(LiveRecordingState.NeedsConfiguration, coordinator.state.value)
            assertEquals(listOf("credential.load.groq-whisper", "provider.load"), fakes.calls)
        }

    @Test
    fun `starts streams and completes a recording in application order`() = runTest {
        val fakes = RecordingFakes()
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )

        coordinator.start()
        assertTrue(coordinator.state.value is LiveRecordingState.Recording)
        assertEquals(
            listOf(OnlineAsrProviderIds.VOLCENGINE_DOUBAO),
            fakes.credentialResolver.requestedProviders,
        )

        val frame = Pcm16Frame(byteArrayOf(1, 2))
        fakes.microphone.emitFrame(frame)
        fakes.transcription.emit(
            StreamingTranscriptionEvent.Transcript(
                TranscriptUpdate(
                    removeIds = emptyList(),
                    upsertSegments = listOf(segment("segment-1", "hello")),
                ),
            ),
        )
        runCurrent()

        fakes.monotonicClock.nowMillis = 1_125
        coordinator.stop()
        advanceUntilIdle()

        assertArrayEquals(frame.bytes, fakes.transcription.fedFrames.single().bytes)
        assertEquals(listOf("hello"), fakes.history.completedRequest?.segments?.map { it.text })
        assertEquals(125L, fakes.history.completedRequest?.durationMillis)
        assertEquals(LiveRecordingState.Completed("live-1"), coordinator.state.value)
        assertEquals(
            listOf(
                "credential.load.volcengine-doubao",
                "provider.load",
                "id.next",
                "history.create",
                "microphone.open",
                "asr.open",
                "asr.start",
                "microphone.start",
                "microphone.stop",
                "microphone.finish",
                "asr.flush",
                "asr.stop",
                "history.complete",
                "asr.close",
                "microphone.close",
            ),
            fakes.calls.filterNot { it == "asr.feed" },
        )
    }

    @Test
    fun `credential resolver failure becomes a redacted startup failure`() = runTest {
        val fakes = RecordingFakes()
        fakes.credentialResolver.loadFailure =
            IllegalStateException("keystore alias and plaintext detail")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )

        coordinator.start()

        val failure = (coordinator.state.value as LiveRecordingState.Failed).failure
        assertEquals(RecordingFailureCategory.STARTUP, failure.category)
        assertEquals("Unable to start live transcription.", failure.message)
        assertFalse(failure.message.contains("keystore alias and plaintext detail"))
        assertEquals(listOf("credential.load.volcengine-doubao"), fakes.calls)
    }

    @Test
    fun `monitoring unavailable event updates input status without stopping capture`() = runTest {
        val fakes = RecordingFakes()
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()

        fakes.microphone.emitInput(AudioInputEvent.MonitoringUnavailable)
        runCurrent()

        assertEquals(
            AudioInputStatus.MonitoringUnavailable,
            (coordinator.state.value as LiveRecordingState.Recording).inputStatus,
        )
        assertEquals(0, fakes.calls.count { it == "microphone.stop" })
        coordinator.stop()
    }

    @Test
    fun `input configuration event publishes the selected device`() = runTest {
        val fakes = RecordingFakes()
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()

        fakes.microphone.emitInput(
            AudioInputEvent.ConfigurationChanged(
                AudioInputConfiguration(
                    deviceName = "USB microphone",
                    sampleRateHz = 48_000,
                    channelCount = 1,
                    preprocessing = listOf("noise-suppression"),
                ),
            ),
        )
        runCurrent()

        assertEquals(
            AudioInputStatus.DeviceChanged("USB microphone"),
            (coordinator.state.value as LiveRecordingState.Recording).inputStatus,
        )
        coordinator.stop()
    }

    @Test
    fun `streaming queue overflow closes ASR while microphone recording continues`() = runTest {
        val fakes = RecordingFakes()
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "captured before overflow"))
        runCurrent()

        fakes.microphone.emitCaptureEvent(MicrophoneCaptureEvent.StreamingQueueOverflow)
        runCurrent()

        assertTrue(
            (coordinator.state.value as LiveRecordingState.Recording).streamingStatus
                is StreamingStatus.AudioOnly,
        )
        assertEquals(1, fakes.calls.count { it == "asr.stop" })
        assertEquals(1, fakes.calls.count { it == "asr.close" })
        assertEquals(0, fakes.calls.count { it == "microphone.stop" })

        fakes.microphone.emitFrame(Pcm16Frame(byteArrayOf(3, 4)))
        runCurrent()
        assertTrue(fakes.transcription.fedFrames.isEmpty())

        coordinator.stop()
        assertEquals(1, fakes.calls.count { it == "history.complete" })
    }

    @Test
    fun `overflow waits for an in flight ASR feed before closing the session`() = runTest {
        val fakes = RecordingFakes()
        val feedStarted = CompletableDeferred<Unit>()
        val releaseFeed = CompletableDeferred<Unit>()
        fakes.transcription.feedBarrier = feedStarted to releaseFeed
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()

        val frame = Pcm16Frame(byteArrayOf(1, 2))
        fakes.microphone.emitFrame(frame)
        runCurrent()
        feedStarted.await()

        fakes.microphone.emitCaptureEvent(MicrophoneCaptureEvent.StreamingQueueOverflow)
        runCurrent()
        assertEquals(0, fakes.calls.count { it == "asr.close" })

        releaseFeed.complete(Unit)
        runCurrent()

        assertArrayEquals(frame.bytes, fakes.transcription.fedFrames.single().bytes)
        assertFalse(fakes.transcription.closeObservedActiveFeed)
        assertEquals(1, fakes.calls.count { it == "asr.close" })
        coordinator.stop()
    }

    @Test
    fun `audio read fatal stops and completes with an audio warning`() = runTest {
        val fakes = RecordingFakes()
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()
        fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "captured before audio read fatal"))
        runCurrent()

        fakes.microphone.emitCaptureEvent(
            MicrophoneCaptureEvent.Fatal(MicrophoneCaptureFailureKind.AUDIO_READ),
        )
        runCurrent()

        assertEquals(
            LiveRecordingState.Completed(
                historyId = "live-1",
                warning = RecordingFailure(
                    category = RecordingFailureCategory.AUDIO,
                    message =
                        "Recording saved after microphone capture stopped unexpectedly.",
                ),
            ),
            coordinator.state.value,
        )
        assertEquals(1, fakes.calls.count { it == "microphone.stop" })
    }

    @Test
    fun `storage write fatal latches the final persistence failure`() = runTest {
        val fakes = RecordingFakes()
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()

        fakes.microphone.emitCaptureEvent(
            MicrophoneCaptureEvent.Fatal(MicrophoneCaptureFailureKind.STORAGE_WRITE),
        )
        runCurrent()

        assertEquals(
            LiveRecordingState.Failed(
                RecordingFailure(
                    category = RecordingFailureCategory.PERSISTENCE,
                    message =
                        "Recording could not be finalized; incomplete draft preserved.",
                ),
            ),
            coordinator.state.value,
        )
        assertEquals(1, fakes.calls.count { it == "microphone.stop" })
    }

    @Test
    fun `queued storage fatal survives microphone stop failure`() = runTest {
        val fakes = RecordingFakes()
        val captureEventStarted = CompletableDeferred<Unit>()
        val releaseCaptureEvent = CompletableDeferred<Unit>()
        val stopAttemptFinished = CompletableDeferred<Unit>()
        fakes.microphone.captureEventBarrier = captureEventStarted to releaseCaptureEvent
        fakes.microphone.stopAttemptFinished = stopAttemptFinished
        fakes.microphone.stopFailure = IllegalStateException("terminal stop detail")
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = fakes.transcription,
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )
        coordinator.start()

        fakes.microphone.emitCaptureEvent(
            MicrophoneCaptureEvent.Fatal(MicrophoneCaptureFailureKind.STORAGE_WRITE),
        )
        captureEventStarted.await()
        val stopJob = launch { coordinator.stop() }
        stopAttemptFinished.await()
        runCurrent()
        releaseCaptureEvent.complete(Unit)
        stopJob.join()

        assertEquals(
            LiveRecordingState.Failed(
                RecordingFailure(
                    category = RecordingFailureCategory.PERSISTENCE,
                    message =
                        "Recording could not be finalized; incomplete draft preserved.",
                ),
            ),
            coordinator.state.value,
        )
        assertEquals(1, fakes.calls.count { it == "microphone.stop" })
    }

    @Test
    fun `pause and resume update recording state and ignore audio frames while paused`() = runTest {
        val fakes = RecordingFakes()
        val coordinator = createCoordinator(fakes, backgroundScope)

        coordinator.start()
        runCurrent()
        val initialRecording = coordinator.state.value as LiveRecordingState.Recording
        assertFalse(initialRecording.isPaused)

        coordinator.pause()
        runCurrent()
        val pausedRecording = coordinator.state.value as LiveRecordingState.Recording
        assertTrue(pausedRecording.isPaused)

        coordinator.resume()
        runCurrent()
        val resumedRecording = coordinator.state.value as LiveRecordingState.Recording
        assertFalse(resumedRecording.isPaused)

        coordinator.stop()
        runCurrent()
    }

    @Test
    fun `computeNormalizedPcm16Rms computes zero for silence and bounded level for signal`() {
        assertEquals(0f, computeNormalizedPcm16Rms(ByteArray(0)))
        assertEquals(0f, computeNormalizedPcm16Rms(ByteArray(320)))

        val loudFrame = ByteArray(320)
        var i = 0
        while (i + 1 < loudFrame.size) {
            // 16384 (~0.5 full scale little-endian)
            loudFrame[i] = 0x00
            loudFrame[i + 1] = 0x40
            i += 2
        }
        val level = computeNormalizedPcm16Rms(loudFrame)
        assertTrue("expected positive RMS level, got $level", level > 0.5f && level <= 1f)
    }

    @Test
    fun `computePcm16AudioMetrics separates low mid and high frequency bands cleanly`() {
        val silent = computePcm16AudioMetrics(ByteArray(640))
        assertEquals(0f, silent.rmsLevel)
        assertEquals(AudioEnergyBands(), silent.bands)

        val lowTone = sineWavePcm16(frequencyHz = 180.0, sampleRateHz = 16_000, sampleCount = 640)
        val midTone = sineWavePcm16(frequencyHz = 1_000.0, sampleRateHz = 16_000, sampleCount = 640)
        val highTone = sineWavePcm16(frequencyHz = 4_500.0, sampleRateHz = 16_000, sampleCount = 640)

        val lowMetrics = computePcm16AudioMetrics(lowTone)
        val midMetrics = computePcm16AudioMetrics(midTone)
        val highMetrics = computePcm16AudioMetrics(highTone)

        assertTrue("180Hz tone should peak in low band: ${lowMetrics.bands}", lowMetrics.bands.low > lowMetrics.bands.mid && lowMetrics.bands.low > lowMetrics.bands.high)
        assertTrue("1000Hz tone should peak in mid band: ${midMetrics.bands}", midMetrics.bands.mid > midMetrics.bands.low && midMetrics.bands.mid > midMetrics.bands.high)
        assertTrue("4500Hz tone should peak in high band: ${highMetrics.bands}", highMetrics.bands.high > highMetrics.bands.mid && highMetrics.bands.high > highMetrics.bands.low)

        listOf(lowMetrics, midMetrics, highMetrics).forEach { metrics ->
            assertTrue(metrics.rmsLevel in 0f..1f)
            assertTrue(metrics.bands.low in 0f..1f)
            assertTrue(metrics.bands.mid in 0f..1f)
            assertTrue(metrics.bands.high in 0f..1f)
        }
    }

    private fun sineWavePcm16(
        frequencyHz: Double,
        sampleRateHz: Int,
        sampleCount: Int,
        amplitude: Double = 0.45,
    ): ByteArray {
        val bytes = ByteArray(sampleCount * 2)
        for (i in 0 until sampleCount) {
            val sample = (kotlin.math.sin(2.0 * kotlin.math.PI * frequencyHz * i / sampleRateHz) * amplitude * 32767.0)
                .toInt()
                .coerceIn(-32768, 32767)
            bytes[i * 2] = (sample and 0xFF).toByte()
            bytes[i * 2 + 1] = ((sample shr 8) and 0xFF).toByte()
        }
        return bytes
    }

    @Test
    fun `pause and resume delegate to microphone capture session`() = runTest {
        val fakes = RecordingFakes()
        val coordinator = createCoordinator(fakes, backgroundScope)
        coordinator.start()

        coordinator.pause()
        assertTrue((coordinator.state.value as LiveRecordingState.Recording).isPaused)
        assertEquals(1, fakes.calls.count { it == "microphone.pause" })

        coordinator.resume()
        assertFalse((coordinator.state.value as LiveRecordingState.Recording).isPaused)
        assertEquals(1, fakes.calls.count { it == "microphone.resume" })

        coordinator.stop()
    }

    @Test
    fun `stop interrupts in-flight start and rolls back cleanly to idle`() = runTest {
        val fakes = RecordingFakes()
        val startGate = CompletableDeferred<Unit>()
        val coordinator = LiveRecordingCoordinator(
            credentialResolver = fakes.credentialResolver,
            providerCatalog = fakes.providerCatalog,
            microphoneCapture = fakes.microphone,
            streamingTranscription = object : StreamingTranscriptionPort {
                override suspend fun open(
                    request: StreamingTranscriptionRequest,
                ): StreamingTranscriptionSession {
                    startGate.await()
                    return fakes.transcription.open(request)
                }
            },
            history = fakes.history,
            monotonicClock = fakes.monotonicClock,
            recordingIds = fakes.recordingIds,
            scope = backgroundScope,
        )

        val startJob = launch { coordinator.start() }
        runCurrent()
        assertTrue(coordinator.state.value is LiveRecordingState.Preparing)

        coordinator.stop()
        startJob.join()

        assertEquals(LiveRecordingState.Idle, coordinator.state.value)
        assertEquals(null, fakes.history.completedRequest)
        assertTrue(fakes.calls.contains("history.delete"))
    }

    @Test
    fun `storage write failure does not promote incomplete draft to completed`() = runTest {
        val fakes = RecordingFakes()
        val coordinator = createCoordinator(fakes, backgroundScope)
        coordinator.start()

        fakes.microphone.emitCaptureEvent(MicrophoneCaptureEvent.Fatal(MicrophoneCaptureFailureKind.STORAGE_WRITE))
        runCurrent()
        advanceUntilIdle()

        val failed = coordinator.state.value as LiveRecordingState.Failed
        assertEquals(RecordingFailureCategory.PERSISTENCE, failed.failure.category)
        assertEquals(null, fakes.history.completedRequest)
    }

    @Test
    fun `stopping with no transcript discards the draft after closing resources and resets to idle`() =
        runTest {
            val fakes = RecordingFakes()
            val coordinator = createCoordinator(fakes, backgroundScope)
            coordinator.start()

            coordinator.stop()
            advanceUntilIdle()

            assertEquals(LiveRecordingState.Idle, coordinator.state.value)
            assertEquals(null, fakes.history.completedRequest)
            assertEquals(0, fakes.calls.count { it == "history.complete" })
            assertEquals(1, fakes.calls.count { it == "history.delete" })
            val asrCloseIndex = fakes.calls.indexOf("asr.close")
            val micCloseIndex = fakes.calls.indexOf("microphone.close")
            val deleteIndex = fakes.calls.indexOf("history.delete")
            assertTrue(asrCloseIndex in 0 until deleteIndex)
            assertTrue(micCloseIndex in 0 until deleteIndex)
        }

    @Test
    fun `stopping when segments are removed or blank discards the draft and resets to idle`() =
        runTest {
            val fakes = RecordingFakes()
            val coordinator = createCoordinator(fakes, backgroundScope)
            coordinator.start()
            fakes.transcription.emit(transcriptEvent(id = "seg-1", text = "temporary"))
            runCurrent()
            fakes.transcription.emit(
                StreamingTranscriptionEvent.Transcript(
                    TranscriptUpdate(
                        removeIds = listOf("seg-1"),
                        upsertSegments = listOf(segment(id = "seg-blank", text = "   \n\t ")),
                    ),
                ),
            )
            runCurrent()

            coordinator.stop()
            advanceUntilIdle()

            assertEquals(LiveRecordingState.Idle, coordinator.state.value)
            assertEquals(0, fakes.calls.count { it == "history.complete" })
            assertEquals(1, fakes.calls.count { it == "history.delete" })
        }

    @Test
    fun `empty recording draft deletion failure still closes resources and resets to idle`() =
        runTest {
            val fakes = RecordingFakes()
            fakes.history.deleteFailure = IllegalStateException("cleanup failure")
            val coordinator = createCoordinator(fakes, backgroundScope)
            coordinator.start()

            coordinator.stop()
            advanceUntilIdle()

            assertEquals(LiveRecordingState.Idle, coordinator.state.value)
            assertEquals(1, fakes.calls.count { it == "history.delete" })

            fakes.history.deleteFailure = null
            coordinator.start()
            assertTrue(coordinator.state.value is LiveRecordingState.Recording)
            coordinator.stop()
        }

    private fun segment(id: String, text: String): TranscriptSegment = TranscriptSegment(
        id = id,
        text = text,
        startSeconds = 0.0,
        endSeconds = 1.0,
        isFinal = true,
    )

    private fun transcriptEvent(
        id: String,
        text: String,
    ): StreamingTranscriptionEvent = StreamingTranscriptionEvent.Transcript(
        TranscriptUpdate(
            removeIds = emptyList(),
            upsertSegments = listOf(segment(id, text)),
        ),
    )

    private fun createCoordinator(
        fakes: RecordingFakes,
        scope: CoroutineScope,
    ) = LiveRecordingCoordinator(
        credentialResolver = fakes.credentialResolver,
        providerCatalog = fakes.providerCatalog,
        microphoneCapture = fakes.microphone,
        streamingTranscription = fakes.transcription,
        history = fakes.history,
        monotonicClock = fakes.monotonicClock,
        recordingIds = fakes.recordingIds,
        scope = scope,
    )
}
