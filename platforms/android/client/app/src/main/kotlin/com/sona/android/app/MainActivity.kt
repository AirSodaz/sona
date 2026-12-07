package com.sona.android.app

import android.content.Intent
import android.graphics.Color as AndroidColor
import android.os.Bundle
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.appcompat.app.AppCompatActivity
import androidx.appcompat.app.AppCompatDelegate
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.core.os.LocaleListCompat
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import com.sona.android.adapters.android.audio.EXTRA_AUDIO_IMPORT_HISTORY_ID
import com.sona.android.app.composition.SonaAppContainer
import com.sona.android.app.feature.bootstrap.SonaBootstrapViewModel
import com.sona.android.app.feature.library.LibraryViewModel
import com.sona.android.app.feature.recording.MicrophonePermissionPolicy
import com.sona.android.app.feature.recording.RecordingViewModel
import com.sona.android.app.feature.settings.AppLanguage
import com.sona.android.app.feature.settings.AboutSettingsViewModel
import com.sona.android.app.feature.settings.AppearanceSettingsViewModel
import com.sona.android.app.feature.settings.OnlineModelsViewModel
import com.sona.android.app.feature.settings.RecognitionSettingsViewModel
import com.sona.android.app.feature.settings.SyncSettingsViewModel
import com.sona.android.app.feature.settings.LlmSettingsViewModel
import com.sona.android.app.feature.settings.VocabularySettingsViewModel
import com.sona.android.app.feature.settings.GeneralDiagnosticsViewModel
import com.sona.android.app.navigation.SonaApp
import com.sona.android.app.navigation.isCaptureActive
import com.sona.android.app.notification.AndroidAppUpdateNotificationManager
import com.sona.android.app.notification.SonaNotificationChannels
import com.sona.android.app.ui.theme.resolveDarkTheme
import com.sona.android.application.recording.LiveRecordingState
import com.sona.android.application.sync.SyncLifecycleState
import com.sona.android.application.settings.AppBuildInfo
import com.sona.android.application.settings.AppUpdateChannel

private const val DEFAULT_DARK_SCRIM = 0x801B1B1B.toInt()

class MainActivity : AppCompatActivity() {
    private val container: SonaAppContainer by lazy {
        (application as SonaApplication).container
    }
    private var pendingOpenHistoryId by mutableStateOf<String?>(null)
    private var onHostResumedInstallCheck: (() -> Unit)? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        consumeOpenHistoryIntent(intent)
        enableEdgeToEdge()
        setContent {
            val bootstrapViewModel: SonaBootstrapViewModel = viewModel(
                factory = SonaBootstrapViewModel.factory(container.loadSonaBootstrap),
            )
            val recordingViewModel: RecordingViewModel = viewModel(
                factory = RecordingViewModel.factory(container.recordingGateway),
            )
            val libraryViewModel: LibraryViewModel = viewModel(
                factory = LibraryViewModel.factory(
                    library = container.recordingLibrary,
                    transcribeRecordingWithCloud = container.transcribeRecordingWithCloud,
                    scheduleAudioImport = container.scheduleAudioImport,
                    scheduleAudioRetranscription = container.scheduleAudioRetranscription,
                    audioImportJobs = container.audioImportJobsController,
                    projects = container.projectWorkspace,
                    exporter = container.transcriptExports,
                    files = container.fileTransfers,
                    editor = container.transcriptEditor,
                    mediaSources = container.historyMediaSources,
                    playback = container.audioPlayback,
                    editRecovery = container.transcriptEditRecovery,
                    llmTasks = container.llmTasks,
                    llmHistory = container.llmHistory,
                    llmConfiguration = container.llmConfiguration,
                    vocabularyConfig = container.vocabularyConfig,
                ),
            )
            val appearanceSettingsViewModel: AppearanceSettingsViewModel = viewModel(
                factory = AppearanceSettingsViewModel.factory(container.appearanceSettings),
            )
            val buildInfo = AppBuildInfo(
                appName = BuildConfig.APP_NAME,
                versionName = BuildConfig.VERSION_NAME,
                versionCode = BuildConfig.VERSION_CODE,
                channel = AppUpdateChannel.fromWireValue(BuildConfig.UPDATE_CHANNEL),
                semver = BuildConfig.BUILD_SEMVER,
                commitSha = BuildConfig.COMMIT_SHA,
                isDirty = BuildConfig.IS_DIRTY,
                buildNumber = BuildConfig.BUILD_NUMBER.ifEmpty { null },
                buildTimestamp = BuildConfig.BUILD_TIMESTAMP,
                displayVersion = BuildConfig.DISPLAY_VERSION,
                isUpdateSupported = BuildConfig.IS_UPDATE_SUPPORTED,
            )
            val aboutSettingsViewModel: AboutSettingsViewModel = viewModel(
                factory = AboutSettingsViewModel.factory(
                    build = buildInfo,
                    checkForAppUpdate = container.checkForAppUpdate,
                    updateDownloader = container.appUpdateDownloader,
                    apkInstaller = container.apkInstaller,
                    generalSettings = container.generalSettings,
                    networkStatus = container.networkStatus,
                    notificationPort = AndroidAppUpdateNotificationManager(applicationContext),
                ),
            )
            SideEffect {
                onHostResumedInstallCheck = aboutSettingsViewModel::onHostResumed
            }
            val generalDiagnosticsViewModel: GeneralDiagnosticsViewModel = viewModel(
                factory = GeneralDiagnosticsViewModel.factory(
                    generalSettings = container.generalSettings,
                    storageUsage = container.storageUsage,
                    diagnostics = container.diagnostics,
                    appLogs = container.appLogs,
                    fileTransfers = container.fileTransfers,
                    permissionChecker = {
                        val micGranted = MicrophonePermissionPolicy.isGranted(applicationContext)
                        val notifGranted = SonaNotificationChannels.areNotificationsEnabled(applicationContext)
                        micGranted to notifGranted
                    },
                    onBeforeClearTempCaches = aboutSettingsViewModel::cancelDownloadAndAwait,
                    onUpdateCacheCleared = aboutSettingsViewModel::onUpdateCacheCleared,
                    build = buildInfo,
                    networkStatus = container.networkStatus,
                ),
            )
            val onlineModelsViewModel: OnlineModelsViewModel = viewModel(
                factory = OnlineModelsViewModel.factory(
                    credentialSettings = container.batchCredentialSettings,
                    credentialResolver = container.batchCredentialResolver,
                    catalogPort = container.onlineAsrCatalog,
                    configPort = container.onlineAsrConfig,
                    connectionTestPort = container.onlineAsrConnectionTest,
                    recognitionSettings = container.recognitionSettings,
                ),
            )
            val recognitionSettingsViewModel: RecognitionSettingsViewModel = viewModel(
                factory = RecognitionSettingsViewModel.factory(
                    container.recognitionSettings,
                    container.recognitionModelCatalog,
                    container.recognitionDeviceCapabilities,
                    com.sona.android.app.notification.AndroidModelDownloadNotificationManager(applicationContext),
                    container.generalSettings,
                    container.networkStatus,
                ),
            )
            val syncSettingsViewModel: SyncSettingsViewModel = viewModel(
                factory = SyncSettingsViewModel.factory(
                    container.syncOperations,
                    container.syncWork,
                    container.fileTransfers,
                    container.syncPolicy,
                ),
            )
            val llmSettingsViewModel: LlmSettingsViewModel = viewModel(
                factory = LlmSettingsViewModel.factory(
                    repository = container.llmConfiguration,
                    runtimeCatalog = container.llmRuntimeCatalog,
                ),
            )
            val vocabularySettingsViewModel: VocabularySettingsViewModel = viewModel(
                factory = VocabularySettingsViewModel.factory(
                    vocabularyConfig = container.vocabularyConfig,
                    projectWorkspace = container.projectWorkspace,
                ),
            )
            val bootstrapState by bootstrapViewModel.bootstrapState.collectAsStateWithLifecycle()
            val recordingState by recordingViewModel.state.collectAsStateWithLifecycle()
            val libraryState by libraryViewModel.state.collectAsStateWithLifecycle()
            val appearanceState by appearanceSettingsViewModel.state.collectAsStateWithLifecycle()
            val aboutState by aboutSettingsViewModel.state.collectAsStateWithLifecycle()
            val onlineModelsState by onlineModelsViewModel.uiState
                .collectAsStateWithLifecycle()
            val recognitionSettingsState by recognitionSettingsViewModel.uiState
                .collectAsStateWithLifecycle()
            val syncState by syncSettingsViewModel.state.collectAsStateWithLifecycle()
            val generalDiagnosticsState by generalDiagnosticsViewModel.state.collectAsStateWithLifecycle()
            val llmSettingsState by llmSettingsViewModel.state.collectAsStateWithLifecycle()
            val vocabularySettingsState by vocabularySettingsViewModel.state.collectAsStateWithLifecycle()
            val resolvedDarkTheme = resolveDarkTheme(
                themeMode = appearanceState.themeMode,
                systemIsDark = isSystemInDarkTheme(),
            )
            LaunchedEffect(resolvedDarkTheme) {
                val transparent = AndroidColor.TRANSPARENT
                enableEdgeToEdge(
                    statusBarStyle = if (resolvedDarkTheme) {
                        SystemBarStyle.dark(transparent)
                    } else {
                        SystemBarStyle.light(transparent, DEFAULT_DARK_SCRIM)
                    },
                    navigationBarStyle = if (resolvedDarkTheme) {
                        SystemBarStyle.dark(transparent)
                    } else {
                        SystemBarStyle.light(transparent, DEFAULT_DARK_SCRIM)
                    },
                )
            }
            LaunchedEffect(Unit) {
                syncSettingsViewModel.refresh()
                aboutSettingsViewModel.checkOnStartupIfEnabled()
            }
            LaunchedEffect(container.syncDataChangedEvents) {
                container.syncDataChangedEvents.collect {
                    libraryViewModel.refreshSilently()
                    syncSettingsViewModel.refreshStatusSilently()
                    vocabularySettingsViewModel.refreshProjects()
                }
            }
            LaunchedEffect(libraryState.projects) {
                vocabularySettingsViewModel.refreshProjects()
            }
            val activityLifecycleOwner = LocalLifecycleOwner.current
            val currentSyncState by rememberUpdatedState(syncState)
            val currentCanPoll by rememberUpdatedState(!recordingState.isCaptureActive() && !libraryState.editor.active)
            LaunchedEffect(activityLifecycleOwner) {
                activityLifecycleOwner.lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
                    while (isActive) {
                        val pollIntervalMs = (currentSyncState.status.recommendedPollIntervalMs ?: 45_000L)
                            .coerceAtLeast(45_000L)
                        delay(pollIntervalMs)
                        syncSettingsViewModel.pollForegroundIfIdle(canPoll = currentCanPoll)
                    }
                }
            }
            LaunchedEffect(recordingState) {
                if (recordingState is LiveRecordingState.Completed) {
                    libraryViewModel.refresh()
                    if (syncState.syncPolicy.autoSyncEnabled &&
                        syncState.status.state !in setOf(
                            SyncLifecycleState.DISABLED,
                            SyncLifecycleState.LOCKED,
                            SyncLifecycleState.PAUSED,
                        )
                    ) {
                        container.syncWork.scheduleAfterLocalChange()
                    }
                }
            }
            SonaApp(
                bootstrapState = bootstrapState,
                recordingState = recordingState,
                libraryState = libraryState,
                appearanceState = appearanceState,
                onlineModelsState = onlineModelsState,
                recognitionSettingsState = recognitionSettingsState,
                syncState = syncState,
                generalDiagnosticsState = generalDiagnosticsState,
                llmState = llmSettingsState,
                vocabularyState = vocabularySettingsState,
                llmActions = remember(llmSettingsViewModel) { llmSettingsViewModel.actions() },
                vocabularyActions = remember(vocabularySettingsViewModel) { vocabularySettingsViewModel.actions() },
                aboutState = aboutState,
                appLanguage = currentAppLanguage(),
                onAppLanguageChanged = ::setAppLanguage,
                onThemeModeChanged = appearanceSettingsViewModel::setThemeMode,
                onPureBlackDarkChanged = appearanceSettingsViewModel::setPureBlackDarkEnabled,
                onSelectSystemDynamicColor = appearanceSettingsViewModel::selectSystemDynamicColor,
                onSelectPalettePreset = appearanceSettingsViewModel::selectPalettePreset,
                onCustomSeedColorChanged = appearanceSettingsViewModel::setCustomSeedColor,
                onPaletteStyleChanged = appearanceSettingsViewModel::setPaletteStyle,
                onContrastLevelChanged = appearanceSettingsViewModel::setContrastLevel,
                onAboutDisposed = aboutSettingsViewModel::resetStatus,
                onCheckForUpdates = aboutSettingsViewModel::checkForUpdates,
                onDownloadUpdate = { aboutSettingsViewModel.startDownload() },
                onCancelUpdateDownload = aboutSettingsViewModel::cancelDownload,
                onInstallUpdate = aboutSettingsViewModel::installDownloadedApk,
                onIgnoreUpdate = aboutSettingsViewModel::ignoreAvailableUpdate,
                onClearIgnoredUpdate = aboutSettingsViewModel::clearIgnoredUpdate,
                onConfirmCellularUpdateDownload = aboutSettingsViewModel::confirmCellularDownload,
                onDismissCellularUpdateDownload = aboutSettingsViewModel::dismissCellularConfirmDialog,
                onOpenInstallPermissionSettings = aboutSettingsViewModel::openInstallPermissionSettings,
                onDismissInstallPermissionDialog = aboutSettingsViewModel::dismissInstallPermissionDialog,
                onRetryUpdateWithMirror = aboutSettingsViewModel::retryDownloadWithMirror,
                onDismissStartupUpdateBanner = aboutSettingsViewModel::dismissBannerForSession,
                onGeneralDiagnosticsShown = generalDiagnosticsViewModel::refresh,
                onAutoCheckUpdatesChanged = generalDiagnosticsViewModel::setAutoCheckUpdates,
                onGitHubMirrorChanged = generalDiagnosticsViewModel::setGitHubMirror,
                onGitHubCustomMirrorUrlChanged = generalDiagnosticsViewModel::setGitHubCustomMirrorUrl,
                onHuggingFaceMirrorChanged = generalDiagnosticsViewModel::setHuggingFaceMirror,
                onHuggingFaceCustomMirrorUrlChanged =
                    generalDiagnosticsViewModel::setHuggingFaceCustomMirrorUrl,
                onMeteredDownloadPolicyChanged = generalDiagnosticsViewModel::setMeteredDownloadPolicy,
                onRefreshNetworkStatus = generalDiagnosticsViewModel::refreshNetworkStatus,
                onLogLevelChanged = generalDiagnosticsViewModel::setLogLevel,
                onRefreshDiagnostics = generalDiagnosticsViewModel::refresh,
                onClearTempCaches = generalDiagnosticsViewModel::clearTemporaryCaches,
                onExportLogs = generalDiagnosticsViewModel::exportLogs,
                onClearLogs = generalDiagnosticsViewModel::clearLogs,
                onBuildDiagnosticReport = generalDiagnosticsViewModel::buildDiagnosticReportText,
                onDismissGeneralNotice = generalDiagnosticsViewModel::dismissNotice,
                onRetryBootstrap = bootstrapViewModel::refresh,
                onStartRecording = recordingViewModel::startRecording,
                onPauseRecording = recordingViewModel::pauseRecording,
                onResumeRecording = recordingViewModel::resumeRecording,
                onStopRecording = recordingViewModel::stopRecording,
                onRefreshLibrary = libraryViewModel::refresh,
                onSilentRefreshLibrary = libraryViewModel::refreshSilently,
                onLoadMoreLibrary = libraryViewModel::loadNextPage,
                onRetryLibrary = libraryViewModel::retryList,
                onLoadLibraryTranscript = libraryViewModel::loadTranscript,
                onLibrarySearchChanged = libraryViewModel::setSearchQuery,
                onLibraryScopeChanged = libraryViewModel::setScope,
                onLibraryFilterChanged = libraryViewModel::setFilter,
                onLibraryDateChanged = libraryViewModel::setDateFilter,
                onLibrarySortChanged = libraryViewModel::setSortOrder,
                onToggleLibrarySelection = libraryViewModel::toggleSelection,
                onClearLibrarySelection = libraryViewModel::clearSelection,
                onTrashLibrarySelection = libraryViewModel::trashSelected,
                onRestoreLibrarySelection = libraryViewModel::restoreSelected,
                onPurgeLibrarySelection = libraryViewModel::purgeSelected,
                onTrashLibraryItem = libraryViewModel::trashItem,
                onRestoreLibraryItem = libraryViewModel::restoreItem,
                onMoveSelectedToProject = libraryViewModel::setProjectForSelected,
                onUpdateHistoryTitle = libraryViewModel::updateTitle,
                onUpdateHistoryProject = libraryViewModel::updateItemProject,
                onCreateHistoryProject = libraryViewModel::createProject,
                onRenameHistoryProject = libraryViewModel::renameProject,
                onDeleteHistoryProject = libraryViewModel::deleteProject,
                onLoadTranscriptSnapshot = libraryViewModel::loadSnapshot,
                onSummarizeLibrary = libraryViewModel::summarizeCurrent,
                onTranslateLibrary = libraryViewModel::translateCurrent,
                onPolishLibrary = libraryViewModel::polishCurrent,
                onRetryLibraryLlm = libraryViewModel::retryLlm,
                aiWorkspaceOptionsActions = remember(libraryViewModel) { libraryViewModel.aiWorkspaceOptionsActions() },
                onClearLibraryLlmConfigurationPrompt = libraryViewModel::clearLlmConfigurationPrompt,
                onCloseTranscriptSnapshot = libraryViewModel::closeSnapshot,
                onExportTranscript = libraryViewModel::exportTranscript,
                onTogglePlayback = libraryViewModel::togglePlayback,
                onSeekPlayback = libraryViewModel::seekPlayback,
                onSkipPlayback = libraryViewModel::skipPlayback,
                onSetPlaybackSpeed = libraryViewModel::setPlaybackSpeed,
                onPausePlayback = libraryViewModel::pausePlayback,
                onReleasePlayback = libraryViewModel::releasePlayback,
                onStartTranscriptEdit = libraryViewModel::startEditing,
                onEditTranscriptSegment = libraryViewModel::editSegment,
                onUpdateTranscriptText = libraryViewModel::updateSegmentText,
                onUpdateTranscriptTranslation = libraryViewModel::updateSegmentTranslation,
                onDeleteTranscriptSegment = libraryViewModel::deleteSegment,
                onMergeTranscriptSegment = libraryViewModel::mergeNextSegment,
                onSplitTranscriptSegment = libraryViewModel::splitSegment,
                onUndoTranscriptEdit = libraryViewModel::undoEdit,
                onRedoTranscriptEdit = libraryViewModel::redoEdit,
                onSaveTranscriptEdit = libraryViewModel::saveEdit,
                onDiscardTranscriptEdit = libraryViewModel::discardEdit,
                onFlushTranscriptEdit = libraryViewModel::persistEditDraft,
                pendingOpenHistoryId = pendingOpenHistoryId,
                onPendingOpenHistoryIdConsumed = { pendingOpenHistoryId = null },
                onTranscribeWithCloud = libraryViewModel::transcribeWithCloud,
                onImportAudio = libraryViewModel::importAudio,
                onCancelAudioImport = libraryViewModel::cancelAudioImport,
                onCancelAudioImportJob = libraryViewModel::cancelAudioImportJob,
                onDismissFailedAudioImport = libraryViewModel::dismissAudioImportFailure,
                onTranscribeWithCurrentEngine = libraryViewModel::transcribeWithCurrentEngine,
                onCloudProviderSelected = onlineModelsViewModel::selectProvider,
                onOpenOnlineProvider = onlineModelsViewModel::openProvider,
                onCloudApiKeyInputChanged = onlineModelsViewModel::onApiKeyInputChanged,
                onSaveCloudApiKey = onlineModelsViewModel::saveApiKey,
                onClearCloudApiKey = onlineModelsViewModel::clearApiKey,
                onUpdateOnlineProviderField = onlineModelsViewModel::updateProviderField,
                onSetOnlineModelAdded = onlineModelsViewModel::setModelAdded,
                onTestOnlineModelConnection = onlineModelsViewModel::testModelConnection,
                onSelectModel = recognitionSettingsViewModel::selectModel,
                onDownloadLocalModel = { modelId -> recognitionSettingsViewModel.downloadLocalModel(modelId) },
                onConfirmMeteredModelDownload = recognitionSettingsViewModel::confirmMeteredDownload,
                onDismissMeteredModelDialogs = recognitionSettingsViewModel::dismissMeteredDownloadDialogs,
                onValidateLocalModel = recognitionSettingsViewModel::validateLocalModel,
                onDeleteLocalModel = recognitionSettingsViewModel::deleteLocalModel,
                onRefreshRecognitionCatalog = recognitionSettingsViewModel::refreshCatalog,
                onRefreshSync = syncSettingsViewModel::refresh,
                onTestSyncProvider = syncSettingsViewModel::testProvider,
                onCreateSync = syncSettingsViewModel::create,
                onJoinSync = syncSettingsViewModel::join,
                onUnlockSync = syncSettingsViewModel::unlock,
                onUnlockSyncWithRecovery = syncSettingsViewModel::unlockWithRecovery,
                onRunSync = syncSettingsViewModel::runNow,
                onPauseSync = syncSettingsViewModel::setPaused,
                onLockSync = syncSettingsViewModel::lock,
                onDisconnectSync = syncSettingsViewModel::disconnect,
                onGenerateSyncRecoveryKey = syncSettingsViewModel::generateRecoveryKey,
                onExportSyncRecoveryKey = syncSettingsViewModel::exportRecoveryKey,
                onConsumeSyncRecoveryKey = syncSettingsViewModel::consumeRecoveryKey,
                onResolveSyncConflict = syncSettingsViewModel::resolveConflict,
                onLoadSyncConflict = syncSettingsViewModel::loadConflict,
                onChangeSyncPreset = syncSettingsViewModel::changePreset,
                onChangeSyncPassword = syncSettingsViewModel::changePassword,
                onDiscoverSyncVaults = syncSettingsViewModel::discoverVaults,
                onCreateSyncWithVaultId = syncSettingsViewModel::create,
                onApplySyncPairingToken = syncSettingsViewModel::applyPairingToken,
                onClearSyncPairingNotice = syncSettingsViewModel::clearPairingNotice,
                onClearSyncTestStatus = syncSettingsViewModel::clearTestStatus,
                onClearSyncPasswordChangedSuccess = syncSettingsViewModel::clearPasswordChangedSuccess,
                onCreateSyncWithScope = syncSettingsViewModel::create,
                onJoinSyncWithScope = syncSettingsViewModel::join,
                onUpdateSyncScope = syncSettingsViewModel::updateScope,
                onCreateSyncPairingBundle = syncSettingsViewModel::generatePairingBundle,
                onConsumeSyncPairingBundle = syncSettingsViewModel::consumePairingBundle,
                onJoinWithSyncPairingToken = syncSettingsViewModel::joinWithPairingToken,
                onUpgradeSyncVault = syncSettingsViewModel::upgradeRemoteVault,
                onClearSyncUpgradePrompt = syncSettingsViewModel::clearUpgradePrompt,
                syncExtendedActions = com.sona.android.app.feature.settings.SyncExtendedActions(
                    onPreviewJoin = syncSettingsViewModel::previewJoin,
                    onClearJoinPreview = syncSettingsViewModel::clearJoinPreview,
                    onAcknowledgeRecoveryBackup = syncSettingsViewModel::acknowledgeRecoveryBackup,
                    onUpdateSyncPolicy = syncSettingsViewModel::updateSyncPolicy,
                    onUpdateProviderConfig = syncSettingsViewModel::updateProviderConfig,
                    onRefreshDevices = syncSettingsViewModel::refreshDevices,
                    onRenameCurrentDevice = syncSettingsViewModel::renameCurrentDevice,
                    onRemoveDevice = syncSettingsViewModel::removeDevice,
                    onResolveAllConflicts = syncSettingsViewModel::resolveAllConflicts,
                    onClearProviderUpdatedNotice = syncSettingsViewModel::clearProviderUpdatedNotice,
                    onUpgradeCurrentVault = syncSettingsViewModel::upgradeCurrentVault,
                    onUpgradeLockedVault = syncSettingsViewModel::upgradeLockedVault,
                ),
            )
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        consumeOpenHistoryIntent(intent)
    }

    override fun onResume() {
        super.onResume()
        onHostResumedInstallCheck?.invoke()
        lifecycleScope.launch {
            val syncState = runCatching { container.syncOperations.status().state }.getOrNull()
            if (syncState != null && syncState !in setOf(
                    SyncLifecycleState.DISABLED,
                    SyncLifecycleState.LOCKED,
                    SyncLifecycleState.PAUSED,
                    SyncLifecycleState.SYNCING,
                )
            ) {
                container.syncWork.scheduleImmediate()
            }
        }
    }

    private fun consumeOpenHistoryIntent(intent: Intent?) {
        val historyId = intent?.getStringExtra(EXTRA_AUDIO_IMPORT_HISTORY_ID)
            ?.takeIf(String::isNotBlank)
            ?: return
        pendingOpenHistoryId = historyId
        intent.removeExtra(EXTRA_AUDIO_IMPORT_HISTORY_ID)
    }

    private fun currentAppLanguage(): AppLanguage = AppLanguage.fromLanguageTags(
        AppCompatDelegate.getApplicationLocales().toLanguageTags(),
    )

    private fun setAppLanguage(language: AppLanguage) {
        val locales = if (language == AppLanguage.SYSTEM) {
            LocaleListCompat.getEmptyLocaleList()
        } else {
            LocaleListCompat.forLanguageTags(language.languageTag)
        }
        AppCompatDelegate.setApplicationLocales(locales)
    }
}
