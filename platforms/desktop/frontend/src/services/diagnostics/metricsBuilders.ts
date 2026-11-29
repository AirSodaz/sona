import type {
  DiagnosticMetricCard,
  DiagnosticMetricTile,
  DiagnosticsCoreFactsSnapshot,
} from '../../types/diagnostics';
import type {
  AsrInferenceMetric,
  AsrModelLoadMetric,
  AttributionConfidence,
  LoadedModelMemoryEntry,
  ModelFamily,
  ModelMemorySnapshot,
} from '../../types/runtime';
import { tr } from './helpers';
import type { Translate } from './types';

function formatMetricMs(value: number | null | undefined): string {
  return Number.isFinite(value) ? `${Math.round(value as number)} ms` : '—';
}

function formatMetricMb(value: number | null | undefined): string {
  return Number.isFinite(value) ? `${(value as number).toFixed(1)} MB` : '—';
}

function formatSignedMetricMb(value: number | null | undefined): string {
  if (!Number.isFinite(value)) {
    return '—';
  }
  return `${(value as number) >= 0 ? '+' : ''}${(value as number).toFixed(1)} MB`;
}

function formatRtf(value: number | null | undefined): string {
  return Number.isFinite(value) ? (value as number).toFixed(2) : '—';
}

export function formatModelFamily(t: Translate, family: ModelFamily): string {
  switch (family) {
    case 'asr_streaming':
      return tr(t, 'settings.diagnostics.model_family_asr_streaming', 'Live ASR');
    case 'asr_batch':
      return tr(t, 'settings.diagnostics.model_family_asr_batch', 'Batch ASR');
    case 'local_llm':
      return tr(t, 'settings.diagnostics.model_family_local_llm', 'Local LLM');
    case 'onnx_nmt':
      return tr(t, 'settings.diagnostics.model_family_onnx_nmt', 'ONNX NMT');
    case 'vad':
      return tr(t, 'settings.diagnostics.model_family_vad', 'VAD');
    case 'punctuation':
      return tr(t, 'settings.diagnostics.model_family_punctuation', 'Punctuation');
    case 'aligner':
      return tr(t, 'settings.diagnostics.model_family_aligner', 'Aligner');
    case 'speaker':
      return tr(t, 'settings.diagnostics.model_family_speaker', 'Speaker');
  }
}

function formatAttributionConfidence(t: Translate, confidence: AttributionConfidence): string {
  switch (confidence) {
    case 'exact_delta':
      return tr(t, 'settings.diagnostics.attribution_exact', 'Exact Delta');
    case 'calibrated_estimate':
      return tr(t, 'settings.diagnostics.attribution_calibrated', 'Calibrated');
    case 'file_size_fallback':
      return tr(t, 'settings.diagnostics.attribution_fallback', 'File Estimate');
  }
}

function buildProcessMemoryOverviewCard(
  t: Translate,
  modelMemory: ModelMemorySnapshot | null | undefined
): DiagnosticMetricCard {
  const title = tr(t, 'settings.diagnostics.process_memory_title', 'Host Process & VRAM');
  const process = modelMemory?.process;
  const hasAny =
    Number.isFinite(process?.residentWorkingSetMb) ||
    Number.isFinite(process?.privateCommitMb) ||
    Number.isFinite(process?.processVramMb) ||
    Number.isFinite(process?.deviceGlobalVramMb);

  if (!modelMemory || !hasAny) {
    return {
      id: 'process-memory-overview',
      title,
      subtitle: tr(
        t,
        'settings.diagnostics.process_memory_empty',
        'Process RAM and GPU VRAM telemetry is not available on this host.'
      ),
      status: 'info',
      emptyMessage: tr(
        t,
        'settings.diagnostics.process_memory_empty_hint',
        'Load a local model or rescan diagnostics to sample process memory.'
      ),
      tiles: [],
    };
  }

  const tiles: DiagnosticMetricTile[] = [];
  if (Number.isFinite(process?.residentWorkingSetMb)) {
    tiles.push({
      id: 'working-set',
      label: tr(t, 'settings.diagnostics.metric_working_set', 'Working Set / Footprint'),
      value: formatMetricMb(process?.residentWorkingSetMb),
    });
  }
  if (Number.isFinite(process?.privateCommitMb)) {
    tiles.push({
      id: 'private-commit',
      label: tr(t, 'settings.diagnostics.metric_private_commit', 'Private Commit'),
      value: formatMetricMb(process?.privateCommitMb),
    });
  }

  if (Number.isFinite(process?.processVramMb)) {
    const sourceSuffix = process?.vramSource ? ` (${process.vramSource})` : '';
    tiles.push({
      id: 'process-vram',
      label: `${tr(t, 'settings.diagnostics.metric_process_vram', 'Process VRAM')}${sourceSuffix}`,
      value: formatMetricMb(process?.processVramMb),
      tone: 'ready',
    });
  } else if (process?.vramSource === 'unified_memory') {
    tiles.push({
      id: 'process-vram',
      label: tr(t, 'settings.diagnostics.metric_process_vram', 'Process VRAM'),
      value: tr(t, 'settings.diagnostics.metric_unified_memory', 'Unified Memory'),
      tone: 'info',
    });
  } else if (Number.isFinite(process?.deviceGlobalVramMb)) {
    tiles.push({
      id: 'device-vram',
      label: tr(t, 'settings.diagnostics.metric_device_vram', 'Device VRAM (Global)'),
      value: formatMetricMb(process?.deviceGlobalVramMb),
      tone: 'neutral',
    });
  }

  if (Number.isFinite(modelMemory.hostRuntimeRamMb)) {
    tiles.push({
      id: 'host-baseline',
      label: tr(t, 'settings.diagnostics.metric_host_baseline', 'Host Baseline'),
      value: formatMetricMb(modelMemory.hostRuntimeRamMb),
    });
  }

  const loadedCount = modelMemory.loadedModels?.length ?? 0;
  tiles.push({
    id: 'loaded-models',
    label: tr(t, 'settings.diagnostics.metric_loaded_models', 'Loaded Models'),
    value: String(loadedCount),
    tone: loadedCount > 0 ? 'ready' : 'neutral',
  });

  const adapters = process?.gpuAdapters ?? [];
  const meta =
    adapters.length > 0
      ? adapters.map((a) => `${a.name}: ${formatMetricMb(a.dedicatedUsedMb)}`).join(' · ')
      : undefined;

  return {
    id: 'process-memory-overview',
    title,
    subtitle: tr(
      t,
      'settings.diagnostics.process_memory_subtitle',
      'On-demand host RAM (incl. mmap weights) & GPU VRAM; excludes separate WebView subprocesses.'
    ),
    status: 'ready',
    tiles,
    meta,
  };
}

function buildLoadedModelCards(
  t: Translate,
  entries: LoadedModelMemoryEntry[] | undefined
): DiagnosticMetricCard[] {
  if (!entries || entries.length === 0) {
    return [];
  }

  return entries.map((entry) => {
    const tiles: DiagnosticMetricTile[] = [
      {
        id: 'ram',
        label: entry.usesMmap
          ? tr(t, 'settings.diagnostics.metric_est_ram_mmap', 'Est. RAM (mmap)')
          : tr(t, 'settings.diagnostics.metric_est_ram', 'Est. RAM'),
        value: formatMetricMb(entry.estimatedRamMb ?? entry.ramDeltaMb),
      },
      {
        id: 'vram',
        label: tr(t, 'settings.diagnostics.metric_est_vram', 'Est. VRAM'),
        value: formatMetricMb(entry.estimatedVramMb ?? entry.vramDeltaMb),
        tone:
          Number.isFinite(entry.estimatedVramMb) && (entry.estimatedVramMb as number) > 0
            ? 'ready'
            : 'neutral',
      },
      {
        id: 'leases',
        label: tr(t, 'settings.diagnostics.metric_leases', 'Leases'),
        value: String(entry.activeLeases),
        tone: entry.activeLeases > 0 ? 'ready' : 'neutral',
      },
      {
        id: 'confidence',
        label: tr(t, 'settings.diagnostics.metric_attribution', 'Attribution'),
        value: formatAttributionConfidence(t, entry.attributionConfidence),
      },
    ];

    return {
      id: `loaded-model-${entry.id}`,
      title: entry.displayName,
      subtitle: `${formatModelFamily(t, entry.family)} · ${entry.executionProvider}`,
      status: entry.activeLeases > 0 ? 'ready' : 'info',
      tiles,
      meta: Number.isFinite(entry.fileSizeMb)
        ? `${tr(t, 'settings.diagnostics.metric_file_size', 'File')}: ${formatMetricMb(entry.fileSizeMb)}`
        : undefined,
    };
  });
}

function buildModelMemoryCard(
  t: Translate,
  metric: AsrModelLoadMetric | null | undefined
): DiagnosticMetricCard {
  const title = tr(t, 'settings.diagnostics.asr_model_memory_title', 'Model Memory');
  if (!metric) {
    return {
      id: 'asr-model-memory',
      title,
      subtitle: tr(
        t,
        'settings.diagnostics.asr_model_memory_empty',
        'No ASR runtime metrics have been captured yet.'
      ),
      status: 'info',
      emptyMessage: tr(
        t,
        'settings.diagnostics.metric_empty_hint',
        'Run a live or batch transcription to populate sample telemetry.'
      ),
      tiles: [],
    };
  }

  const tiles: DiagnosticMetricTile[] = [
    {
      id: 'rss',
      label: tr(t, 'settings.diagnostics.metric_rss', 'Process RAM'),
      value: formatMetricMb(metric.workingSetAfterMb ?? metric.processRssMb ?? metric.rssAfterMb),
    },
    {
      id: 'delta',
      label: tr(t, 'settings.diagnostics.metric_rss_delta', 'Load Delta'),
      value: formatSignedMetricMb(metric.workingSetDeltaMb ?? metric.rssDeltaMb),
    },
  ];

  if (Number.isFinite(metric.vramDeltaMb) || Number.isFinite(metric.processVramMb)) {
    tiles.push({
      id: 'vram-delta',
      label: tr(t, 'settings.diagnostics.metric_vram_delta', 'VRAM Delta'),
      value: Number.isFinite(metric.vramDeltaMb)
        ? formatSignedMetricMb(metric.vramDeltaMb)
        : formatMetricMb(metric.processVramMb),
    });
  }

  tiles.push(
    {
      id: 'load-ms',
      label: tr(t, 'settings.diagnostics.metric_load_time', 'Load Time'),
      value: formatMetricMs(metric.loadMs),
    },
    {
      id: 'pool',
      label: tr(t, 'settings.diagnostics.metric_pool', 'Model Pool'),
      value: metric.reusedFromPool
        ? tr(t, 'settings.diagnostics.metric_reused', 'Reused')
        : tr(t, 'settings.diagnostics.metric_cold_load', 'Cold Load'),
      tone: metric.reusedFromPool ? 'ready' : 'neutral',
    }
  );

  return {
    id: 'asr-model-memory',
    title,
    subtitle: `${metric.modelType} · ${metric.recognizerKind}`,
    status: 'ready',
    tiles,
    meta: metric.instanceId,
  };
}

function buildInferenceCard(
  t: Translate,
  id: string,
  title: string,
  emptySubtitle: string,
  metric: AsrInferenceMetric | null | undefined,
  mode: 'live' | 'batch'
): DiagnosticMetricCard {
  if (!metric) {
    return {
      id,
      title,
      subtitle: emptySubtitle,
      status: 'info',
      emptyMessage: tr(
        t,
        'settings.diagnostics.metric_empty_hint',
        'Run a live or batch transcription to populate sample telemetry.'
      ),
      tiles: [],
    };
  }

  const tiles: DiagnosticMetricTile[] = [
    {
      id: 'decode',
      label: tr(t, 'settings.diagnostics.metric_decode', 'Decode'),
      value: formatMetricMs(metric.decodeMs),
    },
    {
      id: 'rtf',
      label: 'RTF',
      value: formatRtf(metric.rtf),
      tone:
        typeof metric.rtf === 'number' && Number.isFinite(metric.rtf)
          ? metric.rtf <= 1
            ? 'ready'
            : 'warning'
          : 'neutral',
    },
  ];

  if (mode === 'live' && metric.emitLatencyMs !== null && metric.emitLatencyMs !== undefined) {
    tiles.push({
      id: 'emit-latency',
      label: tr(t, 'settings.diagnostics.metric_emit_latency', 'Emit Latency'),
      value: formatMetricMs(metric.emitLatencyMs),
    });
  }

  if (mode === 'batch' && metric.audioExtractMs !== null && metric.audioExtractMs !== undefined) {
    tiles.push({
      id: 'extract',
      label: tr(t, 'settings.diagnostics.metric_extract', 'Audio Extract'),
      value: formatMetricMs(metric.audioExtractMs),
    });
  }

  if (mode === 'batch' && metric.totalMs !== null && metric.totalMs !== undefined) {
    tiles.push({
      id: 'total',
      label: tr(t, 'settings.diagnostics.metric_total', 'Total'),
      value: formatMetricMs(metric.totalMs),
    });
  }

  tiles.push({
    id: 'rss',
    label: tr(t, 'settings.diagnostics.metric_rss', 'Process RAM'),
    value: formatMetricMb(metric.processRssMb),
  });

  if (Number.isFinite(metric.processVramMb)) {
    tiles.push({
      id: 'vram',
      label: tr(t, 'settings.diagnostics.metric_process_vram', 'Process VRAM'),
      value: formatMetricMb(metric.processVramMb),
    });
  }

  if (metric.segmentCount !== null && metric.segmentCount !== undefined) {
    tiles.push({
      id: 'segments',
      label: tr(t, 'settings.diagnostics.metric_segments', 'Segments'),
      value: String(metric.segmentCount),
    });
  }

  return {
    id,
    title,
    subtitle: `${metric.stage} · ${metric.instanceId ?? mode}`,
    status: 'ready',
    tiles,
  };
}

function buildLivePipelineCard(
  t: Translate,
  snapshot: DiagnosticsCoreFactsSnapshot
): DiagnosticMetricCard {
  const live = snapshot.liveTranscription;
  const activeCount =
    (live?.activeSources ?? 0) + (live?.activePipelines ?? 0) + (live?.activeConsumers ?? 0);

  return {
    id: 'live-pipeline',
    title: tr(t, 'settings.diagnostics.live_pipeline_title', 'Live Transcription Pipeline'),
    subtitle:
      activeCount > 0
        ? tr(
            t,
            'settings.diagnostics.live_pipeline_active',
            'Active live audio sources and shared recognizer pipelines.'
          )
        : tr(
            t,
            'settings.diagnostics.live_pipeline_idle',
            'No live recording or voice-typing pipeline is running right now.'
          ),
    status: activeCount > 0 ? 'ready' : 'info',
    tiles: [
      {
        id: 'sources',
        label: tr(t, 'settings.diagnostics.live_pipeline_sources', 'Active Sources'),
        value: String(live?.activeSources ?? 0),
        tone: (live?.activeSources ?? 0) > 0 ? 'ready' : 'neutral',
      },
      {
        id: 'pipelines',
        label: tr(t, 'settings.diagnostics.live_pipeline_pipelines', 'Pipelines'),
        value: String(live?.activePipelines ?? 0),
      },
      {
        id: 'consumers',
        label: tr(t, 'settings.diagnostics.live_pipeline_consumers', 'Consumers'),
        value: String(live?.activeConsumers ?? 0),
      },
      {
        id: 'shared',
        label: tr(t, 'settings.diagnostics.live_pipeline_shared', 'Shared Pipelines'),
        value: String(live?.sharedPipelines ?? 0),
      },
      {
        id: 'avoided',
        label: tr(t, 'settings.diagnostics.live_pipeline_avoided_feeds', 'Avoided Feeds'),
        value: String(live?.avoidedFeedCount ?? 0),
      },
    ],
  };
}

export function buildPerformanceMetricCards(
  t: Translate,
  snapshot: DiagnosticsCoreFactsSnapshot
): DiagnosticMetricCard[] {
  const metrics = snapshot.asrRuntimeMetrics;
  const cards: DiagnosticMetricCard[] = [
    buildProcessMemoryOverviewCard(t, snapshot.modelMemory),
    buildLivePipelineCard(t, snapshot),
    buildModelMemoryCard(t, metrics?.modelLoad),
    buildInferenceCard(
      t,
      'asr-live-latency',
      tr(t, 'settings.diagnostics.asr_live_latency_title', 'Live Transcription Latency'),
      tr(
        t,
        'settings.diagnostics.asr_live_latency_empty',
        'No live transcription latency has been captured yet.'
      ),
      metrics?.liveInference,
      'live'
    ),
    buildInferenceCard(
      t,
      'asr-batch-latency',
      tr(t, 'settings.diagnostics.asr_batch_latency_title', 'Batch Transcription Latency'),
      tr(
        t,
        'settings.diagnostics.asr_batch_latency_empty',
        'No batch transcription latency has been captured yet.'
      ),
      metrics?.batchInference,
      'batch'
    ),
  ];

  cards.push(...buildLoadedModelCards(t, snapshot.modelMemory?.loadedModels));
  return cards;
}
