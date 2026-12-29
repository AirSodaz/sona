import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

function read(...segments) {
  const file = path.join(repoRoot, ...segments);
  assert.equal(fs.existsSync(file), true, `missing repository file: ${file}`);
  return fs.readFileSync(file, 'utf8');
}

function clientSource(module, ...segments) {
  return read('platforms', 'android', 'client', module, 'src', 'main', ...segments);
}

test('Android streaming adapters support online and local engines behind generated bindings', () => {
  const bindings = clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', 'recording',
    'UniffiRecordingBindings.kt',
  );
  const provider = clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', 'recording',
    'UniffiStreamingProviderCatalogAdapter.kt',
  );
  const streaming = clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', 'recording',
    'UniffiStreamingTranscriptionAdapter.kt',
  );
  const history = clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', 'recording',
    'UniffiRecordingHistoryAdapter.kt',
  );
  const transcriptMapper = clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', 'recording',
    'UniffiTranscriptMapper.kt',
  );

  assert.match(provider, /StreamingProviderCatalogPort/u);
  assert.match(streaming, /StreamingTranscriptionPort/u);
  assert.match(streaming, /override fun onStreamingError/u);
  assert.match(streaming, /finally[\s\S]*eventChannel\.close/u);
  assert.match(history, /RecordingHistoryPort/u);
  assert.match(bindings, /createAsrStreamingSession/u);
  assert.match(streaming, /StreamingEngineConfig\.LocalSherpa/u);
  for (const functionName of [
    'createHistoryLiveDraftV1',
    'updateHistoryTranscriptV1',
    'completeHistoryLiveDraftV1',
    'purgeHistoryItemsV1',
    'queryHistoryWorkspaceV1',
    'loadHistoryTranscriptV1',
  ]) {
    assert.match(bindings, new RegExp(`\\b${functionName}\\b`, 'u'));
  }
  assert.doesNotMatch(
    bindings,
    /(?:createHistoryLiveDraft|updateHistoryTranscript|completeHistoryLiveDraft|purgeHistoryItems|queryHistoryWorkspace|loadHistoryTranscript)Json/u,
  );
  assert.match(transcriptMapper, /internal fun TranscriptSegment\.toFfi/u);
  assert.doesNotMatch(history, /kotlinx\.serialization\.json|buildJsonObject|parseJson/u);
});

test('Android local ASR catalog, managed downloads, and recording startup are wired end to end', () => {
  const settingsPort = clientSource(
    'application', 'kotlin', 'com', 'sona', 'android', 'application', 'recording',
    'RecognitionSettings.kt',
  );
  const coordinator = clientSource(
    'application', 'kotlin', 'com', 'sona', 'android', 'application', 'recording',
    'LiveRecordingCoordinator.kt',
  );
  const repository = clientSource(
    path.join('adapters', 'android'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'android', 'settings',
    'AndroidRecognitionSettingsRepository.kt',
  );
  const recognitionAdapter = clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', 'settings',
    'UniffiRecognitionSettingsAdapter.kt',
  );
  const storage = clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', 'recording',
    'UniffiLocalAsrModelStorageAdapter.kt',
  );
  const capabilities = clientSource(
    path.join('adapters', 'android'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'android', 'settings',
    'AndroidLocalAsrDeviceCapabilities.kt',
  );
  const catalog = clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', 'recording',
    'UniffiLocalAsrModelCatalogAdapter.kt',
  );
  const settingsPane = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'settings',
    'LocalModelsSettingsPane.kt',
  );
  const detailSheet = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'settings', 'localmodels',
    'LocalModelDetailSheet.kt',
  );
  const recordScreen = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'recording',
    'RecordScreen.kt',
  );
  const container = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'composition',
    'SonaAppContainer.kt',
  );
  assert.match(settingsPort, /enum class AsrSelectionSlot/u);
  assert.match(settingsPort, /sealed interface AsrModelSelection/u);
  assert.match(settingsPort, /val liveSelection: AsrModelSelection\?/u);
  assert.match(settingsPort, /val batchSelection: AsrModelSelection\?/u);
  assert.match(settingsPort, /interface RecognitionSettingsPort/u);
  assert.match(settingsPort, /downloadLocalModel/u);
  assert.match(settingsPort, /validateLocalModel/u);
  assert.match(settingsPort, /deleteLocalModel/u);
  assert.match(coordinator, /is AsrModelSelection\.Local[\s\S]*StreamingEngineConfig\.LocalSherpa/u);
  assert.match(settingsPort, /interface LocalAsrModelStoragePort/u);
  assert.match(repository, /LocalAsrModelStoragePort/u);
  assert.match(recognitionAdapter, /RecognitionSettingsPort/u);
  assert.match(recognitionAdapter, /LocalAsrModelStoragePort/u);
  assert.match(storage, /downloadLocalAsrModel/u);
  assert.match(storage, /validateLocalAsrModel/u);
  assert.match(storage, /deleteLocalAsrModel/u);
  assert.doesNotMatch(storage, /HttpURLConnection|MessageDigest|TarArchiveInputStream/u);
  assert.match(capabilities, /ActivityManager\.MemoryInfo/u);
  assert.match(capabilities, /StatFs/u);
  assert.match(catalog, /presetModels/u);
  assert.match(catalog, /override suspend fun loadModels/u);
  assert.match(catalog, /"streaming" -> AsrMode\.STREAMING/u);
  assert.match(catalog, /"batch" -> AsrMode\.BATCH/u);
  assert.doesNotMatch(settingsPane, /OpenDocumentTree|DocumentFile|FolderOpen/u);
  assert.doesNotMatch(detailSheet, /OpenDocumentTree|DocumentFile|FolderOpen/u);
  assert.doesNotMatch(recordScreen, /SegmentedButton|RecognitionEngine/u);
  assert.match(detailSheet, /LiquidChip/u);
  assert.match(container, /UniffiRecognitionSettingsAdapter\(/u);
  assert.match(container, /ModelDownloadCoordinator\(/u);
  assert.match(container, /AndroidLocalAsrDeviceCapabilities\.create\(/u);
});

test('Android online batch ASR stays behind an application port and Tokio UniFFI adapter', () => {
  const port = clientSource(
    'application', 'kotlin', 'com', 'sona', 'android', 'application', 'recording',
    'OnlineBatchPorts.kt',
  );
  const adapter = clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', 'recording',
    'UniffiOnlineBatchTranscriptionAdapter.kt',
  );
  const bindings = clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', 'recording',
    'UniffiOnlineBatchBindings.kt',
  );
  const transcriptMapper = clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', 'recording',
    'UniffiTranscriptMapper.kt',
  );
  const rustBindings = read('platforms', 'uniffi', 'src', 'lib.rs');
  const rustBatchBridge = read('platforms', 'uniffi', 'src', 'asr_batch_bridge.rs');

  assert.match(port, /object OnlineAsrProviderIds/u);
  assert.match(port, /interface OnlineBatchTranscriptionPort/u);
  assert.match(port, /OnlineBatchCredential\(apiKey=<redacted>\)/u);
  assert.match(adapter, /OnlineBatchTranscriptionPort/u);
  assert.match(adapter, /FfiTranscriptSegment::toApplication/u);
  assert.match(bindings, /FfiOnlineAsrApiKey/u);
  assert.match(bindings, /transcribeOnlineAsrBatchWithConfig/u);
  assert.match(transcriptMapper, /internal fun FfiTranscriptSegment\.toApplication/u);
  assert.match(rustBatchBridge, /find_online_asr_provider/u);
  assert.match(rustBatchBridge, /<redacted>/u);
  assert.match(
    rustBindings,
    /#\[uniffi::export\(async_runtime = "tokio"\)\]\s+pub async fn transcribe_online_asr_batch_with_config/u,
  );
});

test('Android local batch ASR uses its own application port and UniFFI bridge', () => {
  const useCase = clientSource(
    'application', 'kotlin', 'com', 'sona', 'android', 'application', 'recording',
    'AudioImport.kt',
  );
  const adapter = clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', 'recording',
    'UniffiLocalBatchTranscriptionAdapter.kt',
  );
  const rustBridge = read('platforms', 'uniffi', 'src', 'asr_batch_bridge.rs');
  const rustBindings = read('platforms', 'uniffi', 'src', 'lib.rs');

  assert.match(useCase, /fun interface LocalBatchTranscriptionPort/u);
  assert.match(useCase, /LocalBatchTranscriptionRequest/u);
  assert.doesNotMatch(useCase, /pcmReader\.readFrames/u);
  assert.match(adapter, /FfiLocalAsrBatchRequest/u);
  assert.match(rustBridge, /LocalBatchAsrAdapter/u);
  assert.match(
    rustBindings,
    /pub async fn transcribe_local_asr_batch/u,
  );
});

test('Android cloud batch transcription is wired end to end behind its own credential slot', () => {
  const useCase = clientSource(
    'application', 'kotlin', 'com', 'sona', 'android', 'application', 'recording',
    'TranscribeRecordingWithCloud.kt',
  );
  const credentialPorts = clientSource(
    'application', 'kotlin', 'com', 'sona', 'android', 'application', 'recording',
    'BatchCredentialPorts.kt',
  );
  const libraryPort = clientSource(
    'application', 'kotlin', 'com', 'sona', 'android', 'application', 'library',
    'HistoryWorkspace.kt',
  );
  const historyAdapter = clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', 'recording',
    'UniffiRecordingHistoryAdapter.kt',
  );
  const repository = clientSource(
    path.join('adapters', 'android'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'android', 'credential',
    'AndroidBatchCredentialRepository.kt',
  );
  const keystoreCipher = clientSource(
    path.join('adapters', 'android'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'android', 'credential',
    'AndroidKeyStoreCredentialCipher.kt',
  );
  const container = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'composition', 'SonaAppContainer.kt',
  );
  const libraryViewModel = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'library',
    'LibraryViewModel.kt',
  );
  const settingsViewModel = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'settings',
    'OnlineModelsViewModel.kt',
  );
  const settingsPane = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'settings',
    'OnlineModelsSettingsPane.kt',
  );
  const detailScreen = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'library',
    'LibraryDetailScreen.kt',
  );
  const detailSheets = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'library',
    'LibraryDetailSheets.kt',
  );

  // The use case owns the persistence rules the surfaces must not re-decide.
  assert.match(useCase, /class TranscribeRecordingWithCloud/u);
  assert.match(useCase, /OnlineBatchTranscriptionPort/u);
  assert.match(useCase, /if \(result\.segments\.isEmpty\(\)\)[\s\S]*EMPTY_TRANSCRIPT/u);
  assert.match(useCase, /if \(request\.isDraft\)[\s\S]*completeLiveDraft/u);
  assert.match(credentialPorts, /interface BatchCredentialSettingsPort/u);
  assert.match(credentialPorts, /interface BatchCredentialResolverPort/u);

  // The audio file a re-transcription needs travels through the library port.
  assert.match(libraryPort, /val audioPath: String/u);
  assert.match(libraryPort, /val audioAvailable: Boolean/u);
  assert.match(historyAdapter, /FfiHistoryAudioStatusV1\.AVAILABLE/u);

  // Each provider key is isolated by its own Keystore alias and AAD binding.
  assert.match(keystoreCipher, /fun batch\(providerStorageId: String\)/u);
  assert.match(keystoreCipher, /sona\.batch_credential\.\$providerStorageId\.aes_gcm\.v1/u);
  assert.match(keystoreCipher, /sona\/android\/batch-credential\/v1\/\$providerStorageId/u);
  assert.match(repository, /BatchCredentialSettingsPort, BatchCredentialResolverPort/u);
  assert.match(repository, /noBackupFilesDir|BatchCredentialDataStore\.create/u);
  assert.match(repository, /LegacyStreamingCredentialRepository\.createIfPresent/u);
  assert.match(repository, /slotFor\(DEFAULT_PROVIDER_ID\)/u);
  assert.match(repository, /tryClearLegacyCredential/u);
  assert.doesNotMatch(repository, /Log\.|println\(/u);

  // Composition and surfaces stay wired to the ports rather than the adapters.
  assert.match(container, /AndroidKeyStoreCredentialStore\.create\(/u);
  assert.match(container, /unifiedCredentialStore\.asBatchCredentialRepository\(\)/u);
  assert.match(container, /UniffiOnlineBatchTranscriptionAdapter\(/u);
  assert.match(container, /private val runAudioImport = RunAudioImport\(/u);
  assert.match(container, /val scheduleAudioRetranscription = ScheduleAudioRetranscription\(/u);
  assert.match(container, /val batchCredentialSettings: BatchCredentialSettingsPort/u);
  assert.match(libraryViewModel, /fun confirmRetranscription\(/u);
  assert.match(libraryViewModel, /private val scheduleAudioRetranscription: ScheduleAudioRetranscription\?/u);
  assert.match(settingsViewModel, /apiKeyInput=<redacted>/u);
  assert.doesNotMatch(settingsViewModel, /SavedStateHandle/u);
  assert.match(settingsPane, /PasswordVisualTransformation/u);
  assert.doesNotMatch(settingsPane, /rememberSaveable\(\) \{ mutableStateOf\(""\) \}/u);
  assert.match(detailScreen, /onTranscribeWithCurrentEngine/u);
  assert.match(detailSheets, /item\.audioAvailable/u);
});

test('Android recording composition preserves foreground-service, permission, and credential boundaries', () => {
  const appManifest = clientSource('app', 'AndroidManifest.xml');
  const clientManifests = [
    appManifest,
    clientSource(path.join('adapters', 'android'), 'AndroidManifest.xml'),
    clientSource(path.join('adapters', 'uniffi'), 'AndroidManifest.xml'),
  ].join('\n');
  const application = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'SonaApplication.kt',
  );
  const container = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'composition',
    'SonaAppContainer.kt',
  );
  const syncWorker = clientSource(
    path.join('adapters', 'android'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'android', 'sync',
    'AndroidSyncWorker.kt',
  );
  const activity = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'MainActivity.kt',
  );
  const coordinator = clientSource(
    'application', 'kotlin', 'com', 'sona', 'android', 'application', 'recording',
    'LiveRecordingCoordinator.kt',
  );
  const recordingViewModel = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'recording',
    'RecordingViewModel.kt',
  );
  const recordScreen = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'recording',
    'RecordScreen.kt',
  );
  const foregroundGateway = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'recording',
    'RecordingForegroundGateway.kt',
  );
  const foregroundService = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'recording',
    'RecordingForegroundService.kt',
  );
  const foregroundSession = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'recording',
    'RecordingForegroundSession.kt',
  );
  const notificationPermissionPolicy = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'recording',
    'NotificationPermissionPolicy.kt',
  );
  const permissionPolicy = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'recording',
    'MicrophonePermissionPolicy.kt',
  );
  const settingsViewModel = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'settings',
    'OnlineModelsViewModel.kt',
  );
  const onlineModelsPane = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'settings',
    'OnlineModelsSettingsPane.kt',
  );
  const settingsScreen = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'settings',
    'SettingsScreen.kt',
  );
  const localModelsPane = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'settings',
    'LocalModelsSettingsPane.kt',
  );
  const navigation = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'navigation', 'SonaApp.kt',
  );

  assert.match(appManifest, /android:name="\.SonaApplication"/u);
  assert.match(appManifest, /android\.permission\.INTERNET/u);
  assert.match(appManifest, /android\.permission\.RECORD_AUDIO/u);
  assert.match(appManifest, /android\.permission\.FOREGROUND_SERVICE"/u);
  assert.match(appManifest, /android\.permission\.FOREGROUND_SERVICE_MICROPHONE/u);
  assert.match(appManifest, /android\.permission\.POST_NOTIFICATIONS/u);
  assert.match(clientManifests, /foregroundServiceType="microphone"/u);
  assert.match(
    appManifest,
    /RecordingForegroundService[\s\S]*android:exported="false"[\s\S]*android:foregroundServiceType="microphone"[\s\S]*android:stopWithTask="false"/u,
  );
  assert.match(application, /SonaAppContainer\(this\)/u);
  assert.match(
    application,
    /override fun onCreate\(\)[\s\S]*container\.syncWork\.schedulePeriodic\(\)/u,
  );
  assert.doesNotMatch(container, /init\s*\{[\s\S]*syncScheduler\.schedulePeriodic\(\)/u);
  assert.match(syncWorker, /private val workManager: Lazy<WorkManager>/u);
  assert.match(
    syncWorker,
    /AndroidSyncScheduler\(\s*lazy \{ WorkManager\.getInstance\(context\.applicationContext\) \},/u,
  );
  assert.match(container, /AndroidKeyStoreCredentialStore\.create\(/u);
  assert.match(container, /unifiedCredentialStore\.asBatchCredentialRepository\(\)/u);
  assert.doesNotMatch(container, /AndroidStreamingCredentialRepository/u);
  assert.match(container, /appContext\.filesDir\.absolutePath/u);
  assert.match(container, /UniffiStreamingProviderCatalogAdapter\(/u);
  assert.match(container, /UniffiStreamingTranscriptionAdapter\([\s\S]*speakerProfiles\s*=\s*speakerProfileAdapter/u);
  assert.match(container, /UniffiRecordingHistoryAdapter\(appDataDir,/u);
  assert.match(container, /createLiveRecording\(scope: CoroutineScope\): LiveRecordingController/u);
  assert.match(container, /internal val recordingGateway = RecordingForegroundGateway/u);
  assert.match(coordinator, /:\s*LiveRecordingController/u);
  assert.match(coordinator, /credentialResolver:\s*BatchCredentialResolverPort/u);
  assert.match(
    coordinator,
    /credentialResolver\.load\(selection\.providerId\)/u,
  );
  assert.match(recordingViewModel, /private val controller: LiveRecordingController/u);
  assert.doesNotMatch(recordingViewModel, /controllerFactory|stopForBackground/u);
  assert.match(activity, /\(application as SonaApplication\)\.container/u);
  assert.doesNotMatch(activity, /Manifest\.permission\.RECORD_AUDIO/u);
  assert.doesNotMatch(activity, /onAppBackground|ProcessLifecycleOwner|Lifecycle\.Event\.ON_STOP/u);

  const notificationChannels = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'notification',
    'SonaNotificationChannels.kt',
  );
  assert.match(recordScreen, /rememberLauncherForActivityResult/u);
  assert.match(recordScreen, /ActivityResultContracts\.RequestPermission/u);
  assert.match(recordScreen, /PERMISSION_POST_NOTIFICATIONS|android\.permission\.POST_NOTIFICATIONS/u);
  assert.match(notificationChannels, /android\.permission\.POST_NOTIFICATIONS/u);
  assert.match(recordScreen, /onConfigureCredential/u);
  assert.match(permissionPolicy, /SHOW_RATIONALE/u);
  assert.match(permissionPolicy, /OPEN_APP_SETTINGS/u);
  assert.match(notificationPermissionPolicy, /hasRequestedBefore/u);
  assert.match(foregroundGateway, /ContextCompat\.startForegroundService/u);
  assert.match(foregroundGateway, /RecordingFailureCategory\.STARTUP/u);
  assert.match(foregroundService, /ServiceCompat\.startForeground/u);
  assert.match(foregroundService, /FOREGROUND_SERVICE_TYPE_MICROPHONE/u);
  assert.match(foregroundService, /PendingIntent\.getService/u);
  assert.match(foregroundService, /ACTION_STOP/u);
  assert.match(foregroundService, /START_NOT_STICKY/u);
  assert.match(foregroundService, /serviceScope\.cancel\(\)/u);
  assert.match(
    foregroundSession,
    /publish\(RecordingNotificationPhase\.PREPARING\)[\s\S]*runCommand \{ controller\.start\(project\) \}/u,
  );
  assert.doesNotMatch(
    `${activity}\n${recordingViewModel}`,
    /ProcessLifecycleOwner|Lifecycle\.Event\.ON_STOP|stopForBackground|onAppBackground/u,
  );
  assert.equal(
    fs.existsSync(path.join(
      repoRoot,
      'platforms', 'android', 'client', 'app', 'src', 'main', 'kotlin',
      'com', 'sona', 'android', 'app', 'feature', 'recording',
      'ForegroundRecordingLifecycleEffect.kt',
    )),
    false,
  );

  assert.match(settingsScreen, /ListDetailPaneScaffold\(/u);
  assert.match(settingsScreen, /BackHandler\(enabled = isTabActive && navigator\.canNavigateBack\(\)\)/u);
  assert.match(settingsScreen, /initialDestinationHistory/u);
  assert.match(settingsScreen, /requestCloudCredentialFocus/u);
  assert.match(settingsScreen, /cloudCredentialFocusSessionActive/u);
  assert.match(settingsScreen, /DisposableEffect/u);
  assert.doesNotMatch(
    settingsScreen,
    /initialSection\s*==\s*SettingsSection\.ONLINE_MODELS/u,
  );
  assert.doesNotMatch(localModelsPane, /CredentialSettingsUiState|credentialInput/u);
  assert.match(onlineModelsPane, /apiKeyFocusRequester/u);
  assert.match(onlineModelsPane, /keyboardController\?\.hide\(\)/u);
  assert.match(onlineModelsPane, /PasswordVisualTransformation/u);
  assert.match(onlineModelsPane, /value = state\.apiKeyInput/u);
  assert.match(onlineModelsPane, /onGloballyPositioned/u);
  assert.match(settingsViewModel, /apiKeyInput=<redacted>/u);
  assert.doesNotMatch(settingsViewModel, /SavedStateHandle/u);
  assert.match(navigation, /cloudCredentialFocusRequested/u);
  assert.match(
    navigation,
    /OnlineAsrProviderIds\.VOLCENGINE_DOUBAO/u,
  );
  assert.doesNotMatch(navigation, /cloudCredentialFocusRequested by rememberSaveable/u);
  assert.equal(
    fs.existsSync(path.join(
      repoRoot,
      'platforms', 'android', 'client', 'app', 'src', 'main', 'kotlin',
      'com', 'sona', 'android', 'app', 'feature', 'settings',
      'CredentialSettingsViewModel.kt',
    )),
    false,
  );
});

test('Android verification runs all recording tests in one serial Gradle invocation', () => {
  const verifier = read('scripts', 'verify-android-client.js');
  const appGradle = read('platforms', 'android', 'client', 'app', 'build.gradle.kts');
  for (const task of [
    ':application:test',
    ':adapters:android:testDebugUnitTest',
    ':adapters:uniffi:testDebugUnitTest',
    ':app:testDebugUnitTest',
    ':adapters:android:lintDebug',
    ':app:lintDebug',
    ':app:assembleDebug',
  ]) {
    assert.equal(verifier.includes(`'${task}'`), true, `missing Android task: ${task}`);
  }
  assert.equal(
    verifier.match(/run\(process\.execPath, \[/gu)?.length,
    1,
    'Android verification must keep one managed Gradle invocation',
  );
  assert.match(appGradle, /disable \+= setOf\("ChromeOsAbiSupport", "GradleDependency"\)/u);
});

test('Android app desugars JNA Java APIs for API 23', () => {
  const appGradle = read('platforms', 'android', 'client', 'app', 'build.gradle.kts');

  assert.match(appGradle, /isCoreLibraryDesugaringEnabled\s*=\s*true/u);
});
