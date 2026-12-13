package com.sona.android.app.feature.library

import com.sona.android.application.recording.RecordingProject
import kotlinx.coroutines.isActive
import com.sona.android.application.library.TranscriptDiffRow
import com.sona.android.application.library.TranscriptDiffStatus
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.application.library.HistoryItem
import com.sona.android.application.library.HistoryItemStatus
import com.sona.android.application.library.HistoryDateFilter
import com.sona.android.application.library.HistoryFilterType
import com.sona.android.application.library.HistoryScope
import com.sona.android.application.library.HistorySortOrder
import com.sona.android.application.library.HistoryWorkspacePort
import com.sona.android.application.library.HistoryWorkspaceQuery
import com.sona.android.application.library.ProjectRecord
import com.sona.android.application.library.ProjectWorkspacePort
import com.sona.android.application.library.TranscriptSnapshot
import com.sona.android.application.library.TranscriptSnapshotDetail
import com.sona.android.application.library.CreateProjectRequest
import com.sona.android.application.library.CommitTranscriptEditRequest
import com.sona.android.application.library.CommitTranscriptEditResult
import com.sona.android.application.library.HistoryMediaSourcePort
import com.sona.android.application.library.TranscriptEditOperation
import com.sona.android.application.library.TranscriptEditorPort
import com.sona.android.application.data.FileTransferPort
import com.sona.android.application.data.TranscriptExportFormat
import com.sona.android.application.data.TranscriptExportMode
import com.sona.android.application.data.TranscriptExportPort
import com.sona.android.application.data.TranscriptExportRequest
import com.sona.android.application.recording.CloudTranscriptionFailure
import com.sona.android.application.recording.CloudTranscriptionOutcome
import com.sona.android.application.recording.CloudTranscriptionRequest
import com.sona.android.application.recording.AudioImportFailure
import com.sona.android.application.recording.AudioImportJobPort
import com.sona.android.application.recording.AudioImportJobState
import com.sona.android.application.recording.AudioImportQueueState
import com.sona.android.application.recording.AudioImportSource
import com.sona.android.application.recording.AudioImportTaskStatus
import com.sona.android.application.recording.ScheduleAudioImport
import com.sona.android.application.recording.ScheduleAudioImportOutcome
import com.sona.android.application.recording.ScheduleAudioRetranscription
import com.sona.android.application.recording.TranscribeRecordingWithCloud
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.media.AudioPlaybackPort
import com.sona.android.application.media.AudioPlaybackState
import com.sona.android.application.media.AudioPlaybackStatus
import com.sona.android.application.llm.LlmConfigurationPort
import com.sona.android.application.llm.LlmFeatureSlot
import com.sona.android.application.llm.LlmHistorySummaryPort
import com.sona.android.application.llm.LlmPolishMode
import com.sona.android.application.llm.LlmSummary
import com.sona.android.application.llm.LlmSummaryTemplate
import com.sona.android.application.llm.LlmTaskKind
import com.sona.android.application.llm.LlmTaskObserver
import com.sona.android.application.llm.LlmTaskPort
import com.sona.android.application.llm.LlmTaskState
import com.sona.android.application.llm.LlmTaskException
import com.sona.android.application.llm.LlmFailureCategory
import com.sona.android.application.vocabulary.DEFAULT_POLISH_PRESET_ID
import com.sona.android.application.vocabulary.DEFAULT_SUMMARY_TEMPLATE_ID
import com.sona.android.application.vocabulary.DEFAULT_TRANSLATION_LANGUAGE
import com.sona.android.application.vocabulary.PolishCustomPreset
import com.sona.android.application.vocabulary.SummaryCustomTemplate
import com.sona.android.application.vocabulary.VocabularyConfigPort
import com.sona.android.application.vocabulary.VocabularySettingsSnapshot
import com.sona.android.application.vocabulary.YamlDictionaryCodec
import com.sona.android.application.vocabulary.findTranslationLanguage
import com.sona.android.application.library.TranscriptSnapshotReason
import com.sona.android.application.recovery.TranscriptEditDraft
import com.sona.android.application.recovery.TranscriptEditRecoveryPort
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import java.util.UUID

private const val SEARCH_DEBOUNCE_MS = 220L

enum class LibraryListError {
    LOAD_FAILED,
}

sealed interface LibraryDetailUiState {
    data object None : LibraryDetailUiState

    data class Loading(
        val historyId: String,
    ) : LibraryDetailUiState

    data class Ready(
        val historyId: String,
        val segments: List<TranscriptSegment>,
        val projectId: String? = null,
    ) : LibraryDetailUiState

    data class Failed(
        val historyId: String,
    ) : LibraryDetailUiState
}

sealed interface CloudTranscriptionUiState {
    data object Idle : CloudTranscriptionUiState

    data class Running(
        val historyId: String,
    ) : CloudTranscriptionUiState

    data class Completed(
        val historyId: String,
    ) : CloudTranscriptionUiState

    data class Failed(
        val historyId: String,
        val reason: CloudTranscriptionFailure,
    ) : CloudTranscriptionUiState
}

data class SnapshotPreview(
    val snapshot: TranscriptSnapshotDetail,
    val baseline: List<TranscriptSegment>,
    val changes: List<TranscriptDiffRow>,
)

data class LibraryUiState(
    val items: List<HistoryItem> = emptyList(),
    val hasMore: Boolean = false,
    val isInitialLoading: Boolean = false,
    val isRefreshing: Boolean = false,
    val isLoadingMore: Boolean = false,
    val listError: LibraryListError? = null,
    val detail: LibraryDetailUiState = LibraryDetailUiState.None,
    val cloudTranscription: CloudTranscriptionUiState = CloudTranscriptionUiState.Idle,
    val audioImport: AudioImportJobState = AudioImportJobState.Idle,
    val audioImportQueue: AudioImportQueueState = AudioImportQueueState(),
    val notQueuedCount: Int = 0,
    val enqueueFailure: AudioImportFailure? = null,
    val query: HistoryWorkspaceQuery = HistoryWorkspaceQuery(),
    val projects: List<ProjectRecord> = emptyList(),
    val selectedIds: Set<String> = emptySet(),
    val snapshots: List<TranscriptSnapshot> = emptyList(),
    val snapshotPreview: SnapshotPreview? = null,
    val snapshotConflict: Boolean = false,
    val workspaceCount: Long = 0,
    val allCount: Long = 0,
    val inboxCount: Long = 0,
    val trashCount: Long = 0,
    val projectCounts: Map<String, Long> = emptyMap(),
    val operationInProgress: Boolean = false,
    val operationError: Boolean = false,
    val playback: AudioPlaybackState = AudioPlaybackState(),
    val editor: TranscriptEditorUiState = TranscriptEditorUiState(),
    val llm: LibraryLlmUiState = LibraryLlmUiState(),
    val detailItem: HistoryItem? = null,
) {
    val recordingProject: RecordingProject? get() {
        val id = (query.scope as? HistoryScope.Project)?.projectId ?: return null
        return RecordingProject(id, projects.firstOrNull { it.id == id }?.name)
    }

    val canRestoreSnapshot: Boolean get() {
        val ready = detail as? LibraryDetailUiState.Ready ?: return false
        val item = items.firstOrNull { it.historyId == ready.historyId } ?: detailItem ?: return false
        return item.historyId == ready.historyId && item.status == HistoryItemStatus.COMPLETE &&
            item.deletedAtEpochMillis == null && !operationInProgress && !editor.active &&
            llm.task !is LlmTaskState.Running && cloudTranscription !is CloudTranscriptionUiState.Running &&
            audioImportQueue.tasks.none { task ->
                task.historyId == ready.historyId &&
                    (task.status == AudioImportTaskStatus.QUEUED || task.status == AudioImportTaskStatus.RUNNING)
            }
    }
}

data class LibraryLlmUiState(
    val summary: LlmSummary? = null,
    val task: LlmTaskState = LlmTaskState.Idle,
    val configurationAvailable: Boolean = false,
    val summaryAvailable: Boolean = false,
    val translationAvailable: Boolean = false,
    val polishAvailable: Boolean = false,
    val summaryEnabled: Boolean = true,
    val needsConfiguration: Boolean = false,
    val targetLanguage: String? = null,
    val targetLanguageName: String? = null,
    val sourceLanguage: String? = null,
    val selectedSummaryTemplateId: String = DEFAULT_SUMMARY_TEMPLATE_ID,
    val summaryCustomTemplates: List<SummaryCustomTemplate> = emptyList(),
    val selectedPolishPresetId: String = DEFAULT_POLISH_PRESET_ID,
    val polishCustomPresets: List<PolishCustomPreset> = emptyList(),
    val activePolishKeywords: String = "",
)

data class AiWorkspaceOptionsActions(
    val onSelectSummaryTemplate: (String) -> Unit = {},
    val onEditSummaryContent: (String) -> Unit = {},
    val onSelectPolishPreset: (String) -> Unit = {},
    val onSelectSourceLanguage: (String?) -> Unit = {},
)

class LibraryViewModel(
    private val library: HistoryWorkspacePort,
    private val transcribeRecordingWithCloud: TranscribeRecordingWithCloud,
    private val scheduleAudioImport: ScheduleAudioImport? = null,
    private val scheduleAudioRetranscription: ScheduleAudioRetranscription? = null,
    private val audioImportJobs: AudioImportJobPort = IdleAudioImportJobPort,
    private val projects: ProjectWorkspacePort,
    private val exporter: TranscriptExportPort,
    private val files: FileTransferPort,
    private val editor: TranscriptEditorPort? = null,
    private val mediaSources: HistoryMediaSourcePort? = null,
    private val playback: AudioPlaybackPort = IdleAudioPlaybackPort,
    private val editRecovery: TranscriptEditRecoveryPort? = null,
    private val llmTasks: LlmTaskPort? = null,
    private val llmHistory: LlmHistorySummaryPort? = null,
    private val llmConfiguration: LlmConfigurationPort? = null,
    private val vocabularyConfig: VocabularyConfigPort? = null,
) : ViewModel() {
    private val mutableState = MutableStateFlow(LibraryUiState())
    val state: StateFlow<LibraryUiState> = mutableState.asStateFlow()

    private var listJob: Job? = null
    private var searchDebounceJob: Job? = null
    private var detailJob: Job? = null
    private var snapshotJob: Job? = null
    private var llmJob: Job? = null
    private var failedListOperation: FailedListOperation? = null
    private var nextOffset: Int = 0
    private var listGeneration: Int = 0
    private var detailGeneration: Int = 0
    private var pendingDetailReloadHistoryId: String? = null
    private var draftSaveJob: Job? = null
    private var editAutoSaveJob: Job? = null
    private var editCommitJob: Job? = null
    private var closeAfterSaveSessionId: String? = null
    private var playbackPrepareJob: Job? = null
    private var playbackTargetHistoryId: String? = null
    private var playbackGeneration: Int = 0
    private val undoStack = ArrayDeque<List<TranscriptSegment>>()
    private val redoStack = ArrayDeque<List<TranscriptSegment>>()
    private val editMutex = Mutex()
    private var lastCoalescedEditKey: Pair<String, Boolean>? = null
    private var lastCoalescedEditAtMillis: Long = 0L
    internal var editClockMillis: () -> Long = { System.nanoTime() / 1_000_000L }
    private val dismissedFailedImportJobIds = mutableSetOf<String>()

    init {
        viewModelScope.launch {
            playback.state.collect { value -> mutableState.update { it.copy(playback = value) } }
        }
        viewModelScope.launch {
            audioImportJobs.state.distinctUntilChanged().collect { importState ->
                val previous = mutableState.value.audioImport
                mutableState.update { it.copy(audioImport = importState) }
                if (
                    importState is AudioImportJobState.Completed &&
                    importState != previous
                ) {
                    refresh()
                }
            }
        }
        viewModelScope.launch {
            audioImportJobs.queueState.distinctUntilChanged().collect { queueState ->
                queueState.tasks
                    .filter { it.status != AudioImportTaskStatus.FAILED }
                    .forEach { dismissedFailedImportJobIds.remove(it.jobId) }
                val visibleQueueState = queueState.copy(
                    tasks = queueState.tasks.filterNot {
                        it.status == AudioImportTaskStatus.FAILED && it.jobId in dismissedFailedImportJobIds
                    },
                )
                val previousSucceeded = mutableState.value.audioImportQueue.tasks
                    .filter { it.status == AudioImportTaskStatus.SUCCEEDED }
                    .mapTo(mutableSetOf()) { it.jobId }
                val newlySucceeded = visibleQueueState.tasks.filter {
                    it.status == AudioImportTaskStatus.SUCCEEDED && it.jobId !in previousSucceeded
                }
                mutableState.update { it.copy(audioImportQueue = visibleQueueState) }
                if (newlySucceeded.isNotEmpty()) {
                    val active = mutableState.value.detail as? LibraryDetailUiState.Ready
                    if (active != null && newlySucceeded.any { it.historyId == active.historyId }) {
                        refreshSilently()
                    } else refresh()
                }
            }
        }
        if (llmConfiguration != null) {
            viewModelScope.launch {
                merge(
                    llmConfiguration.configuration.map {},
                    llmConfiguration.serviceSettings.map {},
                    llmConfiguration.credentialChanges.map {},
                ).collect {
                    suspend fun checkSlot(slot: LlmFeatureSlot): Boolean {
                        val resolved = runCatching { llmConfiguration.resolveConfigForFeature(slot) }.getOrNull()
                            ?: return false
                        val key = runCatching { llmConfiguration.loadApiKey(resolved.providerId) }.getOrNull()
                        return resolved.validate(key)
                    }
                    val summaryReady = checkSlot(LlmFeatureSlot.SUMMARY)
                    val translationReady = checkSlot(LlmFeatureSlot.TRANSLATION)
                    val polishReady = checkSlot(LlmFeatureSlot.POLISH)
                    mutableState.update {
                        it.copy(
                            llm = it.llm.copy(
                                configurationAvailable = summaryReady || translationReady || polishReady,
                                summaryAvailable = summaryReady,
                                translationAvailable = translationReady,
                                polishAvailable = polishReady,
                            ),
                        )
                    }
                }
            }
        }
        viewModelScope.launch {
            vocabularyConfig?.settings?.collect { vocab ->
                mutableState.update { state ->
                    state.copy(
                        llm = state.llm.copy(
                            summaryEnabled = vocab.summaryEnabled,
                            selectedSummaryTemplateId = vocab.summaryTemplateId,
                            summaryCustomTemplates = vocab.summaryCustomTemplates,
                            selectedPolishPresetId = vocab.polishPresetId,
                            polishCustomPresets = vocab.polishCustomPresets,
                            activePolishKeywords = vocab.combinedPolishKeywords().orEmpty(),
                            targetLanguage = vocab.translationLanguage,
                            targetLanguageName = findTranslationLanguage(vocab.translationLanguage)?.englishName,
                        ),
                    )
                }
            }
        }
    }

    fun importAudio(sourceLocators: List<String>) {
        val sources = sourceLocators.filter(String::isNotBlank).map(::AudioImportSource)
        if (sources.isEmpty()) return
        val project = mutableState.value.recordingProject
        mutableState.update { it.copy(notQueuedCount = 0, enqueueFailure = null) }
        viewModelScope.launch {
            val outcomes = scheduleAudioImport?.scheduleAll(sources, project?.id, project?.name)
                ?: sources.map { ScheduleAudioImportOutcome.NeedsConfiguration }
            val failed = outcomes.count { it !is ScheduleAudioImportOutcome.Scheduled }
            if (failed == 0) return@launch
            val reason = if (ScheduleAudioImportOutcome.NeedsConfiguration in outcomes) {
                AudioImportFailure.CONFIGURATION
            } else AudioImportFailure.INVALID_SOURCE
            mutableState.update { it.copy(notQueuedCount = failed, enqueueFailure = reason) }
        }
    }

    fun cancelAudioImport() {
        val running = mutableState.value.audioImport as? AudioImportJobState.Running ?: return
        cancelAudioImportJob(running.jobId)
    }

    fun cancelAudioImportJob(jobId: String) {
        if (jobId.isBlank()) return
        viewModelScope.launch { audioImportJobs.cancel(jobId) }
    }

    fun dismissAudioImportFailure(jobId: String?) {
        if (!jobId.isNullOrBlank()) {
            dismissedFailedImportJobIds += jobId
            mutableState.update { state ->
                val currentImport = state.audioImport
                val nextImport = if (currentImport is AudioImportJobState.Failed && currentImport.jobId == jobId) {
                    AudioImportJobState.Idle
                } else {
                    currentImport
                }
                state.copy(
                    audioImport = nextImport,
                    audioImportQueue = state.audioImportQueue.copy(
                        tasks = state.audioImportQueue.tasks.filterNot {
                            it.jobId == jobId && it.status == AudioImportTaskStatus.FAILED
                        },
                    ),
                )
            }
            viewModelScope.launch { audioImportJobs.cancel(jobId) }
        } else {
            mutableState.update { state ->
                if (state.enqueueFailure != null) {
                    state.copy(notQueuedCount = 0, enqueueFailure = null)
                } else if (state.audioImport is AudioImportJobState.Failed) {
                    state.copy(audioImport = AudioImportJobState.Idle)
                } else {
                    state
                }
            }
        }
    }

    fun transcribeWithCurrentEngine(item: HistoryItem) {
        if (mutableState.value.operationInProgress) return
        val itemImportActive = mutableState.value.audioImportQueue.tasks.any { task ->
            task.historyId == item.historyId &&
                (task.status == AudioImportTaskStatus.QUEUED || task.status == AudioImportTaskStatus.RUNNING)
        }
        if (
            mutableState.value.editor.dirty ||
            !item.audioAvailable ||
            item.audioPath.isBlank() ||
            itemImportActive
        ) return
        val schedule = scheduleAudioRetranscription ?: return
        val projectName = item.projectId?.let { id ->
            mutableState.value.projects.firstOrNull { it.id == id }?.name
        }
        viewModelScope.launch {
            when (
                schedule(
                    historyId = item.historyId,
                    audioPath = item.audioPath,
                    displayName = item.title,
                    durationMillis = item.durationMillis,
                    projectId = item.projectId,
                    projectName = projectName,
                )
            ) {
                is ScheduleAudioImportOutcome.Scheduled -> Unit
                ScheduleAudioImportOutcome.NeedsConfiguration -> mutableState.update {
                    it.copy(audioImport = AudioImportJobState.Failed(null, AudioImportFailure.CONFIGURATION))
                }
                ScheduleAudioImportOutcome.Failed -> mutableState.update {
                    it.copy(audioImport = AudioImportJobState.Failed(null, AudioImportFailure.INVALID_SOURCE))
                }
            }
        }
    }

    fun refresh() = refresh(showIndicator = true)

    fun refreshSilently() {
        refresh(showIndicator = false)
        val activeDetailId = (mutableState.value.detail as? LibraryDetailUiState.Ready)?.historyId ?: return
        val editorState = mutableState.value.editor
        if (editorState.active && editorState.historyId == activeDetailId) {
            pendingDetailReloadHistoryId = activeDetailId
        } else {
            pendingDetailReloadHistoryId = null
            loadTranscript(activeDetailId)
        }
    }

    private fun refresh(showIndicator: Boolean, reloadProjects: Boolean = true) {
        val generation = ++listGeneration
        listJob?.cancel()
        val currentState = mutableState.value
        val hasItems = currentState.items.isNotEmpty()
        if (!hasItems || showIndicator || currentState.isLoadingMore || currentState.listError != null) {
            mutableState.update {
                it.copy(
                    isInitialLoading = !hasItems,
                    isRefreshing = showIndicator && hasItems,
                    isLoadingMore = false,
                    listError = null,
                )
            }
        }
        listJob = viewModelScope.launch {
            try {
                val page = library.query(mutableState.value.query.copy(offset = 0, limit = PAGE_SIZE))
                if (generation != listGeneration) return@launch
                val loadedProjects = if (reloadProjects) {
                    runCatching { projects.listProjects() }.getOrNull()
                } else {
                    null
                }
                if (generation != listGeneration) return@launch
                nextOffset = page.items.size
                failedListOperation = null
                val allScopeCount = page.counts.inbox + page.counts.byProjectId.values.sum()
                val nextItems = page.items.distinctBy(HistoryItem::historyId)
                val nextHasMore = page.hasMore && page.items.isNotEmpty()
                mutableState.update { state ->
                    val nextProjects = loadedProjects ?: state.projects
                    val refreshedDetailItem = state.detailItem?.let { currentDetailItem ->
                        nextItems.firstOrNull { it.historyId == currentDetailItem.historyId }
                            ?: currentDetailItem
                    }
                    if (
                        state.items == nextItems &&
                        state.hasMore == nextHasMore &&
                        !state.isInitialLoading &&
                        !state.isRefreshing &&
                        state.listError == null &&
                        state.workspaceCount == page.filteredItemCount &&
                        state.allCount == allScopeCount &&
                        state.inboxCount == page.counts.inbox &&
                        state.trashCount == page.counts.trash &&
                        state.projectCounts == page.counts.byProjectId &&
                        state.projects == nextProjects &&
                        state.detailItem == refreshedDetailItem
                    ) {
                        state
                    } else {
                        state.copy(
                            items = nextItems,
                            hasMore = nextHasMore,
                            isInitialLoading = false,
                            isRefreshing = false,
                            listError = null,
                            workspaceCount = page.filteredItemCount,
                            allCount = allScopeCount,
                            inboxCount = page.counts.inbox,
                            trashCount = page.counts.trash,
                            projectCounts = page.counts.byProjectId,
                            projects = nextProjects,
                            detailItem = refreshedDetailItem,
                        )
                    }
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                if (generation != listGeneration) return@launch
                failedListOperation = FailedListOperation.REFRESH
                mutableState.update {
                    it.copy(
                        isInitialLoading = false,
                        isRefreshing = false,
                        listError = LibraryListError.LOAD_FAILED,
                    )
                }
            }
        }
    }

    fun loadNextPage() {
        val current = mutableState.value
        if (
            !current.hasMore ||
            current.isInitialLoading ||
            current.isRefreshing ||
            current.isLoadingMore
        ) {
            return
        }
        val generation = listGeneration
        val offset = nextOffset
        mutableState.update { it.copy(isLoadingMore = true, listError = null) }
        listJob = viewModelScope.launch {
            try {
                var pageOffset = offset
                while (true) {
                    val page = library.query(mutableState.value.query.copy(offset = pageOffset, limit = PAGE_SIZE))
                    if (generation != listGeneration) return@launch
                    val existingIds = mutableState.value.items
                        .mapTo(mutableSetOf(), HistoryItem::historyId)
                    val containsNewItem = page.items.any { it.historyId !in existingIds }
                    val pageHasMore = page.hasMore && page.items.isNotEmpty()
                    nextOffset = pageOffset + page.items.size
                    if (containsNewItem || !pageHasMore) {
                        failedListOperation = null
                        mutableState.update { state ->
                            state.copy(
                                items = (state.items + page.items)
                                    .distinctBy(HistoryItem::historyId),
                                hasMore = pageHasMore,
                                isLoadingMore = false,
                                listError = null,
                            )
                        }
                        break
                    }
                    pageOffset = nextOffset
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                if (generation != listGeneration) return@launch
                failedListOperation = FailedListOperation.LOAD_MORE
                mutableState.update {
                    it.copy(
                        isLoadingMore = false,
                        listError = LibraryListError.LOAD_FAILED,
                    )
                }
            }
        }
    }

    fun retryList() {
        when (failedListOperation) {
            FailedListOperation.LOAD_MORE -> loadNextPage()
            FailedListOperation.REFRESH,
            null,
            -> refresh()
        }
    }

    fun loadTranscript(historyId: String) {
        if (historyId.isBlank()) return
        releasePlayback()
        closeSnapshot()
        val generation = ++detailGeneration
        detailJob?.cancel()
        llmJob?.cancel()
        llmJob = null
        mutableState.update {
            it.copy(
                detail = LibraryDetailUiState.Loading(historyId),
                snapshotConflict = false,
                detailItem = it.items.firstOrNull { item -> item.historyId == historyId }
                    ?: it.detailItem?.takeIf { item -> item.historyId == historyId },
                cloudTranscription = it.cloudTranscription.clearedOnReload(),
                llm = it.llm.copy(
                    summary = null,
                    task = LlmTaskState.Idle,
                    needsConfiguration = false,
                ),
            )
        }
        preparePlayback(historyId)
        detailJob = viewModelScope.launch {
            try {
                val segments = library.loadTranscript(historyId)
                if (generation != detailGeneration) return@launch
                val currentEditor = mutableState.value.editor
                if (currentEditor.active && currentEditor.historyId != historyId && !currentEditor.dirty) {
                    undoStack.clear()
                    redoStack.clear()
                    mutableState.update { it.copy(editor = TranscriptEditorUiState()) }
                }
                val resolvedItem = mutableState.value.items.firstOrNull { it.historyId == historyId }
                    ?: runCatching { library.loadItem(historyId) }.getOrNull()
                val resolvedProjectId = resolvedItem?.projectId
                if (generation != detailGeneration) return@launch
                mutableState.update {
                    it.copy(
                        detail = LibraryDetailUiState.Ready(historyId, segments, projectId = resolvedProjectId),
                        detailItem = resolvedItem ?: it.detailItem?.takeIf { item -> item.historyId == historyId },
                        llm = it.llm.copy(summary = runCatching { llmHistory?.loadSummary(historyId) }.getOrNull()),
                        snapshots = runCatching { library.listSnapshots(historyId) }.getOrDefault(emptyList()),
                        snapshotPreview = null,
                    )
                }
                restoreDraft(historyId, segments)
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                if (generation != detailGeneration) return@launch
                mutableState.update {
                    it.copy(detail = LibraryDetailUiState.Failed(historyId))
                }
            }
        }
    }

    fun selectSummaryTemplate(templateId: String) {
        mutableState.update { it.copy(llm = it.llm.copy(selectedSummaryTemplateId = templateId)) }
        viewModelScope.launch {
            runCatching { vocabularyConfig?.saveSummaryTemplateId(templateId) }
        }
    }

    fun selectPolishPreset(presetId: String) {
        mutableState.update { it.copy(llm = it.llm.copy(selectedPolishPresetId = presetId)) }
        viewModelScope.launch {
            runCatching { vocabularyConfig?.savePolishPresetId(presetId) }
        }
    }

    fun selectSourceLanguage(languageCode: String?) {
        mutableState.update { it.copy(llm = it.llm.copy(sourceLanguage = languageCode)) }
    }

    fun updateSummaryContent(content: String) {
        val historyPort = llmHistory ?: return
        val detail = mutableState.value.detail as? LibraryDetailUiState.Ready ?: return
        val trimmed = content.trim()
        if (trimmed.isEmpty()) return
        val expectedGeneration = detailGeneration
        val existing = mutableState.value.llm.summary
        val updated = LlmSummary(
            templateId = existing?.templateId ?: mutableState.value.llm.selectedSummaryTemplateId,
            content = trimmed,
            generatedAt = com.sona.android.application.llm.currentUtcIsoTimestamp(),
            sourceFingerprint = existing?.sourceFingerprint.orEmpty(),
        )
        viewModelScope.launch {
            runCatching { historyPort.saveSummary(detail.historyId, updated) }
                .onSuccess {
                    if (detailGeneration == expectedGeneration &&
                        (mutableState.value.detail as? LibraryDetailUiState.Ready)?.historyId == detail.historyId
                    ) {
                        mutableState.update { it.copy(llm = it.llm.copy(summary = updated)) }
                    }
                }
                .onFailure { error ->
                    if (error is CancellationException) throw error
                    if (detailGeneration == expectedGeneration &&
                        (mutableState.value.detail as? LibraryDetailUiState.Ready)?.historyId == detail.historyId
                    ) {
                        mutableState.update { it.copy(operationError = true) }
                    }
                }
        }
    }

    fun aiWorkspaceOptionsActions(): AiWorkspaceOptionsActions = AiWorkspaceOptionsActions(
        onSelectSummaryTemplate = ::selectSummaryTemplate,
        onEditSummaryContent = ::updateSummaryContent,
        onSelectPolishPreset = ::selectPolishPreset,
        onSelectSourceLanguage = ::selectSourceLanguage,
    )

    fun summarizeCurrent() = runLlm(LlmTaskKind.SUMMARY)
    fun translateCurrent(targetLanguage: String, targetLanguageName: String? = null) = runLlm(LlmTaskKind.TRANSLATE, targetLanguage, targetLanguageName)
    fun polishCurrent() = runLlm(LlmTaskKind.POLISH)
    fun retryLlm() {
        when (val task = mutableState.value.llm.task) {
            is LlmTaskState.Failed -> runLlm(task.kind, mutableState.value.llm.targetLanguage, mutableState.value.llm.targetLanguageName)
            else -> Unit
        }
    }

    fun clearLlmConfigurationPrompt() = mutableState.update { it.copy(llm = it.llm.copy(needsConfiguration = false)) }

    private fun runLlm(kind: LlmTaskKind, targetLanguage: String? = null, targetLanguageName: String? = null) {
        if (mutableState.value.operationInProgress || mutableState.value.editor.active) return
        val tasks = llmTasks ?: return
        val historyPort = llmHistory ?: return
        val detail = mutableState.value.detail as? LibraryDetailUiState.Ready ?: return
        val currentLlm = mutableState.value.llm
        val normalizedTargetLanguage = targetLanguage?.trim()?.takeIf { it.isNotEmpty() }
        if (kind == LlmTaskKind.TRANSLATE && normalizedTargetLanguage != null) {
            val resolvedName = targetLanguageName ?: findTranslationLanguage(normalizedTargetLanguage)?.englishName
            mutableState.update {
                it.copy(
                    llm = it.llm.copy(
                        targetLanguage = normalizedTargetLanguage,
                        targetLanguageName = resolvedName,
                    ),
                )
            }
            viewModelScope.launch {
                runCatching { vocabularyConfig?.saveTranslationLanguage(normalizedTargetLanguage) }
            }
        }
        val featureAvailable = when (kind) {
            LlmTaskKind.SUMMARY -> currentLlm.summaryAvailable
            LlmTaskKind.TRANSLATE -> currentLlm.translationAvailable
            LlmTaskKind.POLISH -> currentLlm.polishAvailable
        }
        if (!featureAvailable) {
            mutableState.update { it.copy(llm = it.llm.copy(needsConfiguration = true, task = LlmTaskState.Failed(kind, LlmFailureCategory.NOT_CONFIGURED))) }
            return
        }
        if (detail.segments.isEmpty() || currentLlm.task is LlmTaskState.Running) return
        val expectedGeneration = detailGeneration
        val historyId = detail.historyId
        val initialProjectId = detail.projectId
            ?: mutableState.value.items.firstOrNull { it.historyId == historyId }?.projectId
        val vocabSnapshot = VocabularySettingsSnapshot(
            polishPresetId = currentLlm.selectedPolishPresetId,
            polishCustomPresets = currentLlm.polishCustomPresets,
            polishKeywords = currentLlm.activePolishKeywords,
            translationLanguage = normalizedTargetLanguage ?: currentLlm.targetLanguage ?: DEFAULT_TRANSLATION_LANGUAGE,
            summaryEnabled = currentLlm.summaryEnabled,
            summaryTemplateId = currentLlm.selectedSummaryTemplateId,
            summaryCustomTemplates = currentLlm.summaryCustomTemplates,
        )
        mutableState.update {
            it.copy(
                llm = it.llm.copy(
                    task = LlmTaskState.Running(kind, com.sona.android.application.llm.LlmTaskProgress(0, 0)),
                ),
            )
        }
        fun isStillViewingTarget(): Boolean =
            detailGeneration == expectedGeneration &&
                (mutableState.value.detail as? LibraryDetailUiState.Ready)?.historyId == historyId

        suspend fun commitAiChange(reason: TranscriptSnapshotReason, result: List<TranscriptSegment>) {
            if (library.commitTranscriptChange(historyId, reason, detail.segments, result) is CommitTranscriptEditResult.Conflict) {
                throw LlmTaskException(LlmFailureCategory.INVALID_RESPONSE)
            }
        }

        llmJob?.cancel()
        llmJob = viewModelScope.launch {
            try {
                val observer = LlmTaskObserver { state ->
                    if (isStillViewingTarget()) {
                        mutableState.update { it.copy(llm = it.llm.copy(task = state)) }
                    }
                }
                when (kind) {
                    LlmTaskKind.SUMMARY -> {
                        val template = vocabSnapshot.resolveSummaryTemplate(currentLlm.selectedSummaryTemplateId)
                            .toLlmSummaryTemplate()
                        val summary = tasks.summarize(historyId, detail.segments, template, observer)
                        if (summary.templateId.isBlank() || summary.content.isBlank() || summary.generatedAt.isBlank() || summary.sourceFingerprint.isBlank()) {
                            throw LlmTaskException(LlmFailureCategory.INVALID_RESPONSE)
                        }
                        historyPort.saveSummary(historyId, summary)
                        if (isStillViewingTarget()) {
                            mutableState.update { it.copy(llm = it.llm.copy(summary = summary, task = LlmTaskState.Succeeded(kind, summary.content))) }
                        }
                    }
                    LlmTaskKind.TRANSLATE -> {
                        val projectId = initialProjectId
                            ?: runCatching { library.loadItem(historyId)?.projectId }.getOrNull()
                        val projectName = projectId?.let { pid ->
                            mutableState.value.projects.firstOrNull { it.id == pid }?.name
                        }
                        val resolvedTerms = runCatching {
                            vocabularyConfig?.resolveTermsForProject(projectId, projectName)
                        }.getOrNull()
                        val cleanKeywords = resolvedTerms?.hotwords
                            ?.let(YamlDictionaryCodec::stripHotwordWeights)
                            ?.joinToString("\n")
                            ?.takeIf(String::isNotBlank)
                        val resolvedTarget = normalizedTargetLanguage
                            ?: currentLlm.targetLanguage
                            ?: DEFAULT_TRANSLATION_LANGUAGE
                        val resolvedTargetName = targetLanguageName
                            ?: findTranslationLanguage(resolvedTarget)?.englishName
                        val result = tasks.translate(
                            historyId = historyId,
                            segments = detail.segments,
                            targetLanguage = resolvedTarget,
                            targetLanguageName = resolvedTargetName,
                            observer = observer,
                            sourceLanguage = currentLlm.sourceLanguage,
                            context = null,
                            keywords = cleanKeywords,
                            replacementSets = resolvedTerms?.replacementRuleSets.orEmpty(),
                        )
                        validateLlmSegments(detail.segments, result, requireText = false, requireTranslation = true)
                        commitAiChange(TranscriptSnapshotReason.TRANSLATE, result)
                        val refreshedSnapshots = runCatching { library.listSnapshots(historyId) }.getOrNull()
                        if (isStillViewingTarget()) {
                            mutableState.update {
                                val existingProjectId = (it.detail as? LibraryDetailUiState.Ready)?.projectId ?: projectId
                                it.copy(
                                    detail = LibraryDetailUiState.Ready(historyId, result, projectId = existingProjectId),
                                    llm = it.llm.copy(task = LlmTaskState.Succeeded(kind)),
                                    snapshots = refreshedSnapshots ?: it.snapshots,
                                )
                            }
                        }
                    }
                    LlmTaskKind.POLISH -> {
                        val resolvedPreset = vocabSnapshot.resolvePolishPreset(currentLlm.selectedPolishPresetId)
                        val result = tasks.polish(
                            historyId = historyId,
                            segments = detail.segments,
                            observer = observer,
                            context = resolvedPreset.context.takeIf { it.isNotBlank() },
                            keywords = currentLlm.activePolishKeywords.takeIf { it.isNotBlank() },
                            mode = resolvedPreset.mode,
                        )
                        validateLlmSegments(detail.segments, result, requireText = true, requireTranslation = false)
                        commitAiChange(TranscriptSnapshotReason.POLISH, result)
                        val refreshedSnapshots = runCatching { library.listSnapshots(historyId) }.getOrNull()
                        if (isStillViewingTarget()) {
                            mutableState.update {
                                val existingProjectId = (it.detail as? LibraryDetailUiState.Ready)?.projectId ?: initialProjectId
                                it.copy(
                                    detail = LibraryDetailUiState.Ready(historyId, result, projectId = existingProjectId),
                                    llm = it.llm.copy(task = LlmTaskState.Succeeded(kind)),
                                    snapshots = refreshedSnapshots ?: it.snapshots,
                                )
                            }
                        }
                    }
                }
                refresh()
            } catch (error: CancellationException) { throw error
            } catch (error: LlmTaskException) {
                if (isStillViewingTarget()) {
                    mutableState.update { it.copy(llm = it.llm.copy(task = LlmTaskState.Failed(kind, error.category))) }
                }
            } catch (_: Exception) {
                if (isStillViewingTarget()) {
                    mutableState.update { it.copy(llm = it.llm.copy(task = LlmTaskState.Failed(kind, LlmFailureCategory.UNKNOWN))) }
                }
            }
        }
    }

    private fun validateLlmSegments(original: List<TranscriptSegment>, result: List<TranscriptSegment>, requireText: Boolean, requireTranslation: Boolean) {
        val expected = original.map { it.id }.toSet()
        val actual = result.map { it.id }
        if (result.isEmpty() || actual.size != expected.size || actual.toSet() != expected || result.any {
                it.id.isBlank() ||
                    (requireText && it.text.isBlank()) ||
                    (requireTranslation && it.translation.isNullOrBlank())
            }) {
            throw LlmTaskException(LlmFailureCategory.INVALID_RESPONSE)
        }
    }

    fun cancelLlm() {
        llmJob?.cancel()
        llmJob = null
        mutableState.update { it.copy(llm = it.llm.copy(task = LlmTaskState.Idle)) }
    }

    fun setSearchQuery(value: String) {
        searchDebounceJob?.cancel()
        mutableState.update { it.copy(query = it.query.copy(query = value, offset = 0), selectedIds = emptySet()) }
        if (value.isEmpty()) {
            refresh(showIndicator = false, reloadProjects = false)
        } else {
            searchDebounceJob = viewModelScope.launch {
                delay(SEARCH_DEBOUNCE_MS)
                refresh(showIndicator = false, reloadProjects = false)
            }
        }
    }
    fun setScope(value: HistoryScope) = updateQuery { copy(scope = value) }
    fun setFilter(value: HistoryFilterType) = updateQuery { copy(filterType = value) }
    fun setDateFilter(value: HistoryDateFilter) = updateQuery { copy(dateFilter = value) }
    fun setSortOrder(value: HistorySortOrder) = updateQuery { copy(sortOrder = value) }

    fun toggleSelection(historyId: String) = mutableState.update { state ->
        state.copy(selectedIds = state.selectedIds.toMutableSet().apply {
            if (!add(historyId)) remove(historyId)
        })
    }

    fun clearSelection() = mutableState.update { it.copy(selectedIds = emptySet()) }

    fun resetAfterRestore() {
        closeDetail(forceDiscard = true)
        detailGeneration += 1
        detailJob?.cancel()
        llmJob?.cancel()
        llmJob = null
        mutableState.update {
            it.copy(
                items = emptyList(),
                hasMore = false,
                detail = LibraryDetailUiState.None,
                cloudTranscription = CloudTranscriptionUiState.Idle,
                snapshots = emptyList(),
                snapshotPreview = null,
                selectedIds = emptySet(),
            )
        }
        refresh()
    }

    fun preparePlayback(historyId: String) {
        val sourcePort = mediaSources ?: return
        if (historyId.isBlank()) return
        playbackPrepareJob?.cancel()
        playbackTargetHistoryId = historyId
        playback.release()
        val generation = ++playbackGeneration
        playbackPrepareJob = viewModelScope.launch {
            val source = runCatching { sourcePort.resolve(historyId) }.getOrNull()
            val activeHistoryId = when (val detail = mutableState.value.detail) {
                is LibraryDetailUiState.Loading -> detail.historyId
                is LibraryDetailUiState.Ready -> detail.historyId
                else -> null
            }
            if (generation != playbackGeneration || activeHistoryId != historyId) return@launch
            if (source != null) playback.prepare(historyId, source.nativePath) else playback.release()
        }
    }

    fun togglePlayback() = when (mutableState.value.playback.status) {
        AudioPlaybackStatus.Playing -> playback.pause()
        else -> playback.play()
    }

    fun seekPlayback(positionMillis: Long) = playback.seekTo(positionMillis)

    fun playFrom(positionMillis: Long) {
        playback.seekTo(positionMillis)
        if (mutableState.value.playback.status != AudioPlaybackStatus.Playing) {
            playback.play()
        }
    }

    fun skipPlayback(deltaMillis: Long) = playback.seekBy(deltaMillis)
    fun setPlaybackSpeed(speed: Float) = playback.setSpeed(speed)
    fun pausePlayback() = playback.pause()
    fun releasePlayback(expectedHistoryId: String? = null) {
        if (expectedHistoryId != null) {
            val currentTarget = playbackTargetHistoryId
            val activePlaybackId = playback.state.value.historyId
            if (currentTarget != expectedHistoryId && activePlaybackId != expectedHistoryId) {
                return
            }
        }
        playbackPrepareJob?.cancel()
        playbackPrepareJob = null
        playbackTargetHistoryId = null
        playbackGeneration += 1
        playback.release()
    }

    override fun onCleared() {
        searchDebounceJob?.cancel()
        llmJob?.cancel()
        llmJob = null
        releasePlayback()
    }

    fun startEditing(historyId: String, segmentId: String? = null) {
        val segments = (mutableState.value.detail as? LibraryDetailUiState.Ready)
            ?.takeIf { it.historyId == historyId }?.segments ?: return
        if (editor == null || mutableState.value.operationInProgress) return
        undoStack.clear()
        redoStack.clear()
        lastCoalescedEditKey = null
        mutableState.update { state ->
            state.copy(editor = TranscriptEditorUiState(
                historyId = historyId,
                editSessionId = UUID.randomUUID().toString(),
                baseSegments = segments,
                draftSegments = segments,
                editingSegmentId = segmentId,
            ))
        }
    }

    fun editSegment(segmentId: String?) = mutableState.update {
        it.copy(editor = it.editor.copy(editingSegmentId = segmentId, error = null))
    }

    fun updateSegmentText(segmentId: String, value: String) {
        val normalized = value.trim()
        if (normalized.isEmpty()) return
        applyInlineTextEdit(segmentId = segmentId, isTranslation = false) { segment ->
            if (segment.text == normalized &&
                segment.timing == null &&
                segment.tokens == null &&
                segment.timestamps == null &&
                segment.durations == null &&
                segment.draftTranslation == null
            ) {
                segment
            } else {
                segment.copy(
                    text = normalized,
                    timing = null,
                    tokens = null,
                    timestamps = null,
                    durations = null,
                    draftTranslation = null,
                )
            }
        }
    }

    fun updateSegmentTranslation(segmentId: String, value: String) {
        val normalized = value.trim().takeIf(String::isNotEmpty)
        applyInlineTextEdit(segmentId = segmentId, isTranslation = true) { segment ->
            if (segment.translation == normalized && segment.draftTranslation == null) {
                segment
            } else {
                segment.copy(
                    translation = normalized,
                    draftTranslation = null,
                )
            }
        }
    }

    fun deleteSegment(segmentId: String) = applyEdit(TranscriptEditOperation.Delete(segmentId))
    fun mergeNextSegment(segmentId: String) = applyEdit(TranscriptEditOperation.MergeNext(segmentId))

    fun splitSegment(
        segmentId: String,
        leftText: String,
        rightText: String,
        leftTranslation: String?,
        rightTranslation: String?,
    ) = applyEdit(TranscriptEditOperation.Split(
        segmentId = segmentId,
        newSegmentId = UUID.randomUUID().toString(),
        leftText = leftText,
        rightText = rightText,
        leftTranslation = leftTranslation,
        rightTranslation = rightTranslation,
    ))

    fun undoEdit() {
        val session = mutableState.value.editor
        val previous = undoStack.removeLastOrNull() ?: return
        lastCoalescedEditKey = null
        redoStack.addLast(session.draftSegments)
        publishDraft(previous, immediate = true)
    }

    fun redoEdit() {
        val session = mutableState.value.editor
        val next = redoStack.removeLastOrNull() ?: return
        lastCoalescedEditKey = null
        undoStack.addLast(session.draftSegments)
        publishDraft(next, immediate = true)
    }

    fun saveEdit() {
        commitEdit(closeAfterSave = true)
    }

    private fun commitEdit(closeAfterSave: Boolean) {
        val session = mutableState.value.editor
        val port = editor ?: return
        val historyId = session.historyId ?: return
        if (closeAfterSave) closeAfterSaveSessionId = session.editSessionId
        if (!session.dirty) {
            if (closeAfterSave) {
                closeAfterSaveSessionId = null
                mutableState.update { it.copy(editor = TranscriptEditorUiState()) }
            }
            return
        }
        if (session.saving || session.error == TranscriptEditorError.STALE_TRANSCRIPT) return
        draftSaveJob?.cancel()
        editAutoSaveJob?.cancel()
        mutableState.update { it.copy(editor = it.editor.copy(saving = true, error = null)) }
        editCommitJob = viewModelScope.launch {
            try {
                when (port.commit(CommitTranscriptEditRequest(
                    historyId = historyId,
                    editSessionId = session.editSessionId,
                    baseSegments = session.baseSegments,
                    editedSegments = session.draftSegments,
                ))) {
                    is CommitTranscriptEditResult.Conflict -> {
                        closeAfterSaveSessionId = null
                        mutableState.update {
                            it.copy(editor = it.editor.copy(
                                saving = false,
                                error = TranscriptEditorError.STALE_TRANSCRIPT,
                            ))
                        }
                    }
                    is CommitTranscriptEditResult.Committed,
                    CommitTranscriptEditResult.Unchanged,
                    -> {
                        var remainingSession: TranscriptEditorUiState? = null
                        var closed = false
                        mutableState.update { state ->
                            val current = state.editor
                            if (current.editSessionId != session.editSessionId) return@update state
                            val stillDirty = current.draftSegments != session.draftSegments
                            val shouldClose = closeAfterSaveSessionId == session.editSessionId && !stillDirty
                            closed = shouldClose
                            val nextEditor = if (shouldClose) {
                                TranscriptEditorUiState()
                            } else {
                                current.copy(
                                    baseSegments = session.draftSegments,
                                    dirty = stillDirty,
                                    saving = false,
                                    error = null,
                                ).also { updated -> remainingSession = updated.takeIf { it.dirty } }
                            }
                            val existingProjectId = (state.detail as? LibraryDetailUiState.Ready)
                                ?.takeIf { it.historyId == historyId }?.projectId
                            state.copy(
                                detail = LibraryDetailUiState.Ready(historyId, session.draftSegments, projectId = existingProjectId),
                                editor = nextEditor,
                            )
                        }
                        if (closed || remainingSession == null) {
                            closeAfterSaveSessionId = null
                            editRecovery?.discard(historyId)
                            if (pendingDetailReloadHistoryId == historyId) {
                                pendingDetailReloadHistoryId = null
                                loadTranscript(historyId)
                            }
                        } else {
                            persistDraft(remainingSession!!)
                            if (closeAfterSaveSessionId == session.editSessionId) {
                                viewModelScope.launch { commitEdit(closeAfterSave = true) }
                            } else {
                                scheduleEditAutoSave()
                            }
                        }
                        refresh()
                        mutableState.update { it.copy(
                            snapshots = runCatching {
                                library.listSnapshots(historyId)
                            }.getOrDefault(emptyList()),
                        ) }
                    }
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                closeAfterSaveSessionId = null
                mutableState.update { it.copy(editor = it.editor.copy(
                    saving = false,
                    error = TranscriptEditorError.SAVE_FAILED,
                )) }
            }
        }
    }

    fun discardEdit() {
        val historyId = mutableState.value.editor.historyId ?: return
        draftSaveJob?.cancel()
        editAutoSaveJob?.cancel()
        editCommitJob?.cancel()
        closeAfterSaveSessionId = null
        viewModelScope.launch { editRecovery?.discard(historyId) }
        undoStack.clear()
        redoStack.clear()
        lastCoalescedEditKey = null
        mutableState.update { it.copy(editor = TranscriptEditorUiState()) }
        if (pendingDetailReloadHistoryId == historyId) {
            pendingDetailReloadHistoryId = null
            loadTranscript(historyId)
        }
    }

    fun closeDetail(forceDiscard: Boolean = false): Boolean {
        if (mutableState.value.editor.dirty && !forceDiscard) return false
        if (forceDiscard && mutableState.value.editor.active) discardEdit()
        closeSnapshot()
        draftSaveJob?.cancel()
        editAutoSaveJob?.cancel()
        llmJob?.cancel()
        llmJob = null
        lastCoalescedEditKey = null
        releasePlayback()
        mutableState.update {
            it.copy(
                editor = TranscriptEditorUiState(),
                llm = if (it.llm.task is LlmTaskState.Running) it.llm.copy(task = LlmTaskState.Idle) else it.llm,
            )
        }
        return true
    }

    fun flushEditDraft() {
        val session = mutableStateOfOrCurrentDirtySession() ?: return
        draftSaveJob?.cancel()
        viewModelScope.launch { persistDraft(session) }
        commitEdit(closeAfterSave = false)
    }

    fun persistEditDraft() {
        val session = mutableStateOfOrCurrentDirtySession() ?: return
        draftSaveJob?.cancel()
        viewModelScope.launch { persistDraft(session) }
    }

    private fun mutableStateOfOrCurrentDirtySession(): TranscriptEditorUiState? =
        mutableState.value.editor.takeIf { it.dirty }

    private fun applyInlineTextEdit(
        segmentId: String,
        isTranslation: Boolean,
        transform: (TranscriptSegment) -> TranscriptSegment,
    ) {
        if (editor == null) return
        val session = mutableState.value.editor.takeIf { it.active } ?: return
        var found = false
        val changed = session.draftSegments.map { segment ->
            if (segment.id == segmentId) {
                found = true
                transform(segment)
            } else {
                segment
            }
        }
        if (!found || changed == session.draftSegments) return
        val now = editClockMillis()
        val key = segmentId to isTranslation
        val shouldPushUndo = lastCoalescedEditKey != key ||
            (now - lastCoalescedEditAtMillis) > EDIT_UNDO_COALESCE_WINDOW_MILLIS ||
            undoStack.isEmpty()
        if (shouldPushUndo) {
            undoStack.addLast(session.draftSegments)
            while (undoStack.size > MAX_UNDO) undoStack.removeFirst()
        }
        lastCoalescedEditKey = key
        lastCoalescedEditAtMillis = now
        redoStack.clear()
        publishDraft(changed, immediate = false)
    }

    private fun applyEdit(operation: TranscriptEditOperation, debounce: Boolean = false) {
        val port = editor ?: return
        viewModelScope.launch {
            editMutex.withLock {
              val session = mutableState.value.editor.takeIf { it.active } ?: return@withLock
              try {
                val changed = port.apply(session.draftSegments, operation)
                if (changed == session.draftSegments) return@withLock
                lastCoalescedEditKey = null
                undoStack.addLast(session.draftSegments)
                while (undoStack.size > MAX_UNDO) undoStack.removeFirst()
                redoStack.clear()
                publishDraft(changed, immediate = !debounce)
              } catch (error: CancellationException) {
                throw error
              } catch (_: Exception) {
                mutableState.update {
                    it.copy(editor = it.editor.copy(error = TranscriptEditorError.INVALID_EDIT))
                }
              }
            }
        }
    }

    private fun publishDraft(segments: List<TranscriptSegment>, immediate: Boolean) {
        mutableState.update { state -> state.copy(editor = state.editor.copy(
            draftSegments = segments,
            dirty = segments != state.editor.baseSegments,
            undoAvailable = undoStack.isNotEmpty(),
            redoAvailable = redoStack.isNotEmpty(),
            error = null,
        )) }
        scheduleDraftSave(immediate)
        scheduleEditAutoSave()
    }

    private fun scheduleDraftSave(immediate: Boolean) {
        draftSaveJob?.cancel()
        val session = mutableState.value.editor.takeIf { it.dirty } ?: return
        draftSaveJob = viewModelScope.launch {
            if (!immediate) delay(DRAFT_DEBOUNCE_MILLIS)
            persistDraft(session)
        }
    }

    private fun scheduleEditAutoSave() {
        editAutoSaveJob?.cancel()
        val session = mutableState.value.editor
            .takeIf { it.dirty && it.error != TranscriptEditorError.STALE_TRANSCRIPT } ?: return
        editAutoSaveJob = viewModelScope.launch {
            delay(EDIT_AUTO_SAVE_DEBOUNCE_MILLIS)
            if (mutableState.value.editor.editSessionId == session.editSessionId) {
                commitEdit(closeAfterSave = false)
            }
        }
    }

    private suspend fun persistDraft(session: TranscriptEditorUiState) {
        val historyId = session.historyId ?: return
        val title = (
            mutableState.value.items.firstOrNull { it.historyId == historyId }
                ?: mutableState.value.detailItem?.takeIf { it.historyId == historyId }
            )?.title.orEmpty()
        try {
            editRecovery?.save(TranscriptEditDraft(
                recoveryId = "transcript-edit-$historyId",
                editSessionId = session.editSessionId,
                historyId = historyId,
                historyTitle = title,
                baseSegments = session.baseSegments,
                draftSegments = session.draftSegments,
            ))
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            mutableState.update {
                it.copy(editor = it.editor.copy(error = TranscriptEditorError.SAVE_FAILED))
            }
        }
    }

    private suspend fun restoreDraft(historyId: String, current: List<TranscriptSegment>) {
        val currentEditor = mutableState.value.editor
        if (currentEditor.active && currentEditor.historyId == historyId && currentEditor.baseSegments == current) {
            return
        }
        val recovered = runCatching { editRecovery?.load(historyId) }.getOrNull() ?: return
        if (recovered.baseSegments != current) return
        undoStack.clear()
        redoStack.clear()
        lastCoalescedEditKey = null
        mutableState.update { it.copy(editor = TranscriptEditorUiState(
            historyId = historyId,
            editSessionId = recovered.editSessionId,
            baseSegments = recovered.baseSegments,
            draftSegments = recovered.draftSegments,
            editingSegmentId = null,
            dirty = recovered.draftSegments != recovered.baseSegments,
            recoveredDraft = true,
        )) }
    }

    fun trashSelected() = mutateSelection { library.trash(it, System.currentTimeMillis()) }
    fun restoreSelected() = mutateSelection(library::restore)
    fun purgeSelected() = mutateSelection(library::purge)
    fun setProjectForSelected(projectId: String?) = mutateSelection { library.updateProjectAssignment(it, projectId) }

    fun trashItem(historyId: String) = mutateWorkspace {
        library.trash(listOf(historyId), System.currentTimeMillis())
        mutableState.update { it.copy(selectedIds = it.selectedIds - historyId) }
    }

    fun restoreItem(historyId: String) = mutateWorkspace {
        library.restore(listOf(historyId))
        mutableState.update { it.copy(selectedIds = it.selectedIds - historyId) }
    }

    fun updateTitle(historyId: String, title: String) = mutateWorkspace {
        library.updateTitle(historyId, title)
        mutableState.update { state ->
            val currentDetail = state.detailItem?.takeIf { it.historyId == historyId }
            if (currentDetail != null) {
                state.copy(detailItem = currentDetail.copy(title = title))
            } else {
                state
            }
        }
    }
    fun updateItemProject(historyId: String, projectId: String?) = mutateWorkspace {
        library.updateProjectAssignment(listOf(historyId), projectId)
        mutableState.update { state ->
            val currentDetail = state.detailItem?.takeIf { it.historyId == historyId }
            val nextDetailState = (state.detail as? LibraryDetailUiState.Ready)
                ?.takeIf { it.historyId == historyId }
                ?.copy(projectId = projectId)
            state.copy(
                detail = nextDetailState ?: state.detail,
                detailItem = currentDetail?.copy(projectId = projectId) ?: state.detailItem,
            )
        }
    }

    fun createProject(name: String) = mutateWorkspace {
        projects.createProject(CreateProjectRequest(name))
    }

    fun renameProject(projectId: String, name: String) = mutateWorkspace {
        projects.renameProject(projectId, name)
    }

    fun moveProject(projectId: String, delta: Int) {
        val ids = state.value.projects.map { it.id }.toMutableList()
        val index = ids.indexOf(projectId)
        if (index < 0 || delta !in listOf(-1, 1) || index + delta !in ids.indices) return
        ids.add(index + delta, ids.removeAt(index))
        mutateWorkspace {
            val ordered = projects.reorderProjects(ids)
            mutableState.update { it.copy(projects = ordered) }
        }
    }

    fun deleteProject(projectId: String) = mutateWorkspace {
        projects.deleteProject(projectId)
    }

    fun loadSnapshot(historyId: String, snapshotId: String) {
        val detail = mutableState.value.detail as? LibraryDetailUiState.Ready ?: return
        if (detail.historyId != historyId || mutableState.value.operationInProgress) return
        closeSnapshot()
        mutableState.update { it.copy(operationError = false, snapshotConflict = false) }
        snapshotJob = viewModelScope.launch {
            try {
                val snapshot = checkNotNull(library.loadSnapshot(historyId, snapshotId))
                check(snapshot.metadata.historyId == historyId && snapshot.metadata.id == snapshotId)
                val changes = checkNotNull(editor).compare(snapshot.segments, detail.segments)
                    .filter { it.status != TranscriptDiffStatus.UNCHANGED }
                if (isActive && mutableState.value.detail === detail) {
                    mutableState.update { it.copy(snapshotPreview = SnapshotPreview(snapshot, detail.segments, changes)) }
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                if (isActive) mutableState.update { it.copy(operationError = true) }
            }
        }
    }

    fun closeSnapshot() {
        snapshotJob?.cancel()
        snapshotJob = null
        mutableState.update { it.copy(snapshotPreview = null) }
    }

    /** Null selects the complete snapshot, including its original order. Empty selection is never a restore. */
    fun restoreSnapshot(selectedRowIds: Set<String>?) {
        val state = mutableState.value
        val preview = state.snapshotPreview ?: return
        val detail = state.detail as? LibraryDetailUiState.Ready ?: return
        if (!state.canRestoreSnapshot || preview.snapshot.metadata.historyId != detail.historyId ||
            preview.baseline != detail.segments || (selectedRowIds != null && (selectedRowIds.isEmpty() ||
                !preview.changes.mapTo(mutableSetOf()) { it.id }.containsAll(selectedRowIds)))
        ) return
        val generation = detailGeneration
        mutateWorkspace {
            val restored = if (selectedRowIds == null) preview.snapshot.segments else {
                checkNotNull(editor).restoreRows(preview.snapshot.segments, preview.baseline, selectedRowIds)
            }
            val result = library.commitTranscriptChange(
                detail.historyId, TranscriptSnapshotReason.RESTORE, preview.baseline, restored,
            )
            if (generation == detailGeneration) {
                loadTranscript(detail.historyId)
                if (result is CommitTranscriptEditResult.Conflict) {
                    mutableState.update { it.copy(snapshotConflict = true) }
                }
            }
        }
    }

    fun exportTranscript(
        destinationUri: String,
        format: TranscriptExportFormat,
        mode: TranscriptExportMode,
    ) {
        val detail = mutableState.value.detail as? LibraryDetailUiState.Ready ?: return
        mutateWorkspace {
            val extension = when (format) {
                TranscriptExportFormat.JSON -> "json"
                TranscriptExportFormat.TXT -> "txt"
                TranscriptExportFormat.SRT -> "srt"
                TranscriptExportFormat.VTT -> "vtt"
                TranscriptExportFormat.MARKDOWN -> "md"
            }
            val path = files.createExportStagingPath("sona-transcript.$extension")
            try {
                exporter.export(TranscriptExportRequest(detail.segments, format, mode, path))
                files.publishExport(path, destinationUri)
            } finally {
                files.cleanup(path)
            }
        }
    }

    private fun updateQuery(transform: HistoryWorkspaceQuery.() -> HistoryWorkspaceQuery) {
        searchDebounceJob?.cancel()
        mutableState.update { it.copy(query = it.query.transform().copy(offset = 0), selectedIds = emptySet()) }
        refresh()
    }

    private fun mutateSelection(operation: suspend (List<String>) -> Unit) {
        val ids = mutableState.value.selectedIds.toList()
        if (ids.isEmpty()) return
        mutateWorkspace {
            operation(ids)
            mutableState.update { it.copy(selectedIds = emptySet()) }
        }
    }

    private fun mutateWorkspace(operation: suspend () -> Unit) {
        if (mutableState.value.operationInProgress) return
        mutableState.update { it.copy(operationInProgress = true, operationError = false) }
        viewModelScope.launch {
            try {
                operation()
                refresh()
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableState.update { it.copy(operationError = true) }
            } finally {
                mutableState.update { it.copy(operationInProgress = false) }
            }
        }
    }

    /**
     * Re-transcribes an existing recording through the configured cloud batch
     * provider and republishes the persisted transcript.
     */
    fun transcribeWithCloud(item: HistoryItem) {
        if (mutableState.value.editor.dirty || mutableState.value.operationInProgress) return
        if (mutableState.value.cloudTranscription is CloudTranscriptionUiState.Running) {
            return
        }
        if (item.historyId.isBlank()) return
        val generation = detailGeneration
        mutableState.update {
            it.copy(cloudTranscription = CloudTranscriptionUiState.Running(item.historyId))
        }
        val projectName = item.projectId?.let { id ->
            mutableState.value.projects.firstOrNull { it.id == id }?.name
        }
        viewModelScope.launch {
            val outcome = try {
                transcribeRecordingWithCloud(
                    CloudTranscriptionRequest(
                        historyId = item.historyId,
                        audioPath = item.audioPath,
                        audioAvailable = item.audioAvailable,
                        isDraft = item.status == HistoryItemStatus.DRAFT,
                        projectId = item.projectId,
                        projectName = projectName,
                    ),
                )
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                CloudTranscriptionOutcome.Failed(
                    historyId = item.historyId,
                    reason = CloudTranscriptionFailure.TRANSCRIPTION_FAILED,
                )
            }
            when (outcome) {
                is CloudTranscriptionOutcome.Completed -> {
                    val snapshots = runCatching { library.listSnapshots(outcome.historyId) }.getOrDefault(emptyList())
                    if (generation != detailGeneration) {
                        mutableState.update { it.copy(cloudTranscription = CloudTranscriptionUiState.Idle) }
                        refresh()
                        return@launch
                    }
                    closeSnapshot()
                    detailGeneration += 1
                    detailJob?.cancel()
                    mutableState.update {
                        it.copy(
                            detail = LibraryDetailUiState.Ready(
                                historyId = outcome.historyId,
                                segments = outcome.segments,
                                projectId = item.projectId,
                            ),
                            snapshots = snapshots,
                            detailItem = (it.detailItem?.takeIf { d -> d.historyId == outcome.historyId } ?: item)
                                .copy(status = HistoryItemStatus.COMPLETE),
                            cloudTranscription = CloudTranscriptionUiState.Completed(
                                outcome.historyId,
                            ),
                        )
                    }
                    refresh()
                }

                is CloudTranscriptionOutcome.Failed -> mutableState.update {
                    it.copy(
                        cloudTranscription = CloudTranscriptionUiState.Failed(
                            historyId = outcome.historyId,
                            reason = outcome.reason,
                        ),
                    )
                }
            }
        }
    }

    companion object {
        internal const val PAGE_SIZE = 30
        private const val MAX_UNDO = 100
        private const val DRAFT_DEBOUNCE_MILLIS = 500L
        internal const val EDIT_UNDO_COALESCE_WINDOW_MILLIS = 800L
        internal const val EDIT_AUTO_SAVE_DEBOUNCE_MILLIS = 2_000L

        fun factory(
            library: HistoryWorkspacePort,
            transcribeRecordingWithCloud: TranscribeRecordingWithCloud,
            scheduleAudioImport: ScheduleAudioImport? = null,
            scheduleAudioRetranscription: ScheduleAudioRetranscription? = null,
            audioImportJobs: AudioImportJobPort = IdleAudioImportJobPort,
            projects: ProjectWorkspacePort,
            exporter: TranscriptExportPort,
            files: FileTransferPort,
            editor: TranscriptEditorPort? = null,
            mediaSources: HistoryMediaSourcePort? = null,
            playback: AudioPlaybackPort = IdleAudioPlaybackPort,
            editRecovery: TranscriptEditRecoveryPort? = null,
            llmTasks: LlmTaskPort? = null,
            llmHistory: LlmHistorySummaryPort? = null,
            llmConfiguration: LlmConfigurationPort? = null,
            vocabularyConfig: VocabularyConfigPort? = null,
        ): ViewModelProvider.Factory =
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T {
                    require(modelClass.isAssignableFrom(LibraryViewModel::class.java))
                    return LibraryViewModel(
                        library,
                        transcribeRecordingWithCloud,
                        scheduleAudioImport,
                        scheduleAudioRetranscription,
                        audioImportJobs,
                        projects,
                        exporter,
                        files,
                        editor,
                        mediaSources,
                        playback,
                        editRecovery,
                        llmTasks,
                        llmHistory,
                        llmConfiguration,
                        vocabularyConfig,
                    ) as T
                }
            }
    }

    private enum class FailedListOperation {
        REFRESH,
        LOAD_MORE,
    }
}

enum class TranscriptEditorError { INVALID_EDIT, SAVE_FAILED, STALE_TRANSCRIPT }

data class TranscriptEditorUiState(
    val historyId: String? = null,
    val editSessionId: String = "",
    val baseSegments: List<TranscriptSegment> = emptyList(),
    val draftSegments: List<TranscriptSegment> = emptyList(),
    val editingSegmentId: String? = null,
    val undoAvailable: Boolean = false,
    val redoAvailable: Boolean = false,
    val dirty: Boolean = false,
    val saving: Boolean = false,
    val recoveredDraft: Boolean = false,
    val error: TranscriptEditorError? = null,
) {
    val active: Boolean get() = historyId != null
}

private object IdleAudioImportJobPort : AudioImportJobPort {
    override val state = flowOf<AudioImportJobState>(AudioImportJobState.Idle)

    override suspend fun enqueue(job: com.sona.android.application.recording.AudioImportJob) = Unit

    override suspend fun cancel(jobId: String) = Unit
}

private object IdleAudioPlaybackPort : AudioPlaybackPort {
    override val state = MutableStateFlow(AudioPlaybackState())
    override suspend fun prepare(historyId: String, nativePath: String) = Unit
    override fun play() = Unit
    override fun pause() = Unit
    override fun seekTo(positionMillis: Long) = Unit
    override fun seekBy(deltaMillis: Long) = Unit
    override fun setSpeed(speed: Float) = Unit
    override fun release() = Unit
}

/**
 * A cloud transcription result belongs to the load that produced it; opening a
 * recording detail again must not inherit an earlier banner. A run in flight
 * keeps reporting itself.
 */
private fun CloudTranscriptionUiState.clearedOnReload(): CloudTranscriptionUiState =
    if (this is CloudTranscriptionUiState.Running) this else CloudTranscriptionUiState.Idle
