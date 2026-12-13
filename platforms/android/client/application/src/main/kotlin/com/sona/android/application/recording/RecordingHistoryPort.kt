package com.sona.android.application.recording

import com.sona.android.application.library.HistoryMediaSourcePort
import com.sona.android.application.library.TranscriptChangePort
import kotlinx.coroutines.CancellationException

data class CreateLiveDraftRequest(
    val recordingId: String,
    val audioExtension: String,
    val projectId: String? = null,
)

data class RecordingDraft(
    val historyId: String,
    val destination: RecordingDestination,
)

data class CompleteLiveDraftRequest(
    val historyId: String,
    val segments: List<TranscriptSegment>,
    val durationMillis: Long,
)

data class HistoryRecordingSummary(
    val historyId: String,
)

interface RetranscriptionHistoryPort : TranscriptChangePort, HistoryMediaSourcePort {
    suspend fun loadTranscript(historyId: String): List<TranscriptSegment>
}

interface RecordingHistoryPort : RetranscriptionHistoryPort {
    suspend fun createLiveDraft(request: CreateLiveDraftRequest): RecordingDraft

    suspend fun checkpointTranscript(
        historyId: String,
        segments: List<TranscriptSegment>,
    )

    suspend fun completeLiveDraft(request: CompleteLiveDraftRequest): HistoryRecordingSummary
    suspend fun deleteDraft(historyId: String)
}

/** Queue payloads and list metadata contain storage-relative paths, not provider inputs. */
internal suspend fun RetranscriptionHistoryPort.retainedAudioPath(historyId: String): String? = try {
    resolve(historyId)?.nativePath?.takeIf(String::isNotBlank)
} catch (error: CancellationException) {
    throw error
} catch (_: Exception) {
    null
}
