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

function sourceFiles(root) {
  return fs.readdirSync(root, { withFileTypes: true }).flatMap((entry) => {
    const child = path.join(root, entry.name);
    return entry.isDirectory() ? sourceFiles(child) : [child];
  });
}

test('Android project defaults and system identifiers match the desktop picker', () => {
  const appearance = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'library', 'ProjectAppearance.kt',
  );
  const colors = read('platforms', 'desktop', 'frontend', 'src', 'constants', 'colors.ts');
  const icons = read('platforms', 'desktop', 'frontend', 'src', 'components', 'IconPicker.tsx');
  const presets = colors.match(/COLOR_PRESETS = \[([^\]]+)\]/u)[1].match(/#[0-9A-F]{6}/gu);
  const projectColors = appearance.match(/PROJECT_COLOR_PRESETS = listOf\(([^)]+)\)/u)[1];
  assert.deepEqual(projectColors.match(/#[0-9A-F]{6}/gu), presets);
  assert.equal(
    appearance.match(/DEFAULT_PROJECT_COLOR = "(#[0-9A-F]{6})"/u)[1],
    colors.match(/DEFAULT_PROJECT_COLOR = '(#[0-9A-F]{6})'/u)[1],
  );
  assert.deepEqual(
    [...appearance.matchAll(/id = "(system:\w+)"/gu)].map((m) => m[1]).sort(),
    [...icons.matchAll(/id: '(system:\w+)'/gu)].map((m) => m[1]).sort(),
  );
});

test('Android library reads history through an application port and UniFFI adapter', () => {
  const rustBindings = read('platforms', 'uniffi', 'src', 'lib.rs');
  const port = clientSource(
    'application', 'kotlin', 'com', 'sona', 'android', 'application', 'library',
    'HistoryWorkspace.kt',
  );
  const adapter = clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', 'recording',
    'UniffiRecordingHistoryAdapter.kt',
  );
  const bindings = clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', 'recording',
    'UniffiRecordingBindings.kt',
  );

  assert.match(port, /interface HistoryWorkspacePort/u);
  assert.match(adapter, /HistoryWorkspacePort/u);
  assert.doesNotMatch(adapter, /Json/u);
  assert.match(bindings, /queryHistoryWorkspaceV1/u);
  assert.match(bindings, /loadHistoryTranscriptV1/u);
  for (const functionName of [
    'query_history_workspace_json',
    'load_history_transcript_json',
    'create_history_live_draft_json',
    'complete_history_live_draft_json',
    'delete_history_items_json',
    'update_history_transcript_json',
  ]) {
    assert.match(
      rustBindings,
      new RegExp(
        `#\\[uniffi::export\\(async_runtime = "tokio"\\)\\]\\s+pub async fn ${functionName}`,
        'u',
      ),
      `missing Tokio-backed UniFFI export: ${functionName}`,
    );
  }
});

test('Speaker review and missing summaries delegate to typed, shared operations', () => {
  const adapter = (folder, file) => clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', folder, file,
  );
  const speakers = adapter('library', 'UniffiSpeakerReviewAdapter.kt');
  assert.match(speakers, /buildSpeakerReviewV1\(/u);
  assert.match(speakers, /listSpeakerChoicesV1\(/u);
  assert.match(speakers, /applySpeakerChangeV1\(/u);
  assert.doesNotMatch(speakers, /groupBy\(|sortedBy|Json/u);
  const bridge = read('platforms', 'uniffi', 'src', 'speaker_bridge.rs');
  assert.match(bridge, /build_speaker_review_snapshot\(/u);
  assert.match(bridge, /correction::apply_manual_speaker_change\(/u);
  assert.match(bridge, /correction::apply_speaker_profile_to_group_impl\(/u);
  const bindings = adapter('recording', 'UniffiRecordingBindings.kt');
  assert.match(bindings, /saveMissingHistorySummaryV1\(/u);
  const batch = clientSource('application', 'kotlin', 'com', 'sona', 'android', 'application', 'library', 'BatchSummary.kt');
  assert.match(batch, /history\.saveMissingSummary\(/u);
  assert.doesNotMatch(batch, /history\.saveSummary\(|MessageDigest/u);
});

test('Android reuses Core transcript transformations, summary identity and retained audio operations', () => {
  const adapter = (folder, file) => clientSource(
    path.join('adapters', 'uniffi'),
    'kotlin', 'com', 'sona', 'android', 'adapters', 'uniffi', folder, file,
  );
  const llm = adapter('llm', 'UniffiLlmAdapter.kt');
  for (const operation of [
    'summarySegmentInputsFromTranscriptV1', 'summarySourceFingerprintFromTranscriptV1',
    'llmSegmentInputsFromTranscriptV1', 'mergePolishedItemsIntoTranscriptV1',
    'mergeTranslatedItemsIntoTranscriptV1',
  ]) {
    assert.ok(llm.includes(operation + '('), 'expected shared transformation: ' + operation);
  }
  assert.doesNotMatch(llm, /MessageDigest|segment\.copy\(/u);
  const history = adapter('recording', 'UniffiRecordingHistoryAdapter.kt');
  assert.match(history, /summarySourceFingerprintFromTranscriptV1\(/u);
  assert.match(history, /resolveHistoryAudioSourceV1\(/u);
  const bindings = adapter('recording', 'UniffiRecordingBindings.kt');
  assert.match(bindings, /createHistoryTranscriptSnapshotV1\(/u);
  assert.match(bindings, /updateHistoryTranscriptSnapshotMetaV1\(/u);
  assert.match(bindings, /deleteHistoryTranscriptSnapshotV1\(/u);
  const storage = adapter('settings', 'UniffiStorageUsageAdapter.kt');
  assert.match(storage, /previewHistoryAudioCleanupV1\(/u);
  assert.match(storage, /cleanupHistoryAudioV1\(/u);
});

test('Android composition owns library loading and detail navigation', () => {
  const container = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'composition',
    'SonaAppContainer.kt',
  );
  const activity = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'MainActivity.kt',
  );
  const navigation = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'navigation', 'SonaApp.kt',
  );
  const viewModel = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'library',
    'LibraryViewModel.kt',
  );
  const screen = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'library',
    'LibraryScreen.kt',
  );
  const itemCard = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'library',
    'LibraryItemCard.kt',
  );

  assert.match(container, /val recordingLibrary: HistoryWorkspacePort = history/u);
  assert.match(activity, /LibraryViewModel\.factory\(\s*library = container\.recordingLibrary,/u);
  assert.match(navigation, /LIBRARY_DETAIL_ROUTE/u);
  assert.match(navigation, /LibraryDetailScreen/u);
  assert.match(viewModel, /LibraryListError\.LOAD_FAILED/u);
  assert.doesNotMatch(viewModel, /Throwable|\.message/u);
  assert.match(screen, /LazyColumn/u);
  assert.match(itemCard, /HistoryItemStatus\.DRAFT/u);
  assert.match(itemCard, /item\.title\.ifBlank/u);
  assert.doesNotMatch(screen, /OpenDocument/u);
});

test('Android app launches into library with global floating capture dock and file import', () => {
  const destination = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'navigation', 'SonaDestination.kt',
  );
  const navigation = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'navigation', 'SonaApp.kt',
  );
  const dock = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'navigation', 'SonaFloatingDock.kt',
  );
  const shared = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'navigation', 'SonaNavigationShared.kt',
  );
  const libraryScreen = clientSource(
    'app', 'kotlin', 'com', 'sona', 'android', 'app', 'feature', 'library',
    'LibraryScreen.kt',
  );

  assert.match(destination, /LIBRARY\("library"/u);
  assert.match(destination, /SETTINGS\(/u);
  assert.doesNotMatch(destination, /HOME\(/u);
  assert.doesNotMatch(destination, /RECORD\(/u);
  assert.match(navigation, /activeRootTab by rememberSaveable \{ mutableStateOf\(SonaDestination\.LIBRARY\) \}/u);
  assert.match(navigation, /SonaSubPageStackHost/u);
  assert.match(navigation, /ActivityResultContracts\.OpenMultipleDocuments/u);
  assert.match(navigation, /onImportAudio/u);
  assert.match(navigation, /SonaCreateMenuOverlay/u);
  assert.match(navigation, /onStartLiveRecording/u);
  assert.match(navigation, /onStartBatchTranscription/u);
  assert.match(dock, /onCreateClick/u);
  assert.match(shared, /onStartLiveRecording/u);
  assert.match(shared, /onStartBatchTranscription/u);
  assert.match(libraryScreen, /AudioImportTaskStatus/u);
  assert.match(libraryScreen, /AudioImportJobState\.Failed/u);
});

test('Android public beta data capabilities stay behind typed application ports', () => {
  const clientRoot = path.join(repoRoot, 'platforms', 'android', 'client');
  const oldPort = path.join(
    clientRoot, 'application', 'src', 'main', 'kotlin', 'com', 'sona', 'android',
    'application', 'library', 'RecordingLibraryPort.kt',
  );
  const dataPort = clientSource(
    'application', 'kotlin', 'com', 'sona', 'android', 'application', 'data',
    'DataTransfer.kt',
  );
  const recoveryPort = clientSource(
    'application', 'kotlin', 'com', 'sona', 'android', 'application', 'recovery',
    'Recovery.kt',
  );
  const syncPort = clientSource(
    'application', 'kotlin', 'com', 'sona', 'android', 'application', 'sync',
    'Sync.kt',
  );
  const dataAdapter = clientSource(
    path.join('adapters', 'uniffi'), 'kotlin', 'com', 'sona', 'android', 'adapters',
    'uniffi', 'data', 'UniffiDataTransferAdapter.kt',
  );
  const recoveryAdapter = clientSource(
    path.join('adapters', 'uniffi'), 'kotlin', 'com', 'sona', 'android', 'adapters',
    'uniffi', 'recovery', 'UniffiRecoveryAdapter.kt',
  );
  const syncAdapter = clientSource(
    path.join('adapters', 'uniffi'), 'kotlin', 'com', 'sona', 'android', 'adapters',
    'uniffi', 'sync', 'UniffiSyncAdapter.kt',
  );
  const saf = clientSource(
    path.join('adapters', 'android'), 'kotlin', 'com', 'sona', 'android', 'adapters',
    'android', 'data', 'AndroidSafFileTransferAdapter.kt',
  );
  const worker = clientSource(
    path.join('adapters', 'android'), 'kotlin', 'com', 'sona', 'android', 'adapters',
    'android', 'sync', 'AndroidSyncWorker.kt',
  );

  assert.equal(fs.existsSync(oldPort), false);
  assert.match(dataPort, /fun interface TranscriptExportPort/u);
  assert.match(recoveryPort, /interface RecoveryPort/u);
  assert.match(syncPort, /interface SyncPort/u);
  assert.match(dataAdapter, /exportTranscriptFileV1/u);
  assert.match(recoveryAdapter, /persistRecoveryQueueSnapshotV1/u);
  assert.match(syncAdapter, /syncGetConflictV1/u);
  assert.match(saf, /ContentResolver\.SCHEME_CONTENT/u);
  assert.match(worker, /PeriodicWorkRequestBuilder<SyncWorker>\(\s*(?:hours|6),\s*TimeUnit\.HOURS/u);
  assert.match(worker, /NetworkType\.CONNECTED/u);

  for (const module of ['application', path.join('adapters', 'android'), 'app']) {
    const root = path.join(clientRoot, module, 'src', 'main');
    const generatedImports = sourceFiles(root)
      .filter((file) => file.endsWith('.kt'))
      .filter((file) => fs.readFileSync(file, 'utf8').includes('uniffi.sona_uniffi_bind'));
    assert.deepEqual(generatedImports, [], `generated UniFFI import escaped adapter: ${module}`);
  }
});
