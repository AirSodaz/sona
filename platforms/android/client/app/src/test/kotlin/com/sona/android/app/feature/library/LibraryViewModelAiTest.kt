package com.sona.android.app.feature.library

import com.sona.android.app.MainDispatcherRule
import com.sona.android.application.data.ArchiveWriter
import com.sona.android.application.data.LibraryFileTransferPort
import com.sona.android.application.data.TranscriptExportFormat
import com.sona.android.application.data.TranscriptExportMode
import com.sona.android.application.data.TranscriptExportPort
import com.sona.android.application.data.TranscriptExportRequest
import com.sona.android.application.data.TranscriptExportResult
import com.sona.android.application.library.CommitTranscriptEditResult
import com.sona.android.application.library.HistoryItem
import com.sona.android.application.library.HistoryItemKind
import com.sona.android.application.library.HistoryItemStatus
import com.sona.android.application.library.HistoryMediaSource
import com.sona.android.application.library.HistoryScope
import com.sona.android.application.library.HistoryWorkspaceCounts
import com.sona.android.application.library.HistoryWorkspacePage
import com.sona.android.application.library.HistoryWorkspacePort
import com.sona.android.application.library.HistoryWorkspaceQuery
import com.sona.android.application.library.HistoryWorkspaceSummary
import com.sona.android.application.library.ProjectFields
import com.sona.android.application.library.ProjectRecord
import com.sona.android.application.library.ProjectWorkspacePort
import com.sona.android.application.library.SnapshotLabelPatch
import com.sona.android.application.library.TranscriptSnapshot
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
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.vocabulary.DictionaryScopeTarget
import com.sona.android.application.vocabulary.DictionaryTermInput
import com.sona.android.application.vocabulary.DictionaryTermTarget
import com.sona.android.application.vocabulary.KnownProjectRef
import com.sona.android.application.vocabulary.PolishCustomPreset
import com.sona.android.application.vocabulary.PolishKeywordSet
import com.sona.android.application.vocabulary.ResolvedVocabularyTerms
import com.sona.android.application.vocabulary.SummaryCustomTemplate
import com.sona.android.application.vocabulary.TextReplacementRule
import com.sona.android.application.vocabulary.TextReplacementSet
import com.sona.android.application.vocabulary.VocabularyConfigPort
import com.sona.android.application.vocabulary.VocabularySettingsSnapshot
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class LibraryViewModelAiTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @Test
    fun `executes summary templates translation options polish modes and summary editing`() =
        runTest(mainDispatcherRule.dispatcher) {
            val segments = listOf(TranscriptSegment("s1", "raw sona", 0.0, 1.0, true))
            val published = mutableListOf<Pair<String, String>>()
            val historyWorkspace = FakeHistoryWorkspace(segments)
            val llmTasks = RecordingLlmTaskPort()
            val llmHistory = FakeLlmHistoryPort()
            val llmConfig = FakeFeatureLlmConfigurationPort()
            val vocabConfig = FakeVocabPort()

            val vm = LibraryViewModel(
                library = historyWorkspace,
                projects = object : ProjectWorkspacePort {
                    override suspend fun listProjects(): List<ProjectRecord> = emptyList()
                    override suspend fun createProject(request: ProjectFields): ProjectRecord =
                        throw UnsupportedOperationException()
                    override suspend fun updateProject(original: ProjectRecord, request: ProjectFields): ProjectRecord? = null
                    override suspend fun reorderProjects(projectIds: List<String>): List<ProjectRecord> = error("Unexpected reorder")
                    override suspend fun deleteProject(projectId: String) {}
                },
                exporter = TranscriptExportPort { request ->
                    TranscriptExportResult(request.outputPath, 0L)
                },
                files = object : LibraryFileTransferPort {
                    override suspend fun publishAudio(source: HistoryMediaSource, destinationUri: String) = error("Unexpected audio export")
                    override suspend fun publishArchive(destinationUri: String, write: suspend (ArchiveWriter) -> Unit) = error("Unexpected archive export")
                    override suspend fun stageImport(sourceUri: String) = ""
                    override suspend fun publishExport(stagedPath: String, destinationUri: String) {}
                    override suspend fun createExportStagingPath(fileName: String) = fileName
                    override suspend fun cleanup(path: String) {}
                    override suspend fun publishText(text: String, destinationUri: String) { published += text to destinationUri }
                },
                llmTasks = llmTasks,
                llmHistory = llmHistory,
                llmConfiguration = llmConfig,
                vocabularyConfig = vocabConfig,
            )

            vm.loadTranscript("h-1")
            advanceUntilIdle()

            // Translation only configured; summary & polish unbound -> independent flags and needsConfiguration!
            assertTrue(vm.state.value.llm.translationAvailable)
            assertFalse(vm.state.value.llm.summaryAvailable)
            assertFalse(vm.state.value.llm.polishAvailable)

            vm.summarizeCurrent()
            advanceUntilIdle()
            assertTrue(vm.state.value.llm.needsConfiguration)
            vm.clearLlmConfigurationPrompt()

            // Creating notes never needs a provider, and does not invoke an AI task.
            vm.updateSummaryContent("   ")
            advanceUntilIdle()
            assertEquals(null, llmHistory.savedSummary)
            vm.updateSummaryContent("My notes")
            advanceUntilIdle()
            assertEquals("My notes", llmHistory.savedSummary?.content)
            assertEquals("raw sona", llmHistory.savedSummary?.sourceFingerprint)
            assertEquals(null, llmTasks.lastSummaryTemplate)

            // Enable summary & polish slots
            llmConfig.enableSummaryAndPolish()
            advanceUntilIdle()
            assertTrue(vm.state.value.llm.summaryAvailable)
            assertTrue(vm.state.value.llm.polishAvailable)

            // Select custom summary template and summarize
            vm.selectSummaryTemplate("tpl-custom")
            vm.summarizeCurrent()
            advanceUntilIdle()
            assertEquals("tpl-custom", llmTasks.lastSummaryTemplate?.id)
            assertEquals("Bullet instructions", llmTasks.lastSummaryTemplate?.instructions)

            // Inline edit persisted summary
            vm.updateSummaryContent("Edited summary text")
            advanceUntilIdle()
            assertEquals("Edited summary text", vm.state.value.llm.summary?.content)
            assertEquals("Edited summary text", llmHistory.savedSummary?.content)

            vm.exportSummary("h-2", "content://wrong")
            advanceUntilIdle()
            vm.exportSummary("h-1", "content://summary.md")
            advanceUntilIdle()
            assertEquals(listOf("Edited summary text" to "content://summary.md"), published)

            // Select source language & translate (uses dictionary hotwords, not polish context/keywords)
            vm.selectSourceLanguage("en")
            vm.selectPolishPreset("p-custom")
            vm.translateCurrent("ja", "Japanese")
            advanceUntilIdle()
            assertEquals("en", llmTasks.lastTranslateSourceLang)
            assertEquals("ja", llmTasks.lastTranslateTargetLang)
            assertEquals(null, llmTasks.lastTranslateContext)
            assertEquals("Sona", llmTasks.lastTranslateKeywords)
            assertEquals(1, llmTasks.lastTranslateReplacements.size)

            // Select formal preset & polish
            vm.selectPolishPreset("formal")
            vm.polishCurrent()
            advanceUntilIdle()
            assertEquals(LlmPolishMode.FORMAL, llmTasks.lastPolishMode)
            assertEquals("UniFFI", llmTasks.lastPolishKeywords)
            assertEquals(listOf(TranscriptSnapshotReason.TRANSLATE, TranscriptSnapshotReason.POLISH), historyWorkspace.reasons)
            assertEquals(listOf("Japanese", "Formal Written"), historyWorkspace.labels)

            vm.updateSummaryContent("Revised notes")
            advanceUntilIdle()
            assertEquals("Polished Sona", llmHistory.savedSummary?.sourceFingerprint)
            llmHistory.rejectDeletion = true
            vm.deleteSummary()
            advanceUntilIdle()
            assertTrue(vm.state.value.operationError)
            assertEquals("Revised notes", vm.state.value.llm.summary?.content)
            llmHistory.rejectDeletion = false
            val synced = checkNotNull(llmHistory.savedSummary).copy(content = "Updated on desktop")
            llmHistory.savedSummary = synced
            vm.updateSummaryContent("Older local draft")
            advanceUntilIdle()
            assertTrue(vm.state.value.llm.summaryConflict)
            assertEquals(synced, vm.state.value.llm.summary)
            assertEquals(synced, llmHistory.savedSummary)
            vm.aiWorkspaceOptionsActions().onDeleteSummary()
            advanceUntilIdle()
            assertEquals(null, llmHistory.savedSummary)
            assertEquals(null, vm.state.value.llm.summary)
            assertFalse(vm.state.value.llm.summarySaving)

            // Manual snapshot lifecycle: create, pin, rename, and delete
            vm.createManualSnapshot("h-1", "Before review")
            advanceUntilIdle()
            assertEquals(1, vm.state.value.snapshots.size)
            val createdSnap = vm.state.value.snapshots.single()
            assertEquals(TranscriptSnapshotReason.MANUAL_CHECKPOINT, createdSnap.reason)
            assertEquals("Before review", createdSnap.label)
            assertFalse(createdSnap.pinned)

            vm.toggleSnapshotPin("h-1", createdSnap)
            advanceUntilIdle()
            assertTrue(vm.state.value.snapshots.single().pinned)

            vm.updateSnapshotLabel("h-1", createdSnap.id, "Reviewed v1")
            advanceUntilIdle()
            assertEquals("Reviewed v1", vm.state.value.snapshots.single().label)

            vm.deleteSnapshot("h-1", createdSnap.id)
            advanceUntilIdle()
            assertTrue(vm.state.value.snapshots.isEmpty())

            // Initial snapshots cannot be unpinned or deleted via ViewModel
            val initialSnap = TranscriptSnapshot(
                id = "initial-h-1",
                historyId = "h-1",
                reason = TranscriptSnapshotReason.INITIAL,
                createdAtEpochMillis = 1L,
                segmentCount = 1L,
                pinned = true,
                matchesCurrent = true,
            )
            historyWorkspace.snapshots.add(initialSnap)
            vm.loadTranscript("h-1")
            advanceUntilIdle()
            vm.toggleSnapshotPin("h-1", initialSnap)
            vm.deleteSnapshot("h-1", initialSnap.id)
            advanceUntilIdle()
            assertEquals(listOf(initialSnap), vm.state.value.snapshots)
            historyWorkspace.snapshots.clear()

            // AI Workspace selections persist back to VocabularyConfigPort, and external updates propagate
            assertEquals("tpl-custom", vocabConfig.settingsFlow.value.summaryTemplateId)
            assertEquals("formal", vocabConfig.settingsFlow.value.polishPresetId)
            assertEquals("ja", vocabConfig.settingsFlow.value.translationLanguage)

            vocabConfig.saveTranslationLanguage("ko")
            advanceUntilIdle()
            assertEquals("ko", vm.state.value.llm.targetLanguage)

            // Switching to another recording not in current items list resolves projectId via loadItem()
            vm.loadTranscript("h-2")
            advanceUntilIdle()
            assertEquals(com.sona.android.application.llm.LlmTaskState.Idle, vm.state.value.llm.task)
            assertFalse(vm.state.value.llm.needsConfiguration)
            assertEquals("proj-remote", (vm.state.value.detail as LibraryDetailUiState.Ready).projectId)

            vm.translateCurrent("ja", "Japanese")
            advanceUntilIdle()
            assertEquals("proj-remote", vocabConfig.lastResolvedProjectId)

            historyWorkspace.conflict = true
            vm.polishCurrent()
            advanceUntilIdle()
            assertTrue(vm.state.value.transcriptConflict)
            assertEquals(com.sona.android.application.llm.LlmTaskState.Idle, vm.state.value.llm.task)
            assertEquals(segments, (vm.state.value.detail as LibraryDetailUiState.Ready).segments)
        }
}

private class FakeHistoryWorkspace(
    private val segments: List<TranscriptSegment>,
) : HistoryWorkspacePort {
    var conflict = false
    val reasons = mutableListOf<TranscriptSnapshotReason>()
    val labels = mutableListOf<String?>()
    override suspend fun commitTranscriptChange(
            historyId: String,
            reason: TranscriptSnapshotReason,
            baseSegments: List<TranscriptSegment>,
            segments: List<TranscriptSegment>,
            snapshotLabel: String?,
        ): CommitTranscriptEditResult {
        if (conflict) return CommitTranscriptEditResult.Conflict(baseSegments)
        reasons += reason
        labels += snapshotLabel
        return CommitTranscriptEditResult.Committed(
            TranscriptSnapshot("id", historyId, reason, 1, segments.size.toLong(), label = snapshotLabel, matchesCurrent = true),
        )
    }
    override suspend fun query(request: HistoryWorkspaceQuery): HistoryWorkspacePage {
        val item = HistoryItem(
            historyId = "h-1",
            title = "Recording",
            timestampEpochMillis = 0L,
            durationMillis = 1000L,
            previewText = "raw sona",
            status = HistoryItemStatus.COMPLETE,
            kind = HistoryItemKind.RECORDING,
            projectId = "proj-1",
            audioAvailable = false,
        )
        return HistoryWorkspacePage(
            items = listOf(item),
            filteredItemCount = 1L,
            hasMore = false,
            summary = HistoryWorkspaceSummary(
                totalItems = 1L,
                totalDurationMillis = 1000L,
                latestTimestampEpochMillis = 0L,
                recordingCount = 1L,
                batchCount = 0L,
            ),
            counts = HistoryWorkspaceCounts(1L, 0L, mapOf("proj-1" to 1L)),
        )
    }
    override suspend fun loadItem(historyId: String): HistoryItem? = if (historyId == "h-2") {
        HistoryItem(
            historyId = "h-2",
            title = "Deep Linked",
            timestampEpochMillis = 0L,
            durationMillis = 1000L,
            previewText = "raw sona",
            status = HistoryItemStatus.COMPLETE,
            kind = HistoryItemKind.RECORDING,
            projectId = "proj-remote",
            audioAvailable = false,
        )
    } else null
    val snapshots = mutableListOf<TranscriptSnapshot>()
    override suspend fun loadTranscript(historyId: String): List<TranscriptSegment> = segments
    override suspend fun listSnapshots(historyId: String): List<TranscriptSnapshot> = snapshots.toList()
    override suspend fun loadSnapshot(historyId: String, snapshotId: String) = null
    override suspend fun createManualSnapshot(
        historyId: String,
        segments: List<TranscriptSegment>,
        label: String?,
        pinned: Boolean,
    ): TranscriptSnapshot {
        val snap = TranscriptSnapshot(
            id = "manual-${snapshots.size + 1}",
            historyId = historyId,
            reason = TranscriptSnapshotReason.MANUAL_CHECKPOINT,
            createdAtEpochMillis = 100L + snapshots.size,
            segmentCount = segments.size.toLong(),
            label = label,
            pinned = pinned,
        )
        snapshots.add(0, snap)
        return snap
    }
    override suspend fun updateSnapshotMeta(
        historyId: String,
        snapshotId: String,
        label: SnapshotLabelPatch,
        pinned: Boolean?,
    ): TranscriptSnapshot {
        val idx = snapshots.indexOfFirst { it.id == snapshotId }
        val existing = snapshots[idx]
        val next = existing.copy(
            label = when (label) {
                SnapshotLabelPatch.Unchanged -> existing.label
                is SnapshotLabelPatch.Set -> label.value
            },
            pinned = pinned ?: existing.pinned,
        )
        snapshots[idx] = next
        return next
    }
    override suspend fun deleteSnapshot(historyId: String, snapshotId: String) {
        snapshots.removeAll { it.id == snapshotId }
    }
    override suspend fun updateTitle(historyId: String, title: String) {}
    override suspend fun updateProjectAssignment(ids: List<String>, projectId: String?) {}
    override suspend fun trash(ids: List<String>, deletedAtEpochMillis: Long) {}
    override suspend fun restore(ids: List<String>) {}
    override suspend fun purge(ids: List<String>) {}
}

internal class FakeLlmHistoryPort : LlmHistorySummaryPort {
    var savedSummary: LlmSummary? = null
    override suspend fun summarySourceFingerprint(segments: List<TranscriptSegment>) = segments.single().text
    override suspend fun loadSummary(historyId: String): LlmSummary? = savedSummary
    override suspend fun saveMissingSummary(historyId: String, summary: LlmSummary): Boolean {
        if (savedSummary != null) return false
        savedSummary = summary
        return true
    }
    override suspend fun saveSummary(historyId: String, summary: LlmSummary) {
        savedSummary = summary
    }
    var rejectDeletion = false
    override suspend fun deleteSummary(historyId: String) {
        check(!rejectDeletion)
        savedSummary = null
    }
}

internal class FakeFeatureLlmConfigurationPort : LlmConfigurationPort {
    override val providers: Flow<List<LlmProvider>> = MutableStateFlow(emptyList())
    private val config = MutableStateFlow(LlmConfig(configured = false))
    override val configuration: Flow<LlmConfig> = config
    private var allEnabled = false

    fun enableSummaryAndPolish() {
        allEnabled = true
        config.value = config.value.copy(configured = true)
    }

    override suspend fun resolveConfigForFeature(slot: LlmFeatureSlot): LlmConfig? = when (slot) {
        LlmFeatureSlot.TRANSLATION -> LlmConfig(
            providerId = "google_translate_free",
            strategy = "GOOGLE_TRANSLATE_FREE",
            baseUrl = "https://translate.googleapis.com/translate_a/single",
            model = "google_translate_free",
            configured = true,
        )
        LlmFeatureSlot.SUMMARY, LlmFeatureSlot.POLISH -> if (allEnabled) {
            LlmConfig(
                providerId = "open_ai",
                strategy = "OPEN_AI",
                baseUrl = "https://api.openai.com",
                model = "gpt-4o",
                configured = true,
            )
        } else null
    }

    override suspend fun save(config: LlmConfig, apiKey: String) {}
    override suspend fun loadApiKey(): String? = "sk-test"
    override suspend fun loadApiKey(providerId: String): String? = "sk-test"
    override suspend fun listConfiguredProviderIds(): Set<String> = emptySet()
    override suspend fun saveProviderApiKey(providerId: String, apiKey: String) {}
    override suspend fun clearProviderApiKey(providerId: String) {}
    override suspend fun clear() {}
}

internal class FakeVocabPort : VocabularyConfigPort {
    val settingsFlow = MutableStateFlow(
        VocabularySettingsSnapshot(
            polishPresetId = "clean",
            polishCustomPresets = listOf(PolishCustomPreset("p-custom", "Custom", "Formal context")),
            polishKeywordSets = listOf(PolishKeywordSet("kw1", "Core", "UniFFI")),
            translationLanguage = "zh",
            summaryEnabled = true,
            summaryTemplateId = "general",
            summaryCustomTemplates = listOf(SummaryCustomTemplate("tpl-custom", "Brief", "Bullet instructions")),
        ),
    )
    override val settings: Flow<VocabularySettingsSnapshot> = settingsFlow

    override suspend fun currentSettings() = settingsFlow.value
    override suspend fun updateDictionaryContent(content: String, knownProjects: List<KnownProjectRef>) {}
    override suspend fun addDictionaryTerm(input: DictionaryTermInput, scope: DictionaryScopeTarget, knownProjects: List<KnownProjectRef>) {}
    override suspend fun updateDictionaryTerm(oldTarget: DictionaryTermTarget, newInput: DictionaryTermInput, scope: DictionaryScopeTarget, knownProjects: List<KnownProjectRef>) {}
    override suspend fun removeDictionaryTerm(target: DictionaryTermTarget, scope: DictionaryScopeTarget, knownProjects: List<KnownProjectRef>) {}
    override suspend fun savePolishPresetId(presetId: String) {
        settingsFlow.value = settingsFlow.value.copy(polishPresetId = presetId)
    }
    override suspend fun upsertPolishCustomPreset(preset: PolishCustomPreset) {}
    override suspend fun deletePolishCustomPreset(id: String) {}
    override suspend fun upsertPolishKeywordSet(keywordSet: PolishKeywordSet) {}
    override suspend fun deletePolishKeywordSet(id: String) {}
    override suspend fun saveTranslationLanguage(languageCode: String) {
        settingsFlow.value = settingsFlow.value.copy(translationLanguage = languageCode)
    }
    override suspend fun saveSummaryEnabled(enabled: Boolean) {}
    override suspend fun saveSummaryTemplateId(templateId: String) {
        settingsFlow.value = settingsFlow.value.copy(summaryTemplateId = templateId)
    }
    override suspend fun upsertSummaryCustomTemplate(template: SummaryCustomTemplate) {}
    override suspend fun deleteSummaryCustomTemplate(id: String) {}
    var lastResolvedProjectId: String? = null
    override suspend fun resolveTermsForProject(projectId: String?, projectName: String?): ResolvedVocabularyTerms {
        lastResolvedProjectId = projectId
        return ResolvedVocabularyTerms(
            hotwords = listOf("Sona :2.0"),
            hotwordsText = "Sona :2.0",
            replacementRuleSets = listOf(
                TextReplacementSet(
                    id = "s1",
                    name = "S1",
                    enabled = true,
                    ignoreCase = false,
                    rules = listOf(TextReplacementRule("1", "sona", "Sona")),
                ),
            ),
        )
    }
    override suspend fun testTextReplacements(text: String, projectId: String?, projectName: String?) = text
    override suspend fun applyTextReplacementsToSegments(
        segments: List<TranscriptSegment>, projectId: String?, projectName: String?,
    ): List<TranscriptSegment> {
        lastResolvedProjectId = projectId
        return segments.map { it.copy(text = it.text.replace("sona", "Sona")) }
    }
}

internal class RecordingLlmTaskPort : LlmTaskPort {
    var lastSummaryTemplate: LlmSummaryTemplate? = null
    var lastTranslateSourceLang: String? = null
    var lastTranslateTargetLang: String? = null
    var lastTranslateContext: String? = null
    var lastTranslateKeywords: String? = null
    var lastTranslateReplacements: List<TextReplacementSet> = emptyList()
    var lastPolishMode: LlmPolishMode? = null
    var lastPolishKeywords: String? = null

    override suspend fun summarize(
        historyId: String,
        segments: List<TranscriptSegment>,
        template: LlmSummaryTemplate,
        observer: LlmTaskObserver,
    ): LlmSummary {
        lastSummaryTemplate = template
        return LlmSummary(template.id, "Generated", "2026-12-07T00:00:00Z", segments.single().text)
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
    ): List<TranscriptSegment> {
        lastTranslateTargetLang = targetLanguage
        lastTranslateSourceLang = sourceLanguage
        lastTranslateContext = context
        lastTranslateKeywords = keywords
        lastTranslateReplacements = replacementSets
        return segments.map { it.copy(translation = "translated") }
    }

    override suspend fun polish(
        historyId: String,
        segments: List<TranscriptSegment>,
        observer: LlmTaskObserver,
        context: String?,
        keywords: String?,
        mode: LlmPolishMode?,
    ): List<TranscriptSegment> {
        lastPolishMode = mode
        lastPolishKeywords = keywords
        return segments.map { it.copy(text = "Polished Sona") }
    }
}
