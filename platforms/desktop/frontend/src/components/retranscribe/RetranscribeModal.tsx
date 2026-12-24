import { ChevronDown, ChevronRight, Settings2 } from 'lucide-react';
import type React from 'react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { asrConfigService } from '../../services/asrConfigService';
import { modelService } from '../../services/modelService';
import {
  getOnlineAsrProviderDefinition,
  getOnlineProviderConfig,
  getProviderAddedModels,
  isOnlineAsrProviderId,
} from '../../services/onlineAsrProviders';
import {
  getRetranscribeModelCapabilities,
  isRetranscribeSelectionConfigured,
  type RetranscribeOptions,
  resolveDefaultRetranscribeOptions,
  resolveDefaultSpeakerDiarization,
} from '../../services/retranscribeConfig';
import { useEffectiveConfigStore } from '../../stores/effectiveConfigStore';
import type { ModelCatalogSnapshot } from '../../types/modelCatalog';
import { buildAsrModelDropdownOptions } from '../../utils/asrModelOptions';
import { buildLanguagePickerOptions, coerceLanguage } from '../../utils/languages';
import { Dropdown, type DropdownOption } from '../Dropdown';
import { FormField } from '../FormField';
import { Modal } from '../Modal';
import { Switch } from '../Switch';
import { Button } from '../ui/Button';

export interface RetranscribeModalProps {
  isOpen: boolean;
  onClose: () => void;
  /** Target item title for single-item mode. */
  targetTitle?: string;
  /** Number of eligible items to re-transcribe. */
  targetCount: number;
  /** Number of selected items skipped because they are drafts, deleted, or missing audio. */
  skippedCount?: number;
  /** Whether the modal is currently submitting/starting. */
  isSubmitting?: boolean;
  onConfirm: (options: RetranscribeOptions, catalog: ModelCatalogSnapshot | null) => void;
}

export function dispatchOpenModelSettings(): void {
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new CustomEvent('sona:open-settings-tab', { detail: { tab: 'models' } }));
  }
}

export function RetranscribeModal({
  isOpen,
  onClose,
  targetTitle,
  targetCount,
  skippedCount = 0,
  isSubmitting = false,
  onConfirm,
}: RetranscribeModalProps): React.JSX.Element | null {
  const { t, i18n } = useTranslation();
  const locale = i18n?.language ?? 'en';
  const config = useEffectiveConfigStore((state) => state.config);

  const [catalog, setCatalog] = useState<ModelCatalogSnapshot | null>(
    () => modelService.latestCatalogSnapshot
  );
  const [defaultModelKey, setDefaultModelKey] = useState<string>('');
  const [selectedModelKey, setSelectedModelKey] = useState<string>('');
  const [language, setLanguage] = useState<string>('auto');
  const [enableItn, setEnableItn] = useState<boolean>(false);
  const [enableSpeakerDiarization, setEnableSpeakerDiarization] = useState<boolean>(false);
  const [advancedOpen, setAdvancedOpen] = useState<boolean>(false);
  const wasOpenRef = useRef<boolean>(false);
  const userTouchedRef = useRef<boolean>(false);
  const userSpeakerDiarizationChoiceRef = useRef<boolean | null>(null);

  useEffect(() => {
    if (!isOpen) {
      return;
    }
    let mounted = true;
    void modelService
      .getModelCatalogSnapshot()
      .then((snapshot) => {
        if (mounted) {
          setCatalog(snapshot);
        }
      })
      .catch(() => {});
    return () => {
      mounted = false;
    };
  }, [isOpen]);

  useEffect(() => {
    if (!isOpen) {
      wasOpenRef.current = false;
      userTouchedRef.current = false;
      userSpeakerDiarizationChoiceRef.current = null;
      return;
    }
    const defaults = resolveDefaultRetranscribeOptions(config, catalog);
    if (!wasOpenRef.current) {
      wasOpenRef.current = true;
      setDefaultModelKey(defaults.modelSelectionKey);
      setSelectedModelKey(defaults.modelSelectionKey);
      setLanguage(defaults.language);
      setEnableItn(defaults.enableItn);
      setEnableSpeakerDiarization(defaults.enableSpeakerDiarization);
      setAdvancedOpen(false);
    } else if (!userTouchedRef.current) {
      setDefaultModelKey(defaults.modelSelectionKey);
      setSelectedModelKey(defaults.modelSelectionKey);
      setLanguage(defaults.language);
      setEnableItn(defaults.enableItn);
      setEnableSpeakerDiarization(defaults.enableSpeakerDiarization);
    } else {
      setDefaultModelKey(defaults.modelSelectionKey);
    }
  }, [isOpen, config, catalog]);

  const capabilities = useMemo(
    () => getRetranscribeModelCapabilities(config, selectedModelKey, catalog),
    [config, selectedModelKey, catalog]
  );

  const modelOptions = useMemo<DropdownOption[]>(() => {
    if (!catalog) {
      return [];
    }
    const rawBaseOptions = buildAsrModelDropdownOptions({
      slot: 'batch',
      snapshot: catalog,
      selectedModelId: selectedModelKey,
      modelConfig: config,
      t: (key, options) => t(key, options),
    });
    const expandFoldedOnlineOptions = (options: DropdownOption[], explicitDefaultKey: string) => {
      const hasExplicitDefaultMatch =
        explicitDefaultKey.includes('::') &&
        options.some((option) => option.value === explicitDefaultKey);
      const [defaultProviderId] = explicitDefaultKey.includes('::')
        ? explicitDefaultKey.split('::')
        : [''];
      const hasCompoundForDefault =
        Boolean(defaultProviderId) &&
        options.some((option) => option.value.startsWith(`${defaultProviderId}::`));

      return options.map((option) => {
        if (!isOnlineAsrProviderId(option.value)) {
          return option;
        }
        // Preserve explicit provider::model for the default key when folded.
        if (
          explicitDefaultKey.includes('::') &&
          !hasExplicitDefaultMatch &&
          !hasCompoundForDefault &&
          option.value === defaultProviderId
        ) {
          return { ...option, value: explicitDefaultKey };
        }
        // Preserve explicit provider::model for non-default providers with a single active batch model.
        if (option.value === explicitDefaultKey) {
          return option;
        }
        const definition = getOnlineAsrProviderDefinition(option.value);
        if (!definition) {
          return option;
        }
        const providerConfig = getOnlineProviderConfig(config.asr?.providers, option.value);
        const addedModels = getProviderAddedModels(providerConfig, definition);
        const modeModels = definition.models.filter((m) => m.modes.includes('batch'));
        const activeModels = modeModels.filter(
          (m) => addedModels.includes(m.id) || (option.value === explicitDefaultKey && m.isDefault)
        );
        if (activeModels.length === 1) {
          return { ...option, value: `${option.value}::${activeModels[0].id}` };
        }
        return option;
      });
    };
    const alignedRawOptions = expandFoldedOnlineOptions(rawBaseOptions, defaultModelKey);
    const baseOptions =
      defaultModelKey && !alignedRawOptions.some((option) => option.value === defaultModelKey)
        ? [
            ...expandFoldedOnlineOptions(
              buildAsrModelDropdownOptions({
                slot: 'batch',
                snapshot: catalog,
                selectedModelId: defaultModelKey,
                modelConfig: config,
                t: (key, options) => t(key, options),
              }),
              defaultModelKey
            ).filter((option) => option.value === defaultModelKey),
            ...alignedRawOptions,
          ]
        : alignedRawOptions;

    return baseOptions.map((option) => {
      const isDefault = option.value === defaultModelKey;
      const optionCaps = getRetranscribeModelCapabilities(config, option.value, catalog);
      const sourceText = optionCaps.isOnline
        ? t('retranscribe.source_online', { defaultValue: 'Online' })
        : t('retranscribe.source_local', { defaultValue: 'Local' });
      const defaultText = t('retranscribe.badge_default', { defaultValue: 'Default' });

      return {
        ...option,
        label: (
          <span
            style={{
              display: 'inline-flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: '8px',
              width: '100%',
            }}
          >
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: '6px', minWidth: 0 }}>
              {option.label}
            </span>
            <span
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: '4px',
                flexShrink: 0,
                fontSize: '0.72rem',
                color: 'var(--color-text-secondary)',
              }}
            >
              <span>{sourceText}</span>
              {isDefault && (
                <span
                  style={{
                    padding: '1px 6px',
                    borderRadius: '999px',
                    background: 'var(--color-bg-tertiary, rgba(128, 128, 128, 0.16))',
                    fontWeight: 600,
                  }}
                >
                  {defaultText}
                </span>
              )}
            </span>
          </span>
        ),
      };
    });
  }, [catalog, selectedModelKey, defaultModelKey, config, t]);

  const languageOptions = useMemo<DropdownOption[]>(() => {
    if (capabilities.isLlamaCpp) {
      return [
        {
          value: 'auto',
          label: t('retranscribe.language_auto', { defaultValue: 'Auto detect' }),
        },
      ];
    }
    return buildLanguagePickerOptions(capabilities.languageCapability, locale).map((opt) => ({
      value: opt.value,
      label: opt.label,
    }));
  }, [capabilities, locale, t]);

  const handleModelChange = (nextKey: string) => {
    userTouchedRef.current = true;
    setSelectedModelKey(nextKey);
    const nextCaps = getRetranscribeModelCapabilities(config, nextKey, catalog);
    if (!nextCaps.isOnline && catalog) {
      asrConfigService.buildModelSelectionPatch(config, 'batch', nextKey, catalog);
    }
    if (nextCaps.isLlamaCpp) {
      setLanguage('auto');
      setEnableItn(false);
      setEnableSpeakerDiarization(false);
    } else {
      setLanguage((prev) => coerceLanguage(nextCaps.languageCapability, prev));
      if (!nextCaps.supportsSpeakerDiarization) {
        setEnableSpeakerDiarization(false);
      } else {
        setEnableSpeakerDiarization(
          userSpeakerDiarizationChoiceRef.current ??
            resolveDefaultSpeakerDiarization(config, nextCaps)
        );
      }
    }
  };

  const isSelectionValid = useMemo(() => {
    if (!selectedModelKey || targetCount <= 0) {
      return false;
    }
    return isRetranscribeSelectionConfigured(config, selectedModelKey, catalog);
  }, [config, selectedModelKey, catalog, targetCount]);

  const hasAdvancedOptions = capabilities.supportsItn || capabilities.supportsSpeakerDiarization;

  const handleOpenSettings = () => {
    onClose();
    dispatchOpenModelSettings();
  };

  const handleSubmit = () => {
    if (!isSelectionValid || isSubmitting) {
      return;
    }
    onConfirm(
      {
        modelSelectionKey: selectedModelKey,
        language: capabilities.isLlamaCpp ? 'auto' : language,
        enableItn: capabilities.supportsItn ? enableItn : false,
        enableSpeakerDiarization: capabilities.supportsSpeakerDiarization
          ? enableSpeakerDiarization
          : false,
      },
      catalog
    );
  };

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      size="md"
      title={t('retranscribe.title', { defaultValue: 'Re-transcribe' })}
      footer={
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            width: '100%',
            gap: '8px',
          }}
        >
          <Button
            tier="ghost"
            size="sm"
            onClick={handleOpenSettings}
            style={{ display: 'inline-flex', alignItems: 'center', gap: '6px' }}
          >
            <Settings2 size={14} />
            <span>{t('retranscribe.open_settings', { defaultValue: 'Model Settings' })}</span>
          </Button>
          <div style={{ display: 'inline-flex', gap: '8px' }}>
            <Button tier="secondary" size="md" onClick={onClose} disabled={isSubmitting}>
              {t('common.cancel', { defaultValue: 'Cancel' })}
            </Button>
            <Button
              tier="primary"
              size="md"
              onClick={handleSubmit}
              disabled={!isSelectionValid || isSubmitting}
            >
              {t('retranscribe.confirm', { defaultValue: 'Start Re-transcribe' })}
            </Button>
          </div>
        </div>
      }
    >
      <div style={{ display: 'flex', flexDirection: 'column', gap: '16px' }}>
        <p style={{ margin: 0, fontSize: '0.875rem', color: 'var(--color-text-secondary)' }}>
          {targetCount === 1 && targetTitle
            ? t('retranscribe.target_single', {
                title: targetTitle,
                defaultValue: `Re-transcribe "${targetTitle}".`,
              })
            : skippedCount > 0
              ? t('retranscribe.target_batch_with_skipped', {
                  count: targetCount,
                  skipped: skippedCount,
                  defaultValue: `Re-transcribe ${targetCount} recordings (${skippedCount} skipped without audio or ineligible).`,
                })
              : t('retranscribe.target_batch', {
                  count: targetCount,
                  defaultValue: `Re-transcribe ${targetCount} recordings.`,
                })}
        </p>

        <FormField label={t('retranscribe.model_label', { defaultValue: 'Model' })}>
          {modelOptions.length > 0 ? (
            <Dropdown
              value={selectedModelKey}
              options={modelOptions}
              onChange={handleModelChange}
              placeholder={t('retranscribe.model_placeholder', { defaultValue: 'Select a model' })}
            />
          ) : (
            <div
              style={{
                padding: '10px 12px',
                borderRadius: '8px',
                background: 'var(--color-bg-secondary)',
                fontSize: '0.875rem',
                color: 'var(--color-text-secondary)',
              }}
            >
              {t('retranscribe.no_models_available', {
                defaultValue: 'No batch models are installed or configured yet.',
              })}
            </div>
          )}
        </FormField>

        <FormField label={t('retranscribe.language_label', { defaultValue: 'Language' })}>
          <Dropdown
            value={language}
            options={languageOptions}
            onChange={(value) => {
              userTouchedRef.current = true;
              setLanguage(value);
            }}
            disabled={!capabilities.supportsLanguageSelection}
          />
          {capabilities.isLlamaCpp && (
            <p
              style={{
                margin: '4px 0 0 0',
                fontSize: '0.78rem',
                color: 'var(--color-text-secondary)',
              }}
            >
              {t('retranscribe.language_llama_hint', {
                defaultValue: 'This model detects language automatically.',
              })}
            </p>
          )}
        </FormField>

        {hasAdvancedOptions && (
          <div
            style={{
              border: '1px solid var(--color-border)',
              borderRadius: '10px',
              overflow: 'hidden',
            }}
          >
            <button
              type="button"
              onClick={() => setAdvancedOpen((prev) => !prev)}
              aria-expanded={advancedOpen}
              style={{
                width: '100%',
                display: 'flex',
                alignItems: 'center',
                gap: '8px',
                padding: '10px 12px',
                background: 'transparent',
                border: 'none',
                color: 'var(--color-text-primary)',
                fontSize: '0.875rem',
                fontWeight: 500,
                cursor: 'pointer',
                textAlign: 'left',
              }}
            >
              {advancedOpen ? <ChevronDown size={16} /> : <ChevronRight size={16} />}
              <span>
                {t('retranscribe.advanced_options', { defaultValue: 'Advanced options' })}
              </span>
            </button>
            {advancedOpen && (
              <div
                style={{
                  display: 'flex',
                  flexDirection: 'column',
                  gap: '12px',
                  padding: '0 12px 12px 12px',
                }}
              >
                {capabilities.supportsItn && (
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: '12px',
                    }}
                  >
                    <div>
                      <div style={{ fontSize: '0.875rem', fontWeight: 500 }}>
                        {t('retranscribe.itn_label', {
                          defaultValue: 'Inverse text normalization (ITN)',
                        })}
                      </div>
                      <div style={{ fontSize: '0.78rem', color: 'var(--color-text-secondary)' }}>
                        {t('retranscribe.itn_hint', {
                          defaultValue:
                            'Format spoken numbers, dates, and times into written form.',
                        })}
                      </div>
                    </div>
                    <Switch
                      checked={enableItn}
                      onChange={(checked) => {
                        userTouchedRef.current = true;
                        setEnableItn(checked);
                      }}
                    />
                  </div>
                )}
                {capabilities.supportsSpeakerDiarization && (
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: '12px',
                    }}
                  >
                    <div>
                      <div style={{ fontSize: '0.875rem', fontWeight: 500 }}>
                        {t('retranscribe.diarization_label', {
                          defaultValue: 'Speaker diarization',
                        })}
                      </div>
                      <div style={{ fontSize: '0.78rem', color: 'var(--color-text-secondary)' }}>
                        {t('retranscribe.diarization_hint', {
                          defaultValue: 'Separate speakers in the new transcript.',
                        })}
                      </div>
                    </div>
                    <Switch
                      checked={enableSpeakerDiarization}
                      onChange={(checked) => {
                        userTouchedRef.current = true;
                        userSpeakerDiarizationChoiceRef.current = checked;
                        setEnableSpeakerDiarization(checked);
                      }}
                    />
                  </div>
                )}
              </div>
            )}
          </div>
        )}

        <p style={{ margin: 0, fontSize: '0.78rem', color: 'var(--color-text-secondary)' }}>
          {t('retranscribe.scope_note', {
            defaultValue:
              'Applies to this run only and does not change global settings. A snapshot of the current transcript is saved automatically, and any existing AI summary will be marked outdated.',
          })}
        </p>
      </div>
    </Modal>
  );
}
