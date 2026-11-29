import { AlignLeft, Cpu, Globe, Plus, RefreshCw, Settings2, Sparkles } from 'lucide-react';
import type React from 'react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { formatModelFamily } from '../../services/diagnostics/metricsBuilders';
import {
  createProviderSetting,
  getProviderDefinition,
  listProviderDefinitions,
} from '../../services/llm/providers';
import {
  addCustomProvider,
  buildLlmConfigPatch,
  getFeatureModelEntry,
  removeCustomProvider,
  setActiveProvider,
  updateCustomProvider,
  updateProviderSetting,
} from '../../services/llm/state';
import { getModelMemorySnapshot } from '../../services/tauri/app';
import { purgeLocalModelCache } from '../../services/tauri/llm';
import { useLlmAssistantConfig, useSetConfig } from '../../stores/configStore';
import type { LlmAssistantConfig } from '../../types/config';
import type { ModelMemoryPurgeResult, ModelMemorySnapshot } from '../../types/runtime';
import type {
  CustomLlmProviderStrategy,
  LlmFeature,
  LlmProvider,
  LlmProviderSetting,
} from '../../types/transcript';
import { logger } from '../../utils/logger';
import { Dropdown } from '../Dropdown';
import { RobotIcon } from '../Icons';
import { ProviderLogo } from '../icons/ProviderLogos';
import { Modal } from '../Modal';
import { Switch } from '../Switch';
import { Button } from '../ui/Button';
import { SearchInput } from '../ui/SearchInput';
import { FeatureCard } from './llm/FeatureCard';
import {
  getCurrentLlmSettings,
  getCurrentLlmState,
  isProviderConfiguredForConfig,
} from './llm/helpers';
import { LocalProviderAccordionItem } from './llm/LocalProviderAccordionItem';
import { ProviderAccordionItem } from './llm/ProviderAccordionItem';
import {
  ScenarioCardTabs,
  SettingsItem,
  SettingsPageHeader,
  SettingsSection,
  SettingsTabContainer,
} from './SettingsLayout';
import './SettingsLLMServiceTab.css';

const CUSTOM_PROVIDER_MODES: Array<{
  strategy: CustomLlmProviderStrategy;
  labelKey: string;
  defaultLabel: string;
  providerLogo: string;
  endpointHint: string;
}> = [
  {
    strategy: 'openai_compatible',
    labelKey: 'settings.llm.api_mode_openai_compatible',
    defaultLabel: 'OpenAI API compatible',
    providerLogo: 'open_ai',
    endpointHint: '/v1/chat/completions',
  },
  {
    strategy: 'openai_responses',
    labelKey: 'settings.llm.api_mode_openai_responses',
    defaultLabel: 'OpenAI Responses API compatible',
    providerLogo: 'open_ai_responses',
    endpointHint: '/v1/responses',
  },
  {
    strategy: 'anthropic',
    labelKey: 'settings.llm.api_mode_claude',
    defaultLabel: 'Claude API compatible',
    providerLogo: 'anthropic',
    endpointHint: '/v1/messages',
  },
  {
    strategy: 'gemini',
    labelKey: 'settings.llm.api_mode_gemini',
    defaultLabel: 'Google Gemini API compatible',
    providerLogo: 'gemini',
    endpointHint: 'v1beta/models',
  },
];

function formatOptionalMb(value: number | null | undefined, withUnit = true): string {
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    return '—';
  }
  return withUnit ? `${value.toFixed(1)} MB` : value.toFixed(1);
}

interface SettingsLLMServiceTabProps {
  isActive?: boolean;
  onOpenProviderDetails?: (provider: LlmProvider) => void;
}

export function SettingsLLMServiceTab({
  isActive = true,
  onOpenProviderDetails,
}: SettingsLLMServiceTabProps): React.JSX.Element {
  const { t } = useTranslation();
  const config = useLlmAssistantConfig();
  const updateConfig = useSetConfig();
  const [expandedProvider, setExpandedProvider] = useState<LlmProvider | null>(null);
  const [isAddProviderOpen, setIsAddProviderOpen] = useState(false);
  const [providerToAdd, setProviderToAdd] = useState<LlmProvider | null>(null);
  const [activeFeature, setActiveFeature] = useState<LlmFeature>('polish');
  const [editingProvider, setEditingProvider] = useState<LlmProvider | null>(null);
  const [editProviderName, setEditProviderName] = useState('');
  const [editProviderStrategy, setEditProviderStrategy] =
    useState<CustomLlmProviderStrategy>('openai_compatible');
  const [setupApiHost, setSetupApiHost] = useState('');
  const [setupApiKey, setSetupApiKey] = useState('');
  const [setupAppId, setSetupAppId] = useState('');
  const [setupApiRegion, setSetupApiRegion] = useState('');
  const [customProviderName, setCustomProviderName] = useState('');
  const [customProviderStrategy, setCustomProviderStrategy] =
    useState<CustomLlmProviderStrategy>('openai_compatible');
  const [providerSearch, setProviderSearch] = useState('');
  const searchInputRef = useRef<HTMLInputElement>(null);
  const editNameInputRef = useRef<HTMLInputElement>(null);
  const handleCloseAddProvider = useCallback(() => {
    setIsAddProviderOpen(false);
    setProviderToAdd(null);
    setSetupAppId('');
    setSetupApiRegion('');
    setCustomProviderName('');
    setProviderSearch('');
  }, []);

  const handleCloseEditProvider = useCallback(() => {
    setEditingProvider(null);
  }, []);

  const applyLlmSettings = useCallback(
    (nextLlmSettings: LlmAssistantConfig['llmSettings']) => {
      if (!nextLlmSettings) return;
      updateConfig(buildLlmConfigPatch(nextLlmSettings));
    },
    [updateConfig]
  );

  const applyProviderUpdates = useCallback(
    (provider: LlmProvider, updates: Partial<LlmProviderSetting>) => {
      const currentLlmState = getCurrentLlmState(config);
      const nextLlmSettings = updateProviderSetting(currentLlmState.llmSettings, provider, updates);
      updateConfig(buildLlmConfigPatch(nextLlmSettings));
    },
    [config, updateConfig]
  );

  const currentLlmState = getCurrentLlmSettings(config);
  const selectedProviderDefinition = providerToAdd
    ? getProviderDefinition(providerToAdd, currentLlmState.customProviders)
    : null;
  const providerDefinitions = useMemo(
    () => listProviderDefinitions(currentLlmState.customProviders),
    [currentLlmState.customProviders]
  );
  const orderedProviderDefinitions = useMemo(
    () =>
      [...providerDefinitions].sort((a, b) => {
        if (a.id === 'local') return -1;
        if (b.id === 'local') return 1;
        const aIsCustom = a.id.startsWith('custom-');
        const bIsCustom = b.id.startsWith('custom-');
        if (aIsCustom && !bIsCustom) return 1;
        if (!aIsCustom && bIsCustom) return -1;
        return 0;
      }),
    [providerDefinitions]
  );
  const configuredProviderDefinitions = useMemo(
    () =>
      orderedProviderDefinitions.filter(
        (def) =>
          def.id !== 'google_translate_free' &&
          (def.id === 'local' ||
            isProviderConfiguredForConfig(config, def.id, currentLlmState.providers[def.id]))
      ),
    [config, currentLlmState.providers, orderedProviderDefinitions]
  );
  const availableProviderDefinitions = useMemo(
    () =>
      orderedProviderDefinitions.filter(
        (def) =>
          def.id !== 'local' &&
          !isProviderConfiguredForConfig(config, def.id, currentLlmState.providers[def.id])
      ),
    [config, currentLlmState.providers, orderedProviderDefinitions]
  );
  const polishModel = getFeatureModelEntry(config, 'polish');
  const translationModel = getFeatureModelEntry(config, 'translation');
  const summaryModel = getFeatureModelEntry(config, 'summary');

  const effectiveExpandedProvider = expandedProvider;

  const openAddProvider = () => {
    setProviderToAdd(null);
    setSetupApiHost('');
    setSetupApiKey('');
    setSetupAppId('');
    setSetupApiRegion('');
    setCustomProviderName('');
    setProviderSearch('');
    setIsAddProviderOpen(true);
  };

  const selectProviderToAdd = (provider: LlmProvider) => {
    const setting =
      currentLlmState.providers[provider] ??
      createProviderSetting(provider, currentLlmState.customProviders);
    setProviderToAdd(provider);
    setSetupApiHost(setting.apiHost);
    setSetupApiKey(setting.apiKey);
    setSetupAppId(setting.appId ?? '');
    setSetupApiRegion(setting.apiRegion ?? '');
  };

  const handleAddProvider = () => {
    if (!providerToAdd) return;
    const seeded = setActiveProvider(currentLlmState, providerToAdd);
    const effectiveHost =
      selectedProviderDefinition?.editableApiHost === false
        ? selectedProviderDefinition.defaultApiHost
        : setupApiHost.trim() || selectedProviderDefinition?.defaultApiHost || '';
    const nextLlmSettings = updateProviderSetting(seeded, providerToAdd, {
      apiHost: effectiveHost,
      apiKey: setupApiKey.trim(),
      ...(selectedProviderDefinition?.requiresAppId ? { appId: setupAppId.trim() } : {}),
      ...(selectedProviderDefinition?.supportsRegion ? { apiRegion: setupApiRegion.trim() } : {}),
    });
    updateConfig(buildLlmConfigPatch(nextLlmSettings));
    setExpandedProvider(providerToAdd);
    setIsAddProviderOpen(false);
    setProviderToAdd(null);
    setSetupAppId('');
    setSetupApiRegion('');
    setProviderSearch('');
  };

  const openEditProvider = (provider: LlmProvider) => {
    const custom = currentLlmState.customProviders?.[provider as `custom-${string}`];
    if (!custom) return;
    setEditingProvider(provider);
    setEditProviderName(custom.name);
    setEditProviderStrategy(custom.strategy);
  };

  const handleSaveProviderEdit = () => {
    if (!editingProvider || !editProviderName.trim()) return;
    const nextLlmSettings = updateCustomProvider(currentLlmState, editingProvider, {
      name: editProviderName.trim(),
      strategy: editProviderStrategy,
    });
    updateConfig(buildLlmConfigPatch(nextLlmSettings));
    setEditingProvider(null);
  };

  const handleDeleteProvider = (provider: LlmProvider) => {
    if (
      !window.confirm(
        t('settings.llm.delete_provider_confirm', {
          defaultValue: 'Delete this provider and its saved models?',
        })
      )
    )
      return;
    const nextLlmSettings = removeCustomProvider(currentLlmState, provider);
    updateConfig(buildLlmConfigPatch(nextLlmSettings));
    setExpandedProvider(null);
  };

  const handleAddCustomProvider = () => {
    const name = customProviderName.trim();
    if (!name) {
      return;
    }

    const nextLlmSettings = addCustomProvider(currentLlmState, {
      name,
      strategy: customProviderStrategy,
    });
    updateConfig(buildLlmConfigPatch(nextLlmSettings));
    const setting =
      nextLlmSettings.providers[nextLlmSettings.activeProvider] ??
      createProviderSetting(nextLlmSettings.activeProvider, nextLlmSettings.customProviders);
    setProviderToAdd(nextLlmSettings.activeProvider);
    setSetupApiHost(setting.apiHost);
    setSetupApiKey(setting.apiKey);
    setSetupAppId('');
    setSetupApiRegion('');
    setCustomProviderName('');
    setCustomProviderStrategy('openai_compatible');
  };

  const [isPurging, setIsPurging] = useState(false);
  const [purgeSuccess, setPurgeSuccess] = useState(false);
  const [memorySnapshot, setMemorySnapshot] = useState<ModelMemorySnapshot | null>(null);
  const [isLoadingMemory, setIsLoadingMemory] = useState(false);
  const [purgeResult, setPurgeResult] = useState<ModelMemoryPurgeResult | null>(null);
  const purgeSuccessTimerRef = useRef<number | null>(null);
  const memoryRequestIdRef = useRef(0);
  const isMountedRef = useRef(true);

  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
      memoryRequestIdRef.current += 1;
      if (purgeSuccessTimerRef.current !== null) {
        window.clearTimeout(purgeSuccessTimerRef.current);
      }
    };
  }, []);

  const refreshMemorySnapshot = useCallback(async () => {
    const requestId = ++memoryRequestIdRef.current;
    try {
      setIsLoadingMemory(true);
      const snapshot = await getModelMemorySnapshot();
      if (!isMountedRef.current || requestId !== memoryRequestIdRef.current) {
        return;
      }
      setMemorySnapshot(snapshot);
    } catch (err) {
      if (isMountedRef.current && requestId === memoryRequestIdRef.current) {
        logger.debug('Failed to sample model memory snapshot:', err);
      }
    } finally {
      if (isMountedRef.current && requestId === memoryRequestIdRef.current) {
        setIsLoadingMemory(false);
      }
    }
  }, []);

  useEffect(() => {
    if (!isActive) {
      memoryRequestIdRef.current += 1;
      return;
    }
    void refreshMemorySnapshot();
  }, [isActive, refreshMemorySnapshot]);

  const handlePurgeCache = useCallback(async () => {
    try {
      setIsPurging(true);
      const result = await purgeLocalModelCache();
      if (!isMountedRef.current) {
        return;
      }
      memoryRequestIdRef.current += 1;
      setPurgeResult(result);
      if (result?.snapshot) {
        setMemorySnapshot(result.snapshot);
      }
      setPurgeSuccess(true);
      if (purgeSuccessTimerRef.current !== null) {
        window.clearTimeout(purgeSuccessTimerRef.current);
      }
      purgeSuccessTimerRef.current = window.setTimeout(() => setPurgeSuccess(false), 2000);
    } catch (err) {
      logger.error('Failed to purge local model cache:', err);
    } finally {
      if (isMountedRef.current) {
        setIsPurging(false);
      }
    }
  }, []);

  return (
    <SettingsTabContainer id="settings-panel-llm_service" ariaLabelledby="settings-tab-llm_service">
      <SettingsPageHeader
        icon={<RobotIcon width={28} height={28} />}
        title={t('settings.llm.title')}
        description={t('settings.llm.description', {
          defaultValue:
            'Configure LLM providers and models used for polishing, translating, and summarizing transcripts.',
        })}
      />

      <SettingsSection
        id="settings-llm-models-config"
        title={t('settings.llm.feature_models')}
        description={t('settings.llm.feature_models_runtime_hint')}
        icon={<Settings2 size={20} />}
      >
        <ScenarioCardTabs<LlmFeature>
          className="llm-feature-tabs"
          ariaLabel={t('settings.llm.feature_models')}
          activeTab={activeFeature}
          onChange={setActiveFeature}
          idPrefix="settings-llm-feature-tab"
          getPanelId={() => 'settings-llm-feature-panel'}
          items={[
            {
              value: 'polish',
              label: t('settings.llm.polish_model'),
              description: t('settings.llm.polish_model_description', {
                defaultValue: 'Improve wording and readability',
              }),
              icon: <Sparkles size={18} />,
            },
            {
              value: 'translation',
              label: t('settings.llm.translation_model'),
              description: t('settings.llm.translation_model_description', {
                defaultValue: 'Translate transcript text between languages',
              }),
              icon: <Globe size={18} />,
            },
            {
              value: 'summary',
              label: t('settings.llm.summary_model'),
              description: t('settings.llm.summary_model_description', {
                defaultValue: 'Create concise summaries from transcripts',
              }),
              icon: <AlignLeft size={18} />,
            },
          ]}
        />
        <div
          id="settings-llm-feature-panel"
          className="llm-feature-panel"
          role="tabpanel"
          aria-labelledby={`settings-llm-feature-tab-${activeFeature}`}
        >
          {activeFeature === 'polish' && (
            <FeatureCard
              key={`polish:${polishModel?.provider ?? 'open_ai'}:${polishModel?.model ?? ''}`}
              stepNumber={1}
              featureId="polish"
              title={t('settings.llm.polish_model')}
              icon={<Sparkles size={20} />}
              config={config}
              applyLlmSettings={applyLlmSettings}
              t={t}
              isActive={isActive}
              showHeaderTitle={false}
            />
          )}
          {activeFeature === 'translation' && (
            <FeatureCard
              key={`translation:${translationModel?.provider ?? 'open_ai'}:${translationModel?.model ?? ''}`}
              stepNumber={2}
              featureId="translation"
              title={t('settings.llm.translation_model')}
              icon={<Globe size={20} />}
              config={config}
              applyLlmSettings={applyLlmSettings}
              t={t}
              isActive={isActive}
              showHeaderTitle={false}
            />
          )}
          {activeFeature === 'summary' && (
            <FeatureCard
              key={`summary:${summaryModel?.provider ?? 'open_ai'}:${summaryModel?.model ?? ''}`}
              stepNumber={3}
              featureId="summary"
              title={t('settings.llm.summary_model')}
              icon={<AlignLeft size={20} />}
              config={config}
              applyLlmSettings={applyLlmSettings}
              t={t}
              isActive={isActive}
              showHeaderTitle={false}
            />
          )}
        </div>
      </SettingsSection>

      <SettingsSection
        id="settings-llm-provider-list"
        title={t('settings.llm.credentials_section')}
        description={t('settings.llm.credentials_hint')}
        icon={<Settings2 size={20} />}
        contentClassName="accordion-container"
      >
        {configuredProviderDefinitions.map((def) =>
          def.id === 'local' ? (
            <LocalProviderAccordionItem
              key={def.id}
              config={config}
              isOpen={effectiveExpandedProvider === def.id}
              onToggle={() =>
                setExpandedProvider(effectiveExpandedProvider === def.id ? null : def.id)
              }
              applyLlmSettings={applyLlmSettings}
              t={t}
            />
          ) : (
            <ProviderAccordionItem
              key={def.id}
              provider={def.id}
              config={config}
              isOpen={effectiveExpandedProvider === def.id}
              onToggle={() =>
                setExpandedProvider(effectiveExpandedProvider === def.id ? null : def.id)
              }
              applyProviderUpdates={(updates) => applyProviderUpdates(def.id, updates)}
              onOpenDetails={
                onOpenProviderDetails ? () => onOpenProviderDetails(def.id) : undefined
              }
              onEdit={def.id.startsWith('custom-') ? () => openEditProvider(def.id) : undefined}
              onDelete={
                def.id.startsWith('custom-') ? () => handleDeleteProvider(def.id) : undefined
              }
              t={t}
            />
          )
        )}
        {configuredProviderDefinitions.length === 0 && (
          <div className="settings-model-empty provider-empty-state">
            {t('settings.llm.no_configured_providers', {
              defaultValue: 'No providers configured yet.',
            })}
          </div>
        )}
        <div id="settings-llm-custom-provider" className="custom-provider-actions">
          <Button tier="secondary" leftIcon={<Plus size={16} />} onClick={openAddProvider}>
            {t('settings.llm.add_custom_provider')}
          </Button>
        </div>
      </SettingsSection>

      <SettingsSection>
        <SettingsItem
          title={t('settings.llm.timeout_label', { defaultValue: 'Request Timeout (s)' })}
          hint={t('settings.llm.timeout_hint', {
            defaultValue:
              'Maximum time allowed for an LLM request to complete, in seconds. Default is 180.',
          })}
        >
          <input
            type="number"
            className="input-text"
            value={config.llmRequestTimeoutSeconds ?? 180}
            onChange={(e) =>
              updateConfig({ llmRequestTimeoutSeconds: parseInt(e.target.value, 10) || 180 })
            }
            min={1}
            max={3600}
            style={{ width: '120px' }}
          />
        </SettingsItem>
      </SettingsSection>

      <SettingsSection
        id="settings-llm-local-pool-management"
        title={t('settings.llm.local_model_pool_title', {
          defaultValue: 'Local Model & Memory Management',
        })}
        description={t('settings.llm.local_model_pool_description', {
          defaultValue:
            'Configure VRAM cache release strategies for local LLM and translation models.',
        })}
        icon={<Cpu size={20} />}
      >
        <SettingsItem
          title={t('settings.llm.vram_release_mode_title', {
            defaultValue: 'VRAM Release Mode',
          })}
          hint={t('settings.llm.vram_release_mode_hint', {
            defaultValue:
              'Configure how idle local models are released from GPU memory when not in use.',
          })}
        >
          <div style={{ width: '280px', maxWidth: '100%' }}>
            <Dropdown
              value={config.localModelReleaseMode || 'standard'}
              onChange={(val) =>
                updateConfig({
                  localModelReleaseMode: val as 'immediate' | 'standard' | 'never',
                })
              }
              options={[
                {
                  value: 'immediate',
                  label: t('settings.llm.release_mode_immediate', {
                    defaultValue: 'Immediate (Release when task ends)',
                  }),
                },
                {
                  value: 'standard',
                  label: t('settings.llm.release_mode_standard', {
                    defaultValue: 'Standard (5-min Idle TTL)',
                  }),
                },
                {
                  value: 'never',
                  label: t('settings.llm.release_mode_never', {
                    defaultValue: 'Never (Keep in memory)',
                  }),
                },
              ]}
            />
          </div>
        </SettingsItem>

        <SettingsItem
          title={t('settings.llm.game_mode_title', {
            defaultValue: 'Game Mode (Auto Release)',
          })}
          hint={t('settings.llm.game_mode_hint', {
            defaultValue:
              'Automatically release all inactive local models from VRAM when specified games or applications are running in the foreground and no transcription tasks are active.',
          })}
        >
          <Switch
            checked={config.gameModeEnabled ?? false}
            onChange={(checked) => updateConfig({ gameModeEnabled: checked })}
          />
        </SettingsItem>

        {config.gameModeEnabled && (
          <SettingsItem
            title={t('settings.llm.game_mode_processes_title', {
              defaultValue: 'Game Process Names',
            })}
            hint={t('settings.llm.game_mode_processes_hint', {
              defaultValue:
                'Comma- or newline-separated executable process names (e.g. eldenring.exe, cs2.exe, cyberpunk2077.exe).',
            })}
          >
            <div style={{ width: '100%', maxWidth: '420px' }}>
              <textarea
                className="input"
                style={{
                  width: '100%',
                  minHeight: '80px',
                  resize: 'vertical',
                  fontSize: '13px',
                  lineHeight: '1.4',
                  fontFamily: 'monospace',
                }}
                value={config.gameModeProcessList ?? ''}
                placeholder="eldenring.exe, cs2.exe, cyberpunk2077.exe"
                onChange={(e) => updateConfig({ gameModeProcessList: e.target.value })}
              />
            </div>
          </SettingsItem>
        )}

        <SettingsItem
          title={t('settings.llm.purge_vram_title', {
            defaultValue: 'Purge Idle Model Cache',
          })}
          hint={t('settings.llm.purge_vram_hint', {
            defaultValue:
              'Manually evict all currently inactive local models from memory and GPU VRAM.',
          })}
        >
          <Button
            tier="secondary"
            loading={isPurging}
            feedback={purgeSuccess ? 'success' : 'idle'}
            onClick={handlePurgeCache}
          >
            {isPurging
              ? t('settings.llm.purging', { defaultValue: 'Purging...' })
              : purgeSuccess
                ? t('settings.llm.purged_success', { defaultValue: 'Released!' })
                : t('settings.llm.purge_now', { defaultValue: 'Purge Now' })}
          </Button>
        </SettingsItem>

        <SettingsItem
          title={t('settings.llm.memory_snapshot_title', {
            defaultValue: 'Resident Models & Memory Snapshot',
          })}
          hint={t('settings.llm.memory_snapshot_hint', {
            defaultValue:
              'On-demand host RAM and GPU VRAM snapshot (excludes separate WebView subprocesses). Purge only evicts idle LLM/NMT pool models.',
          })}
        >
          <div style={{ width: '100%', display: 'flex', flexDirection: 'column', gap: '10px' }}>
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: '8px',
                flexWrap: 'wrap',
              }}
            >
              <div
                style={{
                  fontSize: '12.5px',
                  color: 'var(--color-text-secondary)',
                  display: 'flex',
                  gap: '12px',
                  flexWrap: 'wrap',
                }}
              >
                <span>
                  {t('settings.llm.memory_ram_label', { defaultValue: 'Working Set' })}:{' '}
                  <strong>{formatOptionalMb(memorySnapshot?.process?.residentWorkingSetMb)}</strong>
                </span>
                {typeof memorySnapshot?.process?.privateCommitMb === 'number' &&
                  Number.isFinite(memorySnapshot.process.privateCommitMb) && (
                    <span>
                      {t('settings.llm.memory_private_label', { defaultValue: 'Private Commit' })}:{' '}
                      <strong>{formatOptionalMb(memorySnapshot.process.privateCommitMb)}</strong>
                    </span>
                  )}
                <span>
                  {t('settings.llm.memory_vram_label', { defaultValue: 'Process VRAM' })}:{' '}
                  <strong>
                    {typeof memorySnapshot?.process?.processVramMb === 'number' &&
                    Number.isFinite(memorySnapshot.process.processVramMb)
                      ? formatOptionalMb(memorySnapshot.process.processVramMb)
                      : memorySnapshot?.process?.vramSource === 'unified_memory'
                        ? t('settings.diagnostics.metric_unified_memory', {
                            defaultValue: 'Unified Memory',
                          })
                        : '—'}
                  </strong>
                </span>
              </div>
              <Button
                tier="ghost"
                size="sm"
                loading={isLoadingMemory}
                onClick={() => void refreshMemorySnapshot()}
              >
                <RefreshCw size={14} />
                {t('settings.llm.memory_refresh', { defaultValue: 'Refresh' })}
              </Button>
            </div>

            {purgeResult && (
              <div
                style={{
                  fontSize: '12px',
                  padding: '8px 10px',
                  borderRadius: 'var(--radius-sm)',
                  border: '1px solid var(--color-border-subtle)',
                  background: 'var(--color-bg-subtle)',
                  color: 'var(--color-text-secondary)',
                }}
              >
                <div style={{ fontWeight: 600, color: 'var(--color-text-primary)' }}>
                  {purgeResult.evictedModelCount > 0
                    ? t('settings.llm.purge_summary_evicted', {
                        count: purgeResult.evictedModelCount,
                        ram: formatOptionalMb(purgeResult.estimatedFreedRamMb),
                        vram: formatOptionalMb(purgeResult.estimatedFreedVramMb),
                        defaultValue:
                          'Unloaded {{count}} idle LLM/NMT model(s) (est. RAM {{ram}} / VRAM {{vram}}).',
                      })
                    : t('settings.llm.purge_summary_none', {
                        defaultValue: 'No idle local LLM or NMT models needed eviction.',
                      })}
                </div>
                <div style={{ marginTop: '2px' }}>
                  {Number.isFinite(purgeResult.before?.processVramMb) ||
                  Number.isFinite(purgeResult.after?.processVramMb)
                    ? t('settings.llm.purge_os_delta_note', {
                        wsBefore: formatOptionalMb(purgeResult.before?.residentWorkingSetMb, false),
                        wsAfter: formatOptionalMb(purgeResult.after?.residentWorkingSetMb, false),
                        vramBefore: formatOptionalMb(purgeResult.before?.processVramMb, false),
                        vramAfter: formatOptionalMb(purgeResult.after?.processVramMb, false),
                        defaultValue:
                          'OS observation: Working Set {{wsBefore}} → {{wsAfter}} MB, VRAM {{vramBefore}} → {{vramAfter}} MB (allocators may return arenas lazily).',
                      })
                    : t('settings.llm.purge_os_delta_ram_note', {
                        wsBefore: formatOptionalMb(purgeResult.before?.residentWorkingSetMb, false),
                        wsAfter: formatOptionalMb(purgeResult.after?.residentWorkingSetMb, false),
                        defaultValue:
                          'OS observation: Working Set {{wsBefore}} → {{wsAfter}} MB (allocators may return arenas lazily).',
                      })}
                </div>
              </div>
            )}

            {(memorySnapshot?.loadedModels?.length ?? 0) > 0 ? (
              <div style={{ display: 'flex', flexDirection: 'column', gap: '6px' }}>
                {(memorySnapshot?.loadedModels ?? []).map((entry) => {
                  const entryRamMb = entry.estimatedRamMb ?? entry.ramDeltaMb;
                  const entryVramMb = entry.estimatedVramMb ?? entry.vramDeltaMb;
                  return (
                    <div
                      key={entry.id}
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        gap: '8px',
                        padding: '7px 10px',
                        borderRadius: 'var(--radius-sm)',
                        border: '1px solid var(--color-border-subtle)',
                        background: 'var(--color-bg-subtle)',
                        fontSize: '12px',
                      }}
                    >
                      <div style={{ minWidth: 0 }}>
                        <div
                          style={{
                            fontWeight: 600,
                            color: 'var(--color-text-primary)',
                            overflow: 'hidden',
                            textOverflow: 'ellipsis',
                            whiteSpace: 'nowrap',
                          }}
                        >
                          {entry.displayName}
                        </div>
                        <div style={{ color: 'var(--color-text-tertiary)' }}>
                          {formatModelFamily(t, entry.family)} · {entry.executionProvider} ·{' '}
                          {entry.activeLeases > 0
                            ? t('settings.llm.memory_lease_active', {
                                count: entry.activeLeases,
                                defaultValue: 'In use ({{count}})',
                              })
                            : t('settings.llm.memory_lease_idle', { defaultValue: 'Idle' })}
                        </div>
                      </div>
                      <div
                        style={{
                          textAlign: 'right',
                          whiteSpace: 'nowrap',
                          fontVariantNumeric: 'tabular-nums',
                        }}
                      >
                        <div>
                          {t('settings.diagnostics.metric_est_ram', { defaultValue: 'Est. RAM' })}:{' '}
                          {formatOptionalMb(entryRamMb)}
                        </div>
                        {typeof entryVramMb === 'number' &&
                          Number.isFinite(entryVramMb) &&
                          entryVramMb > 0 && (
                            <div style={{ color: 'var(--color-text-secondary)' }}>
                              {t('settings.diagnostics.metric_est_vram', {
                                defaultValue: 'Est. VRAM',
                              })}
                              : {formatOptionalMb(entryVramMb)}
                            </div>
                          )}
                      </div>
                    </div>
                  );
                })}
              </div>
            ) : (
              <div style={{ fontSize: '12px', color: 'var(--color-text-tertiary)' }}>
                {t('settings.llm.memory_no_loaded_models', {
                  defaultValue: 'No tracked local models are currently loaded in memory.',
                })}
              </div>
            )}
          </div>
        </SettingsItem>
      </SettingsSection>

      <Modal
        isOpen={isAddProviderOpen}
        onClose={handleCloseAddProvider}
        title={
          providerToAdd
            ? t('settings.llm.configure_provider', { defaultValue: 'Configure provider' })
            : t('settings.llm.add_custom_provider')
        }
        size="lg"
        autoFocus={!providerToAdd}
        initialFocusRef={searchInputRef}
        className="add-provider-modal"
        footer={
          <>
            <Button
              tier="secondary"
              onClick={() => (providerToAdd ? setProviderToAdd(null) : handleCloseAddProvider())}
            >
              {providerToAdd
                ? t('common.back', { defaultValue: 'Back' })
                : t('settings.llm.add_custom_provider_cancel')}
            </Button>
            <Button
              tier="primary"
              onClick={() => (providerToAdd ? handleAddProvider() : handleAddCustomProvider())}
              disabled={
                providerToAdd
                  ? (selectedProviderDefinition?.editableApiHost !== false &&
                      !setupApiHost.trim() &&
                      !selectedProviderDefinition?.defaultApiHost) ||
                    (selectedProviderDefinition?.requiresAppId && !setupAppId.trim()) ||
                    (selectedProviderDefinition?.requiresApiKey && !setupApiKey.trim())
                  : !customProviderName.trim()
              }
            >
              {providerToAdd
                ? t('settings.llm.save_provider', { defaultValue: 'Save provider' })
                : t('settings.llm.add_custom_provider_confirm')}
            </Button>
          </>
        }
      >
        {!providerToAdd ? (
          <>
            <div className="add-provider-search">
              <SearchInput
                ref={searchInputRef}
                size="sm"
                aria-label={t('settings.llm.search_providers', {
                  defaultValue: 'Search providers…',
                })}
                type="text"
                value={providerSearch}
                onValueChange={setProviderSearch}
                placeholder={t('settings.llm.search_providers', {
                  defaultValue: 'Search providers…',
                })}
                onClear={() => setProviderSearch('')}
                clearLabel={t('common.clear_search', { defaultValue: 'Clear search' })}
              />
            </div>
            {(() => {
              const query = providerSearch.trim().toLowerCase();
              const filteredCategories = (['llm', 'translation'] as const).map((category) => {
                const providers = availableProviderDefinitions
                  .filter((def) =>
                    category === 'translation'
                      ? def.category === 'translation'
                      : def.category !== 'translation'
                  )
                  .filter((def) => {
                    if (!query) return true;
                    const label = t(def.labelKey, { defaultValue: def.labelDefault });
                    return (
                      label.toLowerCase().includes(query) ||
                      def.id.toLowerCase().includes(query) ||
                      def.labelDefault.toLowerCase().includes(query)
                    );
                  });
                return { category, providers };
              });

              const totalMatches = filteredCategories.reduce(
                (acc, c) => acc + c.providers.length,
                0
              );

              if (query && totalMatches === 0) {
                return (
                  <div className="provider-picker-empty" role="status" aria-live="polite">
                    {t('common.no_results', { defaultValue: 'No matching providers found' })}
                  </div>
                );
              }

              return filteredCategories.map(({ category, providers }) => {
                if (providers.length === 0) return null;
                return (
                  <div className="provider-picker-group" key={category}>
                    <div className="settings-label">
                      {category === 'llm'
                        ? t('settings.llm.provider_category_llm', { defaultValue: 'LLM' })
                        : t('settings.llm.provider_category_translation', {
                            defaultValue: 'Translation model / API',
                          })}
                    </div>
                    <div className="provider-picker-grid">
                      {providers.map((def) => {
                        const label = t(def.labelKey, { defaultValue: def.labelDefault });
                        return (
                          <button
                            key={def.id}
                            type="button"
                            className="provider-picker-option"
                            onClick={() => selectProviderToAdd(def.id)}
                          >
                            <ProviderLogo
                              provider={def.id}
                              label={label}
                              size={28}
                              aria-hidden="true"
                            />
                            <span className="provider-picker-name">{label}</span>
                            <span
                              className={`provider-picker-meta${!def.requiresApiKey ? ' no-key' : ''}`}
                            >
                              {def.requiresApiKey
                                ? t('settings.llm.requires_api_key', { defaultValue: 'API key' })
                                : t('settings.llm.no_api_key_required', {
                                    defaultValue: 'No key required',
                                  })}
                            </span>
                          </button>
                        );
                      })}
                    </div>
                  </div>
                );
              });
            })()}
            <div className="provider-picker-group provider-picker-group-custom">
              <div className="settings-label">
                {t('settings.llm.custom_provider', { defaultValue: 'Custom provider' })}
              </div>
              <input
                id="custom-provider-name"
                aria-label={t('settings.llm.custom_provider_name')}
                className="settings-input"
                type="text"
                value={customProviderName}
                onChange={(event) => setCustomProviderName(event.target.value)}
                placeholder={t('settings.llm.custom_provider_name')}
              />
              <span className="provider-custom-mode-label">
                {t('settings.llm.custom_provider_api_mode', { defaultValue: 'API mode' })}
              </span>
              <div
                className="provider-mode-options"
                role="radiogroup"
                aria-label={t('settings.llm.custom_provider_api_mode', {
                  defaultValue: 'API mode',
                })}
              >
                {CUSTOM_PROVIDER_MODES.map(
                  ({ strategy, labelKey, defaultLabel, providerLogo, endpointHint }) => {
                    const isSelected = customProviderStrategy === strategy;
                    const label = t(labelKey, { defaultValue: defaultLabel });
                    return (
                      <button
                        key={strategy}
                        type="button"
                        className={`provider-mode-option ${isSelected ? 'selected' : ''}`}
                        aria-pressed={isSelected}
                        aria-label={label}
                        onClick={() =>
                          setCustomProviderStrategy(strategy as CustomLlmProviderStrategy)
                        }
                      >
                        <span className="provider-mode-option-icon" aria-hidden="true">
                          <ProviderLogo provider={providerLogo} size={20} alt="" />
                        </span>
                        <span className="provider-mode-option-content" aria-hidden="true">
                          <span className="provider-mode-option-title">{label}</span>
                          <span className="provider-mode-option-endpoint">{endpointHint}</span>
                        </span>
                        <span className="provider-mode-option-radio" aria-hidden="true">
                          <span
                            className={`provider-mode-radio-dot ${isSelected ? 'is-active' : ''}`}
                          />
                        </span>
                      </button>
                    );
                  }
                )}
              </div>
            </div>
          </>
        ) : (
          (() => {
            const selectedProviderLabel = selectedProviderDefinition
              ? t(selectedProviderDefinition.labelKey, {
                  defaultValue: selectedProviderDefinition.labelDefault,
                })
              : providerToAdd;

            return (
              <>
                <div className="add-provider-selected-header">
                  <ProviderLogo
                    provider={providerToAdd}
                    label={selectedProviderLabel}
                    size={24}
                    aria-hidden="true"
                  />
                  <span>{selectedProviderLabel}</span>
                </div>
                {selectedProviderDefinition?.editableApiHost !== false ? (
                  <div className="shared-form-field layout-vertical">
                    <label className="shared-form-field-label" htmlFor="setup-provider-host">
                      {t('settings.llm.base_url')}
                    </label>
                    <input
                      id="setup-provider-host"
                      className="settings-input"
                      value={setupApiHost}
                      placeholder={
                        selectedProviderDefinition?.apiHostPlaceholder ||
                        selectedProviderDefinition?.defaultApiHost ||
                        ''
                      }
                      onChange={(event) => setSetupApiHost(event.target.value)}
                      autoFocus
                    />
                  </div>
                ) : null}
                {selectedProviderDefinition?.requiresAppId && (
                  <div className="shared-form-field layout-vertical">
                    <label className="shared-form-field-label" htmlFor="setup-provider-app-id">
                      {selectedProviderDefinition.appIdLabelKey
                        ? t(selectedProviderDefinition.appIdLabelKey, {
                            defaultValue: selectedProviderDefinition.appIdLabelDefault,
                          })
                        : t('settings.llm.app_id', { defaultValue: 'App ID' })}
                    </label>
                    <input
                      id="setup-provider-app-id"
                      className="settings-input"
                      value={setupAppId}
                      onChange={(event) => setSetupAppId(event.target.value)}
                    />
                  </div>
                )}
                {(selectedProviderDefinition?.requiresApiKey ||
                  (selectedProviderDefinition?.category === 'translation' &&
                    providerToAdd !== 'google_translate_free')) && (
                  <div className="shared-form-field layout-vertical">
                    <label className="shared-form-field-label" htmlFor="setup-provider-key">
                      {selectedProviderDefinition.apiKeyLabelKey
                        ? t(selectedProviderDefinition.apiKeyLabelKey, {
                            defaultValue: selectedProviderDefinition.apiKeyLabelDefault,
                          })
                        : t('settings.llm.api_key')}
                    </label>
                    <input
                      id="setup-provider-key"
                      className="settings-input"
                      type="password"
                      value={setupApiKey}
                      placeholder={
                        selectedProviderDefinition.requiresApiKey
                          ? ''
                          : t('settings.llm.optional_api_key', { defaultValue: 'Optional' })
                      }
                      onChange={(event) => setSetupApiKey(event.target.value)}
                      autoFocus={selectedProviderDefinition?.editableApiHost === false}
                    />
                  </div>
                )}
                {selectedProviderDefinition?.supportsRegion && (
                  <div className="shared-form-field layout-vertical">
                    <label className="shared-form-field-label" htmlFor="setup-provider-region">
                      {selectedProviderDefinition.apiRegionLabelKey
                        ? t(selectedProviderDefinition.apiRegionLabelKey, {
                            defaultValue: selectedProviderDefinition.apiRegionLabelDefault,
                          })
                        : t('settings.llm.api_region', { defaultValue: 'Region (Optional)' })}
                    </label>
                    <input
                      id="setup-provider-region"
                      className="settings-input"
                      value={setupApiRegion}
                      placeholder="eastasia"
                      onChange={(event) => setSetupApiRegion(event.target.value)}
                    />
                  </div>
                )}
              </>
            );
          })()
        )}
      </Modal>

      <Modal
        isOpen={!!editingProvider}
        onClose={handleCloseEditProvider}
        title={t('settings.llm.edit_provider', { defaultValue: 'Edit provider' })}
        size="sm"
        className="edit-provider-modal"
        initialFocusRef={editNameInputRef}
        footer={
          <>
            <Button tier="secondary" onClick={handleCloseEditProvider}>
              {t('common.cancel')}
            </Button>
            <Button
              tier="primary"
              onClick={handleSaveProviderEdit}
              disabled={!editProviderName.trim()}
            >
              {t('common.save')}
            </Button>
          </>
        }
      >
        <div className="shared-form-field layout-vertical">
          <label className="shared-form-field-label" htmlFor="edit-provider-name">
            {t('settings.llm.custom_provider_name')}
          </label>
          <input
            ref={editNameInputRef}
            id="edit-provider-name"
            className="settings-input"
            value={editProviderName}
            onChange={(event) => setEditProviderName(event.target.value)}
            autoFocus
          />
        </div>
        <div className="shared-form-field layout-vertical">
          <span className="shared-form-field-label">
            {t('settings.llm.custom_provider_api_mode')}
          </span>
          <div
            className="provider-mode-options"
            role="radiogroup"
            aria-label={t('settings.llm.custom_provider_api_mode', { defaultValue: 'API mode' })}
          >
            {CUSTOM_PROVIDER_MODES.map(
              ({ strategy, labelKey, defaultLabel, providerLogo, endpointHint }) => {
                const isSelected = editProviderStrategy === strategy;
                const label = t(labelKey, { defaultValue: defaultLabel });
                return (
                  <button
                    key={strategy}
                    type="button"
                    className={`provider-mode-option ${isSelected ? 'selected' : ''}`}
                    aria-pressed={isSelected}
                    aria-label={label}
                    onClick={() => setEditProviderStrategy(strategy as CustomLlmProviderStrategy)}
                  >
                    <span className="provider-mode-option-icon" aria-hidden="true">
                      <ProviderLogo provider={providerLogo} size={20} alt="" />
                    </span>
                    <span className="provider-mode-option-content" aria-hidden="true">
                      <span className="provider-mode-option-title">{label}</span>
                      <span className="provider-mode-option-endpoint">{endpointHint}</span>
                    </span>
                    <span className="provider-mode-option-radio" aria-hidden="true">
                      <span
                        className={`provider-mode-radio-dot ${isSelected ? 'is-active' : ''}`}
                      />
                    </span>
                  </button>
                );
              }
            )}
          </div>
        </div>
      </Modal>
    </SettingsTabContainer>
  );
}

export default SettingsLLMServiceTab;
