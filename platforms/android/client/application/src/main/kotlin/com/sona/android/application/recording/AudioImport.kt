package com.sona.android.application.recording

import com.sona.android.application.library.CommitTranscriptEditResult
import com.sona.android.application.library.TranscriptSnapshotReason
import com.sona.android.application.speaker.SpeakerModelStoragePort
import com.sona.android.application.speaker.SpeakerProcessingRequest
import com.sona.android.application.speaker.SpeakerSettingsPort
import com.sona.android.application.speaker.resolveCloudVoiceprintSpeakerRequest
import com.sona.android.application.speaker.resolveLocalBatchSpeakerRequest
import com.sona.android.application.vocabulary.YamlDictionaryCodec
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map

data class AudioImportSource(
    val locator: String,
)

sealed interface AudioImportTarget {
    data class NewImport(
        val source: AudioImportSource,
        val displayName: String? = null,
    ) : AudioImportTarget

    data class ExistingRecording(
        val historyId: String,
        val audioPath: String,
        val displayName: String,
        val durationMillis: Long,
    ) : AudioImportTarget
}

sealed interface AudioImportEngine {
    data class Local(val modelId: String) : AudioImportEngine
    data class Online(
        val providerId: String,
        val modelId: String? = null,
    ) : AudioImportEngine
}

data class AudioImportJob(
    val id: String,
    val target: AudioImportTarget,
    val engine: AudioImportEngine,
    val projectId: String? = null,
    val projectName: String? = null,
    val options: AudioTranscriptionOptions = AudioTranscriptionOptions(),
)

enum class AudioImportStage {
    QUEUED,
    STAGING,
    TRANSCODING,
    TRANSCRIBING,
    SAVING,
}

enum class AudioImportFailure {
    INVALID_SOURCE,
    UNSUPPORTED_AUDIO,
    DURATION_LIMIT,
    STORAGE,
    CONFIGURATION,
    TRANSCODING,
    TRANSCRIPTION,
    PERSISTENCE,
    TRANSCRIPT_CONFLICT,
}

sealed interface AudioImportJobState {
    data object Idle : AudioImportJobState
    data class Running(
        val jobId: String,
        val displayName: String?,
        val stage: AudioImportStage,
        val progressPercent: Int?,
    ) : AudioImportJobState

    data class Completed(
        val jobId: String,
        val historyId: String,
        val transcriptionWarning: Boolean,
    ) : AudioImportJobState

    data class Failed(
        val jobId: String?,
        val reason: AudioImportFailure,
    ) : AudioImportJobState
}

enum class AudioImportTaskStatus { QUEUED, RUNNING, SUCCEEDED, FAILED, CANCELLED }

data class AudioImportTask(
    val jobId: String,
    val displayName: String?,
    val historyId: String? = null,
    val status: AudioImportTaskStatus,
    val stage: AudioImportStage = AudioImportStage.QUEUED,
    val progressPercent: Int? = null,
    val attemptCount: Int = 0,
    val failure: AudioImportFailure? = null,
    val retryable: Boolean = false,
    val canRetryManually: Boolean = false,
    val transcriptionWarning: Boolean = false,
)

data class AudioImportQueueState(
    val tasks: List<AudioImportTask> = emptyList(),
    val activeCount: Int = tasks.count {
        it.status == AudioImportTaskStatus.QUEUED || it.status == AudioImportTaskStatus.RUNNING
    },
    val maxConcurrent: Int = MAX_CONCURRENT_AUDIO_IMPORTS,
) {
    val pendingCount: Int get() = tasks.count { it.status == AudioImportTaskStatus.QUEUED }
    val failedCount: Int get() = tasks.count { it.status == AudioImportTaskStatus.FAILED }
}

private const val MAX_CONCURRENT_AUDIO_IMPORTS = 2

interface AudioImportJobPort {
    val state: Flow<AudioImportJobState>

    /** Durable multi-job view. The legacy state remains for existing UI callers. */
    val queueState: Flow<AudioImportQueueState>
        get() = state.map { legacyState -> legacyState.toQueueState() }

    suspend fun enqueue(job: AudioImportJob)
    suspend fun retryFailedImport(jobId: String): Boolean
    suspend fun cancel(jobId: String)

    /** Cleanup must see newly enqueued work, not just the last UI poll. */
    suspend fun currentQueue(): AudioImportQueueState = queueState.first()
}

data class PreparedImportedAudio(
    val sourcePath: String,
    val normalizedWavPath: String,
    val displayName: String,
    val durationMillis: Long,
)

fun interface AudioImportProgressListener {
    suspend fun onProgress(stage: AudioImportStage, progressPercent: Int?)
}

interface AudioTranscoderPort {
    suspend fun prepare(
        jobId: String,
        source: AudioImportSource,
        progress: AudioImportProgressListener,
    ): PreparedImportedAudio

    suspend fun cleanup(jobId: String)
}

fun interface PcmAudioReaderPort {
    fun readFrames(normalizedWavPath: String): Flow<Pcm16Frame>
}

data class LocalBatchTranscriptionRequest(
    val audioPath: String,
    val config: LocalSherpaConfig,
    val language: String,
    val enableItn: Boolean,
    val speakerProcessing: SpeakerProcessingRequest? = null,
)

data class LocalBatchTranscriptionResult(
    val segments: List<TranscriptSegment>,
)

fun interface LocalBatchTranscriptionPort {
    suspend fun transcribe(request: LocalBatchTranscriptionRequest): LocalBatchTranscriptionResult
}

data class SaveImportedRecordingRequest(
    val historyId: String,
    val displayName: String,
    val normalizedWavPath: String,
    val durationMillis: Long,
    val segments: List<TranscriptSegment>,
    val projectId: String? = null,
)

interface ImportedRecordingHistoryPort : RetranscriptionHistoryPort {
    suspend fun contains(historyId: String): Boolean
    suspend fun saveImported(request: SaveImportedRecordingRequest): HistoryRecordingSummary
}

sealed interface ScheduleAudioImportOutcome {
    data class Scheduled(val jobId: String) : ScheduleAudioImportOutcome
    data object NeedsConfiguration : ScheduleAudioImportOutcome
    data object Failed : ScheduleAudioImportOutcome
}

class ScheduleAudioImport(
    private val recognitionSettings: RecognitionSettingsPort,
    private val batchCredentials: BatchCredentialSettingsPort,
    private val recordingIds: RecordingIdPort,
    private val jobs: AudioImportJobPort,
    private val companionSettings: CompanionSettingsPort? = null,
    private val companionModels: CompanionModelStoragePort? = null,
) {
    suspend operator fun invoke(
        source: AudioImportSource,
        projectId: String? = null,
        projectName: String? = null,
    ): ScheduleAudioImportOutcome = scheduleAll(listOf(source), projectId, projectName).single()

    /** Resolve the engine once per selection, but stage each file independently and in picker order. */
    suspend fun scheduleAll(
        sources: List<AudioImportSource>,
        projectId: String? = null,
        projectName: String? = null,
    ): List<ScheduleAudioImportOutcome> {
        val targets = sources.distinct().map { AudioImportTarget.NewImport(it) }
        if (targets.isEmpty()) return emptyList()
        val engine = try {
            resolveEngine()
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            return targets.map { ScheduleAudioImportOutcome.Failed }
        }
        return targets.map { target ->
            if (target.source.locator.isBlank()) {
                return@map ScheduleAudioImportOutcome.Failed
            }
            if (engine == null) return@map ScheduleAudioImportOutcome.NeedsConfiguration
            enqueue(target, engine, projectId, projectName)
        }
    }

    internal suspend fun enqueue(
        target: AudioImportTarget,
        engine: AudioImportEngine,
        projectId: String?,
        projectName: String?,
        options: AudioTranscriptionOptions = AudioTranscriptionOptions(),
    ): ScheduleAudioImportOutcome = try {
        val job = AudioImportJob(
            id = recordingIds.nextRecordingId(),
            target = target,
            engine = engine,
            projectId = projectId?.trim()?.takeIf(String::isNotEmpty),
            projectName = projectName?.trim()?.takeIf(String::isNotEmpty),
            options = options,
        )
        jobs.enqueue(job)
        ScheduleAudioImportOutcome.Scheduled(job.id)
    } catch (error: CancellationException) {
        throw error
    } catch (_: Exception) {
        ScheduleAudioImportOutcome.Failed
    }

    internal data class CompanionReadinessSnapshot(
        val config: LocalCompanionConfig,
        val installedCompanions: List<InstalledCompanionModel>,
    )

    internal suspend fun loadCompanionReadinessSnapshot(): CompanionReadinessSnapshot? {
        if (companionSettings == null || companionModels == null) return null
        return CompanionReadinessSnapshot(
            config = companionSettings.load(),
            installedCompanions = companionModels.listInstalledModels(),
        )
    }

    internal suspend fun isLocalBatchModelReady(
        modelId: String,
        settings: RecognitionSettings? = null,
        companionSnapshot: CompanionReadinessSnapshot? = null,
    ): Boolean {
        val resolvedSettings = settings ?: recognitionSettings.load()
        val model = resolvedSettings.installedModels.firstOrNull {
            it.id == modelId && it.supports(AsrMode.BATCH)
        } ?: return false
        if (companionSettings != null && companionModels != null) {
            val snapshot = companionSnapshot ?: loadCompanionReadinessSnapshot() ?: return false
            val resolved = resolveLocalAsrCompanions(
                model = model,
                scenario = CompanionScenario.BATCH,
                config = snapshot.config,
                installedCompanions = snapshot.installedCompanions,
            )
            if (resolved is ResolvedLocalAsrCompanions.Missing) {
                return false
            }
        }
        return true
    }

    internal suspend fun resolveEngine(): AudioImportEngine? {
        val settings = recognitionSettings.load()
        return when (val selection = settings.batchSelection) {
            is AsrModelSelection.Local -> {
                if (!isLocalBatchModelReady(selection.modelId, settings)) return null
                AudioImportEngine.Local(selection.modelId)
            }
            is AsrModelSelection.Online -> {
                val configuration = batchCredentials.configuration.first()
                if (configuration.statusFor(selection.providerId) != CredentialStatus.CONFIGURED) return null
                AudioImportEngine.Online(selection.providerId, selection.modelId)
            }
            null -> null
        }
    }
}

sealed interface RunAudioImportOutcome {
    data class Completed(
        val historyId: String,
        val transcriptionWarning: Boolean,
    ) : RunAudioImportOutcome

    data class RetryableFailure(val reason: AudioImportFailure) : RunAudioImportOutcome
    data class TerminalFailure(val reason: AudioImportFailure) : RunAudioImportOutcome
}

class AudioImportPortException(
    val reason: AudioImportFailure,
    val retryable: Boolean = false,
    cause: Throwable? = null,
) : IOException(reason.name, cause)

class RunAudioImport(
    private val transcoder: AudioTranscoderPort,
    private val recognitionSettings: RecognitionSettingsPort,
    private val batchCredentials: BatchCredentialResolverPort,
    private val localTranscription: LocalBatchTranscriptionPort,
    private val onlineTranscription: OnlineBatchTranscriptionPort,
    private val history: ImportedRecordingHistoryPort,
    private val onlineConfigs: OnlineAsrConfigPort? = null,
    private val vocabularyConfig: com.sona.android.application.vocabulary.VocabularyConfigPort? = null,
    private val speakerSettings: SpeakerSettingsPort? = null,
    private val speakerModels: SpeakerModelStoragePort? = null,
    private val companionSettings: CompanionSettingsPort? = null,
    private val companionModels: CompanionModelStoragePort? = null,
) {
    suspend operator fun invoke(
        job: AudioImportJob,
        progress: AudioImportProgressListener,
        allowTranscriptionWarning: Boolean,
    ): RunAudioImportOutcome {
        val target = job.target
        if (target is AudioImportTarget.NewImport && history.contains(job.id)) {
            transcoder.cleanup(job.id)
            val audioOnly = try {
                history.loadTranscript(job.id).none { it.text.isNotBlank() }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                return RunAudioImportOutcome.RetryableFailure(AudioImportFailure.PERSISTENCE)
            }
            return RunAudioImportOutcome.Completed(job.id, transcriptionWarning = audioOnly)
        }

        val baseline = if (target is AudioImportTarget.ExistingRecording) {
            try {
                history.loadTranscript(target.historyId)
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                return RunAudioImportOutcome.TerminalFailure(AudioImportFailure.PERSISTENCE)
            }
        } else null

        val prepared = when (target) {
            is AudioImportTarget.NewImport -> try {
                transcoder.prepare(job.id, target.source, progress)
            } catch (error: CancellationException) {
                transcoder.cleanup(job.id)
                throw error
            } catch (error: AudioImportPortException) {
                val outcome = error.toOutcome()
                if (outcome is RunAudioImportOutcome.TerminalFailure || allowTranscriptionWarning) {
                    transcoder.cleanup(job.id)
                }
                return outcome
            } catch (_: Exception) {
                transcoder.cleanup(job.id)
                return RunAudioImportOutcome.TerminalFailure(AudioImportFailure.TRANSCODING)
            }
            is AudioImportTarget.ExistingRecording -> {
                val source = history.retainedAudioPath(target.historyId)
                    ?: return RunAudioImportOutcome.TerminalFailure(AudioImportFailure.INVALID_SOURCE)
                PreparedImportedAudio(
                    sourcePath = source,
                    normalizedWavPath = source,
                    displayName = target.displayName,
                    durationMillis = target.durationMillis,
                )
            }
        }

        progress.onProgress(AudioImportStage.TRANSCRIBING, null)
        val rawSegments = try {
            when (val engine = job.engine) {
                is AudioImportEngine.Local -> transcribeLocal(job, engine, prepared)
                is AudioImportEngine.Online -> transcribeOnline(job, engine, prepared)
            }
        } catch (error: CancellationException) {
            cleanupNewImport(job)
            throw error
        } catch (error: AudioImportPortException) {
            if (target is AudioImportTarget.ExistingRecording) return error.toOutcome()
            if (error.reason == AudioImportFailure.CONFIGURATION && !error.retryable) {
                cleanupNewImport(job)
                return error.toOutcome()
            }
            if (!allowTranscriptionWarning && error.retryable) return error.toOutcome()
            emptyList()
        } catch (_: Exception) {
            if (target is AudioImportTarget.ExistingRecording) {
                return RunAudioImportOutcome.RetryableFailure(AudioImportFailure.TRANSCRIPTION)
            }
            if (!allowTranscriptionWarning) {
                return RunAudioImportOutcome.RetryableFailure(AudioImportFailure.TRANSCRIPTION)
            }
            emptyList()
        }
        val segments = if (rawSegments.isNotEmpty() && vocabularyConfig != null) {
            try {
                vocabularyConfig.applyTextReplacementsToSegments(
                    segments = rawSegments,
                    projectId = job.projectId,
                    projectName = job.projectName,
                )
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                rawSegments
            }
        } else {
            rawSegments
        }

        // A different ASR engine can legitimately change both segmentation and IDs.
        val audioOnly = segments.none { it.text.isNotBlank() }
        if (target is AudioImportTarget.ExistingRecording && audioOnly) {
            return RunAudioImportOutcome.RetryableFailure(AudioImportFailure.TRANSCRIPTION)
        }

        return try {
            progress.onProgress(AudioImportStage.SAVING, null)
            val historyId = when (target) {
                is AudioImportTarget.NewImport -> {
                    val resolvedDisplayName = target.displayName
                        ?.takeIf(String::isNotBlank)
                        ?: prepared.displayName
                    history.saveImported(
                        SaveImportedRecordingRequest(
                            historyId = job.id,
                            displayName = resolvedDisplayName,
                            normalizedWavPath = prepared.normalizedWavPath,
                            durationMillis = prepared.durationMillis,
                            segments = if (audioOnly) emptyList() else segments,
                            projectId = job.projectId,
                        ),
                    )
                    transcoder.cleanup(job.id)
                    job.id
                }
                is AudioImportTarget.ExistingRecording -> {
                    val rawLabel = when (val engine = job.engine) {
                        is AudioImportEngine.Local -> engine.modelId.takeIf(String::isNotBlank)
                        is AudioImportEngine.Online -> listOfNotNull(
                            engine.providerId.takeIf(String::isNotBlank),
                            engine.modelId?.takeIf(String::isNotBlank),
                        ).joinToString(" · ").takeIf(String::isNotBlank)
                    }
                    val snapshotLabel = rawLabel?.trim()?.let { trimmed ->
                        if (trimmed.length <= 120) trimmed
                        else {
                            val end = if (trimmed[119].isHighSurrogate()) 119 else 120
                            trimmed.substring(0, end).trimEnd().takeIf(String::isNotEmpty)
                        }
                    }
                    val result = history.commitTranscriptChange(
                        target.historyId,
                        TranscriptSnapshotReason.RETRANSCRIBE,
                        checkNotNull(baseline),
                        segments,
                        snapshotLabel = snapshotLabel,
                    )
                    if (result is CommitTranscriptEditResult.Conflict) {
                        // Retrying against a newer baseline would overwrite the intervening edit.
                        return RunAudioImportOutcome.TerminalFailure(AudioImportFailure.TRANSCRIPT_CONFLICT)
                    }
                    target.historyId
                }
            }
            RunAudioImportOutcome.Completed(historyId, audioOnly)
        } catch (error: CancellationException) {
            cleanupNewImport(job)
            throw error
        } catch (error: AudioImportPortException) {
            if (!error.retryable || allowTranscriptionWarning) {
                cleanupNewImport(job)
                RunAudioImportOutcome.TerminalFailure(error.reason)
            } else {
                RunAudioImportOutcome.RetryableFailure(error.reason)
            }
        } catch (_: Exception) {
            if (allowTranscriptionWarning) {
                cleanupNewImport(job)
                RunAudioImportOutcome.TerminalFailure(AudioImportFailure.PERSISTENCE)
            } else {
                RunAudioImportOutcome.RetryableFailure(AudioImportFailure.PERSISTENCE)
            }
        }
    }

    private suspend fun cleanupNewImport(job: AudioImportJob) {
        if (job.target is AudioImportTarget.NewImport) transcoder.cleanup(job.id)
    }

    private suspend fun transcribeOnline(
        job: AudioImportJob,
        engine: AudioImportEngine.Online,
        prepared: PreparedImportedAudio,
    ): List<TranscriptSegment> {
        val credential = batchCredentials.load(engine.providerId)
            ?: throw AudioImportPortException(AudioImportFailure.CONFIGURATION)
        val baseConfig = onlineConfigs.loadProviderConfigOrDefault(
            providerId = engine.providerId,
            modelId = engine.modelId,
        )
        val effectiveConfig = job.options.speakerDiarization?.let { enabled ->
            baseConfig.copy(speakerDiarization = enabled)
        } ?: baseConfig
        val resolvedLanguage = job.options.language.trim().ifEmpty { "auto" }
        val speakerProcessing = if (effectiveConfig.speakerDiarization != false && speakerSettings != null && speakerModels != null) {
            try {
                resolveCloudVoiceprintSpeakerRequest(
                    config = speakerSettings.load(),
                    installedModels = speakerModels.listInstalledModels(),
                    projectId = job.projectId,
                )
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                null
            }
        } else {
            null
        }
        val resolvedHotwords = try {
            vocabularyConfig?.resolveTermsForProject(
                projectId = job.projectId,
                projectName = job.projectName,
            )?.hotwords
                ?.let(YamlDictionaryCodec::stripHotwordWeights)
                ?.joinToString("\n")
                ?.takeIf(String::isNotBlank)
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            null
        }
        return onlineTranscription.transcribe(
            OnlineBatchTranscriptionRequest(
                audioPath = prepared.sourcePath,
                providerId = engine.providerId,
                credential = credential,
                language = resolvedLanguage,
                config = effectiveConfig,
                enableItn = job.options.enableItn,
                hotwords = resolvedHotwords,
                speakerProcessing = speakerProcessing,
            ),
        ).segments
    }

    private suspend fun transcribeLocal(
        job: AudioImportJob,
        engine: AudioImportEngine.Local,
        prepared: PreparedImportedAudio,
    ): List<TranscriptSegment> {
        val model = recognitionSettings.load().installedModels.firstOrNull { it.id == engine.modelId }
            ?.takeIf { it.supports(AsrMode.BATCH) }
            ?: throw AudioImportPortException(AudioImportFailure.CONFIGURATION)
        val effectiveConfig = if (companionSettings != null && companionModels != null) {
            val resolvedCompanions = try {
                resolveLocalAsrCompanions(
                    model = model,
                    scenario = CompanionScenario.BATCH,
                    config = companionSettings.load(),
                    installedCompanions = companionModels.listInstalledModels(),
                )
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                throw AudioImportPortException(AudioImportFailure.CONFIGURATION, retryable = false, cause = error)
            }
            when (resolvedCompanions) {
                is ResolvedLocalAsrCompanions.Missing ->
                    throw AudioImportPortException(AudioImportFailure.CONFIGURATION, retryable = false)
                is ResolvedLocalAsrCompanions.Ready -> model.config.copy(
                    vadModel = resolvedCompanions.vadModelPath,
                    punctuationModel = resolvedCompanions.punctuationModelPath,
                )
            }
        } else {
            model.config
        }
        val resolvedHotwords = try {
            vocabularyConfig?.resolveTermsForProject(
                projectId = job.projectId,
                projectName = job.projectName,
            )?.hotwordsText
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            null
        }
        val mergedHotwords = listOfNotNull(effectiveConfig.hotwords, resolvedHotwords)
            .flatMap { it.replace("\r\n", "\n").replace("\r", "\n").split("\n") }
            .mapNotNull { it.trim().takeIf(String::isNotEmpty) }
            .distinct()
            .joinToString("\n")
            .takeIf { it.isNotEmpty() }
        val resolvedLanguage = job.options.language.trim().ifEmpty { "auto" }
        val speakerProcessing = if (speakerSettings != null && speakerModels != null) {
            try {
                resolveLocalBatchSpeakerRequest(
                    config = speakerSettings.load(),
                    installedModels = speakerModels.listInstalledModels(),
                    overrideEnabled = job.options.speakerDiarization,
                    projectId = job.projectId,
                )
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                null
            }
        } else {
            null
        }
        return localTranscription.transcribe(
            LocalBatchTranscriptionRequest(
                audioPath = prepared.normalizedWavPath,
                config = effectiveConfig.copy(hotwords = mergedHotwords),
                language = resolvedLanguage,
                enableItn = job.options.enableItn,
                speakerProcessing = speakerProcessing,
            ),
        ).segments
    }
}

private fun AudioImportJobState.toQueueState(): AudioImportQueueState = when (this) {
    AudioImportJobState.Idle -> AudioImportQueueState()
    is AudioImportJobState.Running -> AudioImportQueueState(
        tasks = listOf(
            AudioImportTask(
                jobId = jobId,
                displayName = displayName,
                status = AudioImportTaskStatus.RUNNING,
                stage = stage,
                progressPercent = progressPercent,
            ),
        ),
    )
    is AudioImportJobState.Completed -> AudioImportQueueState(
        tasks = listOf(
            AudioImportTask(
                jobId = jobId,
                displayName = null,
                historyId = historyId,
                status = AudioImportTaskStatus.SUCCEEDED,
                transcriptionWarning = transcriptionWarning,
            ),
        ),
    )
    is AudioImportJobState.Failed -> AudioImportQueueState(
        tasks = listOf(
            AudioImportTask(
                jobId = jobId.orEmpty(),
                displayName = null,
                status = AudioImportTaskStatus.FAILED,
                failure = reason,
                retryable = true,
            ),
        ),
    )
}

private fun AudioImportPortException.toOutcome(): RunAudioImportOutcome =
    if (retryable) {
        RunAudioImportOutcome.RetryableFailure(reason)
    } else {
        RunAudioImportOutcome.TerminalFailure(reason)
    }
