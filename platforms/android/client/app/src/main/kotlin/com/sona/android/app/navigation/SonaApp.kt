package com.sona.android.app.navigation

import androidx.activity.compose.PredictiveBackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.ui.res.stringResource
import com.sona.android.app.R
import com.sona.android.app.feature.settings.ReleaseNotesSheetState
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.application.settings.AppBuildInfo
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import androidx.compose.material3.adaptive.ExperimentalMaterial3AdaptiveApi
import androidx.compose.material3.adaptive.currentWindowAdaptiveInfoV2
import androidx.compose.material3.adaptive.layout.calculatePaneScaffoldDirective
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.sona.android.app.composition.LocalSonaViewModels
import com.sona.android.app.composition.RecordingChromeState
import com.sona.android.app.composition.SonaAppViewModels
import com.sona.android.app.composition.withoutHighFrequencyTicks
import com.sona.android.app.composition.withoutPlaybackTicks
import com.sona.android.app.feature.library.LibraryDetailScreen
import com.sona.android.app.feature.library.LibraryDetailUiState
import com.sona.android.app.feature.library.LibraryScreen
import com.sona.android.app.feature.library.RetranscriptionSheet
import com.sona.android.app.feature.library.SpeakerReviewSheet
import com.sona.android.app.feature.library.StartupUpdateBannerStage
import com.sona.android.app.feature.library.StartupUpdateBannerState
import com.sona.android.app.feature.recording.RecordScreen
import com.sona.android.app.feature.recording.RecordingCompletedToast
import com.sona.android.app.feature.settings.AboutUpdateStatus
import com.sona.android.app.feature.settings.AppearanceSettingsUiState
import com.sona.android.app.feature.settings.InstallTriggerResult
import com.sona.android.app.feature.settings.ReleaseNotesSheet
import com.sona.android.app.feature.settings.SettingsDetailHost
import com.sona.android.app.feature.settings.SettingsScreen
import com.sona.android.app.feature.settings.SettingsSection
import com.sona.android.app.feature.settings.formatByteSize
import com.sona.android.application.settings.ReleaseNotesParser
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.theme.SonaTheme
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.AudioImportTaskStatus
import com.sona.android.application.recording.LiveRecordingState
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.TranscriptSegment
import java.net.URLEncoder
import java.nio.charset.StandardCharsets
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.abs
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

private const val SETTINGS_PREWARM_IDLE_DELAY_MS = 300L

private sealed interface PendingDetailAction {
    data class OpenHistory(val historyId: String) : PendingDetailAction
    data class SwitchRootTab(val destination: SonaDestination) : PendingDetailAction
}

@OptIn(
    ExperimentalMaterial3Api::class,
    ExperimentalMaterial3ExpressiveApi::class,
    ExperimentalMaterial3AdaptiveApi::class,
)
@Composable
internal fun SonaApp(
    viewModels: SonaAppViewModels,
    appearanceState: AppearanceSettingsUiState,
    pendingOpenHistoryId: String? = null,
    onPendingOpenHistoryIdConsumed: () -> Unit = {},
    pendingOpenRecordingSheet: Boolean = false,
    onPendingOpenRecordingSheetConsumed: () -> Unit = {},
    pendingOpenAppUpdate: Boolean = false,
    onPendingOpenAppUpdateConsumed: () -> Unit = {},
    pendingInstallAppUpdate: Boolean = false,
    onPendingInstallAppUpdateConsumed: () -> Unit = {},
) {
    val recordingChrome by viewModels.recordingChromeFlow.collectAsStateWithLifecycle(
        initialValue = RecordingChromeState(),
    )
    val isLibrarySelectionActive by viewModels.librarySelectionActiveFlow.collectAsStateWithLifecycle(
        initialValue = false,
    )
    val isLibraryEditorDirty by viewModels.libraryEditorDirtyFlow.collectAsStateWithLifecycle(
        initialValue = false,
    )

    var cloudCredentialFocusRequested by remember { mutableStateOf(false) }
    var requestedSettingsSection by rememberSaveable { mutableStateOf<SettingsSection?>(null) }
    var settingsSectionRequestToken by rememberSaveable { mutableIntStateOf(0) }
    var libraryScrollToTopToken by remember { mutableIntStateOf(0) }
    var settingsScrollToTopToken by remember { mutableIntStateOf(0) }
    var activeRootTab by rememberSaveable { mutableStateOf(SonaDestination.LIBRARY) }
    var encodedSubPageStack by rememberSaveable { mutableStateOf<List<String>>(emptyList()) }
    var settingsTabVisited by rememberSaveable { mutableStateOf(activeRootTab == SonaDestination.SETTINGS) }
    var settingsPrewarmed by remember { mutableStateOf(false) }
    val peerTabProgress = remember { Animatable(if (activeRootTab == SonaDestination.SETTINGS) 1f else 0f) }
    var isPeerTabScrubbing by remember { mutableStateOf(false) }
    var peerTabScrubGeneration by remember { mutableIntStateOf(0) }
    val peerTabScrubChannel = remember { Channel<Float>(Channel.CONFLATED) }
    val tabCoroutineScope = rememberCoroutineScope()
    var detailExitRequestToken by remember { mutableIntStateOf(0) }
    var pendingDetailAction by remember { mutableStateOf<PendingDetailAction?>(null) }
    var recordingSheetExpanded by rememberSaveable { mutableStateOf(false) }
    val recordSheetOpenProgress = remember { Animatable(if (recordingSheetExpanded) 1f else 0f) }
    var createMenuExpanded by rememberSaveable { mutableStateOf(false) }
    val createMenuMorphProgress = remember { Animatable(0f) }
    var createTargetMenuRectInRoot by remember { mutableStateOf<Rect?>(null) }
    var highlightedCreateOption by remember { mutableStateOf<Int?>(null) }
    var dockAnchorBoundsInRoot by remember { mutableStateOf<Rect?>(null) }
    var railAnchorBoundsInRoot by remember { mutableStateOf<Rect?>(null) }
    var autoStartRequestToken by remember { mutableIntStateOf(0) }
    var hasRequestedMicPermission by rememberSaveable { mutableStateOf(false) }
    var hasRequestedNotificationPermission by rememberSaveable { mutableStateOf(false) }
    val lastSegmentsHolder = remember {
        object {
            var segments: List<TranscriptSegment> = emptyList()
        }
    }
    var dismissedCompletedId by rememberSaveable { mutableStateOf<String?>(null) }
    var visibleCompletedToast by remember { mutableStateOf<LiveRecordingState.Completed?>(null) }
    var dockHeightPx by remember { mutableIntStateOf(0) }
    val density = LocalDensity.current
    val haptic = LocalHapticFeedback.current

    // Idle prewarm lightweight Settings root list after first frame settles.
    LaunchedEffect(Unit) {
        withFrameNanos { }
        delay(SETTINGS_PREWARM_IDLE_DELAY_MS)
        snapshotFlow { !isPeerTabScrubbing && !recordingSheetExpanded }.first { it }
        settingsPrewarmed = true
    }

    LaunchedEffect(peerTabScrubChannel) {
        for (progress in peerTabScrubChannel) {
            peerTabProgress.snapTo(progress)
        }
    }

    // Track completed recording toast & fallback segments in a coroutine without recomposing SonaApp on every tick.
    LaunchedEffect(viewModels.recordingViewModel) {
        viewModels.recordingViewModel.state.collect { state ->
            when (state) {
                is LiveRecordingState.Preparing -> {
                    lastSegmentsHolder.segments = emptyList()
                    visibleCompletedToast = null
                    dismissedCompletedId = null
                }

                is LiveRecordingState.Recording -> {
                    lastSegmentsHolder.segments = state.segments
                    if (visibleCompletedToast != null) {
                        visibleCompletedToast = null
                    }
                }

                is LiveRecordingState.Completed -> {
                    if (state.historyId != dismissedCompletedId &&
                        visibleCompletedToast?.historyId != state.historyId
                    ) {
                        visibleCompletedToast = state
                    }
                }

                else -> {
                    if (visibleCompletedToast != null) {
                        visibleCompletedToast = null
                    }
                }
            }
        }
    }

    LaunchedEffect(visibleCompletedToast?.historyId) {
        val toast = visibleCompletedToast ?: return@LaunchedEffect
        delay(if (toast.warning != null) 5_500L else 3_500L)
        if (visibleCompletedToast?.historyId == toast.historyId) {
            visibleCompletedToast = null
            dismissedCompletedId = toast.historyId
        }
    }

    CompositionLocalProvider(LocalSonaViewModels provides viewModels) {
        SonaTheme(appearanceSettings = appearanceState.toDomainSettings()) {
            val adaptiveInfo = currentWindowAdaptiveInfoV2()
            val windowSizeClass = adaptiveInfo.windowSizeClass
            val chromeMode = SonaAdaptiveNavigationPolicy.resolveChromeMode(windowSizeClass)
            val useRailNavigation = chromeMode == SonaNavigationChromeMode.NAVIGATION_RAIL
            val isTwoPaneSettings = calculatePaneScaffoldDirective(adaptiveInfo).maxHorizontalPartitions > 1

            val subPageStack = remember(encodedSubPageStack) {
                SonaSubPageStackPolicy.decodeAll(encodedSubPageStack)
            }
            val updateSubPageStack: (List<SonaSubPage>) -> Unit = { updated ->
                encodedSubPageStack = SonaSubPageStackPolicy.encodeAll(updated)
            }
            val clearCloudCredentialFocusIfUnneeded: (List<SonaSubPage>) -> Unit = { updated ->
                if (
                    !isTwoPaneSettings &&
                    updated.none { it == SonaSubPage.SettingsDetail(SettingsSection.ONLINE_MODELS) }
                ) {
                    cloudCredentialFocusRequested = false
                }
            }
            val pushSubPage: (SonaSubPage, Boolean) -> Unit = { page, resetStack ->
                val updated = SonaSubPageStackPolicy.push(
                    stack = subPageStack,
                    target = page,
                    resetStack = resetStack,
                )
                clearCloudCredentialFocusIfUnneeded(updated)
                updateSubPageStack(updated)
            }
            val popSubPage: () -> Unit = {
                val updated = SonaSubPageStackPolicy.pop(subPageStack)
                clearCloudCredentialFocusIfUnneeded(updated)
                updateSubPageStack(updated)
            }

            val topSubPage = subPageStack.lastOrNull()
            val isAtRootShell = subPageStack.isEmpty()
            val effectiveCurrentRoute = topSubPage?.route ?: activeRootTab.route
            val isLibraryDetail = topSubPage is SonaSubPage.LibraryDetail
            val hasLibraryDetailInStack = subPageStack.any { it is SonaSubPage.LibraryDetail }

            LaunchedEffect(isTwoPaneSettings) {
                if (isTwoPaneSettings) {
                    val reconciled = SonaSubPageStackPolicy.reconcileForTwoPane(
                        stack = subPageStack,
                        activeRootTab = activeRootTab,
                    )
                    if (reconciled.promotedSettingsSection != null) {
                        requestedSettingsSection = reconciled.promotedSettingsSection
                        settingsSectionRequestToken += 1
                        updateSubPageStack(reconciled.remainingStack)
                    }
                }
            }

            LaunchedEffect(topSubPage) {
                if (topSubPage is SonaSubPage.SettingsDetail) {
                    viewModels.generalDiagnosticsViewModel.ensureLoaded()
                }
            }

            LaunchedEffect(activeRootTab, isPeerTabScrubbing) {
                if (activeRootTab == SonaDestination.SETTINGS) {
                    settingsTabVisited = true
                }
                if (!isPeerTabScrubbing) {
                    val target = if (activeRootTab == SonaDestination.SETTINGS) 1f else 0f
                    if (abs(peerTabProgress.value - target) > 0.001f) {
                        peerTabProgress.animateTo(
                            targetValue = target,
                            animationSpec = SonaLiquidMotion.spatialSnappy(),
                        )
                    }
                }
            }
            LaunchedEffect(activeRootTab, isAtRootShell) {
                if (isAtRootShell && activeRootTab == SonaDestination.LIBRARY) {
                    if (viewModels.libraryViewModel.state.value.items.isEmpty()) {
                        viewModels.libraryViewModel.refresh()
                    } else {
                        delay(300L)
                        viewModels.libraryViewModel.refreshSilently()
                    }
                }
            }

            fun requestDirtyLibraryExit(action: PendingDetailAction) {
                pendingDetailAction = action
                if (!isLibraryDetail) {
                    val libraryIndex = subPageStack.indexOfLast { it is SonaSubPage.LibraryDetail }
                    if (libraryIndex >= 0) {
                        val trimmed = subPageStack.take(libraryIndex + 1)
                        clearCloudCredentialFocusIfUnneeded(trimmed)
                        updateSubPageStack(trimmed)
                    }
                }
                detailExitRequestToken += 1
            }

            val audioPicker =
                rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
                    if (uris.isNotEmpty()) {
                        viewModels.libraryViewModel.importAudio(uris.map { it.toString() })
                        if (hasLibraryDetailInStack && isLibraryEditorDirty) {
                            requestDirtyLibraryExit(PendingDetailAction.SwitchRootTab(SonaDestination.LIBRARY))
                        } else {
                            activeRootTab = SonaDestination.LIBRARY
                            if (subPageStack.isNotEmpty()) {
                                clearCloudCredentialFocusIfUnneeded(emptyList())
                                updateSubPageStack(emptyList())
                            }
                        }
                    }
                }

            fun navigateToSettingsSection(
                section: SettingsSection,
                focusCloud: Boolean,
                explicitProviderId: String? = null,
            ) {
                recordingSheetExpanded = false
                if (focusCloud) {
                    val targetProvider = explicitProviderId
                        ?: (viewModels.recognitionSettingsViewModel.uiState.value.liveSelection as? AsrModelSelection.Online)?.providerId
                        ?: OnlineAsrProviderIds.VOLCENGINE_DOUBAO
                    viewModels.onlineModelsViewModel.selectProvider(targetProvider)
                }
                cloudCredentialFocusRequested = focusCloud
                if (isTwoPaneSettings && subPageStack.isEmpty()) {
                    settingsTabVisited = true
                    requestedSettingsSection = section
                    settingsSectionRequestToken += 1
                    activeRootTab = SonaDestination.SETTINGS
                } else {
                    pushSubPage(SonaSubPage.SettingsDetail(section), false)
                }
            }

            fun openLibraryDetail(historyId: String) {
                val target = SonaSubPage.LibraryDetail(historyId)
                if (topSubPage == target) {
                    return
                }
                if (hasLibraryDetailInStack && isLibraryEditorDirty) {
                    requestDirtyLibraryExit(PendingDetailAction.OpenHistory(historyId))
                } else {
                    pushSubPage(target, false)
                }
            }

            val openCompletedHistory: (String) -> Unit = { historyId ->
                visibleCompletedToast = null
                dismissedCompletedId = historyId
                recordingSheetExpanded = false
                openLibraryDetail(historyId)
            }

            val onConfigureCredential = {
                navigateToSettingsSection(SettingsSection.ONLINE_MODELS, true, null)
            }
            val onConfigureRecognition = {
                val targetSection = when (viewModels.recognitionSettingsViewModel.uiState.value.liveSelection) {
                    is AsrModelSelection.Local -> SettingsSection.LOCAL_MODELS
                    else -> SettingsSection.ONLINE_MODELS
                }
                navigateToSettingsSection(targetSection, false, null)
            }
            val onConfigureFileRecognition = {
                val selection = viewModels.recognitionSettingsViewModel.uiState.value.batchSelection
                val section = if (selection is AsrModelSelection.Local) SettingsSection.LOCAL_MODELS else SettingsSection.ONLINE_MODELS
                val provider = (selection as? AsrModelSelection.Online)?.providerId
                navigateToSettingsSection(section, provider != null, provider)
            }
            val onConfigureLocalSpeakerModels = {
                navigateToSettingsSection(SettingsSection.LOCAL_MODELS, false, null)
            }
            val onConfigureLlm = {
                navigateToSettingsSection(SettingsSection.LLM, false, null)
            }

            val isRecordingActive = recordingChrome.isActive

            LaunchedEffect(recordingSheetExpanded, isRecordingActive) {
                if (recordingSheetExpanded || isRecordingActive) {
                    viewModels.libraryViewModel.pausePlayback()
                }
            }

            LaunchedEffect(pendingOpenHistoryId) {
                val targetId = pendingOpenHistoryId?.takeIf(String::isNotBlank) ?: return@LaunchedEffect
                recordingSheetExpanded = false
                openLibraryDetail(targetId)
                onPendingOpenHistoryIdConsumed()
            }

            LaunchedEffect(pendingOpenRecordingSheet) {
                if (pendingOpenRecordingSheet) {
                    recordingSheetExpanded = true
                    onPendingOpenRecordingSheetConsumed()
                }
            }

            val openAppUpdateAbout: () -> Unit = {
                navigateToSettingsSection(SettingsSection.ABOUT, false)
            }

            LaunchedEffect(pendingOpenAppUpdate) {
                if (pendingOpenAppUpdate) {
                    onPendingOpenAppUpdateConsumed()
                    openAppUpdateAbout()
                }
            }

            LaunchedEffect(pendingInstallAppUpdate) {
                if (!pendingInstallAppUpdate) return@LaunchedEffect
                try {
                    val result = viewModels.aboutSettingsViewModel.installDownloadedApkFromNotification()
                    if (result == InstallTriggerResult.FAILED || result == InstallTriggerResult.NOT_READY) {
                        openAppUpdateAbout()
                    }
                } finally {
                    onPendingInstallAppUpdateConsumed()
                }
            }

            val onRecordCapsuleClick = {
                recordingSheetExpanded = true
                val currentRec = viewModels.recordingViewModel.state.value
                val canAutoStart = currentRec is LiveRecordingState.Idle ||
                    currentRec is LiveRecordingState.NeedsConfiguration ||
                    currentRec is LiveRecordingState.Completed ||
                    currentRec is LiveRecordingState.Failed
                if (canAutoStart) {
                    autoStartRequestToken += 1
                }
            }
            val onDestinationSelected: (SonaDestination) -> Unit = { destination ->
                if (hasLibraryDetailInStack && isLibraryEditorDirty) {
                    requestDirtyLibraryExit(PendingDetailAction.SwitchRootTab(destination))
                } else {
                    if (destination == SonaDestination.SETTINGS) {
                        settingsTabVisited = true
                        if (topSubPage is SonaSubPage.SettingsDetail && isTwoPaneSettings) {
                            requestedSettingsSection = topSubPage.section
                            settingsSectionRequestToken += 1
                        } else {
                            requestedSettingsSection = null
                        }
                    }
                    activeRootTab = destination
                    if (subPageStack.isNotEmpty()) {
                        clearCloudCredentialFocusIfUnneeded(emptyList())
                        updateSubPageStack(emptyList())
                    }
                }
            }
            val onDestinationReselected: (SonaDestination) -> Unit = { destination ->
                when (destination) {
                    SonaDestination.LIBRARY -> {
                        if (isAtRootShell && activeRootTab == SonaDestination.LIBRARY) {
                            libraryScrollToTopToken += 1
                        } else {
                            onDestinationSelected(destination)
                        }
                    }

                    SonaDestination.SETTINGS -> {
                        if (isAtRootShell && activeRootTab == SonaDestination.SETTINGS) {
                            settingsScrollToTopToken += 1
                        } else {
                            onDestinationSelected(destination)
                        }
                    }
                }
            }
            val showFloatingDock = !recordingSheetExpanded &&
                chromeMode == SonaNavigationChromeMode.FLOATING_DOCK
            val showNavigationRail = chromeMode == SonaNavigationChromeMode.NAVIGATION_RAIL
            val showDockCreateAction = SonaAdaptiveNavigationPolicy.shouldShowCreateAction(
                route = activeRootTab.route,
                isSelectionActive = isLibrarySelectionActive,
                isRecordingActive = isRecordingActive,
            )
            val showRailCreateAction = SonaAdaptiveNavigationPolicy.shouldShowCreateAction(
                route = effectiveCurrentRoute,
                isSelectionActive = isLibrarySelectionActive,
                isRecordingActive = isRecordingActive,
            )
            val showCreateAction = if (useRailNavigation) {
                showRailCreateAction
            } else {
                isAtRootShell && showDockCreateAction
            }
            val onImportAudioClick: () -> Unit = {
                audioPicker.launch(arrayOf("audio/*", "video/*", "application/ogg"))
            }
            val onCreateClick: () -> Unit = {
                if (isRecordingActive) {
                    createMenuExpanded = false
                    onRecordCapsuleClick()
                } else if (showCreateAction) {
                    createMenuExpanded = !createMenuExpanded
                }
            }
            val createAnchorBoundsInRoot = when (chromeMode) {
                SonaNavigationChromeMode.FLOATING_DOCK -> dockAnchorBoundsInRoot
                SonaNavigationChromeMode.NAVIGATION_RAIL -> railAnchorBoundsInRoot
            }

            LaunchedEffect(recordingSheetExpanded) {
                recordSheetOpenProgress.animateTo(
                    targetValue = if (recordingSheetExpanded) 1f else 0f,
                    animationSpec = if (recordingSheetExpanded) {
                        SonaNavMotion.spatialSpringSpec()
                    } else {
                        SonaNavMotion.recordSheetExitSpringSpec()
                    },
                )
            }
            LaunchedEffect(chromeMode) {
                createMenuExpanded = false
                highlightedCreateOption = null
                createMenuMorphProgress.snapTo(0f)
            }
            LaunchedEffect(effectiveCurrentRoute) {
                createMenuExpanded = false
                highlightedCreateOption = null
            }
            LaunchedEffect(
                isRecordingActive,
                recordingSheetExpanded,
                showFloatingDock,
                showNavigationRail,
                showCreateAction,
            ) {
                if (isRecordingActive ||
                    recordingSheetExpanded ||
                    (!showFloatingDock && !showNavigationRail)
                ) {
                    createMenuExpanded = false
                    highlightedCreateOption = null
                    createMenuMorphProgress.snapTo(0f)
                } else if (!showCreateAction) {
                    createMenuExpanded = false
                    highlightedCreateOption = null
                }
            }

            val bottomOverlayPadding = with(density) {
                (if (chromeMode == SonaNavigationChromeMode.FLOATING_DOCK) dockHeightPx else 0).toDp()
            }
            val createMenuVisible = createMenuExpanded &&
                !isRecordingActive &&
                !recordingSheetExpanded &&
                showCreateAction &&
                (showFloatingDock || showNavigationRail)

            val isCreateOverlayActive by remember(createMenuVisible, createMenuMorphProgress) {
                derivedStateOf {
                    createMenuVisible ||
                        createMenuMorphProgress.isRunning ||
                        createMenuMorphProgress.value > 0.002f
                }
            }
            val hideAnchorCreateButton = isCreateOverlayActive &&
                createAnchorBoundsInRoot != null &&
                !isRecordingActive &&
                !recordingSheetExpanded &&
                (showFloatingDock || showNavigationRail)

            val isRecordSheetOverlayActive by remember(recordingSheetExpanded, recordSheetOpenProgress) {
                derivedStateOf {
                    recordingSheetExpanded ||
                        recordSheetOpenProgress.isRunning ||
                        recordSheetOpenProgress.value > 0.002f
                }
            }

            val shouldComposeSettingsLayer by remember(
                settingsTabVisited,
                settingsPrewarmed,
                activeRootTab,
                peerTabProgress,
            ) {
                derivedStateOf {
                    settingsTabVisited ||
                        settingsPrewarmed ||
                        activeRootTab == SonaDestination.SETTINGS ||
                        peerTabProgress.isRunning ||
                        peerTabProgress.value > 0.001f
                }
            }

            val canDragDockTabs = SonaAdaptiveNavigationPolicy.canDragDockTabs(
                isAtRootShell = isAtRootShell,
                settingsSinglePaneDetailActive = false,
                isCreateOverlayActive = isCreateOverlayActive,
            )

            Box(modifier = Modifier.fillMaxSize()) {
                Surface(
                    modifier = Modifier
                        .fillMaxSize()
                        .graphicsLayer {
                            val sheetP = recordSheetOpenProgress.value.coerceIn(0f, 1f)
                            if (sheetP > 0.002f) {
                                val s = lerp(1f, 0.96f, sheetP)
                                scaleX = s
                                scaleY = s
                            }
                        }
                        .then(
                            if (createMenuVisible || recordingSheetExpanded) {
                                Modifier.semantics { hideFromAccessibility() }
                            } else {
                                Modifier
                            },
                        ),
                    color = MaterialTheme.colorScheme.background,
                ) {
                    Row(modifier = Modifier.fillMaxSize()) {
                        SonaNavigationRail(
                            currentRoute = effectiveCurrentRoute,
                            onDestinationSelected = onDestinationSelected,
                            onDestinationReselected = onDestinationReselected,
                            onCreateClick = onCreateClick,
                            recordingChrome = recordingChrome,
                            elapsedMillisFlow = viewModels.recordingElapsedMillisFlow,
                            showCreateAction = showRailCreateAction,
                            hideCreateButton = hideAnchorCreateButton && showNavigationRail,
                            onCreateAnchorBoundsChanged = { bounds ->
                                if (showNavigationRail &&
                                    (railAnchorBoundsInRoot == null || recordSheetOpenProgress.value <= 0.002f)
                                ) {
                                    railAnchorBoundsInRoot = bounds
                                }
                            },
                            visible = showNavigationRail,
                        )

                        Box(
                            modifier = Modifier
                                .weight(1f)
                                .fillMaxHeight()
                                .then(
                                    if (showNavigationRail) {
                                        Modifier.consumeWindowInsets(
                                            WindowInsets.systemBars
                                                .union(WindowInsets.displayCutout)
                                                .only(WindowInsetsSides.Start),
                                        )
                                    } else {
                                        Modifier
                                    },
                                ),
                        ) {
                            val isRtl = LocalLayoutDirection.current == LayoutDirection.Rtl
                            SonaSubPageStackHost(
                                stack = subPageStack,
                                predictiveBackEnabled = !recordingSheetExpanded && !createMenuVisible,
                                onPredictiveBackCommitted = { updatedStack, _ ->
                                    clearCloudCredentialFocusIfUnneeded(updatedStack)
                                    updateSubPageStack(updatedStack)
                                },
                                modifier = Modifier.fillMaxSize(),
                                baseContent = {
                                    PredictiveBackHandler(
                                        enabled = shouldEnableSettingsRootPredictiveBack(
                                            isAtRootShell = isAtRootShell,
                                            activeRootTab = activeRootTab,
                                            settingsSinglePaneDetailActive = false,
                                        ),
                                    ) { progress ->
                                        isPeerTabScrubbing = true
                                        try {
                                            progress.collect { backEvent ->
                                                val damped = SonaNavMotion.dampedRubberBandProgress(backEvent.progress)
                                                peerTabProgress.snapTo((1f - damped).coerceIn(0f, 1f))
                                            }
                                            activeRootTab = SonaDestination.LIBRARY
                                            peerTabProgress.animateTo(
                                                targetValue = 0f,
                                                animationSpec = SonaLiquidMotion.spatialSnappy(),
                                            )
                                            isPeerTabScrubbing = false
                                        } catch (cancelled: CancellationException) {
                                            tabCoroutineScope.launch {
                                                try {
                                                    peerTabProgress.animateTo(
                                                        targetValue = 1f,
                                                        animationSpec = SonaNavMotion.predictiveBackCancelSpringSpec(),
                                                    )
                                                } finally {
                                                    isPeerTabScrubbing = false
                                                }
                                            }
                                            throw cancelled
                                        }
                                    }

                                    Box(
                                        modifier = Modifier
                                            .fillMaxSize()
                                            .background(MaterialTheme.colorScheme.background),
                                    ) {
                                        // Isolate PeerTabLayerContainer's zIndex (0f/1f) inside its own Box
                                        // so the active root tab cannot draw on top of SonaFloatingDock.
                                        Box(modifier = Modifier.fillMaxSize()) {
                                            PeerTabLayerContainer(
                                                layerStateProvider = {
                                                    resolvePeerTabLayerStates(
                                                        activeTab = activeRootTab,
                                                        progress = peerTabProgress.value.coerceIn(0f, 1f),
                                                        isScrubbing = isPeerTabScrubbing,
                                                    ).library
                                                },
                                                graphicsLayerBlock = {
                                                    val tabP = peerTabProgress.value.coerceIn(0f, 1f)
                                                    val rtlSign = if (isRtl) -1f else 1f
                                                    if (useRailNavigation) {
                                                        translationY =
                                                            -size.height * SonaNavMotion.PEER_TAB_VERTICAL_EXIT_FRACTION * tabP
                                                    } else {
                                                        translationX =
                                                            -size.width * SonaNavMotion.PEER_TAB_OFFSET_FRACTION * tabP * rtlSign
                                                    }
                                                    alpha = (1f - tabP).coerceIn(0f, 1f)
                                                },
                                            ) {
                                                LibraryTabRoute(
                                                    viewModels = viewModels,
                                                    onOpenItem = { historyId ->
                                                        openLibraryDetail(historyId)
                                                    },
                                                    onConfigureRecognition = onConfigureFileRecognition,
                                                    onConfigureLlm = onConfigureLlm,
                                                    onOpenAppUpdate = {
                                                        navigateToSettingsSection(SettingsSection.ABOUT, false)
                                                    },
                                                    onOpenSyncSettings = {
                                                        navigateToSettingsSection(SettingsSection.SYNC, false)
                                                    },
                                                    isTabActive = isAtRootShell && activeRootTab == SonaDestination.LIBRARY,
                                                    scrollToTopToken = libraryScrollToTopToken,
                                                    extraBottomPadding = bottomOverlayPadding,
                                                )
                                            }

                                            if (shouldComposeSettingsLayer) {
                                                PeerTabLayerContainer(
                                                    layerStateProvider = {
                                                        resolvePeerTabLayerStates(
                                                            activeTab = activeRootTab,
                                                            progress = peerTabProgress.value.coerceIn(0f, 1f),
                                                            isScrubbing = isPeerTabScrubbing,
                                                        ).settings
                                                    },
                                                    graphicsLayerBlock = {
                                                        val tabP = peerTabProgress.value.coerceIn(0f, 1f)
                                                        val rtlSign = if (isRtl) -1f else 1f
                                                        if (useRailNavigation) {
                                                            translationY =
                                                                size.height * SonaNavMotion.PEER_TAB_VERTICAL_ENTER_FRACTION * (1f - tabP)
                                                        } else {
                                                            translationX =
                                                                size.width * SonaNavMotion.PEER_TAB_OFFSET_FRACTION * (1f - tabP) * rtlSign
                                                        }
                                                        alpha = tabP
                                                    },
                                                ) {
                                                    SettingsScreen(
                                                        viewModels = viewModels,
                                                        initialSection = null,
                                                        requestedSection = requestedSettingsSection,
                                                        sectionRequestToken = settingsSectionRequestToken,
                                                        requestCloudCredentialFocus = cloudCredentialFocusRequested && isTwoPaneSettings,
                                                        onCloudCredentialFocusConsumed = {
                                                            cloudCredentialFocusRequested = false
                                                        },
                                                        onOpenSinglePaneSection = { section ->
                                                            pushSubPage(SonaSubPage.SettingsDetail(section), false)
                                                        },
                                                        onCloseToLibrary = { activeRootTab = SonaDestination.LIBRARY },
                                                        isTabActive = isAtRootShell && activeRootTab == SonaDestination.SETTINGS,
                                                        scrollToTopToken = settingsScrollToTopToken,
                                                        bottomOverlayPadding = bottomOverlayPadding,
                                                    )
                                                }
                                            }
                                        }

                                        // Mobile Floating Dock lives inside Depth 0 (Root Shell) so sub-pages
                                        // cover it directly without any extra dock hide/show animation.
                                        SonaFloatingDock(
                                            currentRoute = activeRootTab.route,
                                            currentSectionArg = null,
                                            recordingChrome = recordingChrome,
                                            elapsedMillisFlow = viewModels.recordingElapsedMillisFlow,
                                            showCreateAction = showDockCreateAction,
                                            hideCreateButton = hideAnchorCreateButton && showFloatingDock,
                                            onCreateAnchorBoundsChanged = { bounds ->
                                                if (showFloatingDock &&
                                                    isAtRootShell &&
                                                    (dockAnchorBoundsInRoot == null || recordSheetOpenProgress.value <= 0.002f)
                                                ) {
                                                    dockAnchorBoundsInRoot = bounds
                                                }
                                            },
                                            visible = showFloatingDock,
                                            onDestinationSelected = onDestinationSelected,
                                            onDestinationReselected = onDestinationReselected,
                                            onCreateClick = onCreateClick,
                                            canDragTabs = canDragDockTabs,
                                            onTabScrubStart = {
                                                peerTabScrubGeneration += 1
                                                isPeerTabScrubbing = true
                                                settingsTabVisited = true
                                            },
                                            onTabScrubProgress = { scrubbed ->
                                                peerTabScrubChannel.trySend(scrubbed.coerceIn(0f, 1f))
                                            },
                                            onTabScrubEnd = { progress, velocityPxPerSec, startIndex ->
                                                val velocityThresholdPx = with(density) {
                                                    SonaLiquidMotion.DOCK_SNAP_VELOCITY_THRESHOLD_DP.dp.toPx()
                                                }
                                                val targetIdx = SonaLiquidMotion.resolveDockSnapTarget(
                                                    currentProgress = progress,
                                                    velocityPxPerSec = velocityPxPerSec,
                                                    velocityThresholdPxPerSec = velocityThresholdPx,
                                                    startTabIndex = startIndex,
                                                    tabCount = SonaDestination.entries.size,
                                                )
                                                val targetDest = SonaDestination.entries.getOrNull(targetIdx)
                                                    ?: SonaDestination.LIBRARY
                                                if (targetDest == SonaDestination.SETTINGS) {
                                                    settingsTabVisited = true
                                                    requestedSettingsSection = null
                                                }
                                                activeRootTab = targetDest
                                                val generation = ++peerTabScrubGeneration
                                                tabCoroutineScope.launch {
                                                    try {
                                                        peerTabProgress.animateTo(
                                                            targetValue = targetIdx.toFloat(),
                                                            animationSpec = SonaLiquidMotion.spatialSnappy(),
                                                        )
                                                    } finally {
                                                        if (peerTabScrubGeneration == generation) {
                                                            isPeerTabScrubbing = false
                                                        }
                                                    }
                                                }
                                            },
                                            onQuickSelectDragStart = {
                                                if (showCreateAction && !isRecordingActive) {
                                                    highlightedCreateOption = null
                                                    createMenuExpanded = true
                                                }
                                            },
                                            onQuickSelectDragMove = { pointerRoot ->
                                                val hit = createTargetMenuRectInRoot?.let { rect ->
                                                    SonaCreateMenuGeometry.resolveDragQuickSelectOption(pointerRoot, rect)
                                                }
                                                if (hit != highlightedCreateOption) {
                                                    highlightedCreateOption = hit
                                                    if (hit != null) {
                                                        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                                    }
                                                }
                                            },
                                            onQuickSelectDragEnd = {
                                                val chosen = highlightedCreateOption
                                                highlightedCreateOption = null
                                                createMenuExpanded = false
                                                when (chosen) {
                                                    0 -> onRecordCapsuleClick()
                                                    1 -> onImportAudioClick()
                                                }
                                            },
                                            modifier = Modifier
                                                .align(Alignment.BottomCenter)
                                                .onSizeChanged { size ->
                                                    if (size.height > 0) {
                                                        dockHeightPx = size.height
                                                    }
                                                },
                                        )
                                    }
                                },
                                subPageContent = { page, _, isTopLayer ->
                                    when (page) {
                                        is SonaSubPage.LibraryDetail -> {
                                            var hasRequestedInitialLoad by remember(page.historyId) {
                                                mutableStateOf(false)
                                            }
                                            LaunchedEffect(page.historyId, isTopLayer) {
                                                if (!isTopLayer) return@LaunchedEffect
                                                val currentDetail = viewModels.libraryViewModel.state.value.detail
                                                val detailMatchesPage = when (currentDetail) {
                                                    is LibraryDetailUiState.Loading -> currentDetail.historyId == page.historyId
                                                    is LibraryDetailUiState.Ready -> currentDetail.historyId == page.historyId
                                                    is LibraryDetailUiState.Failed -> currentDetail.historyId == page.historyId
                                                    LibraryDetailUiState.None -> false
                                                }
                                                if (!hasRequestedInitialLoad || !detailMatchesPage) {
                                                    hasRequestedInitialLoad = true
                                                    viewModels.libraryViewModel.loadTranscript(page.historyId)
                                                }
                                            }
                                            LibraryDetailRoute(
                                                historyId = page.historyId,
                                                viewModels = viewModels,
                                                onConfigureLlm = onConfigureLlm,
                                                onConfigureFileRecognition = onConfigureFileRecognition,
                                                onConfigureLocalSpeakerModels = onConfigureLocalSpeakerModels,
                                                isActiveLayer = isTopLayer,
                                                exitRequestToken = if (isTopLayer) detailExitRequestToken else 0,
                                                onExitRequestConsumed = { detailExitRequestToken = 0 },
                                                onExitCancelled = { pendingDetailAction = null },
                                                onNavigateBack = {
                                                    val action = pendingDetailAction
                                                    pendingDetailAction = null
                                                    when (action) {
                                                        null -> popSubPage()
                                                        is PendingDetailAction.OpenHistory -> {
                                                            val popped = SonaSubPageStackPolicy.pop(subPageStack)
                                                            val updated = SonaSubPageStackPolicy.push(
                                                                stack = popped,
                                                                target = SonaSubPage.LibraryDetail(action.historyId),
                                                            )
                                                            updateSubPageStack(updated)
                                                        }

                                                        is PendingDetailAction.SwitchRootTab -> {
                                                            if (action.destination == SonaDestination.SETTINGS) {
                                                                settingsTabVisited = true
                                                                requestedSettingsSection = null
                                                            }
                                                            activeRootTab = action.destination
                                                            clearCloudCredentialFocusIfUnneeded(emptyList())
                                                            updateSubPageStack(emptyList())
                                                        }
                                                    }
                                                },
                                                extraBottomPadding = 0.dp,
                                            )
                                        }

                                        is SonaSubPage.SettingsDetail -> {
                                            SettingsDetailHost(
                                                section = page.section,
                                                isTwoPane = false,
                                                showBack = true,
                                                viewModels = viewModels,
                                                requestCloudCredentialFocus = cloudCredentialFocusRequested &&
                                                    page.section == SettingsSection.ONLINE_MODELS,
                                                onCloudCredentialFocusConsumed = {
                                                    cloudCredentialFocusRequested = false
                                                },
                                                onOpenModelsSettings = { target ->
                                                    pushSubPage(SonaSubPage.SettingsDetail(target), false)
                                                },
                                                onBack = popSubPage,
                                                bottomOverlayPadding = 0.dp,
                                            )
                                        }
                                    }
                                },
                            )

                            // Completed Toast floats above both Root Shell and Sub-Pages
                            Box(
                                modifier = Modifier
                                    .align(Alignment.BottomCenter)
                                    .fillMaxWidth(),
                                contentAlignment = Alignment.BottomCenter,
                            ) {
                                val motionScheme = MaterialTheme.motionScheme
                                val toast = visibleCompletedToast
                                androidx.compose.animation.AnimatedVisibility(
                                    visible = toast != null && !recordingSheetExpanded,
                                    enter = slideInVertically(
                                        initialOffsetY = { it },
                                        animationSpec = motionScheme.defaultSpatialSpec(),
                                    ) + fadeIn(
                                        animationSpec = motionScheme.defaultEffectsSpec(),
                                    ),
                                    exit = slideOutVertically(
                                        targetOffsetY = { it },
                                        animationSpec = motionScheme.fastSpatialSpec(),
                                    ) + fadeOut(
                                        animationSpec = motionScheme.fastEffectsSpec(),
                                    ),
                                ) {
                                    if (toast != null) {
                                        RecordingCompletedToast(
                                            completed = toast,
                                            onView = { openCompletedHistory(toast.historyId) },
                                            modifier = if (showFloatingDock && isAtRootShell) {
                                                Modifier
                                                    .padding(bottom = bottomOverlayPadding)
                                                    .padding(horizontal = 16.dp, vertical = 2.dp)
                                            } else {
                                                Modifier
                                                    .windowInsetsPadding(WindowInsets.navigationBars)
                                                    .padding(horizontal = 16.dp, vertical = 12.dp)
                                            },
                                        )
                                    }
                                }
                            }
                        }
                    }
                }

                if (!isRecordingActive &&
                    !recordingSheetExpanded &&
                    (showCreateAction || isCreateOverlayActive) &&
                    (showFloatingDock || showNavigationRail)
                ) {
                    SonaCreateMenuOverlay(
                        expanded = createMenuVisible,
                        morphProgress = createMenuMorphProgress,
                        anchorBoundsInRoot = createAnchorBoundsInRoot,
                        placement = SonaAdaptiveNavigationPolicy.resolveCreateMenuPlacement(chromeMode),
                        highlightedOptionIndex = highlightedCreateOption,
                        onTargetMenuRectChanged = { createTargetMenuRectInRoot = it },
                        onDismiss = {
                            highlightedCreateOption = null
                            createMenuExpanded = false
                        },
                        onReopen = { createMenuExpanded = true },
                        onStartLiveRecording = {
                            highlightedCreateOption = null
                            createMenuExpanded = false
                            onRecordCapsuleClick()
                        },
                        onStartBatchTranscription = {
                            highlightedCreateOption = null
                            createMenuExpanded = false
                            onImportAudioClick()
                        },
                    )
                }

                // Full-Screen Live Recording Sheet Overlay (continuous gesture-to-exit handoff)
                if (isRecordSheetOverlayActive) {
                    Box(
                        modifier = Modifier
                            .fillMaxSize()
                            .drawBehind {
                                val scrimAlpha = (0.28f * recordSheetOpenProgress.value).coerceIn(0f, 0.28f)
                                if (scrimAlpha > 0.001f) {
                                    drawRect(Color.Black.copy(alpha = scrimAlpha))
                                }
                            },
                    )
                    RecordSheetHost(
                        viewModels = viewModels,
                        isExpanded = recordingSheetExpanded,
                        openProgressProvider = { recordSheetOpenProgress.value },
                        persistedSegments = lastSegmentsHolder.segments,
                        completedToast = visibleCompletedToast,
                        autoStartRequestToken = autoStartRequestToken,
                        hasRequestedMicPermission = hasRequestedMicPermission,
                        hasRequestedNotificationPermission = hasRequestedNotificationPermission,
                        onMicPermissionRequested = { hasRequestedMicPermission = true },
                        onNotificationPermissionRequested = { hasRequestedNotificationPermission = true },
                        onConfigureCredential = onConfigureCredential,
                        onConfigureOnlineProvider = { providerId ->
                            navigateToSettingsSection(SettingsSection.ONLINE_MODELS, true, providerId)
                        },
                        onConfigureRecognition = onConfigureRecognition,
                        onViewCompleted = openCompletedHistory,
                        onMinimize = { recordingSheetExpanded = false },
                    )
                }

                AppUpdateRootSheetHost(
                    viewModels = viewModels,
                    onNavigateToAbout = openAppUpdateAbout,
                )
            }
        }
    }
}

private data class AppUpdateRootOverlaySlice(
    val build: AppBuildInfo,
    val releaseNotesSheet: ReleaseNotesSheetState?,
    val showCellularConfirmDialog: Boolean,
    val showInstallPermissionDialog: Boolean,
    val cellularAssetSizeBytes: Long?,
    val sheetPrimaryStatus: AboutUpdateStatus,
    val isDownloadingOrVerifying: Boolean,
    val isError: Boolean,
)

@Composable
private fun AppUpdateRootSheetHost(
    viewModels: SonaAppViewModels,
    onNavigateToAbout: () -> Unit,
) {
    val aboutVm = viewModels.aboutSettingsViewModel
    val initialSlice = remember(aboutVm) {
        val current = aboutVm.state.value
        AppUpdateRootOverlaySlice(
            build = current.build,
            releaseNotesSheet = current.releaseNotesSheet,
            showCellularConfirmDialog = current.showCellularConfirmDialog,
            showInstallPermissionDialog = current.showInstallPermissionDialog,
            cellularAssetSizeBytes = (current.updateStatus as? AboutUpdateStatus.UpdateAvailable)
                ?.matchingAsset?.sizeBytes,
            sheetPrimaryStatus = when (val status = current.updateStatus) {
                is AboutUpdateStatus.Downloading -> AboutUpdateStatus.Idle
                else -> status
            },
            isDownloadingOrVerifying = current.updateStatus is AboutUpdateStatus.Downloading ||
                current.updateStatus is AboutUpdateStatus.Verifying,
            isError = current.updateStatus is AboutUpdateStatus.Error,
        )
    }
    val overlayFlow = remember(aboutVm) {
        aboutVm.state
            .map { current ->
                AppUpdateRootOverlaySlice(
                    build = current.build,
                    releaseNotesSheet = current.releaseNotesSheet,
                    showCellularConfirmDialog = current.showCellularConfirmDialog,
                    showInstallPermissionDialog = current.showInstallPermissionDialog,
                    cellularAssetSizeBytes = (current.updateStatus as? AboutUpdateStatus.UpdateAvailable)
                        ?.matchingAsset?.sizeBytes,
                    sheetPrimaryStatus = when (val status = current.updateStatus) {
                        is AboutUpdateStatus.Downloading -> AboutUpdateStatus.Idle
                        else -> status
                    },
                    isDownloadingOrVerifying = current.updateStatus is AboutUpdateStatus.Downloading ||
                        current.updateStatus is AboutUpdateStatus.Verifying,
                    isError = current.updateStatus is AboutUpdateStatus.Error,
                )
            }
            .distinctUntilChanged()
    }
    val overlay by overlayFlow.collectAsStateWithLifecycle(initialValue = initialSlice)
    var navigateOnDownloadError by remember { mutableStateOf(false) }
    var sawActiveDownloadOrPrompt by remember { mutableStateOf(false) }

    LaunchedEffect(
        overlay.isError,
        overlay.isDownloadingOrVerifying,
        overlay.showCellularConfirmDialog,
        overlay.sheetPrimaryStatus,
        navigateOnDownloadError,
    ) {
        if (!navigateOnDownloadError) {
            sawActiveDownloadOrPrompt = false
        } else if (overlay.isError) {
            navigateOnDownloadError = false
            sawActiveDownloadOrPrompt = false
            onNavigateToAbout()
        } else if (overlay.isDownloadingOrVerifying || overlay.showCellularConfirmDialog) {
            sawActiveDownloadOrPrompt = true
        } else if (sawActiveDownloadOrPrompt || overlay.sheetPrimaryStatus is AboutUpdateStatus.ReadyToInstall) {
            navigateOnDownloadError = false
            sawActiveDownloadOrPrompt = false
        }
    }

    overlay.releaseNotesSheet?.let { sheetState ->
        key(sheetState.source, sheetState.version) {
            ReleaseNotesSheet(
                sheetState = sheetState,
                build = overlay.build,
                updateStatus = overlay.sheetPrimaryStatus,
                onDismiss = aboutVm::closeReleaseNotesSheet,
                onDownloadUpdate = {
                    navigateOnDownloadError = true
                    sawActiveDownloadOrPrompt = false
                    aboutVm.startDownload()
                },
                onInstallUpdate = {
                    val result = aboutVm.installDownloadedApk()
                    if (result == InstallTriggerResult.FAILED || result == InstallTriggerResult.NOT_READY) {
                        onNavigateToAbout()
                    }
                },
            )
        }
    }

    if (overlay.showCellularConfirmDialog) {
        var pendingConfirm by remember { mutableStateOf(false) }
        SonaSnapSheet(
            onDismissRequest = {
                if (pendingConfirm) {
                    pendingConfirm = false
                    navigateOnDownloadError = true
                    sawActiveDownloadOrPrompt = false
                    aboutVm.confirmCellularDownload()
                } else {
                    navigateOnDownloadError = false
                    sawActiveDownloadOrPrompt = false
                    aboutVm.dismissCellularConfirmDialog()
                }
            },
            title = stringResource(R.string.about_cellular_confirm_title),
            footer = { dismissWithAnimation ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    OutlinedButton(
                        onClick = dismissWithAnimation,
                        shape = RoundedCornerShape(16.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(stringResource(R.string.action_cancel))
                    }
                    Button(
                        onClick = {
                            pendingConfirm = true
                            dismissWithAnimation()
                        },
                        shape = RoundedCornerShape(16.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(stringResource(R.string.about_cellular_confirm_action))
                    }
                }
            },
        ) {
            val sizeBytes = overlay.cellularAssetSizeBytes
            Text(
                text = if (sizeBytes != null) {
                    stringResource(
                        R.string.about_cellular_confirm_body_size,
                        formatByteSize(sizeBytes),
                    )
                } else {
                    stringResource(R.string.about_cellular_confirm_body)
                },
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }

    if (overlay.showInstallPermissionDialog) {
        var pendingOpenSettings by remember { mutableStateOf(false) }
        SonaSnapSheet(
            onDismissRequest = {
                if (pendingOpenSettings) {
                    pendingOpenSettings = false
                    aboutVm.openInstallPermissionSettings()
                } else {
                    aboutVm.dismissInstallPermissionDialog()
                }
            },
            title = stringResource(R.string.about_install_permission_title),
            footer = { dismissWithAnimation ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    OutlinedButton(
                        onClick = dismissWithAnimation,
                        shape = RoundedCornerShape(16.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(stringResource(R.string.action_cancel))
                    }
                    Button(
                        onClick = {
                            pendingOpenSettings = true
                            dismissWithAnimation()
                        },
                        shape = RoundedCornerShape(16.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(stringResource(R.string.about_install_permission_action))
                    }
                }
            },
        ) {
            Text(
                text = stringResource(R.string.about_install_permission_body),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun LibraryTabRoute(
    viewModels: SonaAppViewModels,
    onOpenItem: (String) -> Unit,
    onConfigureRecognition: () -> Unit,
    onConfigureLlm: () -> Unit,
    onOpenAppUpdate: () -> Unit,
    onOpenSyncSettings: () -> Unit,
    isTabActive: Boolean,
    scrollToTopToken: Int,
    extraBottomPadding: Dp,
) {
    val initialLibraryState = remember(viewModels) {
        viewModels.libraryViewModel.state.value.withoutPlaybackTicks()
    }
    val libraryState by viewModels.libraryNonPlaybackFlow.collectAsStateWithLifecycle(
        initialValue = initialLibraryState,
    )
    val updateBannerFlow = remember(viewModels.aboutSettingsViewModel) {
        viewModels.aboutSettingsViewModel.state
            .map { aboutState ->
                if (!aboutState.showStartupBanner) {
                    null
                } else {
                    when (val update = aboutState.updateStatus) {
                        is AboutUpdateStatus.UpdateAvailable -> StartupUpdateBannerState(
                            versionName = update.release.versionName,
                            stage = StartupUpdateBannerStage.AVAILABLE,
                        )
                        is AboutUpdateStatus.Downloading -> {
                            val total = update.totalBytes ?: 0L
                            val fraction = if (total > 0L) {
                                (update.downloadedBytes.toFloat() / total.toFloat()).coerceIn(0f, 1f)
                            } else {
                                null
                            }
                            val label = if (total > 0L) {
                                val pct = ((update.downloadedBytes * 100) / total).toInt().coerceIn(0, 100)
                                "${formatByteSize(update.downloadedBytes)} / ${formatByteSize(total)} ($pct%)"
                            } else if (update.downloadedBytes > 0L) {
                                formatByteSize(update.downloadedBytes)
                            } else {
                                null
                            }
                            StartupUpdateBannerState(
                                versionName = update.release.versionName,
                                stage = StartupUpdateBannerStage.DOWNLOADING,
                                progressFraction = fraction,
                                progressLabel = label,
                            )
                        }
                        is AboutUpdateStatus.Verifying -> StartupUpdateBannerState(
                            versionName = update.release.versionName,
                            stage = StartupUpdateBannerStage.VERIFYING,
                        )
                        is AboutUpdateStatus.ReadyToInstall -> StartupUpdateBannerState(
                            versionName = update.release.versionName,
                            stage = StartupUpdateBannerStage.READY,
                        )
                        else -> null
                    }
                }
            }
            .distinctUntilChanged()
    }
    val syncState by viewModels.syncSettingsViewModel.state.collectAsStateWithLifecycle()
    val libraryVm = viewModels.libraryViewModel

    LibraryScreen(
        state = libraryState,
        onRefresh = libraryVm::refresh,
        onLoadMore = libraryVm::loadNextPage,
        onRetry = libraryVm::retryList,
        onOpenItem = onOpenItem,
        onSearchChanged = libraryVm::setSearchQuery,
        onScopeChanged = libraryVm::setScope,
        onFilterChanged = libraryVm::setFilter,
        onDateChanged = libraryVm::setDateFilter,
        onSortChanged = libraryVm::setSortOrder,
        onToggleSelection = libraryVm::toggleSelection,
        onClearSelection = libraryVm::clearSelection,
        onSelectAllMatching = libraryVm::selectAllMatching,
        onSummarizeSelected = libraryVm::summarizeSelected,
        onCancelBatchSummary = libraryVm::cancelBatchSummary,
        onDismissBatchSummary = libraryVm::dismissBatchSummary,
        onConfigureLlm = onConfigureLlm,
        onPreviewRetranscription = libraryVm::previewRetranscription,
        onConfirmRetranscription = { engine, options ->
            libraryVm.confirmRetranscription(engine, options)
        },
        onDismissRetranscription = libraryVm::dismissRetranscription,
        onPrepareArchive = libraryVm::prepareArchive,
        onFinishArchive = libraryVm::finishArchive,
        onCancelArchive = libraryVm::cancelArchive,
        onDismissExport = libraryVm::dismissExportResult,
        onTrashSelected = libraryVm::trashSelected,
        onRestoreSelected = libraryVm::restoreSelected,
        onPurgeSelected = libraryVm::purgeSelected,
        onTrashItem = libraryVm::trashItem,
        onRestoreItem = libraryVm::restoreItem,
        onMoveSelectedToProject = libraryVm::setProjectForSelected,
        onCreateProject = { libraryVm.createProject(it) },
        onUpdateProject = libraryVm::updateProject,
        onMoveProject = libraryVm::moveProject,
        onDeleteProject = libraryVm::deleteProject,
        onRetryAudioImportJob = libraryVm::retryAudioImport,
        onCancelAudioImportJob = libraryVm::cancelAudioImportJob,
        onDismissFailedImport = libraryVm::dismissAudioImportFailure,
        onConfigureRecognition = onConfigureRecognition,
        startupUpdateBannerFlow = updateBannerFlow,
        onOpenAppUpdate = {
            val status = viewModels.aboutSettingsViewModel.state.value.updateStatus
            val notes = when (status) {
                is AboutUpdateStatus.UpdateAvailable -> status.release.notes
                is AboutUpdateStatus.ReadyToInstall -> status.release.notes
                else -> null
            }
            if (ReleaseNotesParser.sanitizeReleaseNotes(notes) != null) {
                viewModels.aboutSettingsViewModel.openReleaseNotesForCurrentUpdate()
            } else {
                onOpenAppUpdate()
            }
        },
        onInstallAppUpdate = {
            val result = viewModels.aboutSettingsViewModel.installDownloadedApk()
            if (result == InstallTriggerResult.FAILED || result == InstallTriggerResult.NOT_READY) {
                onOpenAppUpdate()
            }
        },
        onDismissAppUpdate = viewModels.aboutSettingsViewModel::dismissBannerForSession,
        syncState = syncState,
        onRunSync = viewModels.syncSettingsViewModel::runNow,
        onOpenSyncSettings = onOpenSyncSettings,
        isTabActive = isTabActive,
        scrollToTopToken = scrollToTopToken,
        extraBottomPadding = extraBottomPadding,
    )
}

@Composable
private fun LibraryDetailRoute(
    historyId: String,
    viewModels: SonaAppViewModels,
    onConfigureLlm: () -> Unit,
    onConfigureFileRecognition: () -> Unit,
    onConfigureLocalSpeakerModels: () -> Unit,
    isActiveLayer: Boolean,
    exitRequestToken: Int,
    onExitRequestConsumed: () -> Unit,
    onExitCancelled: () -> Unit,
    onNavigateBack: () -> Unit,
    extraBottomPadding: Dp,
) {
    val initialLibraryState = remember(viewModels) {
        viewModels.libraryViewModel.state.value.withoutPlaybackTicks()
    }
    val libraryState by viewModels.libraryNonPlaybackFlow.collectAsStateWithLifecycle(
        initialValue = initialLibraryState,
    )
    val playbackHistoryId by viewModels.libraryPlaybackHistoryIdFlow.collectAsStateWithLifecycle(
        initialValue = null,
    )
    val libraryVm = viewModels.libraryViewModel
    val initialReadingPreferences = remember(viewModels) {
        viewModels.appearanceSettingsViewModel.state.value.readingPreferences
    }
    val readingPreferences by viewModels.readingPreferencesFlow.collectAsStateWithLifecycle(
        initialValue = initialReadingPreferences,
    )

    val resolvedItem = libraryState.items.firstOrNull { it.historyId == historyId }
        ?: libraryState.detailItem?.takeIf { it.historyId == historyId }
    val task = libraryState.activeTranscription(historyId) ?: libraryState.audioImportQueue.tasks.firstOrNull {
        it.historyId == historyId && it.status == AudioImportTaskStatus.FAILED
    }
    RetranscriptionSheet(
        state = libraryState,
        detailId = historyId,
        onConfigureRecognition = onConfigureFileRecognition,
        onConfirmRetranscription = { engine, options ->
            libraryVm.confirmRetranscription(engine, options)
        },
        onDismissRetranscription = libraryVm::dismissRetranscription,
        onConfigureLocalSpeakerModels = onConfigureLocalSpeakerModels,
    )

    libraryState.speakerReview?.takeIf { it.detail.historyId == historyId && it.detail === libraryState.detail }?.let { panel ->
        SpeakerReviewSheet(
            panel = panel,
            busy = libraryState.operationInProgress,
            canApply = libraryState.canApplyTranscriptChange,
            failed = libraryState.operationError,
            onLoad = { libraryVm.openSpeakerReview(historyId, panel.target?.id, it) },
            onChange = libraryVm::applySpeakerChange,
            onPlay = if (resolvedItem?.audioAvailable == true || playbackHistoryId == historyId) libraryVm::playFrom else null,
            onPause = libraryVm::pausePlayback,
            onDismiss = libraryVm::closeSpeakerReview,
            onDismissEnrollmentError = libraryVm::dismissSpeakerEnrollmentError,
            onEnrollVoiceprint = if (resolvedItem?.audioAvailable == true) {
                { segment, profileId, newName ->
                    libraryVm.enrollSpeakerSampleFromSegment(segment, profileId, newName)
                }
            } else {
                null
            },
        )
    }

    LibraryDetailScreen(
        historyId = historyId,
        item = resolvedItem,
        detail = libraryState.detail,
        transcriptionTask = task,
        onDismissTask = libraryVm::dismissAudioImportFailure,
        onCancelTask = libraryVm::cancelAudioImportJob,
        onConfigureFileRecognition = onConfigureFileRecognition,
        projects = libraryState.projects,
        snapshots = libraryState.snapshots,
        snapshotPreview = libraryState.snapshotPreview,
        canApplyTranscriptChange = libraryState.canApplyTranscriptChange,
        transcriptConflict = libraryState.transcriptConflict,
        onApplyPreview = libraryVm::applyPreview,
        onReviewSpeakers = { libraryVm.openSpeakerReview(historyId, it) },
        onPreviewReplacements = { libraryVm.previewReplacements(historyId) },
        operationInProgress = libraryState.operationInProgress,
        operationError = libraryState.operationError,
        onRetry = { libraryVm.loadTranscript(historyId) },
        onTranscribeWithCurrentEngine = libraryVm::transcribeWithCurrentEngine,
        onUpdateTitle = { title -> libraryVm.updateTitle(historyId, title) },
        onUpdateProject = { projectId -> libraryVm.updateItemProject(historyId, projectId) },
        onCreateProject = { libraryVm.createProject(it, assignTo = historyId) },
        onLoadSnapshot = { snapshotId -> libraryVm.loadSnapshot(historyId, snapshotId) },
        onCreateSnapshot = { label -> libraryVm.createManualSnapshot(historyId, label) },
        onToggleSnapshotPin = { snapshot -> libraryVm.toggleSnapshotPin(historyId, snapshot) },
        onUpdateSnapshotLabel = { snapshotId, label -> libraryVm.updateSnapshotLabel(historyId, snapshotId, label) },
        onDeleteSnapshot = { snapshotId -> libraryVm.deleteSnapshot(historyId, snapshotId) },
        onCloseSnapshot = libraryVm::closeSnapshot,
        onExportTranscript = libraryVm::exportTranscript,
        onExportAudio = libraryVm::exportAudio,
        onExportSummary = libraryVm::exportSummary,
        playbackHistoryId = playbackHistoryId,
        playbackFlow = viewModels.libraryPlaybackFlow,
        editor = libraryState.editor,
        llm = libraryState.llm,
        onSummarize = libraryVm::summarizeCurrent,
        onTranslate = libraryVm::translateCurrent,
        onPolish = libraryVm::polishCurrent,
        onCancelLlm = libraryVm::cancelLlm,
        onRetryLlm = libraryVm::retryLlm,
        aiWorkspaceOptionsActions = viewModels.aiWorkspaceOptionsActions,
        onConfigureLlm = onConfigureLlm,
        onClearLlmConfigurationPrompt = libraryVm::clearLlmConfigurationPrompt,
        appLanguage = viewModels.appLanguageProvider(),
        isActiveLayer = isActiveLayer,
        exitRequestToken = exitRequestToken,
        onExitRequestConsumed = onExitRequestConsumed,
        onExitCancelled = onExitCancelled,
        onNavigateBack = onNavigateBack,
        onTogglePlayback = libraryVm::togglePlayback,
        onSeekPlayback = libraryVm::seekPlayback,
        onPlayFrom = libraryVm::playFrom,
        onSkipPlayback = libraryVm::skipPlayback,
        onSetPlaybackSpeed = libraryVm::setPlaybackSpeed,
        onPausePlayback = libraryVm::pausePlayback,
        onReleasePlayback = { libraryVm.releasePlayback(historyId) },
        onStartEditing = { segmentId -> libraryVm.startEditing(historyId, segmentId) },
        onEditSegment = libraryVm::editSegment,
        onUpdateText = libraryVm::updateSegmentText,
        onUpdateTranslation = libraryVm::updateSegmentTranslation,
        onDeleteSegment = libraryVm::deleteSegment,
        onMergeSegment = libraryVm::mergeNextSegment,
        onSplitSegment = libraryVm::splitSegment,
        onUndoEdit = libraryVm::undoEdit,
        onRedoEdit = libraryVm::redoEdit,
        onSaveEdit = libraryVm::saveEdit,
        onDiscardEdit = libraryVm::discardEdit,
        onFlushEdit = libraryVm::persistEditDraft,
        readingPreferences = readingPreferences,
        onUpdateReadingPreferences = viewModels.appearanceSettingsViewModel::updateReadingPreferences,
        extraBottomPadding = extraBottomPadding,
    )
}

@Composable
private fun RecordSheetHost(
    viewModels: SonaAppViewModels,
    isExpanded: Boolean,
    openProgressProvider: () -> Float,
    persistedSegments: List<TranscriptSegment>,
    completedToast: LiveRecordingState.Completed?,
    autoStartRequestToken: Int,
    hasRequestedMicPermission: Boolean,
    hasRequestedNotificationPermission: Boolean,
    onMicPermissionRequested: () -> Unit,
    onNotificationPermissionRequested: () -> Unit,
    onConfigureCredential: () -> Unit,
    onConfigureOnlineProvider: (String) -> Unit,
    onConfigureRecognition: () -> Unit,
    onViewCompleted: (String) -> Unit,
    onMinimize: () -> Unit,
) {
    val bootstrapState by viewModels.bootstrapViewModel.bootstrapState.collectAsStateWithLifecycle()
    val initialRecordingState = remember(viewModels) {
        viewModels.recordingViewModel.state.value.withoutHighFrequencyTicks()
    }
    val recordingState by viewModels.recordingNonTickStateFlow.collectAsStateWithLifecycle(
        initialValue = initialRecordingState,
    )
    val onlineModelsState by viewModels.onlineModelsViewModel.uiState.collectAsStateWithLifecycle()
    val recognitionSettings by viewModels.recognitionSettingsViewModel.uiState.collectAsStateWithLifecycle()

    LaunchedEffect(Unit) {
        viewModels.onlineModelsViewModel.ensureCatalogLoaded()
    }

    RecordScreen(
        bootstrapState = bootstrapState,
        recordingState = recordingState,
        elapsedMillisFlow = viewModels.recordingElapsedMillisFlow,
        audioBandsFlow = viewModels.recordingAudioBandsFlow,
        onlineModelsState = onlineModelsState,
        recognitionSettings = recognitionSettings,
        isExpanded = isExpanded,
        openProgressProvider = openProgressProvider,
        persistedSegments = persistedSegments,
        completedToast = completedToast,
        autoStartRequestToken = autoStartRequestToken,
        hasRequestedMicPermission = hasRequestedMicPermission,
        hasRequestedNotificationPermission = hasRequestedNotificationPermission,
        onMicPermissionRequested = onMicPermissionRequested,
        onNotificationPermissionRequested = onNotificationPermissionRequested,
        onRetryBootstrap = viewModels.bootstrapViewModel::refresh,
        onStartRecording = {
            viewModels.recordingViewModel.startRecording(viewModels.libraryViewModel.state.value.recordingProject)
        },
        onPauseRecording = viewModels.recordingViewModel::pauseRecording,
        onResumeRecording = viewModels.recordingViewModel::resumeRecording,
        onStopRecording = viewModels.recordingViewModel::stopRecording,
        onSelectLiveModel = { selection ->
            viewModels.recognitionSettingsViewModel.selectModel(AsrSelectionSlot.LIVE, selection)
        },
        onConfigureCredential = onConfigureCredential,
        onConfigureOnlineProvider = onConfigureOnlineProvider,
        onConfigureRecognition = onConfigureRecognition,
        onViewCompleted = onViewCompleted,
        onMinimize = onMinimize,
    )
}

internal fun settingsRoute(section: SettingsSection): String =
    "${SonaDestination.SETTINGS.route}?$SETTINGS_SECTION_ARGUMENT=${section.route}"

internal fun libraryDetailRoute(historyId: String): String {
    require(historyId.isNotBlank()) { "History ID must not be blank." }
    val encodedHistoryId = URLEncoder.encode(historyId, StandardCharsets.UTF_8.name())
        .replace("+", "%20")
    return "${SonaDestination.LIBRARY.route}/$encodedHistoryId"
}

internal const val LIBRARY_HISTORY_ID_ARGUMENT = "historyId"
internal const val LIBRARY_DETAIL_ROUTE = "library/{$LIBRARY_HISTORY_ID_ARGUMENT}"
