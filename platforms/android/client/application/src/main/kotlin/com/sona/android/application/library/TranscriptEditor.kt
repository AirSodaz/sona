package com.sona.android.application.library

import com.sona.android.application.recording.TranscriptSegment

sealed interface TranscriptEditOperation {
    sealed interface Inline : TranscriptEditOperation { val segmentId: String }
    data class UpdateText(override val segmentId: String, val text: String) : Inline
    data class UpdateTranslation(override val segmentId: String, val translation: String?) : Inline
    data class Delete(val segmentId: String) : TranscriptEditOperation
    data class MergeNext(val segmentId: String) : TranscriptEditOperation
    data class Split(
        val segmentId: String,
        val newSegmentId: String,
        val leftText: String,
        val rightText: String,
        val leftTranslation: String?,
        val rightTranslation: String?,
    ) : TranscriptEditOperation
}

data class CommitTranscriptEditRequest(
    val historyId: String,
    val editSessionId: String,
    val baseSegments: List<TranscriptSegment>,
    val editedSegments: List<TranscriptSegment>,
)

sealed interface CommitTranscriptEditResult {
    data object Unchanged : CommitTranscriptEditResult
    data class Committed(val snapshot: TranscriptSnapshot? = null) : CommitTranscriptEditResult
    data class Conflict(val currentSegments: List<TranscriptSegment>) : CommitTranscriptEditResult
}

enum class TranscriptEditFailure { INVALID_EDIT, NOT_FOUND, PERSISTENCE }

class TranscriptEditException(
    val failure: TranscriptEditFailure,
    cause: Throwable? = null,
) : Exception(failure.name, cause)

interface TranscriptChangePort {
    suspend fun commitTranscriptChange(
        historyId: String,
        reason: TranscriptSnapshotReason,
        baseSegments: List<TranscriptSegment>,
        segments: List<TranscriptSegment>,
        snapshotLabel: String? = null,
    ): CommitTranscriptEditResult
}

enum class TranscriptDiffStatus { UNCHANGED, MODIFIED, ADDED, REMOVED }

data class TranscriptDiffRow(
    val id: String,
    val status: TranscriptDiffStatus,
    val snapshot: TranscriptSegment?,
    val current: TranscriptSegment?,
)

interface TranscriptEditorPort {
    /** Immediate editor feedback: only the touched segment crosses the binding per keystroke. */
    fun applyInline(segment: TranscriptSegment, operation: TranscriptEditOperation.Inline): TranscriptSegment

    suspend fun compare(
        snapshot: List<TranscriptSegment>,
        current: List<TranscriptSegment>,
    ): List<TranscriptDiffRow>

    suspend fun restoreRows(
        snapshot: List<TranscriptSegment>,
        current: List<TranscriptSegment>,
        selectedRowIds: Set<String>,
    ): List<TranscriptSegment>

    suspend fun apply(
        segments: List<TranscriptSegment>,
        operation: TranscriptEditOperation,
    ): List<TranscriptSegment>

    suspend fun commit(request: CommitTranscriptEditRequest): CommitTranscriptEditResult
}

data class HistoryMediaSource(val nativePath: String)

interface HistoryMediaSourcePort {
    suspend fun resolve(historyId: String): HistoryMediaSource?
}
