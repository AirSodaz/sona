package com.sona.android.app.feature.library

import com.sona.android.app.MainDispatcherRule
import com.sona.android.application.data.ArchiveWriter
import com.sona.android.application.data.LibraryFileTransferPort
import com.sona.android.application.data.TranscriptExportFormat
import com.sona.android.application.data.TranscriptExportMode
import com.sona.android.application.data.TranscriptExportPort
import com.sona.android.application.data.TranscriptExportRequest
import com.sona.android.application.data.TranscriptExportResult
import com.sona.android.application.library.BatchSummaryProgress
import com.sona.android.application.library.CommitTranscriptEditRequest
import com.sona.android.application.library.CommitTranscriptEditResult
import com.sona.android.application.library.HistoryItem
import com.sona.android.application.library.HistoryItemKind
import com.sona.android.application.library.HistoryItemStatus
import com.sona.android.application.library.HistoryMediaSource
import com.sona.android.application.library.HistoryMediaSourcePort
import com.sona.android.application.library.HistoryScope
import com.sona.android.application.library.HistoryWorkspaceCounts
import com.sona.android.application.library.HistoryWorkspacePage
import com.sona.android.application.library.HistoryWorkspacePort
import com.sona.android.application.library.HistoryWorkspaceQuery
import com.sona.android.application.library.HistoryWorkspaceSummary
import com.sona.android.application.library.ProjectFields
import com.sona.android.application.library.ProjectRecord
import com.sona.android.application.library.ProjectWorkspacePort
import com.sona.android.application.library.SpeakerChange
import com.sona.android.application.library.SpeakerFilter
import com.sona.android.application.library.SpeakerGroup
import com.sona.android.application.library.SpeakerProfileChoice
import com.sona.android.application.library.SpeakerReview
import com.sona.android.application.library.SpeakerReviewPort
import com.sona.android.application.library.TranscriptDiffRow
import com.sona.android.application.library.TranscriptDiffStatus
import com.sona.android.application.library.TranscriptEditOperation
import com.sona.android.application.library.TranscriptEditorPort
import com.sona.android.application.library.TranscriptSnapshot
import com.sona.android.application.library.TranscriptSnapshotDetail
import com.sona.android.application.library.TranscriptSnapshotReason
import com.sona.android.application.llm.LlmConfig
import com.sona.android.application.llm.LlmConfigurationPort
import com.sona.android.application.llm.LlmFeatureSlot
import com.sona.android.application.llm.LlmHistorySummaryPort
import com.sona.android.application.llm.LlmPolishMode
import com.sona.android.application.llm.LlmProvider
import com.sona.android.application.llm.LlmSummary
import com.sona.android.application.llm.LlmSummaryTemplate
import com.sona.android.application.llm.LlmTaskObserver
import com.sona.android.application.llm.LlmTaskPort
import com.sona.android.application.llm.LlmTaskState
import com.sona.android.application.media.AudioPlaybackPort
import com.sona.android.application.media.AudioPlaybackState
import com.sona.android.application.recording.ActiveBatchCredential
import com.sona.android.application.recording.AudioImportFailure
import com.sona.android.application.recording.AudioImportJob
import com.sona.android.application.recording.AudioImportJobPort
import com.sona.android.application.recording.AudioImportJobState
import com.sona.android.application.recording.AudioImportQueueState
import com.sona.android.application.recording.AudioImportTask
import com.sona.android.application.recording.AudioImportTaskStatus
import com.sona.android.application.recording.CloudTranscriptionFailure
import com.sona.android.application.recording.CompleteLiveDraftRequest
import com.sona.android.application.recording.CreateLiveDraftRequest
import com.sona.android.application.recording.HistoryRecordingSummary
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.OnlineBatchCredential
import com.sona.android.application.recording.OnlineBatchTranscriptionResult
import com.sona.android.application.recording.RecordingDraft
import com.sona.android.application.recording.RecordingHistoryPort
import com.sona.android.application.recording.SpeakerTag
import com.sona.android.application.recording.TranscribeRecordingWithCloud
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.recovery.TranscriptEditDraft
import com.sona.android.application.recovery.TranscriptEditRecoveryPort
import com.sona.android.application.vocabulary.TextReplacementSet
import kotlin.coroutines.Continuation
import kotlin.coroutines.resume
import kotlin.coroutines.suspendCoroutine
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
class LibraryViewModelTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @Test
    fun `project moves persist order and preserve recording project selection`() = runTest {
        fun project(id: String) = ProjectRecord(id, "Project $id", "", "", "", 0, 1, 1)
        var storedProjects = listOf(project("a"), project("b"), project("c"))
        val reorderRequests = mutableListOf<List<String>>()
        val projects = object : ProjectWorkspacePort {
            override suspend fun listProjects() = storedProjects
            override suspend fun createProject(request: ProjectFields) = error("Unexpected create")
            override suspend fun updateProject(original: ProjectRecord, request: ProjectFields): ProjectRecord? = null
            override suspend fun deleteProject(projectId: String) = Unit
            override suspend fun reorderProjects(projectIds: List<String>): List<ProjectRecord> {
                reorderRequests += projectIds
                storedProjects = projectIds.map { id -> storedProjects.single { it.id == id } }
                return storedProjects
            }
        }
        val port = FakeLibraryPort().apply { repeat(6) { pages += page(emptyList(), false) } }
        val vm = libraryViewModel(port, projects = projects)
        vm.refresh()
        advanceUntilIdle()
        vm.setScope(HistoryScope.Project("b"))
        advanceUntilIdle()
        assertEquals("b", vm.state.value.recordingProject?.id)
        assertEquals("Project b", vm.state.value.recordingProject?.name)

        vm.moveProject("a", -1)
        vm.moveProject("c", 1)
        vm.moveProject("missing", 1)
        vm.moveProject("b", 2)
        advanceUntilIdle()
        assertTrue(reorderRequests.isEmpty())

        vm.moveProject("b", -1)
        advanceUntilIdle()
        assertEquals(listOf("b", "a", "c"), reorderRequests.single())
        assertEquals(listOf("b", "a", "c"), vm.state.value.projects.map { it.id })
        assertEquals("b", vm.state.value.recordingProject?.id)
        assertFalse(vm.state.value.operationError)
    }

    @Test
    fun `creating from detail assigns the new project and deleting it returns to inbox`() = runTest {
        val fields = ProjectFields("Work", "Interviews", "system:mic", "#4EC39D")
        val project = ProjectRecord("p", fields.name, "Interviews", "system:mic", "#4EC39D", 0, 1, 2)
        val projects = object : ProjectWorkspacePort by FakeProjectWorkspace {
            var stored = emptyList<ProjectRecord>()
            override suspend fun listProjects() = stored
            override suspend fun createProject(request: ProjectFields): ProjectRecord {
                assertEquals(fields, request)
                stored = listOf(project)
                return project
            }
            override suspend fun deleteProject(projectId: String) {
                assertEquals("p", projectId)
                stored = emptyList()
            }
        }
        val port = FakeLibraryPort().apply {
            repeat(3) { pages += page(emptyList(), false) }
            loadedItems["a"] = item("a")
            transcripts["a"] = listOf(segment("s"))
        }
        val vm = libraryViewModel(port, projects = projects)
        vm.loadTranscript("a")
        advanceUntilIdle()
        vm.createProject(fields, assignTo = "a")
        advanceUntilIdle()
        assertEquals(listOf(listOf("a") to "p"), port.assignedProjects)
        assertEquals("p", vm.state.value.detailItem?.projectId)
        assertEquals("p", (vm.state.value.detail as LibraryDetailUiState.Ready).projectId)
        vm.setScope(HistoryScope.Project("p"))
        advanceUntilIdle()
        vm.deleteProject("p")
        advanceUntilIdle()
        assertEquals(HistoryScope.Inbox, port.queries.last().scope)
        assertEquals(null, vm.state.value.recordingProject)
        assertEquals(null, vm.state.value.detailItem?.projectId)
        assertEquals(null, (vm.state.value.detail as LibraryDetailUiState.Ready).projectId)
    }

    @Test
    fun `batch summaries skip ineligible items preserve notes and isolate failures and stale writes`() = runTest {
        val ids = linkedSetOf("notes", "gone", "trash", "empty", "broken", "race", "ok")
        val library = FakeLibraryPort().apply {
            for (id in ids) {
                if (id != "gone") loadedItems[id] = item(id).copy(deletedAtEpochMillis = if (id == "trash") 1L else null)
                transcripts[id] = if (id == "empty") emptyList() else listOf(segment(id))
            }
        }
        val notes = LlmSummary("notes", "My notes", "now", "old")
        val summaries = mutableMapOf("notes" to notes)
        val history = object : LlmHistorySummaryPort by FakeLlmHistoryPort() {
            override suspend fun loadSummary(historyId: String): LlmSummary? = summaries[historyId]
            override suspend fun saveMissingSummary(historyId: String, summary: LlmSummary): Boolean =
                summaries.putIfAbsent(historyId, summary) == null
        }
        val calls = mutableListOf<String>()
        val tasks = object : LlmTaskPort by RecordingLlmTaskPort() {
            override suspend fun summarize(
                historyId: String, segments: List<TranscriptSegment>, template: LlmSummaryTemplate, observer: LlmTaskObserver,
            ): LlmSummary {
                calls += historyId
                assertEquals("Bullet instructions", template.instructions)
                if (historyId == "broken") error("offline")
                if (historyId == "race") summaries[historyId] = notes
                return LlmSummary(template.id, "AI", "now", "fp")
            }
        }
        val config = FakeFeatureLlmConfigurationPort()
        val vm = libraryViewModel(library, llmTasks = tasks, llmHistory = history, llmConfiguration = config, vocabulary = FakeVocabPort())
        ids.forEach(vm::toggleSelection)
        vm.selectSummaryTemplate("tpl-custom")
        advanceUntilIdle()
        val template = vm.state.value.llm.vocabularySnapshot().resolveSummaryTemplate().toLlmSummaryTemplate()
        vm.summarizeSelected(ids, template)
        advanceUntilIdle()
        assertTrue(calls.isEmpty())
        config.enableSummaryAndPolish()
        advanceUntilIdle()
        vm.summarizeSelected(setOf("ok"), template)
        vm.summarizeSelected(ids, template.copy(id = "other"))
        advanceUntilIdle()
        assertTrue(calls.isEmpty())
        vm.summarizeSelected(ids, template)
        advanceUntilIdle()
        assertEquals(listOf("broken", "race", "ok"), calls)
        assertEquals(notes, summaries["notes"])
        assertEquals(notes, summaries["race"])
        assertEquals("AI", summaries["ok"]?.content)
        assertEquals(BatchSummaryProgress(7, saved = 1, skipped = 5, failed = 1), vm.state.value.batchSummary)
        assertFalse(vm.state.value.batchSummaryRunning)
        assertFalse(vm.state.value.operationInProgress)
    }

    @Test
    fun `cancelling batch summaries keeps completed work and never starts remaining requests`() = runTest {
        val ids = linkedSetOf("first", "second", "third")
        val library = FakeLibraryPort().apply {
            for (id in ids) {
                loadedItems[id] = item(id)
                transcripts[id] = listOf(segment(id))
            }
        }
        val stored = mutableListOf<String>()
        val history = object : LlmHistorySummaryPort by FakeLlmHistoryPort() {
            override suspend fun saveMissingSummary(historyId: String, summary: LlmSummary): Boolean = stored.add(historyId)
        }
        val calls = mutableListOf<String>()
        val tasks = object : LlmTaskPort by RecordingLlmTaskPort() {
            override suspend fun summarize(
                historyId: String, segments: List<TranscriptSegment>, template: LlmSummaryTemplate, observer: LlmTaskObserver,
            ): LlmSummary {
                calls += historyId
                if (historyId == "second") kotlinx.coroutines.awaitCancellation()
                return LlmSummary(template.id, "AI", "now", "fp")
            }
        }
        val vm = libraryViewModel(
            library, llmTasks = tasks, llmHistory = history,
            llmConfiguration = FakeFeatureLlmConfigurationPort().apply { enableSummaryAndPolish() },
        )
        ids.forEach(vm::toggleSelection)
        advanceUntilIdle()
        vm.summarizeSelected(ids, vm.state.value.llm.vocabularySnapshot().resolveSummaryTemplate().toLlmSummaryTemplate())
        runCurrent()
        assertTrue(vm.state.value.batchSummaryRunning)
        vm.cancelBatchSummary()
        advanceUntilIdle()
        assertEquals(listOf("first", "second"), calls)
        assertEquals(listOf("first"), stored)
        assertEquals(BatchSummaryProgress(3, saved = 1), vm.state.value.batchSummary)
        assertFalse(vm.state.value.operationInProgress)
    }

    @Test
    fun `whole group review uses the project and current filter and creates one undo point`() = runTest {
        val port = speakerLibrary()
        val speakers = FakeSpeakers()
        val vm = libraryViewModel(port, speakers = speakers)
        vm.loadTranscript("h")
        advanceUntilIdle()
        vm.openSpeakerReview("h", filter = SpeakerFilter.PENDING)
        advanceUntilIdle()
        vm.applySpeakerChange(SpeakerChange.AssignProfile("g", "other-project"))
        vm.applySpeakerChange(SpeakerChange.Confirm("unknown"))
        vm.applySpeakerChange(SpeakerChange.Clear("a"))
        assertTrue(speakers.changes.isEmpty())
        vm.applySpeakerChange(SpeakerChange.AssignProfile("g", "alice"))
        advanceUntilIdle()
        assertEquals(listOf("p", "p"), speakers.projects)
        assertEquals(listOf(SpeakerFilter.PENDING, SpeakerFilter.PENDING), speakers.filters)
        assertEquals(1, port.changes)
        assertEquals(listOf("Alice", "Alice"), port.transcripts["h"]?.map { it.speaker?.label })
        assertEquals("undo", vm.state.value.snapshots.single().id)
        assertEquals(SpeakerFilter.PENDING, vm.state.value.speakerReview?.filter)
        assertEquals(port.transcripts["h"], (vm.state.value.detail as LibraryDetailUiState.Ready).segments)
    }

    @Test
    fun `segment actions cannot change another segment and close after successful save`() = runTest {
        val port = speakerLibrary()
        val speakers = FakeSpeakers()
        val vm = libraryViewModel(port, speakers = speakers)
        vm.loadTranscript("h")
        advanceUntilIdle()
        vm.openSpeakerReview("h", "missing")
        assertEquals(null, vm.state.value.speakerReview)
        vm.openSpeakerReview("h", "a")
        advanceUntilIdle()
        vm.applySpeakerChange(SpeakerChange.Clear("b"))
        vm.applySpeakerChange(SpeakerChange.AssignSegmentProfile("a", "disabled"))
        vm.applySpeakerChange(SpeakerChange.JoinGroup("a", "missing"))
        vm.applySpeakerChange(SpeakerChange.Confirm("g"))
        vm.applySpeakerChange(SpeakerChange.NewGroup("a", "Host"))
        advanceUntilIdle()
        assertEquals(1, speakers.changes.size)
        assertEquals(listOf("Host", null), port.transcripts["h"]?.map { it.speaker?.label })
        assertEquals(null, vm.state.value.speakerReview)
        assertEquals(1, port.changes)
    }

    @Test
    fun `speaker conflicts reload persisted segments and do not leave obsolete controls`() = runTest {
        val port = speakerLibrary().apply { conflict = true }
        val vm = libraryViewModel(port, speakers = FakeSpeakers())
        vm.loadTranscript("h")
        advanceUntilIdle()
        vm.openSpeakerReview("h")
        advanceUntilIdle()
        vm.applySpeakerChange(SpeakerChange.AssignProfile("g", "alice"))
        advanceUntilIdle()
        assertEquals(0, port.changes)
        assertTrue(vm.state.value.transcriptConflict)
        assertEquals(null, vm.state.value.speakerReview)
        assertEquals(2, port.transcriptRequests.size)
    }

    @Test
    fun `late speaker review cannot reopen after navigation or replace a new filter`() = runTest {
        val port = speakerLibrary().apply { transcripts["other"] = listOf(segment("other")) }
        val speakers = FakeSpeakers()
        val vm = libraryViewModel(port, speakers = speakers)
        vm.loadTranscript("h")
        advanceUntilIdle()
        val first = PendingResult<SpeakerReview>()
        speakers.pending = first
        vm.openSpeakerReview("h")
        runCurrent()
        speakers.pending = null
        vm.openSpeakerReview("h", filter = SpeakerFilter.IDENTIFIED)
        runCurrent()
        first.complete(speakers.snapshot)
        advanceUntilIdle()
        assertEquals(SpeakerFilter.IDENTIFIED, vm.state.value.speakerReview?.filter)
        val second = PendingResult<SpeakerReview>()
        speakers.pending = second
        vm.openSpeakerReview("h")
        runCurrent()
        vm.loadTranscript("other")
        second.complete(speakers.snapshot)
        advanceUntilIdle()
        assertEquals(null, vm.state.value.speakerReview)
        assertEquals("other", (vm.state.value.detail as LibraryDetailUiState.Ready).historyId)
    }

    private fun speakerLibrary() = FakeLibraryPort().apply {
        val record = item("h").copy(projectId = "p")
        loadedItems["h"] = record
        transcripts["h"] = listOf(segment("a"), segment("b"))
        expectedReason = TranscriptSnapshotReason.MANUAL_EDIT
        pages += page(listOf(record), false)
    }

    private class FakeSpeakers : SpeakerReviewPort {
        val projects = mutableListOf<String?>()
        val filters = mutableListOf<SpeakerFilter>()
        val changes = mutableListOf<SpeakerChange>()
        val snapshot = SpeakerReview(
            listOf(SpeakerGroup("g", "Speaker", "Speaker", "anonymous", false, true, 2, "2s", emptyList(), emptyList())),
            mapOf(SpeakerFilter.ALL to 1), listOf(SpeakerProfileChoice("alice", "Alice")),
        )
        var pending: PendingResult<SpeakerReview>? = null
        override suspend fun review(segments: List<TranscriptSegment>, projectId: String?, filter: SpeakerFilter): SpeakerReview {
            projects += projectId
            filters += filter
            return pending?.await() ?: snapshot
        }

        override suspend fun correct(segments: List<TranscriptSegment>, projectId: String?, change: SpeakerChange): List<TranscriptSegment> {
            assertEquals("p", projectId)
            changes += change
            return when (change) {
                is SpeakerChange.AssignProfile -> segments.map { it.copy(speaker = SpeakerTag(change.profileId, "Alice", "identified")) }
                is SpeakerChange.NewGroup -> segments.map {
                    if (it.id == change.segmentId) it.copy(speaker = SpeakerTag("new", change.label, "anonymous")) else it
                }
                else -> error("unexpected change")
            }
        }
    }

    @Test
    fun `dictionary proposal is project scoped and only confirmed changed rows are committed as manual edits`() = runTest {
        val original = listOf(segment("a").copy(text = "hello sona"), segment("b"))
        val record = item("h").copy(projectId = "project-1")
        val port = FakeLibraryPort().apply {
            loadedItems["h"] = record
            transcripts["h"] = original
            expectedReason = TranscriptSnapshotReason.MANUAL_EDIT
            pages += page(listOf(record), false)
        }
        val vocabulary = FakeVocabPort()
        val vm = libraryViewModel(port, editor = FakeTranscriptEditor(), vocabulary = vocabulary)
        vm.loadTranscript("h")
        advanceUntilIdle()
        vm.previewReplacements("h")
        advanceUntilIdle()
        assertEquals("project-1", vocabulary.lastResolvedProjectId)
        val preview = checkNotNull(vm.state.value.snapshotPreview)
        assertEquals(null, preview.sourceSnapshot)
        assertEquals("hello Sona", preview.changes.single().snapshot?.text)
        assertEquals(original, port.transcripts["h"])
        vm.applyPreview(setOf("row-a"))
        advanceUntilIdle()
        assertEquals(listOf("hello Sona", "Hello"), port.transcripts["h"]?.map { it.text })
        vm.previewReplacements("h")
        advanceUntilIdle()
        assertTrue(checkNotNull(vm.state.value.snapshotPreview).changes.isEmpty())
        vm.applyPreview(null)
        advanceUntilIdle()
        assertEquals(1, port.changes)
    }

    @Test
    fun `snapshot restores only selected rows or the whole version and reloads persisted state`() = runTest {
        val current = listOf(segment("a"), segment("b"))
        val past = listOf(segment("a").copy(text = "Before"))
        val port = FakeLibraryPort().apply {
            loadedItems["h"] = item("h")
            transcripts["h"] = current
            snapshot = TranscriptSnapshotDetail(TranscriptSnapshot("s", "h", TranscriptSnapshotReason.POLISH, 1, 1), past)
            repeat(2) { pages += page(listOf(item("h")), false) }
        }
        val vm = libraryViewModel(port, editor = FakeTranscriptEditor())
        vm.loadTranscript("h")
        advanceUntilIdle()
        vm.loadSnapshot("h", "s")
        advanceUntilIdle()
        assertEquals("row-a", vm.state.value.snapshotPreview?.changes?.single()?.id)
        vm.applyPreview(emptySet())
        vm.applyPreview(setOf("stale"))
        advanceUntilIdle()
        assertEquals(0, port.changes)
        vm.applyPreview(setOf("row-a"))
        advanceUntilIdle()
        assertEquals(past + current.last(), (vm.state.value.detail as LibraryDetailUiState.Ready).segments)
        assertEquals(null, vm.state.value.snapshotPreview)
        vm.loadSnapshot("h", "s")
        advanceUntilIdle()
        vm.applyPreview(null)
        advanceUntilIdle()
        assertEquals(2, port.changes)
        assertEquals(past, (vm.state.value.detail as LibraryDetailUiState.Ready).segments)
    }

    @Test
    fun `restore protects edits and reloads on conflict without overwriting the document`() = runTest {
        val current = listOf(segment("a"))
        val port = FakeLibraryPort().apply {
            loadedItems["h"] = item("h")
            transcripts["h"] = current
            snapshot = TranscriptSnapshotDetail(TranscriptSnapshot("s", "h", TranscriptSnapshotReason.POLISH, 1, 1), listOf(segment("old")))
            conflict = true
            pages += page(listOf(item("h")), false)
        }
        val vm = libraryViewModel(port, editor = FakeTranscriptEditor())
        vm.loadTranscript("h")
        advanceUntilIdle()
        vm.loadSnapshot("h", "s")
        advanceUntilIdle()
        vm.startEditing("h")
        vm.applyPreview(null)
        advanceUntilIdle()
        assertFalse(vm.state.value.transcriptConflict)
        vm.discardEdit()
        vm.applyPreview(null)
        advanceUntilIdle()
        assertTrue(vm.state.value.transcriptConflict)
        assertEquals(0, port.changes)
        assertEquals(current, (vm.state.value.detail as LibraryDetailUiState.Ready).segments)
    }

    @Test
    fun `edit draft debounces recovery supports undo and commits explicitly`() = runTest {
        val port = FakeLibraryPort().apply { transcripts["history-1"] = listOf(segment("segment-1")) }
        val editor = FakeTranscriptEditor()
        val recovery = FakeTranscriptRecovery()
        val viewModel = libraryViewModel(port, editor = editor, editRecovery = recovery)

        viewModel.loadTranscript("history-1")
        advanceUntilIdle()
        viewModel.startEditing("history-1")
        assertEquals(null, viewModel.state.value.editor.editingSegmentId)
        viewModel.updateSegmentText("segment-1", "Edited")
        runCurrent()
        assertEquals("Edited", viewModel.state.value.editor.draftSegments.single().text)
        advanceTimeBy(499)
        assertEquals(0, recovery.saved.size)
        advanceTimeBy(1)
        runCurrent()
        assertEquals("Edited", recovery.saved.single().draftSegments.single().text)

        viewModel.undoEdit()
        assertEquals("Hello", viewModel.state.value.editor.draftSegments.single().text)
        viewModel.redoEdit()
        assertEquals("Edited", viewModel.state.value.editor.draftSegments.single().text)
        viewModel.saveEdit()
        advanceUntilIdle()

        assertEquals("Edited", editor.committed?.editedSegments?.single()?.text)
        assertFalse(viewModel.state.value.editor.active)
        assertEquals(listOf("history-1"), recovery.discarded)
    }

    @Test
    fun `persistEditDraft saves recovery draft without committing unconfirmed transcript`() = runTest {
        val port = FakeLibraryPort().apply { transcripts["history-1"] = listOf(segment("segment-1")) }
        val editor = FakeTranscriptEditor()
        val recovery = FakeTranscriptRecovery()
        val viewModel = libraryViewModel(port, editor = editor, editRecovery = recovery)

        viewModel.loadTranscript("history-1")
        advanceUntilIdle()
        viewModel.startEditing("history-1")
        viewModel.updateSegmentText("segment-1", "Draft only")
        runCurrent()
        viewModel.persistEditDraft()
        runCurrent()

        assertEquals("Draft only", recovery.saved.single().draftSegments.single().text)
        assertTrue(editor.commits.isEmpty())
        assertTrue(viewModel.state.value.editor.dirty)
    }

    @Test
    fun `edit auto saves after two seconds and keeps one edit session`() = runTest {
        val port = FakeLibraryPort().apply { transcripts["history-1"] = listOf(segment("segment-1")) }
        val editor = FakeTranscriptEditor()
        val recovery = FakeTranscriptRecovery()
        val viewModel = libraryViewModel(port, editor = editor, editRecovery = recovery)

        viewModel.loadTranscript("history-1")
        advanceUntilIdle()
        viewModel.startEditing("history-1")
        viewModel.updateSegmentText("segment-1", "First")
        runCurrent()
        advanceTimeBy(LibraryViewModel.EDIT_AUTO_SAVE_DEBOUNCE_MILLIS - 1)
        assertTrue(editor.commits.isEmpty())
        advanceTimeBy(1)
        runCurrent()

        assertTrue(viewModel.state.value.editor.active)
        assertFalse(viewModel.state.value.editor.dirty)
        val editSessionId = editor.commits.single().editSessionId
        assertTrue(editSessionId.isNotBlank())

        viewModel.updateSegmentText("segment-1", "Second")
        runCurrent()
        advanceTimeBy(LibraryViewModel.EDIT_AUTO_SAVE_DEBOUNCE_MILLIS)
        advanceUntilIdle()

        assertEquals(2, editor.commits.size)
        assertEquals(listOf(editSessionId, editSessionId), editor.commits.map { it.editSessionId })
        assertEquals("First", editor.commits[1].baseSegments.single().text)
        assertEquals("Second", editor.commits[1].editedSegments.single().text)
    }

    @Test
    fun `refresh and pagination append distinct history items`() = runTest {
        val port = FakeLibraryPort().apply {
            pages += page(
                items = listOf(item("history-1"), item("history-2")),
                hasMore = true,
            )
            pages += page(
                items = listOf(item("history-2"), item("history-3")),
                hasMore = true,
            )
            pages += page(
                items = listOf(item("history-4")),
                hasMore = false,
            )
        }
        val viewModel = libraryViewModel(port)

        viewModel.refresh()
        assertTrue(viewModel.state.value.isInitialLoading)
        advanceUntilIdle()
        viewModel.loadNextPage()
        assertTrue(viewModel.state.value.isLoadingMore)
        advanceUntilIdle()
        viewModel.loadNextPage()
        advanceUntilIdle()

        assertEquals(
            listOf("history-1", "history-2", "history-3", "history-4"),
            viewModel.state.value.items.map(HistoryItem::historyId),
        )
        assertFalse(viewModel.state.value.hasMore)
        assertEquals(listOf(0 to 30, 2 to 30, 4 to 30), port.pageRequests)
    }

    @Test
    fun `pagination skips a fully duplicate page to reach later recordings`() = runTest {
        val port = FakeLibraryPort().apply {
            pages += page(
                items = listOf(item("history-1"), item("history-2")),
                hasMore = true,
            )
            pages += page(
                items = listOf(item("history-1"), item("history-2")),
                hasMore = true,
            )
            pages += page(
                items = listOf(item("history-3")),
                hasMore = false,
            )
        }
        val viewModel = libraryViewModel(port)

        viewModel.refresh()
        advanceUntilIdle()
        viewModel.loadNextPage()
        advanceUntilIdle()

        assertEquals(
            listOf("history-1", "history-2", "history-3"),
            viewModel.state.value.items.map(HistoryItem::historyId),
        )
        assertEquals(listOf(0 to 30, 2 to 30, 4 to 30), port.pageRequests)
        assertFalse(viewModel.state.value.hasMore)
    }

    @Test
    fun `list failures expose only a localized category`() = runTest {
        val sensitiveMessage = "private database path C:/secret/history.db"
        val port = FakeLibraryPort().apply {
            pageFailure = IllegalStateException(sensitiveMessage)
        }
        val viewModel = libraryViewModel(port)

        viewModel.refresh()
        advanceUntilIdle()

        assertEquals(LibraryListError.LOAD_FAILED, viewModel.state.value.listError)
        assertFalse(viewModel.state.value.toString().contains(sensitiveMessage))
    }

    @Test
    fun `an obsolete refresh cannot replace a newer result`() = runTest {
        val first = PendingResult<HistoryWorkspacePage>()
        val second = PendingResult<HistoryWorkspacePage>()
        val port = FakeLibraryPort().apply {
            pendingPages += first
            pendingPages += second
        }
        val viewModel = libraryViewModel(port)

        viewModel.refresh()
        runCurrent()
        viewModel.refresh()
        runCurrent()
        second.complete(page(listOf(item("new")), hasMore = false))
        runCurrent()
        first.complete(page(listOf(item("old")), hasMore = false))
        advanceUntilIdle()

        assertEquals(listOf("new"), viewModel.state.value.items.map { it.historyId })
    }

    @Test
    fun `transcript loading forwards the selection and classifies errors`() = runTest {
        val transcript = listOf(segment("segment-1"))
        val port = FakeLibraryPort().apply {
            transcripts["history-1"] = transcript
        }
        val viewModel = libraryViewModel(port)

        viewModel.loadTranscript("history-1")
        assertEquals(
            LibraryDetailUiState.Loading("history-1"),
            viewModel.state.value.detail,
        )
        advanceUntilIdle()
        assertEquals(
            LibraryDetailUiState.Ready("history-1", transcript),
            viewModel.state.value.detail,
        )

        val sensitiveMessage = "private transcript payload"
        port.transcriptFailure = IllegalStateException(sensitiveMessage)
        viewModel.loadTranscript("history-2")
        advanceUntilIdle()

        assertEquals(
            LibraryDetailUiState.Failed("history-2"),
            viewModel.state.value.detail,
        )
        assertFalse(viewModel.state.value.toString().contains(sensitiveMessage))
        assertEquals(listOf("history-1", "history-2"), port.transcriptRequests)
    }

    @Test
    fun `loadTranscript populates detailItem via loadItem when absent from loaded page`() = runTest {
        val offPageItem = item("history-offpage").copy(
            title = "会议纪要",
            projectId = "proj-1",
            audioAvailable = true,
        )
        val port = FakeLibraryPort().apply {
            transcripts["history-offpage"] = listOf(segment("seg-1"))
            loadedItems["history-offpage"] = offPageItem
        }
        val viewModel = libraryViewModel(port)

        viewModel.loadTranscript("history-offpage")
        advanceUntilIdle()

        assertEquals(offPageItem, viewModel.state.value.detailItem)
        assertEquals(
            LibraryDetailUiState.Ready("history-offpage", listOf(segment("seg-1")), projectId = "proj-1"),
            viewModel.state.value.detail,
        )
    }

    @Test
    fun `late media source resolution cannot replace the current detail playback`() = runTest {
        val oldSource = PendingResult<HistoryMediaSource?>()
        val currentSource = PendingResult<HistoryMediaSource?>()
        val mediaSources = object : HistoryMediaSourcePort {
            override suspend fun resolve(historyId: String): HistoryMediaSource? =
                if (historyId == "history-old") oldSource.await() else currentSource.await()
        }
        val playback = FakeAudioPlayback()
        val port = FakeLibraryPort().apply {
            transcripts["history-old"] = listOf(segment("old-segment"))
            transcripts["history-current"] = listOf(segment("current-segment"))
        }
        val viewModel = libraryViewModel(port, mediaSources = mediaSources, playback = playback)

        viewModel.loadTranscript("history-old")
        runCurrent()
        viewModel.loadTranscript("history-current")
        runCurrent()
        currentSource.complete(HistoryMediaSource("/current.m4a"))
        runCurrent()
        oldSource.complete(HistoryMediaSource("/old.m4a"))
        advanceUntilIdle()

        assertEquals(listOf("history-current" to "/current.m4a"), playback.prepared)
    }

    @Test
    fun `an obsolete transcript cannot replace the current selection`() = runTest {
        val pending = PendingResult<List<TranscriptSegment>>()
        val currentTranscript = listOf(segment("current-segment"))
        val port = FakeLibraryPort().apply {
            pendingTranscripts["history-old"] = pending
            transcripts["history-current"] = currentTranscript
        }
        val viewModel = libraryViewModel(port)

        viewModel.loadTranscript("history-old")
        runCurrent()
        viewModel.loadTranscript("history-current")
        runCurrent()
        assertEquals(
            LibraryDetailUiState.Ready("history-current", currentTranscript),
            viewModel.state.value.detail,
        )

        pending.complete(listOf(segment("obsolete-segment")))
        advanceUntilIdle()

        assertEquals(
            LibraryDetailUiState.Ready("history-current", currentTranscript),
            viewModel.state.value.detail,
        )
    }

    @Test
    fun `cloud transcription republishes the transcript and refreshes the list`() = runTest {
        val recording = item("history-1").copy(
            audioPath = "/recordings/history-1.wav",
            audioAvailable = true,
        )
        val port = FakeLibraryPort().apply {
            pages += page(items = listOf(recording), hasMore = false)
        }
        val history = FakeHistoryPort()
        val viewModel = libraryViewModel(
            port = port,
            transcribe = TranscribeRecordingWithCloud(
                credentials = { activeCredential() },
                transcription = { batchResult(listOf(segment("cloud-segment"))) },
                history = history,
            ),
        )

        viewModel.transcribeWithCloud(recording)
        assertEquals(
            CloudTranscriptionUiState.Running("history-1"),
            viewModel.state.value.cloudTranscription,
        )
        advanceUntilIdle()

        assertEquals(
            CloudTranscriptionUiState.Completed("history-1"),
            viewModel.state.value.cloudTranscription,
        )
        assertEquals(
            LibraryDetailUiState.Ready("history-1", listOf(segment("cloud-segment"))),
            viewModel.state.value.detail,
        )
        assertEquals(listOf("history-1"), history.checkpointedHistoryIds)
        assertEquals(listOf(0 to 30), port.pageRequests)
    }

    @Test
    fun `a draft is completed instead of checkpointed`() = runTest {
        val draft = item("history-draft").copy(
            status = HistoryItemStatus.DRAFT,
            audioPath = "/recordings/history-draft.wav",
            audioAvailable = true,
        )
        val port = FakeLibraryPort().apply {
            pages += page(items = emptyList(), hasMore = false)
        }
        val history = FakeHistoryPort()
        val viewModel = libraryViewModel(
            port = port,
            transcribe = TranscribeRecordingWithCloud(
                credentials = { activeCredential() },
                transcription = {
                    batchResult(listOf(segment("cloud-segment")), audioDurationMillis = 2_400.4)
                },
                history = history,
            ),
        )

        viewModel.transcribeWithCloud(draft)
        advanceUntilIdle()

        assertEquals(emptyList<String>(), history.checkpointedHistoryIds)
        assertEquals(listOf("history-draft" to 2_400L), history.completedDrafts)
    }

    @Test
    fun `cloud transcription conflicts reload the concurrent change instead of showing a storage failure`() = runTest {
        val recording = item("history-1").copy(audioPath = "one.wav", audioAvailable = true)
        val port = FakeLibraryPort().apply {
            transcripts[recording.historyId] = listOf(segment("old"))
            pages += page(listOf(recording), false)
        }
        val history = FakeHistoryPort().apply { conflict = true }
        val vm = libraryViewModel(port, transcribe = TranscribeRecordingWithCloud(
            credentials = { activeCredential() },
            transcription = {
                port.transcripts[recording.historyId] = listOf(segment("edited"))
                batchResult(listOf(segment("cloud")))
            },
            history = history,
        ))
        vm.loadTranscript(recording.historyId)
        advanceUntilIdle()
        vm.transcribeWithCloud(recording)
        advanceUntilIdle()
        assertTrue(vm.state.value.transcriptConflict)
        assertEquals("edited", (vm.state.value.detail as LibraryDetailUiState.Ready).segments.single().id)
        assertTrue(history.checkpointedHistoryIds.isEmpty())
    }

    @Test
    fun `a missing credential is reported without touching history`() = runTest {
        val recording = item("history-1").copy(
            audioPath = "/recordings/history-1.wav",
            audioAvailable = true,
        )
        val history = FakeHistoryPort()
        val viewModel = libraryViewModel(
            port = FakeLibraryPort(),
            transcribe = TranscribeRecordingWithCloud(
                credentials = { null },
                transcription = { throw AssertionError("must not transcribe") },
                history = history,
            ),
        )

        viewModel.transcribeWithCloud(recording)
        advanceUntilIdle()

        assertEquals(
            CloudTranscriptionUiState.Failed(
                historyId = "history-1",
                reason = CloudTranscriptionFailure.MISSING_CREDENTIAL,
            ),
            viewModel.state.value.cloudTranscription,
        )
        assertEquals(emptyList<String>(), history.checkpointedHistoryIds)
    }

    @Test
    fun `provider failures stay categorized and never leak provider text`() = runTest {
        val sensitiveMessage = "Bearer sk-live-secret at https://provider.example/v1"
        val recording = item("history-1").copy(
            audioPath = "/recordings/history-1.wav",
            audioAvailable = true,
        )
        val history = FakeHistoryPort()
        val viewModel = libraryViewModel(
            port = FakeLibraryPort(),
            transcribe = TranscribeRecordingWithCloud(
                credentials = { activeCredential() },
                transcription = { throw IllegalStateException(sensitiveMessage) },
                history = history,
            ),
        )

        viewModel.transcribeWithCloud(recording)
        advanceUntilIdle()

        assertEquals(
            CloudTranscriptionUiState.Failed(
                historyId = "history-1",
                reason = CloudTranscriptionFailure.TRANSCRIPTION_FAILED,
            ),
            viewModel.state.value.cloudTranscription,
        )
        assertFalse(viewModel.state.value.toString().contains(sensitiveMessage))
        assertEquals(emptyList<String>(), history.checkpointedHistoryIds)
    }

    @Test
    fun `a second run is ignored while one is still in flight`() = runTest {
        val pending = PendingResult<OnlineBatchTranscriptionResult>()
        val recording = item("history-1").copy(
            audioPath = "/recordings/history-1.wav",
            audioAvailable = true,
        )
        var transcribeCalls = 0
        val viewModel = libraryViewModel(
            port = FakeLibraryPort(),
            transcribe = TranscribeRecordingWithCloud(
                credentials = { activeCredential() },
                transcription = {
                    transcribeCalls += 1
                    pending.await()
                },
                history = FakeHistoryPort(),
            ),
        )

        viewModel.transcribeWithCloud(recording)
        runCurrent()
        viewModel.transcribeWithCloud(recording)
        runCurrent()

        assertEquals(1, transcribeCalls)
        pending.complete(batchResult(listOf(segment("cloud-segment"))))
        advanceUntilIdle()
        assertEquals(
            CloudTranscriptionUiState.Completed("history-1"),
            viewModel.state.value.cloudTranscription,
        )
    }

    @Test
    fun `reopening a recording clears an earlier cloud banner`() = runTest {
        val recording = item("history-1").copy(
            audioPath = "/recordings/history-1.wav",
            audioAvailable = true,
        )
        val port = FakeLibraryPort().apply {
            pages += page(items = listOf(recording), hasMore = false)
            transcripts["history-1"] = listOf(segment("cloud-segment"))
        }
        val viewModel = libraryViewModel(
            port = port,
            transcribe = TranscribeRecordingWithCloud(
                credentials = { activeCredential() },
                transcription = { batchResult(listOf(segment("cloud-segment"))) },
                history = FakeHistoryPort(),
            ),
        )

        viewModel.transcribeWithCloud(recording)
        advanceUntilIdle()
        viewModel.loadTranscript("history-1")
        advanceUntilIdle()

        assertEquals(CloudTranscriptionUiState.Idle, viewModel.state.value.cloudTranscription)
    }

    @Test
    fun `query changes reset offset and forward typed filters`() = runTest {
        val port = FakeLibraryPort().apply {
            repeat(3) { pages += page(emptyList(), false) }
        }
        val viewModel = libraryViewModel(port)

        viewModel.refresh()
        advanceUntilIdle()
        viewModel.setSearchQuery("meeting")
        advanceUntilIdle()
        viewModel.setScope(HistoryScope.Trash)
        advanceUntilIdle()

        assertEquals(listOf(0, 0, 0), port.queries.map { it.offset })
        assertEquals("meeting", port.queries.last().query)
        assertEquals(HistoryScope.Trash, port.queries.last().scope)
    }

    @Test
    fun `select matching follows project search across pages without drafts and archives a frozen selection once`() = runTest {
        val port = FakeLibraryPort().apply {
            repeat(2) { pages += page(emptyList(), false) }
            pages += page(listOf(item("b"), item("draft").copy(status = HistoryItemStatus.DRAFT)), true)
                .copy(filteredItemCount = 3)
            pages += page(listOf(item("a")), false).copy(filteredItemCount = 3)
            for (id in listOf("a", "b")) {
                loadedItems[id] = item(id)
                transcripts[id] = listOf(segment(id))
            }
        }
        val files = RecordingFileTransfer()
        val vm = libraryViewModel(port, exporter = FakeExporter(), files = files)
        vm.setScope(HistoryScope.Project("p"))
        advanceUntilIdle()
        vm.setSearchQuery("meeting")
        advanceUntilIdle()
        vm.toggleSelection("a")
        vm.selectAllMatching()
        advanceUntilIdle()
        assertEquals(listOf("b", "a"), vm.state.value.selectedIds.toList())
        val requests = port.queries.takeLast(2)
        assertEquals(listOf(0, 2), requests.map { it.offset })
        assertTrue(requests.all { it.query == "meeting" && it.scope == HistoryScope.Project("p") })
        assertTrue(vm.prepareArchive())
        vm.clearSelection()
        vm.finishArchive("content://zip", TranscriptExportFormat.TXT, TranscriptExportMode.ORIGINAL)
        advanceUntilIdle()
        vm.finishArchive("content://again", TranscriptExportFormat.TXT, TranscriptExportMode.ORIGINAL)
        advanceUntilIdle()
        assertEquals(listOf("b", "a"), port.transcriptRequests)
        assertEquals(2, files.entries.size)
    }

    @Test
    fun `select matching never replaces a newer selection or publishes inconsistent pages`() = runTest {
        val port = FakeLibraryPort().apply {
            pages += page(listOf(item("b")), true).copy(filteredItemCount = 2)
            pages += page(listOf(item("b")), false).copy(filteredItemCount = 2)
        }
        val vm = libraryViewModel(port)
        vm.toggleSelection("a")
        vm.selectAllMatching()
        advanceUntilIdle()
        assertEquals(setOf("a"), vm.state.value.selectedIds)
        assertTrue(vm.state.value.operationError)
        val pending = PendingResult<HistoryWorkspacePage>()
        port.pendingPages += pending
        vm.selectAllMatching()
        runCurrent()
        vm.clearSelection()
        pending.complete(page(listOf(item("a"), item("b")), false))
        advanceUntilIdle()
        assertTrue(vm.state.value.selectedIds.isEmpty())
    }

    @Test
    fun `selection mutations use typed batch operations`() = runTest {
        val port = FakeLibraryPort().apply {
            repeat(3) { pages += page(emptyList(), false) }
        }
        val viewModel = libraryViewModel(port)

        viewModel.toggleSelection("history-1")
        viewModel.setProjectForSelected("project-1")
        advanceUntilIdle()
        viewModel.toggleSelection("history-2")
        viewModel.trashSelected()
        advanceUntilIdle()

        assertEquals(listOf(listOf("history-1") to "project-1"), port.assignedProjects)
        assertEquals(listOf(listOf("history-2")), port.trashed)
        assertTrue(viewModel.state.value.selectedIds.isEmpty())
    }

    @Test
    fun `batch export uses persisted selection order skips invalid rows and cleans all staged files`() = runTest {
        val port = FakeLibraryPort().apply {
            for (id in listOf("b", "deleted", "empty", "a")) {
                loadedItems[id] = item(id).copy(title = "会/议", deletedAtEpochMillis = if (id == "deleted") 1 else null)
                transcripts[id] = if (id == "empty") emptyList() else listOf(segment(id))
            }
        }
        val files = RecordingFileTransfer()
        val exporter = FakeExporter()
        val vm = libraryViewModel(port, exporter = exporter, files = files)
        vm.exportSelected(listOf("b", "deleted", "empty", "missing", "b", "a"), "content://zip",
            TranscriptExportFormat.SRT, TranscriptExportMode.BILINGUAL)
        advanceUntilIdle()
        assertEquals(listOf("001-会_议.srt", "005-会_议.srt"), files.entries)
        assertEquals(listOf("b", "empty", "a"), port.transcriptRequests)
        assertEquals(TranscriptExportMode.BILINGUAL, exporter.request?.mode)
        assertEquals(5, files.cleaned.size)
        assertEquals(2, vm.state.value.batchExportResult?.exported)
        assertEquals(3, vm.state.value.batchExportResult?.skipped)
        assertEquals(null, vm.state.value.batchExportProgress)
        assertFalse(vm.state.value.operationError)
        files.failArchive = true
        vm.exportSelected(listOf("a", "b"), "content://bad", TranscriptExportFormat.TXT, TranscriptExportMode.ORIGINAL)
        advanceUntilIdle()
        assertTrue(vm.state.value.operationError)
        assertEquals(6, files.cleaned.size)
        assertEquals(null, vm.state.value.batchExportResult)
        assertFalse(vm.state.value.operationInProgress)
    }

    @Test
    fun `cancelling a batch export during staging cleans the current file and keeps the selection`() = runTest {
        val port = FakeLibraryPort().apply {
            loadedItems["a"] = item("a")
            transcripts["a"] = listOf(segment("a"))
        }
        val files = RecordingFileTransfer()
        val vm = libraryViewModel(port, exporter = TranscriptExportPort { kotlinx.coroutines.awaitCancellation() }, files = files)
        vm.toggleSelection("a")
        vm.toggleSelection("b")
        assertTrue(vm.prepareArchive())
        vm.finishArchive("content://zip", TranscriptExportFormat.TXT, TranscriptExportMode.ORIGINAL)
        runCurrent()
        assertEquals(0 to 2, vm.state.value.batchExportProgress)
        vm.cancelArchive()
        advanceUntilIdle()
        assertEquals(listOf("a"), port.transcriptRequests)
        assertEquals(1, files.cleaned.size)
        assertTrue(files.entries.isEmpty())
        assertEquals(setOf("a", "b"), vm.state.value.selectedIds)
        assertEquals(null, vm.state.value.batchExportProgress)
        assertEquals(null, vm.state.value.batchExportResult)
        assertFalse(vm.state.value.operationError)
        assertFalse(vm.state.value.operationInProgress)
    }

    @Test
    fun `audio export resolves retained source and ignores results from another detail`() = runTest {
        val port = FakeLibraryPort().apply { transcripts["a"] = emptyList() }
        val files = RecordingFileTransfer()
        val source = object : HistoryMediaSourcePort {
            override suspend fun resolve(historyId: String) = HistoryMediaSource("/history/$historyId.wav")
        }
        val vm = libraryViewModel(port, files = files, mediaSources = source)
        vm.loadTranscript("a")
        advanceUntilIdle()
        vm.exportAudio("b", "content://wrong")
        vm.exportAudio("a", "content://audio")
        advanceUntilIdle()
        assertEquals(listOf("/history/a.wav" to "content://audio"), files.published)
        assertTrue(files.cleaned.isEmpty())
        assertEquals("audio/wav" to "会_议.wav", audioDocument("会/议", "a.WAV"))
    }

    @Test
    fun `transcript export publishes and always cleans staging`() = runTest {
        val port = FakeLibraryPort().apply { transcripts["history-1"] = listOf(segment("segment-1")) }
        val exporter = FakeExporter()
        val files = RecordingFileTransfer()
        val viewModel = libraryViewModel(port, exporter = exporter, files = files)
        viewModel.loadTranscript("history-1")
        advanceUntilIdle()

        viewModel.exportTranscript("content://destination", TranscriptExportFormat.VTT, TranscriptExportMode.BILINGUAL)
        advanceUntilIdle()

        assertEquals(TranscriptExportFormat.VTT, exporter.request?.format)
        assertEquals(TranscriptExportMode.BILINGUAL, exporter.request?.mode)
        assertEquals(listOf("/cache/sona-transcript.vtt" to "content://destination"), files.published)
        assertEquals(listOf("/cache/sona-transcript.vtt"), files.cleaned)
    }

    @Test
    fun `finishing a retranscription refreshes the open empty transcript even if its slot was reused`() = runTest {
        val audio = item("empty").copy(audioPath = "history/empty.wav", audioAvailable = true)
        val port = FakeLibraryPort().apply {
            transcripts[audio.historyId] = emptyList()
            loadedItems[audio.historyId] = audio
            pages += page(listOf(audio), false)
        }
        val queue = MutableStateFlow(AudioImportQueueState(listOf(
            AudioImportTask("old", "one", audio.historyId, AudioImportTaskStatus.RUNNING),
        )))
        val vm = LibraryViewModel(
            library = port,
            transcribeRecordingWithCloud = TranscribeRecordingWithCloud({ null }, { error("unused") }, FakeHistoryPort()),
            audioImportJobs = object : AudioImportJobPort {
                override val state = MutableStateFlow<AudioImportJobState>(AudioImportJobState.Idle)
                override val queueState = queue
                override suspend fun enqueue(job: AudioImportJob) = Unit
                override suspend fun retryFailedImport(jobId: String) = false
                override suspend fun cancel(jobId: String) = Unit
            },
            projects = FakeProjectWorkspace,
            exporter = TranscriptExportPort { error("unused") }, files = FakeFileTransfer,
        )
        vm.loadTranscript(audio.historyId)
        advanceUntilIdle()
        assertFalse(vm.state.value.canApplyTranscriptChange)
        port.transcripts[audio.historyId] = listOf(segment("new"))
        queue.value = AudioImportQueueState(listOf(
            AudioImportTask("replacement", "two", "other", AudioImportTaskStatus.RUNNING),
        ))
        advanceUntilIdle()
        assertTrue(vm.state.value.canApplyTranscriptChange)
        assertEquals(listOf(segment("new")), (vm.state.value.detail as LibraryDetailUiState.Ready).segments)
        assertEquals(listOf("empty", "empty"), port.transcriptRequests)
    }

    @Test
    fun `dismissAudioImportFailure hides failed task and cancels underlying job`() = runTest {
        val queueFlow = MutableStateFlow(
            AudioImportQueueState(
                tasks = listOf(
                    AudioImportTask(
                        jobId = "job-1",
                        displayName = "broken.wav",
                        status = AudioImportTaskStatus.FAILED,
                        failure = AudioImportFailure.UNSUPPORTED_AUDIO,
                    ),
                ),
            ),
        )
        val cancelledIds = mutableListOf<String>()
        val retried = mutableListOf<String>()
        val importJobs = object : AudioImportJobPort {
            override val state = MutableStateFlow<AudioImportJobState>(
                AudioImportJobState.Failed("job-1", AudioImportFailure.UNSUPPORTED_AUDIO),
            )
            override val queueState = queueFlow
            override suspend fun enqueue(job: AudioImportJob) = Unit
            override suspend fun currentQueue() = AudioImportQueueState(listOf(
                AudioImportTask("fresh", "fresh.wav", "new", AudioImportTaskStatus.QUEUED),
                AudioImportTask("done", "done.wav", "old", AudioImportTaskStatus.SUCCEEDED),
            ))
            override suspend fun retryFailedImport(jobId: String): Boolean {
                retried += jobId
                return true
            }
            override suspend fun cancel(jobId: String) {
                cancelledIds += jobId
            }
        }
        val viewModel = LibraryViewModel(
            library = FakeLibraryPort(),
            transcribeRecordingWithCloud = TranscribeRecordingWithCloud(
                credentials = { null },
                transcription = { throw AssertionError("must not transcribe") },
                history = FakeHistoryPort(),
            ),
            audioImportJobs = importJobs,
            projects = FakeProjectWorkspace,
            exporter = TranscriptExportPort { error("must not export") },
            files = FakeFileTransfer,
        )
        runCurrent()
        assertEquals(1, viewModel.state.value.audioImportQueue.tasks.size)

        viewModel.retryAudioImport("job-1")
        runCurrent()
        assertTrue(retried.isEmpty())
        val failed = queueFlow.value.tasks.single().copy(canRetryManually = true)
        queueFlow.value = AudioImportQueueState(listOf(
            failed, AudioImportTask("cached", "cached.wav", "playing", AudioImportTaskStatus.RUNNING),
        ))
        runCurrent()
        assertEquals(setOf("new", "playing"), viewModel.protectedAudioHistoryIds())
        viewModel.retryAudioImport("job-1")
        advanceUntilIdle()
        assertEquals(listOf("job-1"), retried)
        queueFlow.value = AudioImportQueueState(listOf(failed))
        runCurrent()
        viewModel.dismissAudioImportFailure("job-1")
        advanceUntilIdle()

        assertTrue(viewModel.state.value.audioImportQueue.tasks.isEmpty())
        assertEquals(AudioImportJobState.Idle, viewModel.state.value.audioImport)
        assertEquals(listOf("job-1"), cancelledIds)
    }

    @Test
    fun `reloading the same transcript preserves active editing state and undo history`() = runTest {
        val port = FakeLibraryPort().apply { transcripts["history-1"] = listOf(segment("segment-1")) }
        val editor = FakeTranscriptEditor()
        val recovery = FakeTranscriptRecovery()
        val viewModel = libraryViewModel(port, editor = editor, editRecovery = recovery)

        viewModel.loadTranscript("history-1")
        advanceUntilIdle()
        viewModel.startEditing("history-1", "segment-1")
        viewModel.updateSegmentText("segment-1", "Edited in memory")
        runCurrent()

        viewModel.loadTranscript("history-1")
        runCurrent()

        assertTrue(viewModel.state.value.editor.active)
        assertTrue(viewModel.state.value.editor.dirty)
        assertTrue(viewModel.state.value.editor.undoAvailable)
        assertEquals("segment-1", viewModel.state.value.editor.editingSegmentId)
        assertEquals("Edited in memory", viewModel.state.value.editor.draftSegments.single().text)

        viewModel.undoEdit()
        assertEquals("Hello", viewModel.state.value.editor.draftSegments.single().text)
    }

    @Test
    fun `inline edits delegate just the affected row and retain separate undo steps for translation`() = runTest {
        val port = FakeLibraryPort().apply { transcripts["h"] = listOf(segment("a"), segment("b")) }
        val editor = FakeTranscriptEditor()
        val vm = libraryViewModel(port, editor = editor)
        vm.loadTranscript("h")
        advanceUntilIdle()
        vm.startEditing("h", "b")
        vm.updateSegmentText("b", "  Revised  ")
        vm.updateSegmentTranslation("b", "修订")
        assertEquals(listOf(
            TranscriptEditOperation.UpdateText("b", "  Revised  "),
            TranscriptEditOperation.UpdateTranslation("b", "修订"),
        ), editor.inlineOperations)
        assertEquals("修订", vm.state.value.editor.draftSegments.last().translation)
        vm.undoEdit()
        assertEquals(listOf(segment("a"), segment("b").copy(text = "Revised")), vm.state.value.editor.draftSegments)
        vm.discardEdit()
    }

    @Test
    fun `rapid text edits coalesce undo within window and split after window`() = runTest {
        val port = FakeLibraryPort().apply { transcripts["history-1"] = listOf(segment("segment-1")) }
        val editor = FakeTranscriptEditor()
        val viewModel = libraryViewModel(port, editor = editor)
        var now = 1_000L
        viewModel.editClockMillis = { now }

        viewModel.loadTranscript("history-1")
        advanceUntilIdle()
        viewModel.startEditing("history-1", "segment-1")

        viewModel.updateSegmentText("segment-1", "H")
        now += 100L
        viewModel.updateSegmentText("segment-1", "He")
        now += 100L
        viewModel.updateSegmentText("segment-1", "Hey")

        assertEquals("Hey", viewModel.state.value.editor.draftSegments.single().text)

        now += LibraryViewModel.EDIT_UNDO_COALESCE_WINDOW_MILLIS + 1L
        viewModel.updateSegmentText("segment-1", "Hey there")
        assertEquals("Hey there", viewModel.state.value.editor.draftSegments.single().text)

        viewModel.undoEdit()
        assertEquals("Hey", viewModel.state.value.editor.draftSegments.single().text)
        viewModel.undoEdit()
        assertEquals("Hello", viewModel.state.value.editor.draftSegments.single().text)
    }

    @Test
    fun `scoped releasePlayback does not release a newer recording player`() = runTest {
        val port = FakeLibraryPort().apply {
            transcripts["history-1"] = listOf(segment("segment-1"))
            transcripts["history-2"] = listOf(segment("segment-2"))
        }
        val playback = FakeAudioPlayback()
        val mediaSources = object : HistoryMediaSourcePort {
            override suspend fun resolve(historyId: String) = HistoryMediaSource("/tmp/$historyId.wav")
        }
        val viewModel = libraryViewModel(port, mediaSources = mediaSources, playback = playback)

        viewModel.loadTranscript("history-1")
        advanceUntilIdle()
        viewModel.preparePlayback("history-1")
        advanceUntilIdle()

        viewModel.loadTranscript("history-2")
        advanceUntilIdle()
        viewModel.preparePlayback("history-2")
        advanceUntilIdle()

        val releasesBeforeStaleDispose = playback.releaseCount
        viewModel.releasePlayback("history-1")
        assertEquals(releasesBeforeStaleDispose, playback.releaseCount)
        assertEquals("history-2", playback.state.value.historyId)

        viewModel.releasePlayback("history-2")
        assertEquals(releasesBeforeStaleDispose + 1, playback.releaseCount)
    }

    @Test
    fun `refreshSilently does not trigger pull-to-refresh indicator when items already exist`() = runTest {
        val port = FakeLibraryPort().apply {
            val initial = page(listOf(item("history-1")), hasMore = false)
            pages.addLast(initial)
            pages.addLast(initial)
        }
        val viewModel = libraryViewModel(port)

        viewModel.refresh()
        advanceUntilIdle()
        assertEquals(listOf("history-1"), viewModel.state.value.items.map { it.historyId })
        assertFalse(viewModel.state.value.isRefreshing)

        val pending = PendingResult<HistoryWorkspacePage>()
        port.pages.clear()
        port.pendingPages.addLast(pending)
        viewModel.refreshSilently()
        runCurrent()
        assertFalse(viewModel.state.value.isRefreshing)
        assertFalse(viewModel.state.value.isInitialLoading)

        pending.complete(page(listOf(item("history-1"), item("history-2")), hasMore = false))
        advanceUntilIdle()
        assertEquals(listOf("history-1", "history-2"), viewModel.state.value.items.map { it.historyId })
        assertFalse(viewModel.state.value.isRefreshing)
    }

    @Test
    fun `cancelLlm cancels running LLM task and resets task state to Idle`() = runTest {
        val port = FakeLibraryPort().apply {
            transcripts["history-1"] = listOf(segment("segment-1"))
            pages += page(emptyList(), false)
        }
        var taskCancelled = false
        val llmTasks = object : LlmTaskPort {
            override suspend fun summarize(
                historyId: String,
                segments: List<TranscriptSegment>,
                template: LlmSummaryTemplate,
                observer: LlmTaskObserver,
            ): LlmSummary = suspendCancellableCoroutine { continuation ->
                continuation.invokeOnCancellation { taskCancelled = true }
            }

            override suspend fun translate(
                historyId: String,
                segments: List<TranscriptSegment>,
                targetLanguage: String,
                targetLanguageName: String?,
                observer: LlmTaskObserver,
                sourceLanguage: String?,
                context: String?,
                keywords: String?,
                replacementSets: List<TextReplacementSet>,
            ): List<TranscriptSegment> = segments

            override suspend fun polish(
                historyId: String,
                segments: List<TranscriptSegment>,
                observer: LlmTaskObserver,
                context: String?,
                keywords: String?,
                mode: LlmPolishMode?,
            ): List<TranscriptSegment> = segments
        }
        val config = LlmConfig(configured = true)
        val llmConfigPort = object : LlmConfigurationPort {
            override val providers: Flow<List<LlmProvider>> = emptyFlow()
            override val configuration: Flow<LlmConfig> = MutableStateFlow(config)
            override suspend fun save(config: LlmConfig, apiKey: String) = Unit
            override suspend fun loadApiKey(): String = "secret"
            override suspend fun loadApiKey(providerId: String): String = "secret"
            override suspend fun listConfiguredProviderIds(): Set<String> = setOf(config.providerId)
            override suspend fun saveProviderApiKey(providerId: String, apiKey: String) = Unit
            override suspend fun clearProviderApiKey(providerId: String) = Unit
            override suspend fun clear() = Unit
            override suspend fun resolveConfigForFeature(slot: LlmFeatureSlot): LlmConfig = config
        }
        val llmHistoryPort = object : LlmHistorySummaryPort {
            override suspend fun summarySourceFingerprint(segments: List<TranscriptSegment>) = error("Unexpected summary edit")
            override suspend fun isSummaryStale(fingerprint: String, segments: List<TranscriptSegment>) = false
            override suspend fun loadSummary(historyId: String): LlmSummary? = null
            override suspend fun saveMissingSummary(historyId: String, summary: LlmSummary): Boolean = error("Unexpected batch")
            override suspend fun saveSummary(historyId: String, summary: LlmSummary) = Unit
            override suspend fun deleteSummary(historyId: String) = Unit
        }
        val viewModel = libraryViewModel(
            port = port,
            llmTasks = llmTasks,
            llmHistory = llmHistoryPort,
            llmConfiguration = llmConfigPort,
        )

        viewModel.loadTranscript("history-1")
        advanceUntilIdle()
        viewModel.summarizeCurrent()
        runCurrent()

        assertTrue(viewModel.state.value.llm.task is LlmTaskState.Running)

        viewModel.updateTitle("history-1", "Renamed")
        runCurrent()
        assertFalse(taskCancelled)
        assertTrue(viewModel.state.value.llm.task is LlmTaskState.Running)

        viewModel.cancelLlm()
        advanceUntilIdle()

        assertTrue(taskCancelled)
        assertEquals(LlmTaskState.Idle, viewModel.state.value.llm.task)
    }

    private fun libraryViewModel(
        port: HistoryWorkspacePort,
        transcribe: TranscribeRecordingWithCloud = TranscribeRecordingWithCloud(
            credentials = { null },
            transcription = { throw AssertionError("must not transcribe") },
            history = FakeHistoryPort(),
        ),
        exporter: TranscriptExportPort = TranscriptExportPort { error("must not export") },
        files: LibraryFileTransferPort = FakeFileTransfer,
        editor: TranscriptEditorPort? = null,
        editRecovery: TranscriptEditRecoveryPort? = null,
        mediaSources: HistoryMediaSourcePort? = null,
        playback: AudioPlaybackPort = FakeAudioPlayback(),
        llmTasks: LlmTaskPort? = null,
        llmHistory: LlmHistorySummaryPort? = null,
        llmConfiguration: LlmConfigurationPort? = null,
        speakers: SpeakerReviewPort? = null,
        vocabulary: FakeVocabPort? = null,
        projects: ProjectWorkspacePort = FakeProjectWorkspace,
    ) = LibraryViewModel(
        library = port,
        transcribeRecordingWithCloud = transcribe,
        projects = projects,
        exporter = exporter,
        files = files,
        editor = editor,
        editRecovery = editRecovery,
        mediaSources = mediaSources,
        playback = playback,
        llmTasks = llmTasks,
        llmHistory = llmHistory,
        llmConfiguration = llmConfiguration,
        speakerPort = speakers,
        vocabularyConfig = vocabulary,
    )

    private fun activeCredential() = ActiveBatchCredential(
        providerId = OnlineAsrProviderIds.GROQ_WHISPER,
        credential = OnlineBatchCredential("temporary-secret"),
    )

    private fun batchResult(
        segments: List<TranscriptSegment>,
        audioDurationMillis: Double = 1_000.0,
    ) = OnlineBatchTranscriptionResult(
        segments = segments,
        audioDurationMillis = audioDurationMillis,
        bufferedSamples = 16_000uL,
        stage = "batch_complete",
    )

    private fun item(id: String) = HistoryItem(
        historyId = id,
        title = "Recording $id",
        timestampEpochMillis = 1_725_000_000_000,
        durationMillis = 1_000,
        previewText = "Preview",
        status = HistoryItemStatus.COMPLETE,
        kind = HistoryItemKind.RECORDING,
    )

    private fun segment(id: String) = TranscriptSegment(
        id = id,
        text = "Hello",
        startSeconds = 0.0,
        endSeconds = 1.0,
        isFinal = true,
    )

    private class FakeLibraryPort : HistoryWorkspacePort {
        val pages = ArrayDeque<HistoryWorkspacePage>()
        val pendingPages = ArrayDeque<PendingResult<HistoryWorkspacePage>>()
        val pageRequests = mutableListOf<Pair<Int, Int>>()
        val queries = mutableListOf<HistoryWorkspaceQuery>()
        val transcripts = mutableMapOf<String, List<TranscriptSegment>>()
        val loadedItems = mutableMapOf<String, HistoryItem>()
        var snapshot: TranscriptSnapshotDetail? = null
        var expectedReason = TranscriptSnapshotReason.RESTORE
        var changes = 0
        var conflict = false
        override suspend fun commitTranscriptChange(
            historyId: String,
            reason: TranscriptSnapshotReason,
            baseSegments: List<TranscriptSegment>,
            segments: List<TranscriptSegment>,
        ): CommitTranscriptEditResult {
            assertEquals(expectedReason, reason)
            assertEquals(transcripts[historyId], baseSegments)
            if (conflict) return CommitTranscriptEditResult.Conflict(baseSegments)
            changes++
            transcripts[historyId] = segments
            return CommitTranscriptEditResult.Committed(TranscriptSnapshot("undo", historyId, reason, 2, baseSegments.size.toLong()))
        }
        val pendingTranscripts = mutableMapOf<String, PendingResult<List<TranscriptSegment>>>()
        val transcriptRequests = mutableListOf<String>()
        var pageFailure: Throwable? = null
        var transcriptFailure: Throwable? = null
        val assignedProjects = mutableListOf<Pair<List<String>, String?>>()
        val trashed = mutableListOf<List<String>>()

        override suspend fun query(request: HistoryWorkspaceQuery): HistoryWorkspacePage {
            pageRequests += request.offset to request.limit
            queries += request
            pageFailure?.let { throw it }
            pendingPages.removeFirstOrNull()?.let { return it.await() }
            return pages.removeFirst()
        }

        override suspend fun loadTranscript(historyId: String): List<TranscriptSegment> {
            transcriptRequests += historyId
            transcriptFailure?.let { throw it }
            pendingTranscripts[historyId]?.let { return it.await() }
            return transcripts.getValue(historyId)
        }

        override suspend fun loadItem(historyId: String): HistoryItem? = loadedItems[historyId]

        override suspend fun updateTitle(historyId: String, title: String) = Unit
        override suspend fun updateProjectAssignment(ids: List<String>, projectId: String?) {
            assignedProjects += ids to projectId
        }
        override suspend fun trash(ids: List<String>, deletedAtEpochMillis: Long) { trashed += ids }
        override suspend fun restore(ids: List<String>) = Unit
        override suspend fun purge(ids: List<String>) = Unit
        override suspend fun listSnapshots(historyId: String) = emptyList<TranscriptSnapshot>()
        override suspend fun loadSnapshot(historyId: String, snapshotId: String) = snapshot
    }

    private object FakeProjectWorkspace : ProjectWorkspacePort {
        override suspend fun listProjects() = emptyList<ProjectRecord>()
        override suspend fun createProject(request: ProjectFields) =
            error("must not create a project")
        override suspend fun updateProject(original: ProjectRecord, request: ProjectFields): ProjectRecord? = null
        override suspend fun reorderProjects(projectIds: List<String>): List<ProjectRecord> = error("Unexpected reorder")
        override suspend fun deleteProject(projectId: String) = Unit
    }

    private object FakeFileTransfer : LibraryFileTransferPort {
        override suspend fun publishAudio(source: HistoryMediaSource, destinationUri: String) = error("Unexpected audio export")
        override suspend fun publishArchive(destinationUri: String, write: suspend (ArchiveWriter) -> Unit) = error("Unexpected archive export")
        override suspend fun stageImport(sourceUri: String) = error("must not stage")
        override suspend fun publishExport(stagedPath: String, destinationUri: String) = Unit
        override suspend fun createExportStagingPath(fileName: String) = error("must not export")
        override suspend fun cleanup(path: String) = Unit
        override suspend fun publishText(text: String, destinationUri: String) = Unit
    }

    private class FakeExporter : TranscriptExportPort {
        var request: TranscriptExportRequest? = null
        override suspend fun export(request: TranscriptExportRequest): TranscriptExportResult {
            this.request = request
            return TranscriptExportResult(request.outputPath, 10)
        }
    }

    private class RecordingFileTransfer : LibraryFileTransferPort {
        val entries = mutableListOf<String>()
        var failArchive = false
        override suspend fun publishAudio(source: HistoryMediaSource, destinationUri: String) {
            published += source.nativePath to destinationUri
        }
        override suspend fun publishArchive(destinationUri: String, write: suspend (ArchiveWriter) -> Unit) {
            write { name, _ ->
                check(!failArchive)
                entries += name
            }
        }
        val published = mutableListOf<Pair<String, String>>()
        val cleaned = mutableListOf<String>()
        override suspend fun stageImport(sourceUri: String) = error("unused")
        override suspend fun publishExport(stagedPath: String, destinationUri: String) {
            published += stagedPath to destinationUri
        }
        override suspend fun createExportStagingPath(fileName: String) = "/cache/$fileName"
        override suspend fun cleanup(path: String) { cleaned += path }
        override suspend fun publishText(text: String, destinationUri: String) { published += text to destinationUri }
    }

    companion object {
        private fun page(
            items: List<HistoryItem>,
            hasMore: Boolean,
        ) = HistoryWorkspacePage(
            items = items,
            filteredItemCount = items.size.toLong(),
            hasMore = hasMore,
            summary = HistoryWorkspaceSummary(
                totalItems = items.size.toLong(),
                totalDurationMillis = items.sumOf(HistoryItem::durationMillis),
                latestTimestampEpochMillis = items.maxOfOrNull(HistoryItem::timestampEpochMillis),
                recordingCount = items.count { it.kind == HistoryItemKind.RECORDING }.toLong(),
                batchCount = items.count { it.kind == HistoryItemKind.BATCH }.toLong(),
            ),
            counts = HistoryWorkspaceCounts(0, 0, emptyMap()),
        )
    }

    private class FakeHistoryPort : RecordingHistoryPort {
        override suspend fun resolve(historyId: String) = HistoryMediaSource("/recordings/$historyId.wav")
        override suspend fun loadTranscript(historyId: String) = emptyList<TranscriptSegment>()
        override suspend fun commitTranscriptChange(
            historyId: String,
            reason: TranscriptSnapshotReason,
            baseSegments: List<TranscriptSegment>,
            segments: List<TranscriptSegment>,
        ): CommitTranscriptEditResult {
            assertEquals(TranscriptSnapshotReason.RETRANSCRIBE, reason)
            if (conflict) return CommitTranscriptEditResult.Conflict(baseSegments)
            checkpointedHistoryIds += historyId
            return CommitTranscriptEditResult.Unchanged
        }
        var conflict = false
        val checkpointedHistoryIds = mutableListOf<String>()
        val completedDrafts = mutableListOf<Pair<String, Long>>()

        override suspend fun createLiveDraft(request: CreateLiveDraftRequest): RecordingDraft =
            throw AssertionError("cloud transcription must not create drafts")

        override suspend fun checkpointTranscript(
            historyId: String,
            segments: List<TranscriptSegment>,
        ) {
            checkpointedHistoryIds += historyId
        }

        override suspend fun completeLiveDraft(
            request: CompleteLiveDraftRequest,
        ): HistoryRecordingSummary {
            completedDrafts += request.historyId to request.durationMillis
            return HistoryRecordingSummary(request.historyId)
        }

        override suspend fun deleteDraft(historyId: String) =
            throw AssertionError("cloud transcription must not delete drafts")
    }

    private class PendingResult<T> {
        private lateinit var continuation: Continuation<T>

        suspend fun await(): T = suspendCoroutine { continuation = it }

        fun complete(value: T) {
            continuation.resume(value)
        }
    }

    private class FakeAudioPlayback : AudioPlaybackPort {
        override val state = MutableStateFlow(AudioPlaybackState())
        val prepared = mutableListOf<Pair<String, String>>()
        var releaseCount: Int = 0

        override suspend fun prepare(historyId: String, nativePath: String) {
            prepared += historyId to nativePath
            state.value = AudioPlaybackState(historyId = historyId)
        }

        override fun play() = Unit
        override fun pause() = Unit
        override fun seekTo(positionMillis: Long) = Unit
        override fun seekBy(deltaMillis: Long) = Unit
        override fun setSpeed(speed: Float) = Unit
        override fun release() {
            releaseCount += 1
            state.value = AudioPlaybackState()
        }
    }

    private class FakeTranscriptEditor : TranscriptEditorPort {
        override suspend fun compare(snapshot: List<TranscriptSegment>, current: List<TranscriptSegment>) =
            if (snapshot == current) emptyList()
            else listOf(TranscriptDiffRow("row-a", TranscriptDiffStatus.MODIFIED, snapshot.first(), current.first()))

        override suspend fun restoreRows(
            snapshot: List<TranscriptSegment>, current: List<TranscriptSegment>, selectedRowIds: Set<String>,
        ): List<TranscriptSegment> {
            assertEquals(setOf("row-a"), selectedRowIds)
            return listOf(snapshot.first()) + current.drop(1)
        }

        var committed: CommitTranscriptEditRequest? = null
        val commits = mutableListOf<CommitTranscriptEditRequest>()

        val inlineOperations = mutableListOf<TranscriptEditOperation.Inline>()
        override fun applyInline(segment: TranscriptSegment, operation: TranscriptEditOperation.Inline): TranscriptSegment {
            inlineOperations += operation
            return when (operation) {
                is TranscriptEditOperation.UpdateText -> segment.copy(text = operation.text.trim())
                is TranscriptEditOperation.UpdateTranslation -> segment.copy(translation = operation.translation?.trim()?.ifBlank { null })
            }
        }

        override suspend fun apply(
            segments: List<TranscriptSegment>,
            operation: TranscriptEditOperation,
        ): List<TranscriptSegment> = when (operation) {
            is TranscriptEditOperation.UpdateText -> segments.map {
                if (it.id == operation.segmentId) it.copy(text = operation.text) else it
            }
            is TranscriptEditOperation.UpdateTranslation -> segments.map {
                if (it.id == operation.segmentId) it.copy(translation = operation.translation) else it
            }
            is TranscriptEditOperation.Delete -> segments.filterNot { it.id == operation.segmentId }
            is TranscriptEditOperation.MergeNext, is TranscriptEditOperation.Split -> segments
        }

        override suspend fun commit(request: CommitTranscriptEditRequest): CommitTranscriptEditResult {
            committed = request
            commits += request
            return CommitTranscriptEditResult.Committed(
                TranscriptSnapshot("snapshot-1", request.historyId, TranscriptSnapshotReason.MANUAL_EDIT, 1, request.baseSegments.size.toLong()),
            )
        }
    }

    private class FakeTranscriptRecovery : TranscriptEditRecoveryPort {
        val saved = mutableListOf<TranscriptEditDraft>()
        val discarded = mutableListOf<String>()
        override suspend fun load(historyId: String): TranscriptEditDraft? = null
        override suspend fun save(draft: TranscriptEditDraft) { saved += draft }
        override suspend fun discard(historyId: String) { discarded += historyId }
    }
}
