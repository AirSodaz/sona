package com.sona.android.adapters.uniffi.recording

import com.sona.android.adapters.uniffi.library.toApplication
import com.sona.android.application.library.CommitTranscriptEditResult
import com.sona.android.application.library.HistoryDateFilter
import com.sona.android.application.library.HistoryFilterType
import com.sona.android.application.library.HistoryItem
import com.sona.android.application.library.HistoryItemKind
import com.sona.android.application.library.HistoryItemStatus
import com.sona.android.application.library.HistoryMediaSource
import com.sona.android.application.library.HistoryScope
import com.sona.android.application.library.HistorySearchMatch
import com.sona.android.application.library.HistorySortOrder
import com.sona.android.application.library.HistoryWorkspaceCounts
import com.sona.android.application.library.HistoryWorkspacePage
import com.sona.android.application.library.HistoryWorkspacePort
import com.sona.android.application.library.HistoryWorkspaceQuery
import com.sona.android.application.library.HistoryWorkspaceSummary
import com.sona.android.application.library.MAX_LIBRARY_PAGE_SIZE
import com.sona.android.application.library.SnapshotLabelPatch
import com.sona.android.application.library.TranscriptSnapshot
import com.sona.android.application.library.TranscriptSnapshotDetail
import com.sona.android.application.library.TranscriptSnapshotReason
import com.sona.android.application.llm.LlmHistorySummaryPort
import com.sona.android.application.llm.LlmSummary
import com.sona.android.application.recording.CompleteLiveDraftRequest
import com.sona.android.application.recording.CreateLiveDraftRequest
import com.sona.android.application.recording.HistoryRecordingSummary
import com.sona.android.application.recording.ImportedRecordingHistoryPort
import com.sona.android.application.recording.RecordingDestination
import com.sona.android.application.recording.RecordingDraft
import com.sona.android.application.recording.RecordingHistoryPort
import com.sona.android.application.recording.SaveImportedRecordingRequest
import com.sona.android.application.recording.TranscriptSegment
import kotlin.math.roundToLong
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.sona_uniffi_bind.FfiHistoryAudioStatusV1
import uniffi.sona_uniffi_bind.FfiHistoryCompleteLiveDraftRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryCreateLiveDraftRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryCreateTranscriptSnapshotRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryDeleteItemsRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryDeleteTranscriptSnapshotRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryDraftSourcePatchV1
import uniffi.sona_uniffi_bind.FfiHistoryItemKindV1
import uniffi.sona_uniffi_bind.FfiHistoryItemMetaPatchV1
import uniffi.sona_uniffi_bind.FfiHistoryItemRecordV1
import uniffi.sona_uniffi_bind.FfiHistoryItemStatusV1
import uniffi.sona_uniffi_bind.FfiHistorySaveImportedFileRequestV1
import uniffi.sona_uniffi_bind.FfiHistorySummaryPayloadV1
import uniffi.sona_uniffi_bind.FfiHistoryTrashItemsRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryUpdateItemMetaRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryUpdateProjectAssignmentsRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryUpdateTranscriptRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryUpdateTranscriptSnapshotMetaRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryWorkspaceDateFilterV1
import uniffi.sona_uniffi_bind.FfiHistoryWorkspaceFilterTypeV1
import uniffi.sona_uniffi_bind.FfiHistoryWorkspaceQueryRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryWorkspaceScopeV1
import uniffi.sona_uniffi_bind.FfiHistoryWorkspaceSortOrderV1
import uniffi.sona_uniffi_bind.FfiStringPatchV1
import uniffi.sona_uniffi_bind.FfiTranscriptSegment
import uniffi.sona_uniffi_bind.FfiTranscriptSnapshotMetadataV1
import uniffi.sona_uniffi_bind.FfiTranscriptSnapshotReasonV1
import uniffi.sona_uniffi_bind.FfiTranscriptSummaryRecordV1
import uniffi.sona_uniffi_bind.resolveHistoryAudioSourceV1
import uniffi.sona_uniffi_bind.summarySourceFingerprintFromTranscriptV1

class UniffiRecordingHistoryAdapter internal constructor(
    private val appDataDir: String,
    private val bindings: UniffiHistoryBindings,
    private val onLocalChange: () -> Unit = {},
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
) : RecordingHistoryPort, HistoryWorkspacePort, ImportedRecordingHistoryPort, LlmHistorySummaryPort {
    constructor(
        appDataDir: String,
        onLocalChange: () -> Unit = {},
        ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    ) : this(appDataDir, GeneratedUniffiHistoryBindings, onLocalChange, ioDispatcher)

    init {
        require(appDataDir.isNotBlank()) { "History app data directory must not be blank." }
    }

    override suspend fun resolve(historyId: String): HistoryMediaSource? = withContext(ioDispatcher) {
        require(historyId.isNotBlank())
        resolveHistoryAudioSourceV1(appDataDir, historyId)?.let(::HistoryMediaSource)
    }

    override suspend fun createLiveDraft(request: CreateLiveDraftRequest): RecordingDraft =
        withContext(ioDispatcher) {
            val response = bindings.createLiveDraft(
                appDataDir,
                FfiHistoryCreateLiveDraftRequestV1(
                    id = request.recordingId,
                    audioExtension = request.audioExtension,
                    projectId = request.projectId,
                    icon = null,
                ),
            )
            RecordingDraft(
                historyId = response.item.id,
                destination = RecordingDestination(response.audioAbsolutePath),
            )
        }

    override suspend fun checkpointTranscript(
        historyId: String,
        segments: List<TranscriptSegment>,
    ) {
        withContext(ioDispatcher) {
            bindings.updateTranscript(
                appDataDir,
                FfiHistoryUpdateTranscriptRequestV1(
                    historyId = historyId,
                    segments = segments.map(TranscriptSegment::toFfi),
                ),
            )
        }
    }

    override suspend fun completeLiveDraft(
        request: CompleteLiveDraftRequest,
    ): HistoryRecordingSummary {
        val response = withContext(ioDispatcher) {
            bindings.completeLiveDraft(
                appDataDir,
                FfiHistoryCompleteLiveDraftRequestV1(
                    historyId = request.historyId,
                    segments = request.segments.map(TranscriptSegment::toFfi),
                    duration = request.durationMillis / 1_000.0,
                ),
            )
        }
        onLocalChange()
        return HistoryRecordingSummary(historyId = response.id)
    }

    override suspend fun deleteDraft(historyId: String) {
        withContext(ioDispatcher) {
            bindings.purgeItems(
                appDataDir,
                FfiHistoryDeleteItemsRequestV1(ids = listOf(historyId)),
            )
        }
        onLocalChange()
    }

    override suspend fun query(request: HistoryWorkspaceQuery): HistoryWorkspacePage {
        require(request.offset >= 0) { "History offset must not be negative." }
        require(request.limit in 1..MAX_LIBRARY_PAGE_SIZE) {
            "History limit must be between 1 and $MAX_LIBRARY_PAGE_SIZE."
        }
        return withContext(ioDispatcher) {
            val response = bindings.queryWorkspace(
                appDataDir,
                FfiHistoryWorkspaceQueryRequestV1(
                    scope = request.scope.toFfi(),
                    query = request.query,
                    filterType = request.filterType.toFfi(),
                    dateFilter = request.dateFilter.toFfi(),
                    sortOrder = request.sortOrder.toFfi(),
                    limit = request.limit.toULong(),
                    offset = request.offset.toULong(),
                ),
            )
            val matches = response.searchMatches.associate { entry ->
                entry.historyId to entry.searchMatch?.let { match ->
                    HistorySearchMatch(
                        field = match.matchedField,
                        snippet = match.displaySnippet.text,
                        highlightStart = match.displaySnippet.highlightStart.toIntChecked("Search highlight start"),
                        highlightEnd = match.displaySnippet.highlightEnd.toIntChecked("Search highlight end"),
                    )
                }
            }
            HistoryWorkspacePage(
                items = response.filteredItems.map { it.toApplication(matches[it.id]) },
                filteredItemCount = response.filteredItemCount.toLongChecked("Filtered item count"),
                hasMore = response.hasMore,
                summary = HistoryWorkspaceSummary(
                    totalItems = response.summary.totalItems.toLongChecked("History total"),
                    totalDurationMillis = (response.summary.totalDuration.coerceAtLeast(0.0) * 1_000.0).roundToLong(),
                    latestTimestampEpochMillis = response.summary.latestTimestamp?.toLongChecked("Latest timestamp"),
                    recordingCount = response.summary.recordingCount.toLongChecked("Recording count"),
                    batchCount = response.summary.batchCount.toLongChecked("Batch count"),
                ),
                counts = HistoryWorkspaceCounts(
                    inbox = response.itemCounts.inbox.toLongChecked("Inbox count"),
                    trash = response.itemCounts.trash.toLongChecked("Trash count"),
                    byProjectId = response.itemCounts.byProjectId.associate { it.projectId to it.count.toLongChecked("Project count") },
                ),
            )
        }
    }

    override suspend fun loadItem(historyId: String): HistoryItem? {
        require(historyId.isNotBlank()) { "History ID must not be blank." }
        return withContext(ioDispatcher) {
            bindings.getHistoryItem(appDataDir, historyId)?.toApplication()
        }
    }

    override suspend fun loadTranscript(historyId: String): List<TranscriptSegment> {
        require(historyId.isNotBlank()) { "History ID must not be blank." }
        return withContext(ioDispatcher) {
            bindings.loadTranscript(appDataDir, historyId)
                .orEmpty()
                .map(FfiTranscriptSegment::toApplication)
        }
    }

    override suspend fun contains(historyId: String): Boolean {
        require(historyId.isNotBlank()) { "History ID must not be blank." }
        return withContext(ioDispatcher) {
            bindings.loadTranscript(appDataDir, historyId) != null
        }
    }

    override suspend fun saveImported(
        request: SaveImportedRecordingRequest,
    ): HistoryRecordingSummary {
        require(request.historyId.isNotBlank()) { "History ID must not be blank." }
        require(request.normalizedWavPath.isNotBlank()) { "Imported WAV path must not be blank." }
        val sourceName = request.displayName
            .substringAfterLast('/')
            .substringAfterLast('\\')
            .ifBlank { "Imported audio.wav" }
        val response = withContext(ioDispatcher) {
            bindings.saveImported(
                appDataDir,
                FfiHistorySaveImportedFileRequestV1(
                    id = request.historyId,
                    sourcePath = sourceName,
                    segments = request.segments.map(TranscriptSegment::toFfi),
                    duration = request.durationMillis.coerceAtLeast(0L) / 1_000.0,
                    projectId = request.projectId?.trim()?.takeIf(String::isNotEmpty),
                    convertedSourcePath = request.normalizedWavPath,
                ),
            )
        }
        onLocalChange()
        return HistoryRecordingSummary(response.id)
    }

    override suspend fun updateTitle(historyId: String, title: String) {
        require(historyId.isNotBlank()) { "History ID must not be blank." }
        withContext(ioDispatcher) {
            bindings.updateItemMeta(
                appDataDir,
                FfiHistoryUpdateItemMetaRequestV1(
                    historyId,
                    FfiHistoryItemMetaPatchV1(
                        timestamp = null,
                        duration = null,
                        audioPath = null,
                        audioStatus = null,
                        transcriptPath = null,
                        title = title.trim(),
                        previewText = null,
                        icon = FfiStringPatchV1.Unchanged,
                        kind = null,
                        searchContent = null,
                        status = null,
                        draftSource = FfiHistoryDraftSourcePatchV1.Unchanged,
                    ),
                ),
            )
        }
        onLocalChange()
    }

    override suspend fun updateProjectAssignment(ids: List<String>, projectId: String?) {
        require(ids.isNotEmpty() && ids.none(String::isBlank)) { "History IDs must not be empty." }
        withContext(ioDispatcher) {
            bindings.updateProjectAssignments(
                appDataDir,
                FfiHistoryUpdateProjectAssignmentsRequestV1(ids, projectId),
            )
        }
        onLocalChange()
    }

    override suspend fun trash(ids: List<String>, deletedAtEpochMillis: Long) {
        withContext(ioDispatcher) {
            bindings.trashItems(appDataDir, FfiHistoryTrashItemsRequestV1(ids, deletedAtEpochMillis.toULong()))
        }
        onLocalChange()
    }

    override suspend fun restore(ids: List<String>) {
        withContext(ioDispatcher) {
            bindings.restoreItems(appDataDir, FfiHistoryDeleteItemsRequestV1(ids))
        }
        onLocalChange()
    }

    override suspend fun purge(ids: List<String>) {
        withContext(ioDispatcher) {
            bindings.purgeItems(appDataDir, FfiHistoryDeleteItemsRequestV1(ids))
        }
        onLocalChange()
    }

    override suspend fun listSnapshots(historyId: String): List<TranscriptSnapshot> =
        withContext(ioDispatcher) {
            bindings.listSnapshots(appDataDir, historyId).map(FfiTranscriptSnapshotMetadataV1::toApplication)
        }

    override suspend fun loadSnapshot(historyId: String, snapshotId: String): TranscriptSnapshotDetail? =
        withContext(ioDispatcher) {
            bindings.loadSnapshot(appDataDir, historyId, snapshotId)?.let {
                TranscriptSnapshotDetail(
                    metadata = it.metadata.toApplication(),
                    segments = it.segments.map(FfiTranscriptSegment::toApplication),
                )
            }
        }

    override suspend fun createManualSnapshot(
        historyId: String,
        segments: List<TranscriptSegment>,
        label: String?,
        pinned: Boolean,
    ): TranscriptSnapshot {
        val created = withContext(ioDispatcher) {
            bindings.createSnapshot(
                appDataDir,
                FfiHistoryCreateTranscriptSnapshotRequestV1(
                    historyId = historyId,
                    reason = FfiTranscriptSnapshotReasonV1.MANUAL_CHECKPOINT,
                    segments = segments.map(TranscriptSegment::toFfi),
                    label = label?.trim()?.takeIf(String::isNotEmpty),
                    pinned = pinned,
                    allowDuplicate = true,
                ),
            ).toApplication()
        }
        onLocalChange()
        return created
    }

    override suspend fun updateSnapshotMeta(
        historyId: String,
        snapshotId: String,
        label: SnapshotLabelPatch,
        pinned: Boolean?,
    ): TranscriptSnapshot {
        val labelPatch = when (label) {
            SnapshotLabelPatch.Unchanged -> FfiStringPatchV1.Unchanged
            is SnapshotLabelPatch.Set -> {
                val trimmed = label.value?.trim()?.takeIf(String::isNotEmpty)
                if (trimmed == null) FfiStringPatchV1.Clear else FfiStringPatchV1.Set(trimmed)
            }
        }
        val updated = withContext(ioDispatcher) {
            bindings.updateSnapshotMeta(
                appDataDir,
                FfiHistoryUpdateTranscriptSnapshotMetaRequestV1(
                    historyId = historyId,
                    snapshotId = snapshotId,
                    label = labelPatch,
                    pinned = pinned,
                ),
            ).toApplication()
        }
        onLocalChange()
        return updated
    }

    override suspend fun deleteSnapshot(historyId: String, snapshotId: String) {
        withContext(ioDispatcher) {
            bindings.deleteSnapshot(
                appDataDir,
                FfiHistoryDeleteTranscriptSnapshotRequestV1(
                    historyId = historyId,
                    snapshotId = snapshotId,
                ),
            )
        }
        onLocalChange()
    }

    override suspend fun summarySourceFingerprint(segments: List<TranscriptSegment>): String =
        withContext(ioDispatcher) { summarySourceFingerprintFromTranscriptV1(segments.map(TranscriptSegment::toFfi)) }

    override suspend fun loadSummary(historyId: String): LlmSummary? =
        withContext(ioDispatcher) {
            bindings.loadSummary(appDataDir, historyId)?.record?.let {
                LlmSummary(it.templateId, it.content, it.generatedAt, it.sourceFingerprint)
            }
        }

    override suspend fun saveSummary(historyId: String, summary: LlmSummary) {
        withContext(ioDispatcher) {
            bindings.saveSummary(appDataDir, historyId, summary.toPayload())
        }
        onLocalChange()
    }

    override suspend fun saveMissingSummary(historyId: String, summary: LlmSummary): Boolean {
        val saved = withContext(ioDispatcher) { bindings.saveMissingSummary(appDataDir, historyId, summary.toPayload()) }
        if (saved) onLocalChange()
        return saved
    }

    private fun LlmSummary.toPayload() = FfiHistorySummaryPayloadV1(
        templateId, FfiTranscriptSummaryRecordV1(templateId, content, generatedAt, sourceFingerprint),
    )

    override suspend fun deleteSummary(historyId: String) {
        withContext(ioDispatcher) { bindings.deleteSummary(appDataDir, historyId) }
        onLocalChange()
    }

    override suspend fun commitTranscriptChange(
        historyId: String,
        reason: TranscriptSnapshotReason,
        baseSegments: List<TranscriptSegment>,
        segments: List<TranscriptSegment>,
        snapshotLabel: String?,
    ): CommitTranscriptEditResult {
        val result = withContext(ioDispatcher) {
            bindings.commitTranscriptChange(
                appDataDir, historyId, reason.toFfi(),
                baseSegments.map(TranscriptSegment::toFfi), segments.map(TranscriptSegment::toFfi),
                snapshotLabel,
            ).toApplication()
        }
        if (result is CommitTranscriptEditResult.Committed) onLocalChange()
        return result
    }
}

private fun TranscriptSnapshotReason.toFfi() = when (this) {
    TranscriptSnapshotReason.INITIAL -> FfiTranscriptSnapshotReasonV1.INITIAL
    TranscriptSnapshotReason.POLISH -> FfiTranscriptSnapshotReasonV1.POLISH
    TranscriptSnapshotReason.TRANSLATE -> FfiTranscriptSnapshotReasonV1.TRANSLATE
    TranscriptSnapshotReason.RETRANSCRIBE -> FfiTranscriptSnapshotReasonV1.RETRANSCRIBE
    TranscriptSnapshotReason.RESTORE -> FfiTranscriptSnapshotReasonV1.RESTORE
    TranscriptSnapshotReason.MANUAL_EDIT -> FfiTranscriptSnapshotReasonV1.MANUAL_EDIT
    TranscriptSnapshotReason.SPEAKER_EDIT -> FfiTranscriptSnapshotReasonV1.SPEAKER_EDIT
    TranscriptSnapshotReason.MANUAL_CHECKPOINT -> FfiTranscriptSnapshotReasonV1.MANUAL_CHECKPOINT
}

private fun FfiHistoryItemRecordV1.toApplication(searchMatch: HistorySearchMatch? = null): HistoryItem = HistoryItem(
    historyId = id,
    title = title,
    timestampEpochMillis = timestamp.toLongChecked("History timestamp"),
    durationMillis = (duration.coerceAtLeast(0.0) * 1_000.0).roundToLong(),
    previewText = previewText,
    status = when (status) {
        FfiHistoryItemStatusV1.DRAFT -> HistoryItemStatus.DRAFT
        FfiHistoryItemStatusV1.COMPLETE -> HistoryItemStatus.COMPLETE
    },
    kind = when (kind) {
        FfiHistoryItemKindV1.RECORDING -> HistoryItemKind.RECORDING
        FfiHistoryItemKindV1.BATCH -> HistoryItemKind.BATCH
    },
    projectId = projectId,
    deletedAtEpochMillis = deletedAt?.toLongChecked("History deleted timestamp"),
    audioPath = audioPath,
    audioAvailable = audioStatus == FfiHistoryAudioStatusV1.AVAILABLE && audioPath.isNotBlank(),
    icon = icon,
    searchMatch = searchMatch,
)

private fun HistoryScope.toFfi(): FfiHistoryWorkspaceScopeV1 = when (this) {
    HistoryScope.All -> FfiHistoryWorkspaceScopeV1.All
    HistoryScope.Inbox -> FfiHistoryWorkspaceScopeV1.Inbox
    HistoryScope.Trash -> FfiHistoryWorkspaceScopeV1.Trash
    is HistoryScope.Project -> FfiHistoryWorkspaceScopeV1.Project(projectId)
}

private fun HistoryFilterType.toFfi() = when (this) {
    HistoryFilterType.ALL -> FfiHistoryWorkspaceFilterTypeV1.ALL
    HistoryFilterType.RECORDING -> FfiHistoryWorkspaceFilterTypeV1.RECORDING
    HistoryFilterType.BATCH -> FfiHistoryWorkspaceFilterTypeV1.BATCH
}

private fun HistoryDateFilter.toFfi() = when (this) {
    HistoryDateFilter.ALL -> FfiHistoryWorkspaceDateFilterV1.ALL
    HistoryDateFilter.TODAY -> FfiHistoryWorkspaceDateFilterV1.TODAY
    HistoryDateFilter.WEEK -> FfiHistoryWorkspaceDateFilterV1.WEEK
    HistoryDateFilter.MONTH -> FfiHistoryWorkspaceDateFilterV1.MONTH
}

private fun HistorySortOrder.toFfi() = when (this) {
    HistorySortOrder.NEWEST -> FfiHistoryWorkspaceSortOrderV1.NEWEST
    HistorySortOrder.OLDEST -> FfiHistoryWorkspaceSortOrderV1.OLDEST
    HistorySortOrder.DURATION_DESC -> FfiHistoryWorkspaceSortOrderV1.DURATION_DESC
    HistorySortOrder.DURATION_ASC -> FfiHistoryWorkspaceSortOrderV1.DURATION_ASC
    HistorySortOrder.TITLE_ASC -> FfiHistoryWorkspaceSortOrderV1.TITLE_ASC
}

private fun ULong.toLongChecked(label: String): Long {
    require(this <= Long.MAX_VALUE.toULong()) { "$label exceeds the Android Long range." }
    return toLong()
}

private fun ULong.toIntChecked(label: String): Int {
    require(this <= Int.MAX_VALUE.toULong()) { "$label exceeds the Android Int range." }
    return toInt()
}
