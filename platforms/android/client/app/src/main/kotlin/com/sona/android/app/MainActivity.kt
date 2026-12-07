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
import com.sona.android.adapters.android.sync.shouldTriggerForegroundResumeSync
import com.sona.android.app.composition.SonaAppContainer
import com.sona.android.app.composition.SonaAppViewModels
import com.sona.android.app.feature.bootstrap.SonaBootstrapViewModel
import com.sona.android.app.feature.library.LibraryViewModel
import com.sona.android.app.feature.recording.MicrophonePermissionPolicy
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
import com.sona.android.app.notification.AndroidModelDownloadNotificationManager
import com.sona.android.app.notification.SonaNotificationChannels
import com.sona.android.app.ui.theme.resolveDarkTheme
import com.sona.android.application.recording.LiveRecordingState
import com.sona.android.application.settings.AppBuildInfo
import com.sona.android.application.settings.AppUpdateChannel
import com.sona.android.application.sync.SyncLifecycleState
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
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
    private var onHostResumedInstallCheck: (() -> Unit)? = null
    private var lastForegroundResumeSyncElapsedMs: Long? = null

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
            val buildInfo = remember {
                AppBuildInfo(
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
            }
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
                    AndroidModelDownloadNotificationManager(applicationContext),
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

            // Root collects only lightweight appearance state; all other domains subscribe at route/leaf scope.
            val appearanceState by appearanceSettingsViewModel.state.collectAsStateWithLifecycle()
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

            // Defer non-critical startup sync and update checks until after first frame settles.
            LaunchedEffect(syncSettingsViewModel, aboutSettingsViewModel) {
                withFrameNanos { }
                delay(COLD_START_DEFER_MS)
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

            LaunchedEffect(libraryViewModel, vocabularySettingsViewModel) {
                libraryViewModel.state
                    .map { it.projects }
                    .distinctUntilChanged()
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

            LaunchedEffect(recordingViewModel, libraryViewModel, syncSettingsViewModel) {
                var wasCompleted = recordingViewModel.state.value is LiveRecordingState.Completed
                recordingViewModel.state.collect { state ->
                    val isCompleted = state is LiveRecordingState.Completed
                    if (isCompleted && !wasCompleted) {
                        libraryViewModel.refresh()
                        val currentSync = syncSettingsViewModel.state.value
                        if (currentSync.syncPolicy.autoSyncEnabled &&
                            currentSync.status.state !in setOf(
                                SyncLifecycleState.DISABLED,
                                SyncLifecycleState.LOCKED,
                                SyncLifecycleState.PAUSED,
                            )
                        ) {
                            container.syncWork.scheduleAfterLocalChange()
                        }
                    }
                    wasCompleted = isCompleted
                }
            }

            SonaApp(
                viewModels = appViewModels,
                appearanceState = appearanceState,
                pendingOpenHistoryId = pendingOpenHistoryId,
                onPendingOpenHistoryIdConsumed = { pendingOpenHistoryId = null },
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
            val status = runCatching { container.syncOperations.status() }.getOrNull() ?: return@launch
            val policy = runCatching { container.syncPolicy.load() }.getOrNull() ?: return@launch
            val nowElapsed = SystemClock.elapsedRealtime()
            if (shouldTriggerForegroundResumeSync(
                    status = status,
                    policy = policy,
                    nowElapsedMs = nowElapsed,
                    lastTriggeredElapsedMs = lastForegroundResumeSyncElapsedMs,
                )
            ) {
                lastForegroundResumeSyncElapsedMs = nowElapsed
                container.syncWork.scheduleAutoForeground(policy)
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
