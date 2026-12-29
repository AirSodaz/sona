package com.sona.android.app.composition

import android.annotation.SuppressLint
import android.content.Context
import com.sona.android.adapters.android.audio.AndroidAudioImportJobAdapter
import com.sona.android.adapters.android.audio.AndroidAudioPlaybackAdapter
import com.sona.android.adapters.android.audio.AndroidAudioTranscoder
import com.sona.android.adapters.android.audio.AndroidMicrophoneCapturePort
import com.sona.android.adapters.android.audio.AudioImportWorkerFactory
import com.sona.android.adapters.android.audio.FrameworkAudioRecordBackend
import com.sona.android.adapters.android.credential.AndroidKeyStoreCredentialStore
import com.sona.android.adapters.android.data.AndroidSafFileTransferAdapter
import com.sona.android.adapters.android.recovery.AndroidTranscriptEditRecoveryAdapter
import com.sona.android.adapters.android.recovery.RecoveryCoordinator
import com.sona.android.adapters.android.settings.AndroidApkInstaller
import com.sona.android.adapters.android.settings.AndroidAppUpdateAdapter
import com.sona.android.adapters.android.settings.AndroidAppUpdateMetadataStore
import com.sona.android.adapters.android.settings.AndroidFileLogger
import com.sona.android.adapters.android.settings.AndroidLegacyDataStoreSettingsSource
import com.sona.android.adapters.android.settings.AndroidLocalAsrDeviceCapabilities
import com.sona.android.adapters.android.settings.AndroidNetworkStatus
import com.sona.android.adapters.android.sync.AndroidAppCredentialBridge
import com.sona.android.adapters.android.sync.AndroidSyncPolicyRepository
import com.sona.android.adapters.android.sync.AndroidSyncScheduler
import com.sona.android.adapters.android.sync.AndroidSyncSecretStore
import com.sona.android.adapters.android.sync.SyncWorkerFactory
import com.sona.android.adapters.android.sync.shouldTriggerForegroundResumeSync
import com.sona.android.adapters.android.system.AndroidMonotonicClock
import com.sona.android.adapters.android.system.UuidRecordingIdPort
import com.sona.android.adapters.uniffi.bootstrap.UniffiSonaBootstrapAdapter
import com.sona.android.adapters.uniffi.config.UniffiAppConfigStore
import com.sona.android.adapters.uniffi.config.UniffiUnifiedConfigRepository
import com.sona.android.adapters.uniffi.data.UniffiTranscriptExportAdapter
import com.sona.android.adapters.uniffi.library.UniffiProjectWorkspaceAdapter
import com.sona.android.adapters.uniffi.library.UniffiSpeakerReviewAdapter
import com.sona.android.adapters.uniffi.library.UniffiTranscriptEditorAdapter
import com.sona.android.adapters.uniffi.llm.UniffiLlmAdapter
import com.sona.android.adapters.uniffi.llm.UniffiLlmCatalogAdapter
import com.sona.android.adapters.uniffi.llm.UniffiLlmConfigAdapter
import com.sona.android.adapters.uniffi.logging.UniffiMobileLoggerAdapter
import com.sona.android.adapters.uniffi.recording.UniffiCompanionModelCatalogAdapter
import com.sona.android.adapters.uniffi.recording.UniffiCompanionModelStorageAdapter
import com.sona.android.adapters.uniffi.recording.UniffiCompanionSettingsAdapter
import com.sona.android.adapters.uniffi.recording.UniffiLocalAsrModelCatalogAdapter
import com.sona.android.adapters.uniffi.recording.UniffiLocalAsrModelStorageAdapter
import com.sona.android.adapters.uniffi.recording.UniffiLocalBatchTranscriptionAdapter
import com.sona.android.adapters.uniffi.recording.UniffiOnlineAsrCatalogAdapter
import com.sona.android.adapters.uniffi.recording.UniffiOnlineAsrConfigAdapter
import com.sona.android.adapters.uniffi.recording.UniffiOnlineBatchTranscriptionAdapter
import com.sona.android.adapters.uniffi.recording.UniffiRecordingHistoryAdapter
import com.sona.android.adapters.uniffi.recording.UniffiStreamingProviderCatalogAdapter
import com.sona.android.adapters.uniffi.recording.UniffiStreamingTranscriptionAdapter
import com.sona.android.adapters.uniffi.recovery.UniffiRecoveryAdapter
import com.sona.android.adapters.uniffi.settings.UniffiAppearanceSettingsAdapter
import com.sona.android.adapters.uniffi.settings.UniffiDiagnosticsAdapter
import com.sona.android.adapters.uniffi.settings.UniffiGeneralSettingsAdapter
import com.sona.android.adapters.uniffi.settings.UniffiRecognitionSettingsAdapter
import com.sona.android.adapters.uniffi.settings.UniffiStorageUsageAdapter
import com.sona.android.adapters.uniffi.speaker.UniffiSpeakerConfigAdapter
import com.sona.android.adapters.uniffi.speaker.UniffiSpeakerModelCatalogAdapter
import com.sona.android.adapters.uniffi.speaker.UniffiSpeakerModelStorageAdapter
import com.sona.android.adapters.uniffi.speaker.UniffiSpeakerProfileAdapter
import com.sona.android.adapters.uniffi.sync.UniffiAppCredentialBridgeRegistrar
import com.sona.android.adapters.uniffi.sync.UniffiSyncAdapter
import com.sona.android.adapters.uniffi.sync.UniffiSyncSecretStoreRegistrar
import com.sona.android.adapters.uniffi.vocabulary.UniffiVocabularyConfigAdapter
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import com.sona.android.app.BuildConfig
import com.sona.android.app.feature.recording.AndroidRecordingServiceCommandLauncher
import com.sona.android.app.feature.recording.RecordingForegroundGateway
import com.sona.android.app.feature.settings.AndroidAppUpdateServiceController
import com.sona.android.app.feature.settings.AppUpdateCoordinator
import com.sona.android.app.feature.settings.localmodels.AndroidModelDownloadServiceController
import com.sona.android.app.feature.settings.localmodels.ModelDownloadCoordinator
import com.sona.android.app.notification.AndroidAppUpdateNotificationManager
import com.sona.android.app.notification.AndroidModelDownloadNotificationManager
import com.sona.android.application.bootstrap.LoadSonaBootstrap
import com.sona.android.application.data.LibraryFileTransferPort
import com.sona.android.application.data.TranscriptExportPort
import com.sona.android.application.library.HistoryMediaSourcePort
import com.sona.android.application.library.HistoryWorkspacePort
import com.sona.android.application.library.ProjectWorkspacePort
import com.sona.android.application.library.SpeakerReviewPort
import com.sona.android.application.library.TranscriptEditorPort
import com.sona.android.application.llm.LlmConfigurationPort
import com.sona.android.application.llm.LlmFailureCategory
import com.sona.android.application.llm.LlmRuntimeCatalogPort
import com.sona.android.application.llm.LlmTaskException
import com.sona.android.application.llm.LlmTaskPort
import com.sona.android.application.media.AudioPlaybackPort
import com.sona.android.application.recording.AudioImportEngine
import com.sona.android.application.recording.BatchCredentialResolverPort
import com.sona.android.application.recording.BatchCredentialSettingsPort
import com.sona.android.application.recording.CompanionModelCatalogPort
import com.sona.android.application.recording.CompanionModelStoragePort
import com.sona.android.application.recording.CompanionSettingsPort
import com.sona.android.application.recording.LiveRecordingController
import com.sona.android.application.recording.LiveRecordingCoordinator
import com.sona.android.application.recording.LiveRecordingState
import com.sona.android.application.recording.OnlineAsrCatalogPort
import com.sona.android.application.recording.OnlineAsrConfigPort
import com.sona.android.application.recording.OnlineAsrConnectionTestPort
import com.sona.android.application.recording.RunAudioImport
import com.sona.android.application.recording.ScheduleAudioImport
import com.sona.android.application.recording.ScheduleAudioRetranscription
import com.sona.android.application.recovery.TranscriptEditRecoveryPort
import com.sona.android.application.settings.ApkInstallerPort
import com.sona.android.application.settings.AppBuildInfo
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.AppLogPort
import com.sona.android.application.settings.AppUpdateChannel
import com.sona.android.application.settings.AppUpdateDownloadPort
import com.sona.android.application.settings.AppUpdateStateStorePort
import com.sona.android.application.settings.AppearanceSettingsPort
import com.sona.android.application.settings.CheckForAppUpdate
import com.sona.android.application.settings.DiagnosticsPort
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.NetworkStatusPort
import com.sona.android.application.settings.StorageUsagePort
import com.sona.android.application.speaker.SpeakerModelCatalogPort
import com.sona.android.application.speaker.SpeakerModelStoragePort
import com.sona.android.application.speaker.SpeakerProfilePort
import com.sona.android.application.speaker.SpeakerSettingsPort
import com.sona.android.application.sync.SyncExecutionEvent
import com.sona.android.application.sync.SyncPolicyPort
import com.sona.android.application.sync.SyncPort
import com.sona.android.application.sync.SyncSchedulerPort
import com.sona.android.application.sync.SyncSecretStorePort
import com.sona.android.application.vocabulary.VocabularyConfigPort
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.retryWhen
import kotlinx.coroutines.launch

class SonaAppContainer(context: Context) {
    private val appContext = context.applicationContext
    private val processScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val appDataDir = appContext.filesDir.absolutePath
    private val bootstrapPort = UniffiSonaBootstrapAdapter()
    private val defaultAppLogLevel = if (BuildConfig.DEBUG) AppLogLevel.DEBUG else AppLogLevel.INFO
    private val syncPolicyRepository = AndroidSyncPolicyRepository.create(appContext)
    private val syncScheduler = AndroidSyncScheduler.create(appContext, syncPolicyRepository)
    private val legacySettingsSource = AndroidLegacyDataStoreSettingsSource(
        context = appContext,
        defaultLogLevel = defaultAppLogLevel,
    )
    private val unifiedConfigRepository = UniffiUnifiedConfigRepository(
        appDataDir = appDataDir,
        onPortableLocalChange = syncScheduler::scheduleAfterLocalChange,
        legacySettingsSource = legacySettingsSource,
        defaultLogLevel = defaultAppLogLevel,
    )
    private val appearanceSettingsRepository = UniffiAppearanceSettingsAdapter(unifiedConfigRepository)
    private val syncSecretStore = AndroidSyncSecretStore.create(appContext)
    private val syncSecretStoreRegistration = UniffiSyncSecretStoreRegistrar().apply {
        register(appDataDir, syncSecretStore)
    }
    private val generalSettingsRepository = UniffiGeneralSettingsAdapter(
        unifiedConfig = unifiedConfigRepository,
        defaultLogLevel = defaultAppLogLevel,
    )
    private val fileLogger = AndroidFileLogger(
        context = appContext,
        initialLevel = defaultAppLogLevel,
        onLevelChanged = UniffiMobileLoggerAdapter::applyLevel,
    ).also { logger ->
        UniffiMobileLoggerAdapter.setSink(logger::append)
        processScope.launch(Dispatchers.IO) {
            generalSettingsRepository.settings
                .retryWhen { cause, _ ->
                    if (cause is kotlinx.coroutines.CancellationException) {
                        false
                    } else {
                        delay(1_000L)
                        true
                    }
                }
                .collect { settings ->
                    runCatching { logger.applyLogLevel(settings.logLevel) }
                }
        }
    }
    private val appUpdates = AndroidAppUpdateAdapter(appContext)
    private val appUpdateMetadataStore: AppUpdateStateStorePort = AndroidAppUpdateMetadataStore(appContext)
    private val apkInstallerAdapter = AndroidApkInstaller(appContext)
    private val networkStatusAdapter = AndroidNetworkStatus(appContext)
    private val localAsrDeviceCapabilities = AndroidLocalAsrDeviceCapabilities.create(appContext)
    private val modelsDir = File(appContext.filesDir, "models").absolutePath
    private val localAsrModelCatalog = UniffiLocalAsrModelCatalogAdapter()
    private val localAsrModelStorage = UniffiLocalAsrModelStorageAdapter(
        modelsDir = modelsDir,
    )
    private val companionModelCatalogAdapter = UniffiCompanionModelCatalogAdapter()
    private val companionModelStorageAdapter = UniffiCompanionModelStorageAdapter(
        modelsDir = modelsDir,
    )
    private val companionSettingsAdapter = UniffiCompanionSettingsAdapter(unifiedConfigRepository)
    private val speakerModelCatalogAdapter = UniffiSpeakerModelCatalogAdapter()
    private val speakerModelStorageAdapter = UniffiSpeakerModelStorageAdapter(
        modelsDir = modelsDir,
    )
    private val speakerConfigAdapter = UniffiSpeakerConfigAdapter(unifiedConfigRepository)
    private val audioTranscoder = AndroidAudioTranscoder.create(appContext)
    private val speakerProfileAdapter = UniffiSpeakerProfileAdapter(
        appDataDir = appDataDir,
        transcoder = audioTranscoder,
        onLocalChange = syncScheduler::scheduleAfterLocalChange,
    )
    private val onlineAsrCatalogAdapter = UniffiOnlineAsrCatalogAdapter()
    private val appConfigStore = UniffiAppConfigStore(
        appDataDir = appDataDir,
        onLocalChange = syncScheduler::scheduleAfterLocalChange,
    )
    private val onlineAsrConfigAdapter = UniffiOnlineAsrConfigAdapter(unifiedConfigRepository)
    private val unifiedCredentialStore = AndroidKeyStoreCredentialStore.create(
        context = appContext,
        onLocalChange = syncScheduler::scheduleAfterLocalChange,
    )
    private val batchCredentialRepository = unifiedCredentialStore.asBatchCredentialRepository()
    private val llmCredentialStore = unifiedCredentialStore.asLlmCredentialStore()
    private val llmConfigAdapter = UniffiLlmConfigAdapter(unifiedConfigRepository, llmCredentialStore)
    private val llmRuntimeCatalogAdapter = UniffiLlmCatalogAdapter(llmConfigAdapter)
    private val vocabularyConfigAdapter = UniffiVocabularyConfigAdapter(
        appConfigStore = appConfigStore,
        unifiedConfig = unifiedConfigRepository,
    )
    private val appCredentialBridge = AndroidAppCredentialBridge(unifiedCredentialStore)
    private val appCredentialBridgeRegistration = UniffiAppCredentialBridgeRegistrar().apply {
        register(appDataDir, appCredentialBridge)
    }
    private val recognitionSettingsRepository = UniffiRecognitionSettingsAdapter(
        unifiedConfig = unifiedConfigRepository,
        storage = localAsrModelStorage,
        deviceCapabilities = localAsrDeviceCapabilities,
        generalSettings = generalSettingsRepository,
        onlineCatalog = onlineAsrCatalogAdapter,
    )
    private val _syncDataChangedEvents = MutableSharedFlow<Unit>(extraBufferCapacity = 1)
    val syncDataChangedEvents: SharedFlow<Unit> = _syncDataChangedEvents.asSharedFlow()
    private val _syncExecutionEvents = MutableSharedFlow<SyncExecutionEvent>(extraBufferCapacity = 16)
    val syncExecutionEvents: SharedFlow<SyncExecutionEvent> = _syncExecutionEvents.asSharedFlow()
    val syncQueueTerminalEvents: Flow<Unit> = syncScheduler.observeQueueTerminalEvents()
    private val sync = UniffiSyncAdapter(
        appDataDir = appDataDir,
        onSyncDataChanged = {
            appConfigStore.reloadConfig()
            unifiedConfigRepository.reload()
            _syncDataChangedEvents.tryEmit(Unit)
        },
        onSyncExecutionEvent = { event ->
            _syncExecutionEvents.tryEmit(event)
        },
    )
    private val recovery = UniffiRecoveryAdapter(appDataDir)
    private val recoveryCoordinator = RecoveryCoordinator(recovery)
    private val transcriptExporter = UniffiTranscriptExportAdapter()
    private val fileTransfer = AndroidSafFileTransferAdapter.create(appContext)
    private val projects = UniffiProjectWorkspaceAdapter(appDataDir, syncScheduler::scheduleAfterLocalChange)
    private val providerCatalog = UniffiStreamingProviderCatalogAdapter(onlineAsrConfigAdapter)
    private val microphoneCapture = AndroidMicrophoneCapturePort(
        backendFactory = ::createAudioBackend,
        readerDispatcher = Dispatchers.IO,
    )
    private val streamingTranscription = UniffiStreamingTranscriptionAdapter(
        speakerProfiles = speakerProfileAdapter,
    )
    private val batchTranscription = UniffiOnlineBatchTranscriptionAdapter(
        appDataDir = appDataDir,
        onSpeakerWarning = { warning ->
            fileLogger.append("WARN", "speaker", "Cloud voiceprint match degraded: $warning")
        },
    )
    private val localBatchTranscription = UniffiLocalBatchTranscriptionAdapter(
        appDataDir = appDataDir,
        onSpeakerWarning = { warning ->
            fileLogger.append("WARN", "speaker", "Local speaker diarization degraded: $warning")
        },
    )
    private val history = UniffiRecordingHistoryAdapter(appDataDir, syncScheduler::scheduleAfterLocalChange)
    private val transcriptEditorAdapter = UniffiTranscriptEditorAdapter(
        appDataDir,
        syncScheduler::scheduleAfterLocalChange,
    )
    private val transcriptEditRecoveryAdapter = AndroidTranscriptEditRecoveryAdapter(recoveryCoordinator)
    private val audioPlaybackAdapter = AndroidAudioPlaybackAdapter.create(appContext)
    private val audioImportJobs = AndroidAudioImportJobAdapter.create(appContext, recoveryCoordinator)
    private val monotonicClock = AndroidMonotonicClock()
    private val recordingIds = UuidRecordingIdPort()

    val loadSonaBootstrap = LoadSonaBootstrap(bootstrapPort)

    val appearanceSettings: AppearanceSettingsPort = appearanceSettingsRepository
    val generalSettings: GeneralSettingsPort = generalSettingsRepository
    val appLogs: AppLogPort = fileLogger
    val appBuildInfo = AppBuildInfo(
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
    val checkForAppUpdate = CheckForAppUpdate(appUpdates)
    val appUpdateDownloader: AppUpdateDownloadPort = appUpdates
    val apkInstaller: ApkInstallerPort = apkInstallerAdapter
    val networkStatus: NetworkStatusPort = networkStatusAdapter
    val storageUsage: StorageUsagePort = UniffiStorageUsageAdapter(appDataDir, appContext.cacheDir)
    val diagnostics: DiagnosticsPort = UniffiDiagnosticsAdapter(
        appDataDir = appDataDir,
        logDirPath = fileLogger.logDirectoryPath,
        recognitionSettings = recognitionSettingsRepository,
        batchCredentials = batchCredentialRepository,
        deviceCapabilities = localAsrDeviceCapabilities,
        appLogs = fileLogger,
    )
    val recognitionSettings = recognitionSettingsRepository
    val recognitionModelCatalog = localAsrModelCatalog
    val recognitionDeviceCapabilities = localAsrDeviceCapabilities
    val speakerSettings: SpeakerSettingsPort = speakerConfigAdapter
    val speakerModelCatalog: SpeakerModelCatalogPort = speakerModelCatalogAdapter
    val speakerModelStorage: SpeakerModelStoragePort = speakerModelStorageAdapter
    val speakerProfiles: SpeakerProfilePort = speakerProfileAdapter
    val companionSettings: CompanionSettingsPort = companionSettingsAdapter
    val companionModelCatalog: CompanionModelCatalogPort = companionModelCatalogAdapter
    val companionModelStorage: CompanionModelStoragePort = companionModelStorageAdapter
    val modelDownloadCoordinator: ModelDownloadCoordinator = ModelDownloadCoordinator(
        settingsPort = recognitionSettingsRepository,
        scope = processScope,
        notificationPort = AndroidModelDownloadNotificationManager(
            context = appContext,
            postOngoingProgress = false,
        ),
        serviceController = AndroidModelDownloadServiceController(appContext),
        speakerModelStorage = speakerModelStorageAdapter,
        companionModelStorage = companionModelStorageAdapter,
        generalSettings = generalSettingsRepository,
        deviceCapabilities = localAsrDeviceCapabilities,
    )
    val onlineAsrCatalog: OnlineAsrCatalogPort = onlineAsrCatalogAdapter
    val onlineAsrConnectionTest: OnlineAsrConnectionTestPort = onlineAsrCatalogAdapter
    val onlineAsrConfig: OnlineAsrConfigPort = onlineAsrConfigAdapter
    val batchCredentialSettings: BatchCredentialSettingsPort = batchCredentialRepository
    val batchCredentialResolver: BatchCredentialResolverPort = batchCredentialRepository
    val llmConfiguration: LlmConfigurationPort = llmConfigAdapter
    val llmRuntimeCatalog: LlmRuntimeCatalogPort = llmRuntimeCatalogAdapter
    val vocabularyConfig: VocabularyConfigPort = vocabularyConfigAdapter
    val llmTasks: LlmTaskPort = UniffiLlmAdapter(
        configResolver = { slot ->
            val resolved = llmConfigAdapter.resolveConfigForFeature(slot)
                ?: throw LlmTaskException(LlmFailureCategory.NOT_CONFIGURED)
            val key = llmConfigAdapter.loadApiKey(resolved.providerId).orEmpty()
            resolved to key
        },
    )
    val syncSecrets: SyncSecretStorePort = syncSecretStore
    val syncOperations: SyncPort = sync
    val syncWork: SyncSchedulerPort = syncScheduler
    val syncPolicy: SyncPolicyPort = syncPolicyRepository
    private val foregroundSyncLock = Any()
    private var lastForegroundResumeSyncElapsedMs: Long? = null

    fun maybeScheduleForegroundResumeSync(
        status: com.sona.android.application.sync.SyncStatus,
        policy: com.sona.android.application.sync.SyncPolicy,
        nowElapsedMs: Long,
    ): Boolean {
        synchronized(foregroundSyncLock) {
            if (!shouldTriggerForegroundResumeSync(
                    status = status,
                    policy = policy,
                    nowElapsedMs = nowElapsedMs,
                    lastTriggeredElapsedMs = lastForegroundResumeSyncElapsedMs,
                )
            ) {
                return false
            }
            lastForegroundResumeSyncElapsedMs = nowElapsedMs
        }
        syncWork.scheduleAutoForeground(policy)
        return true
    }
    val transcriptExports: TranscriptExportPort = transcriptExporter
    val fileTransfers: LibraryFileTransferPort = fileTransfer
    val projectWorkspace: ProjectWorkspacePort = projects
    val recordingLibrary: HistoryWorkspacePort = history
    val llmHistory: com.sona.android.application.llm.LlmHistorySummaryPort = history
    val speakerReview: SpeakerReviewPort = UniffiSpeakerReviewAdapter(appDataDir)
    val transcriptEditor: TranscriptEditorPort = transcriptEditorAdapter
    val historyMediaSources: HistoryMediaSourcePort = history
    val audioPlayback: AudioPlaybackPort = audioPlaybackAdapter
    val transcriptEditRecovery: TranscriptEditRecoveryPort = transcriptEditRecoveryAdapter
    private val runAudioImport = RunAudioImport(
        transcoder = audioTranscoder,
        recognitionSettings = recognitionSettingsRepository,
        batchCredentials = batchCredentialRepository,
        localTranscription = localBatchTranscription,
        onlineTranscription = batchTranscription,
        history = history,
        onlineConfigs = onlineAsrConfigAdapter,
        vocabularyConfig = vocabularyConfigAdapter,
        speakerSettings = speakerConfigAdapter,
        speakerModels = speakerModelStorageAdapter,
        companionSettings = companionSettingsAdapter,
        companionModels = companionModelStorageAdapter,
    )
    val scheduleAudioImport = ScheduleAudioImport(
        recognitionSettings = recognitionSettingsRepository,
        batchCredentials = batchCredentialRepository,
        recordingIds = recordingIds,
        jobs = audioImportJobs,
        companionSettings = companionSettingsAdapter,
        companionModels = companionModelStorageAdapter,
    )
    val scheduleAudioRetranscription = ScheduleAudioRetranscription(scheduleAudioImport)
    val audioImportJobState = audioImportJobs.state
    val audioImportJobsController = audioImportJobs
    internal val workerFactory = SonaWorkerFactory(
        AudioImportWorkerFactory(
            runAudioImport = runAudioImport,
            recovery = recoveryCoordinator,
            onSlotFinished = audioImportJobs::onWorkerSlotFinished,
        ),
        SyncWorkerFactory(sync, syncScheduler),
    )
    internal val recordingGateway = RecordingForegroundGateway(
        launcher = AndroidRecordingServiceCommandLauncher(appContext),
        scope = processScope,
    )
    val appUpdateCoordinator: AppUpdateCoordinator = AppUpdateCoordinator(
        build = appBuildInfo,
        scope = processScope,
        checkForAppUpdate = checkForAppUpdate,
        updateDownloader = appUpdateDownloader,
        apkInstaller = apkInstaller,
        generalSettings = generalSettingsRepository,
        networkStatus = networkStatusAdapter,
        notificationPort = AndroidAppUpdateNotificationManager(
            context = appContext,
        ),
        stateStore = appUpdateMetadataStore,
        serviceController = AndroidAppUpdateServiceController(appContext),
        isAppInForeground = {
            ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)
        },
        isRecordingActive = {
            val state = recordingGateway.state.value
            state is LiveRecordingState.Preparing ||
                state is LiveRecordingState.Recording ||
                state is LiveRecordingState.Stopping
        },
    )

    fun createLiveRecording(scope: CoroutineScope): LiveRecordingController =
        LiveRecordingCoordinator(
            credentialResolver = batchCredentialRepository,
            providerCatalog = providerCatalog,
            microphoneCapture = microphoneCapture,
            streamingTranscription = streamingTranscription,
            history = history,
            monotonicClock = monotonicClock,
            recordingIds = recordingIds,
            scope = scope,
            recognitionSettings = { recognitionSettingsRepository.load() },
            vocabularyConfig = vocabularyConfigAdapter,
            speakerSettings = speakerConfigAdapter,
            speakerModels = speakerModelStorageAdapter,
            companionSettings = companionSettingsAdapter,
            companionModels = companionModelStorageAdapter,
        )

    @SuppressLint("MissingPermission")
    private fun createAudioBackend() = FrameworkAudioRecordBackend.create(appContext)
}
