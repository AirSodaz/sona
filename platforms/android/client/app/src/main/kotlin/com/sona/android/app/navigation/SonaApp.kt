package com.sona.android.app.navigation

import androidx.activity.compose.PredictiveBackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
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
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.adaptive.currentWindowAdaptiveInfoV2
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import androidx.navigation.NavBackStackEntry
import androidx.navigation.NavType
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.navArgument
import com.sona.android.app.feature.bootstrap.SonaBootstrapUiState
import com.sona.android.app.feature.library.AiWorkspaceOptionsActions
import com.sona.android.app.feature.library.LibraryDetailScreen
import com.sona.android.app.feature.library.LibraryScreen
import com.sona.android.app.feature.library.LibraryUiState
import com.sona.android.app.feature.recording.RecordScreen
import com.sona.android.app.feature.recording.RecordingCompletedToast
import com.sona.android.app.feature.settings.AboutSettingsUiState
import com.sona.android.app.feature.settings.AboutUpdateStatus
import com.sona.android.app.feature.settings.AppLanguage
import com.sona.android.app.feature.settings.AppearanceSettingsUiState
import com.sona.android.app.feature.settings.GeneralDiagnosticsUiState
import com.sona.android.app.feature.settings.LlmSettingsActions
import com.sona.android.app.feature.settings.LlmSettingsUiState
import com.sona.android.app.feature.settings.OnlineModelsUiState
import com.sona.android.app.feature.settings.RecognitionSettingsUiState
import com.sona.android.app.feature.settings.SettingsScreen
import com.sona.android.app.feature.settings.SettingsSection
import com.sona.android.app.feature.settings.SyncExtendedActions
import com.sona.android.app.feature.settings.SyncSettingsUiState
import com.sona.android.app.feature.settings.VocabularySettingsActions
import com.sona.android.app.feature.settings.VocabularySettingsUiState
import com.sona.android.app.ui.theme.SonaTheme
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.ColorPalettePreset
import com.sona.android.application.settings.ContrastLevel
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.PaletteStyle
import com.sona.android.application.settings.ThemeMode
import com.sona.android.application.data.TranscriptExportFormat
import com.sona.android.application.data.TranscriptExportMode
import com.sona.android.application.library.HistoryDateFilter
import com.sona.android.application.library.HistoryFilterType
import com.sona.android.application.library.HistoryItem
import com.sona.android.application.library.HistoryScope
import com.sona.android.application.library.HistorySortOrder
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.LiveRecordingState
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.sync.DiscoveredVaultSummary
import com.sona.android.application.sync.PairingSecretMode
import com.sona.android.application.sync.SyncConflictResolution
import com.sona.android.application.sync.SyncPairingPayload
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncProviderConfig
import com.sona.android.application.sync.SyncScopeConfig
import java.net.URLEncoder
import java.nio.charset.StandardCharsets
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.abs
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun SonaApp(
    bootstrapState: SonaBootstrapUiState,
    recordingState: LiveRecordingState,
    libraryState: LibraryUiState,
    appearanceState: AppearanceSettingsUiState,
    onlineModelsState: OnlineModelsUiState = OnlineModelsUiState(),
    recognitionSettingsState: RecognitionSettingsUiState,
    syncState: SyncSettingsUiState,
    generalDiagnosticsState: GeneralDiagnosticsUiState = GeneralDiagnosticsUiState(),
    aboutState: AboutSettingsUiState,
    llmState: LlmSettingsUiState = LlmSettingsUiState(),
    vocabularyState: VocabularySettingsUiState = VocabularySettingsUiState(),
    appLanguage: AppLanguage,
    onAppLanguageChanged: (AppLanguage) -> Unit,
    onThemeModeChanged: (ThemeMode) -> Unit = {},
    onPureBlackDarkChanged: (Boolean) -> Unit = {},
    onSelectSystemDynamicColor: () -> Unit = {},
    onSelectPalettePreset: (ColorPalettePreset) -> Unit = {},
    onCustomSeedColorChanged: (Int) -> Unit = {},
    onPaletteStyleChanged: (PaletteStyle) -> Unit = {},
    onContrastLevelChanged: (ContrastLevel) -> Unit = {},
    onAboutDisposed: () -> Unit = {},
    onCheckForUpdates: () -> Unit,
    onDownloadUpdate: () -> Unit = {},
    onCancelUpdateDownload: () -> Unit = {},
    onInstallUpdate: () -> Unit = {},
    onIgnoreUpdate: () -> Unit = {},
    onClearIgnoredUpdate: () -> Unit = {},
    onConfirmCellularUpdateDownload: () -> Unit = {},
    onDismissCellularUpdateDownload: () -> Unit = {},
    onOpenInstallPermissionSettings: () -> Unit = {},
    onDismissInstallPermissionDialog: () -> Unit = {},
    onRetryUpdateWithMirror: (GitHubMirrorStrategy) -> Unit = {},
    onDismissStartupUpdateBanner: () -> Unit = {},
    onGeneralDiagnosticsShown: () -> Unit = {},
    onAutoCheckUpdatesChanged: (Boolean) -> Unit = {},
    onGitHubMirrorChanged: (GitHubMirrorStrategy) -> Unit = {},
    onGitHubCustomMirrorUrlChanged: (String?) -> Unit = {},
    onHuggingFaceMirrorChanged: (HuggingFaceMirrorStrategy) -> Unit = {},
    onHuggingFaceCustomMirrorUrlChanged: (String?) -> Unit = {},
    onMeteredDownloadPolicyChanged: (MeteredDownloadPolicy) -> Unit = {},
    onRefreshNetworkStatus: () -> Unit = {},
    onLogLevelChanged: (AppLogLevel) -> Unit = {},
    onRefreshDiagnostics: () -> Unit = {},
    onClearTempCaches: () -> Unit = {},
    onExportLogs: (String) -> Unit = {},
    onClearLogs: () -> Unit = {},
    onBuildDiagnosticReport: () -> String = { "" },
    onDismissGeneralNotice: () -> Unit = {},
    onRetryBootstrap: () -> Unit,
    onStartRecording: () -> Unit,
    onPauseRecording: () -> Unit = {},
    onResumeRecording: () -> Unit = {},
    onStopRecording: () -> Unit,
    onRefreshLibrary: () -> Unit,
    onSilentRefreshLibrary: () -> Unit = onRefreshLibrary,
    onLoadMoreLibrary: () -> Unit,
    onRetryLibrary: () -> Unit,
    onLoadLibraryTranscript: (String) -> Unit,
    onLibrarySearchChanged: (String) -> Unit,
    onLibraryScopeChanged: (HistoryScope) -> Unit,
    onLibraryFilterChanged: (HistoryFilterType) -> Unit,
    onLibraryDateChanged: (HistoryDateFilter) -> Unit,
    onLibrarySortChanged: (HistorySortOrder) -> Unit,
    onToggleLibrarySelection: (String) -> Unit,
    onClearLibrarySelection: () -> Unit,
    onTrashLibrarySelection: () -> Unit,
    onRestoreLibrarySelection: () -> Unit,
    onPurgeLibrarySelection: () -> Unit,
    onTrashLibraryItem: (String) -> Unit = {},
    onRestoreLibraryItem: (String) -> Unit = {},
    onMoveSelectedToProject: (String?) -> Unit,
    onUpdateHistoryTitle: (String, String) -> Unit,
    onUpdateHistoryProject: (String, String?) -> Unit,
    onCreateHistoryProject: (String) -> Unit,
    onRenameHistoryProject: (String, String) -> Unit = { _, _ -> },
    onDeleteHistoryProject: (String) -> Unit = {},
    onLoadTranscriptSnapshot: (String, String) -> Unit,
    onCloseTranscriptSnapshot: () -> Unit,
    onSummarizeLibrary: () -> Unit = {},
    onTranslateLibrary: (String, String?) -> Unit = { _, _ -> },
    onPolishLibrary: () -> Unit = {},
    onRetryLibraryLlm: () -> Unit = {},
    aiWorkspaceOptionsActions: AiWorkspaceOptionsActions = AiWorkspaceOptionsActions(),
    onClearLibraryLlmConfigurationPrompt: () -> Unit = {},
    onExportTranscript: (String, TranscriptExportFormat, TranscriptExportMode) -> Unit,
    onTogglePlayback: () -> Unit,
    onSeekPlayback: (Long) -> Unit,
    onSkipPlayback: (Long) -> Unit,
    onSetPlaybackSpeed: (Float) -> Unit,
    onPausePlayback: () -> Unit,
    onReleasePlayback: () -> Unit,
    onStartTranscriptEdit: (String, String?) -> Unit,
    onEditTranscriptSegment: (String?) -> Unit,
    onUpdateTranscriptText: (String, String) -> Unit,
    onUpdateTranscriptTranslation: (String, String) -> Unit,
    onDeleteTranscriptSegment: (String) -> Unit,
    onMergeTranscriptSegment: (String) -> Unit,
    onSplitTranscriptSegment: (String, String, String, String?, String?) -> Unit,
    onUndoTranscriptEdit: () -> Unit,
    onRedoTranscriptEdit: () -> Unit,
    onSaveTranscriptEdit: () -> Unit,
    onDiscardTranscriptEdit: () -> Unit,
    onFlushTranscriptEdit: () -> Unit,
    onTranscribeWithCloud: (HistoryItem) -> Unit,
    onImportAudio: (String) -> Unit,
    onCancelAudioImport: () -> Unit,
    onCancelAudioImportJob: (String) -> Unit = { onCancelAudioImport() },
    onDismissFailedAudioImport: (String?) -> Unit = {},
    onTranscribeWithCurrentEngine: (HistoryItem) -> Unit,
    onCloudProviderSelected: (String) -> Unit,
    onOpenOnlineProvider: (String) -> Unit = onCloudProviderSelected,
    onCloudApiKeyInputChanged: (String) -> Unit,
    onSaveCloudApiKey: (String) -> Unit,
    onClearCloudApiKey: (String) -> Unit,
    onUpdateOnlineProviderField: (String, String, String) -> Unit = { _, _, _ -> },
    onSetOnlineModelAdded: (String, String, Boolean) -> Unit = { _, _, _ -> },
    onTestOnlineModelConnection: (String, String) -> Unit = { _, _ -> },
    onSelectModel: (AsrSelectionSlot, AsrModelSelection?) -> Unit,
    onDownloadLocalModel: (String) -> Unit,
    onConfirmMeteredModelDownload: () -> Unit = {},
    onDismissMeteredModelDialogs: () -> Unit = {},
    onValidateLocalModel: (String) -> Unit,
    onDeleteLocalModel: (String) -> Unit,
    onRefreshRecognitionCatalog: () -> Unit,
    onRefreshSync: () -> Unit,
    onTestSyncProvider: (SyncProviderConfig) -> Unit,
    onCreateSync: (SyncProviderConfig, SyncPreset, String) -> Unit,
    onJoinSync: (SyncProviderConfig, String, String) -> Unit,
    onUnlockSync: (String, String) -> Unit,
    onUnlockSyncWithRecovery: (String, String) -> Unit,
    onRunSync: () -> Unit,
    onPauseSync: (Boolean) -> Unit,
    onLockSync: () -> Unit,
    onDisconnectSync: () -> Unit,
    onGenerateSyncRecoveryKey: () -> Unit,
    onExportSyncRecoveryKey: (String) -> Unit,
    onConsumeSyncRecoveryKey: () -> Unit,
    onResolveSyncConflict: (String, SyncConflictResolution) -> Unit,
    onLoadSyncConflict: (String) -> Unit,
    onChangeSyncPreset: (SyncPreset) -> Unit,
    onChangeSyncPassword: (String, String) -> Unit,
    onDiscoverSyncVaults: ((SyncProviderConfig, ((List<DiscoveredVaultSummary>) -> Unit)?) -> Unit)? = null,
    onCreateSyncWithVaultId: ((SyncProviderConfig, SyncPreset, String, String?, Boolean) -> Unit)? = null,
    onApplySyncPairingToken: ((String) -> SyncPairingPayload?)? = null,
    onClearSyncPairingNotice: (() -> Unit)? = null,
    onClearSyncTestStatus: () -> Unit = {},
    onClearSyncPasswordChangedSuccess: () -> Unit = {},
    onCreateSyncWithScope: ((SyncProviderConfig, SyncPreset, String, String?, Boolean, SyncScopeConfig?) -> Unit)? = null,
    onJoinSyncWithScope: ((SyncProviderConfig, String, String, SyncScopeConfig?) -> Unit)? = null,
    onUpdateSyncScope: ((SyncScopeConfig) -> Unit)? = null,
    onCreateSyncPairingBundle: ((PairingSecretMode, Boolean, String?) -> Unit)? = null,
    onConsumeSyncPairingBundle: (() -> Unit)? = null,
    onJoinWithSyncPairingToken: ((String, String, String?, SyncScopeConfig?) -> Unit)? = null,
    onUpgradeSyncVault: ((SyncProviderConfig, String, String, SyncScopeConfig?) -> Unit)? = null,
    onClearSyncUpgradePrompt: () -> Unit = {},
    syncExtendedActions: SyncExtendedActions = SyncExtendedActions(),
    llmActions: LlmSettingsActions = LlmSettingsActions(),
    vocabularyActions: VocabularySettingsActions = VocabularySettingsActions(),
    pendingOpenHistoryId: String? = null,
    onPendingOpenHistoryIdConsumed: () -> Unit = {},
) {
    var cloudCredentialFocusRequested by remember { mutableStateOf(false) }
    var requestedSettingsSection by remember { mutableStateOf<SettingsSection?>(null) }
    var settingsSectionRequestToken by remember { mutableIntStateOf(0) }
    var settingsSinglePaneDetailActive by remember { mutableStateOf(false) }
    var settingsSinglePaneListActive by remember { mutableStateOf(false) }
    var dockTabTransitionActive by remember { mutableStateOf(false) }
    var activeRootTab by rememberSaveable { mutableStateOf(SonaDestination.LIBRARY) }
    var settingsTabVisited by rememberSaveable { mutableStateOf(activeRootTab == SonaDestination.SETTINGS) }
    val peerTabProgress = remember { Animatable(if (activeRootTab == SonaDestination.SETTINGS) 1f else 0f) }
    var isPeerTabScrubbing by remember { mutableStateOf(false) }
    val tabCoroutineScope = rememberCoroutineScope()
    var detailExitRequestToken by remember { mutableIntStateOf(0) }
    var pendingDetailDestination by remember { mutableStateOf<String?>(null) }
    var recordingSheetExpanded by rememberSaveable { mutableStateOf(false) }
    val recordSheetOpenProgress = remember { Animatable(if (recordingSheetExpanded) 1f else 0f) }
    var createMenuExpanded by rememberSaveable { mutableStateOf(false) }
    val createMenuMorphProgress = remember { Animatable(0f) }
    var dockAnchorBoundsInRoot by remember { mutableStateOf<Rect?>(null) }
    var railAnchorBoundsInRoot by remember { mutableStateOf<Rect?>(null) }
    var autoStartRequestToken by remember { mutableIntStateOf(0) }
    var hasRequestedMicPermission by rememberSaveable { mutableStateOf(false) }
    var hasRequestedNotificationPermission by rememberSaveable { mutableStateOf(false) }
    var lastRecordingSegments by remember { mutableStateOf<List<TranscriptSegment>>(emptyList()) }
    var dismissedCompletedId by rememberSaveable { mutableStateOf<String?>(null) }
    var visibleCompletedToast by remember { mutableStateOf<LiveRecordingState.Completed?>(null) }
    var dockHeightPx by remember { mutableIntStateOf(0) }
    val density = LocalDensity.current

    LaunchedEffect(recordingState) {
        when (recordingState) {
            is LiveRecordingState.Preparing -> {
                lastRecordingSegments = emptyList()
                visibleCompletedToast = null
                dismissedCompletedId = null
            }

            is LiveRecordingState.Recording -> {
                lastRecordingSegments = recordingState.segments
                visibleCompletedToast = null
            }

            is LiveRecordingState.Completed -> {
                if (recordingState.historyId != dismissedCompletedId) {
                    visibleCompletedToast = recordingState
                    delay(if (recordingState.warning != null) 5_500L else 3_500L)
                    visibleCompletedToast = null
                    dismissedCompletedId = recordingState.historyId
                }
            }

            else -> {
                visibleCompletedToast = null
            }
        }
    }

    SonaTheme(appearanceSettings = appearanceState.toDomainSettings()) {
        val windowSizeClass = currentWindowAdaptiveInfoV2().windowSizeClass
        val chromeMode = SonaAdaptiveNavigationPolicy.resolveChromeMode(windowSizeClass)
        val useRailNavigation = chromeMode == SonaNavigationChromeMode.NAVIGATION_RAIL
        val navController = rememberNavController()
        val backStackEntry by navController.currentBackStackEntryAsState()
        val visibleEntries by navController.visibleEntries.collectAsState()
        val currentRoute = backStackEntry?.destination?.route ?: SonaDestination.LIBRARY.route
        val isAtRootShell = currentRoute == SonaDestination.LIBRARY.route
        LaunchedEffect(activeRootTab, isPeerTabScrubbing) {
            if (activeRootTab == SonaDestination.SETTINGS) {
                settingsTabVisited = true
            }
            if (!isPeerTabScrubbing) {
                val target = if (activeRootTab == SonaDestination.SETTINGS) 1f else 0f
                if (abs(peerTabProgress.value - target) > 0.001f) {
                    peerTabProgress.animateTo(
                        targetValue = target,
                        animationSpec = SonaNavMotion.fastSpatialSpringSpec(),
                    )
                }
            }
        }
        LaunchedEffect(activeRootTab, isAtRootShell) {
            if (isAtRootShell && activeRootTab == SonaDestination.LIBRARY) {
                if (libraryState.items.isEmpty()) {
                    onRefreshLibrary()
                } else {
                    delay(300L)
                    onSilentRefreshLibrary()
                }
            }
        }
        LaunchedEffect(dockTabTransitionActive) {
            if (dockTabTransitionActive) {
                val transitionStarted = withTimeoutOrNull(150L) {
                    snapshotFlow { visibleEntries.size }.first { it > 1 }
                } != null
                if (transitionStarted) {
                    withTimeoutOrNull(2_000L) {
                        snapshotFlow { visibleEntries.size }.first { it <= 1 }
                    }
                }
                dockTabTransitionActive = false
            }
        }
        val resolveEffectiveSectionArg: (NavBackStackEntry) -> String? = { entry ->
            SonaNavMotion.resolveEffectiveSettingsSectionArg(
                route = entry.destination.route,
                rawSectionArg = entry.arguments?.getString(SETTINGS_SECTION_ARGUMENT),
                singlePaneListActive = settingsSinglePaneListActive || useRailNavigation || dockTabTransitionActive,
            )
        }
        val currentSectionArg = if (isAtRootShell) null else backStackEntry?.let(resolveEffectiveSectionArg)
        val effectiveCurrentRoute = if (isAtRootShell) activeRootTab.route else currentRoute
        val hasVisibleSubPage = visibleEntries.any { entry ->
            SonaNavMotion.isSubPage(entry.destination.route, resolveEffectiveSectionArg(entry))
        }
        val isPeerTabTransitionVisible = visibleEntries.size >= 2 &&
                visibleEntries.all { entry ->
                    SonaNavMotion.isRootTab(
                        entry.destination.route,
                        resolveEffectiveSectionArg(entry)
                    )
                }
        val registeredRoute = backStackEntry?.destination?.route
        val isLibraryDetail = registeredRoute == LIBRARY_DETAIL_ROUTE ||
                (currentRoute.startsWith("${SonaDestination.LIBRARY.route}/") && currentRoute != SonaDestination.LIBRARY.route)

        val audioPicker =
            rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
                uri?.let {
                    onImportAudio(it.toString())
                    activeRootTab = SonaDestination.LIBRARY
                    if (!isAtRootShell) {
                        if (isLibraryDetail && libraryState.editor.dirty) {
                            pendingDetailDestination = SonaDestination.LIBRARY.route
                            detailExitRequestToken += 1
                        } else {
                            dockTabTransitionActive = true
                            tabCoroutineScope.launch { peerTabProgress.snapTo(0f) }
                            navController.popBackStack(SonaDestination.LIBRARY.route, inclusive = false)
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
                    ?: (recognitionSettingsState.liveSelection as? AsrModelSelection.Online)?.providerId
                    ?: OnlineAsrProviderIds.VOLCENGINE_DOUBAO
                onCloudProviderSelected(targetProvider)
            }
            cloudCredentialFocusRequested = focusCloud
            requestedSettingsSection = section
            settingsSinglePaneListActive = false
            settingsSectionRequestToken += 1
            navController.navigate(settingsRoute(section)) {
                popUpTo(SonaDestination.LIBRARY.route) { saveState = true }
                launchSingleTop = true
            }
        }

        val openCompletedHistory: (String) -> Unit = { historyId ->
            visibleCompletedToast = null
            dismissedCompletedId = historyId
            recordingSheetExpanded = false
            val targetRoute = libraryDetailRoute(historyId)
            val currentHistoryId = backStackEntry?.arguments?.getString(LIBRARY_HISTORY_ID_ARGUMENT)
            if (isLibraryDetail && currentHistoryId == historyId) {
                // Already viewing the completed recording
            } else if (isLibraryDetail && libraryState.editor.dirty) {
                pendingDetailDestination = targetRoute
                detailExitRequestToken += 1
            } else {
                navController.navigate(targetRoute) {
                    launchSingleTop = true
                }
            }
        }

        val onConfigureCredential = {
            navigateToSettingsSection(SettingsSection.ONLINE_MODELS, true, null)
        }
        val onConfigureRecognition = {
            val targetSection = when (recognitionSettingsState.liveSelection) {
                is AsrModelSelection.Local -> SettingsSection.LOCAL_MODELS
                else -> SettingsSection.ONLINE_MODELS
            }
            navigateToSettingsSection(targetSection, false, null)
        }
        val onConfigureLlm = {
            navigateToSettingsSection(SettingsSection.LLM, false, null)
        }

        val isRecordingActive = recordingState.isCaptureActive()

        LaunchedEffect(pendingOpenHistoryId) {
            val targetId = pendingOpenHistoryId?.takeIf(String::isNotBlank) ?: return@LaunchedEffect
            recordingSheetExpanded = false
            val targetRoute = libraryDetailRoute(targetId)
            if (isLibraryDetail && libraryState.editor.dirty) {
                pendingDetailDestination = targetRoute
                detailExitRequestToken += 1
            } else {
                navController.navigate(targetRoute) {
                    launchSingleTop = true
                }
            }
            onPendingOpenHistoryIdConsumed()
        }

        val onRecordCapsuleClick = {
            recordingSheetExpanded = true
            val canAutoStart = recordingState is LiveRecordingState.Idle ||
                    recordingState is LiveRecordingState.NeedsConfiguration ||
                    recordingState is LiveRecordingState.Completed ||
                    recordingState is LiveRecordingState.Failed
            if (canAutoStart) {
                autoStartRequestToken += 1
            }
        }
        val onDestinationSelected: (SonaDestination) -> Unit = { destination ->
            when (
                resolveRootDestinationAction(
                    destination = destination,
                    currentRoute = currentRoute,
                    isAtRootShell = isAtRootShell,
                    isLibraryDetail = isLibraryDetail,
                    isEditorDirty = libraryState.editor.dirty,
                    useRailNavigation = useRailNavigation,
                    settingsSinglePaneListActive = settingsSinglePaneListActive,
                )
            ) {
                RootDestinationAction.NO_OP -> Unit
                RootDestinationAction.GUARD_DIRTY_DETAIL -> {
                    pendingDetailDestination = destination.route
                    detailExitRequestToken += 1
                }

                RootDestinationAction.POP_SETTINGS_SUBPAGE_TO_SETTINGS_ROOT -> {
                    settingsTabVisited = true
                    requestedSettingsSection = null
                    dockTabTransitionActive = false
                    activeRootTab = SonaDestination.SETTINGS
                    tabCoroutineScope.launch { peerTabProgress.snapTo(1f) }
                    navController.popBackStack(SonaDestination.LIBRARY.route, inclusive = false)
                }

                RootDestinationAction.SWITCH_ROOT_TAB -> {
                    if (destination == SonaDestination.SETTINGS) {
                        settingsTabVisited = true
                        requestedSettingsSection = null
                    }
                    activeRootTab = destination
                }

                RootDestinationAction.POP_TO_ROOT_TAB_WITH_TRANSITION -> {
                    if (destination == SonaDestination.SETTINGS) {
                        settingsTabVisited = true
                        requestedSettingsSection = null
                    }
                    dockTabTransitionActive = true
                    activeRootTab = destination
                    val targetP = if (destination == SonaDestination.SETTINGS) 1f else 0f
                    tabCoroutineScope.launch { peerTabProgress.snapTo(targetP) }
                    navController.popBackStack(SonaDestination.LIBRARY.route, inclusive = false)
                }
            }
        }
        val showFloatingDock = !recordingSheetExpanded &&
                chromeMode == SonaNavigationChromeMode.FLOATING_DOCK
        val showNavigationRail = chromeMode == SonaNavigationChromeMode.NAVIGATION_RAIL
        val showCreateAction = SonaAdaptiveNavigationPolicy.shouldShowCreateAction(
            route = effectiveCurrentRoute,
            isSelectionActive = libraryState.selectedIds.isNotEmpty(),
            isRecordingActive = isRecordingActive,
        )
        val onImportAudioClick: () -> Unit = { audioPicker.launch(arrayOf("audio/*")) }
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
            createMenuMorphProgress.snapTo(0f)
        }
        LaunchedEffect(currentRoute) {
            createMenuExpanded = false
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
                createMenuMorphProgress.snapTo(0f)
            } else if (!showCreateAction) {
                createMenuExpanded = false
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
        val isCreateOverlayActive = createMenuVisible ||
                createMenuMorphProgress.isRunning ||
                createMenuMorphProgress.value > 0.002f
        val hideAnchorCreateButton =
            isCreateOverlayActive &&
                    createAnchorBoundsInRoot != null &&
                    !isRecordingActive &&
                    !recordingSheetExpanded &&
                    (showFloatingDock || showNavigationRail)

        val isRecordSheetOverlayActive = recordingSheetExpanded ||
                recordSheetOpenProgress.isRunning ||
                recordSheetOpenProgress.value > 0.002f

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
                        onCreateClick = onCreateClick,
                        recordingState = recordingState,
                        showCreateAction = showCreateAction,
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
                        val renderSettingsContent: @Composable (
                            SettingsSection?,
                            Boolean,
                            (() -> Unit)?,
                        ) -> Unit = { initialSectionArg, tabActive, closeToLibraryCallback ->
                            SettingsScreen(
                                initialSection = initialSectionArg,
                                requestedSection = if (initialSectionArg != null) requestedSettingsSection else null,
                                sectionRequestToken = if (initialSectionArg != null) settingsSectionRequestToken else 0,
                                bootstrapState = bootstrapState,
                                appearanceState = appearanceState,
                                onlineModelsState = onlineModelsState,
                                recognitionSettingsState = recognitionSettingsState,
                                syncState = syncState,
                                generalDiagnosticsState = generalDiagnosticsState,
                                llmState = llmState,
                                aboutState = aboutState,
                                appLanguage = appLanguage,
                                requestCloudCredentialFocus = cloudCredentialFocusRequested,
                                onAppLanguageChanged = onAppLanguageChanged,
                                onThemeModeChanged = onThemeModeChanged,
                                onPureBlackDarkChanged = onPureBlackDarkChanged,
                                onSelectSystemDynamicColor = onSelectSystemDynamicColor,
                                onSelectPalettePreset = onSelectPalettePreset,
                                onCustomSeedColorChanged = onCustomSeedColorChanged,
                                onPaletteStyleChanged = onPaletteStyleChanged,
                                onContrastLevelChanged = onContrastLevelChanged,
                                onAboutDisposed = onAboutDisposed,
                                onCheckForUpdates = onCheckForUpdates,
                                onDownloadUpdate = onDownloadUpdate,
                                onCancelUpdateDownload = onCancelUpdateDownload,
                                onInstallUpdate = onInstallUpdate,
                                onIgnoreUpdate = onIgnoreUpdate,
                                onClearIgnoredUpdate = onClearIgnoredUpdate,
                                onConfirmCellularUpdateDownload = onConfirmCellularUpdateDownload,
                                onDismissCellularUpdateDownload = onDismissCellularUpdateDownload,
                                onOpenInstallPermissionSettings = onOpenInstallPermissionSettings,
                                onDismissInstallPermissionDialog = onDismissInstallPermissionDialog,
                                onRetryUpdateWithMirror = onRetryUpdateWithMirror,
                                onGeneralDiagnosticsShown = onGeneralDiagnosticsShown,
                                onAutoCheckUpdatesChanged = onAutoCheckUpdatesChanged,
                                onGitHubMirrorChanged = onGitHubMirrorChanged,
                                onGitHubCustomMirrorUrlChanged = onGitHubCustomMirrorUrlChanged,
                                onHuggingFaceMirrorChanged = onHuggingFaceMirrorChanged,
                                onHuggingFaceCustomMirrorUrlChanged = onHuggingFaceCustomMirrorUrlChanged,
                                onMeteredDownloadPolicyChanged = onMeteredDownloadPolicyChanged,
                                onRefreshNetworkStatus = onRefreshNetworkStatus,
                                onConfirmMeteredModelDownload = onConfirmMeteredModelDownload,
                                onDismissMeteredModelDialogs = onDismissMeteredModelDialogs,
                                onLogLevelChanged = onLogLevelChanged,
                                onRefreshDiagnostics = onRefreshDiagnostics,
                                onClearTempCaches = onClearTempCaches,
                                onExportLogs = onExportLogs,
                                onClearLogs = onClearLogs,
                                onBuildDiagnosticReport = onBuildDiagnosticReport,
                                onDismissGeneralNotice = onDismissGeneralNotice,
                                onCloudProviderSelected = onCloudProviderSelected,
                                onOpenOnlineProvider = onOpenOnlineProvider,
                                onCloudApiKeyInputChanged = onCloudApiKeyInputChanged,
                                onSaveCloudApiKey = onSaveCloudApiKey,
                                onClearCloudApiKey = onClearCloudApiKey,
                                onUpdateOnlineProviderField = onUpdateOnlineProviderField,
                                onSetOnlineModelAdded = onSetOnlineModelAdded,
                                onTestOnlineModelConnection = onTestOnlineModelConnection,
                                onSelectModel = onSelectModel,
                                onDownloadLocalModel = onDownloadLocalModel,
                                onValidateLocalModel = onValidateLocalModel,
                                onDeleteLocalModel = onDeleteLocalModel,
                                onRefreshRecognitionCatalog = onRefreshRecognitionCatalog,
                                onRefreshSync = onRefreshSync,
                                onTestSyncProvider = onTestSyncProvider,
                                onCreateSync = onCreateSync,
                                onJoinSync = onJoinSync,
                                onUnlockSync = onUnlockSync,
                                onUnlockSyncWithRecovery = onUnlockSyncWithRecovery,
                                onRunSync = onRunSync,
                                onPauseSync = onPauseSync,
                                onLockSync = onLockSync,
                                onDisconnectSync = onDisconnectSync,
                                onGenerateSyncRecoveryKey = onGenerateSyncRecoveryKey,
                                onExportSyncRecoveryKey = onExportSyncRecoveryKey,
                                onConsumeSyncRecoveryKey = onConsumeSyncRecoveryKey,
                                onResolveSyncConflict = onResolveSyncConflict,
                                onLoadSyncConflict = onLoadSyncConflict,
                                onChangeSyncPreset = onChangeSyncPreset,
                                onChangeSyncPassword = onChangeSyncPassword,
                                onDiscoverSyncVaults = onDiscoverSyncVaults,
                                onCreateSyncWithVaultId = onCreateSyncWithVaultId,
                                onApplySyncPairingToken = onApplySyncPairingToken,
                                onClearSyncPairingNotice = onClearSyncPairingNotice,
                                onClearSyncTestStatus = onClearSyncTestStatus,
                                onClearSyncPasswordChangedSuccess = onClearSyncPasswordChangedSuccess,
                                onCreateSyncWithScope = onCreateSyncWithScope,
                                onJoinSyncWithScope = onJoinSyncWithScope,
                                onUpdateSyncScope = onUpdateSyncScope,
                                onCreateSyncPairingBundle = onCreateSyncPairingBundle,
                                onConsumeSyncPairingBundle = onConsumeSyncPairingBundle,
                                onJoinWithSyncPairingToken = onJoinWithSyncPairingToken,
                                onUpgradeSyncVault = onUpgradeSyncVault,
                                onClearSyncUpgradePrompt = onClearSyncUpgradePrompt,
                                syncExtendedActions = syncExtendedActions,
                                vocabularyState = vocabularyState,
                                llmActions = llmActions,
                                vocabularyActions = vocabularyActions,
                                onCloudCredentialFocusConsumed = {
                                    cloudCredentialFocusRequested = false
                                },
                                onShowingSinglePaneDetailChanged = { detailActive ->
                                    settingsSinglePaneDetailActive = detailActive
                                },
                                onShowingSinglePaneListChanged = { listActive ->
                                    settingsSinglePaneListActive = listActive
                                },
                                onCloseToLibrary = closeToLibraryCallback,
                                isTabActive = tabActive,
                                bottomOverlayPadding = bottomOverlayPadding,
                            )
                        }
                        NavHost(
                            navController = navController,
                            startDestination = SonaDestination.LIBRARY.route,
                            modifier = Modifier.fillMaxSize(),
                            enterTransition = {
                                sonaEnterTransition(
                                    useRailNavigation = useRailNavigation,
                                    forcePeerTab = dockTabTransitionActive,
                                    sectionArgResolver = resolveEffectiveSectionArg,
                                )
                            },
                            exitTransition = {
                                sonaExitTransition(
                                    useRailNavigation = useRailNavigation,
                                    forcePeerTab = dockTabTransitionActive,
                                    sectionArgResolver = resolveEffectiveSectionArg,
                                )
                            },
                            popEnterTransition = {
                                sonaPopEnterTransition(
                                    useRailNavigation = useRailNavigation,
                                    forcePeerTab = dockTabTransitionActive,
                                    sectionArgResolver = resolveEffectiveSectionArg,
                                )
                            },
                            popExitTransition = {
                                sonaPopExitTransition(
                                    useRailNavigation = useRailNavigation,
                                    forcePeerTab = dockTabTransitionActive,
                                    sectionArgResolver = resolveEffectiveSectionArg,
                                )
                            },
                            predictivePopEnterTransition = { swipeEdge ->
                                sonaPredictivePopEnterTransition(
                                    swipeEdge = swipeEdge,
                                    useRailNavigation = useRailNavigation,
                                    sectionArgResolver = resolveEffectiveSectionArg,
                                )
                            },
                            predictivePopExitTransition = { swipeEdge ->
                                sonaPredictivePopExitTransition(
                                    swipeEdge = swipeEdge,
                                    useRailNavigation = useRailNavigation,
                                    sectionArgResolver = resolveEffectiveSectionArg,
                                )
                            },
                        ) {
                            composable(SonaDestination.LIBRARY.route) {
                                PredictiveBackHandler(
                                    enabled = shouldEnableSettingsRootPredictiveBack(
                                        isAtRootShell = isAtRootShell,
                                        activeRootTab = activeRootTab,
                                        settingsSinglePaneDetailActive = settingsSinglePaneDetailActive,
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
                                            animationSpec = SonaNavMotion.fastSpatialSpringSpec(),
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
                                SonaParentPageTransitionContainer(
                                    scope = this,
                                    enableScrim = !dockTabTransitionActive && (
                                        hasVisibleSubPage ||
                                            (visibleEntries.size > 1 && !isPeerTabTransitionVisible)
                                    ),
                                ) {
                                    Box(
                                        modifier = Modifier
                                            .fillMaxSize()
                                            .background(MaterialTheme.colorScheme.background),
                                    ) {
                                        val p = peerTabProgress.value.coerceIn(0f, 1f)
                                        val layerStates = resolvePeerTabLayerStates(
                                            activeTab = activeRootTab,
                                            progress = p,
                                            isScrubbing = isPeerTabScrubbing,
                                        )
                                        PeerTabLayerContainer(
                                            layerState = layerStates.library,
                                            graphicsLayerBlock = {
                                                val tabP = peerTabProgress.value.coerceIn(0f, 1f)
                                                if (useRailNavigation) {
                                                    translationY =
                                                        -size.height * SonaNavMotion.PEER_TAB_VERTICAL_EXIT_FRACTION * tabP
                                                } else {
                                                    translationX =
                                                        -size.width * SonaNavMotion.PEER_TAB_OFFSET_FRACTION * tabP
                                                }
                                                alpha = (1f - tabP).coerceIn(0f, 1f)
                                            },
                                        ) {
                                            LibraryScreen(
                                                state = libraryState,
                                                recognitionSettings = recognitionSettingsState,
                                                onRefresh = onRefreshLibrary,
                                                onLoadMore = onLoadMoreLibrary,
                                                onRetry = onRetryLibrary,
                                                onOpenItem = { historyId ->
                                                    navController.navigate(libraryDetailRoute(historyId))
                                                },
                                                onSearchChanged = onLibrarySearchChanged,
                                                onScopeChanged = onLibraryScopeChanged,
                                                onFilterChanged = onLibraryFilterChanged,
                                                onDateChanged = onLibraryDateChanged,
                                                onSortChanged = onLibrarySortChanged,
                                                onToggleSelection = onLibrarySelectionToggle(
                                                    onToggleLibrarySelection
                                                ),
                                                onClearSelection = onClearLibrarySelection,
                                                onTrashSelected = onTrashLibrarySelection,
                                                onRestoreSelected = onRestoreLibrarySelection,
                                                onPurgeSelected = onPurgeLibrarySelection,
                                                onTrashItem = onTrashLibraryItem,
                                                onRestoreItem = onRestoreLibraryItem,
                                                onMoveSelectedToProject = onMoveSelectedToProject,
                                                onCreateProject = onCreateHistoryProject,
                                                onRenameProject = onRenameHistoryProject,
                                                onDeleteProject = onDeleteHistoryProject,
                                                onCancelAudioImportJob = onCancelAudioImportJob,
                                                onDismissFailedImport = onDismissFailedAudioImport,
                                                onConfigureRecognition = onConfigureRecognition,
                                                startupUpdateVersionName = if (aboutState.showStartupBanner) {
                                                    when (val update = aboutState.updateStatus) {
                                                        is AboutUpdateStatus.UpdateAvailable -> update.release.versionName
                                                        is AboutUpdateStatus.ReadyToInstall -> update.release.versionName
                                                        else -> null
                                                    }
                                                } else {
                                                    null
                                                },
                                                startupUpdateReadyToInstall = aboutState.updateStatus is AboutUpdateStatus.ReadyToInstall,
                                                onOpenAppUpdate = {
                                                    navigateToSettingsSection(SettingsSection.ABOUT, false)
                                                },
                                                onDismissAppUpdate = onDismissStartupUpdateBanner,
                                                syncState = syncState,
                                                onRunSync = onRunSync,
                                                onOpenSyncSettings = {
                                                    navigateToSettingsSection(SettingsSection.SYNC, false)
                                                },
                                                isTabActive = isAtRootShell && activeRootTab == SonaDestination.LIBRARY,
                                                extraBottomPadding = bottomOverlayPadding,
                                            )
                                        }

                                        if (settingsTabVisited || activeRootTab == SonaDestination.SETTINGS || p > 0.001f) {
                                            PeerTabLayerContainer(
                                                layerState = layerStates.settings,
                                                graphicsLayerBlock = {
                                                    val tabP = peerTabProgress.value.coerceIn(0f, 1f)
                                                    if (useRailNavigation) {
                                                        translationY =
                                                            size.height * SonaNavMotion.PEER_TAB_VERTICAL_ENTER_FRACTION * (1f - tabP)
                                                    } else {
                                                        translationX =
                                                            size.width * SonaNavMotion.PEER_TAB_OFFSET_FRACTION * (1f - tabP)
                                                    }
                                                    alpha = tabP
                                                },
                                            ) {
                                                renderSettingsContent(
                                                    null,
                                                    isAtRootShell && activeRootTab == SonaDestination.SETTINGS,
                                                    { activeRootTab = SonaDestination.LIBRARY },
                                                )
                                            }
                                        }
                                    }
                                }
                            }
                            composable(
                                route = LIBRARY_DETAIL_ROUTE,
                                arguments = listOf(
                                    navArgument(LIBRARY_HISTORY_ID_ARGUMENT) {
                                        type = NavType.StringType
                                    },
                                ),
                            ) { entry ->
                                val historyId = checkNotNull(
                                    entry.arguments?.getString(LIBRARY_HISTORY_ID_ARGUMENT),
                                )
                                LaunchedEffect(historyId) {
                                    onLoadLibraryTranscript(historyId)
                                }
                                val isCoveredByAnotherSubPage =
                                    currentRoute != LIBRARY_DETAIL_ROUTE &&
                                            SonaNavMotion.isSubPage(currentRoute, currentSectionArg)
                                SonaSubPageTransitionContainer(
                                    scope = this,
                                    enabled = !isCoveredByAnotherSubPage,
                                ) {
                                    LibraryDetailScreen(
                                        historyId = historyId,
                                        item = libraryState.items.firstOrNull { it.historyId == historyId },
                                        detail = libraryState.detail,
                                        cloudTranscription = libraryState.cloudTranscription,
                                        projects = libraryState.projects,
                                        snapshots = libraryState.snapshots,
                                        snapshotDetail = libraryState.snapshotDetail,
                                        operationInProgress = libraryState.operationInProgress,
                                        operationError = libraryState.operationError,
                                        onRetry = { onLoadLibraryTranscript(historyId) },
                                        onTranscribeWithCloud = onTranscribeWithCloud,
                                        onTranscribeWithCurrentEngine = onTranscribeWithCurrentEngine,
                                        onUpdateTitle = { title ->
                                            onUpdateHistoryTitle(
                                                historyId,
                                                title
                                            )
                                        },
                                        onUpdateProject = { projectId ->
                                            onUpdateHistoryProject(
                                                historyId,
                                                projectId
                                            )
                                        },
                                        onCreateProject = onCreateHistoryProject,
                                        onLoadSnapshot = { snapshotId ->
                                            onLoadTranscriptSnapshot(
                                                historyId,
                                                snapshotId
                                            )
                                        },
                                        onCloseSnapshot = onCloseTranscriptSnapshot,
                                        onExportTranscript = onExportTranscript,
                                        playback = libraryState.playback,
                                        editor = libraryState.editor,
                                        llm = libraryState.llm,
                                        onSummarize = onSummarizeLibrary,
                                        onTranslate = onTranslateLibrary,
                                        onPolish = onPolishLibrary,
                                        onRetryLlm = onRetryLibraryLlm,
                                        aiWorkspaceOptionsActions = aiWorkspaceOptionsActions,
                                        onConfigureLlm = onConfigureLlm,
                                        onClearLlmConfigurationPrompt = onClearLibraryLlmConfigurationPrompt,
                                        appLanguage = appLanguage,
                                        exitRequestToken = detailExitRequestToken,
                                        onExitRequestConsumed = { detailExitRequestToken = 0 },
                                        onExitCancelled = { pendingDetailDestination = null },
                                        onNavigateBack = {
                                            val destination = pendingDetailDestination
                                            pendingDetailDestination = null
                                            if (destination == null) {
                                                navController.popBackStack()
                                            } else {
                                                val targetDest = SonaDestination.entries.firstOrNull {
                                                    it.matches(destination)
                                                }
                                                if (targetDest != null) {
                                                    if (targetDest == SonaDestination.SETTINGS) {
                                                        settingsTabVisited = true
                                                        requestedSettingsSection = null
                                                    }
                                                    dockTabTransitionActive = true
                                                    activeRootTab = targetDest
                                                    val targetP = if (targetDest == SonaDestination.SETTINGS) 1f else 0f
                                                    tabCoroutineScope.launch { peerTabProgress.snapTo(targetP) }
                                                    navController.popBackStack(
                                                        SonaDestination.LIBRARY.route,
                                                        inclusive = false,
                                                    )
                                                } else {
                                                    navController.navigate(destination) {
                                                        popUpTo(SonaDestination.LIBRARY.route) {
                                                            saveState = true
                                                        }
                                                        launchSingleTop = true
                                                        restoreState = true
                                                    }
                                                }
                                            }
                                        },
                                        onTogglePlayback = onTogglePlayback,
                                        onSeekPlayback = onSeekPlayback,
                                        onSkipPlayback = onSkipPlayback,
                                        onSetPlaybackSpeed = onSetPlaybackSpeed,
                                        onPausePlayback = onPausePlayback,
                                        onReleasePlayback = onReleasePlayback,
                                        onStartEditing = { segmentId ->
                                            onStartTranscriptEdit(
                                                historyId,
                                                segmentId
                                            )
                                        },
                                        onEditSegment = onEditTranscriptSegment,
                                        onUpdateText = onUpdateTranscriptText,
                                        onUpdateTranslation = onUpdateTranscriptTranslation,
                                        onDeleteSegment = onDeleteTranscriptSegment,
                                        onMergeSegment = onMergeTranscriptSegment,
                                        onSplitSegment = onSplitTranscriptSegment,
                                        onUndoEdit = onUndoTranscriptEdit,
                                        onRedoEdit = onRedoTranscriptEdit,
                                        onSaveEdit = onSaveTranscriptEdit,
                                        onDiscardEdit = onDiscardTranscriptEdit,
                                        onFlushEdit = onFlushTranscriptEdit,
                                        extraBottomPadding = bottomOverlayPadding,
                                    )
                                }
                            }
                            composable(
                                route = SonaDestination.SETTINGS.routePattern,
                                arguments = listOf(
                                    navArgument(SETTINGS_SECTION_ARGUMENT) {
                                        type = NavType.StringType
                                        nullable = true
                                        defaultValue = null
                                    },
                                ),
                            ) { entry ->
                                val entrySection =
                                    entry.arguments?.getString(SETTINGS_SECTION_ARGUMENT)
                                val isSettingsSubPageEntry = !dockTabTransitionActive &&
                                    SonaNavMotion.isSettingsSubSection(
                                        route = entry.destination.route,
                                        sectionArg = resolveEffectiveSectionArg(entry),
                                    )
                                SonaParentPageTransitionContainer(
                                    scope = this,
                                    enableScrim = !dockTabTransitionActive &&
                                        !isSettingsSubPageEntry &&
                                        hasVisibleSubPage,
                                ) {
                                    SonaSubPageTransitionContainer(
                                        scope = this,
                                        enabled = isSettingsSubPageEntry,
                                        enableOnEnter = isSettingsSubPageEntry,
                                    ) {
                                        renderSettingsContent(
                                            SettingsSection.fromRoute(entrySection),
                                            true,
                                            { navController.popBackStack() },
                                        )
                                    }
                                }
                            }
                        }

                        // Bottom Dock Area (Completed Toast + Floating Capture/Nav Dock)
                        Column(
                            modifier = Modifier
                                .align(Alignment.BottomCenter)
                                .fillMaxWidth(),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            val motionScheme = MaterialTheme.motionScheme
                            val toast = visibleCompletedToast
                            AnimatedVisibility(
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
                                        modifier = if (showFloatingDock) {
                                            Modifier.padding(horizontal = 16.dp, vertical = 2.dp)
                                        } else {
                                            Modifier
                                                .windowInsetsPadding(WindowInsets.navigationBars)
                                                .padding(horizontal = 16.dp, vertical = 12.dp)
                                        },
                                    )
                                }
                            }

                            SonaFloatingDock(
                                currentRoute = effectiveCurrentRoute,
                                currentSectionArg = currentSectionArg,
                                recordingState = recordingState,
                                showCreateAction = showCreateAction,
                                hideCreateButton = hideAnchorCreateButton && showFloatingDock,
                                onCreateAnchorBoundsChanged = { bounds ->
                                    if (showFloatingDock &&
                                        (dockAnchorBoundsInRoot == null || recordSheetOpenProgress.value <= 0.002f)
                                    ) {
                                        dockAnchorBoundsInRoot = bounds
                                    }
                                },
                                visible = showFloatingDock,
                                onDestinationSelected = onDestinationSelected,
                                onCreateClick = onCreateClick,
                                modifier = Modifier.onSizeChanged { size ->
                                    if (size.height > 0) {
                                        dockHeightPx = size.height
                                    }
                                },
                            )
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
                    onDismiss = { createMenuExpanded = false },
                    onReopen = { createMenuExpanded = true },
                    onStartLiveRecording = {
                        createMenuExpanded = false
                        onRecordCapsuleClick()
                    },
                    onStartBatchTranscription = {
                        createMenuExpanded = false
                        onImportAudioClick()
                    },
                )
            }

            // Full-Screen Live Recording Sheet Overlay (continuous gesture-to-exit handoff)
            if (isRecordSheetOverlayActive) {
                val scrimAlpha = (0.28f * recordSheetOpenProgress.value).coerceIn(0f, 0.28f)
                if (scrimAlpha > 0.001f) {
                    Box(
                        modifier = Modifier
                            .fillMaxSize()
                            .background(Color.Black.copy(alpha = scrimAlpha)),
                    )
                }
                RecordScreen(
                    bootstrapState = bootstrapState,
                    recordingState = recordingState,
                    onlineModelsState = onlineModelsState,
                    recognitionSettings = recognitionSettingsState,
                    isExpanded = recordingSheetExpanded,
                    openProgressProvider = { recordSheetOpenProgress.value },
                    persistedSegments = lastRecordingSegments,
                    completedToast = visibleCompletedToast,
                    autoStartRequestToken = autoStartRequestToken,
                    hasRequestedMicPermission = hasRequestedMicPermission,
                    hasRequestedNotificationPermission = hasRequestedNotificationPermission,
                    onMicPermissionRequested = { hasRequestedMicPermission = true },
                    onNotificationPermissionRequested = {
                        hasRequestedNotificationPermission = true
                    },
                    onRetryBootstrap = onRetryBootstrap,
                    onStartRecording = onStartRecording,
                    onPauseRecording = onPauseRecording,
                    onResumeRecording = onResumeRecording,
                    onStopRecording = onStopRecording,
                    onSelectLiveModel = { selection ->
                        onSelectModel(AsrSelectionSlot.LIVE, selection)
                    },
                    onConfigureCredential = onConfigureCredential,
                    onConfigureOnlineProvider = { providerId ->
                        navigateToSettingsSection(SettingsSection.ONLINE_MODELS, true, providerId)
                    },
                    onConfigureRecognition = onConfigureRecognition,
                    onViewCompleted = openCompletedHistory,
                    onMinimize = { recordingSheetExpanded = false },
                )
            }
        }
    }
}

private inline fun onLibrarySelectionToggle(
    crossinline delegate: (String) -> Unit,
): (String) -> Unit = { id -> delegate(id) }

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
