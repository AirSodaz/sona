package com.sona.android.app.feature.library

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.PredictiveBackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContract
import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.TextFields
import androidx.compose.material.icons.rounded.Translate
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.sona.android.app.R
import com.sona.android.app.feature.settings.AppLanguage
import com.sona.android.app.feature.settings.labelRes
import com.sona.android.app.navigation.NavMotionDirection
import com.sona.android.app.navigation.SonaNavMotion
import com.sona.android.app.navigation.predictiveBackCardLayer
import com.sona.android.app.navigation.sonaDirectionalPaneTransition
import com.sona.android.app.ui.component.SonaBackButton
import com.sona.android.app.ui.component.SonaTopAppBar
import com.sona.android.app.ui.liquid.LiquidChip
import com.sona.android.app.ui.liquid.LiquidSegmentedControl
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.application.data.TranscriptExportFormat
import com.sona.android.application.data.TranscriptExportMode
import com.sona.android.application.data.transcriptFileName
import com.sona.android.application.library.HistoryItem
import com.sona.android.application.library.HistoryItemStatus
import com.sona.android.application.library.ProjectFields
import com.sona.android.application.library.ProjectRecord
import com.sona.android.application.library.TranscriptSnapshot
import com.sona.android.application.media.AudioPlaybackState
import com.sona.android.application.recording.AudioImportTask
import com.sona.android.application.recording.AudioImportTaskStatus
import com.sona.android.application.recording.CloudTranscriptionFailure
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.settings.ReadingPreferences
import com.sona.android.application.settings.TranscriptDisplayMode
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
    transcriptionTask: AudioImportTask?,
    onDismissTask: (String) -> Unit,
    onCancelTask: (String) -> Unit,
    onConfigureFileRecognition: () -> Unit,
    projects: List<ProjectRecord>,
    snapshots: List<TranscriptSnapshot>,
    snapshotPreview: TranscriptChangePreview?,
    canApplyTranscriptChange: Boolean,
    transcriptConflict: Boolean,
    onApplyPreview: (Set<String>?) -> Unit,
    onReviewSpeakers: (String?) -> Unit,
    onPreviewReplacements: () -> Unit,
    operationInProgress: Boolean,
    operationError: Boolean,
    onRetry: () -> Unit,
    onTranscribeWithCloud: (HistoryItem) -> Unit,
    onTranscribeWithCurrentEngine: (HistoryItem) -> Unit,
    onUpdateTitle: (String) -> Unit,
    onUpdateProject: (String?) -> Unit,
    onCreateProject: (ProjectFields) -> Unit,
    onLoadSnapshot: (String) -> Unit,
    onCloseSnapshot: () -> Unit,
    onExportTranscript: (String, TranscriptExportFormat, TranscriptExportMode) -> Unit,
    onExportAudio: (String, String) -> Unit,
    onExportSummary: (String, String) -> Unit,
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
    onPlayFrom: (Long) -> Unit = onSeekPlayback,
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
    readingPreferences: ReadingPreferences = ReadingPreferences(),
    onUpdateReadingPreferences: ((ReadingPreferences) -> ReadingPreferences) -> Unit = {},
    extraBottomPadding: Dp = 0.dp,
) {
    val retranscribing = transcriptionTask?.status == AudioImportTaskStatus.RUNNING ||
        transcriptionTask?.status == AudioImportTaskStatus.QUEUED
    val resolvedDetail = detail.forHistory(historyId)
    val fallbackTitle = stringResource(R.string.library_detail_heading)
    val context = LocalContext.current
    val shareChooserTitle = stringResource(R.string.action_share)

    var selectedTab by rememberSaveable { mutableStateOf(DetailWorkspaceTab.TRANSCRIPT) }
    var moreActionsSheetVisible by rememberSaveable { mutableStateOf(false) }
    var readingSheetVisible by rememberSaveable { mutableStateOf(false) }
    var projectSheetVisible by rememberSaveable { mutableStateOf(false) }
    var snapshotsSheetVisible by rememberSaveable { mutableStateOf(false) }
    var titleEditorVisible by rememberSaveable { mutableStateOf(false) }
    var titleInput by rememberSaveable(
        item?.historyId,
        item?.title,
    ) { mutableStateOf(item?.title.orEmpty()) }
    var projectCreatorVisible by rememberSaveable { mutableStateOf(false) }
    var exportSheetVisible by rememberSaveable { mutableStateOf(false) }
    var exportFormat by rememberSaveable { mutableStateOf(TranscriptExportFormat.TXT) }
    var exportMode by rememberSaveable { mutableStateOf(TranscriptExportMode.ORIGINAL) }
    var pendingExport by rememberSaveable { mutableStateOf<DetailExportTarget?>(null) }
    var pendingHistoryId by rememberSaveable { mutableStateOf<String?>(null) }
    var exitPending by rememberSaveable { mutableStateOf(false) }

    var searchOpen by rememberSaveable(historyId) { mutableStateOf(false) }
    var searchQuery by rememberSaveable(historyId) { mutableStateOf("") }
    var activeSearchMatchIndex by rememberSaveable(historyId) { mutableIntStateOf(0) }
    var searchJumpToken by remember(historyId) { mutableIntStateOf(0) }
    var activeSegmentActionTarget by remember(historyId) { mutableStateOf<TranscriptSegment?>(null) }
    var copiedNoticeToken by remember { mutableIntStateOf(0) }
    var copiedNoticeVisible by remember { mutableStateOf(false) }
    var isScrolledDownInReading by remember(historyId) { mutableStateOf(false) }
    var previousScrolledDown by remember(historyId) { mutableStateOf(false) }
    var playerCollapsed by rememberSaveable(historyId) { mutableStateOf(false) }
    var playerManuallyExpanded by rememberSaveable(historyId) { mutableStateOf(false) }

    val transcriptListState = key(historyId) { rememberLazyListState() }
    val aiScrollState = key(historyId) { rememberScrollState() }

    val isEditingThis = editor.active && editor.historyId == historyId
    val currentSegments = remember(resolvedDetail, editor, isEditingThis, historyId) {
        when {
            isEditingThis && editor.historyId == historyId -> editor.draftSegments
            resolvedDetail is LibraryDetailUiState.Ready -> resolvedDetail.segments
            else -> emptyList()
        }
    }
    val hasTranslations = remember(currentSegments) { hasAnyTranslation(currentSegments) }
    val effectiveDisplayMode = remember(currentSegments, readingPreferences.displayMode) {
        resolveEffectiveDisplayMode(currentSegments, readingPreferences.displayMode)
    }
    val activeSearchQuery = if (searchOpen && !isEditingThis && selectedTab == DetailWorkspaceTab.TRANSCRIPT) {
        searchQuery
    } else {
        ""
    }
    val searchMatches = remember(currentSegments, activeSearchQuery, effectiveDisplayMode) {
        findTranscriptSearchMatches(currentSegments, activeSearchQuery, effectiveDisplayMode)
    }
    val clampedMatchIndex = if (searchMatches.isEmpty()) {
        0
    } else {
        activeSearchMatchIndex.coerceIn(0, searchMatches.lastIndex)
    }
    val activeSearchMatch = searchMatches.getOrNull(clampedMatchIndex)
    val wordCount = remember(currentSegments, effectiveDisplayMode) {
        countReadingUnits(currentSegments, effectiveDisplayMode)
    }
    val canEditItem = resolvedDetail is LibraryDetailUiState.Ready && !retranscribing &&
        item != null &&
        item.status == HistoryItemStatus.COMPLETE &&
        item.deletedAtEpochMillis == null
    val hasAudioPlayer = item?.audioAvailable == true || playbackHistoryId == historyId

    val copyPlainText: (String, String) -> Unit = { label, text ->
        if (text.isNotBlank()) {
            val clipboardManager =
                context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
            clipboardManager?.setPrimaryClip(ClipData.newPlainText(label, text))
            copiedNoticeToken += 1
        }
    }

    LaunchedEffect(copiedNoticeToken) {
        if (copiedNoticeToken > 0) {
            copiedNoticeVisible = true
            kotlinx.coroutines.delay(2_200L)
            copiedNoticeVisible = false
        }
    }

    LaunchedEffect(effectiveDisplayMode) {
        activeSearchMatchIndex = 0
    }

    LaunchedEffect(isScrolledDownInReading, isEditingThis) {
        if (isScrolledDownInReading && !previousScrolledDown && !playerManuallyExpanded && !isEditingThis) {
            playerCollapsed = true
        }
        previousScrolledDown = isScrolledDownInReading
    }

    BackHandler(enabled = searchOpen && !isEditingThis && selectedTab == DetailWorkspaceTab.TRANSCRIPT) {
        searchOpen = false
        searchQuery = ""
    }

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
    LaunchedEffect(isEditingThis, selectedTab) {
        if (isEditingThis) {
            selectedTab = DetailWorkspaceTab.TRANSCRIPT
            searchOpen = false
            searchQuery = ""
            isScrolledDownInReading = false
        } else if (selectedTab != DetailWorkspaceTab.TRANSCRIPT) {
            searchOpen = false
            searchQuery = ""
            isScrolledDownInReading = false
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
        val sourceId = pendingHistoryId
        pendingHistoryId = null
        pendingExport = null
        if (uri != null && sourceId == historyId && resolvedDetail is LibraryDetailUiState.Ready) {
            when (selection) {
                DetailExportTarget.AUDIO -> onExportAudio(historyId, uri.toString())
                DetailExportTarget.SUMMARY -> onExportSummary(historyId, uri.toString())
                DetailExportTarget.TRANSCRIPT -> onExportTranscript(uri.toString(), exportFormat, exportMode)
                null -> Unit
            }
        }
    }

    if (moreActionsSheetVisible) {
        DetailMoreActionsSheet(
            item = item,
            isTranscriptLoaded = resolvedDetail is LibraryDetailUiState.Ready,
            isTranscriptReady = resolvedDetail is LibraryDetailUiState.Ready && currentSegments.isNotEmpty(),
            operationInProgress = operationInProgress,
            editorDirty = editor.active,
            cloudRunning = cloudTranscription is CloudTranscriptionUiState.Running,
            retranscribeRunning = retranscribing,
            canEditTranscript = canEditItem && !isEditingThis,
            onEditTranscript = {
                selectedTab = DetailWorkspaceTab.TRANSCRIPT
                onStartEditing(null)
            },
            onEditTitle = {
                titleInput = item?.title.orEmpty()
                titleEditorVisible = true
            },
            onCopyFullTranscript = {
                val formatted = formatTranscriptForSharing(
                    title = item?.title,
                    segments = currentSegments,
                    displayMode = effectiveDisplayMode,
                    includeTimestamps = readingPreferences.showTimestamps,
                )
                copyPlainText("Sona Transcript", formatted)
            },
            onShareTranscript = {
                val formatted = formatTranscriptForSharing(
                    title = item?.title,
                    segments = currentSegments,
                    displayMode = effectiveDisplayMode,
                    includeTimestamps = readingPreferences.showTimestamps,
                )
                sharePlainText(
                    context = context,
                    text = formatted,
                    chooserTitle = shareChooserTitle,
                    subject = item?.title,
                )
            },
            onExport = { exportSheetVisible = true },
            onExportAudio = {
                pendingExport = DetailExportTarget.AUDIO
                pendingHistoryId = historyId
                exportLauncher.launch(audioDocument(item?.title, item?.audioPath.orEmpty()))
            },
            onExportSummary = if (llm.summary?.content.isNullOrBlank()) null else ({
                pendingExport = DetailExportTarget.SUMMARY
                pendingHistoryId = historyId
                val name = transcriptFileName(item?.title, TranscriptExportFormat.MARKDOWN).removeSuffix(".md")
                exportLauncher.launch("text/markdown" to "$name-summary.md")
            }),
            onOpenProjects = { projectSheetVisible = true },
            onOpenSnapshots = { snapshotsSheetVisible = true },
            onReviewSpeakers = if (canApplyTranscriptChange && currentSegments.isNotEmpty()) { { onReviewSpeakers(null) } } else null,
            onPreviewReplacements = onPreviewReplacements.takeIf { canApplyTranscriptChange },
            onRetranscribeCurrent = { item?.let(onTranscribeWithCurrentEngine) },
            onCloudTranscribe = { item?.let(onTranscribeWithCloud) },
            onDismiss = { moreActionsSheetVisible = false },
        )
    }

    if (readingSheetVisible) {
        DetailReadingSettingsSheet(
            preferences = readingPreferences,
            hasTranslations = hasTranslations,
            wordCount = wordCount,
            onUpdatePreferences = onUpdateReadingPreferences,
            onDismiss = { readingSheetVisible = false },
        )
    }

    activeSegmentActionTarget?.let { targetSegment ->
        DetailSegmentActionsSheet(
            segment = targetSegment,
            hasAudio = hasAudioPlayer,
            onSetSpeaker = if (canApplyTranscriptChange) { { onReviewSpeakers(targetSegment.id) } } else null,
            canEdit = canEditItem,
            onCopyPlain = {
                val text = formatSegmentForCopy(
                    segment = targetSegment,
                    displayMode = effectiveDisplayMode,
                    includeTimestamp = false,
                )
                copyPlainText("Sona Segment", text)
            },
            onCopyWithTimestamp = {
                val text = formatSegmentForCopy(
                    segment = targetSegment,
                    displayMode = effectiveDisplayMode,
                    includeTimestamp = true,
                )
                copyPlainText("Sona Segment", text)
            },
            onShare = {
                val text = formatSegmentForCopy(
                    segment = targetSegment,
                    displayMode = effectiveDisplayMode,
                    includeTimestamp = readingPreferences.showTimestamps,
                )
                sharePlainText(
                    context = context,
                    text = text,
                    chooserTitle = shareChooserTitle,
                    subject = item?.title,
                )
            },
            onPlayFromHere = {
                onPlayFrom((targetSegment.startSeconds * 1_000).toLong())
            },
            onEditSegment = {
                selectedTab = DetailWorkspaceTab.TRANSCRIPT
                onStartEditing(targetSegment.id)
            },
            onDismiss = { activeSegmentActionTarget = null },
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
        LibraryProjectFormSheet(
            title = stringResource(R.string.history_create_project),
            confirmText = stringResource(R.string.history_create_and_assign),
            confirmEnabled = !operationInProgress,
            onConfirm = {
                onCreateProject(it)
                projectCreatorVisible = false
            },
            onDismiss = { projectCreatorVisible = false },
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
                pendingHistoryId = historyId
                pendingExport = DetailExportTarget.TRANSCRIPT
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

    snapshotPreview?.takeIf { it.historyId == historyId }?.let { preview ->
        DetailSnapshotPreviewSheet(
            preview = preview,
            canRestore = canApplyTranscriptChange,
            busy = operationInProgress,
            failed = operationError,
            onRestore = onApplyPreview,
            readingPreferences = readingPreferences,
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
                val density = LocalDensity.current
                val isImeVisible = WindowInsets.ime.getBottom(density) > 0
                val hideBottomBarForIme = searchOpen && isImeVisible && !isEditingThis
                var bottomBarHeightPx by remember(historyId) { mutableIntStateOf(0) }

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
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                        },
                        actions = {
                            if (isEditingThis) {
                                IconButton(
                                    enabled = !editor.saving,
                                    onClick = {
                                        if (!editor.dirty) {
                                            onDiscardEdit()
                                        } else {
                                            onSaveEdit()
                                        }
                                    },
                                ) {
                                    Icon(
                                        imageVector = Icons.Rounded.Check,
                                        contentDescription = stringResource(R.string.action_save),
                                        tint = MaterialTheme.colorScheme.primary,
                                    )
                                }
                            } else {
                                if (resolvedDetail is LibraryDetailUiState.Ready &&
                                    currentSegments.isNotEmpty() &&
                                    selectedTab == DetailWorkspaceTab.TRANSCRIPT
                                ) {
                                    IconButton(
                                        onClick = {
                                            searchOpen = !searchOpen
                                            if (!searchOpen) {
                                                searchQuery = ""
                                            }
                                        },
                                    ) {
                                        Icon(
                                            imageVector = Icons.Rounded.Search,
                                            contentDescription = stringResource(R.string.transcript_search_action),
                                            tint = if (searchOpen) {
                                                MaterialTheme.colorScheme.primary
                                            } else {
                                                MaterialTheme.colorScheme.onSurfaceVariant
                                            },
                                        )
                                    }
                                }

                                IconButton(onClick = { readingSheetVisible = true }) {
                                    Icon(
                                        imageVector = Icons.Rounded.TextFields,
                                        contentDescription = stringResource(R.string.reading_settings_title),
                                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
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

                    AnimatedVisibility(
                        visible = searchOpen && !isEditingThis && selectedTab == DetailWorkspaceTab.TRANSCRIPT,
                        enter = expandVertically(SonaLiquidMotion.smoothContentSizeSpec()) + fadeIn(SonaLiquidMotion.smoothFadeSpec()),
                        exit = shrinkVertically(SonaLiquidMotion.smoothContentSizeSpec()) + fadeOut(SonaLiquidMotion.smoothFadeSpec()),
                    ) {
                        TranscriptSearchBar(
                            query = searchQuery,
                            matchCount = searchMatches.size,
                            activeMatchIndex = clampedMatchIndex,
                            onQueryChange = { nextQuery ->
                                searchQuery = nextQuery
                                activeSearchMatchIndex = 0
                                searchJumpToken += 1
                            },
                            onPrevious = {
                                if (searchMatches.isNotEmpty()) {
                                    activeSearchMatchIndex =
                                        if (clampedMatchIndex <= 0) searchMatches.lastIndex else clampedMatchIndex - 1
                                    searchJumpToken += 1
                                }
                            },
                            onNext = {
                                if (searchMatches.isNotEmpty()) {
                                    activeSearchMatchIndex = (clampedMatchIndex + 1) % searchMatches.size
                                    searchJumpToken += 1
                                }
                            },
                            onClose = {
                                searchOpen = false
                                searchQuery = ""
                            },
                        )
                    }

                    // 2. Fluid Segmented Workspace Switcher + Scroll-Aware Metadata Chips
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

                        val assignedProject = item?.projectId?.let { pid ->
                            projects.firstOrNull { it.id == pid }
                        }
                        val showBilingualQuickToggle = hasTranslations &&
                            selectedTab == DetailWorkspaceTab.TRANSCRIPT &&
                            !isEditingThis &&
                            !searchOpen
                        val showMetaChipRow = !isScrolledDownInReading &&
                            !searchOpen &&
                            (assignedProject != null || showBilingualQuickToggle)
                        AnimatedVisibility(
                            visible = showMetaChipRow,
                            enter = expandVertically(SonaLiquidMotion.smoothContentSizeSpec()) + fadeIn(SonaLiquidMotion.smoothFadeSpec()),
                            exit = shrinkVertically(SonaLiquidMotion.smoothContentSizeSpec()) + fadeOut(SonaLiquidMotion.smoothFadeSpec()),
                        ) {
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .horizontalScroll(rememberScrollState()),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                if (assignedProject != null) {
                                    LiquidChip(
                                        label = assignedProject.name,
                                        leadingIcon = { ProjectVisual(assignedProject) },
                                        selected = true,
                                        onClick = { projectSheetVisible = true },
                                        role = Role.Button,
                                    )
                                }
                                if (showBilingualQuickToggle) {
                                    LiquidChip(
                                        label = stringResource(effectiveDisplayMode.labelRes()),
                                        selected = effectiveDisplayMode != TranscriptDisplayMode.ORIGINAL,
                                        leadingIcon = {
                                            Icon(
                                                imageVector = Icons.Rounded.Translate,
                                                contentDescription = null,
                                                modifier = Modifier.size(16.dp),
                                            )
                                        },
                                        onClick = {
                                            val nextMode = when (effectiveDisplayMode) {
                                                TranscriptDisplayMode.BILINGUAL -> TranscriptDisplayMode.ORIGINAL
                                                TranscriptDisplayMode.ORIGINAL -> TranscriptDisplayMode.TRANSLATION
                                                TranscriptDisplayMode.TRANSLATION -> TranscriptDisplayMode.BILINGUAL
                                            }
                                            onUpdateReadingPreferences { it.copy(displayMode = nextMode) }
                                        },
                                        role = Role.Button,
                                    )
                                }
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

                        if (transcriptionTask != null) {
                            AudioImportTaskCard(
                                task = transcriptionTask,
                                onCancel = { onCancelTask(transcriptionTask.jobId) },
                                onRetry = { item?.let(onTranscribeWithCurrentEngine) },
                                onDismiss = { onDismissTask(transcriptionTask.jobId) },
                                onConfigure = onConfigureFileRecognition,
                            )
                        }
                        CloudTranscriptionStatus(historyId = historyId, state = cloudTranscription)

                        if (operationError || transcriptConflict) {
                            Text(
                                text = stringResource(if (transcriptConflict) R.string.history_transcript_conflict else R.string.history_operation_failed),
                                color = MaterialTheme.colorScheme.error,
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                    }

                    // 3. Main Content Area
                    val navBarBottom =
                        WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
                    val baseBottomInset = if (extraBottomPadding > 0.dp) extraBottomPadding else navBarBottom
                    val measuredBottomBarDp = with(density) { bottomBarHeightPx.toDp() }
                    val fallbackBottomPadding = when {
                        isEditingThis -> (if (hasAudioPlayer) 168.dp else 96.dp) + baseBottomInset
                        hasAudioPlayer -> (if (playerCollapsed) 84.dp else 164.dp) + baseBottomInset
                        else -> baseBottomInset
                    }
                    val contentBottomPadding = when {
                        hideBottomBarForIme || (!isEditingThis && !hasAudioPlayer) -> baseBottomInset
                        bottomBarHeightPx > 0 -> maxOf(measuredBottomBarDp + 8.dp, baseBottomInset)
                        else -> fallbackBottomPadding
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
                            .then(if (searchOpen) Modifier.imePadding() else Modifier)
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
                                val hasSegments = currentSegments.isNotEmpty()
                                AiWorkspacePane(
                                    llm = llm,
                                    hasSegments = hasSegments,
                                    historyId = historyId,
                                    canWrite = resolvedDetail is LibraryDetailUiState.Ready && item != null &&
                                        item.deletedAtEpochMillis == null && !editor.active && !retranscribing &&
                                        !operationInProgress && cloudTranscription !is CloudTranscriptionUiState.Running,
                                    operationError = operationError,
                                    appLanguage = appLanguage,
                                    onSummarize = onSummarize,
                                    onTranslate = onTranslate,
                                    onPolish = onPolish,
                                    onCancelLlm = onCancelLlm,
                                    onRetryLlm = onRetryLlm,
                                    scrollState = aiScrollState,
                                    readingPreferences = readingPreferences,
                                    title = item?.title,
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

                                    is LibraryDetailUiState.Ready -> if (
                                        resolvedDetail.segments.isEmpty() && !isEditingThis && item?.audioAvailable == true &&
                                        item.status == HistoryItemStatus.COMPLETE && item.deletedAtEpochMillis == null
                                    ) {
                                        Column(
                                            Modifier.fillMaxSize().padding(bottom = contentBottomPadding),
                                            horizontalAlignment = Alignment.CenterHorizontally,
                                            verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
                                        ) {
                                            Text(stringResource(R.string.library_transcript_empty))
                                            FilledTonalButton(
                                                enabled = !operationInProgress && !retranscribing &&
                                                    cloudTranscription !is CloudTranscriptionUiState.Running,
                                                onClick = { onTranscribeWithCurrentEngine(item) },
                                            ) { Text(stringResource(R.string.action_transcribe_current_engine)) }
                                        }
                                    } else TranscriptStream(
                                        segments = if (editor.historyId == historyId) editor.draftSegments else resolvedDetail.segments,
                                        listState = transcriptListState,
                                        editor = editor.takeIf { it.historyId == historyId },
                                        playbackPositionFlow = playbackPositionFlow,
                                        readingPreferences = readingPreferences,
                                        searchQuery = activeSearchQuery,
                                        activeSearchMatch = if (searchOpen) activeSearchMatch else null,
                                        searchJumpToken = searchJumpToken,
                                        onSeek = onSeekPlayback,
                                        onEditSegment = onEditSegment,
                                        onSegmentLongClick = { segment ->
                                            activeSegmentActionTarget = segment
                                        },
                                        onScrollDownReadingChanged = { scrolledDown ->
                                            isScrolledDownInReading = scrolledDown
                                        },
                                        modifier = Modifier.fillMaxSize(),
                                        extraBottomPadding = contentBottomPadding,
                                    )

                                    LibraryDetailUiState.None -> Unit
                                }
                            }
                        }

                        androidx.compose.animation.AnimatedVisibility(
                            visible = copiedNoticeVisible,
                            enter = fadeIn(SonaLiquidMotion.effectsFast()),
                            exit = fadeOut(SonaLiquidMotion.effectsFast()),
                            modifier = Modifier
                                .align(Alignment.TopCenter)
                                .padding(top = 8.dp)
                                .semantics { liveRegion = LiveRegionMode.Polite },
                        ) {
                            Surface(
                                shape = RoundedCornerShape(20.dp),
                                color = MaterialTheme.colorScheme.inverseSurface,
                                contentColor = MaterialTheme.colorScheme.inverseOnSurface,
                                shadowElevation = 4.dp,
                            ) {
                                Text(
                                    text = stringResource(R.string.transcript_copied_notice),
                                    style = MaterialTheme.typography.labelLarge,
                                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
                                )
                            }
                        }
                    }
                }

                // 4. Floating Bottom Docked Workspace Bar (No column height reflow on enter/mode switch)
                val isPlaybackReady = playbackHistoryId == historyId
                if (!hideBottomBarForIme) {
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
                        modifier = Modifier
                            .align(Alignment.BottomCenter)
                            .onSizeChanged { bottomBarHeightPx = it.height },
                        fallbackDurationMillis = item?.durationMillis ?: 0L,
                        isPlaybackReady = isPlaybackReady,
                        playerCollapsed = playerCollapsed,
                        onPlayerCollapsedChanged = { collapsed ->
                            playerCollapsed = collapsed
                            playerManuallyExpanded = !collapsed
                        },
                    )
                }
            }
        }
    }
}

private enum class DetailExportTarget { TRANSCRIPT, SUMMARY, AUDIO }

internal fun audioDocument(title: String?, path: String): Pair<String, String> {
    val extension = path.substringAfterLast('.', "").lowercase()
        .takeIf { it.matches(Regex("[a-z0-9]{1,8}")) } ?: "bin"
    val type = when (extension) {
        "wav" -> "audio/wav"
        "mp3" -> "audio/mpeg"
        "m4a", "mp4" -> "audio/mp4"
        "ogg", "opus" -> "audio/ogg"
        "flac" -> "audio/flac"
        "aac" -> "audio/aac"
        else -> "application/octet-stream"
    }
    val stem = transcriptFileName(title, TranscriptExportFormat.TXT).removeSuffix(".txt")
    return type to if (stem.endsWith(".$extension", ignoreCase = true)) stem else "$stem.$extension"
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
        CloudTranscriptionFailure.TRANSCRIPT_CONFLICT -> R.string.history_retranscription_conflict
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
private fun TranscriptSearchBar(
    query: String,
    matchCount: Int,
    activeMatchIndex: Int,
    onQueryChange: (String) -> Unit,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    onClose: () -> Unit,
) {
    val focusRequester = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        focusRequester.requestFocus()
    }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = 16.dp, end = 6.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        OutlinedTextField(
            value = query,
            onValueChange = onQueryChange,
            singleLine = true,
            placeholder = {
                Text(
                    text = stringResource(R.string.transcript_search_placeholder),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            },
            trailingIcon = {
                if (query.isNotEmpty()) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        if (query.isNotBlank()) {
                            Text(
                                text = if (matchCount > 0) {
                                    stringResource(
                                        R.string.transcript_search_count,
                                        activeMatchIndex + 1,
                                        matchCount,
                                    )
                                } else {
                                    stringResource(R.string.transcript_search_no_matches)
                                },
                                style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.padding(start = 4.dp),
                            )
                        }
                        IconButton(onClick = { onQueryChange("") }) {
                            Icon(
                                imageVector = Icons.Rounded.Close,
                                contentDescription = stringResource(R.string.transcript_search_clear),
                                modifier = Modifier.size(18.dp),
                            )
                        }
                    }
                }
            },
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { onNext() }),
            shape = RoundedCornerShape(16.dp),
            modifier = Modifier
                .weight(1f)
                .focusRequester(focusRequester),
        )

        IconButton(
            onClick = onPrevious,
            enabled = matchCount > 0,
        ) {
            Icon(
                imageVector = Icons.Rounded.KeyboardArrowUp,
                contentDescription = stringResource(R.string.transcript_search_previous),
            )
        }
        IconButton(
            onClick = onNext,
            enabled = matchCount > 0,
        ) {
            Icon(
                imageVector = Icons.Rounded.KeyboardArrowDown,
                contentDescription = stringResource(R.string.transcript_search_next),
            )
        }
        IconButton(onClick = onClose) {
            Icon(
                imageVector = Icons.Rounded.Close,
                contentDescription = stringResource(R.string.transcript_search_close),
            )
        }
    }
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
