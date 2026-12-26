package com.sona.android.application.recording

import com.sona.android.application.library.CommitTranscriptEditResult
import com.sona.android.application.library.TranscriptSnapshotReason
import com.sona.android.application.vocabulary.VocabularyConfigPort
import com.sona.android.application.vocabulary.YamlDictionaryCodec
import kotlin.math.roundToLong
import kotlinx.coroutines.CancellationException

enum class CloudTranscriptionFailure {
    MISSING_CREDENTIAL,
    MISSING_AUDIO,
    TRANSCRIPTION_FAILED,
    EMPTY_TRANSCRIPT,
    PERSISTENCE_FAILED,
    TRANSCRIPT_CONFLICT,
}

data class CloudTranscriptionRequest(
    val historyId: String,
    val audioPath: String,
    val audioAvailable: Boolean,
    val isDraft: Boolean,
    val projectId: String? = null,
    val projectName: String? = null,
)

sealed interface CloudTranscriptionOutcome {
    val historyId: String

    data class Completed(
        override val historyId: String,
        val providerId: String,
        val segments: List<TranscriptSegment>,
    ) : CloudTranscriptionOutcome

    data class Failed(
        override val historyId: String,
        val reason: CloudTranscriptionFailure,
    ) : CloudTranscriptionOutcome
}

/**
 * Re-transcribes an already recorded audio file through a cloud batch provider
 * and persists the result. A draft is completed with the reported audio
 * duration; a saved recording keeps its duration and only replaces the
 * transcript.
 */
class TranscribeRecordingWithCloud(
    private val credentials: BatchCredentialResolverPort,
    private val transcription: OnlineBatchTranscriptionPort,
    private val history: RecordingHistoryPort,
    private val language: String = DEFAULT_LANGUAGE,
    private val onlineConfigs: OnlineAsrConfigPort? = null,
    private val recognitionSettings: RecognitionSettingsPort? = null,
    private val vocabularyConfig: VocabularyConfigPort? = null,
) {
    suspend operator fun invoke(request: CloudTranscriptionRequest): CloudTranscriptionOutcome {
        require(request.historyId.isNotBlank()) { "History ID must not be blank." }
        if (!request.audioAvailable || request.audioPath.isBlank()) {
            return request.failed(CloudTranscriptionFailure.MISSING_AUDIO)
        }

        val source = history.retainedAudioPath(request.historyId)
            ?: return request.failed(CloudTranscriptionFailure.MISSING_AUDIO)
        val batchSelection = try {
            recognitionSettings?.load()?.batchSelection as? AsrModelSelection.Online
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            null
        }
        val active = try {
            if (batchSelection != null) {
                credentials.load(batchSelection.providerId)?.let { credential ->
                    ActiveBatchCredential(
                        providerId = batchSelection.providerId,
                        credential = credential,
                    )
                }
            } else {
                credentials.loadActive()
            }
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            return request.failed(CloudTranscriptionFailure.MISSING_CREDENTIAL)
        }
        if (active == null || active.credential.apiKey.isBlank()) {
            return request.failed(CloudTranscriptionFailure.MISSING_CREDENTIAL)
        }

        val providerConfig = onlineConfigs.loadProviderConfigOrDefault(
            providerId = active.providerId,
            modelId = batchSelection?.modelId,
        )

        val resolvedTerms = try {
            vocabularyConfig?.resolveTermsForProject(
                projectId = request.projectId,
                projectName = request.projectName,
            )
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            null
        }
        val onlineHotwords = resolvedTerms?.hotwords
            ?.let(YamlDictionaryCodec::stripHotwordWeights)
            ?.joinToString("\n")
            ?.takeIf(String::isNotBlank)

        val baseline = if (request.isDraft) null else try {
            history.loadTranscript(request.historyId)
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            return request.failed(CloudTranscriptionFailure.PERSISTENCE_FAILED)
        }
        val result = try {
            transcription.transcribe(
                OnlineBatchTranscriptionRequest(
                    audioPath = source,
                    providerId = active.providerId,
                    credential = active.credential,
                    language = language,
                    config = providerConfig,
                    hotwords = onlineHotwords,
                ),
            )
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            return request.failed(CloudTranscriptionFailure.TRANSCRIPTION_FAILED)
        }

        // An empty cloud result must never replace a transcript that already exists.
        if (result.segments.isEmpty()) {
            return request.failed(CloudTranscriptionFailure.EMPTY_TRANSCRIPT)
        }
        val processedSegments = if (vocabularyConfig != null) {
            try {
                vocabularyConfig.applyTextReplacementsToSegments(
                    segments = result.segments,
                    projectId = request.projectId,
                    projectName = request.projectName,
                )
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                result.segments
            }
        } else {
            result.segments
        }

        if (processedSegments.none { it.text.isNotBlank() }) {
            return request.failed(CloudTranscriptionFailure.EMPTY_TRANSCRIPT)
        }
        try {
            if (request.isDraft) {
                history.completeLiveDraft(
                    CompleteLiveDraftRequest(
                        historyId = request.historyId,
                        segments = processedSegments,
                        durationMillis = result.audioDurationMillis.toDurationMillis(),
                    ),
                )
            } else {
                val rawLabel = listOfNotNull(
                    active.providerId.takeIf(String::isNotBlank),
                    batchSelection?.modelId?.takeIf(String::isNotBlank),
                ).joinToString(" · ").takeIf(String::isNotBlank)
                val snapshotLabel = rawLabel?.trim()?.let { trimmed ->
                    if (trimmed.length <= 120) trimmed
                    else {
                        val end = if (trimmed[119].isHighSurrogate()) 119 else 120
                        trimmed.substring(0, end).trimEnd().takeIf(String::isNotEmpty)
                    }
                }
                val commit = history.commitTranscriptChange(
                    request.historyId,
                    TranscriptSnapshotReason.RETRANSCRIBE,
                    checkNotNull(baseline),
                    processedSegments,
                    snapshotLabel = snapshotLabel,
                )
                if (commit is CommitTranscriptEditResult.Conflict) {
                    return request.failed(CloudTranscriptionFailure.TRANSCRIPT_CONFLICT)
                }
            }
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            return request.failed(CloudTranscriptionFailure.PERSISTENCE_FAILED)
        }

        return CloudTranscriptionOutcome.Completed(
            historyId = request.historyId,
            providerId = active.providerId,
            segments = processedSegments,
        )
    }

    private fun CloudTranscriptionRequest.failed(
        reason: CloudTranscriptionFailure,
    ): CloudTranscriptionOutcome = CloudTranscriptionOutcome.Failed(historyId, reason)

    private fun Double.toDurationMillis(): Long = if (isFinite() && this > 0.0) {
        coerceAtMost(MAX_DURATION_MILLIS).roundToLong()
    } else {
        0L
    }

    companion object {
        const val DEFAULT_LANGUAGE = "auto"
        private const val MAX_DURATION_MILLIS = 1_000_000_000_000.0
    }
}
