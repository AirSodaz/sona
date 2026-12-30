import { ArrowRight, Mic, PlaySquare, Settings2, UserCheck, Users } from 'lucide-react';
import type React from 'react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { CudaAddonInspection, RuntimeGpuCapabilities } from '../../bindings';
import { useModelManagerContext } from '../../hooks/useModelManager';
import {
  buildModelSelectionPatch,
  isBatchVadForced as checkBatchVadForced,
  ONLINE_ASR_PROVIDER_DEFINITIONS,
  syncOnlineAsrProviderConfig,
  VOLCENGINE_DOUBAO_PROVIDER_ID,
} from '../../services/asrConfigService';
import { cudaAddonService } from '../../services/cudaAddonService';
import { modelService } from '../../services/modelService';
import { confirmDownloadOnMeteredNetwork } from '../../services/networkDownloadGuard';
import {
  getOnlineAsrProviderDefinition,
  getOnlineProviderConfig,
  providerSupportsSpeakerDiarization,
} from '../../services/onlineAsrProviders';
import {
  resolveMirrorPreferencesFromConfig,
  useConfigStore,
  useModelConfig,
  useNetworkConfig,
  useSetConfig,
  useTranscriptionConfig,
} from '../../stores/configStore';
import { useDialogStore } from '../../stores/dialogStore';
import type { AsrSelectionSlot } from '../../types/config';
import type { ModelCatalogModel, ModelCatalogSectionType } from '../../types/modelCatalog';
import {
  buildAsrModelDropdownOptions,
  resolveActiveAsrModelId,
  toDropdownOptions,
} from '../../utils/asrModelOptions';
import { formatVulkanUnavailableReason } from '../../utils/gpuCapabilities';
import { findSelectedModelByMode } from '../../utils/modelSelection';
import {
  getScenarioVadBufferSize,
  type ScenarioModelKind,
  scenarioModelFieldKey,
} from '../../utils/scenarioModels';
import { markSettingsPerf } from '../../utils/settingsPerf';
import { Dropdown } from '../Dropdown';
import { ModelIcon, RestoreIcon } from '../Icons';
import { Switch } from '../Switch';
import { Button } from '../ui/Button';
import { Tooltip } from '../ui/Tooltip';
import { CloudAsrProviderGrid } from './CloudAsrProviderGrid';
import { LocalModelManagementSection } from './LocalModelManagementSection';
import { formatLocalModelPoolSummary, LocalModelMemoryModal } from './LocalModelMemoryModal';
import {
  ScenarioCardTabs,
  SegmentedSubTabs,
  SettingsAccordion,
  SettingsItem,
  SettingsPageHeader,
  SettingsSection,
  SettingsTabContainer,
} from './SettingsLayout';
import { useOptionalSettingsNavigation } from './SettingsNavigationContext';

export type ModelScenario = 'live' | 'batch';

const MODEL_DROPDOWN_CONTAINER_STYLE: React.CSSProperties = {
  width: '260px',
  maxWidth: '100%',
};

export interface SettingsModelsTabProps {
  isActive?: boolean;
  /** Mount-only; pair with subTabRequestId to retarget an already-mounted tab. */
  initialScenario?: ModelScenario;
  subTabRequestId?: number;
}

function scheduleAfterFrame(callback: () => void): () => void {
  if (typeof requestAnimationFrame === 'function') {
    const frameId = requestAnimationFrame(() => callback());
    return () => cancelAnimationFrame(frameId);
  }

  const timeoutId = window.setTimeout(callback, 0);
  return () => window.clearTimeout(timeoutId);
}

function supportsCudaAddonForRuntime(caps: RuntimeGpuCapabilities | null): boolean {
  if (!caps) {
    return false;
  }
  const supportsAddonPlatform =
    caps.arch === 'x86_64' && (caps.os === 'windows' || caps.os === 'linux');
  return (
    Boolean(caps.backends.cuda) ||
    (supportsAddonPlatform && Boolean(caps.backends.nvidiaGpuDetected))
  );
}

export function SettingsModelsTab({
  isActive: _isActive = true,
  initialScenario,
  subTabRequestId,
}: SettingsModelsTabProps = {}): React.JSX.Element {
  const { t } = useTranslation();
  const modelConfig = useModelConfig();
  const networkConfig = useNetworkConfig();
  const transcriptionConfig = useTranscriptionConfig();
  const updateConfig = useSetConfig();
  const speakerProfiles = useConfigStore((state) => state.config.speakerProfiles);
  const [showLocalModelContent, setShowLocalModelContent] = useState(false);
  const [activeScenario, setActiveScenario] = useState<ModelScenario>(initialScenario || 'live');
  const [isAdvancedOpen, setIsAdvancedOpen] = useState(Boolean(initialScenario));

  useEffect(() => {
    if (initialScenario && subTabRequestId !== undefined) {
      setActiveScenario(initialScenario);
      setIsAdvancedOpen(true);
    }
  }, [initialScenario, subTabRequestId]);
  const {
    installedModels,
    modelCatalog,
    selectedModelIds,
    catalogLoadState,
    catalogLoadError,
    downloads,
    handleDelete,
    handleDownload,
    handleCancelDownload,
    handleDiscardDownload,
    restoreDefaultModelSettings,
  } = useModelManagerContext();

  const maxConcurrent = transcriptionConfig.maxConcurrent || 2;
  const enableITN = transcriptionConfig.enableITN ?? true;
  const batchVadEnabled = transcriptionConfig.batchVadEnabled ?? true;
  const gpuAcceleration = transcriptionConfig.gpuAcceleration ?? 'auto';
  const isCatalogReady = catalogLoadState === 'ready';
  const localModelActionsDisabled = !isCatalogReady;
  const isBatchScenario = activeScenario === 'batch';
  const isSpeakerEnabled = isBatchScenario
    ? Boolean(modelConfig.batchSpeakerDiarizationEnabled)
    : Boolean(modelConfig.liveSpeakerDiarizationEnabled);
  const activeVadBufferSize = getScenarioVadBufferSize(transcriptionConfig, activeScenario);

  const isBatchVadForced = useMemo(() => {
    if (!isBatchScenario) {
      return false;
    }
    return checkBatchVadForced(modelConfig.asr?.selections.batch);
  }, [isBatchScenario, modelConfig.asr?.selections.batch]);

  const [cudaStatus, setCudaStatus] = useState<CudaAddonInspection | null>(null);
  const [cudaStatusError, setCudaStatusError] = useState<string | null>(null);
  const [cudaStatusLoading, setCudaStatusLoading] = useState(true);
  const [cudaDownloading, setCudaDownloading] = useState(false);
  const [cudaProgress, setCudaProgress] = useState(0);
  const cudaInstallInFlightRef = useRef(false);
  const [runtimeGpuCaps, setRuntimeGpuCaps] = useState<RuntimeGpuCapabilities | null>(null);
  const [isMemoryModalOpen, setIsMemoryModalOpen] = useState(false);
  const localModelReleaseMode = useConfigStore((state) => state.config.localModelReleaseMode);
  const keepLiveAsrResident = useConfigStore((state) => state.config.keepLiveAsrResident);
  const gameModeEnabled = useConfigStore((state) => state.config.gameModeEnabled);
  const localModelPoolSummary = formatLocalModelPoolSummary(
    t,
    localModelReleaseMode,
    gameModeEnabled,
    keepLiveAsrResident
  );
  const cudaMirrorPrefs = useMemo(
    () =>
      resolveMirrorPreferencesFromConfig({
        ...networkConfig,
        modelDownloadMirror: modelConfig.modelDownloadMirror,
      }),
    [modelConfig.modelDownloadMirror, networkConfig]
  );

  useEffect(() => {
    if (!_isActive) {
      return;
    }
    let mounted = true;
    cudaAddonService
      .getStatus(cudaMirrorPrefs)
      .then((status) => {
        if (mounted) {
          setCudaStatus(status);
          setCudaStatusError(status.updateCheckError ?? null);
        }
      })
      .catch((error) => {
        if (mounted) {
          setCudaStatusError(String(error));
        }
      })
      .finally(() => {
        if (mounted) setCudaStatusLoading(false);
      });
    cudaAddonService
      .getGpuCapabilities?.()
      .then((caps) => {
        if (mounted) {
          setRuntimeGpuCaps(caps);
        }
      })
      .catch(() => {
        // Non-fatal in mocked or headless test environments
      });
    return () => {
      mounted = false;
    };
  }, [_isActive, cudaMirrorPrefs]);

  const refreshCudaStatus = useCallback(async () => {
    const [status, caps] = await Promise.all([
      cudaAddonService.getStatus(cudaMirrorPrefs),
      cudaAddonService.getGpuCapabilities?.()?.catch(() => null) ?? Promise.resolve(null),
    ]);
    setCudaStatus(status);
    setCudaStatusError(status.updateCheckError ?? null);
    if (caps) {
      setRuntimeGpuCaps(caps);
    }
    return status;
  }, [cudaMirrorPrefs]);

  const installCudaAddon = useCallback(
    async (status: CudaAddonInspection, activate: boolean) => {
      if (!status.downloadUrl || !status.expectedSha256 || !status.requiredVersion) {
        throw new Error(status.updateCheckError || t('settings.cuda_addon_update_unavailable'));
      }
      if (cudaInstallInFlightRef.current) {
        return false;
      }
      cudaInstallInFlightRef.current = true;
      try {
        const updating = status.isInstalled;
        const confirmed = await useDialogStore.getState().confirm(
          t(
            updating
              ? 'settings.cuda_addon_update_confirm'
              : 'settings.cuda_addon_download_confirm',
            {
              currentVersion: status.version ?? t('settings.cuda_addon_status_not_installed'),
              requiredVersion: status.requiredVersion,
            }
          ),
          {
            title: t(
              updating ? 'settings.cuda_addon_update_title' : 'settings.cuda_addon_download_title'
            ),
            confirmLabel: t(updating ? 'settings.cuda_addon_update_action' : 'common.download', {
              defaultValue: updating ? 'Update' : 'Download',
            }),
          }
        );
        if (!confirmed) return false;

        const meteredAllowed = await confirmDownloadOnMeteredNetwork({
          itemLabel: 'CUDA Runtime Addon',
        });
        if (!meteredAllowed) return false;

        setCudaDownloading(true);
        setCudaProgress(0);
        try {
          await cudaAddonService.downloadAndInstall({
            mirrorPrefs: cudaMirrorPrefs,
            version: status.requiredVersion,
            customUrl: status.downloadUrl,
            expectedSha256: status.expectedSha256,
            onProgress: (progress) => setCudaProgress(progress.progressPercent),
          });
          const refreshed = await refreshCudaStatus();
          if (
            !refreshed.isInstalled ||
            !refreshed.isCompatible ||
            refreshed.version !== status.requiredVersion
          ) {
            throw new Error(
              refreshed.validationError || t('settings.cuda_addon_validation_failed')
            );
          }
          if (activate) {
            if (!refreshed.isActive) {
              const activated = await cudaAddonService.activate();
              setCudaStatus(activated);
            }
            updateConfig({ gpuAcceleration: 'cuda' });
          }
          useDialogStore.getState().alert(t('settings.cuda_addon_install_success'), {
            title: t(
              updating ? 'settings.cuda_addon_update_title' : 'settings.cuda_addon_download_title'
            ),
            variant: 'success',
          });
          return true;
        } finally {
          setCudaDownloading(false);
        }
      } finally {
        cudaInstallInFlightRef.current = false;
      }
    },
    [cudaMirrorPrefs, refreshCudaStatus, t, updateConfig]
  );

  const handleGpuAccelerationChange = useCallback(
    async (value: string) => {
      if (value === 'cuda') {
        if (!supportsCudaAddonForRuntime(runtimeGpuCaps)) {
          return;
        }
        let currentStatus = cudaStatus;
        if (!currentStatus || currentStatus.updateCheckError) {
          try {
            currentStatus = await refreshCudaStatus();
          } catch (error) {
            const message = String(error);
            setCudaStatusError(message);
            useDialogStore.getState().alert(message, {
              title: t('settings.cuda_addon_download_title'),
              variant: 'error',
            });
            return;
          }
        }
        // Only require download/install when no compatible addon is installed on disk;
        // an already compatible addon stays usable even if an optional update exists.
        const needsInstall = !currentStatus.isInstalled || !currentStatus.isCompatible;
        if (needsInstall) {
          if (currentStatus.updateCheckError || !currentStatus.downloadUrl) {
            const message =
              currentStatus.updateCheckError || t('settings.cuda_addon_update_unavailable');
            setCudaStatusError(message);
            useDialogStore.getState().alert(message, {
              title: t('settings.cuda_addon_download_title'),
              variant: 'error',
            });
            return;
          }
          try {
            await installCudaAddon(currentStatus, true);
          } catch (error) {
            useDialogStore.getState().alert(String(error), {
              title: t('settings.cuda_addon_download_title'),
              variant: 'error',
            });
          }
          return;
        }
        if (!currentStatus.isActive) {
          try {
            const activated = await cudaAddonService.activate();
            setCudaStatus(activated);
          } catch (error) {
            const message = String(error);
            setCudaStatusError(message);
            useDialogStore.getState().alert(message, {
              title: t('settings.cuda_addon_download_title'),
              variant: 'error',
            });
            return;
          }
        }
      }
      updateConfig({
        gpuAcceleration: value as 'auto' | 'cpu' | 'vulkan' | 'metal' | 'cuda',
      });
    },
    [cudaStatus, installCudaAddon, refreshCudaStatus, runtimeGpuCaps, t, updateConfig]
  );

  const navContext = useOptionalSettingsNavigation();

  useEffect(() => {
    if (!_isActive) {
      setShowLocalModelContent(false);
      return;
    }

    markSettingsPerf('settings.models.tab.commit');
    const cancelTabFrame = scheduleAfterFrame(() => {
      markSettingsPerf('settings.models.tab.raf');
    });

    return cancelTabFrame;
  }, [_isActive]);

  useEffect(() => {
    if (!_isActive) {
      setShowLocalModelContent(false);
      return;
    }

    markSettingsPerf('settings.models.local.defer.start');
    const cancelDeferredMount = scheduleAfterFrame(() => {
      setShowLocalModelContent(true);
      markSettingsPerf('settings.models.local.defer.end');
    });

    return cancelDeferredMount;
  }, [_isActive]);

  const sectionGroupsByType = useMemo(
    () => new Map(modelCatalog.sections.map((section) => [section.type, section.groups])),
    [modelCatalog.sections]
  );
  const selectionOptions = modelCatalog.selectionOptions;

  const getSectionGroups = useCallback(
    (type: ModelCatalogSectionType) => sectionGroupsByType.get(type) ?? [],
    [sectionGroupsByType]
  );

  const selectedLiveModelId = useMemo(() => {
    const sel = modelConfig.asr?.selections.live;
    if (sel?.engine === 'online') {
      const pid = sel.providerId || ONLINE_ASR_PROVIDER_DEFINITIONS[0].id;
      return sel.modelId ? `${pid}::${sel.modelId}` : pid;
    }
    return selectedModelIds.streaming ?? resolveActiveAsrModelId(modelConfig, 'live', modelCatalog);
  }, [modelConfig, modelCatalog, selectedModelIds.streaming]);

  const selectedBatchModelId = useMemo(() => {
    const sel = modelConfig.asr?.selections.batch;
    if (sel?.engine === 'online') {
      const pid = sel.providerId || ONLINE_ASR_PROVIDER_DEFINITIONS[0].id;
      return sel.modelId ? `${pid}::${sel.modelId}` : pid;
    }
    return selectedModelIds.batch ?? resolveActiveAsrModelId(modelConfig, 'batch', modelCatalog);
  }, [modelConfig, modelCatalog, selectedModelIds.batch]);
  const selectedAsrModelId = isBatchScenario ? selectedBatchModelId : selectedLiveModelId;
  const activeOnlineSelection = useMemo(() => {
    const selection = isBatchScenario
      ? modelConfig.asr?.selections.batch
      : modelConfig.asr?.selections.live;
    return selection?.engine === 'online' ? selection : null;
  }, [isBatchScenario, modelConfig.asr?.selections.batch, modelConfig.asr?.selections.live]);
  const isOnlineSelected = Boolean(activeOnlineSelection);

  const activeOnlineProviderId = activeOnlineSelection?.providerId;
  const isCloudSpeakerSupported = useMemo(() => {
    return providerSupportsSpeakerDiarization(activeOnlineProviderId);
  }, [activeOnlineProviderId]);

  const isCloudSpeakerEnabled = useMemo(() => {
    if (!activeOnlineProviderId) return false;
    const providerConfig = getOnlineProviderConfig(
      modelConfig.asr?.providers,
      activeOnlineProviderId
    );
    const def = getOnlineAsrProviderDefinition(activeOnlineProviderId);
    return (
      (providerConfig?.speakerDiarization as boolean | undefined) ??
      def?.defaultConfig?.speakerDiarization !== false
    );
  }, [activeOnlineProviderId, modelConfig.asr?.providers]);

  const handleCloudSpeakerToggle = useCallback(
    (enabled: boolean) => {
      if (!activeOnlineProviderId) return;
      updateConfig(
        syncOnlineAsrProviderConfig(modelConfig, activeOnlineProviderId, {
          speakerDiarization: enabled,
        })
      );
    },
    [activeOnlineProviderId, modelConfig, updateConfig]
  );
  const handleModelChange = async (type: ModelScenario | 'streaming', modelId: string) => {
    const slot: AsrSelectionSlot = type === 'batch' ? 'batch' : 'live';
    const patch = buildModelSelectionPatch(modelConfig, slot, modelId, modelCatalog);
    if (Object.keys(patch).length > 0) {
      updateConfig(patch);
    }
  };

  const handleCompanionModelChange = (kind: ScenarioModelKind, modelId: string) => {
    const configKey = scenarioModelFieldKey(kind, activeScenario);
    if (!modelId) {
      updateConfig({ [configKey]: '' });
      return;
    }

    const path =
      modelCatalog.modelPathById[modelId] ||
      modelCatalog.models.find((model) => model.id === modelId)?.installPath ||
      '';
    if (!path) {
      return;
    }
    updateConfig({ [configKey]: path });
  };

  const sectionProps = {
    installedModels,
    downloads,
    handleDelete,
    handleDownload,
    handleCancelDownload,
    handleDiscardDownload,
  };

  const speakerDisabledOption = useMemo(
    () => ({
      value: '',
      label: t('settings.value_off', { defaultValue: 'Off' }),
    }),
    [t]
  );

  const liveOptions = useMemo(
    () =>
      buildAsrModelDropdownOptions({
        slot: 'live',
        snapshot: modelCatalog,
        selectedModelId: selectedLiveModelId,
        modelConfig,
        t,
      }),
    [modelCatalog, selectedLiveModelId, modelConfig, t]
  );

  const batchOptions = useMemo(
    () =>
      buildAsrModelDropdownOptions({
        slot: 'batch',
        snapshot: modelCatalog,
        selectedModelId: selectedBatchModelId,
        modelConfig,
        t,
      }),
    [modelCatalog, selectedBatchModelId, modelConfig, t]
  );

  const isVolcengineSelected = Object.values(modelConfig.asr?.selections ?? {}).some(
    (selection) =>
      selection.engine === 'online' && selection.providerId === VOLCENGINE_DOUBAO_PROVIDER_ID
  );

  const getSectionStatus = (type: ModelCatalogSectionType) => {
    const groups = getSectionGroups(type);
    const allModels = groups.flatMap((group) => group.models);

    const downloadingModel = allModels.find((model) => !!downloads[model.id]);
    if (downloadingModel) {
      const progress = downloads[downloadingModel.id].progress;
      return {
        type: 'pending',
        text: t('settings.downloading_progress', {
          progress: Math.round(progress),
          defaultValue: `Downloading (${Math.round(progress)}%)`,
        }),
      };
    }

    const installedCount = allModels.filter((model) => installedModels.has(model.id)).length;
    if (installedCount > 0) {
      return {
        type: 'ready',
        text:
          type === 'vad' || type === 'punctuation' || type === 'alignment'
            ? t('common.ready')
            : t('settings.installed_count', {
                count: installedCount,
              }),
      };
    }

    return {
      type: 'off',
      text: t('settings.not_installed', { defaultValue: 'Not installed' }),
    };
  };

  const speakerSegmentationOptions = useMemo(() => {
    const selectedId =
      (isBatchScenario
        ? selectedModelIds.batchSpeakerSegmentation
        : selectedModelIds.liveSpeakerSegmentation) ?? '';
    const installedOptions = toDropdownOptions(selectionOptions.speakerSegmentation, selectedId);
    return [speakerDisabledOption, ...installedOptions];
  }, [
    isBatchScenario,
    selectedModelIds.batchSpeakerSegmentation,
    selectedModelIds.liveSpeakerSegmentation,
    selectionOptions.speakerSegmentation,
    speakerDisabledOption,
  ]);

  const speakerEmbeddingOptions = useMemo(() => {
    const selectedId =
      (isBatchScenario
        ? selectedModelIds.batchSpeakerEmbedding
        : selectedModelIds.liveSpeakerEmbedding) ?? '';
    const installedOptions = toDropdownOptions(selectionOptions.speakerEmbedding, selectedId);
    return [speakerDisabledOption, ...installedOptions];
  }, [
    isBatchScenario,
    selectedModelIds.batchSpeakerEmbedding,
    selectedModelIds.liveSpeakerEmbedding,
    selectionOptions.speakerEmbedding,
    speakerDisabledOption,
  ]);

  const alignmentOptions = useMemo(() => {
    const selectedId =
      (isBatchScenario ? selectedModelIds.batchAlignment : selectedModelIds.liveAlignment) ?? '';
    const installedOptions = toDropdownOptions(selectionOptions.alignment ?? [], selectedId);
    return [speakerDisabledOption, ...installedOptions];
  }, [
    isBatchScenario,
    selectedModelIds.batchAlignment,
    selectedModelIds.liveAlignment,
    selectionOptions.alignment,
    speakerDisabledOption,
  ]);

  const sectionModelDropdownOptions = useCallback(
    (
      type: ModelCatalogSectionType,
      selectedId: string
    ): Array<{ value: string; label: string }> => {
      const models = getSectionGroups(type).flatMap((group) => group.models as ModelCatalogModel[]);
      return models
        .filter((model) => model.isInstalled || model.id === selectedId)
        .map((model) => ({
          value: model.id,
          label: model.versionLabel ? `${model.name} · ${model.versionLabel}` : model.name,
        }));
    },
    [getSectionGroups]
  );

  const selectedPunctuationId = isBatchScenario
    ? (selectedModelIds.batchPunctuation ?? '')
    : (selectedModelIds.livePunctuation ?? '');
  const selectedVadId = isBatchScenario
    ? (selectedModelIds.batchVad ?? '')
    : (selectedModelIds.liveVad ?? '');

  const punctuationOptions = useMemo(
    () => sectionModelDropdownOptions('punctuation', selectedPunctuationId),
    [sectionModelDropdownOptions, selectedPunctuationId]
  );

  const vadOptions = useMemo(
    () => sectionModelDropdownOptions('vad', selectedVadId),
    [sectionModelDropdownOptions, selectedVadId]
  );

  const activeAsrRulesBadge = useMemo(() => {
    const selection = isBatchScenario
      ? modelConfig.asr?.selections.batch
      : modelConfig.asr?.selections.live;
    if (selection?.engine === 'online') {
      return t('settings.cloud_managed', { defaultValue: 'Cloud Managed' });
    }
    if (selection?.engine !== 'local' || !selection.modelPath.trim()) {
      return null;
    }
    const modelInfo = selection.modelId
      ? undefined
      : findSelectedModelByMode(selection.modelPath, isBatchScenario ? 'batch' : 'live');
    const modelId = selection.modelId ?? modelInfo?.id;
    if (!modelId) {
      return null;
    }
    const rules = modelService.getModelRules(modelId);
    const parts = [
      rules.requiresVad
        ? t('settings.advanced_requires_vad', { defaultValue: 'Requires VAD' })
        : t('settings.advanced_no_vad', { defaultValue: 'No VAD' }),
      rules.requiresPunctuation
        ? t('settings.advanced_requires_punct', { defaultValue: 'Requires Punctuation' })
        : t('settings.advanced_no_punct', { defaultValue: 'No Punctuation' }),
    ];
    return parts.join(' · ');
  }, [isBatchScenario, modelConfig.asr?.selections.batch, modelConfig.asr?.selections.live, t]);

  return (
    <SettingsTabContainer id="settings-panel-models" ariaLabelledby="settings-tab-models">
      <SettingsPageHeader
        icon={<ModelIcon width={28} height={28} />}
        title={t('settings.model_hub')}
        description={t('settings.model_settings_description')}
      />
      <SettingsSection
        id="settings-model-hub"
        title={t('settings.model_selection')}
        description={t('settings.model_selection_desc')}
        icon={<Settings2 size={20} />}
      >
        <ScenarioCardTabs<ModelScenario>
          id="settings-model-scenario"
          ariaLabel={t('settings.scenario_selector_label', { defaultValue: 'Model scenario' })}
          activeTab={activeScenario}
          onChange={setActiveScenario}
          idPrefix="settings-model-scenario-tab"
          items={[
            {
              value: 'live',
              icon: <Mic size={18} />,
              label: t('settings.scenario_live', { defaultValue: 'Real-time Live' }),
              description: t('settings.scenario_live_desc', {
                defaultValue: 'Microphone speech, real-time transcription',
              }),
            },
            {
              value: 'batch',
              icon: <PlaySquare size={18} />,
              label: t('settings.scenario_batch', { defaultValue: 'Batch Import' }),
              description: t('settings.scenario_batch_desc', {
                defaultValue: 'Import audio/video files for offline batch transcription',
              }),
            },
          ]}
        />

        <SettingsItem
          title={t('settings.asr_model_label', { defaultValue: 'Recognition Model' })}
          hint={
            isBatchScenario ? t('settings.batch_model_hint') : t('settings.streaming_model_hint')
          }
        >
          <div style={MODEL_DROPDOWN_CONTAINER_STYLE}>
            <Dropdown
              id={isBatchScenario ? 'settings-batch-path' : 'settings-streaming-path'}
              value={selectedAsrModelId}
              onChange={(value) => handleModelChange(activeScenario, value)}
              placeholder={
                isBatchScenario
                  ? t('settings.select_batch_model')
                  : t('settings.select_streaming_model')
              }
              options={isBatchScenario ? batchOptions : liveOptions}
              style={{ flex: 1 }}
              disabled={localModelActionsDisabled}
            />
          </div>
        </SettingsItem>

        {!isOnlineSelected && (
          <div className="settings-speaker-panel">
            <div className="settings-speaker-header">
              <div className="settings-speaker-header-main">
                <div className="settings-speaker-title-row">
                  <Users
                    size={17}
                    style={{
                      color: isSpeakerEnabled
                        ? 'var(--color-accent-primary)'
                        : 'var(--color-text-muted)',
                    }}
                  />
                  <span className="settings-speaker-title">
                    {t('settings.speaker_diarization_title', {
                      defaultValue: 'Speaker Diarization & Recognition',
                    })}
                  </span>
                  <span className={`status-badge ${isSpeakerEnabled ? 'ready' : 'off'}`}>
                    {isSpeakerEnabled
                      ? t('settings.speaker_status_enabled', { defaultValue: 'Enabled' })
                      : t('settings.speaker_status_disabled', { defaultValue: 'Disabled' })}
                  </span>
                  <Switch
                    id="settings-local-speaker-diarization-switch"
                    checked={isSpeakerEnabled}
                    onChange={(checked) => {
                      updateConfig(
                        isBatchScenario
                          ? { batchSpeakerDiarizationEnabled: checked }
                          : { liveSpeakerDiarizationEnabled: checked }
                      );
                    }}
                    disabled={localModelActionsDisabled}
                    aria-label={t('settings.speaker_diarization_title', {
                      defaultValue: 'Speaker Diarization & Recognition',
                    })}
                  />
                </div>
                <p className="settings-speaker-desc">
                  {t('settings.speaker_diarization_description', {
                    defaultValue:
                      'Distinguish speaker turns and automatically identify known voices from your voiceprint library.',
                  })}
                </p>
              </div>
              {Boolean(navContext) && (
                <Button
                  tier="secondary"
                  size="xs"
                  pill
                  leftIcon={<UserCheck size={14} />}
                  rightIcon={<ArrowRight size={13} />}
                  className="settings-speaker-profiles-btn"
                  onClick={() => navContext?.navigateToTab('vocabulary')}
                  tooltip={t('settings.speaker_manage_profiles', {
                    defaultValue: 'Manage Voiceprints',
                  })}
                  tooltipPos="top"
                  aria-label={t('settings.speaker_manage_profiles', {
                    defaultValue: 'Manage Voiceprints',
                  })}
                >
                  {t('settings.speaker_profiles_count_pill', {
                    count: speakerProfiles?.length ?? 0,
                    defaultValue: `${speakerProfiles?.length ?? 0} enrolled speakers`,
                  })}
                </Button>
              )}
            </div>

            {isSpeakerEnabled && (
              <>
                <SettingsItem
                  title={t('settings.speaker_embedding_model_label', {
                    defaultValue: 'Speaker Embedding Model',
                  })}
                  hint={t('settings.speaker_embedding_model_hint', {
                    defaultValue:
                      'Used to match diarized speakers against your known speaker profiles.',
                  })}
                >
                  <div style={MODEL_DROPDOWN_CONTAINER_STYLE}>
                    <Dropdown
                      id="settings-speaker-embedding-path"
                      value={
                        (isBatchScenario
                          ? selectedModelIds.batchSpeakerEmbedding
                          : selectedModelIds.liveSpeakerEmbedding) ?? ''
                      }
                      onChange={(value) =>
                        handleCompanionModelChange('speakerEmbeddingModelPath', value)
                      }
                      placeholder={t('settings.select_speaker_embedding_model', {
                        defaultValue: 'Select speaker embedding model',
                      })}
                      options={speakerEmbeddingOptions}
                      style={{ flex: 1 }}
                      aria-label={t('settings.speaker_embedding_model_label', {
                        defaultValue: 'Speaker Embedding Model',
                      })}
                      disabled={localModelActionsDisabled}
                    />
                  </div>
                </SettingsItem>

                <SettingsItem
                  title={t('settings.speaker_segmentation_model_label', {
                    defaultValue: 'Speaker Segmentation Model',
                  })}
                  hint={
                    isBatchScenario
                      ? t('settings.speaker_segmentation_model_hint', {
                          defaultValue: 'Used to split recordings into anonymous speaker turns.',
                        })
                      : t('settings.speaker_live_stream_hint', {
                          defaultValue:
                            'In live mode, boundaries are driven by speech turns; segmentation model is optional.',
                        })
                  }
                >
                  <div style={MODEL_DROPDOWN_CONTAINER_STYLE}>
                    <Dropdown
                      id="settings-speaker-segmentation-path"
                      value={
                        (isBatchScenario
                          ? selectedModelIds.batchSpeakerSegmentation
                          : selectedModelIds.liveSpeakerSegmentation) ?? ''
                      }
                      onChange={(value) =>
                        handleCompanionModelChange('speakerSegmentationModelPath', value)
                      }
                      placeholder={t('settings.select_speaker_segmentation_model', {
                        defaultValue: 'Select speaker segmentation model',
                      })}
                      options={speakerSegmentationOptions}
                      style={{ flex: 1 }}
                      aria-label={t('settings.speaker_segmentation_model_label', {
                        defaultValue: 'Speaker Segmentation Model',
                      })}
                      disabled={localModelActionsDisabled}
                    />
                  </div>
                </SettingsItem>

                <SettingsItem
                  title={t('settings.speaker_sensitivity_label', {
                    defaultValue: 'Separation Sensitivity',
                  })}
                  hint={t('settings.speaker_sensitivity_hint', {
                    defaultValue:
                      'Adjust strictness of speaker clustering. Permissive tolerates pitch variations; strict clearly differentiates close voices.',
                  })}
                >
                  {(() => {
                    const currentSensitivity =
                      modelConfig.speakerDiarizationSensitivity ?? 'balanced';
                    const isEmbeddingActive = Boolean(
                      isBatchScenario
                        ? selectedModelIds.batchSpeakerEmbedding
                        : selectedModelIds.liveSpeakerEmbedding
                    );
                    const disabledHint = t('settings.speaker_disabled_hint', {
                      defaultValue: 'Select a speaker embedding model to enable',
                    });

                    return (
                      <SegmentedSubTabs<'permissive' | 'balanced' | 'strict'>
                        role="radiogroup"
                        className="settings-sensitivity-control"
                        size="sm"
                        ariaLabel={t('settings.speaker_sensitivity_label', {
                          defaultValue: 'Separation Sensitivity',
                        })}
                        activeTab={currentSensitivity}
                        onChange={(val) => updateConfig({ speakerDiarizationSensitivity: val })}
                        disabled={!isEmbeddingActive}
                        tooltip={!isEmbeddingActive ? disabledHint : undefined}
                        tooltipPos="top"
                        tooltipMultiline
                        items={[
                          {
                            value: 'permissive',
                            label: t('settings.speaker_sensitivity_permissive', {
                              defaultValue: 'Permissive',
                            }),
                            tooltip: isEmbeddingActive
                              ? t('settings.speaker_sensitivity_permissive_desc', {
                                  defaultValue: 'Tends to merge similar voices',
                                })
                              : undefined,
                            tooltipPos: 'top',
                            disabled: localModelActionsDisabled || !isEmbeddingActive,
                            className: 'settings-sensitivity-btn',
                          },
                          {
                            value: 'balanced',
                            label: t('settings.speaker_sensitivity_balanced', {
                              defaultValue: 'Balanced',
                            }),
                            tooltip: isEmbeddingActive
                              ? t('settings.speaker_sensitivity_balanced_desc', {
                                  defaultValue: 'Recommended model baseline',
                                })
                              : undefined,
                            tooltipPos: 'top',
                            disabled: localModelActionsDisabled || !isEmbeddingActive,
                            className: 'settings-sensitivity-btn',
                          },
                          {
                            value: 'strict',
                            label: t('settings.speaker_sensitivity_strict', {
                              defaultValue: 'Strict',
                            }),
                            tooltip: isEmbeddingActive
                              ? t('settings.speaker_sensitivity_strict_desc', {
                                  defaultValue: 'Differentiates close speakers',
                                })
                              : undefined,
                            tooltipPos: 'top',
                            disabled: localModelActionsDisabled || !isEmbeddingActive,
                            className: 'settings-sensitivity-btn',
                          },
                        ]}
                      />
                    );
                  })()}
                </SettingsItem>
              </>
            )}
          </div>
        )}

        {isOnlineSelected && isCloudSpeakerSupported && (
          <div className="settings-speaker-panel" data-testid="cloud-speaker-panel">
            <div className="settings-speaker-header">
              <div className="settings-speaker-header-main">
                <div className="settings-speaker-title-row">
                  <Users
                    size={17}
                    style={{
                      color: isCloudSpeakerEnabled
                        ? 'var(--color-accent-primary)'
                        : 'var(--color-text-muted)',
                    }}
                  />
                  <span className="settings-speaker-title">
                    {t('settings.speaker_diarization_title', {
                      defaultValue: 'Speaker Diarization & Recognition',
                    })}
                  </span>
                  <span className={`status-badge ${isCloudSpeakerEnabled ? 'ready' : 'off'}`}>
                    {isCloudSpeakerEnabled
                      ? (
                          isBatchScenario
                            ? selectedModelIds.batchSpeakerEmbedding
                            : selectedModelIds.liveSpeakerEmbedding
                        )
                        ? t('settings.cloud_speaker_status_with_local', {
                            defaultValue: 'Enabled (Local Voiceprint Match)',
                          })
                        : t('settings.speaker_status_enabled', { defaultValue: 'Enabled' })
                      : t('settings.speaker_status_disabled', { defaultValue: 'Disabled' })}
                  </span>
                </div>
                <p className="settings-speaker-desc">
                  {t('settings.cloud_speaker_diarization_desc', {
                    defaultValue:
                      'Cloud LLM service automatically separates speaker turns and applies speaker labels in the result.',
                  })}
                </p>
              </div>
              {Boolean(navContext) && isCloudSpeakerEnabled && (
                <Button
                  tier="secondary"
                  size="xs"
                  pill
                  leftIcon={<UserCheck size={14} />}
                  rightIcon={<ArrowRight size={13} />}
                  className="settings-speaker-profiles-btn"
                  onClick={() => navContext?.navigateToTab('vocabulary')}
                  tooltip={t('settings.speaker_manage_profiles', {
                    defaultValue: 'Manage Voiceprints',
                  })}
                  tooltipPos="top"
                  aria-label={t('settings.speaker_manage_profiles', {
                    defaultValue: 'Manage Voiceprints',
                  })}
                >
                  {t('settings.speaker_profiles_count_pill', {
                    count: speakerProfiles?.length ?? 0,
                    defaultValue: `${speakerProfiles?.length ?? 0} enrolled speakers`,
                  })}
                </Button>
              )}
            </div>

            <SettingsItem
              title={t('settings.asr.speaker_diarization_label', {
                defaultValue: 'Speaker Diarization',
              })}
              hint={t('settings.cloud_speaker_diarization_switch_hint', {
                defaultValue:
                  'When enabled, cloud ASR performs speaker diarization and returns speaker tags in transcript results.',
              })}
            >
              <Switch
                id="settings-cloud-speaker-diarization-switch"
                checked={isCloudSpeakerEnabled}
                onChange={handleCloudSpeakerToggle}
              />
            </SettingsItem>

            {isCloudSpeakerEnabled && (
              <>
                <SettingsItem
                  title={t('settings.local_speaker_embedding_model_label', {
                    defaultValue: 'Local Speaker Embedding Model',
                  })}
                  hint={t('settings.local_speaker_embedding_model_hint', {
                    defaultValue:
                      'When local speaker embedding model is enabled, cloud speaker turns are matched against local speaker profiles.',
                  })}
                >
                  <div style={MODEL_DROPDOWN_CONTAINER_STYLE}>
                    <Dropdown
                      id="settings-cloud-local-speaker-embedding-path"
                      value={
                        (isBatchScenario
                          ? selectedModelIds.batchSpeakerEmbedding
                          : selectedModelIds.liveSpeakerEmbedding) ?? ''
                      }
                      onChange={(value) =>
                        handleCompanionModelChange('speakerEmbeddingModelPath', value)
                      }
                      placeholder={t('settings.select_speaker_embedding_model', {
                        defaultValue: 'Select speaker embedding model',
                      })}
                      options={speakerEmbeddingOptions}
                      style={{ flex: 1 }}
                      aria-label={t('settings.local_speaker_embedding_model_label', {
                        defaultValue: 'Local Speaker Embedding Model',
                      })}
                      disabled={localModelActionsDisabled}
                    />
                  </div>
                </SettingsItem>

                {Boolean(
                  isBatchScenario
                    ? selectedModelIds.batchSpeakerEmbedding
                    : selectedModelIds.liveSpeakerEmbedding
                ) && (
                  <SettingsItem
                    title={t('settings.speaker_sensitivity_label', {
                      defaultValue: 'Separation Sensitivity',
                    })}
                    hint={t('settings.speaker_sensitivity_hint', {
                      defaultValue:
                        'Adjust strictness of speaker clustering. Permissive tolerates pitch variations; strict clearly differentiates close voices.',
                    })}
                  >
                    {(() => {
                      const currentSensitivity =
                        modelConfig.speakerDiarizationSensitivity ?? 'balanced';
                      return (
                        <SegmentedSubTabs<'permissive' | 'balanced' | 'strict'>
                          role="radiogroup"
                          className="settings-sensitivity-control"
                          size="sm"
                          ariaLabel={t('settings.speaker_sensitivity_label', {
                            defaultValue: 'Separation Sensitivity',
                          })}
                          activeTab={currentSensitivity}
                          onChange={(val) => updateConfig({ speakerDiarizationSensitivity: val })}
                          items={[
                            {
                              value: 'permissive',
                              label: t('settings.speaker_sensitivity_permissive', {
                                defaultValue: 'Permissive',
                              }),
                              tooltip: t('settings.speaker_sensitivity_permissive_desc', {
                                defaultValue: 'Tends to merge similar voices',
                              }),
                              tooltipPos: 'top',
                              disabled: localModelActionsDisabled,
                              className: 'settings-sensitivity-btn',
                            },
                            {
                              value: 'balanced',
                              label: t('settings.speaker_sensitivity_balanced', {
                                defaultValue: 'Balanced',
                              }),
                              tooltip: t('settings.speaker_sensitivity_balanced_desc', {
                                defaultValue: 'Recommended model baseline',
                              }),
                              tooltipPos: 'top',
                              disabled: localModelActionsDisabled,
                              className: 'settings-sensitivity-btn',
                            },
                            {
                              value: 'strict',
                              label: t('settings.speaker_sensitivity_strict', {
                                defaultValue: 'Strict',
                              }),
                              tooltip: t('settings.speaker_sensitivity_strict_desc', {
                                defaultValue: 'Differentiates close speakers',
                              }),
                              tooltipPos: 'top',
                              disabled: localModelActionsDisabled,
                              className: 'settings-sensitivity-btn',
                            },
                          ]}
                        />
                      );
                    })()}
                  </SettingsItem>
                )}
              </>
            )}
          </div>
        )}

        {!isOnlineSelected && (
          <SettingsItem
            title={t('settings.alignment_model_label', {
              defaultValue: 'CTC Alignment Model',
            })}
            hint={t('settings.alignment_model_hint', {
              defaultValue:
                'Used to generate token-level timestamps and refine speaker turn boundaries.',
            })}
          >
            <div style={MODEL_DROPDOWN_CONTAINER_STYLE}>
              <Dropdown
                id="settings-alignment-path"
                value={
                  (isBatchScenario
                    ? selectedModelIds.batchAlignment
                    : selectedModelIds.liveAlignment) ?? ''
                }
                onChange={(value) => handleCompanionModelChange('alignmentModelPath', value)}
                placeholder={t('settings.select_alignment_model', {
                  defaultValue: 'Select alignment model...',
                })}
                options={alignmentOptions}
                style={{ flex: 1 }}
                aria-label={t('settings.alignment_model_label', {
                  defaultValue: 'CTC Alignment Model',
                })}
              />
            </div>
          </SettingsItem>
        )}

        <SettingsAccordion
          isOpen={isAdvancedOpen}
          onToggle={() => setIsAdvancedOpen((prev) => !prev)}
          title={t('settings.advanced_settings_title', { defaultValue: 'Advanced Settings' })}
          status={
            activeAsrRulesBadge ? (
              <span className="status-badge ready">{activeAsrRulesBadge}</span>
            ) : undefined
          }
        >
          {isOnlineSelected ? (
            <div className="settings-hint" style={{ padding: '8px 0' }}>
              {t('settings.online_automated_processing_hint', {
                defaultValue:
                  'Cloud ASR automatically handles voice activity detection (VAD), segmentation, and punctuation. Local companion models and local batch VAD segmentation are not required.',
              })}
            </div>
          ) : (
            <>
              <SettingsItem
                title={t('settings.punctuation_model_label', { defaultValue: 'Punctuation Model' })}
                hint={t('settings.punctuation_rule_hint', {
                  defaultValue: 'Enabled only when the selected model requires punctuation.',
                })}
              >
                <div style={MODEL_DROPDOWN_CONTAINER_STYLE}>
                  <Dropdown
                    id="settings-punctuation-path"
                    value={
                      (isBatchScenario
                        ? selectedModelIds.batchPunctuation
                        : selectedModelIds.livePunctuation) ?? ''
                    }
                    onChange={(value) => handleCompanionModelChange('punctuationModelPath', value)}
                    placeholder={t('settings.select_punctuation_model', {
                      defaultValue: 'Select punctuation model',
                    })}
                    options={punctuationOptions}
                    style={{ flex: 1 }}
                    aria-label={t('settings.punctuation_model_label', {
                      defaultValue: 'Punctuation Model',
                    })}
                    disabled={localModelActionsDisabled}
                  />
                </div>
              </SettingsItem>

              <SettingsItem
                title={t('settings.vad_model_label', { defaultValue: 'VAD Model' })}
                hint={t('settings.vad_rule_hint', {
                  defaultValue: 'Enabled only when the selected model requires VAD.',
                })}
              >
                <div style={MODEL_DROPDOWN_CONTAINER_STYLE}>
                  <Dropdown
                    id="settings-vad-path"
                    value={
                      (isBatchScenario ? selectedModelIds.batchVad : selectedModelIds.liveVad) ?? ''
                    }
                    onChange={(value) => handleCompanionModelChange('vadModelPath', value)}
                    placeholder={t('settings.select_vad_model', {
                      defaultValue: 'Select VAD model',
                    })}
                    options={vadOptions}
                    style={{ flex: 1 }}
                    aria-label={t('settings.vad_model_label', { defaultValue: 'VAD Model' })}
                    disabled={localModelActionsDisabled}
                  />
                </div>
              </SettingsItem>

              <SettingsItem
                title={t('settings.vad_buffer_size')}
                hint={t('settings.vad_buffer_hint')}
              >
                <div style={{ width: '120px' }}>
                  <input
                    id="settings-vad-buffer"
                    type="number"
                    className="settings-input"
                    value={activeVadBufferSize}
                    onChange={(e) =>
                      updateConfig(
                        isBatchScenario
                          ? { batchVadBufferSize: Number(e.target.value) }
                          : { liveVadBufferSize: Number(e.target.value) }
                      )
                    }
                    min={0}
                    max={30}
                    step={0.5}
                    style={{ textAlign: 'center' }}
                  />
                </div>
              </SettingsItem>

              {isBatchScenario && (
                <SettingsItem
                  id="settings-batch-vad"
                  title={t('settings.batch_vad_enabled')}
                  hint={
                    isBatchVadForced
                      ? t('settings.batch_vad_forced_hint')
                      : t('settings.batch_vad_enabled_hint')
                  }
                >
                  <Switch
                    checked={isBatchVadForced || batchVadEnabled}
                    disabled={isBatchVadForced}
                    onChange={(checked) => updateConfig({ batchVadEnabled: checked })}
                  />
                </SettingsItem>
              )}
              {!isBatchScenario && (
                <SettingsItem
                  title={t('settings.live_sentence_only', {
                    defaultValue: 'Low-Power Sentence-Only Mode',
                  })}
                  hint={t('settings.live_sentence_only_hint', {
                    defaultValue:
                      'Wait for VAD speech pause and transcribe complete sentences at once. Reduces repetitive calculations and saves battery on laptops.',
                  })}
                >
                  <Switch
                    checked={Boolean(transcriptionConfig.liveSentenceOnly)}
                    onChange={(checked) => updateConfig({ liveSentenceOnly: checked })}
                  />
                </SettingsItem>
              )}
            </>
          )}
        </SettingsAccordion>

        {isVolcengineSelected && (
          <div className="settings-hint">
            {t(ONLINE_ASR_PROVIDER_DEFINITIONS[0].onlineUploadHintKey, {
              defaultValue: 'Audio will be sent to the cloud for recognition.',
            })}
          </div>
        )}
      </SettingsSection>

      {showLocalModelContent ? (
        <LocalModelManagementSection
          catalogLoadState={catalogLoadState}
          catalogLoadError={catalogLoadError}
          sectionProps={sectionProps}
          localModelActionsDisabled={localModelActionsDisabled}
          getSectionGroups={getSectionGroups}
          getSectionStatus={getSectionStatus}
          t={t}
        />
      ) : (
        <SettingsSection
          title={t('settings.batch_model_management', { defaultValue: 'Local Model Management' })}
          icon={<RestoreIcon />}
        >
          {catalogLoadState === 'loading' && (
            <div className="settings-hint" role="status">
              {t('settings.models_checking_local', { defaultValue: 'Checking local models...' })}
            </div>
          )}
          {catalogLoadState === 'error' && (
            <div className="settings-hint" role="status">
              {t('settings.models_check_failed', {
                error: catalogLoadError ?? '',
                defaultValue:
                  'Could not check local models: {{error}}. Download status may be stale.',
              })}
            </div>
          )}
        </SettingsSection>
      )}
      <SettingsSection
        title={t('settings.online_model_management', { defaultValue: 'Online Model Management' })}
        icon={<Settings2 size={20} />}
      >
        <CloudAsrProviderGrid />
      </SettingsSection>

      <SettingsSection
        title={t('settings.transcription_settings')}
        icon={<PlaySquare size={20} />}
        description={t('settings.transcription_settings_hint')}
      >
        <SettingsItem title={t('settings.enable_itn')} hint={t('settings.enable_itn_hint')}>
          <Switch
            checked={enableITN}
            onChange={(checked) => updateConfig({ enableITN: checked })}
          />
        </SettingsItem>

        <SettingsItem
          title={t('settings.max_concurrent_label')}
          hint={t('settings.max_concurrent_hint')}
        >
          <div style={{ width: '120px' }}>
            <input
              id="settings-max-concurrent"
              type="number"
              className="settings-input"
              value={maxConcurrent}
              onChange={(e) => {
                const val = Number(e.target.value);
                if (val > 0) {
                  updateConfig({ maxConcurrent: val });
                }
              }}
              min={1}
              max={4}
              step={1}
              style={{ textAlign: 'center' }}
            />
          </div>
        </SettingsItem>

        <SettingsItem
          title={t('settings.gpu_acceleration_label', { defaultValue: 'GPU Acceleration' })}
          hint={t('settings.gpu_acceleration_hint', {
            defaultValue:
              'Hardware acceleration for local models. Vulkan is for Windows/Linux, Metal is for Apple Silicon.',
          })}
        >
          {(() => {
            const navPlatform =
              typeof navigator !== 'undefined'
                ? `${navigator.platform || ''} ${navigator.userAgent || ''}`
                : '';
            const isMac = runtimeGpuCaps
              ? runtimeGpuCaps.os === 'macos'
              : /Mac|iPhone|iPad|iPod/i.test(navPlatform);
            const isX86_64 = runtimeGpuCaps
              ? runtimeGpuCaps.arch === 'x86_64'
              : !/arm64|aarch64/i.test(navPlatform);
            const backends = runtimeGpuCaps?.backends;
            const vulkanRuntimeSupported = Boolean(backends?.vulkan);
            const vulkanUnsupported = !vulkanRuntimeSupported;
            const metalRuntimeSupported = Boolean(backends?.metal);
            const metalUnsupported = !isMac || !metalRuntimeSupported;
            const cudaHardwareSupported = supportsCudaAddonForRuntime(runtimeGpuCaps);
            const cudaUnsupported = !cudaHardwareSupported;
            const runtimeBackendUnavailable = t('settings.gpu_acceleration_backend_unavailable', {
              defaultValue: 'Not available on this runtime or device',
            });
            const cudaUnavailableReason = !runtimeGpuCaps
              ? runtimeBackendUnavailable
              : isMac
                ? t('settings.gpu_acceleration_not_supported_on_macos', {
                    defaultValue: 'Not supported on macOS',
                  })
                : !isX86_64 || (runtimeGpuCaps.os !== 'windows' && runtimeGpuCaps.os !== 'linux')
                  ? t('settings.gpu_acceleration_requires_x64', {
                      defaultValue: 'Only supported on 64-bit x86 systems',
                    })
                  : t('settings.gpu_acceleration_requires_nvidia', {
                      defaultValue: 'No NVIDIA GPU detected',
                    });
            const vulkanUnavailableReason = isMac
              ? t('settings.gpu_acceleration_not_supported_on_macos', {
                  defaultValue: 'Not supported on macOS',
                })
              : formatVulkanUnavailableReason(
                  t,
                  backends?.vulkanUnavailableReason,
                  runtimeBackendUnavailable
                );
            return (
              <div style={{ width: '140px' }}>
                <Dropdown
                  id="settings-gpu-acceleration"
                  value={gpuAcceleration}
                  disabled={cudaDownloading}
                  onChange={handleGpuAccelerationChange}
                  options={[
                    {
                      value: 'auto',
                      label: t('settings.gpu_acceleration_auto', { defaultValue: 'Auto' }),
                    },
                    {
                      value: 'cpu',
                      label: t('settings.value_off', { defaultValue: 'Off' }),
                    },
                    {
                      value: 'vulkan',
                      label: 'Vulkan',
                      description: !vulkanRuntimeSupported
                        ? vulkanUnavailableReason
                        : t('settings.gpu_acceleration_vulkan_desc', {
                            defaultValue: 'Cross-vendor GPU acceleration',
                          }),
                      disabled: vulkanUnsupported,
                    },
                    {
                      value: 'metal',
                      label: 'Metal',
                      description: !isMac
                        ? t('settings.gpu_acceleration_macos_only', { defaultValue: 'macOS only' })
                        : !metalRuntimeSupported
                          ? runtimeBackendUnavailable
                          : t('settings.gpu_acceleration_metal_desc', {
                              defaultValue: 'Apple native GPU acceleration',
                            }),
                      disabled: metalUnsupported,
                    },
                    {
                      value: 'cuda',
                      label: 'CUDA',
                      description: cudaUnsupported
                        ? cudaUnavailableReason
                        : !cudaStatus?.isInstalled
                          ? `${t('settings.gpu_acceleration_cuda_desc', { defaultValue: 'NVIDIA dedicated acceleration' })} (${t('settings.cuda_addon_status_not_installed', { defaultValue: 'Not Installed (Click to Download)' })})`
                          : cudaStatus.isCompatible
                            ? `${t('settings.gpu_acceleration_cuda_desc', { defaultValue: 'NVIDIA dedicated acceleration' })} (${t('settings.cuda_addon_status_installed', { defaultValue: 'Ready' })})`
                            : `${t('settings.gpu_acceleration_cuda_desc', { defaultValue: 'NVIDIA dedicated acceleration' })} (${t('settings.cuda_addon_status_outdated', { defaultValue: 'Update available' })})`,
                      disabled: cudaUnsupported,
                    },
                  ]}
                  style={{ flex: 1 }}
                />
                {(!cudaUnsupported || cudaStatus?.isInstalled) && (
                  <div
                    style={{
                      marginTop: '6px',
                      fontSize: '0.75rem',
                      color: 'var(--color-text-muted)',
                    }}
                  >
                    {cudaStatusLoading
                      ? t('settings.cuda_addon_checking', {
                          defaultValue: 'Checking CUDA addon...',
                        })
                      : t('settings.cuda_addon_version_status', {
                          installedVersion:
                            cudaStatus?.version ?? t('settings.cuda_addon_status_not_installed'),
                          requiredVersion: cudaStatus?.requiredVersion ?? '—',
                          defaultValue:
                            'Installed: ' +
                            (cudaStatus?.version ?? 'Not installed') +
                            ' · Required: ' +
                            (cudaStatus?.requiredVersion ?? '—'),
                        })}
                    {cudaStatusError && !cudaUnsupported && (
                      <Tooltip content={cudaStatusError} placement="top" multiline>
                        <span style={{ display: 'block', color: 'var(--color-warning)' }}>
                          {t('settings.cuda_addon_update_unavailable', {
                            defaultValue: 'Unable to check compatible addon version.',
                          })}
                        </span>
                      </Tooltip>
                    )}
                  </div>
                )}
                {cudaStatus?.updateAvailable && cudaStatus.downloadUrl && !cudaUnsupported && (
                  <Button
                    tier="secondary"
                    style={{ marginTop: '6px' }}
                    loading={cudaDownloading}
                    disabled={cudaDownloading}
                    onClick={async () => {
                      try {
                        await installCudaAddon(cudaStatus, gpuAcceleration === 'cuda');
                      } catch (error) {
                        useDialogStore.getState().alert(String(error), {
                          title: t('settings.cuda_addon_update_title'),
                          variant: 'error',
                        });
                      }
                    }}
                  >
                    {t(
                      cudaStatus.isInstalled
                        ? 'settings.cuda_addon_update_action'
                        : 'common.download',
                      {
                        defaultValue: cudaStatus.isInstalled ? 'Update' : 'Download',
                      }
                    )}
                  </Button>
                )}
                {cudaStatus?.isInstalled && (
                  <Button
                    tier="secondary"
                    style={{ marginTop: '6px' }}
                    disabled={cudaDownloading}
                    onClick={async () => {
                      const confirmed = await useDialogStore.getState().confirm(
                        t('settings.cuda_addon_uninstall_confirm', {
                          defaultValue:
                            'Remove the installed CUDA runtime addon and revert GPU mode to Auto if CUDA is selected?',
                        }),
                        {
                          title: t('settings.cuda_addon_uninstall_title', {
                            defaultValue: 'Uninstall CUDA Addon',
                          }),
                          confirmLabel: t('common.delete', { defaultValue: 'Delete' }),
                        }
                      );
                      if (!confirmed) return;
                      try {
                        const result = await cudaAddonService.uninstall();
                        if (gpuAcceleration === 'cuda') {
                          updateConfig({ gpuAcceleration: 'auto' });
                        }
                        await refreshCudaStatus();
                        useDialogStore.getState().alert(
                          result.restartRequired
                            ? t('settings.cuda_addon_uninstall_restart', {
                                defaultValue:
                                  'CUDA addon deactivated. Some runtime files are still in use and will finish cleaning up after you restart Sona.',
                              })
                            : t('settings.cuda_addon_uninstall_success', {
                                defaultValue: 'CUDA runtime addon removed.',
                              }),
                          {
                            title: t('settings.cuda_addon_uninstall_title', {
                              defaultValue: 'Uninstall CUDA Addon',
                            }),
                            variant: 'info',
                          }
                        );
                      } catch (error) {
                        useDialogStore.getState().alert(String(error), {
                          title: t('settings.cuda_addon_uninstall_title', {
                            defaultValue: 'Uninstall CUDA Addon',
                          }),
                          variant: 'error',
                        });
                      }
                    }}
                  >
                    {t('settings.cuda_addon_uninstall_action', {
                      defaultValue: 'Remove CUDA',
                    })}
                  </Button>
                )}
                {cudaDownloading && (
                  <div
                    style={{
                      marginTop: '6px',
                      fontSize: '0.75rem',
                      color: 'var(--color-text-muted)',
                      width: '220px',
                    }}
                  >
                    {t('settings.cuda_addon_downloading', {
                      percent: cudaProgress,
                      defaultValue: `Downloading (${cudaProgress}%)...`,
                    })}
                    <div
                      style={{
                        width: '100%',
                        height: '4px',
                        background: 'var(--border)',
                        borderRadius: '2px',
                        marginTop: '4px',
                        overflow: 'hidden',
                      }}
                    >
                      <div
                        style={{
                          width: `${cudaProgress}%`,
                          height: '100%',
                          background: 'var(--color-primary)',
                          transition: 'width 0.2s ease',
                        }}
                      />
                    </div>
                  </div>
                )}
              </div>
            );
          })()}
        </SettingsItem>

        <SettingsItem
          id="settings-models-local-pool-management"
          title={t('settings.llm.local_model_pool_title', {
            defaultValue: 'Local Model & Memory Management',
          })}
          hint={localModelPoolSummary}
        >
          <Button tier="secondary" onClick={() => setIsMemoryModalOpen(true)}>
            {t('settings.llm.manage_local_model_memory', {
              defaultValue: 'Manage VRAM & Models',
            })}
          </Button>
        </SettingsItem>
      </SettingsSection>

      {isMemoryModalOpen && (
        <LocalModelMemoryModal
          isOpen={isMemoryModalOpen}
          onClose={() => setIsMemoryModalOpen(false)}
        />
      )}

      <div style={{ display: 'flex', justifyContent: 'flex-start', marginTop: '8px' }}>
        <Button
          tier="secondary"
          leftIcon={<RestoreIcon />}
          onClick={restoreDefaultModelSettings}
          disabled={localModelActionsDisabled}
          aria-label={t('settings.restore_defaults')}
        >
          {t('settings.restore_defaults')}
        </Button>
      </div>
    </SettingsTabContainer>
  );
}
