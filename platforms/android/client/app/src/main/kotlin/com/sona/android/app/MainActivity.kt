package com.sona.android.app

import android.content.Intent
import android.graphics.Color as AndroidColor
import android.os.Bundle
import android.os.SystemClock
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
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.core.os.LocaleListCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.sona.android.adapters.android.audio.EXTRA_AUDIO_IMPORT_HISTORY_ID
import com.sona.android.app.composition.SonaAppContainer
import com.sona.android.app.composition.SonaAppViewModels
import com.sona.android.app.feature.bootstrap.SonaBootstrapViewModel
import com.sona.android.app.feature.library.LibraryViewModel
import com.sona.android.app.feature.recording.MicrophonePermissionPolicy
import com.sona.android.app.feature.recording.RecordingForegroundService
import com.sona.android.app.feature.recording.RecordingViewModel
import com.sona.android.app.feature.settings.AboutSettingsViewModel
import com.sona.android.app.feature.settings.AppLanguage
import com.sona.android.app.feature.settings.AppearanceSettingsViewModel
import com.sona.android.app.feature.settings.GeneralDiagnosticsViewModel
import com.sona.android.app.feature.settings.LlmSettingsViewModel
import com.sona.android.app.feature.settings.OnlineModelsViewModel
import com.sona.android.app.feature.settings.RecognitionSettingsViewModel
import com.sona.android.app.feature.settings.SyncSettingsViewModel
import com.sona.android.app.feature.settings.VocabularySettingsViewModel
import com.sona.android.app.navigation.SonaApp
import com.sona.android.app.navigation.isCaptureActive
import com.sona.android.app.notification.AndroidAppUpdateNotificationManager
import com.sona.android.app.notification.SonaNotificationChannels
import com.sona.android.app.ui.theme.resolveDarkTheme
import com.sona.android.application.recording.LiveRecordingState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

private const val DEFAULT_DARK_SCRIM = 0x801B1B1B.toInt()
private const val COLD_START_DEFER_MS = 450L

class MainActivity : AppCompatActivity() {
    private val container: SonaAppContainer by lazy {
        (application as SonaApplication).container
    }
    private var pendingOpenHistoryId by mutableStateOf<String?>(null)
    private var pendingOpenRecordingSheet by mutableStateOf(false)
    private var pendingOpenAppUpdate by mutableStateOf(false)
    private var pendingInstallAppUpdate by mutableStateOf(false)
    private var onHostResumedInstallCheck: (() -> Unit)? = null
    private var onHostResumedAudioCleanupCheck: (() -> Unit)? = null
    private var onHostResumedSyncStatusRefresh: (() -> Unit)? = null
    private var startupCleanupStarted = false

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
                    scheduleAudioImport = container.scheduleAudioImport,
                    scheduleAudioRetranscription = container.scheduleAudioRetranscription,
                    audioImportJobs = container.audioImportJobsController,
                    projects = container.projectWorkspace,
                    exporter = container.transcriptExports,
                    files = container.fileTransfers,
                    speakerReview = container.speakerReview,
                    editor = container.transcriptEditor,
                    mediaSources = container.historyMediaSources,
                    playback = container.audioPlayback,
                    editRecovery = container.transcriptEditRecovery,
                    llmTasks = container.llmTasks,
                    llmHistory = container.llmHistory,
                    llmConfiguration = container.llmConfiguration,
                    vocabularyConfig = container.vocabularyConfig,
                    recognitionSettings = container.recognitionSettings,
                    batchCredentials = container.batchCredentialSettings,
                    onlineAsrCatalog = container.onlineAsrCatalog,
                    onlineAsrConfig = container.onlineAsrConfig,
                    localModelCatalog = container.recognitionModelCatalog,
                    speakerSettings = container.speakerSettings,
                    speakerModels = container.speakerModelStorage,
                    speakerProfiles = container.speakerProfiles,
                ),
            )
            val appearanceSettingsViewModel: AppearanceSettingsViewModel = viewModel(
                factory = AppearanceSettingsViewModel.factory(container.appearanceSettings),
            )
            val buildInfo = container.appBuildInfo
            val aboutSettingsViewModel: AboutSettingsViewModel = viewModel(
                factory = AboutSettingsViewModel.factory(container.appUpdateCoordinator),
            )
            SideEffect {
                onHostResumedInstallCheck = aboutSettingsViewModel::onHostResumed
            }
            val generalDiagnosticsViewModel: GeneralDiagnosticsViewModel = viewModel(
                factory = GeneralDiagnosticsViewModel.factory(
                    generalSettings = container.generalSettings,
                    protectedHistoryIds = libraryViewModel::protectedAudioHistoryIds,
                    onAudioCleaned = libraryViewModel::refresh,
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
                    deferInitialLoad = true,
                ),
            )
            SideEffect {
                onHostResumedAudioCleanupCheck = generalDiagnosticsViewModel::runAutoAudioCleanupIfDue
            }
            val onlineModelsViewModel: OnlineModelsViewModel = viewModel(
                factory = OnlineModelsViewModel.factory(
                    credentialSettings = container.batchCredentialSettings,
                    credentialResolver = container.batchCredentialResolver,
                    catalogPort = container.onlineAsrCatalog,
                    configPort = container.onlineAsrConfig,
                    connectionTestPort = container.onlineAsrConnectionTest,
                    recognitionSettings = container.recognitionSettings,
                    deferInitialLoad = true,
                ),
            )
            val recognitionSettingsViewModel: RecognitionSettingsViewModel = viewModel(
                factory = RecognitionSettingsViewModel.factory(
                    settingsPort = container.recognitionSettings,
                    catalogPort = container.recognitionModelCatalog,
                    deviceCapabilitiesPort = container.recognitionDeviceCapabilities,
                    downloadCoordinator = container.modelDownloadCoordinator,
                    generalSettings = container.generalSettings,
                    networkStatus = container.networkStatus,
                    speakerSettings = container.speakerSettings,
                    speakerModelCatalog = container.speakerModelCatalog,
                    speakerModelStorage = container.speakerModelStorage,
                    speakerProfiles = container.speakerProfiles,
                    companionSettings = container.companionSettings,
                    companionModelCatalog = container.companionModelCatalog,
                    companionModelStorage = container.companionModelStorage,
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
            SideEffect {
                onHostResumedSyncStatusRefresh = syncSettingsViewModel::refreshStatusSilently
            }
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
                    deferInitialLoad = true,
                    speakerProfiles = container.speakerProfiles,
                ),
            )

            val appViewModels = remember(
                bootstrapViewModel,
                recordingViewModel,
                libraryViewModel,
                appearanceSettingsViewModel,
                aboutSettingsViewModel,
                generalDiagnosticsViewModel,
                onlineModelsViewModel,
                recognitionSettingsViewModel,
                syncSettingsViewModel,
                llmSettingsViewModel,
                vocabularySettingsViewModel,
            ) {
                SonaAppViewModels(
                    bootstrapViewModel = bootstrapViewModel,
                    recordingViewModel = recordingViewModel,
                    libraryViewModel = libraryViewModel,
                    appearanceSettingsViewModel = appearanceSettingsViewModel,
                    aboutSettingsViewModel = aboutSettingsViewModel,
                    generalDiagnosticsViewModel = generalDiagnosticsViewModel,
                    onlineModelsViewModel = onlineModelsViewModel,
                    recognitionSettingsViewModel = recognitionSettingsViewModel,
                    syncSettingsViewModel = syncSettingsViewModel,
                    llmSettingsViewModel = llmSettingsViewModel,
                    vocabularySettingsViewModel = vocabularySettingsViewModel,
                    appLanguageProvider = ::currentAppLanguage,
                    onAppLanguageChanged = ::setAppLanguage,
                )
            }

            // Root collects only theme appearance state; readingPreferences and all other domains subscribe at route/leaf scope.
            val initialThemeAppearance = remember(appViewModels) {
                appearanceSettingsViewModel.state.value.withoutReadingPreferences()
            }
            val appearanceState by appViewModels.themeAppearanceFlow.collectAsStateWithLifecycle(
                initialValue = initialThemeAppearance,
            )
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

            // Defer non-critical startup sync, update checks, and history audio cleanup until after first frame settles.
            LaunchedEffect(syncSettingsViewModel, aboutSettingsViewModel, generalDiagnosticsViewModel) {
                withFrameNanos { }
                delay(COLD_START_DEFER_MS)
                syncSettingsViewModel.refresh()
                aboutSettingsViewModel.checkOnStartupIfEnabled()
                startupCleanupStarted = true
                generalDiagnosticsViewModel.runAutoAudioCleanupIfDue()
            }

            LaunchedEffect(container.syncDataChangedEvents) {
                container.syncDataChangedEvents.collect {
                    libraryViewModel.refreshSilently()
                    syncSettingsViewModel.refreshStatusSilently()
                    vocabularySettingsViewModel.refreshProjects()
                }
            }

            LaunchedEffect(container.syncExecutionEvents, syncSettingsViewModel) {
                container.syncExecutionEvents.collect { event ->
                    syncSettingsViewModel.onSyncExecutionEvent(event)
                }
            }

            LaunchedEffect(container.syncQueueTerminalEvents, syncSettingsViewModel) {
                container.syncQueueTerminalEvents.collect {
                    syncSettingsViewModel.onSyncQueueTerminated()
                }
            }

            LaunchedEffect(libraryViewModel, vocabularySettingsViewModel) {
                libraryViewModel.state
                    .map { it.projects }
                    .distinctUntilChanged()
                    .drop(1)
                    .collect {
                        vocabularySettingsViewModel.refreshProjects()
                    }
            }

            val activityLifecycleOwner = LocalLifecycleOwner.current
            LaunchedEffect(activityLifecycleOwner, syncSettingsViewModel, recordingViewModel, libraryViewModel) {
                activityLifecycleOwner.lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
                    while (isActive) {
                        val syncState = syncSettingsViewModel.state.value
                        val pollIntervalMs = (syncState.status.recommendedPollIntervalMs ?: 45_000L)
                            .coerceAtLeast(45_000L)
                        delay(pollIntervalMs)
                        val canPoll = !recordingViewModel.state.value.isCaptureActive() &&
                            !libraryViewModel.state.value.editor.active
                        syncSettingsViewModel.pollForegroundIfIdle(canPoll = canPoll)
                    }
                }
            }

            LaunchedEffect(recordingViewModel, libraryViewModel) {
                var previousCompletedId =
                    (recordingViewModel.state.value as? LiveRecordingState.Completed)?.historyId
                recordingViewModel.state
                    .map { (it as? LiveRecordingState.Completed)?.historyId }
                    .distinctUntilChanged()
                    .collect { completedId ->
                        if (completedId != null && completedId != previousCompletedId) {
                            libraryViewModel.refresh()
                        }
                        previousCompletedId = completedId
                    }
            }

            SonaApp(
                viewModels = appViewModels,
                appearanceState = appearanceState,
                pendingOpenHistoryId = pendingOpenHistoryId,
                onPendingOpenHistoryIdConsumed = { pendingOpenHistoryId = null },
                pendingOpenRecordingSheet = pendingOpenRecordingSheet,
                onPendingOpenRecordingSheetConsumed = { pendingOpenRecordingSheet = false },
                pendingOpenAppUpdate = pendingOpenAppUpdate,
                onPendingOpenAppUpdateConsumed = { pendingOpenAppUpdate = false },
                pendingInstallAppUpdate = pendingInstallAppUpdate,
                onPendingInstallAppUpdateConsumed = { pendingInstallAppUpdate = false },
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
        if (startupCleanupStarted) {
            onHostResumedAudioCleanupCheck?.invoke()
            onHostResumedSyncStatusRefresh?.invoke()
        }
        lifecycleScope.launch(Dispatchers.IO) {
            val status = runCatching { container.syncOperations.status() }.getOrNull() ?: return@launch
            val policy = runCatching { container.syncPolicy.load() }.getOrNull() ?: return@launch
            container.maybeScheduleForegroundResumeSync(
                status = status,
                policy = policy,
                nowElapsedMs = SystemClock.elapsedRealtime(),
            )
        }
    }

    private fun consumeOpenHistoryIntent(intent: Intent?) {
        if (intent == null) return
        if ((intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) return
        if (intent.getBooleanExtra(RecordingForegroundService.EXTRA_OPEN_RECORDING_SHEET, false)) {
            pendingOpenRecordingSheet = true
            intent.removeExtra(RecordingForegroundService.EXTRA_OPEN_RECORDING_SHEET)
        }
        if (intent.getBooleanExtra(AndroidAppUpdateNotificationManager.EXTRA_INSTALL_APP_UPDATE, false)) {
            pendingInstallAppUpdate = true
            intent.removeExtra(AndroidAppUpdateNotificationManager.EXTRA_INSTALL_APP_UPDATE)
        }
        if (intent.getBooleanExtra(AndroidAppUpdateNotificationManager.EXTRA_OPEN_APP_UPDATE, false)) {
            pendingOpenAppUpdate = true
            intent.removeExtra(AndroidAppUpdateNotificationManager.EXTRA_OPEN_APP_UPDATE)
        }
        val historyId = intent.getStringExtra(EXTRA_AUDIO_IMPORT_HISTORY_ID)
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
