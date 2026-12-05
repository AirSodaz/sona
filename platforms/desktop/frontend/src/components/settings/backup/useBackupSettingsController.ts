import React from 'react';
import { useTranslation } from 'react-i18next';
import {
  applyImportBackup,
  backupService,
  disposePreparedImport,
} from '../../../services/backupService';
import { useBatchQueueStore } from '../../../stores/batchQueueStore';
import { useDialogStore } from '../../../stores/dialogStore';
import { useTranscriptRuntimeStore } from '../../../stores/transcriptRuntimeStore';
import type { PreparedBackupImport } from '../../../types/backup';
import { defaultSyncCredentialScopes, type SyncCredentialScopes } from '../../../types/sync';
import { extractErrorMessage } from '../../../utils/errorUtils';
import { buildBackupImportDetails, runPreparedBackupImportFlow } from './backupImportFlow';

export type BackupBusyAction = 'export' | 'import';

export const preparedBackupImportActions = {
  apply: applyImportBackup,
  dispose: disposePreparedImport,
};

interface UseBackupSettingsControllerResult {
  backupBlockerHint: string;
  busyAction: BackupBusyAction | null;
  isBackupBlocked: boolean;
  includeCredentials: boolean;
  setIncludeCredentials: (include: boolean) => void;
  credentialScopes: SyncCredentialScopes;
  setCredentialScopes: (scopes: SyncCredentialScopes) => void;
  handleExportBackup: () => Promise<void>;
  handleImportBackup: () => Promise<void>;
}

function isBackupPasswordRequiredError(error: unknown): boolean {
  const message = extractErrorMessage(error).toLowerCase();
  return (
    message.includes('requires a password') ||
    message.includes('encrypted and requires') ||
    message.includes('passwordrequired')
  );
}

export function useBackupSettingsController(): UseBackupSettingsControllerResult {
  const { t } = useTranslation();
  const alert = useDialogStore((state) => state.alert);
  const confirm = useDialogStore((state) => state.confirm);
  const prompt = useDialogStore((state) => state.prompt);
  const showError = useDialogStore((state) => state.showError);
  const isRecording = useTranscriptRuntimeStore((state) => state.isRecording);
  const hasBlockingQueueItems = useBatchQueueStore((state) =>
    state.queueItems.some((item) => item.status === 'pending' || item.status === 'processing')
  );
  const [busyAction, setBusyAction] = React.useState<BackupBusyAction | null>(null);
  const [includeCredentials, setIncludeCredentials] = React.useState(false);
  const [credentialScopes, setCredentialScopes] = React.useState<SyncCredentialScopes>(() =>
    defaultSyncCredentialScopes('standard')
  );

  const blocker = isRecording ? 'recording' : hasBlockingQueueItems ? 'batch' : null;
  const backupBlockerHint =
    blocker === 'recording'
      ? t('settings.backup.blocked_recording', {
          defaultValue: 'Stop Live Record before exporting or importing backups.',
        })
      : blocker === 'batch'
        ? t('settings.backup.blocked_batch', {
            defaultValue:
              'Wait for Batch Import to finish or clear pending items before exporting or importing backups.',
          })
        : t('settings.backup.advanced_hint', {
            defaultValue: 'Export or replace local data using a complete recovery archive.',
          });

  const runAction = React.useCallback(
    async (action: BackupBusyAction, task: () => Promise<void>) => {
      setBusyAction(action);
      try {
        await task();
      } finally {
        setBusyAction(null);
      }
    },
    []
  );

  const reportError = React.useCallback(
    (code: string, messageKey: string, cause: unknown) =>
      showError({
        code,
        messageKey,
        cause,
        titleKey: 'settings.backup.error_title',
      }),
    [showError]
  );

  const confirmImport = React.useCallback(
    async (prepared: PreparedBackupImport) =>
      confirm(
        t('settings.backup.import_confirm_message', {
          defaultValue: 'Import this backup and replace the current local data?',
        }),
        {
          title: t('settings.backup.import_confirm_title', {
            defaultValue: 'Replace current data',
          }),
          details: buildBackupImportDetails(t, prepared.manifest),
          confirmLabel: t('settings.backup.import_button', { defaultValue: 'Import Backup' }),
          cancelLabel: t('common.cancel'),
        }
      ),
    [confirm, t]
  );

  const handleExportBackup = React.useCallback(
    async () =>
      runAction('export', async () => {
        try {
          let encryptionPassword: string | undefined;
          if (includeCredentials) {
            const entered = await prompt(
              t('settings.backup.export_password_prompt', {
                defaultValue:
                  'Enter an encryption password to protect API keys & secrets inside this backup archive:',
              }),
              {
                title: t('settings.backup.export_password_title', {
                  defaultValue: 'Encrypt Backup Archive',
                }),
                inputPlaceholder: t('settings.backup.password_placeholder', {
                  defaultValue: 'Backup encryption password',
                }),
                inputType: 'password',
                confirmLabel: t('common.continue', { defaultValue: 'Continue' }),
                cancelLabel: t('common.cancel'),
              }
            );
            if (!entered?.trim()) {
              return;
            }
            encryptionPassword = entered;
          }

          const result = await backupService.exportBackup({
            includeCredentials,
            encryptionPassword,
            credentialScopes: includeCredentials ? credentialScopes : undefined,
          });
          if (result) {
            await alert(
              t('settings.backup.export_success', {
                defaultValue: 'Backup archive created successfully.',
              }),
              {
                variant: 'success',
                details: result.archivePath,
              }
            );
          }
        } catch (error) {
          await reportError('backup.export_failed', 'errors.backup.export_failed', error);
        }
      }),
    [alert, credentialScopes, includeCredentials, prompt, reportError, runAction, t]
  );

  const prepareImportWithOptionalPassword = React.useCallback(async () => {
    const hasPicker = typeof backupService.pickImportArchivePath === 'function';
    const archivePath = hasPicker ? await backupService.pickImportArchivePath() : undefined;
    if (hasPicker && !archivePath) {
      return null;
    }

    const prepareArgs = archivePath ? { archivePath } : undefined;
    const initial = await backupService.prepareImportBackup(prepareArgs).catch(async (error) => {
      if (!isBackupPasswordRequiredError(error)) {
        throw error;
      }
      const password = await prompt(
        t('settings.backup.import_password_prompt', {
          defaultValue: 'This backup archive is encrypted. Enter its password to unlock:',
        }),
        {
          title: t('settings.backup.import_password_title', {
            defaultValue: 'Unlock Encrypted Backup',
          }),
          inputPlaceholder: t('settings.backup.password_placeholder', {
            defaultValue: 'Backup encryption password',
          }),
          inputType: 'password',
          confirmLabel: t('settings.backup.unlock_button', { defaultValue: 'Unlock' }),
          cancelLabel: t('common.cancel'),
        }
      );
      if (!password) {
        return null;
      }
      return backupService.prepareImportBackup({
        ...(archivePath ? { archivePath } : {}),
        password,
      });
    });
    return initial;
  }, [prompt, t]);

  const handleImportBackup = React.useCallback(
    async () =>
      runAction('import', async () => {
        await runPreparedBackupImportFlow({
          prepare: prepareImportWithOptionalPassword,
          confirm: confirmImport,
          ...preparedBackupImportActions,
          alertSuccess: () =>
            alert(
              t('settings.backup.import_success', {
                defaultValue: 'Backup archive imported successfully.',
              }),
              { variant: 'success' }
            ),
          onError: (error) =>
            reportError('backup.import_failed', 'errors.backup.import_failed', error),
        });
      }),
    [alert, confirmImport, prepareImportWithOptionalPassword, reportError, runAction, t]
  );

  return {
    backupBlockerHint,
    busyAction,
    isBackupBlocked: blocker !== null,
    includeCredentials,
    setIncludeCredentials,
    credentialScopes,
    setCredentialScopes,
    handleExportBackup,
    handleImportBackup,
  };
}
