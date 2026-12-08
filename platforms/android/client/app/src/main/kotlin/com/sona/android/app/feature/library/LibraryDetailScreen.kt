package com.sona.android.app.feature.library

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.PredictiveBackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContract
import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.sona.android.app.R
import com.sona.android.app.feature.settings.AppLanguage
import com.sona.android.app.navigation.NavMotionDirection
import com.sona.android.app.navigation.SonaNavMotion
import com.sona.android.app.navigation.predictiveBackCardLayer
import com.sona.android.app.navigation.sonaDirectionalPaneTransition
import com.sona.android.app.ui.component.SonaBackButton
import com.sona.android.app.ui.component.SonaTopAppBar
import com.sona.android.app.ui.liquid.LiquidChip
import com.sona.android.app.ui.liquid.LiquidSegmentedControl
import com.sona.android.application.data.TranscriptExportFormat
import com.sona.android.application.data.TranscriptExportMode
import com.sona.android.application.library.HistoryItem
import com.sona.android.application.library.HistoryItemStatus
import com.sona.android.application.library.ProjectRecord
import com.sona.android.application.library.TranscriptSnapshot
import com.sona.android.application.library.TranscriptSnapshotDetail
import com.sona.android.application.media.AudioPlaybackState
import com.sona.android.application.recording.CloudTranscriptionFailure
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

private enum class DetailWorkspaceTab {
    TRANSCRIPT,
    AI_SUMMARY,
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class, ExperimentalLayoutApi::class)
@Composable
internal fun LibraryDetailScreen(
    historyId: String,
    item: HistoryItem?,
    detail: LibraryDetailUiState,
    cloudTranscription: CloudTranscriptionUiState,
    retranscribeInProgress: Boolean = false,
    projects: List<ProjectRecord>,
    snapshots: List<TranscriptSnapshot>,
    snapshotDetail: TranscriptSnapshotDetail?,
    operationInProgress: Boolean,
    operationError: Boolean,
    onRetry: () -> Unit,
    onTranscribeWithCloud: (HistoryItem) -> Unit,
    onTranscribeWithCurrentEngine: (HistoryItem) -> Unit,
    onUpdateTitle: (String) -> Unit,
    onUpdateProject: (String?) -> Unit,
    onCreateProject: (String) -> Unit,
    onLoadSnapshot: (String) -> Unit,
    onCloseSnapshot: () -> Unit,
    onExportTranscript: (String, TranscriptExportFormat, TranscriptExportMode) -> Unit,
    playbackHistoryId: String?,
    playbackFlow: Flow<AudioPlaybackState>,
    editor: TranscriptEditorUiState,
    llm: LibraryLlmUiState = LibraryLlmUiState(),
    onSummarize: () -> Unit = {},
    onTranslate: (String, String?) -> Unit = { _, _ -> },
    onPolish: () -> Unit = {},
    onCancelLlm: () -> Unit = {},
    onRetryLlm: () -> Unit = {},
    aiWorkspaceOptionsActions: AiWorkspaceOptionsActions = AiWorkspaceOptionsActions(),
    onConfigureLlm: () -> Unit = {},
    onClearLlmConfigurationPrompt: () -> Unit = {},
    appLanguage: AppLanguage = AppLanguage.SYSTEM,
    exitRequestToken: Int,
    onExitRequestConsumed: () -> Unit = {},
    onExitCancelled: () -> Unit = {},
    onNavigateBack: () -> Unit,
    onTogglePlayback: () -> Unit,
    onSeekPlayback: (Long) -> Unit,
    onSkipPlayback: (Long) -> Unit,
    onSetPlaybackSpeed: (Float) -> Unit,
    onPausePlayback: () -> Unit,
    onReleasePlayback: () -> Unit,
    onStartEditing: (String?) -> Unit,
    onEditSegment: (String?) -> Unit,
    onUpdateText: (String, String) -> Unit,
    onUpdateTranslation: (String, String) -> Unit,
    onDeleteSegment: (String) -> Unit,
    onMergeSegment: (String) -> Unit,
    onSplitSegment: (String, String, String, String?, String?) -> Unit,
    onUndoEdit: () -> Unit,
    onRedoEdit: () -> Unit,
    onSaveEdit: () -> Unit,
    onDiscardEdit: () -> Unit,
    onFlushEdit: () -> Unit,
    extraBottomPadding: Dp = 0.dp,
) {
    val resolvedDetail = detail.forHistory(historyId)
    val fallbackTitle = stringResource(R.string.library_detail_heading)

    var selectedTab by rememberSaveable { mutableStateOf(DetailWorkspaceTab.TRANSCRIPT) }
    var moreActionsSheetVisible by rememberSaveable { mutableStateOf(false) }
    var projectSheetVisible by rememberSaveable { mutableStateOf(false) }
    var snapshotsSheetVisible by rememberSaveable { mutableStateOf(false) }
    var titleEditorVisible by rememberSaveable { mutableStateOf(false) }
    var titleInput by rememberSaveable(
        item?.historyId,
        item?.title,
    ) { mutableStateOf(item?.title.orEmpty()) }
    var projectCreatorVisible by rememberSaveable { mutableStateOf(false) }
    var projectNameInput by rememberSaveable { mutableStateOf("") }
    var exportSheetVisible by rememberSaveable { mutableStateOf(false) }
    var exportFormat by rememberSaveable { mutableStateOf(TranscriptExportFormat.TXT) }
    var exportMode by rememberSaveable { mutableStateOf(TranscriptExportMode.ORIGINAL) }
    var pendingExport by remember {
        mutableStateOf<Pair<TranscriptExportFormat, TranscriptExportMode>?>(null)
    }
    var exitPending by rememberSaveable { mutableStateOf(false) }

    val isEditingThis = editor.active && editor.historyId == historyId

    val requestExit = {
        if (editor.dirty) exitPending = true else onNavigateBack()
    }
    val detailCoroutineScope = rememberCoroutineScope()
    val dirtyBackProgress = remember { Animatable(0f) }
    var dirtyBackEdge by remember { mutableIntStateOf(0) }
    val resetDirtyBack = {
        detailCoroutineScope.launch {
            dirtyBackProgress.animateTo(
                targetValue = 0f,
                animationSpec = SonaNavMotion.predictiveBackCancelSpringSpec(),
            )
        }
    }
    PredictiveBackHandler(enabled = editor.dirty) { progress ->
        try {
            progress.collect { backEvent ->
                dirtyBackEdge = backEvent.swipeEdge
                dirtyBackProgress.snapTo(backEvent.progress)
            }
            resetDirtyBack()
            requestExit()
        } catch (_: CancellationException) {
            resetDirtyBack()
        }
    }

    LaunchedEffect(exitRequestToken) {
        if (exitRequestToken > 0) {
            requestExit()
            onExitRequestConsumed()
        }
    }
    LaunchedEffect(editor.active, exitPending) {
        if (exitPending && !editor.active) {
            exitPending = false
            onNavigateBack()
        }
    }
    LaunchedEffect(isEditingThis) {
        if (isEditingThis) {
            selectedTab = DetailWorkspaceTab.TRANSCRIPT
        }
    }

    val lifecycleOwner = LocalLifecycleOwner.current
    val currentOnPausePlayback by rememberUpdatedState(onPausePlayback)
    val currentOnReleasePlayback by rememberUpdatedState(onReleasePlayback)
    val currentOnFlushEdit by rememberUpdatedState(onFlushEdit)
    DisposableEffect(lifecycleOwner, historyId) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP) {
                currentOnPausePlayback()
                currentOnFlushEdit()
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
            currentOnReleasePlayback()
            currentOnFlushEdit()
        }
    }

    // Segment Editor Bottom Sheet
    if (isEditingThis && editor.editingSegmentId != null && resolvedDetail is LibraryDetailUiState.Ready) {
        val segments = editor.draftSegments
        val targetSegment = segments.firstOrNull { it.id == editor.editingSegmentId }
        if (targetSegment != null) {
            TranscriptEditorSheet(
                segment = targetSegment,
                hasNext = segments.lastOrNull()?.id != targetSegment.id,
                onUpdateText = { onUpdateText(targetSegment.id, it) },
                onUpdateTranslation = { onUpdateTranslation(targetSegment.id, it) },
                onDelete = { onDeleteSegment(targetSegment.id) },
                onMerge = { onMergeSegment(targetSegment.id) },
                onSplit = { left, right, leftTranslation, rightTranslation ->
                    onSplitSegment(targetSegment.id, left, right, leftTranslation, rightTranslation)
                },
                onDismiss = { onEditSegment(null) },
            )
        }
    }

    if (exitPending) {
        DetailUnsavedChangesDialog(
            editor = editor,
            onSave = onSaveEdit,
            onDiscard = {
                onDiscardEdit()
                exitPending = false
                onNavigateBack()
            },
            onCancel = {
                exitPending = false
                onExitCancelled()
            },
        )
    }

    val exportLauncher = rememberLauncherForActivityResult(
        object : ActivityResultContract<Pair<String, String>, Uri?>() {
            override fun createIntent(context: Context, input: Pair<String, String>): Intent =
                Intent(Intent.ACTION_CREATE_DOCUMENT)
                    .addCategory(Intent.CATEGORY_OPENABLE)
                    .setType(input.first)
                    .putExtra(Intent.EXTRA_TITLE, input.second)

            override fun parseResult(resultCode: Int, intent: Intent?): Uri? =
                if (resultCode == Activity.RESULT_OK) intent?.data else null
        },
    ) { uri ->
        val selection = pendingExport
        pendingExport = null
        if (uri != null && selection != null) {
            onExportTranscript(uri.toString(), selection.first, selection.second)
        }
    }

    if (moreActionsSheetVisible) {
        DetailMoreActionsSheet(
            item = item,
            isTranscriptReady = resolvedDetail is LibraryDetailUiState.Ready,
            operationInProgress = operationInProgress,
            editorDirty = editor.dirty,
            cloudRunning = cloudTranscription is CloudTranscriptionUiState.Running,
            retranscribeRunning = retranscribeInProgress,
            onEditTitle = {
                titleInput = item?.title.orEmpty()
                titleEditorVisible = true
            },
            onExport = { exportSheetVisible = true },
            onOpenProjects = { projectSheetVisible = true },
            onOpenSnapshots = { snapshotsSheetVisible = true },
            onRetranscribeCurrent = { item?.let(onTranscribeWithCurrentEngine) },
            onCloudTranscribe = { item?.let(onTranscribeWithCloud) },
            onDismiss = { moreActionsSheetVisible = false },
        )
    }

    if (titleEditorVisible) {
        DetailTitleFormSheet(
            value = titleInput,
            onValueChange = { titleInput = it },
            confirmEnabled = titleInput.isNotBlank() && !operationInProgress,
            onConfirm = {
                onUpdateTitle(titleInput.trim())
                titleEditorVisible = false
            },
            onDismiss = {
                titleInput = item?.title.orEmpty()
                titleEditorVisible = false
            },
        )
    }

    if (projectCreatorVisible) {
        DetailCreateProjectFormSheet(
            value = projectNameInput,
            onValueChange = { projectNameInput = it },
            confirmEnabled = projectNameInput.isNotBlank() && !operationInProgress,
            onConfirm = {
                onCreateProject(projectNameInput.trim())
                projectNameInput = ""
                projectCreatorVisible = false
            },
            onDismiss = {
                projectNameInput = ""
                projectCreatorVisible = false
            },
        )
    }

    if (projectSheetVisible && item != null) {
        DetailProjectPickerSheet(
            selectedProjectId = item.projectId,
            projects = projects,
            enabled = !operationInProgress,
            onSelectProject = onUpdateProject,
            onCreateProject = {
                projectSheetVisible = false
                projectNameInput = ""
                projectCreatorVisible = true
            },
            onDismiss = { projectSheetVisible = false },
        )
    }

    if (snapshotsSheetVisible) {
        DetailSnapshotsSheet(
            snapshots = snapshots,
            onSelectSnapshot = { snapshotId -> onLoadSnapshot(snapshotId) },
            onDismiss = { snapshotsSheetVisible = false },
        )
    }

    if (exportSheetVisible) {
        DetailExportSheet(
            format = exportFormat,
            mode = exportMode,
            enabled = resolvedDetail is LibraryDetailUiState.Ready && !operationInProgress,
            onFormatChanged = { exportFormat = it },
            onModeChanged = { exportMode = it },
            onDismiss = { exportSheetVisible = false },
            onExport = {
                pendingExport = exportFormat to exportMode
                exportLauncher.launch(
                    transcriptExportMimeType(exportFormat) to transcriptFileName(item?.title, exportFormat),
                )
            },
        )
    }

    if (llm.needsConfiguration) {
        DetailLlmNotConfiguredDialog(
            onConfigure = {
                onClearLlmConfigurationPrompt()
                onConfigureLlm()
            },
            onCancel = onClearLlmConfigurationPrompt,
        )
    }

    snapshotDetail?.takeIf { it.metadata.historyId == historyId }?.let { snapshot ->
        DetailSnapshotPreviewSheet(
            snapshot = snapshot,
            onDismiss = onCloseSnapshot,
        )
    }

    val backdropColor = MaterialTheme.colorScheme.surfaceContainerLowest
    val defaultBackgroundColor = MaterialTheme.colorScheme.background
    Box(
        modifier = Modifier
            .fillMaxSize()
            .drawBehind {
                val p = SonaNavMotion.dampedRubberBandProgress(dirtyBackProgress.value)
                drawRect(if (p > 0.002f) backdropColor else defaultBackgroundColor)
            },
        contentAlignment = Alignment.TopCenter,
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .predictiveBackCardLayer(
                    progressProvider = {
                        SonaNavMotion.dampedRubberBandProgress(dirtyBackProgress.value)
                    },
                    swipeEdgeProvider = { dirtyBackEdge },
                    maxScaleLoss = SonaNavMotion.DIRTY_BACK_MAX_SCALE_LOSS,
                    maxShiftX = SonaNavMotion.DIRTY_BACK_MAX_SHIFT_DP.dp,
                    maxDropY = SonaNavMotion.DIRTY_BACK_MAX_DROP_DP.dp,
                    maxCornerRadius = 24.dp,
                )
                .background(MaterialTheme.colorScheme.background),
            contentAlignment = Alignment.TopCenter,
        ) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .widthIn(max = 840.dp),
            ) {
                Column(modifier = Modifier.fillMaxSize()) {
                    // 1. Top App Bar
                    SonaTopAppBar(
                        navigationIcon = {
                            SonaBackButton(onClick = requestExit)
                        },
                        title = {
                            Column(
                                modifier = Modifier
                                    .clickable(enabled = item != null && !operationInProgress) {
                                        titleInput = item?.title.orEmpty()
                                        titleEditorVisible = true
                                    }
                                    .padding(horizontal = 4.dp),
                            ) {
                                Text(
                                    text = item?.title?.ifBlank { fallbackTitle } ?: fallbackTitle,
                                    style = MaterialTheme.typography.titleMedium,
                                    fontWeight = FontWeight.SemiBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                item?.let {
                                    Text(
                                        text = "${formatLibraryTimestamp(it.timestampEpochMillis)} · ${
                                            formatMediaTime(it.durationMillis)
                                        }",
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                            }
                        },
                        actions = {
                            if (resolvedDetail is LibraryDetailUiState.Ready && item != null &&
                                item.status == HistoryItemStatus.COMPLETE && item.deletedAtEpochMillis == null
                            ) {
                                IconButton(
                                    enabled = !isEditingThis || !editor.saving,
                                    onClick = {
                                        if (!isEditingThis) {
                                            selectedTab = DetailWorkspaceTab.TRANSCRIPT
                                            onStartEditing(null)
                                        } else if (!editor.dirty) {
                                            onDiscardEdit()
                                        } else {
                                            onSaveEdit()
                                        }
                                    },
                                ) {
                                    Icon(
                                        imageVector = if (isEditingThis) Icons.Rounded.Check else Icons.Rounded.Edit,
                                        contentDescription = stringResource(R.string.transcript_edit),
                                        tint = if (isEditingThis) {
                                            MaterialTheme.colorScheme.primary
                                        } else {
                                            MaterialTheme.colorScheme.onSurfaceVariant
                                        },
                                    )
                                }
                            }

                            IconButton(onClick = { moreActionsSheetVisible = true }) {
                                Icon(
                                    imageVector = Icons.Rounded.MoreVert,
                                    contentDescription = stringResource(R.string.action_more_options),
                                )
                            }
                        },
                    )

                    // 2. Fluid Segmented Workspace Switcher + Metadata Chips
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        if (!isEditingThis) {
                            LiquidSegmentedControl(
                                items = DetailWorkspaceTab.entries,
                                selectedItem = selectedTab,
                                onItemSelected = { selectedTab = it },
                                labelProvider = { tab ->
                                    stringResource(
                                        when (tab) {
                                            DetailWorkspaceTab.TRANSCRIPT -> R.string.detail_tab_transcript
                                            DetailWorkspaceTab.AI_SUMMARY -> R.string.detail_tab_ai
                                        },
                                    )
                                },
                            )
                        }

                        if (item != null && item.projectId != null) {
                            val assignedProject = projects.firstOrNull { it.id == item.projectId }
                            if (assignedProject != null) {
                                LiquidChip(
                                    label = assignedProject.name,
                                    selected = true,
                                    onClick = { projectSheetVisible = true },
                                    role = Role.Button,
                                )
                            }
                        }

                        if (item?.status == HistoryItemStatus.DRAFT) {
                            Surface(
                                shape = RoundedCornerShape(14.dp),
                                color = MaterialTheme.colorScheme.tertiaryContainer,
                                contentColor = MaterialTheme.colorScheme.onTertiaryContainer,
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                Text(
                                    text = stringResource(R.string.library_draft_notice),
                                    style = MaterialTheme.typography.bodySmall,
                                    modifier = Modifier.padding(horizontal = 14.dp, vertical = 8.dp),
                                )
                            }
                        }

                        CloudTranscriptionStatus(historyId = historyId, state = cloudTranscription)

                        if (operationError) {
                            Text(
                                text = stringResource(R.string.history_operation_failed),
                                color = MaterialTheme.colorScheme.error,
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                    }

                    // 3. Main Content Area
                    val hasAudioPlayer = item?.audioAvailable == true || playbackHistoryId == historyId
                    val navBarBottom =
                        WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
                    val baseBottomInset = if (extraBottomPadding > 0.dp) extraBottomPadding else navBarBottom
                    val contentBottomPadding = when {
                        isEditingThis -> (if (hasAudioPlayer) 148.dp else 92.dp) + baseBottomInset
                        hasAudioPlayer -> 136.dp + baseBottomInset
                        else -> baseBottomInset
                    }
                    val playbackPositionFlow = remember(historyId, playbackFlow) {
                        playbackFlow
                            .map { state -> if (state.historyId == historyId) state.positionMillis else null }
                            .distinctUntilChanged()
                    }
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f)
                            .padding(horizontal = 12.dp),
                    ) {
                        val activeWorkspaceTab =
                            if (selectedTab == DetailWorkspaceTab.AI_SUMMARY && !isEditingThis) {
                                DetailWorkspaceTab.AI_SUMMARY
                            } else {
                                DetailWorkspaceTab.TRANSCRIPT
                            }
                        val isRtl = LocalLayoutDirection.current == LayoutDirection.Rtl
                        AnimatedContent(
                            targetState = activeWorkspaceTab,
                            transitionSpec = {
                                val direction = when {
                                    targetState.ordinal > initialState.ordinal -> NavMotionDirection.FORWARD
                                    targetState.ordinal < initialState.ordinal -> NavMotionDirection.BACKWARD
                                    else -> NavMotionDirection.NONE
                                }
                                sonaDirectionalPaneTransition(direction, isRtl = isRtl)
                            },
                            label = "detailWorkspaceTab",
                            modifier = Modifier.fillMaxSize(),
                        ) { tab ->
                            if (tab == DetailWorkspaceTab.AI_SUMMARY) {
                                val hasSegments = when (val currentDetail = resolvedDetail) {
                                    is LibraryDetailUiState.Ready -> currentDetail.segments.isNotEmpty()
                                    else -> false
                                }
                                AiWorkspacePane(
                                    llm = llm,
                                    hasSegments = hasSegments,
                                    editorDirty = editor.dirty,
                                    appLanguage = appLanguage,
                                    onSummarize = onSummarize,
                                    onTranslate = onTranslate,
                                    onPolish = onPolish,
                                    onCancelLlm = onCancelLlm,
                                    onRetryLlm = onRetryLlm,
                                    optionsActions = aiWorkspaceOptionsActions,
                                    modifier = Modifier.padding(horizontal = 4.dp),
                                    extraBottomPadding = contentBottomPadding,
                                )
                            } else {
                                when (resolvedDetail) {
                                    is LibraryDetailUiState.Loading -> LibraryLoading(modifier = Modifier.fillMaxSize())
                                    is LibraryDetailUiState.Failed -> LibraryTranscriptError(
                                        onRetry = onRetry,
                                        modifier = Modifier.fillMaxSize(),
                                    )

                                    is LibraryDetailUiState.Ready -> TranscriptStream(
                                        segments = if (editor.historyId == historyId) editor.draftSegments else resolvedDetail.segments,
                                        editor = editor.takeIf { it.historyId == historyId },
                                        playbackPositionFlow = playbackPositionFlow,
                                        onSeek = onSeekPlayback,
                                        onEditSegment = onEditSegment,
                                        modifier = Modifier.fillMaxSize(),
                                        extraBottomPadding = contentBottomPadding,
                                    )

                                    LibraryDetailUiState.None -> Unit
                                }
                            }
                        }
                    }
                }

                // 4. Floating Bottom Docked Workspace Bar (No column height reflow on enter/mode switch)
                val hasAudioPlayer = item?.audioAvailable == true || playbackHistoryId == historyId
                val isPlaybackReady = playbackHistoryId == historyId
                DetailBottomWorkspaceBar(
                    isEditingThis = isEditingThis,
                    hasAudioPlayer = hasAudioPlayer,
                    playbackFlow = playbackFlow,
                    editor = editor,
                    extraBottomPadding = extraBottomPadding,
                    onTogglePlayback = onTogglePlayback,
                    onSeekPlayback = onSeekPlayback,
                    onSkipPlayback = onSkipPlayback,
                    onSetPlaybackSpeed = onSetPlaybackSpeed,
                    onUndoEdit = onUndoEdit,
                    onRedoEdit = onRedoEdit,
                    onSaveEdit = onSaveEdit,
                    onDiscardEdit = onDiscardEdit,
                    modifier = Modifier.align(Alignment.BottomCenter),
                    fallbackDurationMillis = item?.durationMillis ?: 0L,
                    isPlaybackReady = isPlaybackReady,
                )
            }
        }
    }
}

internal fun transcriptFileName(title: String?, format: TranscriptExportFormat): String {
    val sanitized = title.orEmpty()
        .trim()
        .replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_")
        .replace(Regex("\\s+"), " ")
        .trim('.', ' ')
        .take(120)
    val stem = sanitized.ifBlank { "sona-transcript" }
    val extension = when (format) {
        TranscriptExportFormat.JSON -> "json"
        TranscriptExportFormat.TXT -> "txt"
        TranscriptExportFormat.SRT -> "srt"
        TranscriptExportFormat.VTT -> "vtt"
        TranscriptExportFormat.MARKDOWN -> "md"
    }
    return "$stem.$extension"
}

internal fun transcriptExportMimeType(format: TranscriptExportFormat): String = when (format) {
    TranscriptExportFormat.JSON -> "application/json"
    TranscriptExportFormat.TXT -> "text/plain"
    TranscriptExportFormat.SRT -> "application/x-subrip"
    TranscriptExportFormat.VTT -> "text/vtt"
    TranscriptExportFormat.MARKDOWN -> "text/markdown"
}

@Composable
private fun CloudTranscriptionStatus(
    historyId: String,
    state: CloudTranscriptionUiState,
) {
    val message = when (state) {
        CloudTranscriptionUiState.Idle -> null
        is CloudTranscriptionUiState.Running ->
            state.takeIf { it.historyId == historyId }?.let {
                CloudTranscriptionMessage(R.string.cloud_transcription_running, isError = false)
            }

        is CloudTranscriptionUiState.Completed ->
            state.takeIf { it.historyId == historyId }?.let {
                CloudTranscriptionMessage(R.string.cloud_transcription_completed, isError = false)
            }

        is CloudTranscriptionUiState.Failed ->
            state.takeIf { it.historyId == historyId }?.let {
                CloudTranscriptionMessage(it.reason.messageRes, isError = true)
            }
    } ?: return

    Surface(
        shape = RoundedCornerShape(14.dp),
        color = if (message.isError) {
            MaterialTheme.colorScheme.errorContainer
        } else {
            MaterialTheme.colorScheme.secondaryContainer
        },
        contentColor = if (message.isError) {
            MaterialTheme.colorScheme.onErrorContainer
        } else {
            MaterialTheme.colorScheme.onSecondaryContainer
        },
        modifier = Modifier.fillMaxWidth(),
    ) {
        Text(
            text = stringResource(message.textRes),
            style = MaterialTheme.typography.bodyMedium,
            modifier = Modifier.padding(horizontal = 14.dp, vertical = 8.dp),
        )
    }
}

private data class CloudTranscriptionMessage(
    @param:StringRes val textRes: Int,
    val isError: Boolean,
)

@get:StringRes
private val CloudTranscriptionFailure.messageRes: Int
    get() = when (this) {
        CloudTranscriptionFailure.MISSING_CREDENTIAL ->
            R.string.cloud_transcription_missing_credential

        CloudTranscriptionFailure.MISSING_AUDIO -> R.string.cloud_transcription_missing_audio
        CloudTranscriptionFailure.TRANSCRIPTION_FAILED -> R.string.cloud_transcription_failed
        CloudTranscriptionFailure.EMPTY_TRANSCRIPT -> R.string.cloud_transcription_empty
        CloudTranscriptionFailure.PERSISTENCE_FAILED ->
            R.string.cloud_transcription_persist_failed
    }

internal fun LibraryDetailUiState.forHistory(historyId: String): LibraryDetailUiState =
    when (this) {
        is LibraryDetailUiState.Ready -> if (this.historyId == historyId) {
            this
        } else {
            LibraryDetailUiState.Loading(historyId)
        }

        is LibraryDetailUiState.Failed -> if (this.historyId == historyId) {
            this
        } else {
            LibraryDetailUiState.Loading(historyId)
        }

        is LibraryDetailUiState.Loading -> if (this.historyId == historyId) {
            this
        } else {
            LibraryDetailUiState.Loading(historyId)
        }

        LibraryDetailUiState.None -> LibraryDetailUiState.Loading(historyId)
    }

@Composable
private fun LibraryTranscriptError(
    onRetry: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier = modifier
            .fillMaxWidth()
            .padding(32.dp),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = stringResource(R.string.library_transcript_load_failed),
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodyLarge,
                fontWeight = FontWeight.Medium,
            )
            FilledTonalButton(onClick = onRetry) {
                Text(stringResource(R.string.action_retry))
            }
        }
    }
}
