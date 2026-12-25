package com.sona.android.adapters.uniffi.library

import com.sona.android.adapters.uniffi.recording.toApplication
import com.sona.android.adapters.uniffi.recording.toFfi
import com.sona.android.application.library.CommitTranscriptEditRequest
import com.sona.android.application.library.CommitTranscriptEditResult
import com.sona.android.application.library.TranscriptDiffRow
import com.sona.android.application.library.TranscriptDiffStatus
import com.sona.android.application.library.TranscriptEditException
import com.sona.android.application.library.TranscriptEditFailure
import com.sona.android.application.library.TranscriptEditOperation
import com.sona.android.application.library.TranscriptEditorPort
import com.sona.android.application.library.TranscriptSnapshot
import com.sona.android.application.library.TranscriptSnapshotReason
import com.sona.android.application.recording.TranscriptSegment
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.sona_uniffi_bind.FfiHistoryCommitTranscriptEditRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryCommitTranscriptEditResultV1
import uniffi.sona_uniffi_bind.FfiTranscriptDiffStatusV1
import uniffi.sona_uniffi_bind.FfiTranscriptEditOperationV1
import uniffi.sona_uniffi_bind.FfiTranscriptSnapshotMetadataV1
import uniffi.sona_uniffi_bind.applyTranscriptEditV1
import uniffi.sona_uniffi_bind.buildTranscriptDiffV1
import uniffi.sona_uniffi_bind.commitHistoryTranscriptEditV1
import uniffi.sona_uniffi_bind.restoreTranscriptDiffRowsV1

class UniffiTranscriptEditorAdapter(
    private val appDataDir: String,
    private val onLocalChange: () -> Unit = {},
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
) : TranscriptEditorPort {
    init { require(appDataDir.isNotBlank()) { "History app data directory must not be blank." } }

    override suspend fun compare(
        snapshot: List<TranscriptSegment>,
        current: List<TranscriptSegment>,
    ): List<TranscriptDiffRow> = withContext(ioDispatcher) {
        buildTranscriptDiffV1(snapshot.map(TranscriptSegment::toFfi), current.map(TranscriptSegment::toFfi)).map { row ->
            TranscriptDiffRow(
                id = row.id,
                status = when (row.status) {
                    FfiTranscriptDiffStatusV1.UNCHANGED -> TranscriptDiffStatus.UNCHANGED
                    FfiTranscriptDiffStatusV1.MODIFIED -> TranscriptDiffStatus.MODIFIED
                    FfiTranscriptDiffStatusV1.ADDED -> TranscriptDiffStatus.ADDED
                    FfiTranscriptDiffStatusV1.REMOVED -> TranscriptDiffStatus.REMOVED
                },
                snapshot = row.snapshotIndex?.let { snapshot[it.toInt()] },
                current = row.currentIndex?.let { current[it.toInt()] },
            )
        }
    }

    override suspend fun restoreRows(
        snapshot: List<TranscriptSegment>,
        current: List<TranscriptSegment>,
        selectedRowIds: Set<String>,
    ): List<TranscriptSegment> = withContext(ioDispatcher) {
        restoreTranscriptDiffRowsV1(
            snapshot.map(TranscriptSegment::toFfi), current.map(TranscriptSegment::toFfi), selectedRowIds.toList(),
        ).map { it.toApplication() }
    }

    override fun applyInline(segment: TranscriptSegment, operation: TranscriptEditOperation.Inline): TranscriptSegment = try {
        applyTranscriptEditV1(listOf(segment.toFfi()), operation.toFfi()).single().toApplication()
    } catch (error: Exception) {
        throw TranscriptEditException(TranscriptEditFailure.INVALID_EDIT, error)
    }

    override suspend fun apply(
        segments: List<TranscriptSegment>,
        operation: TranscriptEditOperation,
    ): List<TranscriptSegment> = mapFailure(TranscriptEditFailure.INVALID_EDIT) {
        withContext(ioDispatcher) {
            applyTranscriptEditV1(segments.map(TranscriptSegment::toFfi), operation.toFfi())
                .map { it.toApplication() }
        }
    }

    override suspend fun commit(request: CommitTranscriptEditRequest): CommitTranscriptEditResult =
        mapFailure(TranscriptEditFailure.PERSISTENCE) {
            val mapped = withContext(ioDispatcher) {
                commitHistoryTranscriptEditV1(
                    appDataDir,
                    FfiHistoryCommitTranscriptEditRequestV1(
                        historyId = request.historyId,
                        editSessionId = request.editSessionId,
                        baseSegments = request.baseSegments.map(TranscriptSegment::toFfi),
                        editedSegments = request.editedSegments.map(TranscriptSegment::toFfi),
                    ),
                ).toApplication()
            }
            if (mapped is CommitTranscriptEditResult.Committed) {
                onLocalChange()
            }
            mapped
        }
}

internal fun TranscriptEditOperation.toFfi(): FfiTranscriptEditOperationV1 = when (this) {
    is TranscriptEditOperation.UpdateText -> FfiTranscriptEditOperationV1.UpdateText(segmentId, text)
    is TranscriptEditOperation.UpdateTranslation ->
        FfiTranscriptEditOperationV1.UpdateTranslation(segmentId, translation)
    is TranscriptEditOperation.Delete -> FfiTranscriptEditOperationV1.Delete(segmentId)
    is TranscriptEditOperation.MergeNext -> FfiTranscriptEditOperationV1.MergeNext(segmentId)
    is TranscriptEditOperation.Split -> FfiTranscriptEditOperationV1.Split(
        segmentId,
        newSegmentId,
        leftText,
        rightText,
        leftTranslation,
        rightTranslation,
    )
}

internal fun FfiHistoryCommitTranscriptEditResultV1.toApplication(): CommitTranscriptEditResult = when (this) {
    FfiHistoryCommitTranscriptEditResultV1.Unchanged -> CommitTranscriptEditResult.Unchanged
    is FfiHistoryCommitTranscriptEditResultV1.Committed -> CommitTranscriptEditResult.Committed(snapshot?.toApplication())
    is FfiHistoryCommitTranscriptEditResultV1.Conflict -> CommitTranscriptEditResult.Conflict(
        currentSegments.map { it.toApplication() },
    )
}

internal fun FfiTranscriptSnapshotMetadataV1.toApplication() = TranscriptSnapshot(
    id = id,
    historyId = historyId,
    reason = when (reason) {
        uniffi.sona_uniffi_bind.FfiTranscriptSnapshotReasonV1.INITIAL -> TranscriptSnapshotReason.INITIAL
        uniffi.sona_uniffi_bind.FfiTranscriptSnapshotReasonV1.POLISH -> TranscriptSnapshotReason.POLISH
        uniffi.sona_uniffi_bind.FfiTranscriptSnapshotReasonV1.TRANSLATE -> TranscriptSnapshotReason.TRANSLATE
        uniffi.sona_uniffi_bind.FfiTranscriptSnapshotReasonV1.RETRANSCRIBE -> TranscriptSnapshotReason.RETRANSCRIBE
        uniffi.sona_uniffi_bind.FfiTranscriptSnapshotReasonV1.RESTORE -> TranscriptSnapshotReason.RESTORE
        uniffi.sona_uniffi_bind.FfiTranscriptSnapshotReasonV1.MANUAL_EDIT -> TranscriptSnapshotReason.MANUAL_EDIT
        uniffi.sona_uniffi_bind.FfiTranscriptSnapshotReasonV1.SPEAKER_EDIT -> TranscriptSnapshotReason.SPEAKER_EDIT
        uniffi.sona_uniffi_bind.FfiTranscriptSnapshotReasonV1.MANUAL_CHECKPOINT -> TranscriptSnapshotReason.MANUAL_CHECKPOINT
    },
    createdAtEpochMillis = createdAt.toLong().also { require(it >= 0) },
    segmentCount = segmentCount.toLong().also { require(it >= 0) },
    label = label,
    pinned = pinned,
    matchesCurrent = matchesCurrent,
)

private suspend inline fun <T> mapFailure(
    failure: TranscriptEditFailure,
    crossinline operation: suspend () -> T,
): T = try {
    operation()
} catch (error: CancellationException) {
    throw error
} catch (error: Exception) {
    throw TranscriptEditException(failure, error)
}
