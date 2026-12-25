package com.sona.android.app.feature.library

import androidx.activity.BackEventCompat
import androidx.activity.compose.PredictiveBackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.settings.SyncSettingsUiState
import com.sona.android.app.feature.settings.summaryTemplateDisplayName
import com.sona.android.app.navigation.SonaNavMotion
import com.sona.android.app.ui.component.SonaEmptyBackdropShape
import com.sona.android.app.ui.component.SonaEmptyState
import com.sona.android.app.ui.liquid.SonaConfirmSheet
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.app.ui.liquid.rememberSonaCollapsibleHeaderState
import com.sona.android.application.data.TranscriptExportFormat
import com.sona.android.application.data.TranscriptExportMode
import com.sona.android.application.library.HistoryDateFilter
import com.sona.android.application.library.HistoryFilterType
import com.sona.android.application.library.HistoryItem
import com.sona.android.application.library.HistoryItemStatus
import com.sona.android.application.library.HistoryScope
import com.sona.android.application.library.HistorySortOrder
import com.sona.android.application.library.ProjectFields
import com.sona.android.application.library.ProjectRecord
import com.sona.android.application.llm.LlmSummaryTemplate
import com.sona.android.application.recording.AudioImportEngine
import com.sona.android.application.recording.AudioImportFailure
import com.sona.android.application.recording.AudioImportJobState
import com.sona.android.application.recording.AudioImportStage
import com.sona.android.application.recording.AudioImportTask
import com.sona.android.application.recording.AudioImportTaskStatus
import com.sona.android.application.recording.AudioTranscriptionOptions
import java.text.DateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch
import com.composables.icons.lucide.CircleAlert
import com.composables.icons.lucide.CloudDownload
import com.composables.icons.lucide.Download
import com.composables.icons.lucide.FileAudio
import com.composables.icons.lucide.FolderOpen
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.RotateCcw
import com.composables.icons.lucide.SearchX
import com.composables.icons.lucide.Smartphone
import com.composables.icons.lucide.Trash2
import com.composables.icons.lucide.TriangleAlert
import com.composables.icons.lucide.X

internal enum class StartupUpdateBannerStage {
    AVAILABLE,
    DOWNLOADING,
    VERIFYING,
    READY,
}

internal data class StartupUpdateBannerState(
    val versionName: String,
    val stage: StartupUpdateBannerStage,
    val progressFraction: Float? = null,
    val progressLabel: String? = null,
)

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun LibraryScreen(
    state: LibraryUiState,
    onRefresh: () -> Unit,
    onLoadMore: () -> Unit,
    onRetry: () -> Unit,
    onOpenItem: (String) -> Unit,
    onSearchChanged: (String) -> Unit,
    onScopeChanged: (HistoryScope) -> Unit,
    onFilterChanged: (HistoryFilterType) -> Unit,
    onDateChanged: (HistoryDateFilter) -> Unit,
    onSortChanged: (HistorySortOrder) -> Unit,
    onToggleSelection: (String) -> Unit,
    onClearSelection: () -> Unit,
    onSelectAllMatching: () -> Unit,
    onSummarizeSelected: (Set<String>, LlmSummaryTemplate) -> Unit,
    onCancelBatchSummary: () -> Unit,
    onDismissBatchSummary: () -> Unit,
    onConfigureLlm: () -> Unit,
    onPreviewRetranscription: () -> Unit,
    onConfirmRetranscription: (AudioImportEngine?, AudioTranscriptionOptions) -> Unit,
    onDismissRetranscription: () -> Unit,
    onPrepareArchive: () -> Boolean,
    onFinishArchive: (String?, TranscriptExportFormat, TranscriptExportMode) -> Unit,
    onCancelArchive: () -> Unit,
    onDismissExport: () -> Unit,
    onTrashSelected: () -> Unit,
    onRestoreSelected: () -> Unit,
    onPurgeSelected: () -> Unit,
    onTrashItem: (String) -> Unit,
    onRestoreItem: (String) -> Unit,
    onMoveSelectedToProject: (String?) -> Unit,
    onCreateProject: (ProjectFields) -> Unit,
    onUpdateProject: (ProjectRecord, ProjectFields) -> Unit,
    onMoveProject: (String, Int) -> Unit,
    onDeleteProject: (String) -> Unit,
    onCancelAudioImportJob: (String) -> Unit,
    onRetryAudioImportJob: (String) -> Unit,
    onDismissFailedImport: (String?) -> Unit = {},
    onConfigureRecognition: () -> Unit,
    startupUpdateBanner: StartupUpdateBannerState? = null,
    onOpenAppUpdate: () -> Unit = {},
    onInstallAppUpdate: () -> Unit = {},
    onDismissAppUpdate: () -> Unit = {},
    syncState: SyncSettingsUiState? = null,
    onRunSync: () -> Unit = {},
    onOpenSyncSettings: () -> Unit = {},
    isTabActive: Boolean = true,
    extraBottomPadding: Dp = 0.dp,
) {
    var showBatchSummary by remember(state.selectedIds, state.query.scope) { mutableStateOf(false) }
    if (showBatchSummary) {
        val template = state.llm.vocabularySnapshot().resolveSummaryTemplate().toLlmSummaryTemplate()
        val ready = state.llm.summaryAvailable
        SonaConfirmSheet(
            title = stringResource(R.string.batch_summary_action),
            message = if (ready) stringResource(
                R.string.batch_summary_confirm, state.selectedIds.size, summaryTemplateDisplayName(template.id, template.name),
            ) else stringResource(R.string.llm_configure_prompt),
            confirmText = stringResource(if (ready) R.string.batch_summary_action else R.string.action_configure),
            confirmEnabled = !state.operationInProgress && !state.llm.summarySaving && state.llm.summaryEnabled,
            onConfirm = {
                showBatchSummary = false
                if (ready) onSummarizeSelected(state.selectedIds, template) else onConfigureLlm()
            },
            onDismiss = { showBatchSummary = false },
        )
    }
    var showExport by rememberSaveable { mutableStateOf(false) }
    var exportFormat by rememberSaveable { mutableStateOf(TranscriptExportFormat.TXT) }
    var exportMode by rememberSaveable { mutableStateOf(TranscriptExportMode.ORIGINAL) }
    val archivePicker = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/zip")) { uri ->
        onFinishArchive(uri?.toString(), exportFormat, exportMode)
    }
    if (showExport) {
        DetailExportSheet(
            title = stringResource(R.string.history_export_selected),
            format = exportFormat,
            mode = exportMode,
            enabled = !state.operationInProgress && state.selectedIds.isNotEmpty(),
            onFormatChanged = { exportFormat = it },
            onModeChanged = { exportMode = it },
            onDismiss = { showExport = false },
            onExport = {
                if (onPrepareArchive()) archivePicker.launch("Sona-transcripts.zip")
            },
        )
    }
    val listState = rememberLazyListState()
    var purgeConfirmationVisible by rememberSaveable { mutableStateOf(false) }
    var projectMenuVisible by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(state.selectedIds.isNotEmpty(), state.query.scope) {
        if (state.selectedIds.isEmpty() || state.query.scope == HistoryScope.Trash) {
            projectMenuVisible = false
        }
    }
    var filterSheetVisible by rememberSaveable { mutableStateOf(false) }
    var createProjectSheetVisible by rememberSaveable { mutableStateOf(false) }
    var managedProject by remember { mutableStateOf<ProjectRecord?>(null) }
    var deleteProjectConfirmation by remember { mutableStateOf<ProjectRecord?>(null) }

    val activeFilterCount = listOf(
        state.query.filterType != HistoryFilterType.ALL,
        state.query.dateFilter != HistoryDateFilter.ALL,
        state.query.sortOrder != HistorySortOrder.NEWEST,
    ).count { it }

    RetranscriptionSheet(state, null, onConfigureRecognition, onConfirmRetranscription, onDismissRetranscription)

    if (purgeConfirmationVisible) {
        LibraryPurgeConfirmationDialog(
            selectedCount = state.selectedIds.size,
            onConfirm = {
                purgeConfirmationVisible = false
                onPurgeSelected()
            },
            onDismiss = { purgeConfirmationVisible = false },
        )
    }

    if (createProjectSheetVisible) {
        LibraryProjectFormSheet(
            title = stringResource(R.string.history_create_project),
            confirmText = stringResource(R.string.history_create_project),
            confirmEnabled = !state.operationInProgress,
            onConfirm = {
                onCreateProject(it)
                createProjectSheetVisible = false
            },
            onDismiss = { createProjectSheetVisible = false },
        )
    }

    managedProject?.let { project ->
        val index = state.projects.indexOfFirst { it.id == project.id }
        LibraryProjectFormSheet(
            title = project.name,
            project = project,
            confirmText = stringResource(R.string.action_save),
            confirmEnabled = !state.operationInProgress,
            onConfirm = {
                onUpdateProject(project, it)
                managedProject = null
            },
            onDismiss = { managedProject = null },
            onMoveEarlier = if (index > 0 && !state.operationInProgress) {
                { onMoveProject(project.id, -1) }
            } else null,
            onMoveLater = if (index in 0 until state.projects.lastIndex && !state.operationInProgress) {
                { onMoveProject(project.id, 1) }
            } else null,
            onRequestDelete = {
                managedProject = null
                deleteProjectConfirmation = project
            },
        )
    }

    deleteProjectConfirmation?.let { project ->
        LibraryDeleteProjectDialog(
            project = project,
            onConfirm = {
                onDeleteProject(project.id)
                deleteProjectConfirmation = null
            },
            onDismiss = { deleteProjectConfirmation = null },
        )
    }

    if (projectMenuVisible) {
        LibraryMoveToProjectSheet(
            projects = state.projects,
            onSelectProject = onMoveSelectedToProject,
            onDismiss = { projectMenuVisible = false },
        )
    }

    if (filterSheetVisible) {
        LibraryFilterSheet(
            filterType = state.query.filterType,
            dateFilter = state.query.dateFilter,
            sortOrder = state.query.sortOrder,
            onFilterChanged = onFilterChanged,
            onDateChanged = onDateChanged,
            onSortChanged = onSortChanged,
            onReset = {
                onFilterChanged(HistoryFilterType.ALL)
                onDateChanged(HistoryDateFilter.ALL)
                onSortChanged(HistorySortOrder.NEWEST)
            },
            onDismiss = { filterSheetVisible = false },
        )
    }

    LaunchedEffect(listState, state.items.size, state.hasMore) {
        snapshotFlow { listState.layoutInfo.visibleItemsInfo.lastOrNull()?.index }
            .distinctUntilChanged()
            .collect { lastVisibleIndex ->
                if (
                    lastVisibleIndex != null &&
                    state.hasMore &&
                    lastVisibleIndex >= (state.items.lastIndex - 3).coerceAtLeast(0)
                ) {
                    onLoadMore()
                }
            }
    }

    val headerCollapseState = rememberSonaCollapsibleHeaderState()
    val isSelecting = state.selectedIds.isNotEmpty()
    val hasActiveFilter = state.query.query.isNotBlank() || activeFilterCount > 0
    val selectionBackScope = rememberCoroutineScope()
    val selectionBackProgress = remember { Animatable(0f) }
    var selectionBackEdge by remember { mutableIntStateOf(0) }

    LaunchedEffect(isSelecting) {
        if (isSelecting) {
            selectionBackProgress.snapTo(0f)
        }
    }

    val resetSelectionBack = {
        selectionBackScope.launch {
            selectionBackProgress.animateTo(
                targetValue = 0f,
                animationSpec = SonaNavMotion.predictiveBackCancelSpringSpec(),
            )
        }
    }

    PredictiveBackHandler(enabled = isTabActive && isSelecting) { progress ->
        try {
            progress.collect { backEvent ->
                selectionBackEdge = backEvent.swipeEdge
                selectionBackProgress.snapTo(backEvent.progress)
            }
            resetSelectionBack()
            onClearSelection()
        } catch (_: CancellationException) {
            resetSelectionBack()
        }
    }

    LaunchedEffect(state.items.isEmpty()) {
        if (state.items.isEmpty()) {
            headerCollapseState.expandImmediately()
        }
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background),
        contentAlignment = Alignment.TopCenter,
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .widthIn(max = 840.dp),
        ) {
            // 1. Compact Header + Permanently Visible Search Pill + Scope Strip + Overlay Selection Bar
            LibraryHeader(
                query = state.query.query,
                activeFilterCount = activeFilterCount,
                selectedIds = state.selectedIds,
                scope = state.query.scope,
                projects = state.projects,
                workspaceCount = state.workspaceCount,
                allCount = state.allCount,
                inboxCount = state.inboxCount,
                trashCount = state.trashCount,
                projectCounts = state.projectCounts,
                hasActiveFilter = hasActiveFilter,
                syncState = syncState,
                collapseState = headerCollapseState,
                selectionBackProgress = selectionBackProgress,
                selectionBackEdge = selectionBackEdge,
                onSearchChanged = onSearchChanged,
                onOpenFilters = { filterSheetVisible = true },
                onScopeChanged = onScopeChanged,
                onOpenCreateProject = {
                    createProjectSheetVisible = true
                },
                onManageProject = { project ->
                    managedProject = project
                },
                onRunSync = onRunSync,
                onOpenSyncSettings = onOpenSyncSettings,
                onClearSelection = onClearSelection,
                onSelectAllMatching = onSelectAllMatching,
                selectionBusy = state.operationInProgress,
                onRestoreSelected = onRestoreSelected,
                onOpenPurgeConfirmation = { purgeConfirmationVisible = true },
                onOpenProjectMoveSheet = { projectMenuVisible = true },
                onTrashSelected = onTrashSelected,
                onExportSelected = { if (!state.operationInProgress) showExport = true },
                onSummarizeSelected = if (state.llm.summaryEnabled) { { showBatchSummary = true } } else null,
                onRetranscribeSelected = onPreviewRetranscription,
                canRetranscribeSelected = state.query.scope != HistoryScope.Trash &&
                    state.items.any { item ->
                        item.historyId in state.selectedIds &&
                            item.status == HistoryItemStatus.COMPLETE &&
                            item.deletedAtEpochMillis == null &&
                            item.audioAvailable &&
                            item.audioPath.isNotBlank()
                    },
            )

            // 2. Inline Notices (Update + Audio Import Queue)
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 20.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                AnimatedVisibility(
                    visible = startupUpdateBanner != null,
                    enter = fadeIn(animationSpec = SonaLiquidMotion.smoothFadeSpec()) +
                        expandVertically(animationSpec = SonaLiquidMotion.smoothContentSizeSpec()),
                    exit = fadeOut(animationSpec = SonaLiquidMotion.smoothFadeSpec()) +
                        shrinkVertically(animationSpec = SonaLiquidMotion.smoothContentSizeSpec()),
                ) {
                    if (startupUpdateBanner != null) {
                        val isDownloadingOrVerifying =
                            startupUpdateBanner.stage == StartupUpdateBannerStage.DOWNLOADING ||
                                startupUpdateBanner.stage == StartupUpdateBannerStage.VERIFYING
                        Surface(
                            onClick = onOpenAppUpdate,
                            shape = RoundedCornerShape(18.dp),
                            color = MaterialTheme.colorScheme.primaryContainer,
                            contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(top = 6.dp),
                        ) {
                            Column(
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                Row(
                                    modifier = Modifier.padding(start = 14.dp, end = 6.dp, top = 8.dp, bottom = 8.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    when (startupUpdateBanner.stage) {
                                        StartupUpdateBannerStage.AVAILABLE -> Icon(
                                            Lucide.CloudDownload,
                                            contentDescription = null,
                                            modifier = Modifier.size(20.dp),
                                        )
                                        StartupUpdateBannerStage.DOWNLOADING -> Icon(
                                            Lucide.Download,
                                            contentDescription = null,
                                            modifier = Modifier.size(20.dp),
                                        )
                                        StartupUpdateBannerStage.VERIFYING -> CircularProgressIndicator(
                                            modifier = Modifier.size(18.dp),
                                            strokeWidth = 2.dp,
                                            color = MaterialTheme.colorScheme.onPrimaryContainer,
                                        )
                                        StartupUpdateBannerStage.READY -> Icon(
                                            Lucide.Smartphone,
                                            contentDescription = null,
                                            modifier = Modifier.size(20.dp),
                                        )
                                    }
                                    Column(
                                        modifier = Modifier.weight(1f),
                                        verticalArrangement = Arrangement.spacedBy(1.dp),
                                    ) {
                                        Text(
                                            text = when (startupUpdateBanner.stage) {
                                                StartupUpdateBannerStage.AVAILABLE -> stringResource(
                                                    R.string.about_update_available,
                                                    startupUpdateBanner.versionName,
                                                )
                                                StartupUpdateBannerStage.DOWNLOADING -> stringResource(
                                                    R.string.about_update_downloading,
                                                )
                                                StartupUpdateBannerStage.VERIFYING -> stringResource(
                                                    R.string.about_update_verifying,
                                                )
                                                StartupUpdateBannerStage.READY -> stringResource(
                                                    R.string.about_update_ready_to_install,
                                                    startupUpdateBanner.versionName,
                                                )
                                            },
                                            style = MaterialTheme.typography.bodyMedium,
                                            fontWeight = FontWeight.Medium,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        if (!startupUpdateBanner.progressLabel.isNullOrBlank()) {
                                            Text(
                                                text = startupUpdateBanner.progressLabel,
                                                style = MaterialTheme.typography.labelSmall,
                                                color = MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.8f),
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                        }
                                    }
                                    if (startupUpdateBanner.stage == StartupUpdateBannerStage.READY) {
                                        Surface(
                                            onClick = onInstallAppUpdate,
                                            shape = RoundedCornerShape(14.dp),
                                            color = MaterialTheme.colorScheme.primary,
                                            contentColor = MaterialTheme.colorScheme.onPrimary,
                                        ) {
                                            Text(
                                                text = stringResource(R.string.about_update_banner_install),
                                                style = MaterialTheme.typography.labelMedium,
                                                fontWeight = FontWeight.SemiBold,
                                                modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                                            )
                                        }
                                    }
                                    IconButton(
                                        onClick = onDismissAppUpdate,
                                        modifier = Modifier.size(40.dp),
                                    ) {
                                        Icon(
                                            Lucide.X,
                                            contentDescription = stringResource(R.string.action_dismiss),
                                            modifier = Modifier.size(18.dp),
                                        )
                                    }
                                }
                                if (isDownloadingOrVerifying) {
                                    val fraction = startupUpdateBanner.progressFraction
                                    if (fraction != null) {
                                        LinearProgressIndicator(
                                            progress = { fraction },
                                            modifier = Modifier
                                                .fillMaxWidth()
                                                .padding(horizontal = 14.dp)
                                                .padding(bottom = 8.dp),
                                        )
                                    } else {
                                        LinearProgressIndicator(
                                            modifier = Modifier
                                                .fillMaxWidth()
                                                .padding(horizontal = 14.dp)
                                                .padding(bottom = 8.dp),
                                        )
                                    }
                                }
                            }
                        }
                    }
                }

                state.retranscriptionResult?.let { result ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            stringResource(R.string.history_retranscribe_result, result.queued, result.skipped, result.failed),
                            modifier = Modifier.weight(1f),
                        )
                        IconButton(onClick = onDismissRetranscription) {
                            Icon(Lucide.X, stringResource(R.string.action_dismiss))
                        }
                    }
                }
                state.batchSummary?.let { progress ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            stringResource(
                                R.string.batch_summary_progress, progress.done, progress.total, progress.saved,
                                progress.skipped, progress.failed,
                            ),
                            modifier = Modifier.weight(1f),
                        )
                        if (state.batchSummaryRunning) {
                            TextButton(onClick = onCancelBatchSummary) { Text(stringResource(R.string.action_cancel)) }
                        } else {
                            IconButton(onClick = onDismissBatchSummary) {
                                Icon(Lucide.X, stringResource(R.string.action_dismiss))
                            }
                        }
                    }
                }
                state.batchExportProgress?.let { (done, total) ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(stringResource(R.string.history_export_progress, done, total), modifier = Modifier.weight(1f))
                        if (done < total) TextButton(onClick = onCancelArchive) {
                            Text(stringResource(R.string.action_cancel))
                        }
                    }
                }
                state.batchExportResult?.let { result ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            stringResource(R.string.history_export_result, result.exported, result.skipped),
                            modifier = Modifier.weight(1f),
                        )
                        IconButton(onClick = onDismissExport) {
                            Icon(Lucide.X, stringResource(R.string.action_dismiss))
                        }
                    }
                }
                if (state.operationError) {
                    Text(stringResource(R.string.history_operation_failed), color = MaterialTheme.colorScheme.error)
                }
                val visibleTasks = state.audioImportQueue.tasks.filter {
                    it.status == AudioImportTaskStatus.QUEUED ||
                        it.status == AudioImportTaskStatus.RUNNING ||
                        it.status == AudioImportTaskStatus.FAILED
                }
                var showQueue by rememberSaveable { mutableStateOf(false) }
                LaunchedEffect(visibleTasks.isEmpty()) { if (visibleTasks.isEmpty()) showQueue = false }
                val taskCard: @Composable (AudioImportTask) -> Unit = { task ->
                    AudioImportTaskCard(
                        task = task,
                        onCancel = { onCancelAudioImportJob(task.jobId) },
                        onRetry = { onRetryAudioImportJob(task.jobId) },
                        onDismiss = { onDismissFailedImport(task.jobId) },
                        onConfigure = onConfigureRecognition,
                    )
                }

                if (visibleTasks.size == 1 && !showQueue) {
                    taskCard(visibleTasks.single())
                } else if (visibleTasks.isNotEmpty()) {
                    val queueTitle = stringResource(
                        R.string.library_import_queue, visibleTasks.size,
                        visibleTasks.count { it.status == AudioImportTaskStatus.FAILED },
                    )
                    TextButton(onClick = { showQueue = true }, modifier = Modifier.fillMaxWidth()) {
                        Text(queueTitle)
                    }
                    if (showQueue) {
                        SonaSnapSheet(onDismissRequest = { showQueue = false }, title = queueTitle) {
                            LazyColumn(modifier = Modifier.fillMaxWidth().weight(1f, fill = false)) {
                                items(visibleTasks, key = AudioImportTask::jobId) { taskCard(it) }
                            }
                        }
                    }
                }

                val legacyFailed = state.enqueueFailure?.let { AudioImportJobState.Failed(null, it) }
                    ?: (state.audioImport as? AudioImportJobState.Failed)
                if (legacyFailed != null && (legacyFailed.jobId == null || visibleTasks.none { it.jobId == legacyFailed.jobId })) {
                    Surface(
                        shape = RoundedCornerShape(18.dp),
                        color = MaterialTheme.colorScheme.errorContainer,
                        contentColor = MaterialTheme.colorScheme.onErrorContainer,
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(top = 6.dp),
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Icon(Lucide.TriangleAlert, contentDescription = null, modifier = Modifier.size(20.dp))
                            Text(
                                text = if (state.enqueueFailure != null) {
                                    stringResource(R.string.library_import_not_queued, state.notQueuedCount, stringResource(legacyFailed.reason.messageRes()))
                                } else stringResource(legacyFailed.reason.messageRes()),
                                style = MaterialTheme.typography.bodySmall,
                                modifier = Modifier.weight(1f),
                            )
                            if (legacyFailed.reason == AudioImportFailure.CONFIGURATION) {
                                TextButton(onClick = onConfigureRecognition) {
                                    Text(stringResource(R.string.action_configure))
                                }
                            }
                            IconButton(
                                onClick = { onDismissFailedImport(legacyFailed.jobId) },
                                modifier = Modifier.size(32.dp),
                            ) {
                                Icon(
                                    imageVector = Lucide.X,
                                    contentDescription = stringResource(R.string.action_close),
                                    modifier = Modifier.size(18.dp),
                                )
                            }
                        }
                    }
                }
            }

            // 3. Main List with Native Pull-to-Refresh
            PullToRefreshBox(
                isRefreshing = state.isRefreshing,
                onRefresh = onRefresh,
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f)
                    .imePadding(),
            ) {
                val listBackDensity = LocalDensity.current
                val listBackShiftMaxPx = with(listBackDensity) { 16.dp.toPx() }
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .nestedScroll(headerCollapseState.nestedScrollConnection)
                        .graphicsLayer {
                            val p = selectionBackProgress.value.coerceIn(0f, 1f)
                            if (p > 0.005f) {
                                val scale = 1f - (p * 0.03f)
                                val edgeSign = if (selectionBackEdge == BackEventCompat.EDGE_RIGHT) -1f else 1f
                                scaleX = scale
                                scaleY = scale
                                translationX = p * listBackShiftMaxPx * edgeSign
                            }
                        },
                ) {
                    when {
                        state.isInitialLoading -> LibraryLoading(modifier = Modifier.fillMaxSize())
                        state.items.isEmpty() && state.listError != null -> LibraryEmptyError(
                            onRetry = onRetry,
                            modifier = Modifier.fillMaxSize(),
                        )
                        state.items.isEmpty() -> LibraryEmpty(
                            hasActiveFilter = hasActiveFilter,
                            inTrash = state.query.scope == HistoryScope.Trash,
                            modifier = Modifier.fillMaxSize(),
                        )
                        else -> {
                            Column(modifier = Modifier.fillMaxSize()) {
                                if (state.listError != null) {
                                    LibraryInlineError(
                                        onRetry = onRetry,
                                        modifier = Modifier.padding(horizontal = 20.dp),
                                    )
                                }
                                val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
                                val density = LocalDensity.current
                                val imeVisible = WindowInsets.ime.getBottom(density) > 0
                                val haptic = LocalHapticFeedback.current
                                val dragCoroutineScope = rememberCoroutineScope()
                                val currentItems by rememberUpdatedState(state.items)
                                val currentSelectedIds by rememberUpdatedState(state.selectedIds)
                                val currentToggleSelection by rememberUpdatedState(onToggleSelection)
                                val edgeZonePx = with(density) { 56.dp.toPx() }
                                val maxAutoScrollStepPx = with(density) { 14.dp.toPx() }
                                val projectNamesById = remember(state.projects) {
                                    state.projects.associate { it.id to it.name }
                                }

                                LazyColumn(
                                    state = listState,
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .weight(1f)
                                        .pointerInput(listState) {
                                            fun findItemAtY(y: Float, snapToNearest: Boolean): Pair<Int, String>? {
                                                val layoutInfo = listState.layoutInfo
                                                val contentY = y + layoutInfo.viewportStartOffset
                                                val candidates = layoutInfo.visibleItemsInfo
                                                    .filter { it.index < currentItems.size }
                                                if (candidates.isEmpty()) return null
                                                val direct = candidates.firstOrNull {
                                                    contentY >= it.offset && contentY <= it.offset + it.size
                                                }
                                                val chosen = direct ?: if (!snapToNearest) {
                                                    null
                                                } else {
                                                    candidates.minByOrNull { info ->
                                                        when {
                                                            contentY < info.offset -> info.offset - contentY
                                                            contentY > info.offset + info.size -> contentY - (info.offset + info.size)
                                                            else -> 0f
                                                        }
                                                    }
                                                }
                                                return chosen?.let { info ->
                                                    currentItems.getOrNull(info.index)?.let { item ->
                                                        info.index to item.historyId
                                                    }
                                                }
                                            }

                                            awaitEachGesture {
                                                val down = awaitFirstDown(requireUnconsumed = false)
                                                if (currentItems.isEmpty()) return@awaitEachGesture

                                                val timedOut = withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) {
                                                    while (true) {
                                                        val event = awaitPointerEvent(PointerEventPass.Main)
                                                        val change = event.changes.firstOrNull { it.id == down.id }
                                                            ?: event.changes.firstOrNull()
                                                        if (change == null ||
                                                            change.changedToUpIgnoreConsumed() ||
                                                            change.isConsumed
                                                        ) {
                                                            return@withTimeoutOrNull false
                                                        }
                                                        if ((change.position - down.position).getDistance() >
                                                            viewConfiguration.touchSlop
                                                        ) {
                                                            return@withTimeoutOrNull false
                                                        }
                                                    }
                                                }
                                                if (timedOut != null) return@awaitEachGesture

                                                val hit = findItemAtY(down.position.y, snapToNearest = false)
                                                    ?: return@awaitEachGesture
                                                val (startIdx, startId) = hit
                                                val preSelectedIds = currentSelectedIds
                                                val localSelectedIds = currentSelectedIds.toMutableSet()
                                                val targetSelected = startId !in preSelectedIds
                                                var lastIndex = startIdx
                                                val visitedIndices = mutableSetOf<Int>()
                                                var dragPointerY = down.position.y

                                                fun updateRange(toIndex: Int) {
                                                    if (currentItems.isEmpty()) return
                                                    val clamped = toIndex.coerceIn(0, currentItems.lastIndex)
                                                    val rangeStart = minOf(startIdx, clamped)
                                                    val rangeEnd = maxOf(startIdx, clamped)
                                                    for (idx in rangeStart..rangeEnd) {
                                                        visitedIndices.add(idx)
                                                    }
                                                    for (idx in visitedIndices) {
                                                        val item = currentItems.getOrNull(idx) ?: continue
                                                        val id = item.historyId
                                                        val desired = if (idx in rangeStart..rangeEnd) {
                                                            targetSelected
                                                        } else {
                                                            id in preSelectedIds
                                                        }
                                                        if ((id in localSelectedIds) != desired) {
                                                            if (desired) localSelectedIds.add(id) else localSelectedIds.remove(id)
                                                            currentToggleSelection(id)
                                                        }
                                                    }
                                                }

                                                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                                                updateRange(startIdx)

                                                val autoScrollJob = dragCoroutineScope.launch {
                                                    while (true) {
                                                        delay(16L)
                                                        val viewportHeight = listState.layoutInfo.viewportSize.height.toFloat()
                                                        if (viewportHeight <= 0f || edgeZonePx <= 0f) continue
                                                        val scrollDelta = when {
                                                            dragPointerY < edgeZonePx && listState.canScrollBackward -> {
                                                                val factor = ((edgeZonePx - dragPointerY) / edgeZonePx)
                                                                    .coerceIn(0f, 1f)
                                                                -maxAutoScrollStepPx * factor
                                                            }
                                                            dragPointerY > viewportHeight - edgeZonePx &&
                                                                listState.canScrollForward -> {
                                                                val factor = ((dragPointerY - (viewportHeight - edgeZonePx)) /
                                                                    edgeZonePx).coerceIn(0f, 1f)
                                                                maxAutoScrollStepPx * factor
                                                            }
                                                            else -> 0f
                                                        }
                                                        if (scrollDelta != 0f) {
                                                            listState.scrollBy(scrollDelta)
                                                            findItemAtY(dragPointerY, snapToNearest = true)?.let { (idx, _) ->
                                                                if (idx != lastIndex) {
                                                                    updateRange(idx)
                                                                    lastIndex = idx
                                                                }
                                                            }
                                                        }
                                                    }
                                                }

                                                try {
                                                    while (true) {
                                                        val event = awaitPointerEvent(PointerEventPass.Initial)
                                                        event.changes.forEach { it.consume() }
                                                        val tracked = event.changes.firstOrNull { it.id == down.id }
                                                            ?: event.changes.firstOrNull()
                                                        if (tracked == null || !tracked.pressed) {
                                                            break
                                                        }
                                                        dragPointerY = tracked.position.y
                                                        findItemAtY(tracked.position.y, snapToNearest = true)?.let { (idx, _) ->
                                                            if (idx != lastIndex) {
                                                                updateRange(idx)
                                                                lastIndex = idx
                                                            }
                                                        }
                                                    }
                                                } finally {
                                                    autoScrollJob.cancel()
                                                }
                                            }
                                        },
                                    verticalArrangement = Arrangement.spacedBy(10.dp),
                                    contentPadding = PaddingValues(
                                        start = 20.dp,
                                        end = 20.dp,
                                        top = 8.dp,
                                        bottom = if (imeVisible) {
                                            16.dp
                                        } else {
                                            maxOf(navBarBottom + 16.dp, extraBottomPadding + 12.dp)
                                        },
                                    ),
                                ) {
                                    items(
                                        state.items,
                                        key = HistoryItem::historyId,
                                        contentType = { "history_item" },
                                    ) { item ->
                                        val projectName = item.projectId?.let(projectNamesById::get)
                                        SwipeableLibraryItemRow(
                                            item = item,
                                            projectName = projectName,
                                            inTrash = state.query.scope == HistoryScope.Trash,
                                            selected = item.historyId in state.selectedIds,
                                            selectionActive = state.selectedIds.isNotEmpty(),
                                            operationInProgress = state.operationInProgress,
                                            onClick = {
                                                if (state.selectedIds.isEmpty()) {
                                                    onOpenItem(item.historyId)
                                                } else {
                                                    onToggleSelection(item.historyId)
                                                }
                                            },
                                            onLongClick = { onToggleSelection(item.historyId) },
                                            onSwipeAction = {
                                                if (state.query.scope == HistoryScope.Trash) {
                                                    onRestoreItem(item.historyId)
                                                } else {
                                                    onTrashItem(item.historyId)
                                                }
                                            },
                                            modifier = Modifier.animateItem(),
                                        )
                                    }
                                    if (state.isLoadingMore) {
                                        item(key = "library-loading-more", contentType = "loading_more") {
                                            Box(
                                                modifier = Modifier
                                                    .fillMaxWidth()
                                                    .padding(20.dp),
                                                contentAlignment = Alignment.Center,
                                            ) {
                                                CircularProgressIndicator(modifier = Modifier.size(24.dp))
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
internal fun AudioImportTaskCard(
    task: AudioImportTask,
    onRetry: () -> Unit,
    onCancel: () -> Unit,
    onDismiss: () -> Unit,
    onConfigure: () -> Unit,
) {
    val isFailed = task.status == AudioImportTaskStatus.FAILED
    Surface(
        shape = RoundedCornerShape(18.dp),
        color = if (isFailed) {
            MaterialTheme.colorScheme.errorContainer
        } else {
            MaterialTheme.colorScheme.secondaryContainer
        },
        contentColor = if (isFailed) {
            MaterialTheme.colorScheme.onErrorContainer
        } else {
            MaterialTheme.colorScheme.onSecondaryContainer
        },
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = 6.dp),
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(
                    imageVector = if (isFailed) Lucide.TriangleAlert else Lucide.FileAudio,
                    contentDescription = null,
                    modifier = Modifier.size(20.dp),
                )
                Spacer(Modifier.width(10.dp))
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = task.displayName ?: stringResource(R.string.home_status_processing),
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = if (isFailed) {
                            stringResource(task.failure?.messageRes() ?: R.string.audio_import_notification_failed)
                        } else {
                            stringResource(task.stage.labelRes())
                        },
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                if (isFailed) {
                    if (task.canRetryManually) {
                        IconButton(onClick = onRetry, modifier = Modifier.size(36.dp)) {
                            Icon(Lucide.RotateCcw, contentDescription = stringResource(R.string.action_retry))
                        }
                    }
                    if (task.failure == AudioImportFailure.CONFIGURATION) {
                        TextButton(onClick = onConfigure) {
                            Text(stringResource(R.string.action_configure))
                        }
                    }
                    IconButton(onClick = onDismiss, modifier = Modifier.size(32.dp)) {
                        Icon(
                            imageVector = Lucide.X,
                            contentDescription = stringResource(R.string.action_close),
                            modifier = Modifier.size(18.dp),
                        )
                    }
                } else {
                    IconButton(onClick = onCancel, modifier = Modifier.size(32.dp)) {
                        Icon(
                            imageVector = Lucide.X,
                            contentDescription = stringResource(R.string.library_import_cancel),
                            modifier = Modifier.size(18.dp),
                        )
                    }
                }
            }
            if (!isFailed) {
                val progress = task.progressPercent
                if (progress != null) {
                    LinearProgressIndicator(
                        progress = { (progress / 100f).coerceIn(0f, 1f) },
                        modifier = Modifier.fillMaxWidth(),
                    )
                } else {
                    LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                }
            }
        }
    }
}

@Composable
internal fun LibraryLoading(modifier: Modifier = Modifier) {
    Box(modifier = modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            CircularProgressIndicator()
            Spacer(Modifier.height(12.dp))
            Text(
                text = stringResource(R.string.library_loading),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun LibraryEmpty(
    hasActiveFilter: Boolean,
    inTrash: Boolean,
    modifier: Modifier = Modifier,
) {
    val icon = when {
        hasActiveFilter -> Lucide.SearchX
        inTrash -> Lucide.Trash2
        else -> Lucide.FolderOpen
    }
    val backdropShape = when {
        hasActiveFilter -> SonaEmptyBackdropShape.SQUIRCLE
        inTrash -> SonaEmptyBackdropShape.CIRCLE
        else -> SonaEmptyBackdropShape.COOKIE_9
    }
    val titleRes = when {
        hasActiveFilter -> R.string.library_empty_search_title
        inTrash -> R.string.library_empty_trash_title
        else -> R.string.library_empty
    }
    val subtitleRes = when {
        hasActiveFilter -> R.string.library_empty_search_subtitle
        inTrash -> R.string.library_empty_trash_subtitle
        else -> R.string.library_empty_subtitle
    }
    SonaEmptyState(
        icon = icon,
        title = stringResource(titleRes),
        description = stringResource(subtitleRes),
        backdropShape = backdropShape,
        modifier = modifier,
    )
}

@Composable
private fun LibraryEmptyError(
    onRetry: () -> Unit,
    modifier: Modifier = Modifier,
) {
    SonaEmptyState(
        icon = Lucide.CircleAlert,
        title = stringResource(R.string.library_load_failed),
        isError = true,
        backdropShape = SonaEmptyBackdropShape.SQUIRCLE,
        modifier = modifier,
        action = {
            FilledTonalButton(onClick = onRetry) {
                Text(stringResource(R.string.action_retry))
            }
        },
    )
}

@Composable
private fun LibraryInlineError(
    onRetry: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        shape = RoundedCornerShape(16.dp),
        color = MaterialTheme.colorScheme.errorContainer,
        contentColor = MaterialTheme.colorScheme.onErrorContainer,
        modifier = modifier
            .fillMaxWidth()
            .padding(vertical = 8.dp),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(R.string.library_load_failed),
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.Medium,
                modifier = Modifier.weight(1f),
            )
            TextButton(onClick = onRetry) {
                Text(stringResource(R.string.action_retry))
            }
        }
    }
}

private fun AudioImportStage.labelRes(): Int = when (this) {
    AudioImportStage.QUEUED -> R.string.library_import_queued
    AudioImportStage.STAGING -> R.string.library_import_staging
    AudioImportStage.TRANSCODING -> R.string.library_import_transcoding
    AudioImportStage.TRANSCRIBING -> R.string.library_import_transcribing
    AudioImportStage.SAVING -> R.string.library_import_saving
}

private val cachedLibraryDateFormats = ThreadLocal<Pair<String, DateFormat>>()

internal fun formatLibraryTimestamp(
    timestampEpochMillis: Long,
    locale: Locale = Locale.getDefault(),
    timeZone: TimeZone = TimeZone.getDefault(),
): String {
    val cacheKey = "${locale.toLanguageTag()}|${timeZone.id}"
    val cached = cachedLibraryDateFormats.get()
    val formatter = if (cached != null && cached.first == cacheKey) {
        cached.second
    } else {
        DateFormat.getDateTimeInstance(
            DateFormat.MEDIUM,
            DateFormat.SHORT,
            locale,
        ).apply {
            this.timeZone = timeZone
        }.also { created ->
            cachedLibraryDateFormats.set(cacheKey to created)
        }
    }
    return formatter.format(Date(timestampEpochMillis.coerceAtLeast(0)))
}
