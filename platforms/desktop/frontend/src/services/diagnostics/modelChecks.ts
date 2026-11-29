import type { DiagnosticsCoreFactsSnapshot } from '../../types/diagnostics';
import { buildModelPathPolicyCheck, check, openModelSettingsAction, tr } from './helpers';
import type { BuiltChecks, Translate } from './types';

export function buildModelChecks(
  t: Translate,
  snapshot: DiagnosticsCoreFactsSnapshot
): BuiltChecks['model'] {
  const { config } = snapshot;
  const streamingPath = config.streamingModelPath.trim();
  const batchPath = config.batchModelPath.trim();
  const vadPath = config.vadModelPath.trim();
  const punctuationPath = config.punctuationModelPath.trim();
  const openModelSettings = openModelSettingsAction(t);

  const liveModelCheck = buildModelPathPolicyCheck({
    id: 'live-model',
    title: tr(t, 'settings.diagnostics.live_model_title', 'Live Record Model'),
    selectedPath: streamingPath,
    pathStatus: snapshot.pathStatuses.liveModel,
    missingSelectionStatus: 'missing',
    missingSelectionDescription: tr(
      t,
      'settings.diagnostics.live_model_missing',
      'No Live Record Model is selected yet.'
    ),
    missingPathStatus: 'failed',
    missingPathDescription: tr(
      t,
      'settings.diagnostics.model_path_missing',
      'The selected model path no longer exists on disk.'
    ),
    unknownPathStatus: 'info',
    unknownPathDescription: tr(
      t,
      'settings.diagnostics.model_path_unverified',
      'Sona could not verify the selected path from the current runtime. The current configuration is being kept as-is.'
    ),
    readyDescription: tr(
      t,
      'settings.diagnostics.model_ready',
      'The selected model is configured and reachable.'
    ),
    action: openModelSettings,
    missingPathMeta: config.streamingModelPath,
    unknownPathMeta: streamingPath,
    readyMeta: snapshot.selectedModels.live?.name ?? config.streamingModelPath,
  });

  const batchModelCheck = buildModelPathPolicyCheck({
    id: 'batch-model',
    title: tr(t, 'settings.diagnostics.batch_model_title', 'Batch Import Model'),
    selectedPath: batchPath,
    pathStatus: snapshot.pathStatuses.batchModel,
    missingSelectionStatus: 'missing',
    missingSelectionDescription: tr(
      t,
      'settings.diagnostics.batch_model_missing',
      'No Batch Import Model is selected yet.'
    ),
    missingPathStatus: 'failed',
    missingPathDescription: tr(
      t,
      'settings.diagnostics.model_path_missing',
      'The selected model path no longer exists on disk.'
    ),
    unknownPathStatus: 'info',
    unknownPathDescription: tr(
      t,
      'settings.diagnostics.model_path_unverified',
      'Sona could not verify the selected path from the current runtime. The current configuration is being kept as-is.'
    ),
    readyDescription: tr(
      t,
      'settings.diagnostics.model_ready',
      'The selected model is configured and reachable.'
    ),
    action: openModelSettings,
    missingPathMeta: config.batchModelPath,
    unknownPathMeta: batchPath,
    readyMeta: snapshot.selectedModels.batch?.name ?? config.batchModelPath,
  });

  const vadCheck = !snapshot.selectedModels.live
    ? check(
        'vad',
        tr(t, 'settings.diagnostics.vad_title', 'VAD Dependency'),
        'info',
        tr(
          t,
          'settings.diagnostics.vad_unknown',
          'Pick a Live Record Model first to evaluate whether a VAD model is required.'
        ),
        openModelSettings
      )
    : !snapshot.modelRules.live?.requiresVad
      ? check(
          'vad',
          tr(t, 'settings.diagnostics.vad_title', 'VAD Dependency'),
          'ready',
          tr(
            t,
            'settings.diagnostics.vad_not_required',
            'The selected Live Record Model does not require a separate VAD model.'
          )
        )
      : buildModelPathPolicyCheck({
          id: 'vad',
          title: tr(t, 'settings.diagnostics.vad_title', 'VAD Dependency'),
          selectedPath: vadPath,
          pathStatus: snapshot.pathStatuses.vad,
          missingSelectionStatus: 'missing',
          missingSelectionDescription: tr(
            t,
            'settings.diagnostics.vad_missing',
            'The selected Live Record Model still needs a VAD model.'
          ),
          missingPathStatus: 'failed',
          missingPathDescription: tr(
            t,
            'settings.diagnostics.model_path_missing',
            'The selected model path no longer exists on disk.'
          ),
          unknownPathStatus: 'info',
          unknownPathDescription: tr(
            t,
            'settings.diagnostics.model_path_unverified',
            'Sona could not verify the selected path from the current runtime. The current configuration is being kept as-is.'
          ),
          readyDescription: tr(
            t,
            'settings.diagnostics.vad_ready',
            'The required VAD model is configured and reachable.'
          ),
          action: openModelSettings,
          missingPathMeta: config.vadModelPath,
          unknownPathMeta: vadPath,
        });

  const punctuationCheck = !snapshot.punctuationRequired
    ? check(
        'punctuation',
        tr(t, 'settings.diagnostics.punctuation_title', 'Punctuation Dependency'),
        'ready',
        tr(
          t,
          'settings.diagnostics.punctuation_not_required',
          'The current recognition models do not require a separate punctuation model.'
        )
      )
    : buildModelPathPolicyCheck({
        id: 'punctuation',
        title: tr(t, 'settings.diagnostics.punctuation_title', 'Punctuation Dependency'),
        selectedPath: punctuationPath,
        pathStatus: snapshot.pathStatuses.punctuation,
        missingSelectionStatus: 'warning',
        missingSelectionDescription: tr(
          t,
          'settings.diagnostics.punctuation_warning',
          'A selected recognition model expects a punctuation model, but none is available yet.'
        ),
        missingPathStatus: 'warning',
        missingPathDescription: tr(
          t,
          'settings.diagnostics.model_path_missing',
          'The selected model path no longer exists on disk.'
        ),
        unknownPathStatus: 'warning',
        unknownPathDescription: tr(
          t,
          'settings.diagnostics.model_path_unverified',
          'Sona could not verify the selected path from the current runtime. The current configuration is being kept as-is.'
        ),
        readyDescription: tr(
          t,
          'settings.diagnostics.punctuation_ready',
          'The required punctuation model is configured and reachable.'
        ),
        action: openModelSettings,
        missingPathMeta: punctuationPath,
        unknownPathMeta: punctuationPath,
      });

  return {
    liveModelCheck,
    batchModelCheck,
    vadCheck,
    punctuationCheck,
  };
}
