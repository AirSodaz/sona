package com.sona.android.application.recording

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
    suspend fun cancel(jobId: String)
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

interface ImportedRecordingHistoryPort {
    suspend fun contains(historyId: String): Boolean
    suspend fun loadTranscript(historyId: String): List<TranscriptSegment> = emptyList()
    suspend fun saveImported(request: SaveImportedRecordingRequest): HistoryRecordingSummary
    suspend fun updateTranscript(historyId: String, segments: List<TranscriptSegment>)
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
) {
    suspend operator fun invoke(
        source: AudioImportSource,
        projectId: String? = null,
        projectName: String? = null,
    ): ScheduleAudioImportOutcome {
        if (source.locator.isBlank()) return ScheduleAudioImportOutcome.Failed
        return try {
            val settings = recognitionSettings.load()
            val engine = when (val selection = settings.batchSelection) {
                is AsrModelSelection.Local -> {
                    val model = settings.installedModels.firstOrNull { it.id == selection.modelId }
                        ?.takeIf { it.supports(AsrMode.BATCH) }
                        ?: return ScheduleAudioImportOutcome.NeedsConfiguration
                    AudioImportEngine.Local(model.id)
                }
                is AsrModelSelection.Online -> {
                    val configuration = batchCredentials.configuration.first()
                    if (configuration.statusFor(selection.providerId) != CredentialStatus.CONFIGURED) {
                        return ScheduleAudioImportOutcome.NeedsConfiguration
                    }
                    AudioImportEngine.Online(selection.providerId, selection.modelId)
                }
                null -> return ScheduleAudioImportOutcome.NeedsConfiguration
            }
            val job = AudioImportJob(
                id = recordingIds.nextRecordingId(),
                target = AudioImportTarget.NewImport(source),
                engine = engine,
                projectId = projectId?.trim()?.takeIf(String::isNotEmpty),
                projectName = projectName?.trim()?.takeIf(String::isNotEmpty),
            )
            jobs.enqueue(job)
            ScheduleAudioImportOutcome.Scheduled(job.id)
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            ScheduleAudioImportOutcome.Failed
        }
    }
}

class ScheduleAudioRetranscription(
    private val recognitionSettings: RecognitionSettingsPort,
    private val batchCredentials: BatchCredentialSettingsPort,
    private val recordingIds: RecordingIdPort,
    private val jobs: AudioImportJobPort,
) {
    suspend operator fun invoke(
        historyId: String,
        audioPath: String,
        displayName: String,
        durationMillis: Long,
        projectId: String? = null,
        projectName: String? = null,
    ): ScheduleAudioImportOutcome {
        if (historyId.isBlank() || audioPath.isBlank()) return ScheduleAudioImportOutcome.Failed
        return try {
            val settings = recognitionSettings.load()
            val engine = when (val selection = settings.batchSelection) {
                is AsrModelSelection.Local -> {
                    val model = settings.installedModels.firstOrNull { it.id == selection.modelId }
                        ?.takeIf { it.supports(AsrMode.BATCH) }
                        ?: return ScheduleAudioImportOutcome.NeedsConfiguration
                    AudioImportEngine.Local(model.id)
                }
                is AsrModelSelection.Online -> {
                    val configuration = batchCredentials.configuration.first()
                    if (configuration.statusFor(selection.providerId) != CredentialStatus.CONFIGURED) {
                        return ScheduleAudioImportOutcome.NeedsConfiguration
                    }
                    AudioImportEngine.Online(selection.providerId, selection.modelId)
                }
                null -> return ScheduleAudioImportOutcome.NeedsConfiguration
            }
            val job = AudioImportJob(
                id = recordingIds.nextRecordingId(),
                target = AudioImportTarget.ExistingRecording(
                    historyId = historyId,
                    audioPath = audioPath,
                    displayName = displayName,
                    durationMillis = durationMillis,
                ),
                engine = engine,
                projectId = projectId?.trim()?.takeIf(String::isNotEmpty),
                projectName = projectName?.trim()?.takeIf(String::isNotEmpty),
            )
            jobs.enqueue(job)
            ScheduleAudioImportOutcome.Scheduled(job.id)
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            ScheduleAudioImportOutcome.Failed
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
) {
    suspend operator fun invoke(
        job: AudioImportJob,
        progress: AudioImportProgressListener,
        allowTranscriptionWarning: Boolean,
    ): RunAudioImportOutcome {
        val target = job.target
        if (target is AudioImportTarget.NewImport && history.contains(job.id)) {
            transcoder.cleanup(job.id)
            return RunAudioImportOutcome.Completed(job.id, transcriptionWarning = false)
        }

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
            is AudioImportTarget.ExistingRecording -> PreparedImportedAudio(
                sourcePath = target.audioPath,
                normalizedWavPath = target.audioPath,
                displayName = target.displayName,
                durationMillis = target.durationMillis,
            )
        }

        progress.onProgress(AudioImportStage.TRANSCRIBING, null)
        var warning = false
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
            if (!allowTranscriptionWarning && error.retryable) return error.toOutcome()
            warning = true
            emptyList()
        } catch (_: Exception) {
            if (target is AudioImportTarget.ExistingRecording) {
                return RunAudioImportOutcome.RetryableFailure(AudioImportFailure.TRANSCRIPTION)
            }
            if (!allowTranscriptionWarning) {
                return RunAudioImportOutcome.RetryableFailure(AudioImportFailure.TRANSCRIPTION)
            }
            warning = true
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

        if (target is AudioImportTarget.ExistingRecording) {
            val original = history.loadTranscript(target.historyId)
            if (segments.isEmpty() || (original.isNotEmpty() && !segments.isCompleteReplacementFor(original))) {
                return RunAudioImportOutcome.RetryableFailure(AudioImportFailure.TRANSCRIPTION)
            }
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
                            segments = segments,
                            projectId = job.projectId,
                        ),
                    )
                    transcoder.cleanup(job.id)
                    job.id
                }
                is AudioImportTarget.ExistingRecording -> {
                    history.updateTranscript(target.historyId, segments)
                    target.historyId
                }
            }
            RunAudioImportOutcome.Completed(historyId, warning)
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
        val effectiveConfig = onlineConfigs.loadProviderConfigOrDefault(
            providerId = engine.providerId,
            modelId = engine.modelId,
        )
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
                language = "auto",
                config = effectiveConfig,
                hotwords = resolvedHotwords,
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
        val mergedHotwords = listOfNotNull(model.config.hotwords, resolvedHotwords)
            .flatMap { it.replace("\r\n", "\n").replace("\r", "\n").split("\n") }
            .mapNotNull { it.trim().takeIf(String::isNotEmpty) }
            .distinct()
            .joinToString("\n")
            .takeIf { it.isNotEmpty() }
        return localTranscription.transcribe(
            LocalBatchTranscriptionRequest(
                audioPath = prepared.normalizedWavPath,
                config = model.config.copy(hotwords = mergedHotwords),
                language = "auto",
                enableItn = true,
            ),
        ).segments
    }
}

private fun List<TranscriptSegment>.isCompleteReplacementFor(original: List<TranscriptSegment>): Boolean {
    if (isEmpty() || size != original.size) return false
    val originalIds = original.map { it.id }.toSet()
    return size == originalIds.size && map { it.id }.toSet() == originalIds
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
