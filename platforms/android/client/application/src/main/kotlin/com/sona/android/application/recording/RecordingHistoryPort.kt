package com.sona.android.application.recording

import com.sona.android.application.library.TranscriptChangePort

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

interface RetranscriptionHistoryPort : TranscriptChangePort {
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
