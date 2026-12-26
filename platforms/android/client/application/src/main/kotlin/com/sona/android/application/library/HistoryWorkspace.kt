package com.sona.android.application.library

import com.sona.android.application.recording.TranscriptSegment

const val MAX_LIBRARY_PAGE_SIZE = 200

enum class HistoryItemStatus { DRAFT, COMPLETE }
enum class HistoryItemKind { RECORDING, BATCH }
enum class HistoryFilterType { ALL, RECORDING, BATCH }
enum class HistoryDateFilter { ALL, TODAY, WEEK, MONTH }
enum class HistorySortOrder { NEWEST, OLDEST, DURATION_DESC, DURATION_ASC, TITLE_ASC }
enum class TranscriptSnapshotReason {
    INITIAL,
    POLISH,
    TRANSLATE,
    RETRANSCRIBE,
    RESTORE,
    MANUAL_EDIT,
    SPEAKER_EDIT,
    MANUAL_CHECKPOINT,
}

sealed interface HistoryScope {
    data object All : HistoryScope
    data object Inbox : HistoryScope
    data object Trash : HistoryScope
    data class Project(val projectId: String) : HistoryScope
}

data class HistoryWorkspaceQuery(
    val scope: HistoryScope = HistoryScope.All,
    val query: String = "",
    val filterType: HistoryFilterType = HistoryFilterType.ALL,
    val dateFilter: HistoryDateFilter = HistoryDateFilter.ALL,
    val sortOrder: HistorySortOrder = HistorySortOrder.NEWEST,
    val offset: Int = 0,
    val limit: Int = 30,
)

data class HistorySearchMatch(
    val field: String,
    val snippet: String,
    val highlightStart: Int,
    val highlightEnd: Int,
)

data class HistoryItem(
    val historyId: String,
    val title: String,
    val timestampEpochMillis: Long,
    val durationMillis: Long,
    val previewText: String,
    val status: HistoryItemStatus,
    val kind: HistoryItemKind,
    val projectId: String? = null,
    val deletedAtEpochMillis: Long? = null,
    val audioPath: String = "",
    val audioAvailable: Boolean = false,
    val icon: String? = null,
    val searchMatch: HistorySearchMatch? = null,
)

data class HistoryWorkspaceSummary(
    val totalItems: Long,
    val totalDurationMillis: Long,
    val latestTimestampEpochMillis: Long?,
    val recordingCount: Long,
    val batchCount: Long,
)

data class HistoryWorkspaceCounts(
    val inbox: Long,
    val trash: Long,
    val byProjectId: Map<String, Long>,
)

data class HistoryWorkspacePage(
    val items: List<HistoryItem>,
    val filteredItemCount: Long,
    val hasMore: Boolean,
    val summary: HistoryWorkspaceSummary,
    val counts: HistoryWorkspaceCounts,
)

data class TranscriptSnapshot(
    val id: String,
    val historyId: String,
    val reason: TranscriptSnapshotReason,
    val createdAtEpochMillis: Long,
    val segmentCount: Long,
    val label: String? = null,
    val pinned: Boolean = false,
    val matchesCurrent: Boolean = false,
)

sealed interface SnapshotLabelPatch {
    data object Unchanged : SnapshotLabelPatch
    data class Set(val value: String?) : SnapshotLabelPatch
}

data class TranscriptSnapshotDetail(
    val metadata: TranscriptSnapshot,
    val segments: List<TranscriptSegment>,
)

interface HistoryWorkspacePort : TranscriptChangePort {
    suspend fun query(request: HistoryWorkspaceQuery): HistoryWorkspacePage
    suspend fun loadItem(historyId: String): HistoryItem? = null
    suspend fun loadTranscript(historyId: String): List<TranscriptSegment>
    suspend fun updateTitle(historyId: String, title: String)
    suspend fun updateProjectAssignment(ids: List<String>, projectId: String?)
    suspend fun trash(ids: List<String>, deletedAtEpochMillis: Long)
    suspend fun restore(ids: List<String>)
    suspend fun purge(ids: List<String>)
    suspend fun listSnapshots(historyId: String): List<TranscriptSnapshot>
    suspend fun loadSnapshot(historyId: String, snapshotId: String): TranscriptSnapshotDetail?
    suspend fun createManualSnapshot(
        historyId: String,
        segments: List<TranscriptSegment>,
        label: String? = null,
        pinned: Boolean = false,
    ): TranscriptSnapshot = error("Manual snapshot creation is unavailable")
    suspend fun updateSnapshotMeta(
        historyId: String,
        snapshotId: String,
        label: SnapshotLabelPatch = SnapshotLabelPatch.Unchanged,
        pinned: Boolean? = null,
    ): TranscriptSnapshot = error("Snapshot metadata update is unavailable")
    suspend fun deleteSnapshot(historyId: String, snapshotId: String) {
        error("Snapshot deletion is unavailable")
    }
}

/** Page through the shared workspace query, never a separately filtered Android list.
 * Do not publish a partial selection if rows moved between pages during sync.
 */
suspend fun HistoryWorkspacePort.selectMatchingIds(query: HistoryWorkspaceQuery): Set<String> {
    val seen = mutableSetOf<String>()
    val selected = linkedSetOf<String>()
    var total: Long? = null
    do {
        val page = this.query(query.copy(offset = seen.size, limit = MAX_LIBRARY_PAGE_SIZE))
        if (total == null) total = page.filteredItemCount
        check(total == page.filteredItemCount && (!page.hasMore || page.items.isNotEmpty()))
        for (item in page.items) {
            check(item.historyId.isNotBlank() && seen.add(item.historyId))
            if (item.status == HistoryItemStatus.COMPLETE) selected.add(item.historyId)
        }
        check(seen.size.toLong() <= page.filteredItemCount)
    } while (page.hasMore)
    check(seen.size.toLong() == total)
    return selected
}
