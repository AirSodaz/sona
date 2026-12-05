import { KeyRound, ShieldCheck } from 'lucide-react';
import type React from 'react';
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
}

const PRESET_CARDS: Array<{
  id: SyncPresetV1;
  titleKey: string;
  defaultTitle: string;
  descKey: string;
  defaultDesc: string;
  badge?: string;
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
    defaultDesc: 'Content, settings & AI/ASR keys (Recommended)',
  },
  {
    id: 'full',
    titleKey: 'settings.sync.preset_full',
    defaultTitle: 'Full',
    descKey: 'settings.sync.preset_full_desc',
    defaultDesc: 'Everything including automation, servers & all secrets',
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
}: SyncScopeMatrixProps): React.JSX.Element {
  const { t } = useTranslation();
  const activeTemplate = matchedScopeTemplate(value);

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

  return (
    <div className={`sync-scope-matrix ${compact ? 'is-compact' : ''}`}>
      <div className="sync-preset-cards" role="group" aria-label="Sync templates">
        {PRESET_CARDS.map((card) => {
          const isActive = activeTemplate === card.id;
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
              </span>
              <span className="sync-preset-card-desc">
                {t(card.descKey, { defaultValue: card.defaultDesc })}
              </span>
            </button>
          );
        })}
        <button
          type="button"
          disabled={disabled}
          className={`sync-preset-card ${activeTemplate === 'privacy' ? 'active' : ''}`}
          onClick={() => selectTemplate('privacy')}
        >
          <span className="sync-preset-card-title">
            {t('settings.sync.preset_privacy', { defaultValue: 'No Secrets' })}
          </span>
          <span className="sync-preset-card-desc">
            {t('settings.sync.preset_privacy_desc', {
              defaultValue: 'Standard workspace & settings without API keys',
            })}
          </span>
        </button>
      </div>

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
          <div key={mod.key} className="sync-scope-toggle-row">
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

      {hasPendingChanges && onApply && onCancel && (
        <div className="sync-preset-action-bar">
          <Button tier="primary" size="sm" loading={applying} onClick={onApply}>
            {t('settings.sync.apply_scope_change', { defaultValue: 'Apply preset change' })}
          </Button>
          <Button tier="ghost" size="sm" disabled={applying} onClick={onCancel}>
            {t('common.cancel', { defaultValue: 'Cancel' })}
          </Button>
        </div>
      )}
    </div>
  );
}
