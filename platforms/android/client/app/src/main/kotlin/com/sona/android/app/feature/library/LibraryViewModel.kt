package com.sona.android.app.feature.library

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.application.data.BatchExportResult
import com.sona.android.application.data.LibraryExport
import com.sona.android.application.data.LibraryFileTransferPort
import com.sona.android.application.data.TranscriptExportFormat
import com.sona.android.application.data.TranscriptExportMode
import com.sona.android.application.data.TranscriptExportPort
import com.sona.android.application.library.BatchSummary
import com.sona.android.application.library.BatchSummaryProgress
import com.sona.android.application.library.CommitTranscriptEditRequest
import com.sona.android.application.library.CommitTranscriptEditResult
import com.sona.android.application.library.HistoryDateFilter
import com.sona.android.application.library.HistoryFilterType
import com.sona.android.application.library.HistoryItem
import com.sona.android.application.library.HistoryItemStatus
import com.sona.android.application.library.HistoryMediaSourcePort
import com.sona.android.application.library.HistoryScope
import com.sona.android.application.library.HistorySortOrder
import com.sona.android.application.library.HistoryWorkspacePort
import com.sona.android.application.library.HistoryWorkspaceQuery
import com.sona.android.application.library.ProjectFields
import com.sona.android.application.library.ProjectRecord
import com.sona.android.application.library.ProjectWorkspacePort
import com.sona.android.application.library.SnapshotLabelPatch
import com.sona.android.application.library.SpeakerChange
import com.sona.android.application.library.SpeakerFilter
import com.sona.android.application.library.SpeakerReviewPort
import com.sona.android.application.library.TranscriptDiffRow
import com.sona.android.application.library.TranscriptDiffStatus
import com.sona.android.application.library.TranscriptEditOperation
import com.sona.android.application.library.TranscriptEditorPort
import com.sona.android.application.library.TranscriptSnapshot
import com.sona.android.application.library.TranscriptSnapshotReason
import com.sona.android.application.library.selectMatchingIds
import com.sona.android.application.library.validated
import com.sona.android.application.llm.LlmConfigurationPort
import com.sona.android.application.llm.LlmFailureCategory
import com.sona.android.application.llm.LlmFeatureSlot
import com.sona.android.application.llm.LlmHistorySummaryPort
import com.sona.android.application.llm.LlmPolishMode
import com.sona.android.application.llm.LlmSummary
import com.sona.android.application.llm.LlmSummaryTemplate
import com.sona.android.application.llm.LlmTaskException
import com.sona.android.application.llm.LlmTaskKind
import com.sona.android.application.llm.LlmTaskObserver
import com.sona.android.application.llm.LlmTaskPort
import com.sona.android.application.llm.LlmTaskState
import com.sona.android.application.llm.currentUtcIsoTimestamp
import com.sona.android.application.media.AudioPlaybackPort
import com.sona.android.application.media.AudioPlaybackState
import com.sona.android.application.media.AudioPlaybackStatus
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.AudioImportEngine
import com.sona.android.application.recording.AudioImportFailure
import com.sona.android.application.recording.AudioImportJobPort
import com.sona.android.application.recording.AudioImportJobState
import com.sona.android.application.recording.AudioImportQueueState
import com.sona.android.application.recording.AudioImportSource
import com.sona.android.application.recording.AudioImportTask
import com.sona.android.application.recording.AudioImportTaskStatus
import com.sona.android.application.recording.AudioTranscriptionOptions
import com.sona.android.application.recording.BatchCredentialSettingsPort
import com.sona.android.application.recording.LanguageMode
import com.sona.android.application.recording.LocalAsrModelCatalogPort
import com.sona.android.application.recording.OnlineAsrCatalogPort
import com.sona.android.application.recording.OnlineAsrConfigPort
import com.sona.android.application.recording.RecognitionSettingsPort
import com.sona.android.application.recording.RecordingProject
import com.sona.android.application.recording.RetranscriptionModelOption
import com.sona.android.application.recording.buildRetranscriptionModelOptions
import com.sona.android.application.speaker.SpeakerModelStoragePort
import com.sona.android.application.speaker.SpeakerProfilePort
import com.sona.android.application.speaker.SpeakerProfileRecord
import com.sona.android.application.speaker.SpeakerSettingsPort
import com.sona.android.application.speaker.isLocalBatchSpeakerReady
import com.sona.android.application.recording.RetranscriptionPlan
import com.sona.android.application.recording.RetranscriptionResult
import com.sona.android.application.recording.ScheduleAudioImport
import com.sona.android.application.recording.ScheduleAudioImportOutcome
import com.sona.android.application.recording.ScheduleAudioRetranscription
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.recovery.TranscriptEditDraft
import com.sona.android.application.recovery.TranscriptEditRecoveryPort
import com.sona.android.application.vocabulary.DEFAULT_POLISH_PRESET_ID
import com.sona.android.application.vocabulary.DEFAULT_SUMMARY_TEMPLATE_ID
import com.sona.android.application.vocabulary.DEFAULT_TRANSLATION_LANGUAGE
import com.sona.android.application.vocabulary.PolishCustomPreset
import com.sona.android.application.vocabulary.SummaryCustomTemplate
import com.sona.android.application.vocabulary.VocabularyConfigPort
import com.sona.android.application.vocabulary.VocabularySettingsSnapshot
import com.sona.android.application.vocabulary.YamlDictionaryCodec
import com.sona.android.application.vocabulary.findTranslationLanguage
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.job
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

private const val SEARCH_DEBOUNCE_MS = 220L
private const val MAX_SNAPSHOT_LABEL_UTF16_UNITS = 120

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

data class TranscriptChangePreview(
    val historyId: String,
    val proposed: List<TranscriptSegment>,
    val sourceSnapshot: TranscriptSnapshot?,
    val baseline: List<TranscriptSegment>,
    val changes: List<TranscriptDiffRow>,
)

data class RetranscriptionRequest(
    val plan: RetranscriptionPlan,
    val detailId: String?,
    val availableModels: List<RetranscriptionModelOption> = emptyList(),
    val defaultModelKey: String? = null,
    val defaultLanguage: String = "auto",
    val defaultEnableItn: Boolean = true,
)

data class LibraryUiState(
    val items: List<HistoryItem> = emptyList(),
    val hasMore: Boolean = false,
    val isInitialLoading: Boolean = false,
    val isRefreshing: Boolean = false,
    val isLoadingMore: Boolean = false,
    val listError: LibraryListError? = null,
    val detail: LibraryDetailUiState = LibraryDetailUiState.None,
    val audioImport: AudioImportJobState = AudioImportJobState.Idle,
    val audioImportQueue: AudioImportQueueState = AudioImportQueueState(),
    val notQueuedCount: Int = 0,
    val enqueueFailure: AudioImportFailure? = null,
    val query: HistoryWorkspaceQuery = HistoryWorkspaceQuery(),
    val projects: List<ProjectRecord> = emptyList(),
    val selectedIds: Set<String> = emptySet(),
    val snapshots: List<TranscriptSnapshot> = emptyList(),
    val speakerReview: SpeakerReviewUiState? = null,
    val snapshotPreview: TranscriptChangePreview? = null,
    val transcriptConflict: Boolean = false,
    val workspaceCount: Long = 0,
    val allCount: Long = 0,
    val inboxCount: Long = 0,
    val trashCount: Long = 0,
    val projectCounts: Map<String, Long> = emptyMap(),
    val retranscriptionRequest: RetranscriptionRequest? = null,
    val retranscriptionResult: RetranscriptionResult? = null,
    val batchExportProgress: Pair<Int, Int>? = null,
    val batchSummary: BatchSummaryProgress? = null,
    val batchSummaryRunning: Boolean = false,
    val batchExportResult: BatchExportResult? = null,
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

    fun activeTranscription(historyId: String): AudioImportTask? = audioImportQueue.tasks.firstOrNull { task ->
        task.historyId == historyId && (task.status == AudioImportTaskStatus.QUEUED || task.status == AudioImportTaskStatus.RUNNING)
    }

    val canManageSnapshots: Boolean get() {
        val ready = detail as? LibraryDetailUiState.Ready ?: return false
        val item = items.firstOrNull { it.historyId == ready.historyId } ?: detailItem ?: return false
        return item.historyId == ready.historyId && item.status == HistoryItemStatus.COMPLETE &&
            item.deletedAtEpochMillis == null && !operationInProgress
    }

    val canApplyTranscriptChange: Boolean get() {
        val ready = detail as? LibraryDetailUiState.Ready ?: return false
        val item = items.firstOrNull { it.historyId == ready.historyId } ?: detailItem ?: return false
        return item.historyId == ready.historyId && item.status == HistoryItemStatus.COMPLETE &&
            item.deletedAtEpochMillis == null && !operationInProgress && !editor.active && !llm.summarySaving &&
            llm.task !is LlmTaskState.Running &&
            activeTranscription(ready.historyId) == null
    }
}

data class LibraryLlmUiState(
    val summary: LlmSummary? = null,
    val summarySaving: Boolean = false,
    val summaryConflict: Boolean = false,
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

internal fun LibraryLlmUiState.vocabularySnapshot(language: String? = null) = VocabularySettingsSnapshot(
    polishPresetId = selectedPolishPresetId,
    polishCustomPresets = polishCustomPresets,
    polishKeywords = activePolishKeywords,
    translationLanguage = language ?: targetLanguage ?: DEFAULT_TRANSLATION_LANGUAGE,
    summaryEnabled = summaryEnabled,
    summaryTemplateId = selectedSummaryTemplateId,
    summaryCustomTemplates = summaryCustomTemplates,
)

data class AiWorkspaceOptionsActions(
    val onSelectSummaryTemplate: (String) -> Unit = {},
    val onDeleteSummary: () -> Unit = {},
    val onEditSummaryContent: (String) -> Unit = {},
    val onSelectPolishPreset: (String) -> Unit = {},
    val onSelectSourceLanguage: (String?) -> Unit = {},
)

class LibraryViewModel(
    private val library: HistoryWorkspacePort,
    private val scheduleAudioImport: ScheduleAudioImport? = null,
    private val scheduleAudioRetranscription: ScheduleAudioRetranscription? = null,
    private val audioImportJobs: AudioImportJobPort = IdleAudioImportJobPort,
    private val projects: ProjectWorkspacePort,
    private val exporter: TranscriptExportPort,
    private val files: LibraryFileTransferPort,
    private val editor: TranscriptEditorPort? = null,
    private val mediaSources: HistoryMediaSourcePort? = null,
    private val playback: AudioPlaybackPort = IdleAudioPlaybackPort,
    private val editRecovery: TranscriptEditRecoveryPort? = null,
    private val llmTasks: LlmTaskPort? = null,
    private val llmHistory: LlmHistorySummaryPort? = null,
    private val llmConfiguration: LlmConfigurationPort? = null,
    private val vocabularyConfig: VocabularyConfigPort? = null,
    private val speakerPort: SpeakerReviewPort? = null,
    private val recognitionSettings: RecognitionSettingsPort? = null,
    private val batchCredentials: BatchCredentialSettingsPort? = null,
    private val onlineAsrCatalog: OnlineAsrCatalogPort? = null,
    private val onlineAsrConfig: OnlineAsrConfigPort? = null,
    private val localModelCatalog: LocalAsrModelCatalogPort? = null,
    private val speakerSettings: SpeakerSettingsPort? = null,
    private val speakerModels: SpeakerModelStoragePort? = null,
    private val speakerProfiles: SpeakerProfilePort? = null,
) : ViewModel() {
    private val libraryExport = LibraryExport(library, exporter, files)
    private val mutableState = MutableStateFlow(LibraryUiState())
    val state: StateFlow<LibraryUiState> = mutableState.asStateFlow()

    private var exportingAudioId: String? = null
    private var pendingArchive: List<String>? = null
    private var batchSummaryJob: Job? = null
    private var archiveJob: Job? = null
    private var listJob: Job? = null
    private var searchDebounceJob: Job? = null
    private var detailJob: Job? = null
    private var speakerReviewJob: Job? = null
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
                mutableState.update { it.copy(audioImport = importState) }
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
                val previous = mutableState.value.audioImportQueue.tasks
                val previousSucceeded = previous
                    .filter { it.status == AudioImportTaskStatus.SUCCEEDED }
                    .mapTo(mutableSetOf()) { it.jobId }
                val previousFailed = previous
                    .filter { it.status == AudioImportTaskStatus.FAILED }
                    .mapTo(mutableSetOf()) { it.jobId }
                val newlySucceeded = visibleQueueState.tasks.filter {
                    it.status == AudioImportTaskStatus.SUCCEEDED && it.jobId !in previousSucceeded
                }
                val newlyConflicted = visibleQueueState.tasks.filter {
                    it.status == AudioImportTaskStatus.FAILED &&
                        it.jobId !in previousFailed &&
                        it.failure == AudioImportFailure.TRANSCRIPT_CONFLICT
                }
                // WorkManager can replace a finished slot before the next poll ever sees SUCCEEDED.
                val visibleIds = visibleQueueState.tasks.mapTo(mutableSetOf()) { it.jobId }
                val disappeared = previous.filter {
                    (it.status == AudioImportTaskStatus.QUEUED || it.status == AudioImportTaskStatus.RUNNING) &&
                        it.jobId !in visibleIds
                }
                mutableState.update { it.copy(audioImportQueue = visibleQueueState) }
                val active = mutableState.value.detail as? LibraryDetailUiState.Ready
                if (active != null && newlyConflicted.any { it.historyId == active.historyId }) {
                    refreshSilently()
                    mutableState.update { it.copy(transcriptConflict = true) }
                } else if (newlySucceeded.isNotEmpty() || disappeared.isNotEmpty()) {
                    if (active != null && (newlySucceeded + disappeared).any { it.historyId == active.historyId }) {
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

    fun retryAudioImport(jobId: String) {
        if (state.value.audioImportQueue.tasks.none {
                it.jobId == jobId && it.status == AudioImportTaskStatus.FAILED && it.canRetryManually
            }) return
        mutateWorkspace(refreshAfter = false) { check(audioImportJobs.retryFailedImport(jobId)) }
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

    private suspend fun excludedTranscriptions(): Set<String> {
        val active = audioImportJobs.currentQueue().tasks
        val current = state.value
        return buildSet {
            current.editor.historyId?.let(::add)
            if (current.llm.task is LlmTaskState.Running) (current.detail as? LibraryDetailUiState.Ready)?.historyId?.let(::add)
            for (task in active + current.audioImportQueue.tasks) {
                if (task.status == AudioImportTaskStatus.QUEUED || task.status == AudioImportTaskStatus.RUNNING) {
                    task.historyId?.let(::add)
                }
            }
        }
    }

    fun previewRetranscription() = prepareRetranscription(detailId = null)

    fun transcribeWithCurrentEngine(item: HistoryItem) = prepareRetranscription(item.historyId)

    private fun prepareRetranscription(detailId: String?) {
        val scheduler = scheduleAudioRetranscription ?: return
        val current = state.value
        val ids = if (detailId == null) current.selectedIds else setOf(detailId)
        if (ids.isEmpty() || current.retranscriptionRequest != null) return
        if (detailId == null && current.query.scope == HistoryScope.Trash) return
        if (detailId != null && (!current.canApplyTranscriptChange ||
                (current.detail as? LibraryDetailUiState.Ready)?.historyId != detailId)
        ) return
        mutateWorkspace(refreshAfter = false) {
            val plan = scheduler.preview(library::loadItem, ids, excludedTranscriptions())
            val availableModels = try {
                val settings = recognitionSettings?.load()
                val credentials = batchCredentials?.configuration?.first()
                if (settings != null && credentials != null) {
                    val providers = try {
                        onlineAsrCatalog?.loadProviders().orEmpty()
                    } catch (error: CancellationException) {
                        throw error
                    } catch (_: Exception) {
                        emptyList()
                    }
                    val configs = try {
                        onlineAsrConfig?.loadAll().orEmpty()
                    } catch (error: CancellationException) {
                        throw error
                    } catch (_: Exception) {
                        emptyMap()
                    }
                    val catalogModels = try {
                        localModelCatalog?.loadModels().orEmpty()
                    } catch (error: CancellationException) {
                        throw error
                    } catch (_: Exception) {
                        emptyList()
                    }.associateBy { it.id }
                    var localSpeakerStatusUnavailable = false
                    val speakerConfig = try {
                        speakerSettings?.load()
                    } catch (error: CancellationException) {
                        throw error
                    } catch (_: Exception) {
                        localSpeakerStatusUnavailable = true
                        null
                    }
                    val installedSpeakers = try {
                        speakerModels?.listInstalledModels().orEmpty()
                    } catch (error: CancellationException) {
                        throw error
                    } catch (_: Exception) {
                        localSpeakerStatusUnavailable = true
                        emptyList()
                    }
                    val localSpeakerReady = speakerConfig != null &&
                        isLocalBatchSpeakerReady(speakerConfig, installedSpeakers)
                    val readyLocalModelIds = settings.installedModels
                        .filter { it.supports(AsrMode.BATCH) && scheduler.isLocalModelReady(it.id) }
                        .mapTo(mutableSetOf()) { it.id }
                    buildRetranscriptionModelOptions(
                        settings = settings,
                        credentials = credentials,
                        providers = providers,
                        configsByProvider = configs,
                        localModelLanguageInfo = { modelId ->
                            catalogModels[modelId]?.let { it.languages to it.languageMode }
                                ?: (emptyList<String>() to LanguageMode.AUTO)
                        },
                        localSpeakerReady = localSpeakerReady,
                        defaultLocalSpeakerEnabled = localSpeakerReady && (speakerConfig?.batchEnabled == true),
                        localSpeakerStatusUnavailable = localSpeakerStatusUnavailable,
                        localModelReady = { it in readyLocalModelIds },
                    )
                } else {
                    emptyList()
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                emptyList()
            }
            val defaultOption = availableModels.firstOrNull { it.isDefault } ?: availableModels.firstOrNull()
            mutableState.update {
                val stillCurrent = if (detailId == null) {
                    it.query == current.query && it.selectedIds === current.selectedIds
                } else it.detail === current.detail
                if (stillCurrent) it.copy(
                    retranscriptionRequest = RetranscriptionRequest(
                        plan = plan,
                        detailId = detailId,
                        availableModels = availableModels,
                        defaultModelKey = defaultOption?.key,
                    ),
                    retranscriptionResult = null,
                ) else it
            }
        }
    }

    fun confirmRetranscription(
        selectedEngine: AudioImportEngine? = null,
        options: AudioTranscriptionOptions = AudioTranscriptionOptions(),
    ) {
        val scheduler = scheduleAudioRetranscription ?: return
        val current = state.value
        val request = current.retranscriptionRequest ?: return
        val plan = request.plan
        val detailId = request.detailId
        val engine = selectedEngine ?: plan.engine
        if (engine == null || plan.targets.isEmpty()) return
        if (request.availableModels.isNotEmpty() && request.availableModels.none { it.engine == engine }) {
            return
        }
        val valid = if (detailId == null) {
            current.query.scope != HistoryScope.Trash && plan.targets.all { it.historyId in current.selectedIds }
        } else {
            current.canApplyTranscriptChange && (current.detail as? LibraryDetailUiState.Ready)?.historyId == detailId
        }
        if (!valid) return dismissRetranscription()
        mutateWorkspace(refreshAfter = false) {
            dismissRetranscription()
            val result = scheduler.submit(
                plan,
                library::loadItem,
                excludedTranscriptions(),
                current.projects.associate { it.id to it.name },
                selectedEngine = engine,
                options = options,
            )
            mutableState.update {
                when {
                    detailId == null -> it.copy(
                        retranscriptionResult = result,
                        selectedIds = if (it.selectedIds === current.selectedIds && result.queued > 0) emptySet() else it.selectedIds,
                    )
                    result.queued == 0 && it.detail === current.detail -> it.copy(operationError = true)
                    else -> it
                }
            }
        }
    }

    fun dismissSpeakerEnrollmentError() = mutableState.update { state ->
        state.copy(speakerReview = state.speakerReview?.copy(enrollmentError = false))
    }

    fun enrollSpeakerSampleFromSegment(
        segment: TranscriptSegment,
        existingProfileId: String?,
        newProfileName: String?,
    ) {
        val port = speakerProfiles ?: return
        val media = mediaSources ?: return
        val ready = state.value.detail as? LibraryDetailUiState.Ready ?: return
        if (segment.endSeconds <= segment.startSeconds) return
        if (mutableState.value.operationInProgress) return
        mutableState.update { state ->
            state.copy(
                operationInProgress = true,
                speakerReview = state.speakerReview?.copy(enrollmentError = false),
            )
        }
        viewModelScope.launch {
            var enrolledProfileId: String? = null
            var enrolledSampleId: String? = null
            try {
                val audioPath = media.resolve(ready.historyId)?.nativePath
                    ?: throw IllegalStateException("No retained audio available")
                val targetProfile = if (!existingProfileId.isNullOrBlank()) {
                    port.load().firstOrNull { it.id == existingProfileId }
                        ?: throw IllegalStateException("Speaker profile not found")
                } else {
                    val trimmedName = newProfileName?.trim().orEmpty()
                    if (trimmedName.isEmpty()) throw IllegalArgumentException("Profile name required")
                    SpeakerProfileRecord(
                        id = UUID.randomUUID().toString(),
                        name = trimmedName,
                        enabled = true,
                        scope = "global",
                    )
                }
                val sample = port.enrollSampleFromRecording(
                    profileId = targetProfile.id,
                    sourceAudioPath = audioPath,
                    startSeconds = segment.startSeconds,
                    endSeconds = segment.endSeconds,
                    sourceName = segment.text.take(40).ifBlank { null },
                )
                enrolledProfileId = targetProfile.id
                enrolledSampleId = sample.id
                port.update { currentProfiles ->
                    if (currentProfiles.any { it.id == targetProfile.id }) {
                        currentProfiles.map { profile ->
                            if (profile.id == targetProfile.id) {
                                profile.copy(samples = profile.samples + sample)
                            } else {
                                profile
                            }
                        }
                    } else if (existingProfileId.isNullOrBlank()) {
                        currentProfiles + targetProfile.copy(samples = listOf(sample))
                    } else {
                        throw IllegalStateException("Speaker profile no longer exists")
                    }
                }
                enrolledProfileId = null
                enrolledSampleId = null
                state.value.speakerReview?.let { loadSpeakerReview(it) }
            } catch (error: CancellationException) {
                if (enrolledProfileId != null && enrolledSampleId != null) {
                    withContext(NonCancellable) {
                        runCatching { port.deleteSampleFile(enrolledProfileId, enrolledSampleId) }
                    }
                }
                throw error
            } catch (_: Exception) {
                if (enrolledProfileId != null && enrolledSampleId != null) {
                    withContext(NonCancellable) {
                        runCatching { port.deleteSampleFile(enrolledProfileId, enrolledSampleId) }
                    }
                }
                mutableState.update { state ->
                    state.copy(speakerReview = state.speakerReview?.copy(enrollmentError = true))
                }
            } finally {
                mutableState.update { it.copy(operationInProgress = false) }
            }
        }
    }

    fun dismissRetranscription() = mutableState.update {
        it.copy(retranscriptionRequest = null, retranscriptionResult = null)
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
        closeSpeakerReview()
        val generation = ++detailGeneration
        detailJob?.cancel()
        llmJob?.cancel()
        llmJob = null
        mutableState.update {
            it.copy(
                detail = LibraryDetailUiState.Loading(historyId),
                retranscriptionRequest = null,
                transcriptConflict = false,
                detailItem = it.items.firstOrNull { item -> item.historyId == historyId }
                    ?: it.detailItem?.takeIf { item -> item.historyId == historyId },
                llm = it.llm.copy(
                    summary = null,
                    summarySaving = false,
                    summaryConflict = false,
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
                val summary = runCatching { llmHistory?.loadSummary(historyId) }.getOrNull()
                val snapshots = runCatching { library.listSnapshots(historyId) }.getOrDefault(emptyList())
                if (generation != detailGeneration) return@launch
                mutableState.update {
                    it.copy(
                        detail = LibraryDetailUiState.Ready(historyId, segments, projectId = resolvedProjectId),
                        detailItem = resolvedItem ?: it.detailItem?.takeIf { item -> item.historyId == historyId },
                        llm = it.llm.copy(summary = summary),
                        snapshots = snapshots,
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
        val trimmed = content.trim()
        if (trimmed.isBlank()) return
        changeSummary(trimmed)
    }

    fun deleteSummary() = changeSummary(null)

    private fun changeSummary(content: String?) {
        val port = llmHistory ?: return
        val current = state.value
        val detail = current.detail as? LibraryDetailUiState.Ready ?: return
        val previous = current.llm.summary
        if (current.llm.summarySaving || current.llm.task is LlmTaskState.Running || current.operationInProgress ||
            current.editor.active || current.activeTranscription(detail.historyId) != null ||
            current.detailItem?.deletedAtEpochMillis != null ||
            (content == null && previous == null) || content == previous?.content
        ) return
        val generation = detailGeneration
        mutableState.update { it.copy(operationError = false, llm = it.llm.copy(summarySaving = true, summaryConflict = false)) }
        viewModelScope.launch {
            try {
                val updated = content?.let {
                    LlmSummary(
                        current.llm.selectedSummaryTemplateId, it, currentUtcIsoTimestamp(),
                        port.summarySourceFingerprint(detail.segments),
                    )
                }
                // Don't replace a summary already changed by a sync since the editor opened.
                if (!summaryStillCurrent(port, detail.historyId, previous, generation)) return@launch
                if (updated == null) port.deleteSummary(detail.historyId) else port.saveSummary(detail.historyId, updated)
                if (generation == detailGeneration) {
                    mutableState.update { it.copy(llm = it.llm.copy(summary = updated, task = LlmTaskState.Idle)) }
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                if (generation == detailGeneration) mutableState.update { it.copy(operationError = true) }
            } finally {
                if (generation == detailGeneration) mutableState.update { it.copy(llm = it.llm.copy(summarySaving = false)) }
            }
        }
    }

    private suspend fun summaryStillCurrent(
        port: LlmHistorySummaryPort,
        historyId: String,
        expected: LlmSummary?,
        generation: Int,
    ): Boolean {
        val stored = port.loadSummary(historyId)
        if (generation != detailGeneration) return false
        if (stored == expected) return true
        mutableState.update {
            it.copy(llm = it.llm.copy(summary = stored, task = LlmTaskState.Idle, summaryConflict = true))
        }
        return false
    }

    fun aiWorkspaceOptionsActions(): AiWorkspaceOptionsActions = AiWorkspaceOptionsActions(
        onSelectSummaryTemplate = ::selectSummaryTemplate,
        onEditSummaryContent = ::updateSummaryContent,
        onDeleteSummary = ::deleteSummary,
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
        if (currentLlm.summarySaving || llmJob?.isActive == true || state.value.activeTranscription(detail.historyId) != null) return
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
        val vocabSnapshot = currentLlm.vocabularySnapshot(normalizedTargetLanguage)
        mutableState.update {
            it.copy(
                llm = it.llm.copy(
                    summaryConflict = if (kind == LlmTaskKind.SUMMARY) false else it.llm.summaryConflict,
                    task = LlmTaskState.Running(kind, com.sona.android.application.llm.LlmTaskProgress(0, 0)),
                ),
            )
        }
        fun isStillViewingTarget(): Boolean =
            detailGeneration == expectedGeneration &&
                (mutableState.value.detail as? LibraryDetailUiState.Ready)?.historyId == historyId

        suspend fun commitAiChange(
            reason: TranscriptSnapshotReason,
            result: List<TranscriptSegment>,
            snapshotLabel: String? = null,
        ): Boolean {
            val commit = library.commitTranscriptChange(
                historyId,
                reason,
                detail.segments,
                result,
                snapshotLabel = snapshotLabel,
            )
            if (commit !is CommitTranscriptEditResult.Conflict) return true
            if (isStillViewingTarget()) {
                loadTranscript(historyId)
                mutableState.update { it.copy(transcriptConflict = true) }
            }
            return false
        }

        llmJob?.cancel()
        llmJob = viewModelScope.launch {
            try {
                val observer = LlmTaskObserver { state ->
                    if (isStillViewingTarget() && state is LlmTaskState.Running) {
                        mutableState.update { it.copy(llm = it.llm.copy(task = state)) }
                    }
                }
                when (kind) {
                    LlmTaskKind.SUMMARY -> {
                        val template = vocabSnapshot.resolveSummaryTemplate().toLlmSummaryTemplate()
                        val summary = tasks.summarize(historyId, detail.segments, template, observer).validated()
                        if (!summaryStillCurrent(historyPort, historyId, currentLlm.summary, expectedGeneration)) return@launch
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
                        if (!commitAiChange(
                                TranscriptSnapshotReason.TRANSLATE,
                                result,
                                snapshotLabel = (resolvedTargetName ?: resolvedTarget).truncateSnapshotLabel(),
                            )
                        ) return@launch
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
                        if (!commitAiChange(
                                TranscriptSnapshotReason.POLISH,
                                result,
                                snapshotLabel = resolvedPreset.name.truncateSnapshotLabel(),
                            )
                        ) return@launch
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

    fun selectAllMatching() {
        val current = state.value
        if (current.selectedIds.isEmpty()) return
        mutateWorkspace(refreshAfter = false) {
            val ids = library.selectMatchingIds(current.query)
            mutableState.update {
                if (it.query == current.query && it.selectedIds === current.selectedIds) it.copy(selectedIds = ids) else it
            }
        }
    }

    fun clearSelection() = mutableState.update { it.copy(selectedIds = emptySet()) }

    fun resetAfterRestore() {
        batchSummaryJob?.cancel()
        dismissBatchSummary()
        pendingArchive = null
        cancelArchive()
        dismissRetranscription()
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
                snapshots = emptyList(),
                snapshotPreview = null,
                selectedIds = emptySet(),
            )
        }
        refresh()
    }

    suspend fun protectedAudioHistoryIds(): Set<String> {
        val excluded = excludedTranscriptions()
        return excluded + listOfNotNull(playbackTargetHistoryId, state.value.playback.historyId, exportingAudioId)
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
        if (editor == null || mutableState.value.operationInProgress || state.value.activeTranscription(historyId) != null) return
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
        if (value.isNotBlank()) applyInlineTextEdit(TranscriptEditOperation.UpdateText(segmentId, value))
    }

    fun updateSegmentTranslation(segmentId: String, value: String) =
        applyInlineTextEdit(TranscriptEditOperation.UpdateTranslation(segmentId, value))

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
                            persistDraft(remainingSession)
                            if (closeAfterSaveSessionId == session.editSessionId) {
                                viewModelScope.launch { commitEdit(closeAfterSave = true) }
                            } else {
                                scheduleEditAutoSave()
                            }
                        }
                        refresh()
                        val snapshots = runCatching { library.listSnapshots(historyId) }.getOrNull()
                        if (snapshots != null) mutableState.update { state ->
                            if ((state.detail as? LibraryDetailUiState.Ready)?.historyId == historyId) {
                                state.copy(snapshots = snapshots)
                            } else state
                        }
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
        closeSpeakerReview()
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

    private fun applyInlineTextEdit(operation: TranscriptEditOperation.Inline) {
        val port = editor ?: return
        val session = mutableState.value.editor.takeIf { it.active } ?: return
        val index = session.draftSegments.indexOfFirst { it.id == operation.segmentId }
        if (index < 0) return
        val original = session.draftSegments[index]
        val edited = try {
            port.applyInline(original, operation)
        } catch (_: com.sona.android.application.library.TranscriptEditException) {
            mutableState.update { it.copy(editor = it.editor.copy(error = TranscriptEditorError.INVALID_EDIT)) }
            return
        }
        if (edited == original) return
        val changed = session.draftSegments.toMutableList().apply { this[index] = edited }
        val now = editClockMillis()
        val key = operation.segmentId to (operation is TranscriptEditOperation.UpdateTranslation)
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

    private fun applyEdit(operation: TranscriptEditOperation) {
        val port = editor ?: return
        val sessionId = state.value.editor.takeIf { it.active }?.editSessionId ?: return
        viewModelScope.launch {
            editMutex.withLock {
                val session = state.value.editor.takeIf { it.active && it.editSessionId == sessionId } ?: return@withLock
                fun isCurrent(editor: TranscriptEditorUiState) = editor.editSessionId == sessionId &&
                    editor.draftSegments === session.draftSegments
                try {
                    val changed = port.apply(session.draftSegments, operation)
                    if (!isCurrent(state.value.editor) || changed == session.draftSegments) return@withLock
                    lastCoalescedEditKey = null
                    undoStack.addLast(session.draftSegments)
                    while (undoStack.size > MAX_UNDO) undoStack.removeFirst()
                    redoStack.clear()
                    publishDraft(changed, immediate = true)
                } catch (error: CancellationException) {
                    throw error
                } catch (_: Exception) {
                    mutableState.update {
                        if (isCurrent(it.editor)) it.copy(editor = it.editor.copy(error = TranscriptEditorError.INVALID_EDIT)) else it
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
        assignItemProject(historyId, projectId)
    }

    private suspend fun assignItemProject(historyId: String, projectId: String?) {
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

    fun createProject(request: ProjectFields, assignTo: String? = null) = mutateWorkspace {
        val created = projects.createProject(request)
        mutableState.update { it.copy(projects = it.projects + created) }
        if (assignTo != null) assignItemProject(assignTo, created.id)
    }

    fun updateProject(original: ProjectRecord, request: ProjectFields) = mutateWorkspace {
        checkNotNull(projects.updateProject(original, request))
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
        mutableState.update { state ->
            val selected = state.query.scope == HistoryScope.Project(projectId)
            val ready = state.detail as? LibraryDetailUiState.Ready
            state.copy(
                query = if (selected) state.query.copy(scope = HistoryScope.Inbox, offset = 0) else state.query,
                selectedIds = if (selected) emptySet() else state.selectedIds,
                projects = state.projects.filterNot { it.id == projectId },
                detailItem = state.detailItem?.let { if (it.projectId == projectId) it.copy(projectId = null) else it },
                detail = if (ready?.projectId == projectId) ready.copy(projectId = null) else state.detail,
            )
        }
    }

    fun openSpeakerReview(historyId: String, segmentId: String? = null, filter: SpeakerFilter = SpeakerFilter.ALL) {
        val current = state.value
        val detail = current.detail as? LibraryDetailUiState.Ready ?: return
        if (!current.canApplyTranscriptChange || detail.historyId != historyId || detail.segments.isEmpty()) return
        val target = segmentId?.let { id -> detail.segments.singleOrNull { it.id == id } ?: return }
        loadSpeakerReview(SpeakerReviewUiState(detail, target, if (target == null) filter else SpeakerFilter.ALL))
    }

    private fun loadSpeakerReview(request: SpeakerReviewUiState) {
        val port = speakerPort ?: return
        speakerReviewJob?.cancel()
        mutableState.update { it.copy(speakerReview = request, operationError = false) }
        speakerReviewJob = viewModelScope.launch {
            val detail = request.detail
            val loaded = try {
                request.copy(review = port.review(detail.segments, detail.projectId, request.filter))
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                request.copy(failed = true)
            }
            if (isActive && state.value.detail === detail) mutableState.update { it.copy(speakerReview = loaded) }
        }
    }

    fun closeSpeakerReview() {
        speakerReviewJob?.cancel()
        speakerReviewJob = null
        mutableState.update { it.copy(speakerReview = null) }
    }

    fun applySpeakerChange(change: SpeakerChange) {
        val port = speakerPort ?: return
        val current = state.value
        val panel = current.speakerReview ?: return
        val detail = panel.detail
        if (current.detail !== detail || !current.canApplyTranscriptChange || !panel.accepts(change)) return
        mutateWorkspace(refreshAfter = false) {
            val updated = port.correct(detail.segments, detail.projectId, change)
            if (state.value.speakerReview !== panel || state.value.detail !== detail) return@mutateWorkspace
            if (updated == detail.segments) {
                if (panel.target != null) closeSpeakerReview()
                return@mutateWorkspace
            }
            val result = library.commitTranscriptChange(
                detail.historyId, TranscriptSnapshotReason.SPEAKER_EDIT, detail.segments, updated,
            )
            if (state.value.detail === detail) {
                when (result) {
                    is CommitTranscriptEditResult.Conflict -> {
                        loadTranscript(detail.historyId)
                        mutableState.update { it.copy(transcriptConflict = true) }
                    }
                    is CommitTranscriptEditResult.Committed -> {
                        val next = detail.copy(segments = updated)
                        val keepOpen = state.value.speakerReview === panel && panel.target == null
                        val refreshedSnapshots = runCatching {
                            library.listSnapshots(detail.historyId)
                        }.getOrNull()
                        mutableState.update {
                            it.copy(
                                detail = next,
                                snapshots = refreshedSnapshots
                                    ?: result.snapshot?.let { snap -> listOf(snap) + it.snapshots }
                                    ?: it.snapshots,
                                speakerReview = null,
                            )
                        }
                        if (keepOpen) loadSpeakerReview(SpeakerReviewUiState(next, null, panel.filter))
                    }
                    CommitTranscriptEditResult.Unchanged -> loadTranscript(detail.historyId)
                }
            }
            refresh()
        }
    }

    fun loadSnapshot(historyId: String, snapshotId: String) = previewChange(historyId, snapshotId)

    fun createManualSnapshot(historyId: String, label: String?) {
        val current = state.value
        val detail = current.detail as? LibraryDetailUiState.Ready ?: return
        if (detail.historyId != historyId || detail.segments.isEmpty() || !current.canApplyTranscriptChange) return
        val generation = detailGeneration
        mutateWorkspace(refreshAfter = false) {
            val created = library.createManualSnapshot(
                historyId,
                detail.segments,
                label = label.truncateSnapshotLabel(),
            )
            val refreshed = runCatching { library.listSnapshots(historyId) }.getOrNull()
            if (generation == detailGeneration) {
                mutableState.update {
                    if ((it.detail as? LibraryDetailUiState.Ready)?.historyId == historyId) {
                        it.copy(snapshots = refreshed ?: (listOf(created) + it.snapshots))
                    } else it
                }
            }
        }
    }

    fun toggleSnapshotPin(historyId: String, snapshot: TranscriptSnapshot) {
        val current = state.value
        val detail = current.detail as? LibraryDetailUiState.Ready ?: return
        if (detail.historyId != historyId || !current.canManageSnapshots || snapshot.reason == TranscriptSnapshotReason.INITIAL) return
        val generation = detailGeneration
        mutateWorkspace(refreshAfter = false) {
            val updated = library.updateSnapshotMeta(
                historyId = historyId,
                snapshotId = snapshot.id,
                pinned = !snapshot.pinned,
            )
            val refreshed = runCatching { library.listSnapshots(historyId) }.getOrNull()
            if (generation == detailGeneration) {
                mutableState.update {
                    if ((it.detail as? LibraryDetailUiState.Ready)?.historyId == historyId) {
                        it.copy(
                            snapshots = refreshed ?: it.snapshots.map { existing ->
                                if (existing.id == updated.id) updated else existing
                            },
                        )
                    } else it
                }
            }
        }
    }

    fun updateSnapshotLabel(historyId: String, snapshotId: String, label: String?) {
        val current = state.value
        val detail = current.detail as? LibraryDetailUiState.Ready ?: return
        if (detail.historyId != historyId || !current.canManageSnapshots) return
        val generation = detailGeneration
        mutateWorkspace(refreshAfter = false) {
            val updated = library.updateSnapshotMeta(
                historyId = historyId,
                snapshotId = snapshotId,
                label = SnapshotLabelPatch.Set(label.truncateSnapshotLabel()),
            )
            val refreshed = runCatching { library.listSnapshots(historyId) }.getOrNull()
            if (generation == detailGeneration) {
                mutableState.update {
                    if ((it.detail as? LibraryDetailUiState.Ready)?.historyId == historyId) {
                        it.copy(
                            snapshots = refreshed ?: it.snapshots.map { existing ->
                                if (existing.id == updated.id) updated else existing
                            },
                        )
                    } else it
                }
            }
        }
    }

    fun deleteSnapshot(historyId: String, snapshotId: String) {
        val current = state.value
        val detail = current.detail as? LibraryDetailUiState.Ready ?: return
        val target = current.snapshots.firstOrNull { it.id == snapshotId }
        if (detail.historyId != historyId || !current.canManageSnapshots || target?.reason == TranscriptSnapshotReason.INITIAL) return
        val generation = detailGeneration
        mutateWorkspace(refreshAfter = false) {
            library.deleteSnapshot(historyId, snapshotId)
            val refreshed = runCatching { library.listSnapshots(historyId) }.getOrNull()
            if (generation == detailGeneration) {
                mutableState.update {
                    if ((it.detail as? LibraryDetailUiState.Ready)?.historyId == historyId) {
                        it.copy(
                            snapshots = refreshed ?: it.snapshots.filterNot { existing ->
                                existing.id == snapshotId
                            },
                            snapshotPreview = it.snapshotPreview?.takeUnless { preview ->
                                preview.sourceSnapshot?.id == snapshotId
                            },
                        )
                    } else it
                }
            }
        }
    }

    private fun String?.truncateSnapshotLabel(): String? {
        val trimmed = this?.trim()?.takeIf(String::isNotEmpty) ?: return null
        if (trimmed.length <= MAX_SNAPSHOT_LABEL_UTF16_UNITS) return trimmed
        var end = MAX_SNAPSHOT_LABEL_UTF16_UNITS
        if (trimmed[end - 1].isHighSurrogate()) end -= 1
        return trimmed.substring(0, end).trimEnd().takeIf(String::isNotEmpty)
    }

    fun previewReplacements(historyId: String) {
        if (state.value.canApplyTranscriptChange) previewChange(historyId, snapshotId = null)
    }

    private fun previewChange(historyId: String, snapshotId: String?) {
        val current = state.value
        val detail = current.detail as? LibraryDetailUiState.Ready ?: return
        if (detail.historyId != historyId || current.operationInProgress) return
        closeSnapshot()
        mutableState.update { it.copy(operationError = false, transcriptConflict = false) }
        snapshotJob = viewModelScope.launch {
            try {
                val snapshot = snapshotId?.let { id ->
                    checkNotNull(library.loadSnapshot(historyId, id)).also {
                        check(it.metadata.historyId == historyId && it.metadata.id == id)
                    }
                }
                val proposed = snapshot?.segments ?: run {
                    val project = current.projects.firstOrNull { it.id == detail.projectId }
                    checkNotNull(vocabularyConfig).applyTextReplacementsToSegments(
                        detail.segments, detail.projectId, project?.name,
                    )
                }
                val changes = checkNotNull(editor).compare(proposed, detail.segments)
                    .filter { it.status != TranscriptDiffStatus.UNCHANGED }
                if (isActive && mutableState.value.detail === detail) {
                    val preview = TranscriptChangePreview(historyId, proposed, snapshot?.metadata, detail.segments, changes)
                    mutableState.update { it.copy(snapshotPreview = preview) }
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                if (isActive && state.value.detail === detail) mutableState.update { it.copy(operationError = true) }
            }
        }
    }

    fun closeSnapshot() {
        snapshotJob?.cancel()
        snapshotJob = null
        mutableState.update { it.copy(snapshotPreview = null) }
    }

    /** Null selects the full proposal. An empty selection must never write a transcript. */
    fun applyPreview(selectedRowIds: Set<String>?) {
        val state = mutableState.value
        val preview = state.snapshotPreview ?: return
        val detail = state.detail as? LibraryDetailUiState.Ready ?: return
        if (!state.canApplyTranscriptChange || preview.historyId != detail.historyId ||
            (preview.sourceSnapshot == null && preview.changes.isEmpty()) ||
            preview.baseline != detail.segments || (selectedRowIds != null && (selectedRowIds.isEmpty() ||
                !preview.changes.mapTo(mutableSetOf()) { it.id }.containsAll(selectedRowIds)))
        ) return
        val generation = detailGeneration
        mutateWorkspace {
            val restored = if (selectedRowIds == null) preview.proposed else {
                checkNotNull(editor).restoreRows(preview.proposed, preview.baseline, selectedRowIds)
            }
            val result = library.commitTranscriptChange(
                detail.historyId,
                if (preview.sourceSnapshot == null) TranscriptSnapshotReason.MANUAL_EDIT else TranscriptSnapshotReason.RESTORE,
                preview.baseline, restored,
            )
            if (generation == detailGeneration) {
                loadTranscript(detail.historyId)
                if (result is CommitTranscriptEditResult.Conflict) {
                    mutableState.update { it.copy(transcriptConflict = true) }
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
        mutateWorkspace(refreshAfter = false) {
            libraryExport.single(detail.segments, destinationUri, format, mode)
        }
    }

    fun exportAudio(historyId: String, destinationUri: String) {
        if ((state.value.detail as? LibraryDetailUiState.Ready)?.historyId != historyId) return
        mutateWorkspace(refreshAfter = false) {
            exportingAudioId = historyId
            try {
                val source = checkNotNull(mediaSources?.resolve(historyId))
                files.publishAudio(source, destinationUri)
            } finally {
                exportingAudioId = null
            }
        }
    }

    fun exportSummary(historyId: String, destinationUri: String) {
        val current = state.value
        if ((current.detail as? LibraryDetailUiState.Ready)?.historyId != historyId) return
        val summary = current.llm.summary?.content?.takeIf(String::isNotBlank) ?: return
        mutateWorkspace(refreshAfter = false) { files.publishText(summary, destinationUri) }
    }

    // The system picker can outlive the composable. Keep the potentially large selection
    // in the ViewModel, not the Activity saved-state bundle, and consume it exactly once.
    fun prepareArchive(): Boolean {
        val current = state.value
        if (current.operationInProgress || current.selectedIds.isEmpty() || current.query.scope == HistoryScope.Trash) return false
        pendingArchive = current.selectedIds.toList()
        return true
    }

    fun finishArchive(destinationUri: String?, format: TranscriptExportFormat, mode: TranscriptExportMode) {
        val ids = pendingArchive ?: return
        pendingArchive = null
        if (destinationUri != null) exportSelected(ids, destinationUri, format, mode)
    }

    fun summarizeSelected(ids: Set<String>, template: LlmSummaryTemplate) {
        val current = state.value
        val history = llmHistory ?: return
        val tasks = llmTasks ?: return
        if (ids.isEmpty() || current.selectedIds != ids || current.query.scope == HistoryScope.Trash ||
            !current.llm.summaryEnabled || !current.llm.summaryAvailable || current.llm.summarySaving ||
            template != current.llm.vocabularySnapshot().resolveSummaryTemplate().toLlmSummaryTemplate()
        ) return
        mutateWorkspace(refreshAfter = false) {
            batchSummaryJob = currentCoroutineContext().job
            mutableState.update { it.copy(batchSummary = BatchSummaryProgress(ids.size), batchSummaryRunning = true) }
            try {
                val excluded = excludedTranscriptions()
                BatchSummary(library, history, tasks).run(
                    ids, template,
                    isBusy = { id -> id in excluded || state.value.activeTranscription(id) != null },
                    onSaved = { id, summary ->
                        mutableState.update { ui ->
                            if ((ui.detail as? LibraryDetailUiState.Ready)?.historyId == id && ui.llm.summary == null) {
                                ui.copy(llm = ui.llm.copy(summary = summary))
                            } else ui
                        }
                    },
                    onProgress = { progress -> mutableState.update { it.copy(batchSummary = progress) } },
                )
            } finally {
                batchSummaryJob = null
                mutableState.update { it.copy(batchSummaryRunning = false) }
            }
        }
    }

    fun cancelBatchSummary() { batchSummaryJob?.cancel() }

    fun dismissBatchSummary() = mutableState.update { it.copy(batchSummary = null) }

    fun exportSelected(ids: List<String>, destinationUri: String, format: TranscriptExportFormat, mode: TranscriptExportMode) {
        if (ids.isEmpty() || state.value.query.scope == HistoryScope.Trash) return
        mutateWorkspace(refreshAfter = false) {
            archiveJob = currentCoroutineContext().job
            mutableState.update { it.copy(batchExportProgress = 0 to ids.size, batchExportResult = null) }
            try {
                val result = libraryExport.selected(ids, destinationUri, format, mode) { count, total ->
                    mutableState.update { it.copy(batchExportProgress = count to total) }
                }
                mutableState.update { it.copy(batchExportResult = result) }
            } finally {
                archiveJob = null
                mutableState.update { it.copy(batchExportProgress = null) }
            }
        }
    }

    fun cancelArchive() {
        // Once publishing starts, let SAF finish the copy rather than leave a truncated ZIP.
        val (done, total) = state.value.batchExportProgress ?: return
        if (done < total) archiveJob?.cancel()
    }

    fun dismissExportResult() = mutableState.update { it.copy(batchExportResult = null) }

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

    private fun mutateWorkspace(refreshAfter: Boolean = true, operation: suspend () -> Unit) {
        if (mutableState.value.operationInProgress) return
        mutableState.update { it.copy(operationInProgress = true, operationError = false, transcriptConflict = false) }
        viewModelScope.launch {
            try {
                operation()
                if (refreshAfter) refresh()
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableState.update { it.copy(operationError = true) }
            } finally {
                mutableState.update { it.copy(operationInProgress = false) }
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
            scheduleAudioImport: ScheduleAudioImport? = null,
            scheduleAudioRetranscription: ScheduleAudioRetranscription? = null,
            audioImportJobs: AudioImportJobPort = IdleAudioImportJobPort,
            projects: ProjectWorkspacePort,
            exporter: TranscriptExportPort,
            files: LibraryFileTransferPort,
            editor: TranscriptEditorPort? = null,
            mediaSources: HistoryMediaSourcePort? = null,
            playback: AudioPlaybackPort = IdleAudioPlaybackPort,
            editRecovery: TranscriptEditRecoveryPort? = null,
            llmTasks: LlmTaskPort? = null,
            llmHistory: LlmHistorySummaryPort? = null,
            llmConfiguration: LlmConfigurationPort? = null,
            vocabularyConfig: VocabularyConfigPort? = null,
            speakerReview: SpeakerReviewPort? = null,
            recognitionSettings: RecognitionSettingsPort? = null,
            batchCredentials: BatchCredentialSettingsPort? = null,
            onlineAsrCatalog: OnlineAsrCatalogPort? = null,
            onlineAsrConfig: OnlineAsrConfigPort? = null,
            localModelCatalog: LocalAsrModelCatalogPort? = null,
            speakerSettings: SpeakerSettingsPort? = null,
            speakerModels: SpeakerModelStoragePort? = null,
            speakerProfiles: SpeakerProfilePort? = null,
        ): ViewModelProvider.Factory =
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T {
                    require(modelClass.isAssignableFrom(LibraryViewModel::class.java))
                    return LibraryViewModel(
                        library,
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
                        speakerReview,
                        recognitionSettings,
                        batchCredentials,
                        onlineAsrCatalog,
                        onlineAsrConfig,
                        localModelCatalog,
                        speakerSettings,
                        speakerModels,
                        speakerProfiles,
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

    override suspend fun retryFailedImport(jobId: String) = false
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
