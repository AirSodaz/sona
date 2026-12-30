import { KeyRound, Shield } from 'lucide-react';
import type React from 'react';
import { useTranslation } from 'react-i18next';
import type { SyncCredentialScopes } from '../../../types/sync';
import { Switch } from '../../Switch';
import { Button } from '../../ui/Button';
import { SettingsItem } from '../SettingsLayout';
import { SYNC_CREDENTIAL_SCOPES, type SyncCredentialKey } from '../sync/syncScope';
import type { BackupBusyAction } from './useBackupSettingsController';

interface BackupArchiveActionsProps {
  busyAction: BackupBusyAction | null;
  isBackupBlocked: boolean;
  includeCredentials?: boolean;
  onChangeIncludeCredentials?: (include: boolean) => void;
  credentialScopes?: SyncCredentialScopes;
  onChangeCredentialScopes?: (scopes: SyncCredentialScopes) => void;
  onExport: () => Promise<void>;
  onImport: () => Promise<void>;
}

/**
 * Renders local backup archive export/import actions with optional encrypted v5 credential inclusion.
 */
export function BackupArchiveActions({
  busyAction,
  isBackupBlocked,
  includeCredentials = false,
  onChangeIncludeCredentials,
  credentialScopes,
  onChangeCredentialScopes,
  onExport,
  onImport,
}: BackupArchiveActionsProps): React.JSX.Element {
  const { t } = useTranslation();
  const isActionDisabled = busyAction !== null || isBackupBlocked;

  const toggleCredentialScope = (key: SyncCredentialKey, checked: boolean) => {
    if (!credentialScopes || !onChangeCredentialScopes) {
      return;
    }
    onChangeCredentialScopes({
      ...credentialScopes,
      [key]: checked,
    });
  };

  return (
    <>
      {onChangeIncludeCredentials && (
        <SettingsItem
          title={t('settings.backup.include_credentials_title', {
            defaultValue: 'Include API keys & secrets (Password Encrypted)',
          })}
          hint={t('settings.backup.include_credentials_hint', {
            defaultValue:
              'When enabled, you will set an encryption password to seal the entire backup archive (Argon2id + XChaCha20-Poly1305) so secrets can be restored safely.',
          })}
        >
          <Switch
            id="backup-include-credentials-switch"
            checked={includeCredentials}
            disabled={isActionDisabled}
            onChange={onChangeIncludeCredentials}
          />
        </SettingsItem>
      )}

      {includeCredentials && credentialScopes && onChangeCredentialScopes && (
        <div className="sync-backup-cred-scopes">
          <div className="sync-backup-cred-scopes-header">
            <KeyRound size={14} />
            <span>
              {t('settings.backup.credential_categories', {
                defaultValue: 'Secrets to include in encrypted archive',
              })}
            </span>
          </div>
          <div className="sync-scope-grid">
            {SYNC_CREDENTIAL_SCOPES.map((item) => (
              <div key={item.key} className="sync-scope-toggle-row is-credential">
                <span className="sync-scope-toggle-title">
                  {t(item.labelKey, { defaultValue: item.defaultLabel })}
                </span>
                <Switch
                  id={`backup-cred-scope-${item.key}`}
                  checked={Boolean(credentialScopes[item.key])}
                  disabled={isActionDisabled}
                  onChange={(checked) => toggleCredentialScope(item.key, checked)}
                />
              </div>
            ))}
          </div>
        </div>
      )}

      <SettingsItem
        title={t('settings.backup.export_title', { defaultValue: 'Export Backup' })}
        hint={
          includeCredentials
            ? t('settings.backup.export_encrypted_hint', {
                defaultValue:
                  'Create a password-encrypted backup archive containing config, workspace, light history, automation, and selected secrets.',
              })
            : t('settings.backup.export_hint', {
                defaultValue:
                  'Create one .tar.bz2 archive containing config, workspace, light history transcripts, summaries, automation state, and LLM usage statistics. Audio files, onboarding, current project, and secrets are excluded.',
              })
        }
      >
        <Button
          tier="secondary"
          loading={busyAction === 'export'}
          onClick={onExport}
          disabled={isActionDisabled}
        >
          {includeCredentials && <Shield size={14} style={{ marginRight: 6 }} />}
          {busyAction === 'export'
            ? t('settings.backup.export_busy', { defaultValue: 'Exporting...' })
            : t('settings.backup.export_button', { defaultValue: 'Export Backup' })}
        </Button>
      </SettingsItem>

      <SettingsItem
        title={t('settings.backup.import_title', { defaultValue: 'Import Backup' })}
        hint={t('settings.backup.import_hint', {
          defaultValue:
            'Replace the current config, workspace, light history, automation state, and LLM usage statistics from a backup archive. Password-encrypted archives prompt for your password.',
        })}
      >
        <Button
          tier="secondary"
          loading={busyAction === 'import'}
          onClick={onImport}
          disabled={isActionDisabled}
        >
          {busyAction === 'import'
            ? t('settings.backup.import_busy', { defaultValue: 'Importing...' })
            : t('settings.backup.import_button', { defaultValue: 'Import Backup' })}
        </Button>
      </SettingsItem>
    </>
  );
}
