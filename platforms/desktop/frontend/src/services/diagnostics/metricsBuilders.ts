import type {
  DiagnosticMetricCard,
  DiagnosticMetricTile,
  DiagnosticsCoreFactsSnapshot,
} from '../../types/diagnostics';
import type { AsrInferenceMetric, AsrModelLoadMetric } from '../../types/runtime';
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

  return {
    id: 'asr-model-memory',
    title,
    subtitle: `${metric.modelType} · ${metric.recognizerKind}`,
    status: 'ready',
    tiles: [
      {
        id: 'rss',
        label: tr(t, 'settings.diagnostics.metric_rss', 'Process RSS'),
        value: formatMetricMb(metric.processRssMb ?? metric.rssAfterMb),
      },
      {
        id: 'delta',
        label: tr(t, 'settings.diagnostics.metric_rss_delta', 'Load Delta'),
        value: formatSignedMetricMb(metric.rssDeltaMb),
      },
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
      },
    ],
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
    label: tr(t, 'settings.diagnostics.metric_rss', 'Process RSS'),
    value: formatMetricMb(metric.processRssMb),
  });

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
  return [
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
}
