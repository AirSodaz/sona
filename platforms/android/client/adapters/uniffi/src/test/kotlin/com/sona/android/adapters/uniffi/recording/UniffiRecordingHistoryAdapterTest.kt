package com.sona.android.adapters.uniffi.recording

import uniffi.sona_uniffi_bind.FfiHistoryCommitTranscriptEditResultV1
import uniffi.sona_uniffi_bind.FfiTranscriptSnapshotReasonV1
import com.sona.android.application.library.HistoryItem
import com.sona.android.application.library.HistoryItemKind
import com.sona.android.application.library.HistoryItemStatus
import com.sona.android.application.library.HistoryWorkspaceCounts
import com.sona.android.application.library.HistoryWorkspacePage
import com.sona.android.application.library.HistoryWorkspaceQuery
import com.sona.android.application.library.HistoryWorkspaceSummary
import com.sona.android.application.recording.CompleteLiveDraftRequest
import com.sona.android.application.recording.CreateLiveDraftRequest
import com.sona.android.application.recording.RecordingDestination
import com.sona.android.application.recording.RecordingDraft
import com.sona.android.application.recording.SaveImportedRecordingRequest
import com.sona.android.application.recording.SpeakerAttribution
import com.sona.android.application.recording.SpeakerCandidate
import com.sona.android.application.recording.SpeakerTag
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.recording.TranscriptTiming
import com.sona.android.application.recording.TranscriptTimingLevel
import com.sona.android.application.recording.TranscriptTimingSource
import com.sona.android.application.recording.TranscriptTimingUnit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import java.util.concurrent.atomic.AtomicReference
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test
import uniffi.sona_uniffi_bind.FfiHistoryAudioStatusV1
import uniffi.sona_uniffi_bind.FfiHistoryCompleteLiveDraftRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryCreateLiveDraftRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryDeleteItemsRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryDraftSourceV1
import uniffi.sona_uniffi_bind.FfiHistoryItemKindV1
import uniffi.sona_uniffi_bind.FfiHistoryItemRecordV1
import uniffi.sona_uniffi_bind.FfiHistoryItemStatusV1
import uniffi.sona_uniffi_bind.FfiHistorySaveImportedFileRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryItemMetaPatchV1
import uniffi.sona_uniffi_bind.FfiHistoryTrashItemsRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryUpdateItemMetaRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryUpdateProjectAssignmentsRequestV1
import uniffi.sona_uniffi_bind.FfiTranscriptSnapshotMetadataV1
import uniffi.sona_uniffi_bind.FfiTranscriptSnapshotRecordV1
import uniffi.sona_uniffi_bind.FfiHistoryUpdateTranscriptRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryWorkspaceDateFilterV1
import uniffi.sona_uniffi_bind.FfiHistoryWorkspaceFilterTypeV1
import uniffi.sona_uniffi_bind.FfiHistoryWorkspaceItemCountsV1
import uniffi.sona_uniffi_bind.FfiHistoryWorkspaceQueryRequestV1
import uniffi.sona_uniffi_bind.FfiHistoryWorkspaceQueryResultV1
import uniffi.sona_uniffi_bind.FfiHistoryWorkspaceScopeV1
import uniffi.sona_uniffi_bind.FfiHistoryWorkspaceSortOrderV1
import uniffi.sona_uniffi_bind.FfiHistoryWorkspaceSummaryV1
import uniffi.sona_uniffi_bind.FfiLiveRecordingDraftResultV1
import uniffi.sona_uniffi_bind.FfiTranscriptSegment
import com.sona.android.application.llm.LlmSummary
import uniffi.sona_uniffi_bind.FfiHistorySummaryPayloadV1

class UniffiRecordingHistoryAdapterTest {
    @Test
    fun `conditional summary signals sync only when the shared store accepts the write`() = runTest {
        var notifications = 0
        var accept = false
        val bindings = object : UniffiHistoryBindings by FakeHistoryBindings() {
            override suspend fun saveMissingSummary(
                appDataDir: String, historyId: String, payload: FfiHistorySummaryPayloadV1,
            ): Boolean {
                assertEquals("h", historyId)
                assertEquals("template", payload.activeTemplateId)
                assertEquals("fp", payload.record?.sourceFingerprint)
                assertEquals("content", payload.record?.content)
                return accept
            }
        }
        val adapter = UniffiRecordingHistoryAdapter("C:/app-data", bindings, onLocalChange = { notifications++ })
        val summary = LlmSummary("template", "content", "now", "fp")
        assertFalse(adapter.saveMissingSummary("h", summary))
        assertEquals(0, notifications)
        accept = true
        assertEquals(true, adapter.saveMissingSummary("h", summary))
        assertEquals(1, notifications)
    }

    @Test
    fun `maps recording library pages and transcripts across the typed UniFFI boundary`() = runTest {
        val bindings = FakeHistoryBindings()
        val adapter = UniffiRecordingHistoryAdapter("C:/app-data", bindings)

        val page = adapter.query(HistoryWorkspaceQuery(offset = 20, limit = 30))
        val transcript = adapter.loadTranscript("history-1")

        assertEquals(
            HistoryWorkspacePage(
                items = listOf(
                    HistoryItem(
                        historyId = "history-1",
                        title = "Recording 1",
                        timestampEpochMillis = 1_725_000_000_000,
                        durationMillis = 2_500,
                        previewText = "Hello mobile history",
                        status = HistoryItemStatus.DRAFT,
                        kind = HistoryItemKind.RECORDING,
                        projectId = "project-1",
                        deletedAtEpochMillis = null,
                        audioPath = "history-1.wav",
                        audioAvailable = true,
                    ),
                ),
                filteredItemCount = 1,
                hasMore = true,
                summary = HistoryWorkspaceSummary(1, 2_500, 1_725_000_000_000, 1, 0),
                counts = HistoryWorkspaceCounts(0, 0, emptyMap()),
            ),
            page,
        )
        assertEquals(listOf(fullSegment()), transcript)
        val request = checkNotNull(bindings.queryRequest)
        assertEquals(FfiHistoryWorkspaceScopeV1.All, request.scope)
        assertEquals(FfiHistoryWorkspaceFilterTypeV1.ALL, request.filterType)
        assertEquals(FfiHistoryWorkspaceSortOrderV1.NEWEST, request.sortOrder)
        assertEquals(20uL, request.offset)
        assertEquals(30uL, request.limit)
        assertEquals("history-1", bindings.transcriptHistoryId)
    }

    @Test
    fun `maps the history lifecycle across the typed UniFFI boundary`() = runTest {
        val bindings = FakeHistoryBindings()
        val adapter = UniffiRecordingHistoryAdapter("C:/app-data", bindings)
        val segment = fullSegment()

        val draft = adapter.createLiveDraft(CreateLiveDraftRequest("recording-1", "wav", projectId = "project-a"))
        adapter.checkpointTranscript("history-1", listOf(segment))
        val summary = adapter.completeLiveDraft(
            CompleteLiveDraftRequest("history-1", listOf(segment), durationMillis = 2_500),
        )
        adapter.deleteDraft("history-1")

        assertEquals(
            RecordingDraft(
                historyId = "history-1",
                destination = RecordingDestination("C:/app-data/history/history-1.wav"),
            ),
            draft,
        )
        val create = checkNotNull(bindings.createRequest)
        val checkpoint = checkNotNull(bindings.updateRequest)
        val complete = checkNotNull(bindings.completeRequest)
        val delete = checkNotNull(bindings.deleteRequest)
        assertEquals("C:/app-data", bindings.createAppDataDir)
        assertEquals("recording-1", create.id)
        assertEquals("wav", create.audioExtension)
        assertEquals("project-a", create.projectId)
        assertNull(create.icon)
        assertEquals("history-1", checkpoint.historyId)
        assertEquals("segment-1", checkpoint.segments.single().id)
        assertEquals("speaker-1", checkpoint.segments.single().speaker?.id)
        assertEquals(1uL, checkpoint.segments.single().speakerAttribution?.candidates?.single()?.rank)
        assertEquals("history-1", summary.historyId)
        assertEquals(2.5, complete.duration, 0.0)
        assertEquals(1, complete.segments.size)
        assertEquals(listOf("history-1"), delete.ids)
    }

    @Test
    fun `rejects timestamps outside the Android Long range`() {
        val bindings = FakeHistoryBindings().apply {
            queryResponse = queryResult(itemRecord(timestamp = ULong.MAX_VALUE))
        }

        assertThrows(IllegalArgumentException::class.java) {
            runTest {
                UniffiRecordingHistoryAdapter("C:/app-data", bindings)
                    .query(HistoryWorkspaceQuery())
            }
        }
    }

    @Test
    fun `maps an absent persisted transcript to an empty detail`() = runTest {
        val bindings = FakeHistoryBindings().apply { transcriptResponse = null }

        assertEquals(
            emptyList<TranscriptSegment>(),
            UniffiRecordingHistoryAdapter("C:/app-data", bindings)
                .loadTranscript("history-1"),
        )
    }

    @Test
    fun `only an available audio file is offered for cloud transcription`() = runTest {
        val unavailable = listOf(
            itemRecord(audioStatus = FfiHistoryAudioStatusV1.MISSING),
            itemRecord(audioStatus = FfiHistoryAudioStatusV1.REMOVED),
            itemRecord(audioPath = "   "),
        )

        unavailable.forEach { record ->
            val bindings = FakeHistoryBindings().apply { queryResponse = queryResult(record) }

            val item = UniffiRecordingHistoryAdapter("C:/app-data", bindings)
                .query(HistoryWorkspaceQuery())
                .items
                .single()

            assertFalse(item.audioAvailable)
        }
    }

    @Test
    fun `accepts a persisted recording with an empty title`() = runTest {
        val bindings = FakeHistoryBindings().apply {
            queryResponse = queryResult(itemRecord(title = ""))
        }

        val page = UniffiRecordingHistoryAdapter("C:/app-data", bindings)
            .query(HistoryWorkspaceQuery())

        assertEquals("", page.items.single().title)
    }

    @Test
    fun `transcript cancellation remains cancellation`() {
        val bindings = FakeHistoryBindings().apply {
            transcriptFailure = CancellationException("cancelled")
        }

        assertThrows(CancellationException::class.java) {
            runTest {
                UniffiRecordingHistoryAdapter("C:/app-data", bindings)
                    .loadTranscript("history-1")
            }
        }
    }

    @Test
    fun `saves normalized imports and uses transcript presence for idempotency`() = runTest {
        val bindings = FakeHistoryBindings()
        val adapter = UniffiRecordingHistoryAdapter("C:/app-data", bindings)

        assertEquals(true, adapter.contains("history-1"))
        val summary = adapter.saveImported(
            SaveImportedRecordingRequest(
                historyId = "import-1",
                displayName = "folder/Meeting.m4a",
                normalizedWavPath = "C:/jobs/normalized.wav",
                durationMillis = 2_500,
                segments = listOf(fullSegment()),
            ),
        )

        assertEquals("history-1", summary.historyId)
        val request = checkNotNull(bindings.saveImportedRequest)
        assertEquals("import-1", request.id)
        assertEquals("Meeting.m4a", request.sourcePath)
        assertEquals("C:/jobs/normalized.wav", request.convertedSourcePath)
        assertEquals(2.5, request.duration, 0.0)
        assertEquals("segment-1", request.segments.single().id)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun `offloads query calls onto the configured IO dispatcher`() = runTest {
        val observedThread = AtomicReference<String?>()
        val testDispatcher = UnconfinedTestDispatcher(testScheduler)
        val baseBindings = FakeHistoryBindings()
        val bindings = object : UniffiHistoryBindings by baseBindings {
            override suspend fun queryWorkspace(
                appDataDir: String,
                request: FfiHistoryWorkspaceQueryRequestV1,
            ): FfiHistoryWorkspaceQueryResultV1 {
                observedThread.set(Thread.currentThread().name)
                return baseBindings.queryWorkspace(appDataDir, request)
            }
        }
        val adapter = UniffiRecordingHistoryAdapter(
            appDataDir = "C:/app-data",
            bindings = bindings,
            ioDispatcher = testDispatcher,
        )

        val page = adapter.query(HistoryWorkspaceQuery())
        assertEquals(1, page.items.size)
        assertFalse(observedThread.get().isNullOrBlank())
    }

    @Test
    fun `loadItem maps single history record including projectId`() = runTest {
        val bindings = FakeHistoryBindings().apply {
            singleItemResponse = itemRecord(projectId = "proj-deep")
        }
        val adapter = UniffiRecordingHistoryAdapter(
            appDataDir = "C:/app-data",
            bindings = bindings,
        )

        val item = adapter.loadItem("history-1")
        assertEquals("history-1", item?.historyId)
        assertEquals("proj-deep", item?.projectId)
    }

    @Test
    fun `saveImported forwards non-blank projectId to UniFFI request`() = runTest {
        val bindings = FakeHistoryBindings()
        val adapter = UniffiRecordingHistoryAdapter(
            appDataDir = "C:/app-data",
            bindings = bindings,
        )

        adapter.saveImported(
            SaveImportedRecordingRequest(
                historyId = "history-2",
                displayName = "Podcast.m4a",
                normalizedWavPath = "C:/app-data/tmp/normalized.wav",
                durationMillis = 4_500,
                segments = listOf(fullSegment()),
                projectId = "proj-42",
            ),
        )

        val request = checkNotNull(bindings.saveImportedRequest)
        assertEquals("Podcast.m4a", request.sourcePath)
        assertEquals("proj-42", request.projectId)
    }

    private fun fullSegment() = TranscriptSegment(
        id = "segment-1",
        text = "hello",
        startSeconds = 1.25,
        endSeconds = 2.5,
        isFinal = true,
        timing = TranscriptTiming(
            level = TranscriptTimingLevel.TOKEN,
            source = TranscriptTimingSource.MODEL,
            units = listOf(TranscriptTimingUnit("he", 1.25, 1.5)),
        ),
        tokens = listOf("he", "llo"),
        timestamps = listOf(1.25f, 1.75f),
        durations = listOf(0.5f, 0.75f),
        translation = "\u4f60\u597d",
        speaker = SpeakerTag("speaker-1", "Speaker 1", "known", 0.8f),
        speakerAttribution = SpeakerAttribution(
            groupId = "group-1",
            anonymousLabel = "Speaker 1",
            state = "matched",
            source = "embedding",
            confidence = "high",
            candidates = listOf(SpeakerCandidate("profile-1", "Alice", 0.9f, 1uL)),
        ),
    )

    private inner class FakeHistoryBindings : UniffiHistoryBindings {
        override suspend fun commitTranscriptChange(
            appDataDir: String,
            historyId: String,
            reason: FfiTranscriptSnapshotReasonV1,
            baseSegments: List<FfiTranscriptSegment>,
            segments: List<FfiTranscriptSegment>,
            snapshotLabel: String?,
        ): FfiHistoryCommitTranscriptEditResultV1 = error("Unexpected transcript change")

        var createAppDataDir: String? = null
        var createRequest: FfiHistoryCreateLiveDraftRequestV1? = null
        var updateRequest: FfiHistoryUpdateTranscriptRequestV1? = null
        var completeRequest: FfiHistoryCompleteLiveDraftRequestV1? = null
        var deleteRequest: FfiHistoryDeleteItemsRequestV1? = null
        var queryRequest: FfiHistoryWorkspaceQueryRequestV1? = null
        var transcriptHistoryId: String? = null
        var saveImportedRequest: FfiHistorySaveImportedFileRequestV1? = null
        var transcriptFailure: Throwable? = null
        var createResponse = FfiLiveRecordingDraftResultV1(
            item = itemRecord(),
            audioAbsolutePath = "C:/app-data/history/history-1.wav",
        )
        var queryResponse = queryResult(itemRecord())
        var singleItemResponse: FfiHistoryItemRecordV1? = null
        var transcriptResponse: List<FfiTranscriptSegment>? = listOf(fullSegment().toFfi())

        override suspend fun createLiveDraft(
            appDataDir: String,
            request: FfiHistoryCreateLiveDraftRequestV1,
        ): FfiLiveRecordingDraftResultV1 {
            createAppDataDir = appDataDir
            createRequest = request
            return createResponse
        }

        override suspend fun updateTranscript(
            appDataDir: String,
            request: FfiHistoryUpdateTranscriptRequestV1,
        ): FfiHistoryItemRecordV1 {
            updateRequest = request
            return itemRecord()
        }

        override suspend fun completeLiveDraft(
            appDataDir: String,
            request: FfiHistoryCompleteLiveDraftRequestV1,
        ): FfiHistoryItemRecordV1 {
            completeRequest = request
            return itemRecord(status = FfiHistoryItemStatusV1.COMPLETE)
        }

        override suspend fun purgeItems(
            appDataDir: String,
            request: FfiHistoryDeleteItemsRequestV1,
        ) {
            deleteRequest = request
        }

        override suspend fun queryWorkspace(
            appDataDir: String,
            request: FfiHistoryWorkspaceQueryRequestV1,
        ): FfiHistoryWorkspaceQueryResultV1 {
            queryRequest = request
            return queryResponse
        }

        override suspend fun getHistoryItem(
            appDataDir: String,
            historyId: String,
        ): FfiHistoryItemRecordV1? = singleItemResponse

        override suspend fun loadTranscript(
            appDataDir: String,
            historyId: String,
        ): List<FfiTranscriptSegment>? {
            transcriptHistoryId = historyId
            transcriptFailure?.let { throw it }
            return transcriptResponse
        }

        override suspend fun updateItemMeta(
            appDataDir: String,
            request: FfiHistoryUpdateItemMetaRequestV1,
        ) = Unit

        override suspend fun updateProjectAssignments(
            appDataDir: String,
            request: FfiHistoryUpdateProjectAssignmentsRequestV1,
        ) = Unit

        override suspend fun trashItems(
            appDataDir: String,
            request: FfiHistoryTrashItemsRequestV1,
        ) = Unit

        override suspend fun restoreItems(
            appDataDir: String,
            request: FfiHistoryDeleteItemsRequestV1,
        ) = Unit

        override suspend fun listSnapshots(
            appDataDir: String,
            historyId: String,
        ): List<FfiTranscriptSnapshotMetadataV1> = emptyList()

        override suspend fun loadSnapshot(
            appDataDir: String,
            historyId: String,
            snapshotId: String,
        ): FfiTranscriptSnapshotRecordV1? = null

        override suspend fun saveImported(
            appDataDir: String,
            request: FfiHistorySaveImportedFileRequestV1,
        ): FfiHistoryItemRecordV1 {
            saveImportedRequest = request
            return itemRecord(status = FfiHistoryItemStatusV1.COMPLETE)
        }
    }

    companion object {
        private fun itemRecord(
            timestamp: ULong = 1_725_000_000_000uL,
            title: String = "Recording 1",
            status: FfiHistoryItemStatusV1 = FfiHistoryItemStatusV1.DRAFT,
            audioPath: String = "history-1.wav",
            audioStatus: FfiHistoryAudioStatusV1 = FfiHistoryAudioStatusV1.AVAILABLE,
            projectId: String? = "project-1",
        ) = FfiHistoryItemRecordV1(
            id = "history-1",
            timestamp = timestamp,
            duration = 2.5,
            audioPath = audioPath,
            audioStatus = audioStatus,
            transcriptPath = "history-1.json",
            title = title,
            previewText = "Hello mobile history",
            icon = null,
            kind = FfiHistoryItemKindV1.RECORDING,
            searchContent = "",
            projectId = projectId,
            deletedAt = null,
            status = status,
            draftSource = FfiHistoryDraftSourceV1.LIVE_RECORD,
        )

        private fun queryResult(item: FfiHistoryItemRecordV1) =
            FfiHistoryWorkspaceQueryResultV1(
                filteredItems = listOf(item),
                searchMatches = emptyList(),
                filteredItemCount = 1uL,
                hasMore = true,
                summary = FfiHistoryWorkspaceSummaryV1(
                    totalItems = 1uL,
                    totalDuration = item.duration,
                    latestTimestamp = item.timestamp,
                    recordingCount = 1uL,
                    batchCount = 0uL,
                ),
                itemCounts = FfiHistoryWorkspaceItemCountsV1(
                    inbox = 0uL,
                    trash = 0uL,
                    byProjectId = emptyList(),
                ),
            )
    }
}
