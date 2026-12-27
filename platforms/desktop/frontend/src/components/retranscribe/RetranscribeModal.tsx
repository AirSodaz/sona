import { ChevronDown, ChevronRight, RotateCcw, Settings2 } from 'lucide-react';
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
  buildRetranscribeConfigOverride,
  getRetranscribeModelCapabilities,
  isRetranscribeSelectionConfigured,
  type RetranscribeOptions,
  resolveDefaultRetranscribeOptions,
  resolveDefaultSpeakerDiarization,
} from '../../services/retranscribeConfig';
import { speakerService } from '../../services/speakerService';
import { useEffectiveConfigStore } from '../../stores/effectiveConfigStore';
import type { ModelCatalogSnapshot } from '../../types/modelCatalog';
import {
  type AsrModelDropdownOption,
  buildAsrModelDropdownOptions,
  renderModelDropdownOptionContent,
} from '../../utils/asrModelOptions';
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
    window.dispatchEvent(
      new CustomEvent('sona:open-settings-tab', {
        detail: { tab: 'models', subTab: 'batch' },
      })
    );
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
  const [isCatalogLoading, setIsCatalogLoading] = useState<boolean>(() =>
    Boolean(isOpen && !modelService.latestCatalogSnapshot)
  );
  const [selectedModelKey, setSelectedModelKey] = useState<string>('');
  const [language, setLanguage] = useState<string>('auto');
  const [enableItn, setEnableItn] = useState<boolean>(false);
  const [enableSpeakerDiarization, setEnableSpeakerDiarization] = useState<boolean>(false);
  const [advancedOpen, setAdvancedOpen] = useState<boolean>(false);
  const wasOpenRef = useRef<boolean>(false);
  const userTouchedRef = useRef<boolean>(false);
  const userItnChoiceRef = useRef<boolean | null>(null);
  const userSpeakerDiarizationChoiceRef = useRef<boolean | null>(null);

  const defaults = useMemo(
    () => resolveDefaultRetranscribeOptions(config, catalog),
    [config, catalog]
  );
  const defaultModelKey = defaults.modelSelectionKey;

  useEffect(() => {
    if (!isOpen) {
      setIsCatalogLoading(false);
      return;
    }
    let mounted = true;
    setIsCatalogLoading(!modelService.latestCatalogSnapshot);
    void modelService
      .getModelCatalogSnapshot()
      .then((snapshot) => {
        if (mounted) {
          setCatalog(snapshot);
        }
      })
      .catch(() => {})
      .finally(() => {
        if (mounted) {
          setIsCatalogLoading(false);
        }
      });
    return () => {
      mounted = false;
    };
  }, [isOpen]);

  useEffect(() => {
    if (!isOpen) {
      wasOpenRef.current = false;
      userTouchedRef.current = false;
      userItnChoiceRef.current = null;
      userSpeakerDiarizationChoiceRef.current = null;
      return;
    }
    if (!wasOpenRef.current) {
      wasOpenRef.current = true;
      setSelectedModelKey(defaults.modelSelectionKey);
      setLanguage(defaults.language);
      setEnableItn(defaults.enableItn);
      setEnableSpeakerDiarization(defaults.enableSpeakerDiarization);
      setAdvancedOpen(false);
    } else if (!userTouchedRef.current) {
      setSelectedModelKey(defaults.modelSelectionKey);
      setLanguage(defaults.language);
      setEnableItn(defaults.enableItn);
      setEnableSpeakerDiarization(defaults.enableSpeakerDiarization);
    }
  }, [isOpen, defaults]);

  const capabilities = useMemo(
    () => getRetranscribeModelCapabilities(config, selectedModelKey, catalog),
    [config, selectedModelKey, catalog]
  );

  const effectivePreviewConfig = useMemo(
    () =>
      selectedModelKey
        ? buildRetranscribeConfigOverride(config, selectedModelKey, catalog)
        : config,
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
    const expandFoldedOnlineOptions = (
      options: AsrModelDropdownOption[],
      explicitDefaultKey: string
    ): AsrModelDropdownOption[] => {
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

    const defaultText = t('retranscribe.badge_default', { defaultValue: 'Default' });

    return baseOptions.map((option) => {
      const isDefault = option.value === defaultModelKey;
      const trailingBadge = isDefault ? (
        <span key="default-badge" className="model-dropdown-option-badge">
          {defaultText}
        </span>
      ) : undefined;

      if (option.meta) {
        return {
          value: option.value,
          ariaLabel: option.ariaLabel,
          description: option.description,
          disabled: option.disabled,
          style: option.style,
          group: option.group,
          label: renderModelDropdownOptionContent({
            logoId: option.meta.logoId,
            logoName: option.meta.logoName,
            label: option.meta.textLabel,
            isOnline: option.meta.isOnline,
            trailingBadge,
          }),
        };
      }

      if (!isDefault) {
        return option;
      }

      return {
        ...option,
        label: (
          <span className="model-dropdown-option">
            <span className="model-dropdown-option-label">{option.label}</span>
            {trailingBadge}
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
      // Intentionally called for its side effect (dispatches `download-background-model` for missing local deps), matching Model Settings.
      asrConfigService.buildModelSelectionPatch(config, 'batch', nextKey, catalog);
    }
    if (nextCaps.isLlamaCpp) {
      setLanguage('auto');
      setEnableItn(false);
      setEnableSpeakerDiarization(false);
    } else {
      setLanguage((prev) => coerceLanguage(nextCaps.languageCapability, prev));
      setEnableItn(
        nextCaps.supportsItn ? (userItnChoiceRef.current ?? Boolean(config.enableITN)) : false
      );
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

  const effectiveLanguage = capabilities.isLlamaCpp ? 'auto' : language;
  const effectiveEnableItn = capabilities.supportsItn ? enableItn : false;
  const effectiveEnableSpeakerDiarization = capabilities.supportsSpeakerDiarization
    ? enableSpeakerDiarization
    : false;

  const isModified =
    selectedModelKey !== defaults.modelSelectionKey ||
    effectiveLanguage !== defaults.language ||
    effectiveEnableItn !== defaults.enableItn ||
    effectiveEnableSpeakerDiarization !== defaults.enableSpeakerDiarization;

  const handleResetDefaults = () => {
    userTouchedRef.current = false;
    userItnChoiceRef.current = null;
    userSpeakerDiarizationChoiceRef.current = null;
    setSelectedModelKey(defaults.modelSelectionKey);
    setLanguage(defaults.language);
    setEnableItn(defaults.enableItn);
    setEnableSpeakerDiarization(defaults.enableSpeakerDiarization);
  };

  const isSelectionValid = useMemo(() => {
    if (!selectedModelKey || targetCount <= 0) {
      return false;
    }
    return isRetranscribeSelectionConfigured(config, selectedModelKey, catalog);
  }, [config, selectedModelKey, catalog, targetCount]);

  const unconfiguredReason = useMemo(() => {
    if (isCatalogLoading || !selectedModelKey || targetCount <= 0 || isSelectionValid) {
      return null;
    }
    return capabilities.isOnline
      ? t('retranscribe.model_unconfigured_online', {
          defaultValue:
            'This cloud provider is not configured yet (e.g., missing API key). Complete setup in Model Settings.',
        })
      : t('retranscribe.model_unconfigured_local', {
          defaultValue:
            'The selected local model is unavailable. Choose another model or check Model Settings.',
        });
  }, [isCatalogLoading, selectedModelKey, targetCount, isSelectionValid, capabilities.isOnline, t]);

  const diarizationHintMessage = useMemo(() => {
    if (!capabilities.supportsSpeakerDiarization || !enableSpeakerDiarization) {
      return null;
    }
    if (!capabilities.isOnline) {
      if (!speakerService.isConfigured(effectivePreviewConfig, 'batch')) {
        return {
          tone: 'warning' as const,
          text: t('retranscribe.diarization_missing_models_hint', {
            defaultValue:
              'Batch speaker segmentation or embedding model is not configured. Speakers will not be separated for this run.',
          }),
        };
      }
      return null;
    }
    if (
      !speakerService.isConfigured(effectivePreviewConfig, 'batch', { requireSegmentation: false })
    ) {
      return {
        tone: 'muted' as const,
        text: t('retranscribe.diarization_cloud_no_voiceprint_hint', {
          defaultValue:
            'No local voiceprint model is configured. Speakers will be separated without matching enrolled voiceprints.',
        }),
      };
    }
    return null;
  }, [capabilities, enableSpeakerDiarization, effectivePreviewConfig, t]);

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
        language: effectiveLanguage,
        enableItn: effectiveEnableItn,
        enableSpeakerDiarization: effectiveEnableSpeakerDiarization,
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
            flexWrap: 'wrap',
            width: '100%',
            gap: '8px',
          }}
        >
          <div
            style={{ display: 'inline-flex', alignItems: 'center', flexWrap: 'wrap', gap: '4px' }}
          >
            <Button
              tier="ghost"
              size="sm"
              onClick={handleOpenSettings}
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: '6px',
                whiteSpace: 'nowrap',
              }}
            >
              <Settings2 size={14} />
              <span>{t('retranscribe.open_settings', { defaultValue: 'Model Settings' })}</span>
            </Button>
            <Button
              tier="ghost"
              size="sm"
              onClick={handleResetDefaults}
              disabled={!isModified || isSubmitting}
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: '6px',
                whiteSpace: 'nowrap',
              }}
            >
              <RotateCcw size={14} />
              <span>{t('retranscribe.reset_defaults', { defaultValue: 'Reset to defaults' })}</span>
            </Button>
          </div>
          <div style={{ display: 'inline-flex', gap: '8px', marginLeft: 'auto' }}>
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
          {isCatalogLoading && !catalog ? (
            <div
              role="status"
              style={{
                padding: '10px 12px',
                borderRadius: '8px',
                background: 'var(--color-bg-secondary)',
                fontSize: '0.875rem',
                color: 'var(--color-text-secondary)',
              }}
            >
              {t('retranscribe.loading_models', {
                defaultValue: 'Loading available models...',
              })}
            </div>
          ) : modelOptions.length > 0 ? (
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
          {unconfiguredReason && (
            <p
              role="alert"
              style={{
                margin: '6px 0 0 0',
                fontSize: '0.78rem',
                color:
                  'color-mix(in srgb, var(--color-warning) 40%, var(--color-text-primary) 60%)',
              }}
            >
              {unconfiguredReason}
            </p>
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
                        userItnChoiceRef.current = checked;
                        setEnableItn(checked);
                      }}
                    />
                  </div>
                )}
                {capabilities.supportsSpeakerDiarization && (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: '4px' }}>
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
                    {diarizationHintMessage && (
                      <p
                        role="status"
                        style={{
                          margin: '2px 0 0 0',
                          fontSize: '0.78rem',
                          color:
                            diarizationHintMessage.tone === 'warning'
                              ? 'color-mix(in srgb, var(--color-warning) 40%, var(--color-text-primary) 60%)'
                              : 'var(--color-text-secondary)',
                        }}
                      >
                        {diarizationHintMessage.text}
                      </p>
                    )}
                  </div>
                )}
              </div>
            )}
          </div>
        )}

        <p style={{ margin: 0, fontSize: '0.78rem', color: 'var(--color-text-secondary)' }}>
          {t('retranscribe.scope_note', {
            defaultValue:
              'Applies to this run only and does not change global settings. The new transcript is saved as a version snapshot; save a manual snapshot first if you want to keep manual edits.',
          })}
        </p>
      </div>
    </Modal>
  );
}
