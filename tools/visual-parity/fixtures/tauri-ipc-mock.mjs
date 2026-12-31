/**
 * Returns a browser-side initialization script that mocks Tauri v2 IPC
 * (`window.__TAURI_INTERNALS__` + `window.__TAURI_EVENT_PLUGIN_INTERNALS__`)
 * using the deterministic `seed` fixture so the real Tauri React frontend runs
 * identically inside Playwright with zero backend dependency.
 */
export function buildTauriMockInitScript(seed, initialOptions = {}) {
  const payload = JSON.stringify({ seed, initialOptions });
  return `(() => {
    const { seed, initialOptions } = ${payload};
    const fixedNowMs = seed.fixedNowMs || 1792074600000;

    // Deterministic clock for timestamps / relative time labels
    const RealDate = Date;
    class FixedDate extends RealDate {
      constructor(...args) {
        if (args.length === 0) super(fixedNowMs);
        else super(...args);
      }
      static now() { return fixedNowMs; }
    }
    window.Date = FixedDate;

    // Deterministic full AppConfig matching configStore.ts DEFAULT_CONFIG
    let appConfig = {
      configVersion: 10,
      appLanguage: initialOptions.locale || 'en',
      theme: initialOptions.theme || 'light',
      font: 'system',
      minimizeToTrayOnExit: true,
      autoStart: false,
      silentStart: false,
      autoCheckUpdates: false,
      autoDownloadUpdates: false,
      enableCloudSync: false,
      syncAutoEnabled: true,
      syncIntervalMinutes: 5,
      syncHeaderPillMode: 'always',
      logLevel: 'info',
      liveRecordShortcut: 'Ctrl + Space',
      microphoneId: 'default',
      microphoneBoost: 1.0,
      systemAudioDeviceId: 'default',
      muteDuringRecording: false,
      keepMicrophoneActive: false,
      ffmpegEnabled: true,
      ffmpegPath: 'C:/ffmpeg/bin/ffmpeg.exe',
      asr: {
        selections: {
          live: { engine: 'local', mode: 'streaming', modelId: 'sensevoice-small', modelPath: 'C:/models/sensevoice-small' },
          caption: { engine: 'local', mode: 'streaming', modelId: 'sensevoice-small', modelPath: 'C:/models/sensevoice-small' },
          voiceTyping: { engine: 'local', mode: 'streaming', modelId: 'sensevoice-small', modelPath: 'C:/models/sensevoice-small' },
          batch: { engine: 'local', mode: 'batch', modelId: 'whisper-large-v3-turbo', modelPath: 'C:/models/whisper-large-v3-turbo' },
        },
        providers: { online: {} },
      },
      streamingModelPath: 'C:/models/sensevoice-small',
      batchModelPath: 'C:/models/whisper-large-v3-turbo',
      livePunctuationModelPath: '',
      liveVadModelPath: 'C:/models/silero_vad.onnx',
      liveSpeakerSegmentationModelPath: '',
      liveSpeakerEmbeddingModelPath: '',
      liveAlignmentModelPath: '',
      liveSpeakerDiarizationEnabled: true,
      batchPunctuationModelPath: '',
      batchVadModelPath: 'C:/models/silero_vad.onnx',
      batchSpeakerSegmentationModelPath: '',
      batchSpeakerEmbeddingModelPath: '',
      batchAlignmentModelPath: '',
      batchSpeakerDiarizationEnabled: true,
      speakerDiarizationSensitivity: 'balanced',
      networkProxy: { mode: 'system', url: '' },
      githubMirror: 'auto',
      githubCustomMirrorUrl: '',
      huggingfaceMirror: 'auto',
      huggingfaceCustomMirrorUrl: '',
      meteredDownloadPolicy: 'ask',
      lockWindow: false,
      alwaysOnTop: true,
      startOnLaunch: false,
      captionWindowWidth: 760,
      captionWindowX: null,
      captionWindowY: null,
      captionFontSize: 22,
      captionFontColor: '#ffffff',
      captionTranslationFontSize: 16,
      captionTranslationFontColor: '#d4d4d4',
      captionBackgroundColor: '#191919',
      captionBackgroundOpacity: 0.72,
      captionDisplayMode: 'bilingual',
      captionBilingualOrder: 'original_first',
      captionDisplayPriority: 'translation_main',
      captionTextStroke: false,
      captionStrokeWidth: 2,
      captionStrokeColor: '#000000',
      captionTextShadow: true,
      captionTextAlign: 'center',
      captionDisappearDelay: 4.0,
      captionLockShortcut: 'Alt+C',
      realtimeTranslationEnabled: false,
      realtimeTranslationSourceLanguage: 'en',
      realtimeTranslationTargetLanguage: 'zh',
      realtimeTranslationEngine: 'onnx',
      realtimeTranslationModelId: null,
      language: 'auto',
      batchLanguage: 'auto',
      enableTimeline: false,
      enableITN: true,
      batchVadEnabled: true,
      liveSentenceOnly: false,
      liveVadBufferSize: 5,
      batchVadBufferSize: 5,
      maxConcurrent: 2,
      gpuAcceleration: 'auto',
      llmSettings: {
        activeProvider: 'openai',
        customProviders: {},
        providers: {
          openai: { apiKey: '', baseUrl: 'https://api.openai.com/v1', model: 'gpt-4o-mini', enabled: true },
        },
        models: {},
        modelOrder: [],
        modelDiscovery: {},
        selections: {},
      },
      summaryEnabled: true,
      summaryTemplateId: 'general',
      summaryCustomTemplates: [],
      translationLanguage: 'zh',
      polishKeywords: '',
      polishPresetId: 'general',
      polishCustomPresets: [],
      llmRequestTimeoutSeconds: 180,
      localModelReleaseMode: 'standard',
      keepLiveAsrResident: true,
      gameModeEnabled: false,
      gameModeProcessList: '',
      voiceTypingEnabled: false,
      voiceTypingShortcut: 'Alt+V',
      voiceTypingTranslateShortcut: 'Alt+Shift+V',
      voiceTypingTargetLanguage: 'en',
      voiceTypingMode: 'hold',
      voiceTypingProcessingMode: 'raw',
      voiceTypingSoundEnabled: true,
      voiceTypingCjkSpacingEnabled: true,
      voiceTypingPolishPrompt: '',
      voiceTypingPlacement: 'caret',
      voiceTypingQuickRecallShortcut: 'Alt+Shift+H',
      voiceTypingContextAwarenessEnabled: true,
      voiceTypingContextPreset: 'auto',
      voiceTypingContextRules: [],
      voiceTypingRealtimePreview: true,
      httpServerEnabled: false,
      httpServerHost: '127.0.0.1',
      httpServerPort: 14200,
      httpServerApiKey: '',
      httpServerMaxConcurrent: 2,
      httpServerMaxQueueSize: 100,
      httpServerMaxUploadSizeMB: 50,
      httpServerJobTtlMinutes: 60,
      httpServerIpWhitelist: 'localhost',
      textReplacementSets: [],
      hotwordSets: [],
      polishKeywordSets: [],
      speakerProfiles: [],
      hotwords: [],
      dictionaryContent: '',
      historyAudioRetentionDays: null,
      mcpEnabled: false,
      mcpPermissionMode: 'full',
      mcpAllowRecording: true,
      mcpAllowTranscriptEdit: true,
      mcpAllowDestructive: false,
      mcpAllowSettingsUpdate: false,
      mcpAllowModelManagement: true,
      mcpNotifyOnMutation: true,
      mcpAuditLogEnabled: true,
      embyProcessingSettings: {},
    };

    const appSettings = new Map([
      ['sona-onboarding', { version: 1, status: initialOptions.onboardingPending ? 'pending' : 'completed' }],
      ['sona-active-project-id', null],
    ]);

    let activeProjectId = null;

    const historyItems = seed.historyItems.map((item) => ({
      id: item.id,
      title: item.title,
      projectId: item.projectId,
      type: item.kind === 'file' ? 'batch' : 'recording',
      timestamp: item.timestamp,
      duration: item.duration,
      previewText: item.preview,
      searchContent: item.preview,
      audioPath: item.hasAudio ? 'C:/Users/asoda/AppData/Roaming/com.asoda.sona/audio/' + item.id + '.wav' : '',
      audioStatus: item.hasAudio ? 'available' : 'missing',
      transcriptPath: item.id + '.json',
      deletedAt: null,
      icon: null,
      status: 'complete',
      draftSource: null,
    }));

    const projectCounts = {};
    let inboxCount = 0;
    for (const item of historyItems) {
      if (item.projectId) {
        projectCounts[item.projectId] = (projectCounts[item.projectId] || 0) + 1;
      } else {
        inboxCount++;
      }
    }

    const segments = seed.transcript.segments.map((seg) => ({
      id: seg.id,
      start: seg.start,
      end: seg.end,
      speaker: seg.speaker,
      text: seg.text,
      translation: seg.translation,
      isFinal: true,
      tokens: [],
    }));

    const listeners = new Map();
    let callbackSeq = 1;

    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener(event, id) {
        const list = listeners.get(event);
        if (list) listeners.set(event, list.filter((entry) => entry.id !== id));
      },
    };

    const callbacks = new Map();

    function handleCommand(cmd, args = {}) {
      switch (cmd) {
        case 'load_app_config':
        case 'resolve_effective_config':
          return appConfig;
        case 'migrate_app_config':
          return { config: appConfig, migrated: false };
        case 'save_app_config':
          if (args && args.config) appConfig = { ...appConfig, ...args.config };
          return null;
        case 'load_portable_config':
        case 'load_device_config':
          return {};
        case 'save_portable_config':
        case 'patch_portable_config':
        case 'save_device_config':
        case 'patch_device_config':
        case 'set_window_theme':
        case 'set_titlebar_hit_regions':
        case 'set_minimize_to_tray':
        case 'set_auto_start':
        case 'set_log_level':
        case 'update_tray_menu':
        case 'set_batch_queue_active':
          return null;
        case 'is_auto_start_enabled':
          return false;
        case 'get_app_setting':
          return appSettings.has(args?.key) ? appSettings.get(args.key) : null;
        case 'set_app_setting':
          if (args?.key) appSettings.set(args.key, args.value);
          return null;
        case 'get_app_build_info':
          return {
            version: '0.10.14',
            commit: 'visual-parity',
            channel: 'stable',
            target: 'x86_64-pc-windows-msvc',
            platform: 'windows',
          };
        case 'get_runtime_environment_status':
          return {
            os: 'windows',
            arch: 'x86_64',
            gpuAvailable: true,
            gpuName: 'DirectX 12 Hardware Adapter',
            cudaAvailable: false,
            ffmpegAvailable: true,
            ffmpegPath: 'C:/ffmpeg/bin/ffmpeg.exe',
          };
        case 'get_asr_runtime_metrics':
          return { liveSessions: 0, batchFilesProcessed: 12, avgRtf: 0.08 };
        case 'get_model_memory_snapshot':
          return { loadedModels: [], totalBytes: 0, budgetBytes: 4294967296 };
        case 'get_path_statuses':
          return [];
        case 'has_active_downloads':
          return false;
        case 'list_active_downloads':
          return [];
        case 'check_media_formats':
          return { supported: ['wav', 'mp3', 'm4a', 'flac', 'ogg', 'mp4', 'mkv', 'webm'], ffmpegAvailable: true };

        case 'get_microphone_devices':
          return [
            { id: 'mic-default', name: 'Studio USB Microphone (Default)', isDefault: true, sampleRate: 48000, channels: 1 },
            { id: 'mic-headset', name: 'Bluetooth Hands-Free Audio', isDefault: false, sampleRate: 16000, channels: 1 },
          ];
        case 'get_system_audio_devices':
          return [
            { id: 'sys-default', name: 'Speakers (Realtek High Definition Audio)', isDefault: true, sampleRate: 48000, channels: 2 },
          ];

        case 'project_list':
          return seed.projects.map((p) => ({
            id: p.id,
            name: p.name,
            description: p.description,
            icon: p.icon,
            color: p.color,
            sortOrder: p.sortOrder,
            createdAt: p.createdAt,
            updatedAt: p.updatedAt,
            pipeline: null,
          }));
        case 'project_get_active_id':
          return activeProjectId;
        case 'project_set_active_id':
          activeProjectId = args?.projectId ?? null;
          return null;

        case 'history_list_items':
          return historyItems;
        case 'history_get_item':
          return historyItems.find((i) => i.id === args?.historyId) || historyItems[0] || null;
        case 'history_query_workspace': {
          const scope = args?.request?.scope || { kind: 'all' };
          let filtered = historyItems;
          if (scope.kind === 'inbox') filtered = historyItems.filter((i) => !i.projectId);
          else if (scope.kind === 'project' && scope.projectId) {
            filtered = historyItems.filter((i) => i.projectId === scope.projectId);
          } else if (scope.kind === 'trash') {
            filtered = [];
          }
          if (initialOptions.emptyProjects) filtered = [];
          const totalDuration = filtered.reduce((acc, i) => acc + (i.duration || 0), 0);
          const recordingCount = filtered.filter((i) => i.type === 'recording').length;
          const batchCount = filtered.filter((i) => i.type === 'batch').length;
          return {
            filteredItems: filtered,
            filteredItemCount: filtered.length,
            hasMore: false,
            searchMatchByItemId: {},
            summary: {
              totalItems: filtered.length,
              totalDuration,
              latestTimestamp: filtered[0]?.timestamp ?? null,
              recordingCount,
              batchCount,
            },
            itemCounts: {
              inbox: initialOptions.emptyProjects ? 0 : inboxCount,
              trash: 0,
              byProjectId: initialOptions.emptyProjects ? {} : projectCounts,
            },
          };
        }
        case 'history_load_transcript':
          return segments;
        case 'history_load_summary':
          return {
            markdown: seed.transcript.summaryMarkdown,
            templateId: 'default',
            updatedAt: fixedNowMs - 1200000,
          };
        case 'history_list_transcript_snapshots':
          return seed.transcript.snapshots.map((s) => ({
            id: s.id,
            historyId: seed.transcript.itemId,
            label: s.label,
            reason: s.source,
            createdAt: s.createdAt,
            segmentCount: s.segmentCount,
          }));
        case 'history_load_transcript_snapshot':
          return segments;
        case 'history_build_transcript_diff':
          return {
            rows: [
              { kind: 'unchanged', index: 0, beforeText: segments[0].text, afterText: segments[0].text, speaker: 'Speaker 1', start: 0, end: 18.4 },
              { kind: 'modified', index: 1, beforeText: 'Generating design tokens manually can cause light and dark surfaces to drift.', afterText: segments[1].text, speaker: 'Speaker 2', start: 18.4, end: 44.8 },
              { kind: 'unchanged', index: 2, beforeText: segments[2].text, afterText: segments[2].text, speaker: 'Speaker 1', start: 44.8, end: 78.2 },
            ],
            addedCount: 0,
            removedCount: 0,
            modifiedCount: 1,
          };
        case 'history_resolve_audio_path':
          return null;

        case 'get_dashboard_snapshot':
          return {
            summary: {
              totalTranscripts: 6,
              totalAudioSeconds: 4510.1,
              totalWords: 6736,
              activeDays: 14,
              recordingsCount: 3,
              importedFilesCount: 3,
            },
            dailyActivity: [
              { date: '2026-10-09', transcripts: 1, minutes: 12, words: 840 },
              { date: '2026-10-10', transcripts: 2, minutes: 28, words: 1920 },
              { date: '2026-10-11', transcripts: 1, minutes: 9, words: 610 },
              { date: '2026-10-12', transcripts: 3, minutes: 41, words: 2850 },
              { date: '2026-10-13', transcripts: 2, minutes: 19, words: 1340 },
              { date: '2026-10-14', transcripts: 2, minutes: 34, words: 2410 },
              { date: '2026-10-15', transcripts: 3, minutes: 24, words: 1620 },
            ],
            byProject: seed.projects.map((p, idx) => ({
              projectId: p.id,
              name: p.name,
              color: p.color,
              count: [2, 1, 1, 1][idx] || 1,
              minutes: [11, 11, 31, 2][idx] || 5,
            })),
            byKind: [
              { kind: 'recording', count: 3, minutes: 12.2 },
              { kind: 'file', count: 3, minutes: 62.9 },
            ],
            byLanguage: [
              { language: 'en', count: 5, minutes: 68.0 },
              { language: 'zh', count: 1, minutes: 7.1 },
            ],
          };

        case 'get_model_catalog_snapshot':
          return {
            models: [
              {
                id: 'sensevoice-small',
                name: 'SenseVoice Small (Multilingual)',
                provider: 'sherpa-onnx',
                scenario: 'live',
                installed: true,
                sizeBytes: 245000000,
                languages: ['zh', 'en', 'ja', 'ko', 'yue'],
                description: 'Fast multilingual local streaming & batch model.',
                recommended: true,
              },
              {
                id: 'whisper-large-v3-turbo',
                name: 'Whisper Large v3 Turbo',
                provider: 'whisper',
                scenario: 'batch',
                installed: true,
                sizeBytes: 834000000,
                languages: ['auto'],
                description: 'High-accuracy multilingual offline transcription.',
                recommended: true,
              },
              {
                id: 'paraformer-zh-streaming',
                name: 'Paraformer Bilingual Streaming',
                provider: 'sherpa-onnx',
                scenario: 'live',
                installed: false,
                sizeBytes: 198000000,
                languages: ['zh', 'en'],
                description: 'Low-latency Chinese-English streaming recognizer.',
                recommended: false,
              },
            ],
            selectedIds: { live: 'sensevoice-small', batch: 'whisper-large-v3-turbo' },
          };
        case 'resolve_model_catalog_selected_ids':
          return { live: 'sensevoice-small', batch: 'whisper-large-v3-turbo' };

        case 'get_diagnostics_core_snapshot':
          return {
            overallStatus: 'healthy',
            generatedAt: fixedNowMs,
            checks: [
              { id: 'asr-live', title: 'Live ASR Engine', status: 'ok', detail: 'SenseVoice Small loaded and ready (42ms RTF)' },
              { id: 'asr-batch', title: 'Batch Transcription', status: 'ok', detail: 'Whisper Large v3 Turbo verified on disk' },
              { id: 'audio-capture', title: 'Audio Devices', status: 'ok', detail: '2 microphones, 1 loopback device detected' },
              { id: 'sqlite-store', title: 'SQLite Database', status: 'ok', detail: 'Schema v12 · WAL mode · 6 transcripts indexed' },
              { id: 'ffmpeg', title: 'FFmpeg Media Decoder', status: 'ok', detail: 'FFmpeg 7.1 available in PATH' },
              { id: 'network-proxy', title: 'Network & Proxy', status: 'warning', detail: 'Direct connection active · No proxy configured' },
            ],
            metrics: { memoryMb: 186, dbSizeKb: 412, modelsSizeMb: 1079 },
          };

        case 'storage_get_usage_snapshot':
          return {
            generatedAt: seed.fixedNowIso,
            totalBytes: 1482000000,
            categories: {
              audio: { bytes: 318000000, fileCount: 5, availableCount: 5, missingCount: 0, removedCount: 0, oldestTimestamp: 1791790000000 },
              database: { bytes: 12400000, fileCount: 3, historyCount: 6, projectCount: 4, snapshotCount: 2 },
              models: { bytes: 1120000000, fileCount: 14 },
              temporary: { bytes: 18400000, fileCount: 2 },
              webviewCache: { bytes: 13200000, fileCount: 42, canClear: true, path: 'C:/Users/asoda/AppData/Local/com.asoda.sona/EBWebView' },
              other: { bytes: 0, fileCount: 0 },
            },
          };
        case 'storage_get_directories':
          return {
            dataDir: 'C:\\\\Users\\\\asoda\\\\AppData\\\\Roaming\\\\com.asoda.sona',
            modelsDir: 'C:\\\\Users\\\\asoda\\\\AppData\\\\Roaming\\\\com.asoda.sona\\\\models',
            audioDir: 'C:\\\\Users\\\\asoda\\\\AppData\\\\Roaming\\\\com.asoda.sona\\\\audio',
            logsDir: 'C:\\\\Users\\\\asoda\\\\AppData\\\\Roaming\\\\com.asoda.sona\\\\logs',
            isCustomDataDir: false,
            isCustomModelsDir: false,
          };

        case 'sync_get_status':
          return {
            state: 'unconfigured',
            providerId: null,
            vaultId: null,
            preset: null,
            scope: null,
            lastSuccessAtMs: null,
            pendingOperationCount: 0,
            conflictCount: 0,
            nextRetryAtMs: null,
            lastError: null,
            protocolVersion: 1,
            upgradeAvailable: false,
          };
        case 'sync_list_devices':
        case 'sync_list_activity_logs':
        case 'sync_list_conflicts':
          return [];

        case 'automation_load_repository_state':
          return { rules: [], processedEntries: [] };

        case 'replace_automation_runtime_rules':
        case 'emby_list_configs':
        case 'media_server_list_servers':
          return [];

        case 'recovery_load_snapshot':
          return { version: 1, liveDrafts: [], batchQueue: [], updatedAt: fixedNowMs };
        case 'task_ledger_load_snapshot':
          return { tasks: [] };
        case 'llm_usage_ensure_storage':
        case 'llm_usage_replace_raw':
          return null;
        case 'llm_usage_read_raw':
          return '[]';
        case 'list_local_llm_cards':
        case 'list_local_nmt_cards':
          return [];
        case 'list_llm_models':
          return ['gpt-4o-mini', 'gpt-4.1', 'claude-sonnet-4-20250514'];

        case 'plugin:event|listen': {
          const id = callbackSeq++;
          const ev = args?.event || '';
          if (!listeners.has(ev)) listeners.set(ev, []);
          listeners.get(ev).push({ id, handler: args?.handler });
          return id;
        }
        case 'plugin:event|unlisten':
        case 'plugin:event|emit':
        case 'plugin:event|emit_to':
          return null;
        case 'plugin:window|get_all_windows':
        case 'plugin:webview|get_all_webviews':
          return [];
        case 'plugin:window|is_maximized':
        case 'plugin:window|is_minimized':
        case 'plugin:window|is_fullscreen':
        case 'plugin:window|is_decorated':
          return false;
        case 'plugin:window|is_visible':
        case 'plugin:window|is_focused':
          return true;
        case 'plugin:window|scale_factor':
          return 1;
        case 'plugin:window|inner_size':
        case 'plugin:window|outer_size':
          return { width: 1280, height: 800 };
        case 'plugin:window|inner_position':
        case 'plugin:window|outer_position':
          return { x: 0, y: 0 };
        case 'plugin:window|theme':
          return appConfig.theme === 'dark' ? 'dark' : 'light';
        case 'plugin:path|resolve_directory':
          return 'C:\\\\Users\\\\asoda\\\\AppData\\\\Roaming\\\\com.asoda.sona';
        case 'plugin:log|log':
          return null;
        default:
          return null;
      }
    }

    window.__TAURI_INTERNALS__ = {
      metadata: {
        currentWindow: { label: initialOptions.windowLabel || 'main' },
        currentWebview: { label: initialOptions.windowLabel || 'main', windowLabel: initialOptions.windowLabel || 'main' },
      },
      transformCallback(fn, once) {
        const id = callbackSeq++;
        callbacks.set(id, { fn, once: Boolean(once) });
        return id;
      },
      unregisterCallback(id) {
        callbacks.delete(id);
      },
      runCallback(id, data) {
        const entry = callbacks.get(id);
        if (!entry) return;
        if (entry.once) callbacks.delete(id);
        entry.fn(data);
      },
      convertFileSrc(filePath) {
        return filePath;
      },
      async invoke(cmd, args) {
        return handleCommand(cmd, args);
      },
    };

    // Freeze CSS animations & cursor caret so captures are 100% deterministic
    window.addEventListener('DOMContentLoaded', () => {
      const style = document.createElement('style');
      style.id = 'sona-visual-parity-freeze';
      style.textContent = \`
        *, *::before, *::after {
          animation-duration: 0s !important;
          animation-delay: 0s !important;
          transition-duration: 0s !important;
          transition-delay: 0s !important;
          caret-color: transparent !important;
        }
      \`;
      document.head.appendChild(style);
    });
  })();`;
}
