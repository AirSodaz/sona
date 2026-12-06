import { AlertTriangle, Check, KeyRound, Layers, ShieldCheck, Sliders } from 'lucide-react';
import React from 'react';
import { useTranslation } from 'react-i18next';
import type { SyncPresetV1, SyncScopeConfig } from '../../../types/sync';
import { Switch } from '../../Switch';
import { Button } from '../../ui/Button';
import {
  matchedScopeTemplate,
  SYNC_CREDENTIAL_SCOPES,
  SYNC_MODULES,
  type SyncCredentialKey,
  type SyncModuleKey,
  type SyncScopeTemplateId,
  scopeFromTemplate,
} from './syncScope';

interface SyncScopeMatrixProps {
  value: SyncScopeConfig;
  onChange: (next: SyncScopeConfig) => void;
  disabled?: boolean;
  hasPendingChanges?: boolean;
  onApply?: () => void;
  onCancel?: () => void;
  applying?: boolean;
  onSelectPresetShortcut?: (preset: SyncPresetV1) => void;
  compact?: boolean;
  showTemplates?: boolean;
  collapsibleDetails?: boolean;
  defaultDetailsOpen?: boolean;
  committedScope?: SyncScopeConfig;
  committedPreset?: SyncPresetV1 | null;
  actionTitle?: string;
  isShrink?: boolean;
}

const PRESET_CARDS: Array<{
  id: SyncScopeTemplateId;
  titleKey: string;
  defaultTitle: string;
  descKey: string;
  defaultDesc: string;
  recommended?: boolean;
}> = [
  {
    id: 'content',
    titleKey: 'settings.sync.preset_content',
    defaultTitle: 'Content',
    descKey: 'settings.sync.preset_content_desc',
    defaultDesc: 'Projects, transcripts, summaries only',
  },
  {
    id: 'standard',
    titleKey: 'settings.sync.preset_standard',
    defaultTitle: 'Standard',
    descKey: 'settings.sync.preset_standard_desc',
    defaultDesc: 'Transcripts, settings & AI/ASR keys',
    recommended: true,
  },
  {
    id: 'full',
    titleKey: 'settings.sync.preset_full',
    defaultTitle: 'Full',
    descKey: 'settings.sync.preset_full_desc',
    defaultDesc: 'Everything including automation, servers & all secrets',
  },
  {
    id: 'privacy',
    titleKey: 'settings.sync.preset_privacy',
    defaultTitle: 'No Secrets',
    descKey: 'settings.sync.preset_privacy_desc',
    defaultDesc: 'Standard workspace & settings without API keys',
  },
];

export function SyncScopeMatrix({
  value,
  onChange,
  disabled = false,
  hasPendingChanges = false,
  onApply,
  onCancel,
  applying = false,
  onSelectPresetShortcut,
  compact = false,
  showTemplates = true,
  collapsibleDetails = false,
  defaultDetailsOpen = false,
  committedScope,
  committedPreset = null,
  actionTitle,
  isShrink = false,
}: SyncScopeMatrixProps): React.JSX.Element {
  const { t } = useTranslation();
  const [detailsOpen, setDetailsOpen] = React.useState(defaultDetailsOpen);
  const activeTemplate = matchedScopeTemplate(value);
  const committedTemplate = committedScope ? matchedScopeTemplate(committedScope) : null;

  const enabledModulesCount = [
    value.projectsAndHistory,
    value.vocabularies,
    value.templatesAndPrompts,
    value.speakerProfiles,
    value.generalSettings,
    value.aiAndAsrConfigs,
    value.automationRules,
    value.mediaServers,
  ].filter(Boolean).length;
  const enabledCredCount = Object.values(value.credentials).filter(Boolean).length;

  const toggleModule = (key: SyncModuleKey, checked: boolean) => {
    onChange({
      ...value,
      [key]: checked,
    });
  };

  const toggleCredential = (key: SyncCredentialKey, checked: boolean) => {
    onChange({
      ...value,
      credentials: {
        ...value.credentials,
        [key]: checked,
      },
    });
  };

  const selectTemplate = (template: SyncScopeTemplateId) => {
    onChange(scopeFromTemplate(template));
    if (template !== 'privacy' && onSelectPresetShortcut) {
      onSelectPresetShortcut(template);
    }
  };

  const detailsContent = (
    <>
      <div className="sync-scope-note">
        <ShieldCheck size={14} />
        <span>
          {t('settings.sync.non_destructive_scope_note', {
            defaultValue:
              'Per-device filter: disabling an item only pauses syncing it on this device and never deletes existing cloud data.',
          })}
        </span>
      </div>

      <div className="sync-scope-grid">
        {SYNC_MODULES.map((mod) => (
          <React.Fragment key={mod.key}>
            <div className="sync-scope-toggle-row">
              <div className="sync-scope-toggle-meta">
                <span className="sync-scope-toggle-title">
                  {t(mod.labelKey, { defaultValue: mod.defaultLabel })}
                </span>
                {!compact && (
                  <span className="sync-scope-toggle-desc">
                    {t(mod.descKey, { defaultValue: mod.defaultDesc })}
                  </span>
                )}
              </div>
              <Switch
                id={`sync-scope-module-${mod.key}`}
                checked={Boolean(value[mod.key])}
                disabled={disabled}
                onChange={(checked) => toggleModule(mod.key, checked)}
              />
            </div>
            {mod.key === 'aiAndAsrConfigs' && Boolean(value.aiAndAsrConfigs) && (
              <div className="sync-scope-toggle-row" style={{ paddingLeft: 20 }}>
                <div className="sync-scope-toggle-meta">
                  <span className="sync-scope-toggle-title">
                    {t('settings.sync.scope_sync_active_engine_selections', {
                      defaultValue: 'Sync active engine & hardware selection',
                    })}
                  </span>
                  {!compact && (
                    <span className="sync-scope-toggle-desc">
                      {t('settings.sync.scope_sync_active_engine_selections_desc', {
                        defaultValue:
                          'Off by default so desktop GPU/local models stay independent from mobile. Providers & keys still sync.',
                      })}
                    </span>
                  )}
                </div>
                <Switch
                  id="sync-scope-module-syncActiveEngineSelections"
                  checked={Boolean(value.syncActiveEngineSelections)}
                  disabled={disabled}
                  onChange={(checked) =>
                    onChange({ ...value, syncActiveEngineSelections: checked })
                  }
                />
              </div>
            )}
          </React.Fragment>
        ))}
      </div>

      <div className="sync-credentials-subsection">
        <div className="sync-credentials-header">
          <KeyRound size={15} />
          <div>
            <strong>
              {t('settings.sync.credentials_section_title', {
                defaultValue: 'Encrypted Credentials & API Keys (HKDF Isolated)',
              })}
            </strong>
            <p className="sync-credentials-hint">
              {t('settings.sync.credentials_section_hint', {
                defaultValue:
                  'Sealed with a dedicated subkey derived from your Vault Key before upload. Only decrypted when enabled on a trusted device.',
              })}
            </p>
          </div>
        </div>
        <div className="sync-scope-grid">
          {SYNC_CREDENTIAL_SCOPES.map((cred) => (
            <div key={cred.key} className="sync-scope-toggle-row is-credential">
              <div className="sync-scope-toggle-meta">
                <span className="sync-scope-toggle-title">
                  {t(cred.labelKey, { defaultValue: cred.defaultLabel })}
                  {!cred.recommendedDefault && (
                    <span className="sync-scope-optional-tag">
                      {t('common.optional', { defaultValue: 'Optional' })}
                    </span>
                  )}
                </span>
                {!compact && (
                  <span className="sync-scope-toggle-desc">
                    {t(cred.descKey, { defaultValue: cred.defaultDesc })}
                  </span>
                )}
              </div>
              <Switch
                id={`sync-scope-cred-${cred.key}`}
                checked={Boolean(value.credentials[cred.key])}
                disabled={disabled}
                onChange={(checked) => toggleCredential(cred.key, checked)}
              />
            </div>
          ))}
        </div>
      </div>
    </>
  );

  return (
    <div className={`sync-scope-matrix ${compact ? 'is-compact' : ''}`}>
      {showTemplates && (
        <div className="sync-preset-cards" role="group" aria-label="Sync templates">
          {PRESET_CARDS.map((card) => {
            const isActive = activeTemplate === card.id;
            const isCurrent = Boolean(
              committedScope &&
                (committedTemplate === card.id ||
                  (committedTemplate === 'custom' &&
                    committedPreset === card.id &&
                    !hasPendingChanges))
            );
            const isPending = isActive && hasPendingChanges;
            return (
              <button
                key={card.id}
                type="button"
                disabled={disabled}
                className={`sync-preset-card ${isActive ? 'active' : ''}`}
                onClick={() => selectTemplate(card.id)}
              >
                <span className="sync-preset-card-title">
                  {t(card.titleKey, { defaultValue: card.defaultTitle })}
                  {card.recommended && (
                    <span className="sync-scope-tag is-badge">
                      {t('common.recommended', { defaultValue: 'Recommended' })}
                    </span>
                  )}
                  {isCurrent && (
                    <span className="sync-scope-tag is-current">
                      {t('settings.sync.preset_current_tag', { defaultValue: 'Current' })}
                    </span>
                  )}
                  {isPending && (
                    <span className="sync-scope-tag is-pending">
                      {t('settings.sync.preset_pending_tag', { defaultValue: 'Pending' })}
                    </span>
                  )}
                </span>
                <span className="sync-preset-card-desc">
                  {t(card.descKey, { defaultValue: card.defaultDesc })}
                </span>
              </button>
            );
          })}
        </div>
      )}

      {collapsibleDetails ? (
        <div className="sync-custom-scope-drawer">
          <button
            type="button"
            className="sync-custom-scope-toggle"
            onClick={() => setDetailsOpen((prev) => !prev)}
            aria-expanded={detailsOpen}
          >
            <Sliders size={14} />
            <span>
              {t('settings.sync.customize_modules_secrets_count', {
                defaultValue:
                  'Customize Modules & Encrypted Secrets ({{modules}}/8 modules · {{creds}}/4 keys)',
                modules: enabledModulesCount,
                creds: enabledCredCount,
              })}
            </span>
          </button>
          {detailsOpen && <div className="sync-custom-scope-content">{detailsContent}</div>}
        </div>
      ) : (
        detailsContent
      )}

      {hasPendingChanges && onApply && onCancel && (
        <div
          className="sync-preset-action-bar"
          role="region"
          aria-label={t('settings.sync.preset', { defaultValue: 'Sync preset' })}
        >
          {actionTitle && (
            <div className="sync-preset-action-info">
              <span className={`sync-preset-action-icon${isShrink ? ' is-shrink' : ''}`}>
                {isShrink ? <AlertTriangle size={15} /> : <Layers size={15} />}
              </span>
              <div className="sync-preset-action-text">
                <span className="sync-preset-action-title">{actionTitle}</span>
                <span className="sync-preset-action-hint">
                  {t('settings.sync.non_destructive_scope_note', {
                    defaultValue:
                      'Per-device filter: disabling an item only pauses syncing it on this device and never deletes existing cloud data.',
                  })}
                </span>
              </div>
            </div>
          )}
          <div className="sync-preset-action-buttons">
            <Button tier="secondary" size="sm" disabled={applying} onClick={onCancel}>
              {t('common.cancel', { defaultValue: 'Cancel' })}
            </Button>
            <Button
              tier="primary"
              size="sm"
              loading={applying}
              leftIcon={<Check size={14} />}
              onClick={onApply}
              disabled={disabled || applying}
            >
              {applying
                ? t('settings.sync.updating_preset', { defaultValue: 'Updating...' })
                : t('settings.sync.apply_preset', { defaultValue: 'Apply preset change' })}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}
