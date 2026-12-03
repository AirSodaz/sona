package com.sona.android.app.feature.settings

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.Language
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Badge
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.TopAppBarScrollBehavior
import androidx.compose.ui.input.nestedscroll.nestedScroll
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.component.SonaCollapsibleTopAppBar
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.component.SonaSingleChoiceDialog
import com.sona.android.app.ui.component.TwoLineItemDivider
import androidx.compose.material3.adaptive.ExperimentalMaterial3AdaptiveApi
import androidx.compose.material3.adaptive.layout.AnimatedPane
import androidx.compose.material3.adaptive.layout.ListDetailPaneScaffoldRole
import androidx.compose.material3.adaptive.layout.PaneAdaptedValue
import androidx.compose.material3.adaptive.layout.ThreePaneScaffoldDestinationItem
import androidx.compose.material3.adaptive.navigation.BackNavigationBehavior
import androidx.compose.material3.adaptive.navigation.NavigableListDetailPaneScaffold
import androidx.compose.material3.adaptive.navigation.rememberListDetailPaneScaffoldNavigator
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
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.navigation.NavMotionDirection
import com.sona.android.app.navigation.SonaNavMotion
import com.sona.android.app.navigation.SonaParentPageTransitionContainer
import com.sona.android.app.navigation.SonaSubPageTransitionContainer
import com.sona.android.app.navigation.predictiveBackCardLayer
import com.sona.android.app.navigation.sonaSubPageEnterFromLeft
import com.sona.android.app.navigation.sonaSubPageEnterFromRight
import com.sona.android.app.navigation.sonaSubPageExitToLeft
import com.sona.android.app.navigation.sonaSubPageExitToRight
import com.sona.android.app.navigation.sonaTwoPaneSectionTransition
import com.sona.android.app.ui.component.SonaBackButton
import com.sona.android.app.ui.component.SonaTopAppBar
import com.sona.android.app.feature.bootstrap.SonaBootstrapUiState
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.ColorPalettePreset
import com.sona.android.application.settings.ContrastLevel
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.NetworkProxyConfig
import com.sona.android.application.settings.PaletteStyle
import com.sona.android.application.settings.ThemeMode
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.sync.DiscoveredVaultSummary
import com.sona.android.application.sync.SyncPairingPayload
import com.sona.android.application.sync.SyncConflictResolution
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncProviderConfig
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3AdaptiveApi::class)
@Composable
internal fun SettingsScreen(
    initialSection: SettingsSection?,
    requestedSection: SettingsSection? = initialSection,
    sectionRequestToken: Int = 0,
    bootstrapState: SonaBootstrapUiState,
    appearanceState: AppearanceSettingsUiState,
    onlineModelsState: OnlineModelsUiState = OnlineModelsUiState(),
    recognitionSettingsState: RecognitionSettingsUiState,
    syncState: SyncSettingsUiState,
    generalDiagnosticsState: GeneralDiagnosticsUiState = GeneralDiagnosticsUiState(),
    aboutState: AboutSettingsUiState,
    llmState: LlmSettingsUiState = LlmSettingsUiState(),
    appLanguage: AppLanguage,
    requestCloudCredentialFocus: Boolean,
    onCloudCredentialFocusConsumed: () -> Unit,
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
    onGeneralDiagnosticsShown: () -> Unit = {},
    onAutoCheckUpdatesChanged: (Boolean) -> Unit = {},
    onNetworkProxyChanged: (NetworkProxyConfig) -> Unit = {},
    onTestNetworkProxy: () -> Unit = {},
    onGitHubMirrorChanged: (GitHubMirrorStrategy) -> Unit = {},
    onGitHubCustomMirrorUrlChanged: (String?) -> Unit = {},
    onHuggingFaceMirrorChanged: (HuggingFaceMirrorStrategy) -> Unit = {},
    onHuggingFaceCustomMirrorUrlChanged: (String?) -> Unit = {},
    onMeteredDownloadPolicyChanged: (MeteredDownloadPolicy) -> Unit = {},
    onRefreshNetworkStatus: () -> Unit = {},
    onConfirmMeteredModelDownload: () -> Unit = {},
    onDismissMeteredModelDialogs: () -> Unit = {},
    onLogLevelChanged: (AppLogLevel) -> Unit = {},
    onRefreshDiagnostics: () -> Unit = {},
    onClearTempCaches: () -> Unit = {},
    onExportLogs: (String) -> Unit = {},
    onClearLogs: () -> Unit = {},
    onBuildDiagnosticReport: () -> String = { "" },
    onDismissGeneralNotice: () -> Unit = {},
    onCloudProviderSelected: (String) -> Unit = {},
    onOpenOnlineProvider: (String) -> Unit = onCloudProviderSelected,
    onCloudApiKeyInputChanged: (String) -> Unit,
    onSaveCloudApiKey: (String) -> Unit,
    onClearCloudApiKey: (String) -> Unit,
    onUpdateOnlineProviderField: (String, String, String) -> Unit = { _, _, _ -> },
    onSetOnlineModelAdded: (String, String, Boolean) -> Unit = { _, _, _ -> },
    onTestOnlineModelConnection: (String, String) -> Unit = { _, _ -> },
    onSelectModel: (AsrSelectionSlot, AsrModelSelection?) -> Unit,
    onDownloadLocalModel: (String) -> Unit,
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
    onGetSyncPairingToken: ((Boolean, String) -> String?)? = null,
    onClearSyncTestStatus: () -> Unit = {},
    onClearSyncPasswordChangedSuccess: () -> Unit = {},
    onLlmProvider: (String) -> Unit = {},
    onLlmModel: (String) -> Unit = {},
    onLlmBaseUrl: (String) -> Unit = {},
    onLlmPath: (String) -> Unit = {},
    onLlmVersion: (String) -> Unit = {},
    onLlmApiKey: (String) -> Unit = {},
    onLlmSave: () -> Unit = {},
    onLlmClear: () -> Unit = {},
    onReturnedToSettingsList: () -> Unit = {},
    onShowingSinglePaneDetailChanged: (Boolean) -> Unit = {},
    onShowingSinglePaneListChanged: (Boolean) -> Unit = {},
    onCloseToLibrary: (() -> Unit)? = null,
    bottomOverlayPadding: Dp = 0.dp,
) {
    val initialDestinationHistory = remember(initialSection) {
        settingsDestinationHistory(initialSection)
    }
    val navigator = rememberListDetailPaneScaffoldNavigator<SettingsSection>(
        initialDestinationHistory = initialDestinationHistory,
    )
    val scope = rememberCoroutineScope()
    var selectedSectionRoute by rememberSaveable {
        mutableStateOf(initialSection?.route ?: SettingsSection.APPEARANCE.route)
    }
    var detailSectionStack by rememberSaveable {
        mutableStateOf(listOfNotNull(initialSection?.route))
    }
    var singlePaneSectionTransitionDirection by remember {
        mutableStateOf(NavMotionDirection.FORWARD)
    }
    var cancelSeekJob by remember { mutableStateOf<Job?>(null) }
    val nestedBackProgress = remember { Animatable(0f) }
    var nestedBackEdge by remember { mutableIntStateOf(0) }
    var nestedBackSection by remember { mutableStateOf<SettingsSection?>(null) }
    var handledSectionRequestToken by rememberSaveable {
        mutableIntStateOf(sectionRequestToken)
    }
    var cloudCredentialFocusSessionActive by remember {
        mutableStateOf(requestCloudCredentialFocus)
    }
    val currentOnCloudCredentialFocusConsumed by rememberUpdatedState(
        onCloudCredentialFocusConsumed,
    )
    val currentOnReturnedToSettingsList by rememberUpdatedState(onReturnedToSettingsList)
    val currentOnShowingSinglePaneDetailChanged by rememberUpdatedState(
        onShowingSinglePaneDetailChanged,
    )
    val currentOnShowingSinglePaneListChanged by rememberUpdatedState(
        onShowingSinglePaneListChanged,
    )
    val selectedSection = SettingsSection.fromRoute(selectedSectionRoute)
        ?: SettingsSection.APPEARANCE
    val currentDetailSection = navigator.currentDestination
        ?.takeIf { it.pane == ListDetailPaneScaffoldRole.Detail }
        ?.contentKey
    val activeSection = currentDetailSection ?: selectedSection
    val listPaneVisible = navigator.scaffoldValue[ListDetailPaneScaffoldRole.List] ==
        PaneAdaptedValue.Expanded
    val detailPaneVisible = navigator.scaffoldValue[ListDetailPaneScaffoldRole.Detail] ==
        PaneAdaptedValue.Expanded
    val isTwoPane = listPaneVisible && detailPaneVisible
    val showingSinglePaneList = !isTwoPane &&
        navigator.currentDestination?.pane == ListDetailPaneScaffoldRole.List
    val showingSinglePaneDetail = !isTwoPane &&
        navigator.currentDestination?.pane == ListDetailPaneScaffoldRole.Detail
    val canNavigateBack = !listPaneVisible && navigator.canNavigateBack()
    val hasNestedDetailBack = !isTwoPane && detailSectionStack.size > 1
    val showDetailBack = canNavigateBack || (isTwoPane && initialSection != null && onCloseToLibrary != null)
    val consumeCloudCredentialFocusSession = {
        if (cloudCredentialFocusSessionActive) {
            cloudCredentialFocusSessionActive = false
            onCloudCredentialFocusConsumed()
        }
    }
    val pushDetailSection: (SettingsSection, Boolean) -> Unit = { section, resetStack ->
        cancelSeekJob?.cancel()
        cancelSeekJob = null
        nestedBackSection = null
        scope.launch { nestedBackProgress.snapTo(0f) }
        selectedSectionRoute = section.route
        singlePaneSectionTransitionDirection = NavMotionDirection.FORWARD
        detailSectionStack = if (resetStack) {
            listOf(section.route)
        } else if (detailSectionStack.lastOrNull() == section.route) {
            detailSectionStack
        } else {
            detailSectionStack + section.route
        }
        val currentDestination = navigator.currentDestination
        if (
            currentDestination?.pane != ListDetailPaneScaffoldRole.Detail ||
            currentDestination.contentKey != section
        ) {
            scope.launch {
                navigator.navigateTo(ListDetailPaneScaffoldRole.Detail, section)
            }
        }
    }
    val navigateBack: () -> Unit = {
        cancelSeekJob?.cancel()
        cancelSeekJob = null
        consumeCloudCredentialFocusSession()
        if (hasNestedDetailBack) {
            singlePaneSectionTransitionDirection = NavMotionDirection.BACKWARD
            detailSectionStack = detailSectionStack.dropLast(1)
            scope.launch {
                navigator.navigateBack(BackNavigationBehavior.PopUntilContentChange)
            }
        } else if (canNavigateBack) {
            detailSectionStack = emptyList()
            scope.launch {
                navigator.navigateBack(BackNavigationBehavior.PopUntilScaffoldValueChange)
            }
        } else {
            onCloseToLibrary?.invoke()
        }
    }

    LaunchedEffect(showingSinglePaneDetail) {
        currentOnShowingSinglePaneDetailChanged(showingSinglePaneDetail)
    }

    LaunchedEffect(showingSinglePaneList) {
        currentOnShowingSinglePaneListChanged(showingSinglePaneList)
        if (showingSinglePaneList) {
            detailSectionStack = emptyList()
            singlePaneSectionTransitionDirection = NavMotionDirection.FORWARD
            nestedBackSection = null
            nestedBackProgress.snapTo(0f)
            consumeCloudCredentialFocusSession()
            currentOnReturnedToSettingsList()
        }
    }

    LaunchedEffect(requestCloudCredentialFocus) {
        if (requestCloudCredentialFocus) {
            cloudCredentialFocusSessionActive = true
        }
    }
    DisposableEffect(Unit) {
        onDispose {
            currentOnCloudCredentialFocusConsumed()
            currentOnShowingSinglePaneDetailChanged(false)
            currentOnShowingSinglePaneListChanged(false)
        }
    }
    LaunchedEffect(currentDetailSection) {
        if (currentDetailSection != null && currentDetailSection.route != selectedSectionRoute) {
            selectedSectionRoute = currentDetailSection.route
        }
    }
    LaunchedEffect(initialSection, requestedSection, sectionRequestToken) {
        if (sectionRequestToken > 0 && sectionRequestToken != handledSectionRequestToken) {
            handledSectionRequestToken = sectionRequestToken
            (requestedSection ?: initialSection)?.let { section ->
                val resetStack = navigator.currentDestination?.pane != ListDetailPaneScaffoldRole.Detail
                pushDetailSection(section, resetStack)
            }
        }
    }

    NavigableListDetailPaneScaffold(
        modifier = Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background),
        navigator = navigator,
        listPane = {
            AnimatedPane(
                enterTransition = sonaSubPageEnterFromLeft(),
                exitTransition = sonaSubPageExitToLeft(),
                boundsAnimationSpec = SonaNavMotion.boundsSpringSpec(),
            ) {
                SonaParentPageTransitionContainer(
                    scope = this,
                    enableScrim = !isTwoPane,
                ) {
                    SettingsSectionList(
                        selectedSection = activeSection,
                        showSelection = isTwoPane,
                        appLanguage = appLanguage,
                        onAppLanguageChanged = onAppLanguageChanged,
                        storageBytes = generalDiagnosticsState.storageSummary?.totalAppBytes,
                        versionName = aboutState.build.displayVersion,
                        hasUpdateBadge = aboutState.hasActionableUpdateBadge,
                        extraBottomPadding = bottomOverlayPadding,
                        onSectionSelected = { section ->
                            if (section != SettingsSection.ONLINE_MODELS) {
                                consumeCloudCredentialFocusSession()
                            }
                            pushDetailSection(section, true)
                        },
                    )
                }
            }
        },
        detailPane = {
            AnimatedPane(
                enterTransition = sonaSubPageEnterFromRight(),
                exitTransition = sonaSubPageExitToRight(
                    fadeSpec = SonaNavMotion.predictivePopFadeOutSpec(),
                ),
                boundsAnimationSpec = SonaNavMotion.boundsSpringSpec(),
            ) {
                val currentConsumeCloudFocus by rememberUpdatedState(consumeCloudCredentialFocusSession)
                val currentHasNestedDetailBack by rememberUpdatedState(hasNestedDetailBack)
                val currentActiveSection by rememberUpdatedState(activeSection)

                PredictiveBackHandler(enabled = canNavigateBack) { progress ->
                    cancelSeekJob?.cancel()
                    cancelSeekJob = null
                    var lastSeekFraction = 0f
                    val isNestedDetail = currentHasNestedDetailBack
                    if (isNestedDetail) {
                        nestedBackSection = currentActiveSection
                    }
                    try {
                        progress.collect { backEvent ->
                            if (isNestedDetail) {
                                nestedBackEdge = backEvent.swipeEdge
                                nestedBackProgress.snapTo(backEvent.progress)
                            } else {
                                lastSeekFraction = (backEvent.progress * 0.35f).coerceIn(0f, 1f)
                                navigator.seekBack(
                                    BackNavigationBehavior.PopUntilScaffoldValueChange,
                                    fraction = lastSeekFraction,
                                )
                            }
                        }
                        currentConsumeCloudFocus()
                        if (isNestedDetail) {
                            singlePaneSectionTransitionDirection = NavMotionDirection.BACKWARD
                            detailSectionStack = detailSectionStack.dropLast(1)
                            navigator.navigateBack(BackNavigationBehavior.PopUntilContentChange)
                        } else {
                            detailSectionStack = emptyList()
                            navigator.navigateBack(BackNavigationBehavior.PopUntilScaffoldValueChange)
                        }
                    } catch (_: CancellationException) {
                        cancelSeekJob = scope.launch {
                            if (isNestedDetail) {
                                try {
                                    nestedBackProgress.animateTo(
                                        targetValue = 0f,
                                        animationSpec = SonaNavMotion.predictiveBackCancelSpringSpec(),
                                    )
                                } finally {
                                    nestedBackSection = null
                                }
                            } else {
                                val cancelAnim = Animatable(lastSeekFraction)
                                val seekUpdater = launch {
                                    snapshotFlow { cancelAnim.value }.collect { fraction ->
                                        navigator.seekBack(
                                            BackNavigationBehavior.PopUntilScaffoldValueChange,
                                            fraction = fraction,
                                        )
                                    }
                                }
                                try {
                                    cancelAnim.animateTo(
                                        targetValue = 0f,
                                        animationSpec = SonaNavMotion.predictiveBackCancelSpringSpec(),
                                    )
                                } finally {
                                    seekUpdater.cancel()
                                }
                                navigator.seekBack(
                                    BackNavigationBehavior.PopUntilScaffoldValueChange,
                                    fraction = 0f,
                                )
                            }
                        }
                    }
                }
                SonaSubPageTransitionContainer(
                    scope = this,
                    enabled = !isTwoPane,
                ) {
                    SettingsDetailPane(
                        section = activeSection,
                        isTwoPane = isTwoPane,
                        allowSinglePaneSectionTransition = showingSinglePaneDetail,
                        singlePaneTransitionDirection = singlePaneSectionTransitionDirection,
                        nestedBackSection = nestedBackSection,
                        nestedBackProgressProvider = { nestedBackProgress.value },
                        nestedBackEdgeProvider = { nestedBackEdge },
                        onNestedBackSectionDisposed = { disposedSection ->
                            if (nestedBackSection == disposedSection) {
                                scope.launch {
                                    nestedBackProgress.snapTo(0f)
                                    nestedBackSection = null
                                }
                            }
                        },
                        showBack = showDetailBack,
                        bootstrapState = bootstrapState,
                        appearanceState = appearanceState,
                        onlineModelsState = onlineModelsState,
                        recognitionSettingsState = recognitionSettingsState,
                        syncState = syncState,
                        generalDiagnosticsState = generalDiagnosticsState,
                        aboutState = aboutState,
                        llmState = llmState,
                        requestCloudCredentialFocus = cloudCredentialFocusSessionActive,
                        onCloudCredentialFocusConsumed = consumeCloudCredentialFocusSession,
                        onBack = navigateBack,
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
                        onNetworkProxyChanged = onNetworkProxyChanged,
                        onTestNetworkProxy = onTestNetworkProxy,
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
                        onOpenModelsSettings = { target ->
                            pushDetailSection(target, false)
                        },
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
                        onGetSyncPairingToken = onGetSyncPairingToken,
                        onClearSyncTestStatus = onClearSyncTestStatus,
                        onClearSyncPasswordChangedSuccess = onClearSyncPasswordChangedSuccess,
                        onLlmProvider = onLlmProvider,
                        onLlmModel = onLlmModel,
                        onLlmBaseUrl = onLlmBaseUrl,
                        onLlmPath = onLlmPath,
                        onLlmVersion = onLlmVersion,
                        onLlmApiKey = onLlmApiKey,
                        onLlmSave = onLlmSave,
                        onLlmClear = onLlmClear,
                        extraBottomPadding = bottomOverlayPadding,
                    )
                }
            }
        },
    )
}

@OptIn(ExperimentalMaterial3AdaptiveApi::class)
internal fun settingsDestinationHistory(
    initialSection: SettingsSection?,
): List<ThreePaneScaffoldDestinationItem<SettingsSection>> {
    val listDestination = ThreePaneScaffoldDestinationItem<SettingsSection>(
        pane = ListDetailPaneScaffoldRole.List,
        contentKey = null,
    )
    return if (initialSection == null) {
        listOf(listDestination)
    } else {
        listOf(
            listDestination,
            ThreePaneScaffoldDestinationItem(
                pane = ListDetailPaneScaffoldRole.Detail,
                contentKey = initialSection,
            ),
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SettingsSectionList(
    selectedSection: SettingsSection,
    showSelection: Boolean,
    appLanguage: AppLanguage,
    onAppLanguageChanged: (AppLanguage) -> Unit,
    storageBytes: Long? = null,
    versionName: String = "",
    hasUpdateBadge: Boolean = false,
    onSectionSelected: (SettingsSection) -> Unit,
    extraBottomPadding: Dp = 0.dp,
) {
    val scrollBehavior = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    var languageDialogVisible by rememberSaveable { mutableStateOf(false) }

    if (languageDialogVisible) {
        SonaSingleChoiceDialog(
            title = stringResource(R.string.language_label),
            options = AppLanguage.entries.map { language ->
                SonaOptionItem(
                    value = language,
                    label = stringResource(language.labelRes),
                )
            },
            selectedValue = appLanguage,
            onSelect = onAppLanguageChanged,
            onDismiss = { languageDialogVisible = false },
        )
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background)
            .nestedScroll(scrollBehavior.nestedScrollConnection),
    ) {
        SonaCollapsibleTopAppBar(
            title = stringResource(R.string.destination_settings),
            scrollBehavior = scrollBehavior,
        )
        val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
        LazyColumn(
            modifier = Modifier
                .fillMaxSize(),
            contentPadding = PaddingValues(
                start = 20.dp,
                end = 20.dp,
                top = 12.dp,
                bottom = maxOf(navBarBottom + 16.dp, extraBottomPadding + 12.dp),
            ),
            verticalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            items(
                items = SettingsCategory.entries,
                key = { it.name },
            ) { category ->
                val sections = SettingsSection.entries.filter { it.category == category }
                Column(modifier = Modifier.fillMaxWidth()) {
                    SettingsCategoryHeader(title = stringResource(category.labelRes))
                    InsetGroupedCard(
                        shape = SonaCardDefaults.CardShape,
                    ) {
                        sections.forEachIndexed { index, section ->
                            val selected = showSelection && section == selectedSection
                            val trailingValue = when (section) {
                                SettingsSection.STORAGE -> storageBytes?.let(::formatByteSize)
                                SettingsSection.ABOUT -> versionName.takeIf { it.isNotBlank() }?.let { "v$it" }
                                else -> null
                            }
                            SettingsListEntryRow(
                                headline = stringResource(section.labelRes),
                                icon = section.icon,
                                selected = selected,
                                showChevron = !showSelection,
                                trailingValue = trailingValue,
                                showErrorDot = hasUpdateBadge && section == SettingsSection.ABOUT,
                                onClick = { onSectionSelected(section) },
                            )
                            val hasNextRow = index < sections.lastIndex ||
                                category == SettingsCategory.APPEARANCE_AND_LANGUAGE
                            if (hasNextRow) {
                                TwoLineItemDivider(startIndent = 72.dp)
                            }
                        }
                        if (category == SettingsCategory.APPEARANCE_AND_LANGUAGE) {
                            SettingsListEntryRow(
                                headline = stringResource(R.string.language_label),
                                icon = Icons.Rounded.Language,
                                selected = false,
                                showChevron = true,
                                trailingValue = stringResource(appLanguage.labelRes),
                                showErrorDot = false,
                                onClick = { languageDialogVisible = true },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SettingsListEntryRow(
    headline: String,
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    selected: Boolean,
    showChevron: Boolean,
    trailingValue: String? = null,
    showErrorDot: Boolean = false,
    onClick: () -> Unit,
) {
    SingleLineSettingRow(
        headline = headline,
        trailingValue = trailingValue,
        leadingContent = {
            Surface(
                shape = RoundedCornerShape(14.dp),
                color = if (selected) {
                    MaterialTheme.colorScheme.primary
                } else {
                    MaterialTheme.colorScheme.primaryContainer
                },
                contentColor = if (selected) {
                    MaterialTheme.colorScheme.onPrimary
                } else {
                    MaterialTheme.colorScheme.onPrimaryContainer
                },
                modifier = Modifier.size(40.dp),
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        imageVector = icon,
                        contentDescription = null,
                        modifier = Modifier.size(20.dp),
                    )
                }
            }
        },
        trailingContent = if (showErrorDot) {
            {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Badge(
                        containerColor = MaterialTheme.colorScheme.error,
                        modifier = Modifier.size(8.dp),
                    )
                    if (showChevron) {
                        Icon(
                            imageVector = Icons.AutoMirrored.Rounded.KeyboardArrowRight,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f),
                        )
                    }
                }
            }
        } else {
            null
        },
        showDefaultTrailingChevron = showChevron,
        onClick = onClick,
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SettingsDetailPane(
    section: SettingsSection,
    isTwoPane: Boolean,
    allowSinglePaneSectionTransition: Boolean,
    singlePaneTransitionDirection: NavMotionDirection,
    nestedBackSection: SettingsSection?,
    nestedBackProgressProvider: () -> Float,
    nestedBackEdgeProvider: () -> Int,
    onNestedBackSectionDisposed: (SettingsSection) -> Unit,
    showBack: Boolean,
    bootstrapState: SonaBootstrapUiState,
    appearanceState: AppearanceSettingsUiState,
    onlineModelsState: OnlineModelsUiState = OnlineModelsUiState(),
    recognitionSettingsState: RecognitionSettingsUiState,
    syncState: SyncSettingsUiState,
    generalDiagnosticsState: GeneralDiagnosticsUiState,
    aboutState: AboutSettingsUiState,
    llmState: LlmSettingsUiState,
    requestCloudCredentialFocus: Boolean,
    onCloudCredentialFocusConsumed: () -> Unit,
    onBack: () -> Unit,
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
    onGeneralDiagnosticsShown: () -> Unit = {},
    onAutoCheckUpdatesChanged: (Boolean) -> Unit = {},
    onNetworkProxyChanged: (NetworkProxyConfig) -> Unit = {},
    onTestNetworkProxy: () -> Unit = {},
    onGitHubMirrorChanged: (GitHubMirrorStrategy) -> Unit = {},
    onGitHubCustomMirrorUrlChanged: (String?) -> Unit = {},
    onHuggingFaceMirrorChanged: (HuggingFaceMirrorStrategy) -> Unit = {},
    onHuggingFaceCustomMirrorUrlChanged: (String?) -> Unit = {},
    onMeteredDownloadPolicyChanged: (MeteredDownloadPolicy) -> Unit = {},
    onRefreshNetworkStatus: () -> Unit = {},
    onConfirmMeteredModelDownload: () -> Unit = {},
    onDismissMeteredModelDialogs: () -> Unit = {},
    onLogLevelChanged: (AppLogLevel) -> Unit = {},
    onRefreshDiagnostics: () -> Unit = {},
    onClearTempCaches: () -> Unit = {},
    onExportLogs: (String) -> Unit = {},
    onClearLogs: () -> Unit = {},
    onBuildDiagnosticReport: () -> String = { "" },
    onDismissGeneralNotice: () -> Unit = {},
    onOpenModelsSettings: (SettingsSection) -> Unit = {},
    onOpenOnlineProvider: (String) -> Unit,
    onCloudApiKeyInputChanged: (String) -> Unit,
    onSaveCloudApiKey: (String) -> Unit,
    onClearCloudApiKey: (String) -> Unit,
    onUpdateOnlineProviderField: (String, String, String) -> Unit = { _, _, _ -> },
    onSetOnlineModelAdded: (String, String, Boolean) -> Unit = { _, _, _ -> },
    onTestOnlineModelConnection: (String, String) -> Unit = { _, _ -> },
    onSelectModel: (AsrSelectionSlot, AsrModelSelection?) -> Unit,
    onDownloadLocalModel: (String) -> Unit,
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
    onGetSyncPairingToken: ((Boolean, String) -> String?)? = null,
    onClearSyncTestStatus: () -> Unit = {},
    onClearSyncPasswordChangedSuccess: () -> Unit = {},
    onLlmProvider: (String) -> Unit,
    onLlmModel: (String) -> Unit,
    onLlmBaseUrl: (String) -> Unit,
    onLlmPath: (String) -> Unit,
    onLlmVersion: (String) -> Unit,
    onLlmApiKey: (String) -> Unit,
    onLlmSave: () -> Unit,
    onLlmClear: () -> Unit,
    extraBottomPadding: Dp = 0.dp,
) {
    val renderSectionContent: @Composable (SettingsSection, Modifier) -> Unit = { activeSection, contentModifier ->
        when (activeSection) {
            SettingsSection.APPEARANCE -> AppearanceSettingsPane(
                state = appearanceState,
                onThemeModeChanged = onThemeModeChanged,
                onPureBlackDarkChanged = onPureBlackDarkChanged,
                onSelectSystemDynamicColor = onSelectSystemDynamicColor,
                onSelectPalettePreset = onSelectPalettePreset,
                onCustomSeedColorChanged = onCustomSeedColorChanged,
                onPaletteStyleChanged = onPaletteStyleChanged,
                onContrastLevelChanged = onContrastLevelChanged,
                extraBottomPadding = extraBottomPadding,
                modifier = contentModifier,
            )
            SettingsSection.LOCAL_MODELS -> LocalModelsSettingsPane(
                bootstrapState = bootstrapState,
                state = recognitionSettingsState,
                onSelectModel = onSelectModel,
                onDownloadModel = onDownloadLocalModel,
                onConfirmMeteredDownload = onConfirmMeteredModelDownload,
                onDismissMeteredDownloadDialogs = onDismissMeteredModelDialogs,
                onValidateModel = onValidateLocalModel,
                onDeleteModel = onDeleteLocalModel,
                onRefreshCatalog = onRefreshRecognitionCatalog,
                extraBottomPadding = extraBottomPadding,
                modifier = contentModifier,
            )
            SettingsSection.ONLINE_MODELS -> OnlineModelsSettingsPane(
                state = onlineModelsState,
                recognitionState = recognitionSettingsState,
                requestCloudCredentialFocus = requestCloudCredentialFocus,
                onCloudCredentialFocusConsumed = onCloudCredentialFocusConsumed,
                onOpenProvider = onOpenOnlineProvider,
                onApiKeyInputChanged = onCloudApiKeyInputChanged,
                onSaveApiKey = onSaveCloudApiKey,
                onClearApiKey = onClearCloudApiKey,
                onUpdateProviderField = onUpdateOnlineProviderField,
                onSetModelAdded = onSetOnlineModelAdded,
                onTestModelConnection = onTestOnlineModelConnection,
                onSelectModel = onSelectModel,
                extraBottomPadding = extraBottomPadding,
                modifier = contentModifier,
            )
            SettingsSection.LLM -> LlmSettingsPane(
                state = llmState,
                onProvider = onLlmProvider,
                onModel = onLlmModel,
                onBaseUrl = onLlmBaseUrl,
                onPath = onLlmPath,
                onVersion = onLlmVersion,
                onApiKey = onLlmApiKey,
                onSave = onLlmSave,
                onClear = onLlmClear,
                extraBottomPadding = extraBottomPadding,
                modifier = contentModifier,
            )
            SettingsSection.SYNC -> SyncSettingsPane(
                state = syncState,
                onRefresh = onRefreshSync,
                onTestProvider = onTestSyncProvider,
                onCreate = onCreateSync,
                onJoin = onJoinSync,
                onUnlock = onUnlockSync,
                onUnlockWithRecovery = onUnlockSyncWithRecovery,
                onRunNow = onRunSync,
                onSetPaused = onPauseSync,
                onLock = onLockSync,
                onDisconnect = onDisconnectSync,
                onGenerateRecoveryKey = onGenerateSyncRecoveryKey,
                onExportRecoveryKey = onExportSyncRecoveryKey,
                onConsumeRecoveryKey = onConsumeSyncRecoveryKey,
                onResolveConflict = onResolveSyncConflict,
                onLoadConflict = onLoadSyncConflict,
                onChangePreset = onChangeSyncPreset,
                onChangePassword = onChangeSyncPassword,
                onDiscoverVaults = onDiscoverSyncVaults,
                onCreateWithVaultId = onCreateSyncWithVaultId,
                onApplyPairingToken = onApplySyncPairingToken,
                onClearPairingNotice = onClearSyncPairingNotice,
                onGetPairingToken = onGetSyncPairingToken,
                onClearTestStatus = onClearSyncTestStatus,
                onClearPasswordChangedSuccess = onClearSyncPasswordChangedSuccess,
                extraBottomPadding = extraBottomPadding,
                modifier = contentModifier,
            )
            SettingsSection.STORAGE -> StorageSettingsPane(
                state = generalDiagnosticsState,
                onShown = onGeneralDiagnosticsShown,
                onClearTempCaches = onClearTempCaches,
                onDismissNotice = onDismissGeneralNotice,
                extraBottomPadding = extraBottomPadding,
                modifier = contentModifier,
            )
            SettingsSection.NETWORK -> NetworkSettingsPane(
                state = generalDiagnosticsState,
                onAutoCheckUpdatesChanged = onAutoCheckUpdatesChanged,
                onNetworkProxyChanged = onNetworkProxyChanged,
                onTestNetworkProxy = onTestNetworkProxy,
                onGitHubMirrorChanged = onGitHubMirrorChanged,
                onGitHubCustomMirrorUrlChanged = onGitHubCustomMirrorUrlChanged,
                onHuggingFaceMirrorChanged = onHuggingFaceMirrorChanged,
                onHuggingFaceCustomMirrorUrlChanged = onHuggingFaceCustomMirrorUrlChanged,
                onMeteredDownloadPolicyChanged = onMeteredDownloadPolicyChanged,
                onRefreshNetworkStatus = onRefreshNetworkStatus,
                onClearIgnoredUpdate = onClearIgnoredUpdate,
                extraBottomPadding = extraBottomPadding,
                modifier = contentModifier,
            )
            SettingsSection.DIAGNOSTICS_LOGS -> DiagnosticsLogsSettingsPane(
                state = generalDiagnosticsState,
                onShown = onGeneralDiagnosticsShown,
                onLogLevelChanged = onLogLevelChanged,
                onRefreshDiagnostics = onRefreshDiagnostics,
                onExportLogs = onExportLogs,
                onClearLogs = onClearLogs,
                onOpenModelsSettings = onOpenModelsSettings,
                onBuildDiagnosticReport = onBuildDiagnosticReport,
                onDismissNotice = onDismissGeneralNotice,
                extraBottomPadding = extraBottomPadding,
                modifier = contentModifier,
            )
            SettingsSection.ABOUT -> AboutSettingsPane(
                state = aboutState,
                onDisposed = onAboutDisposed,
                onCheckForUpdates = onCheckForUpdates,
                onDownloadUpdate = onDownloadUpdate,
                onCancelDownload = onCancelUpdateDownload,
                onInstallUpdate = onInstallUpdate,
                onIgnoreUpdate = onIgnoreUpdate,
                onClearIgnoredUpdate = onClearIgnoredUpdate,
                onConfirmCellularDownload = onConfirmCellularUpdateDownload,
                onDismissCellularDownload = onDismissCellularUpdateDownload,
                onOpenInstallPermissionSettings = onOpenInstallPermissionSettings,
                onDismissInstallPermissionDialog = onDismissInstallPermissionDialog,
                onRetryWithMirror = onRetryUpdateWithMirror,
                extraBottomPadding = extraBottomPadding,
                modifier = contentModifier,
            )
        }
    }
    if (isTwoPane) {
        val detailScrollBehavior = TopAppBarDefaults.pinnedScrollBehavior()
        LaunchedEffect(section) {
            detailScrollBehavior.state.contentOffset = 0f
        }
        SettingsDetailScaffold(
            section = section,
            showBack = showBack,
            onBack = onBack,
            scrollBehavior = detailScrollBehavior,
        ) {
            AnimatedContent(
                targetState = section,
                transitionSpec = {
                    resolveSettingsDetailSectionTransition(
                        isTwoPane = true,
                        allowSinglePaneSectionTransition = false,
                    )
                },
                label = "settingsDetailSection",
                modifier = Modifier.weight(1f),
            ) { activeSection ->
                renderSectionContent(activeSection, Modifier.fillMaxSize())
            }
        }
    } else {
        AnimatedContent(
            targetState = section,
            transitionSpec = {
                resolveSettingsDetailSectionTransition(
                    isTwoPane = false,
                    allowSinglePaneSectionTransition = allowSinglePaneSectionTransition,
                    direction = singlePaneTransitionDirection,
                )
            },
            label = "settingsDetailSection",
            modifier = Modifier.fillMaxSize(),
        ) { activeSection ->
            val isTargetSection = activeSection == section
            val isForward = singlePaneTransitionDirection != NavMotionDirection.BACKWARD
            val isNestedBackLayer = nestedBackSection == activeSection
            val pageScrollBehavior = TopAppBarDefaults.pinnedScrollBehavior()
            if (isNestedBackLayer) {
                DisposableEffect(activeSection) {
                    onDispose {
                        onNestedBackSectionDisposed(activeSection)
                    }
                }
            }
            SonaSubPageTransitionContainer(
                scope = this,
                enabled = allowSinglePaneSectionTransition && (if (isForward) isTargetSection else !isTargetSection),
                enableOnEnter = isForward,
            ) {
                SonaParentPageTransitionContainer(
                    scope = this,
                    enableScrim = allowSinglePaneSectionTransition && (if (isForward) !isTargetSection else isTargetSection),
                ) {
                    SettingsDetailScaffold(
                        section = activeSection,
                        showBack = showBack,
                        onBack = onBack,
                        scrollBehavior = pageScrollBehavior,
                        modifier = if (isNestedBackLayer) {
                            Modifier.predictiveBackCardLayer(
                                progressProvider = nestedBackProgressProvider,
                                swipeEdgeProvider = nestedBackEdgeProvider,
                            )
                        } else {
                            Modifier
                        },
                    ) {
                        renderSectionContent(
                            activeSection,
                            Modifier
                                .fillMaxWidth()
                                .weight(1f),
                        )
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SettingsDetailScaffold(
    section: SettingsSection,
    showBack: Boolean,
    onBack: () -> Unit,
    scrollBehavior: TopAppBarScrollBehavior,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(
        modifier = modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background)
            .nestedScroll(scrollBehavior.nestedScrollConnection),
    ) {
        SonaTopAppBar(
            title = stringResource(section.labelRes),
            navigationIcon = {
                if (showBack) {
                    SonaBackButton(onClick = onBack)
                }
            },
            scrollBehavior = scrollBehavior,
        )
        content()
    }
}

internal fun resolveSettingsDetailSectionTransition(
    isTwoPane: Boolean,
    allowSinglePaneSectionTransition: Boolean,
    direction: NavMotionDirection = NavMotionDirection.FORWARD,
): ContentTransform = when {
    isTwoPane -> sonaTwoPaneSectionTransition()
    allowSinglePaneSectionTransition && direction == NavMotionDirection.BACKWARD ->
        (sonaSubPageEnterFromLeft() togetherWith sonaSubPageExitToRight(
            fadeSpec = SonaNavMotion.predictivePopFadeOutSpec(),
        )).apply {
            targetContentZIndex = -1f
        }
    allowSinglePaneSectionTransition ->
        (sonaSubPageEnterFromRight() togetherWith sonaSubPageExitToLeft()).apply {
            targetContentZIndex = 1f
        }
    else -> EnterTransition.None togetherWith ExitTransition.None
}
