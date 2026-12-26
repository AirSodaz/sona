package com.sona.android.application.recording

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collect
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlin.math.PI
import kotlin.math.exp
import com.sona.android.application.speaker.SpeakerModelStoragePort
import com.sona.android.application.speaker.SpeakerSettingsPort
import com.sona.android.application.speaker.resolveLiveSpeakerRequest
import com.sona.android.application.vocabulary.VocabularyConfigPort
import com.sona.android.application.vocabulary.YamlDictionaryCodec
import kotlin.math.sqrt

class LiveRecordingCoordinator(
    private val credentialResolver: BatchCredentialResolverPort,
    private val providerCatalog: StreamingProviderCatalogPort,
    private val microphoneCapture: MicrophoneCapturePort,
    private val streamingTranscription: StreamingTranscriptionPort,
    private val history: RecordingHistoryPort,
    private val monotonicClock: MonotonicClockPort,
    private val recordingIds: RecordingIdPort,
    private val scope: CoroutineScope,
    private val checkpointIntervalMillis: Long = 2_000,
    private val elapsedUpdateIntervalMillis: Long = 1_000,
    private val recognitionSettings: RecognitionSettingsResolverPort =
        OnlineRecognitionSettingsResolver,
    private val vocabularyConfig: VocabularyConfigPort? = null,
    private val speakerSettings: SpeakerSettingsPort? = null,
    private val speakerModels: SpeakerModelStoragePort? = null,
    private val companionSettings: CompanionSettingsPort? = null,
    private val companionModels: CompanionModelStoragePort? = null,
) : LiveRecordingController {
    private val commandMutex = Mutex()
    private val mutableState = MutableStateFlow<LiveRecordingState>(LiveRecordingState.Idle)
    override val state: StateFlow<LiveRecordingState> = mutableState.asStateFlow()

    private val ownerJob = scope.coroutineContext[Job]
    private val cleanupJob = SupervisorJob()
    private val cleanupScope = CoroutineScope(scope.coroutineContext.minusKey(Job) + cleanupJob)
    private val startJobLock = Any()
    private var inFlightStartJob: Job? = null
    private var activeSession: ActiveSession? = null

    init {
        ownerJob?.invokeOnCompletion {
            cleanupScope.launch {
                stop()
                cleanupJob.cancel()
            }
        }
    }

    override suspend fun start(project: RecordingProject?) {
        commandMutex.withLock {
            if (ownerJob?.isActive == false) {
                return
            }
            if (activeSession != null) {
                return
            }
            val currentStartJob = currentCoroutineContext()[Job]
            synchronized(startJobLock) {
                inFlightStartJob = currentStartJob
            }
            try {
                val settings = try {
                    recognitionSettings.loadForStart()
                } catch (error: CancellationException) {
                    throw error
                } catch (_: Exception) {
                    mutableState.value = LiveRecordingState.Failed(
                        RecordingFailure(
                            category = RecordingFailureCategory.STARTUP,
                            message = "Unable to start live transcription.",
                        ),
                    )
                    return
                }
                val engine = resolveEngine(settings) ?: return
                val recordingId = try {
                    recordingIds.nextRecordingId()
                } catch (_: Exception) {
                    mutableState.value = LiveRecordingState.Failed(
                        RecordingFailure(
                            category = RecordingFailureCategory.STARTUP,
                            message = "Unable to prepare a new recording.",
                        ),
                    )
                    return
                }
                mutableState.value = LiveRecordingState.Preparing(recordingId)

                var draft: RecordingDraft? = null
                var microphone: MicrophoneCaptureSession? = null
                var transcription: StreamingTranscriptionSession? = null
                try {
                    draft = withContext(NonCancellable) {
                        history.createLiveDraft(
                            CreateLiveDraftRequest(recordingId = recordingId, audioExtension = "wav", projectId = project?.id),
                        )
                    }
                    currentCoroutineContext().ensureActive()
                    microphone = microphoneCapture.open(
                        MicrophoneCaptureRequest(
                            recordingId = recordingId,
                            destination = draft.destination,
                            sampleRateHz = 16_000,
                            channelCount = 1,
                            bitsPerSample = 16,
                        ),
                    )
                    val vocabularyTerms = try {
                        vocabularyConfig?.resolveTermsForProject(projectId = project?.id, projectName = project?.name)
                    } catch (error: CancellationException) {
                        throw error
                    } catch (_: Exception) {
                        null
                    }
                    val effectiveHotwords = when (engine) {
                        is StreamingEngineConfig.Online -> vocabularyTerms?.hotwords
                            ?.let(YamlDictionaryCodec::stripHotwordWeights)
                            ?.joinToString("\n")
                            ?.takeIf(String::isNotBlank)
                        is StreamingEngineConfig.LocalSherpa -> vocabularyTerms?.hotwordsText
                    }
                    val speakerProcessing = if (engine is StreamingEngineConfig.LocalSherpa && speakerSettings != null && speakerModels != null) {
                        try {
                            resolveLiveSpeakerRequest(
                                config = speakerSettings.load(),
                                installedModels = speakerModels.listInstalledModels(),
                                projectId = project?.id,
                            )
                        } catch (error: CancellationException) {
                            throw error
                        } catch (_: Exception) {
                            null
                        }
                    } else {
                        null
                    }
                    transcription = streamingTranscription.open(
                        StreamingTranscriptionRequest(
                            recordingId = recordingId,
                            engine = engine,
                            language = "auto",
                            enableItn = true,
                            hotwords = effectiveHotwords,
                            textReplacementSets = vocabularyTerms?.replacementRuleSets.orEmpty(),
                            speakerProcessing = speakerProcessing,
                        ),
                    )
                    transcription.start()
                } catch (error: CancellationException) {
                    rollbackStartup(draft, microphone, transcription)
                    mutableState.value = LiveRecordingState.Idle
                    throw error
                } catch (_: Exception) {
                    rollbackStartup(draft, microphone, transcription)
                    mutableState.value = LiveRecordingState.Failed(
                        RecordingFailure(
                            category = RecordingFailureCategory.STARTUP,
                        message = "Unable to start live transcription.",
                    ),
                )
                return
            }

            val openedDraft = checkNotNull(draft)
            val openedMicrophone = checkNotNull(microphone)
            val openedTranscription = checkNotNull(transcription)

            val session = ActiveSession(
                recordingId = recordingId,
                historyId = openedDraft.historyId,
                microphone = openedMicrophone,
                transcription = openedTranscription,
            )
            activeSession = session
            session.checkpointJob = scope.launch(start = CoroutineStart.UNDISPATCHED) {
                for (signal in session.checkpointSignals) {
                    val requiresCheckpoint = session.transcriptMutex.withLock {
                        session.transcriptVersion != session.lastCheckpointVersion
                    }
                    if (!requiresCheckpoint) {
                        continue
                    }
                    delay(checkpointIntervalMillis)
                    val snapshot = session.transcriptMutex.withLock {
                        TranscriptSnapshot(
                            version = session.transcriptVersion,
                            segments = session.segments,
                        )
                    }
                    try {
                        withContext(NonCancellable) {
                            history.checkpointTranscript(session.historyId, snapshot.segments)
                            session.transcriptMutex.withLock {
                                session.lastCheckpointVersion = snapshot.version
                            }
                        }
                    } catch (_: Exception) {
                        session.checkpointSignals.trySend(Unit)
                    }
                }
            }
            session.transcriptJob = scope.launch(start = CoroutineStart.UNDISPATCHED) {
                try {
                    openedTranscription.events.collect { event ->
                        when (event) {
                            is StreamingTranscriptionEvent.Transcript -> {
                                session.publicationMutex.withLock {
                                    val segments = session.transcriptMutex.withLock {
                                        session.segments =
                                            TranscriptReducer.apply(session.segments, event.update)
                                        session.transcriptVersion += 1
                                        session.segments
                                    }
                                    mutableState.update { current ->
                                        if (current is LiveRecordingState.Recording) {
                                            current.copy(segments = segments)
                                        } else {
                                            current
                                        }
                                    }
                                    session.checkpointSignals.trySend(Unit)
                                }
                            }

                            is StreamingTranscriptionEvent.Failure ->
                                degradeStreaming(session, awaitEventCollector = false)
                        }
                    }
                } catch (error: CancellationException) {
                    throw error
                } catch (_: Exception) {
                    degradeStreaming(session, awaitEventCollector = false)
                }
            }
            session.frameJob = scope.launch(start = CoroutineStart.UNDISPATCHED) {
                try {
                    openedMicrophone.frames.collect { frame ->
                        if (session.isPaused) return@collect
                        val nowMillis = monotonicClock.elapsedRealtimeMillis()
                        if (nowMillis - session.lastRmsEmitMillis >= RMS_EMIT_INTERVAL_MILLIS) {
                            session.lastRmsEmitMillis = nowMillis
                            val metrics = computePcm16AudioMetrics(frame.bytes)
                            mutableState.update { current ->
                                if (current is LiveRecordingState.Recording && !current.isPaused) {
                                    current.copy(
                                        rmsLevel = metrics.rmsLevel,
                                        audioBands = metrics.bands,
                                    )
                                } else {
                                    current
                                }
                            }
                        }
                        var feedFailed = false
                        session.transcriptionMutex.withLock {
                            val activeTranscription = session.transcription
                            if (activeTranscription != null) {
                                try {
                                    activeTranscription.feed(frame)
                                } catch (error: CancellationException) {
                                    throw error
                                } catch (_: Exception) {
                                    feedFailed = true
                                }
                            }
                        }
                        if (feedFailed) {
                            degradeStreaming(session, awaitEventCollector = true)
                        }
                    }
                } catch (error: CancellationException) {
                    throw error
                } catch (_: Exception) {
                    recordCompletionWarning(
                        session,
                        RecordingFailure(
                            category = RecordingFailureCategory.AUDIO,
                            message =
                                "Recording saved after microphone capture stopped unexpectedly.",
                        ),
                    )
                    scope.launch { stop() }
                }
            }
            session.captureEventJob = scope.launch(start = CoroutineStart.UNDISPATCHED) {
                try {
                    openedMicrophone.events.collect { event ->
                        when (event) {
                            is MicrophoneCaptureEvent.Input -> {
                                val inputStatus = when (val inputEvent = event.event) {
                                    AudioInputEvent.MonitoringUnavailable ->
                                        AudioInputStatus.MonitoringUnavailable
                                    AudioInputEvent.Active -> AudioInputStatus.Active
                                    AudioInputEvent.Silenced -> AudioInputStatus.Silenced
                                    is AudioInputEvent.ConfigurationChanged ->
                                        AudioInputStatus.DeviceChanged(
                                            inputEvent.configuration.deviceName,
                                        )
                                }
                                session.publicationMutex.withLock {
                                    session.inputStatus = inputStatus
                                    mutableState.update { current ->
                                        if (current is LiveRecordingState.Recording) {
                                            current.copy(inputStatus = inputStatus)
                                        } else {
                                            current
                                        }
                                    }
                                }
                            }

                            MicrophoneCaptureEvent.StreamingQueueOverflow ->
                                degradeStreaming(session, awaitEventCollector = true)

                            is MicrophoneCaptureEvent.Fatal -> when (event.kind) {
                                MicrophoneCaptureFailureKind.AUDIO_READ -> {
                                    recordCompletionWarning(
                                        session,
                                        RecordingFailure(
                                            category = RecordingFailureCategory.AUDIO,
                                            message =
                                                "Recording saved after microphone capture stopped unexpectedly.",
                                        ),
                                    )
                                    scope.launch { stop() }
                                }

                                MicrophoneCaptureFailureKind.STORAGE_WRITE -> {
                                    session.persistenceFailureMutex.withLock {
                                        if (session.persistenceFailure == null) {
                                            session.persistenceFailure = RecordingFailure(
                                                category = RecordingFailureCategory.PERSISTENCE,
                                                message =
                                                    "Recording could not be finalized; incomplete draft preserved.",
                                            )
                                        }
                                    }
                                    scope.launch { stop() }
                                }
                            }
                        }
                    }
                } catch (error: CancellationException) {
                    throw error
                } catch (_: Exception) {
                    session.publicationMutex.withLock {
                        session.inputStatus = AudioInputStatus.MonitoringUnavailable
                        mutableState.update { current ->
                            if (current is LiveRecordingState.Recording) {
                                current.copy(inputStatus = session.inputStatus)
                            } else {
                                current
                            }
                        }
                    }
                }
            }

            try {
                openedMicrophone.start()
            } catch (error: CancellationException) {
                rollbackMicrophoneStart(session)
                mutableState.value = LiveRecordingState.Idle
                throw error
            } catch (_: Exception) {
                rollbackMicrophoneStart(session)
                mutableState.value = LiveRecordingState.Failed(
                    RecordingFailure(
                        category = RecordingFailureCategory.STARTUP,
                        message = "Unable to start microphone capture.",
                    ),
                )
                return
            }
            session.startedAtMillis = monotonicClock.elapsedRealtimeMillis()
            synchronized(startJobLock) {
                if (inFlightStartJob === currentStartJob) {
                    inFlightStartJob = null
                }
            }
            session.publicationMutex.withLock {
                mutableState.value = LiveRecordingState.Recording(
                    recordingId = recordingId,
                    elapsedMillis = 0,
                    segments = session.transcriptMutex.withLock { session.segments },
                    streamingStatus = session.streamingStatus,
                    inputStatus = session.inputStatus,
                )
            }
            session.elapsedJob = scope.launch {
                while (true) {
                    delay(elapsedUpdateIntervalMillis)
                    val elapsedMillis = if (session.isPaused) {
                        (session.pausedAtMillis - session.startedAtMillis - session.totalPausedMillis)
                            .coerceAtLeast(0)
                    } else {
                        (monotonicClock.elapsedRealtimeMillis() - session.startedAtMillis - session.totalPausedMillis)
                            .coerceAtLeast(0)
                    }
                    mutableState.update { current ->
                        if (current is LiveRecordingState.Recording) {
                            current.copy(elapsedMillis = elapsedMillis)
                        } else {
                            current
                        }
                    }
                }
            }
            } finally {
                synchronized(startJobLock) {
                    if (inFlightStartJob === currentStartJob) {
                        inFlightStartJob = null
                    }
                }
            }
        }
    }

    private suspend fun resolveEngine(settings: RecognitionSettings): StreamingEngineConfig? {
        return when (val selection = settings.liveSelection) {
            is AsrModelSelection.Local -> {
                val model = settings.installedModels.firstOrNull { it.id == selection.modelId }
                if (
                    model == null ||
                    !model.supports(AsrMode.STREAMING) ||
                    model.config.modelPath.isBlank() ||
                    model.config.modelType.isBlank()
                ) {
                    mutableState.value = LiveRecordingState.NeedsConfiguration
                    null
                } else if (companionSettings != null && companionModels != null) {
                    val resolvedCompanions = try {
                        resolveLocalAsrCompanions(
                            model = model,
                            scenario = CompanionScenario.LIVE,
                            config = companionSettings.load(),
                            installedCompanions = companionModels.listInstalledModels(),
                        )
                    } catch (error: CancellationException) {
                        throw error
                    } catch (_: Exception) {
                        mutableState.value = LiveRecordingState.Failed(
                            RecordingFailure(
                                category = RecordingFailureCategory.STARTUP,
                                message = "Unable to load companion model settings.",
                            ),
                        )
                        return null
                    }
                    when (resolvedCompanions) {
                        is ResolvedLocalAsrCompanions.Missing -> {
                            mutableState.value = LiveRecordingState.Failed(
                                RecordingFailure(
                                    category = RecordingFailureCategory.INVALID_CONFIGURATION,
                                    message = formatMissingCompanionsMessage(
                                        missingVad = resolvedCompanions.missingVad,
                                        missingPunctuation = resolvedCompanions.missingPunctuation,
                                    ),
                                ),
                            )
                            null
                        }
                        is ResolvedLocalAsrCompanions.Ready -> {
                            StreamingEngineConfig.LocalSherpa(
                                model.config.copy(
                                    vadModel = resolvedCompanions.vadModelPath,
                                    punctuationModel = resolvedCompanions.punctuationModelPath,
                                ),
                            )
                        }
                    }
                } else {
                    StreamingEngineConfig.LocalSherpa(model.config)
                }
            }

            is AsrModelSelection.Online -> {
                val credential = try {
                    credentialResolver.load(selection.providerId)
                } catch (error: CancellationException) {
                    throw error
                } catch (_: Exception) {
                    mutableState.value = LiveRecordingState.Failed(
                        RecordingFailure(
                            category = RecordingFailureCategory.STARTUP,
                            message = "Unable to start live transcription.",
                        ),
                    )
                    return null
                }
                if (credential == null || credential.apiKey.isBlank()) {
                    mutableState.value = LiveRecordingState.NeedsConfiguration
                    null
                } else {
                    val profile = try {
                        providerCatalog.loadStreamingProfile(
                            providerId = selection.providerId,
                            modelId = selection.modelId,
                        )
                    } catch (error: CancellationException) {
                        throw error
                    } catch (_: UnsupportedStreamingProviderException) {
                        mutableState.value = LiveRecordingState.NeedsConfiguration
                        return null
                    } catch (_: Exception) {
                        mutableState.value = LiveRecordingState.Failed(
                            RecordingFailure(
                                category = RecordingFailureCategory.STARTUP,
                                message = "Unable to load streaming provider configuration.",
                            ),
                        )
                        return null
                    }
                    if (
                        profile.providerId.isBlank() ||
                        profile.profileId.isBlank() ||
                        (
                            profile.providerId == OnlineAsrProviderIds.VOLCENGINE_DOUBAO &&
                                (profile.streamingEndpoint.isBlank() || profile.streamingResourceId.isBlank())
                            )
                    ) {
                        mutableState.value = LiveRecordingState.Failed(
                            RecordingFailure(
                                category = RecordingFailureCategory.INVALID_CONFIGURATION,
                                message = "Streaming provider configuration is incomplete.",
                            ),
                        )
                        null
                    } else {
                        StreamingEngineConfig.Online(
                            StreamingCredential(credential.apiKey),
                            profile,
                        )
                    }
                }
            }

            null -> {
                mutableState.value = LiveRecordingState.NeedsConfiguration
                null
            }
        }
    }

    override suspend fun pause() {
        commandMutex.withLock {
            val session = activeSession ?: return
            if (session.isPaused) return
            session.isPaused = true
            session.pausedAtMillis = monotonicClock.elapsedRealtimeMillis()
            try {
                session.microphone.pause()
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                recordCompletionWarning(
                    session,
                    RecordingFailure(
                        category = RecordingFailureCategory.AUDIO,
                        message = "Microphone capture could not pause cleanly.",
                    ),
                )
            }
            session.publicationMutex.withLock {
                mutableState.update { current ->
                    if (current is LiveRecordingState.Recording) {
                        current.copy(
                            isPaused = true,
                            rmsLevel = 0f,
                            audioBands = AudioEnergyBands(),
                        )
                    } else {
                        current
                    }
                }
            }
        }
    }

    override suspend fun resume() {
        commandMutex.withLock {
            val session = activeSession ?: return
            if (!session.isPaused) return
            val resumeFailed = try {
                session.microphone.resume()
                false
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                recordCompletionWarning(
                    session,
                    RecordingFailure(
                        category = RecordingFailureCategory.AUDIO,
                        message = "Recording saved after microphone capture failed to resume.",
                    ),
                )
                true
            }
            if (resumeFailed) {
                scope.launch { stop() }
                return
            }
            session.totalPausedMillis += (monotonicClock.elapsedRealtimeMillis() - session.pausedAtMillis)
                .coerceAtLeast(0)
            session.isPaused = false
            session.publicationMutex.withLock {
                mutableState.update { current ->
                    if (current is LiveRecordingState.Recording) {
                        current.copy(isPaused = false)
                    } else {
                        current
                    }
                }
            }
        }
    }

    override suspend fun stop() {
        synchronized(startJobLock) { inFlightStartJob }?.cancel()
        commandMutex.withLock {
            val session = activeSession ?: return
            mutableState.value = LiveRecordingState.Stopping(session.recordingId)

            withContext(NonCancellable) {
                session.elapsedJob?.cancelAndJoin()
                try {
                    session.microphone.stop()
                } catch (_: Exception) {
                    recordCompletionWarning(
                        session,
                        RecordingFailure(
                            category = RecordingFailureCategory.AUDIO,
                            message =
                                "Recording saved after microphone shutdown reported an error.",
                        ),
                    )
                }
                session.frameJob.join()
                session.captureEventJob.join()
                var persistenceFailure = session.persistenceFailureMutex.withLock {
                    session.persistenceFailure
                }
                val capturedAudio = try {
                    session.microphone.finish()
                } catch (_: Exception) {
                    persistenceFailure = RecordingFailure(
                        category = RecordingFailureCategory.PERSISTENCE,
                        message = "Recording could not be finalized; incomplete draft preserved.",
                    )
                    null
                }
                var transcriptionToClose: StreamingTranscriptionSession? = null
                var transcriptionStoppedCleanly = true
                session.transcriptionMutex.withLock {
                    val activeTranscription = session.transcription
                    if (activeTranscription != null) {
                        try {
                            activeTranscription.flush()
                        } catch (_: Exception) {
                            recordCompletionWarning(
                                session,
                                RecordingFailure(
                                    category = RecordingFailureCategory.STREAMING,
                                    message =
                                        "Recording saved, but the final transcript could not be confirmed.",
                                ),
                            )
                        }
                        try {
                            activeTranscription.stop()
                        } catch (_: Exception) {
                            transcriptionStoppedCleanly = false
                            recordCompletionWarning(
                                session,
                                RecordingFailure(
                                    category = RecordingFailureCategory.STREAMING,
                                    message =
                                        "Recording saved, but the final transcript could not be confirmed.",
                                ),
                            )
                        }
                        session.transcription = null
                        transcriptionToClose = activeTranscription
                    }
                }
                if (transcriptionStoppedCleanly) {
                    session.transcriptJob.join()
                } else {
                    try {
                        transcriptionToClose?.close()
                    } catch (_: Exception) {
                        // The collector is cancelled below even if close fails.
                    }
                    transcriptionToClose = null
                    session.transcriptJob.cancelAndJoin()
                }
                session.checkpointSignals.close()
                session.checkpointJob.cancelAndJoin()
                val segments = session.transcriptMutex.withLock { session.segments }
                val shouldDiscardEmpty =
                    persistenceFailure == null &&
                        capturedAudio != null &&
                        segments.none { it.text.isNotBlank() }
                val summary = if (persistenceFailure == null && capturedAudio != null && !shouldDiscardEmpty) {
                    try {
                        history.completeLiveDraft(
                            CompleteLiveDraftRequest(
                                historyId = session.historyId,
                                segments = segments,
                                durationMillis = capturedAudio.durationMillis,
                            ),
                        )
                    } catch (_: Exception) {
                        persistenceFailure = RecordingFailure(
                            category = RecordingFailureCategory.PERSISTENCE,
                            message = "Recording was preserved as an incomplete draft.",
                        )
                        null
                    }
                } else {
                    null
                }
                try {
                    transcriptionToClose?.close()
                } catch (_: Exception) {
                    recordCompletionWarning(
                        session,
                        RecordingFailure(
                            category = RecordingFailureCategory.STREAMING,
                            message =
                                "Recording saved, but transcription resources did not close cleanly.",
                        ),
                    )
                }
                try {
                    session.microphone.closeAsync()
                } catch (_: Exception) {
                    recordCompletionWarning(
                        session,
                        RecordingFailure(
                            category = RecordingFailureCategory.AUDIO,
                            message =
                                "Recording saved, but microphone resources did not close cleanly.",
                        ),
                    )
                }
                if (shouldDiscardEmpty) {
                    try {
                        history.deleteDraft(session.historyId)
                    } catch (_: Exception) {
                        // Empty draft deletion is best-effort after audio and streaming resources close.
                    }
                }
                val completionWarning = session.warningMutex.withLock {
                    session.completionWarning
                }
                activeSession = null
                mutableState.value = if (persistenceFailure != null) {
                    LiveRecordingState.Failed(checkNotNull(persistenceFailure))
                } else if (shouldDiscardEmpty) {
                    LiveRecordingState.Idle
                } else if (summary != null) {
                    LiveRecordingState.Completed(
                        historyId = summary.historyId,
                        warning = completionWarning,
                    )
                } else {
                    LiveRecordingState.Failed(
                        RecordingFailure(
                            category = RecordingFailureCategory.PERSISTENCE,
                            message = "Recording was preserved as an incomplete draft.",
                        ),
                    )
                }
            }
        }
    }

    private suspend fun recordCompletionWarning(
        session: ActiveSession,
        warning: RecordingFailure,
    ) {
        session.warningMutex.withLock {
            if (session.completionWarning == null) {
                session.completionWarning = warning
            }
        }
    }

    private suspend fun rollbackMicrophoneStart(session: ActiveSession) =
        withContext(NonCancellable) {
            session.elapsedJob?.cancelAndJoin()
            session.checkpointSignals.close()
            session.checkpointJob.cancelAndJoin()
            session.frameJob.cancelAndJoin()
            session.captureEventJob.cancelAndJoin()
            session.transcriptJob.cancelAndJoin()

            val transcription = session.transcriptionMutex.withLock {
                session.transcription.also { session.transcription = null }
            }
            if (transcription != null) {
                try {
                    transcription.stop()
                } catch (_: Exception) {
                    // Continue closing all resources acquired before capture.
                }
                try {
                    transcription.close()
                } catch (_: Exception) {
                    // Continue closing the microphone and deleting the draft.
                }
            }
            try {
                session.microphone.close()
            } catch (_: Exception) {
                // Empty draft cleanup is still required.
            }
            try {
                history.deleteDraft(session.historyId)
            } catch (_: Exception) {
                // Startup remains failed even if best-effort deletion fails.
            }
            activeSession = null
        }

    private suspend fun degradeStreaming(
        session: ActiveSession,
        awaitEventCollector: Boolean,
    ) {
        session.transcriptionMutex.withLock {
            val transcription = session.transcription ?: return
            try {
                transcription.stop()
            } catch (_: Exception) {
                // Closing the failed session remains mandatory.
            }
            try {
                transcription.close()
            } catch (_: Exception) {
                // Recording can continue because WAV ownership is independent.
            }
            session.transcription = null
        }
        val failure = RecordingFailure(
            category = RecordingFailureCategory.STREAMING,
            message = "Live transcription stopped; audio recording continues.",
        )
        recordCompletionWarning(session, failure)
        session.publicationMutex.withLock {
            session.streamingStatus = StreamingStatus.AudioOnly(failure)
            mutableState.update { current ->
                if (current is LiveRecordingState.Recording) {
                    current.copy(streamingStatus = session.streamingStatus)
                } else {
                    current
                }
            }
        }
        if (awaitEventCollector) {
            session.transcriptJob.join()
        }
    }

    private suspend fun rollbackStartup(
        draft: RecordingDraft?,
        microphone: MicrophoneCaptureSession?,
        transcription: StreamingTranscriptionSession?,
    ) = withContext(NonCancellable) {
        try {
            transcription?.close()
        } catch (_: Exception) {
            // Continue releasing the remaining acquired resources.
        }
        try {
            microphone?.closeAsync()
        } catch (_: Exception) {
            // Continue deleting an empty managed draft.
        }
        if (draft != null) {
            try {
                history.deleteDraft(draft.historyId)
            } catch (_: Exception) {
                // Startup still fails even if best-effort draft cleanup fails.
            }
        }
    }

    private class ActiveSession(
        val recordingId: String,
        val historyId: String,
        val microphone: MicrophoneCaptureSession,
        var transcription: StreamingTranscriptionSession?,
    ) {
        val transcriptionMutex = Mutex()
        val transcriptMutex = Mutex()
        val warningMutex = Mutex()
        val persistenceFailureMutex = Mutex()
        val publicationMutex = Mutex()
        val checkpointSignals = Channel<Unit>(Channel.CONFLATED)
        var segments: List<TranscriptSegment> = emptyList()
        var transcriptVersion: Long = 0
        var lastCheckpointVersion: Long = 0
        var completionWarning: RecordingFailure? = null
        var persistenceFailure: RecordingFailure? = null
        var streamingStatus: StreamingStatus = StreamingStatus.Connected
        var inputStatus: AudioInputStatus = AudioInputStatus.Active
        @Volatile
        var isPaused: Boolean = false
        var pausedAtMillis: Long = 0
        var totalPausedMillis: Long = 0
        var startedAtMillis: Long = 0
        var lastRmsEmitMillis: Long = 0
        var elapsedJob: Job? = null
        lateinit var checkpointJob: Job
        lateinit var transcriptJob: Job
        lateinit var frameJob: Job
        lateinit var captureEventJob: Job
    }

    private data class TranscriptSnapshot(
        val version: Long,
        val segments: List<TranscriptSegment>,
    )

    private companion object {
        private const val RMS_EMIT_INTERVAL_MILLIS = 33L
    }
}

internal data class Pcm16AudioMetrics(
    val rmsLevel: Float,
    val bands: AudioEnergyBands,
)

internal fun computeNormalizedPcm16Rms(bytes: ByteArray): Float =
    computePcm16AudioMetrics(bytes).rmsLevel

internal fun computePcm16AudioMetrics(
    bytes: ByteArray,
    sampleRateHz: Int = 16_000,
): Pcm16AudioMetrics {
    val sampleCount = bytes.size / 2
    if (sampleCount == 0) return Pcm16AudioMetrics(0f, AudioEnergyBands())

    // Two-stage cascaded 1-pole crossover filters (~270 Hz low, ~1930 Hz mid/high split at 16 kHz)
    val twoPiOverFs = (2.0 * PI) / sampleRateHz.coerceAtLeast(8_000)
    val alphaLow = 1.0 - exp(-420.0 * twoPiOverFs)
    val alphaMid = 1.0 - exp(-3000.0 * twoPiOverFs)

    var lpLow1 = 0.0
    var lpLow2 = 0.0
    var lpMid1 = 0.0
    var lpMid2 = 0.0

    var sumSquares = 0.0
    var sumLowSq = 0.0
    var sumMidSq = 0.0
    var sumHighSq = 0.0

    var index = 0
    while (index + 1 < bytes.size) {
        val lowByte = bytes[index].toInt() and 0xFF
        val highByte = bytes[index + 1].toInt()
        val sample = ((highByte shl 8) or lowByte).toShort().toDouble() / 32768.0

        lpLow1 += alphaLow * (sample - lpLow1)
        lpLow2 += alphaLow * (lpLow1 - lpLow2)
        lpMid1 += alphaMid * (sample - lpMid1)
        lpMid2 += alphaMid * (lpMid1 - lpMid2)

        val bandLow = lpLow2
        val bandMid = lpMid2 - lpLow2
        val bandHigh = sample - lpMid2

        sumSquares += sample * sample
        sumLowSq += bandLow * bandLow
        sumMidSq += bandMid * bandMid
        sumHighSq += bandHigh * bandHigh
        index += 2
    }

    val rms = sqrt(sumSquares / sampleCount)
    val lowRms = sqrt(sumLowSq / sampleCount)
    val midRms = sqrt(sumMidSq / sampleCount)
    val highRms = sqrt(sumHighSq / sampleCount)

    // Apply square-root perceptual curve scaled for natural speech spectral tilt
    val normalizedRms = sqrt((rms * 2.2).coerceIn(0.0, 1.0)).toFloat().coerceIn(0f, 1f)
    val bands = AudioEnergyBands(
        low = sqrt((lowRms * 2.6).coerceIn(0.0, 1.0)).toFloat().coerceIn(0f, 1f),
        mid = sqrt((midRms * 2.6).coerceIn(0.0, 1.0)).toFloat().coerceIn(0f, 1f),
        high = sqrt((highRms * 4.2).coerceIn(0.0, 1.0)).toFloat().coerceIn(0f, 1f),
    )
    return Pcm16AudioMetrics(rmsLevel = normalizedRms, bands = bands)
}
