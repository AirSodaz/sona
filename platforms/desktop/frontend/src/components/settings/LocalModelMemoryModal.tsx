import { Cpu, RefreshCw } from 'lucide-react';
import type React from 'react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useShallow } from 'zustand/react/shallow';
import { persistConfigImmediately } from '../../services/configPersistenceService';
import { formatModelFamily } from '../../services/diagnostics/metricsBuilders';
import { getModelMemorySnapshot } from '../../services/tauri/app';
import { purgeLocalModelCache } from '../../services/tauri/llm';
import { onLiveAsrPrepared } from '../../services/transcriptionService';
import { useConfigStore, useSetConfig } from '../../stores/configStore';
import type { ModelMemoryPurgeResult, ModelMemorySnapshot } from '../../types/runtime';
import { logger } from '../../utils/logger';
import { Dropdown } from '../Dropdown';
import { Modal } from '../Modal';
import { Switch } from '../Switch';
import { Button } from '../ui/Button';
import './LocalModelMemoryModal.css';

function formatOptionalMb(value: number | null | undefined, withUnit = true): string {
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    return '—';
  }
  return withUnit ? `${value.toFixed(1)} MB` : value.toFixed(1);
}

export function formatLocalModelPoolSummary(
  t: (key: string, options?: Record<string, unknown>) => string,
  releaseMode: 'immediate' | 'standard' | 'never' | undefined,
  gameModeEnabled: boolean | undefined,
  keepLiveAsrResident: boolean | undefined = true
): string {
  const mode = releaseMode || 'standard';
  const modeLabel =
    mode === 'immediate'
      ? t('settings.llm.release_mode_immediate', {
          defaultValue: 'Immediate (Release when task ends)',
        })
      : mode === 'never'
        ? t('settings.llm.release_mode_never', {
            defaultValue: 'Never (Keep in memory)',
          })
        : t('settings.llm.release_mode_standard', {
            defaultValue: 'Standard (5-min Idle TTL)',
          });

  const parts = [modeLabel];
  if (keepLiveAsrResident === false) {
    parts.push(
      t('settings.llm.live_asr_on_demand_short', {
        defaultValue: 'Live ASR On-Demand',
      })
    );
  }
  if (gameModeEnabled) {
    parts.push(
      t('settings.llm.game_mode_short', {
        defaultValue: 'Game Mode On',
      })
    );
  }

  return parts.join(' · ');
}

export interface LocalModelMemoryModalProps {
  isOpen: boolean;
  onClose: () => void;
}

export function LocalModelMemoryModal({
  isOpen,
  onClose,
}: LocalModelMemoryModalProps): React.JSX.Element {
  const { t } = useTranslation();
  const updateConfig = useSetConfig();
  const { localModelReleaseMode, keepLiveAsrResident, gameModeEnabled, gameModeProcessList } =
    useConfigStore(
      useShallow((state) => ({
        localModelReleaseMode: state.config.localModelReleaseMode,
        keepLiveAsrResident: state.config.keepLiveAsrResident,
        gameModeEnabled: state.config.gameModeEnabled,
        gameModeProcessList: state.config.gameModeProcessList,
      }))
    );

  const [isPurging, setIsPurging] = useState(false);
  const [purgeSuccess, setPurgeSuccess] = useState(false);
  const [memorySnapshot, setMemorySnapshot] = useState<ModelMemorySnapshot | null>(null);
  const [isLoadingMemory, setIsLoadingMemory] = useState(false);
  const [purgeResult, setPurgeResult] = useState<ModelMemoryPurgeResult | null>(null);
  const purgeSuccessTimerRef = useRef<number | null>(null);
  const policyRefreshTimerRef = useRef<number | null>(null);
  const memoryRequestIdRef = useRef(0);
  const isMountedRef = useRef(true);
  const isOpenRef = useRef(isOpen);

  useEffect(() => {
    isOpenRef.current = isOpen;
  }, [isOpen]);

  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
      memoryRequestIdRef.current += 1;
      if (purgeSuccessTimerRef.current !== null) {
        window.clearTimeout(purgeSuccessTimerRef.current);
      }
      if (policyRefreshTimerRef.current !== null) {
        window.clearTimeout(policyRefreshTimerRef.current);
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

  const schedulePolicyRefresh = useCallback(() => {
    if (policyRefreshTimerRef.current !== null) {
      window.clearTimeout(policyRefreshTimerRef.current);
    }
    policyRefreshTimerRef.current = window.setTimeout(() => {
      policyRefreshTimerRef.current = null;
      void refreshMemorySnapshot();
    }, 150);
  }, [refreshMemorySnapshot]);

  const persistSetting = useCallback(
    (
      patch: Partial<ReturnType<typeof useConfigStore.getState>['config']>,
      refreshMode: 'immediate' | 'delayed' | 'none'
    ) => {
      void persistConfigImmediately(patch)
        .then(() => {
          if (!isMountedRef.current || !isOpenRef.current) {
            return;
          }
          if (refreshMode === 'immediate') {
            void refreshMemorySnapshot();
          } else if (refreshMode === 'delayed') {
            schedulePolicyRefresh();
          }
        })
        .catch((err) => {
          logger.error('Failed to persist local model memory setting:', err);
        });
    },
    [refreshMemorySnapshot, schedulePolicyRefresh]
  );

  useEffect(() => {
    if (!isOpen) {
      memoryRequestIdRef.current += 1;
      if (policyRefreshTimerRef.current !== null) {
        window.clearTimeout(policyRefreshTimerRef.current);
        policyRefreshTimerRef.current = null;
      }
      setPurgeResult(null);
      setPurgeSuccess(false);
      return;
    }
    void refreshMemorySnapshot();
    return onLiveAsrPrepared(() => {
      void refreshMemorySnapshot();
    });
  }, [isOpen, refreshMemorySnapshot]);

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

  const modalTitle = (
    <span className="local-model-memory-title">
      <span className="local-model-memory-title-icon" aria-hidden="true">
        <Cpu size={18} />
      </span>
      <span>
        {t('settings.llm.local_model_pool_title', {
          defaultValue: 'Local Model & Memory Management',
        })}
      </span>
    </span>
  );

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      size="lg"
      className="local-model-memory-modal"
      title={modalTitle}
      footer={
        <Button tier="secondary" onClick={onClose}>
          {t('common.close', { defaultValue: 'Close' })}
        </Button>
      }
    >
      <div className="local-model-memory-body">
        <p className="local-model-memory-description">
          {t('settings.llm.local_model_pool_description', {
            defaultValue:
              'Configure VRAM cache release strategies for local ASR, LLM, and translation models, and control whether live recording models stay resident.',
          })}
        </p>

        <div className="local-model-memory-group">
          <div className="local-model-memory-row">
            <div className="local-model-memory-row-info">
              <div className="local-model-memory-row-title">
                {t('settings.llm.vram_release_mode_title', {
                  defaultValue: 'VRAM Release Mode',
                })}
              </div>
              <div className="local-model-memory-row-hint">
                {t('settings.llm.vram_release_mode_hint', {
                  defaultValue:
                    'Configure how idle local batch ASR, LLM, and translation models (and live ASR models when residency is off) are released from GPU memory.',
                })}
              </div>
            </div>
            <div className="local-model-memory-row-action local-model-memory-dropdown">
              <Dropdown
                aria-label={t('settings.llm.vram_release_mode_title', {
                  defaultValue: 'VRAM Release Mode',
                })}
                value={localModelReleaseMode || 'standard'}
                onChange={(val) => {
                  const nextMode = val as 'immediate' | 'standard' | 'never';
                  if (nextMode === 'immediate') {
                    setPurgeResult(null);
                  }
                  persistSetting(
                    { localModelReleaseMode: nextMode },
                    nextMode === 'immediate' ? 'delayed' : 'none'
                  );
                }}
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
          </div>

          <div className="local-model-memory-row">
            <div className="local-model-memory-row-info">
              <div className="local-model-memory-row-title">
                {t('settings.llm.keep_live_asr_resident_title', {
                  defaultValue: 'Keep Live Recording Model Resident',
                })}
              </div>
              <div className="local-model-memory-row-hint">
                {t('settings.llm.keep_live_asr_resident_hint', {
                  defaultValue:
                    'Pre-warm and keep live recording, live caption, and voice typing ASR models resident in memory for instant startup. When turned off, models load on demand without pre-warming and follow the VRAM release rules above.',
                })}
              </div>
            </div>
            <div className="local-model-memory-row-action">
              <Switch
                aria-label={t('settings.llm.keep_live_asr_resident_title', {
                  defaultValue: 'Keep Live Recording Model Resident',
                })}
                checked={keepLiveAsrResident ?? true}
                onChange={(checked) => {
                  setPurgeResult(null);
                  persistSetting(
                    { keepLiveAsrResident: checked },
                    checked ? 'delayed' : 'immediate'
                  );
                }}
              />
            </div>
          </div>

          <div className="local-model-memory-row">
            <div className="local-model-memory-row-info">
              <div className="local-model-memory-row-title">
                {t('settings.llm.game_mode_title', {
                  defaultValue: 'Game Mode (Auto Release)',
                })}
              </div>
              <div className="local-model-memory-row-hint">
                {t('settings.llm.game_mode_hint', {
                  defaultValue:
                    'Automatically release all inactive local ASR, LLM, and translation models from VRAM when specified games or applications are running in the foreground and no transcription tasks are active.',
                })}
              </div>
            </div>
            <div className="local-model-memory-row-action">
              <Switch
                aria-label={t('settings.llm.game_mode_title', {
                  defaultValue: 'Game Mode (Auto Release)',
                })}
                checked={gameModeEnabled ?? false}
                onChange={(checked) => {
                  persistSetting({ gameModeEnabled: checked }, checked ? 'delayed' : 'none');
                }}
              />
            </div>
          </div>

          {gameModeEnabled && (
            <div className="local-model-memory-row is-vertical is-nested">
              <div className="local-model-memory-row-info">
                <div className="local-model-memory-row-title">
                  {t('settings.llm.game_mode_processes_title', {
                    defaultValue: 'Game Process Names',
                  })}
                </div>
                <div className="local-model-memory-row-hint">
                  {t('settings.llm.game_mode_processes_hint', {
                    defaultValue:
                      'Comma- or newline-separated executable process names (e.g. eldenring.exe, cs2.exe, cyberpunk2077.exe).',
                  })}
                </div>
              </div>
              <textarea
                aria-label={t('settings.llm.game_mode_processes_title', {
                  defaultValue: 'Game Process Names',
                })}
                className="input local-model-memory-textarea"
                value={gameModeProcessList ?? ''}
                placeholder="eldenring.exe, cs2.exe, cyberpunk2077.exe"
                onChange={(e) => updateConfig({ gameModeProcessList: e.target.value })}
              />
            </div>
          )}

          <div className="local-model-memory-row">
            <div className="local-model-memory-row-info">
              <div className="local-model-memory-row-title">
                {t('settings.llm.purge_vram_title', {
                  defaultValue: 'Purge Idle Model Cache',
                })}
              </div>
              <div className="local-model-memory-row-hint">
                {t('settings.llm.purge_vram_hint', {
                  defaultValue:
                    'Manually evict all currently inactive local ASR, LLM, and translation models from memory and GPU VRAM. Resident live recording models are skipped while residency is enabled.',
                })}
              </div>
            </div>
            <div className="local-model-memory-row-action">
              <Button
                tier="secondary"
                loading={isPurging}
                feedback={purgeSuccess ? 'success' : 'idle'}
                onClick={() => void handlePurgeCache()}
              >
                {isPurging
                  ? t('settings.llm.purging', { defaultValue: 'Purging...' })
                  : purgeSuccess
                    ? t('settings.llm.purged_success', { defaultValue: 'Released!' })
                    : t('settings.llm.purge_now', { defaultValue: 'Purge Now' })}
              </Button>
            </div>
          </div>
        </div>

        <div className="local-model-memory-group">
          <div className="local-model-memory-row is-vertical">
            <div className="local-model-memory-row-info">
              <div className="local-model-memory-row-title">
                {t('settings.llm.memory_snapshot_title', {
                  defaultValue: 'Resident Models & Memory Snapshot',
                })}
              </div>
              <div className="local-model-memory-row-hint">
                {t('settings.llm.memory_snapshot_hint', {
                  defaultValue:
                    'On-demand host RAM and GPU VRAM snapshot (excludes separate WebView subprocesses). Purge evicts all currently idle local models.',
                })}
              </div>
            </div>

            <div className="local-model-memory-metrics-bar">
              <div className="local-model-memory-metrics">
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
                onClick={() => {
                  setPurgeResult(null);
                  void refreshMemorySnapshot();
                }}
              >
                <RefreshCw size={14} />
                {t('settings.llm.memory_refresh', { defaultValue: 'Refresh' })}
              </Button>
            </div>

            {purgeResult && (
              <div className="local-model-memory-purge-banner">
                <div className="local-model-memory-purge-banner-title">
                  {purgeResult.evictedModelCount > 0
                    ? t('settings.llm.purge_summary_evicted', {
                        count: purgeResult.evictedModelCount,
                        ram: formatOptionalMb(purgeResult.estimatedFreedRamMb),
                        vram: formatOptionalMb(purgeResult.estimatedFreedVramMb),
                        defaultValue:
                          'Unloaded {{count}} idle local model(s) (est. RAM {{ram}} / VRAM {{vram}}).',
                      })
                    : t('settings.llm.purge_summary_none', {
                        defaultValue: 'No idle local models needed eviction.',
                      })}
                </div>
                <div className="local-model-memory-purge-banner-note">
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
              <div className="local-model-memory-list">
                {(memorySnapshot?.loadedModels ?? []).map((entry) => {
                  const entryRamMb = entry.estimatedRamMb ?? entry.ramDeltaMb;
                  const entryVramMb = entry.estimatedVramMb ?? entry.vramDeltaMb;
                  const hasActiveLease = entry.activeLeases > 0;
                  const leaseLabel = hasActiveLease
                    ? t('settings.llm.memory_lease_active', {
                        count: entry.activeLeases,
                        defaultValue: 'In use ({{count}})',
                      })
                    : t('settings.llm.memory_lease_idle', { defaultValue: 'Idle' });
                  return (
                    <div key={entry.id} className="local-model-memory-entry">
                      <div className="local-model-memory-entry-main">
                        <div className="local-model-memory-entry-name">{entry.displayName}</div>
                        <div className="local-model-memory-entry-meta">
                          <span>
                            {formatModelFamily(t, entry.family)} · {entry.executionProvider}
                          </span>
                          <span
                            className={`local-model-memory-lease-badge${hasActiveLease ? ' is-active' : ''}`}
                          >
                            {leaseLabel}
                          </span>
                        </div>
                      </div>
                      <div className="local-model-memory-entry-usage">
                        <div>
                          {t('settings.diagnostics.metric_est_ram', { defaultValue: 'Est. RAM' })}:{' '}
                          {formatOptionalMb(entryRamMb)}
                        </div>
                        {typeof entryVramMb === 'number' &&
                          Number.isFinite(entryVramMb) &&
                          entryVramMb > 0 && (
                            <div className="local-model-memory-entry-vram">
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
              <div className="local-model-memory-empty">
                {t('settings.llm.memory_no_loaded_models', {
                  defaultValue: 'No tracked local models are currently loaded in memory.',
                })}
              </div>
            )}
          </div>
        </div>
      </div>
    </Modal>
  );
}
