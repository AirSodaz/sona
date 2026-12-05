import {
  AlertCircle,
  AlertTriangle,
  ArrowUpRight,
  Check,
  Clock,
  Copy,
  Download,
  Eye,
  EyeOff,
  KeyRound,
  Layers,
  Link2,
  Lock,
  Pause,
  Play,
  QrCode,
  RefreshCw,
  ShieldCheck,
  Sliders,
  Sparkles,
  Trash2,
  Unplug,
} from 'lucide-react';
import React from 'react';
import { useTranslation } from 'react-i18next';
import {
  hasSavedProviderCredential as fetchHasSavedProviderCredential,
  getSyncPairingInfo,
} from '../../../services/tauri/sync';
import { useDialogStore } from '../../../stores/dialogStore';
import type {
  PairingBundle,
  PairingSecretMode,
  SyncCreatePairingBundleRequest,
  SyncPairingInfo,
  SyncPresetV1,
  SyncScopeConfig,
  SyncStatusSnapshot,
  SyncUnlockRecoveryRequest,
  SyncUnlockRequest,
} from '../../../types/sync';
import { Modal } from '../../Modal';
import { Switch } from '../../Switch';
import { Button } from '../../ui/Button';
import { Tooltip } from '../../ui/Tooltip';
import { SettingsAccordion, SettingsItem, SettingsSection } from '../SettingsLayout';
import { PasswordInput } from './PasswordInput';
import { SyncScopeMatrix } from './SyncScopeMatrix';
import {
  encodeS3SyncPairingToken,
  encodeSyncPairingToken,
  generatePairingQrDataUrl,
} from './syncPairing';
import { isPresetShrink } from './syncPreset';
import {
  isSyncScopeEqual,
  matchedScopeTemplate,
  resolveScopeFromStatus,
  scopeFromTemplate,
} from './syncScope';

export interface SettingsSyncNavRequest {
  requestId: number;
  targetId?: string;
}

interface SyncConnectedPanelProps {
  busyAction: string | null;
  recoveryKey: string | null;
  status: SyncStatusSnapshot;
  navRequest?: SettingsSyncNavRequest;
  onChangeMasterPassword: (currentPassword: string, nextPassword: string) => Promise<void>;
  onChangePreset: (preset: SyncPresetV1) => Promise<void>;
  onUpdateScope?: (scope: SyncScopeConfig) => Promise<void>;
  onCreatePairingBundle?: (request: SyncCreatePairingBundleRequest) => Promise<PairingBundle>;
  hasSavedProviderCredential?: () => Promise<boolean>;
  onCopyRecoveryKey: () => Promise<void>;
  onDisconnect: () => Promise<void>;
  onExportRecoveryKey: () => Promise<void>;
  onGenerateRecoveryKey: () => Promise<void>;
  onLock: () => Promise<void>;
  onRunNow: () => Promise<void>;
  onSetPaused: (paused: boolean) => Promise<void>;
  onUnlock: (request: SyncUnlockRequest) => Promise<void>;
  onUnlockWithRecovery: (request: SyncUnlockRecoveryRequest) => Promise<void>;
  conflictCenterSlot?: React.ReactNode;
  onDeleteRecoveryKey?: () => void;
}

function formatFriendlyTime(
  value: number | null,
  fallback: string,
  t: (key: string, options?: Record<string, unknown>) => string
): string {
  if (!value) return fallback;
  const now = Date.now();
  const diff = now - value;
  if (diff < 0)
    return new Date(value).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  if (diff < 60_000) return t('settings.sync.just_now', { defaultValue: 'Just now' });
  if (diff < 3600_000) {
    const mins = Math.floor(diff / 60_000);
    return t('settings.sync.minutes_ago', { defaultValue: '{{count}}m ago', count: mins });
  }
  if (diff < 86400_000) {
    const hours = Math.floor(diff / 3600_000);
    return t('settings.sync.hours_ago', { defaultValue: '{{count}}h ago', count: hours });
  }
  return new Date(value).toLocaleDateString([], {
    month: 'numeric',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  });
}
function formatPartiallyMaskedKey(key: string): string {
  if (!key) return '';
  const trimmed = key.trim();
  if (trimmed.length <= 10) {
    return `${trimmed.slice(0, 2)}••••${trimmed.slice(-2)}`;
  }
  const prefix = trimmed.slice(0, 6);
  const suffix = trimmed.slice(-4);
  return `${prefix}••••••••••••••••${suffix}`;
}

export function SyncConnectedPanel({
  busyAction,
  recoveryKey,
  status,
  navRequest,
  onChangeMasterPassword,
  onChangePreset,
  onUpdateScope,
  onCreatePairingBundle,
  hasSavedProviderCredential: hasSavedProviderCredentialProp,
  onCopyRecoveryKey,
  onDisconnect,
  onExportRecoveryKey,
  onGenerateRecoveryKey,
  onLock,
  onRunNow,
  onSetPaused,
  onUnlock,
  onUnlockWithRecovery,
  conflictCenterSlot,
  onDeleteRecoveryKey,
}: SyncConnectedPanelProps): React.JSX.Element {
  const { t } = useTranslation();
  const confirm = useDialogStore((state) => state.confirm);
  const [unlockMode, setUnlockMode] = React.useState<'password' | 'recovery'>('password');
  const [providerPassword, setProviderPassword] = React.useState('');
  const [savedProviderSecret, setSavedProviderSecret] = React.useState(false);
  const [showManualProviderPassword, setShowManualProviderPassword] = React.useState(false);
  const [masterPassword, setMasterPassword] = React.useState('');
  const [recoveryInput, setRecoveryInput] = React.useState('');
  const committedScope = React.useMemo(() => resolveScopeFromStatus(status), [status]);
  const [userSelectedScope, setUserSelectedScope] = React.useState<SyncScopeConfig | null>(null);
  const [showCustomScopeMatrix, setShowCustomScopeMatrix] = React.useState(false);
  const selectedScope = userSelectedScope ?? committedScope;
  const matchedSelectedTemplate = matchedScopeTemplate(selectedScope);
  const selectedPreset: SyncPresetV1 =
    matchedSelectedTemplate === 'content' ||
    matchedSelectedTemplate === 'standard' ||
    matchedSelectedTemplate === 'full'
      ? matchedSelectedTemplate
      : (status.preset ?? 'standard');
  const hasScopeChanges = !isSyncScopeEqual(selectedScope, committedScope);
  const getPresetLabel = React.useCallback(
    (presetId: SyncPresetV1 | null): string => {
      switch (presetId) {
        case 'content':
          return t('settings.sync.preset_content', { defaultValue: 'Content' });
        case 'standard':
          return t('settings.sync.preset_standard', { defaultValue: 'Standard' });
        case 'full':
          return t('settings.sync.preset_full', { defaultValue: 'Full' });
        default:
          return '';
      }
    },
    [t]
  );

  const handleApplyPreset = React.useCallback(async () => {
    try {
      if (onUpdateScope) {
        await onUpdateScope(selectedScope);
      } else {
        await onChangePreset(selectedPreset);
      }
      setUserSelectedScope(null);
    } catch {
      // Retain selection if failed so user can retry or cancel
    }
  }, [onChangePreset, onUpdateScope, selectedPreset, selectedScope]);
  const [currentPassword, setCurrentPassword] = React.useState('');
  const [nextPassword, setNextPassword] = React.useState('');
  const [confirmPassword, setConfirmPassword] = React.useState('');
  const [passwordError, setPasswordError] = React.useState<string | null>(null);
  const [passwordChangeMode, setPasswordChangeMode] = React.useState<'password' | 'recovery'>(
    'password'
  );
  // Pairing Modal state
  const [showPairingModal, setShowPairingModal] = React.useState(false);
  const [pairingSecretMode, setPairingSecretMode] = React.useState<PairingSecretMode>('pin');
  const [pairingIncludeSecret, setPairingIncludeSecret] = React.useState(true);
  const [pairingMasterPassword, setPairingMasterPassword] = React.useState('');
  const [generatedBundle, setGeneratedBundle] = React.useState<PairingBundle | null>(null);
  const [pairingQrDataUrl, setPairingQrDataUrl] = React.useState<string | null>(null);
  const [copiedToken, setCopiedToken] = React.useState(false);
  const [copiedKey, setCopiedKey] = React.useState(false);
  const [pairingInfo, setPairingInfo] = React.useState<SyncPairingInfo | null>(null);
  const [isKeyRevealed, setIsKeyRevealed] = React.useState(false);
  const [securityOpen, setSecurityOpen] = React.useState(
    () =>
      Boolean(recoveryKey) ||
      navRequest?.targetId === 'settings-sync-recovery-key' ||
      navRequest?.targetId === 'settings-sync-encryption'
  );
  const navRequestId = navRequest?.requestId;
  const navTargetId = navRequest?.targetId;

  React.useEffect(() => {
    if (recoveryKey) {
      setSecurityOpen(true);
    }
  }, [recoveryKey]);

  React.useEffect(() => {
    if (
      navRequestId !== undefined &&
      (navTargetId === 'settings-sync-recovery-key' || navTargetId === 'settings-sync-encryption')
    ) {
      setSecurityOpen(true);
    }
  }, [navRequestId, navTargetId]);

  React.useEffect(() => {
    if (!status.vaultId) {
      setPairingInfo(null);
      return;
    }
    let active = true;
    const loader =
      typeof getSyncPairingInfo === 'function' ? getSyncPairingInfo() : Promise.resolve(null);
    loader
      .then((info) => {
        if (active && info) {
          setPairingInfo(info);
        }
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [status.vaultId]);

  React.useEffect(() => {
    if (status.state !== 'locked') {
      setSavedProviderSecret(false);
      setShowManualProviderPassword(false);
      return;
    }
    let active = true;
    const check = hasSavedProviderCredentialProp ?? fetchHasSavedProviderCredential;
    if (typeof check !== 'function') {
      return;
    }
    Promise.resolve(check())
      .then((saved) => {
        if (active) {
          setSavedProviderSecret(Boolean(saved));
        }
      })
      .catch(() => {
        if (active) {
          setSavedProviderSecret(false);
        }
      });
    return () => {
      active = false;
    };
  }, [hasSavedProviderCredentialProp, status.state]);

  React.useEffect(() => {
    const activeToken = generatedBundle?.token ?? '';
    if (!showPairingModal || !activeToken) {
      setPairingQrDataUrl(null);
      return;
    }
    let active = true;
    void generatePairingQrDataUrl(activeToken)
      .then((url) => {
        if (active) {
          setPairingQrDataUrl(url);
        }
      })
      .catch(() => {
        if (active) {
          setPairingQrDataUrl(null);
        }
      });
    return () => {
      active = false;
    };
  }, [generatedBundle?.token, showPairingModal]);

  const handleGenerateEncryptedPairing = async () => {
    if (!onCreatePairingBundle) return;
    try {
      const bundle = await onCreatePairingBundle({
        mode: pairingSecretMode,
        includeProviderSecret: pairingIncludeSecret,
        ...(pairingSecretMode === 'master_password'
          ? { masterPassword: pairingMasterPassword }
          : {}),
      });
      setGeneratedBundle(bundle);
    } catch {
      // Error dialog shown by controller
    }
  };
  const serverUrl = pairingInfo?.serverUrl;
  const serverHost = React.useMemo(() => {
    if (!serverUrl) return null;
    try {
      return new URL(serverUrl).host;
    } catch {
      return null;
    }
  }, [serverUrl]);

  const isBusy = busyAction !== null || status.state === 'syncing';
  const handleDeleteRecoveryKey = async () => {
    const confirmed = await confirm(
      t('settings.sync.delete_recovery_key_confirm_message', {
        defaultValue:
          'Delete this recovery key from display? Make sure you have backed it up safely.',
      }),
      {
        title: t('settings.sync.delete_recovery_key_confirm_title', {
          defaultValue: 'Delete Recovery Key',
        }),
        confirmLabel: t('common.delete', { defaultValue: 'Delete' }),
        cancelLabel: t('common.cancel', { defaultValue: 'Cancel' }),
      }
    );
    if (confirmed) {
      onDeleteRecoveryKey?.();
    }
  };

  const stateLabel = t(`settings.sync.status_${status.state}`, {
    defaultValue: status.state,
  });
  const retryLabel = formatFriendlyTime(
    status.nextRetryAtMs ?? null,
    t('settings.sync.not_scheduled', { defaultValue: 'Not scheduled' }),
    t
  );

  // Generate pairing token for the current vault
  const pairingToken = React.useMemo(() => {
    if (!status.vaultId) return '';
    if (pairingInfo?.providerId === 's3' || pairingInfo?.endpoint) {
      return encodeS3SyncPairingToken(
        {
          endpoint: pairingInfo?.endpoint || '',
          region: pairingInfo?.region || 'us-east-1',
          bucket: pairingInfo?.bucket || '',
          remoteRoot: pairingInfo?.remoteRoot || 'sona',
          accessKeyId: pairingInfo?.accessKeyId || '',
          secretAccessKey: '',
          forcePathStyle: pairingInfo?.forcePathStyle ?? false,
        },
        status.vaultId,
        false
      );
    }
    return encodeSyncPairingToken(
      {
        serverUrl: pairingInfo?.serverUrl || '',
        remoteRoot: pairingInfo?.remoteRoot || 'Sona',
        username: pairingInfo?.username || '',
        password: '',
      },
      status.vaultId,
      false
    );
  }, [status.vaultId, pairingInfo]);

  const displayedPairingToken = generatedBundle?.token || pairingToken;

  const handleCopyPairingToken = async () => {
    if (displayedPairingToken && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(displayedPairingToken);
      setCopiedToken(true);
      setTimeout(() => setCopiedToken(false), 2000);
    }
  };

  const handleCopyKeyWithFeedback = async () => {
    await onCopyRecoveryKey();
    setCopiedKey(true);
    setTimeout(() => setCopiedKey(false), 2000);
  };

  if (status.state === 'locked') {
    const needsProviderPassword = !savedProviderSecret || showManualProviderPassword;
    const canUnlock =
      (!needsProviderPassword || providerPassword.length > 0) &&
      (unlockMode === 'password' ? masterPassword.length > 0 : recoveryInput.length > 0);
    const effectiveProviderPassword = needsProviderPassword ? providerPassword : '';
    return (
      <form
        className="sync-form sync-unlock-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (unlockMode === 'password') {
            void onUnlock({ providerPassword: effectiveProviderPassword, masterPassword });
          } else {
            void onUnlockWithRecovery({
              providerPassword: effectiveProviderPassword,
              recoveryKey: recoveryInput,
            });
          }
        }}
      >
        <div className="sync-status-heading">
          <div className="sync-status-icon is-locked">
            <Lock size={20} />
          </div>
          <div>
            <strong>
              {t('settings.sync.locked_title', { defaultValue: 'Sync vault locked' })}
            </strong>
            <span style={{ fontSize: '0.8rem', color: 'var(--color-text-muted)' }}>
              {status.vaultId}
            </span>
          </div>
        </div>

        <div
          className="sync-segmented-control"
          role="tablist"
          aria-label={t('settings.sync.unlock_mode', { defaultValue: 'Unlock method' })}
        >
          <button
            type="button"
            role="tab"
            aria-selected={unlockMode === 'password'}
            className={`sync-segmented-btn${unlockMode === 'password' ? ' is-active' : ''}`}
            onClick={() => setUnlockMode('password')}
          >
            <KeyRound size={15} />
            <span>{t('settings.sync.master_password', { defaultValue: 'Master password' })}</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={unlockMode === 'recovery'}
            className={`sync-segmented-btn${unlockMode === 'recovery' ? ' is-active' : ''}`}
            onClick={() => setUnlockMode('recovery')}
          >
            <ShieldCheck size={15} />
            <span>{t('settings.sync.recovery_key', { defaultValue: 'Recovery key' })}</span>
          </button>
        </div>

        {needsProviderPassword ? (
          <SettingsItem
            title={t('settings.sync.provider_password', { defaultValue: 'WebDAV password' })}
            hint={t('settings.sync.provider_password_hint', {
              defaultValue: 'Enter your WebDAV application password',
            })}
          >
            <PasswordInput
              id="sync-unlock-provider-password"
              autoComplete="current-password"
              ariaLabel={t('settings.sync.provider_password', { defaultValue: 'WebDAV password' })}
              value={providerPassword}
              onChange={(event) => setProviderPassword(event.target.value)}
              disabled={isBusy}
              style={{ width: '260px' }}
            />
          </SettingsItem>
        ) : (
          <div className="sync-saved-secret-banner">
            <ShieldCheck size={15} />
            <span>
              {t('settings.sync.provider_secret_saved', {
                defaultValue:
                  'Storage credential is saved in your OS keychain — enter only your Master Password to unlock.',
              })}
            </span>
            <button
              type="button"
              className="sync-inline-link-btn"
              onClick={() => setShowManualProviderPassword(true)}
            >
              {t('settings.sync.change_provider_password_link', {
                defaultValue: 'Enter manually',
              })}
            </button>
          </div>
        )}

        {unlockMode === 'password' ? (
          <SettingsItem
            title={t('settings.sync.master_password', { defaultValue: 'Master password' })}
            hint={t('settings.sync.master_password_hint', {
              defaultValue: 'Enter your vault master password',
            })}
          >
            <PasswordInput
              id="sync-unlock-master-password"
              autoComplete="current-password"
              ariaLabel={t('settings.sync.master_password', { defaultValue: 'Master password' })}
              value={masterPassword}
              onChange={(event) => setMasterPassword(event.target.value)}
              disabled={isBusy}
              style={{ width: '260px' }}
            />
          </SettingsItem>
        ) : (
          <SettingsItem
            title={t('settings.sync.recovery_key', { defaultValue: 'Recovery key' })}
            hint={t('settings.sync.recovery_key_hint', {
              defaultValue: 'Enter your emergency recovery key',
            })}
          >
            <input
              id="sync-unlock-recovery-key"
              className="settings-input sync-monospace-input"
              type="password"
              autoComplete="off"
              spellCheck={false}
              value={recoveryInput}
              onChange={(event) => setRecoveryInput(event.target.value)}
              disabled={isBusy}
              style={{ width: '260px' }}
            />
          </SettingsItem>
        )}

        <div
          className="sync-status-actions"
          style={{
            justifyContent: 'space-between',
            alignItems: 'center',
            flexWrap: 'wrap',
            gap: '8px',
            paddingTop: '8px',
          }}
        >
          <Button
            tier="secondary"
            tone="danger"
            size="sm"
            leftIcon={<Unplug size={15} />}
            onClick={() => void onDisconnect()}
            disabled={isBusy}
          >
            {t('settings.sync.disconnect_action', { defaultValue: 'Disconnect' })}
          </Button>
          <Button
            type="submit"
            tier="primary"
            loading={busyAction === 'unlock'}
            leftIcon={<KeyRound size={16} />}
            disabled={isBusy || !canUnlock}
          >
            {busyAction === 'unlock'
              ? t('settings.sync.unlocking', { defaultValue: 'Unlocking...' })
              : t('settings.sync.unlock_action', { defaultValue: 'Unlock' })}
          </Button>
        </div>
      </form>
    );
  }

  return (
    <div className="sync-connected-panel">
      {/* Status Hero Card */}
      <div id="settings-sync-webdav" className={`sync-status-hero-card is-${status.state}`}>
        <div className="sync-hero-top-row">
          <div className="sync-hero-info">
            <div className="sync-hero-status-pill">
              <span className={`sync-status-dot is-${status.state}`} />
              <strong>{stateLabel}</strong>
              <span className="sync-hero-provider-tag">
                {status.providerId === 'webdav' ? 'WebDAV' : status.providerId || 'Encrypted'}
              </span>
              {status.conflictCount > 0 && (
                <span className="sync-conflict-badge">
                  <AlertTriangle size={12} />
                  {t('settings.sync.conflicts_count', {
                    defaultValue: '{{count}} conflicts',
                    count: status.conflictCount,
                  })}
                </span>
              )}
            </div>
            <div className="sync-hero-meta">
              <span>
                {t('settings.sync.vault_identifier_label', { defaultValue: 'Vault: ' })}
                <code>{status.vaultId}</code>
              </span>
              {serverHost && (
                <>
                  <span className="sync-meta-divider">·</span>
                  <Tooltip
                    content={pairingInfo?.serverUrl || undefined}
                    placement="top"
                    disabled={!pairingInfo?.serverUrl}
                  >
                    <span className="sync-hero-server-url">{serverHost}</span>
                  </Tooltip>
                </>
              )}
            </div>
          </div>

          <div className="sync-hero-actions">
            <Button
              id="settings-sync-pairing"
              tier="secondary"
              size="sm"
              leftIcon={<QrCode size={14} />}
              className="sync-pair-btn"
              onClick={() => setShowPairingModal(true)}
              disabled={isBusy}
            >
              {t('settings.sync.pair_device_action', { defaultValue: 'Pair new device' })}
            </Button>

            <Button
              tier="primary"
              size="sm"
              loading={status.state === 'syncing'}
              leftIcon={<RefreshCw size={14} />}
              className="sync-run-btn"
              onClick={() => void onRunNow()}
              disabled={isBusy || status.state === 'paused'}
            >
              {status.state === 'syncing'
                ? t('settings.sync.syncing', { defaultValue: 'Syncing...' })
                : t('settings.sync.run_now', { defaultValue: 'Sync now' })}
            </Button>

            <Button
              tier="secondary"
              size="sm"
              leftIcon={status.state === 'paused' ? <Play size={14} /> : <Pause size={14} />}
              onClick={() => void onSetPaused(status.state !== 'paused')}
              disabled={isBusy}
            >
              {status.state === 'paused'
                ? t('settings.sync.resume', { defaultValue: 'Resume' })
                : t('settings.sync.pause', { defaultValue: 'Pause' })}
            </Button>

            <Button
              tier="secondary"
              size="sm"
              leftIcon={<Lock size={14} />}
              onClick={() => void onLock()}
              disabled={isBusy}
            >
              {t('settings.sync.lock_action', { defaultValue: 'Lock' })}
            </Button>
          </div>
        </div>

        {/* Status Metrics Grid */}
        <div className="sync-metric-grid">
          <div className="sync-metric-card">
            <span className="sync-metric-label">
              <Clock size={13} />
              {t('settings.sync.last_success', { defaultValue: 'Last sync' })}
            </span>
            <strong className="sync-metric-value">
              {formatFriendlyTime(
                status.lastSuccessAtMs ?? null,
                t('settings.sync.never', { defaultValue: 'Never' }),
                t
              )}
            </strong>
          </div>

          <div className="sync-metric-card">
            <span className="sync-metric-label">
              <ArrowUpRight size={13} />
              {t('settings.sync.pending', { defaultValue: 'Pending upload' })}
            </span>
            <strong
              className={`sync-metric-value ${status.pendingOperationCount > 0 ? 'is-active' : ''}`}
            >
              {status.pendingOperationCount}
            </strong>
          </div>

          <div className="sync-metric-card">
            <span className="sync-metric-label">
              <Layers size={13} />
              {t('settings.sync.preset', { defaultValue: 'Sync scope' })}
            </span>
            <strong className="sync-metric-value">
              {t(`settings.sync.preset_${status.preset}`, { defaultValue: status.preset ?? '-' })}
            </strong>
          </div>

          <div className="sync-metric-card">
            <span className="sync-metric-label">
              <AlertTriangle size={13} />
              {t('settings.sync.conflicts', { defaultValue: 'Conflicts' })}
            </span>
            <strong
              className={`sync-metric-value ${status.conflictCount > 0 ? 'sync-text-warning' : ''}`}
            >
              {status.conflictCount}
            </strong>
          </div>

          {status.state === 'error' && (
            <div className="sync-metric-card sync-status-wide is-error-card">
              <span className="sync-metric-label">
                <AlertCircle size={13} />
                {t('settings.sync.next_retry', { defaultValue: 'Next retry' })}
              </span>
              <strong className="sync-metric-value">{retryLabel}</strong>
            </div>
          )}
        </div>

        {/* Error Banner */}
        {status.lastError && (
          <div className="sync-error-banner" role="alert">
            <div className="sync-error-banner-title">
              <AlertCircle size={15} />
              <strong>{status.lastError.code}</strong>
            </div>
            <span>{status.lastError.message}</span>
          </div>
        )}
      </div>

      {/* Section: Sync Scope */}
      <SettingsSection
        title={t('settings.sync.scope_selector_label', { defaultValue: 'Sync Scope' })}
        description={t('settings.sync.preset_hint', {
          defaultValue: 'Choose which data domains participate in cloud sync.',
        })}
      >
        <SettingsItem
          title={t('settings.sync.preset', { defaultValue: 'Sync preset' })}
          layout="vertical"
        >
          <div style={{ width: '100%', display: 'flex', flexDirection: 'column', gap: '12px' }}>
            <div
              className="settings-scenario-cards three-columns"
              style={{ width: '100%', padding: 0, background: 'transparent' }}
            >
              {[
                {
                  id: 'content' as const,
                  label: t('settings.sync.preset_content', { defaultValue: 'Content' }),
                  description: t('settings.sync.scope_transcripts_only', {
                    defaultValue: 'Transcripts & Projects',
                  }),
                },
                {
                  id: 'standard' as const,
                  label: t('settings.sync.preset_standard', { defaultValue: 'Standard' }),
                  description: t('settings.sync.scope_standard_desc', {
                    defaultValue: 'Transcripts, summaries, rules',
                  }),
                  badge: t('common.recommended', { defaultValue: 'Recommended' }),
                },
                {
                  id: 'full' as const,
                  label: t('settings.sync.preset_full', { defaultValue: 'Full' }),
                  description: t('settings.sync.scope_full_desc', {
                    defaultValue: 'Full workspace data',
                  }),
                },
              ].map((p) => {
                const isSelected = matchedSelectedTemplate === p.id;
                const isCurrent =
                  matchedScopeTemplate(committedScope) === p.id ||
                  (matchedScopeTemplate(committedScope) === 'custom' &&
                    status.preset === p.id &&
                    !hasScopeChanges);
                const isPending = isSelected && hasScopeChanges;
                return (
                  <button
                    key={p.id}
                    type="button"
                    className={`settings-scenario-card${isSelected ? ' active' : ''}`}
                    onClick={() => setUserSelectedScope(scopeFromTemplate(p.id))}
                    disabled={isBusy}
                  >
                    <span className="settings-scenario-card-icon">
                      <Layers size={18} />
                    </span>
                    <span className="settings-scenario-card-text">
                      <span className="settings-scenario-card-label">
                        {p.label}
                        {p.badge && <span className="sync-scope-tag is-badge">{p.badge}</span>}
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
                      <span className="settings-scenario-card-description">{p.description}</span>
                    </span>
                  </button>
                );
              })}
            </div>

            <div className="sync-custom-scope-drawer">
              <button
                type="button"
                className="sync-custom-scope-toggle"
                onClick={() => setShowCustomScopeMatrix((prev) => !prev)}
                aria-expanded={showCustomScopeMatrix}
              >
                <Sliders size={14} />
                <span>
                  {t('settings.sync.customize_modules_secrets', {
                    defaultValue: 'Customize Modules & Encrypted Secrets',
                  })}
                </span>
              </button>
              {showCustomScopeMatrix && (
                <div className="sync-custom-scope-content">
                  <SyncScopeMatrix
                    value={selectedScope}
                    onChange={(next) => setUserSelectedScope(next)}
                    disabled={isBusy}
                  />
                </div>
              )}
            </div>

            {hasScopeChanges &&
              (() => {
                const isShrink =
                  !onUpdateScope && status.preset
                    ? isPresetShrink(status.preset, selectedPreset)
                    : false;
                const currentLabel = getPresetLabel(status.preset ?? null);
                const targetLabel =
                  matchedSelectedTemplate === 'custom' || matchedSelectedTemplate === 'privacy'
                    ? t('settings.sync.preset_custom', { defaultValue: 'Custom' })
                    : getPresetLabel(selectedPreset);

                return (
                  <div
                    className="sync-preset-action-bar"
                    role="region"
                    aria-label={t('settings.sync.preset', { defaultValue: 'Sync preset' })}
                  >
                    <div className="sync-preset-action-info">
                      <span className={`sync-preset-action-icon${isShrink ? ' is-shrink' : ''}`}>
                        {isShrink ? <AlertTriangle size={15} /> : <Layers size={15} />}
                      </span>
                      <div className="sync-preset-action-text">
                        <span className="sync-preset-action-title">
                          {t('settings.sync.preset_change_desc', {
                            from: currentLabel,
                            to: targetLabel,
                            defaultValue: `Scope will change from "${currentLabel}" to "${targetLabel}"`,
                          })}
                        </span>
                        <span className="sync-preset-action-hint">
                          {t('settings.sync.non_destructive_scope_note', {
                            defaultValue:
                              'Per-device filter: disabling an item only pauses syncing it on this device and never deletes existing cloud data.',
                          })}
                        </span>
                      </div>
                    </div>
                    <div className="sync-preset-action-buttons">
                      <Button
                        tier="secondary"
                        size="sm"
                        onClick={() => setUserSelectedScope(null)}
                        disabled={isBusy}
                      >
                        {t('common.cancel', { defaultValue: 'Cancel' })}
                      </Button>
                      <Button
                        tier="primary"
                        size="sm"
                        loading={busyAction === 'change_preset' || busyAction === 'update_scope'}
                        leftIcon={<Check size={14} />}
                        onClick={() => void handleApplyPreset()}
                        disabled={isBusy}
                      >
                        {busyAction === 'change_preset' || busyAction === 'update_scope'
                          ? t('settings.sync.updating_preset', { defaultValue: 'Updating...' })
                          : t('settings.sync.apply_preset', {
                              defaultValue: 'Apply preset change',
                            })}
                      </Button>
                    </div>
                  </div>
                );
              })()}
          </div>
        </SettingsItem>
      </SettingsSection>

      {/* Advanced Security & Key Accordion */}
      <SettingsSection id="settings-sync-encryption">
        <SettingsAccordion
          isOpen={securityOpen}
          onToggle={() => setSecurityOpen((value) => !value)}
          title={
            <div className="settings-accordion-copy">
              <div className="settings-accordion-copy-title sync-security-title">
                <ShieldCheck size={16} />
                <span>
                  {t('settings.sync.security_title', { defaultValue: 'Vault Security & Recovery' })}
                </span>
              </div>
              <div className="settings-accordion-copy-hint">
                {t('settings.sync.security_hint', {
                  defaultValue: 'Manage your encryption password and emergency recovery keys.',
                })}
              </div>
            </div>
          }
        >
          <div className="sync-security-panel">
            {/* Recovery Key Management */}
            <SettingsItem
              id={!recoveryKey ? 'settings-sync-recovery-key' : undefined}
              title={t('settings.sync.recovery_key_manage_title', {
                defaultValue: 'Emergency Recovery Key',
              })}
              hint={t('settings.sync.recovery_key_manage_hint', {
                defaultValue: 'Used to recover your data if you forget the master password.',
              })}
            >
              <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap' }}>
                <Button
                  tier="secondary"
                  size="sm"
                  leftIcon={<Sparkles size={14} />}
                  onClick={() => void onGenerateRecoveryKey()}
                  disabled={isBusy}
                >
                  {t('settings.sync.regenerate_key_action', { defaultValue: 'Generate new key' })}
                </Button>
                <Button
                  tier="secondary"
                  size="sm"
                  leftIcon={<Lock size={14} />}
                  onClick={() => void onLock()}
                  disabled={isBusy}
                >
                  {t('settings.sync.lock_and_test_recovery_action', {
                    defaultValue: 'Lock & test recovery key',
                  })}
                </Button>
              </div>
            </SettingsItem>

            {recoveryKey && (
              <div id="settings-sync-recovery-key" className="sync-recovery-output-card">
                <div className="sync-recovery-card-header">
                  <ShieldCheck size={16} />
                  <strong>
                    {t('settings.sync.new_recovery_key_title', {
                      defaultValue: 'Active Recovery Key',
                    })}
                  </strong>
                </div>
                <p>
                  {t('settings.sync.recovery_key_save_warning', {
                    defaultValue:
                      'Save this key in a secure location (e.g. password manager). It is not stored in plain text.',
                  })}
                </p>
                <div className="sync-recovery-box">
                  <code className="sync-recovery-key-text">
                    {isKeyRevealed
                      ? formatPartiallyMaskedKey(recoveryKey)
                      : '••••••••••••••••••••••••'}
                  </code>
                  <div className="sync-recovery-actions">
                    <Button
                      tier="secondary"
                      size="sm"
                      leftIcon={isKeyRevealed ? <EyeOff size={14} /> : <Eye size={14} />}
                      onClick={() => setIsKeyRevealed((prev) => !prev)}
                      aria-label={
                        isKeyRevealed
                          ? t('settings.sync.hide_recovery_key', { defaultValue: 'Hide key' })
                          : t('settings.sync.view_recovery_key', { defaultValue: 'View key' })
                      }
                    >
                      {isKeyRevealed
                        ? t('settings.sync.hide_recovery_key', { defaultValue: 'Hide' })
                        : t('settings.sync.view_recovery_key', { defaultValue: 'View' })}
                    </Button>
                    <Button
                      tier="secondary"
                      size="sm"
                      feedback={copiedKey ? 'success' : 'idle'}
                      leftIcon={copiedKey ? <Check size={14} /> : <Copy size={14} />}
                      onClick={handleCopyKeyWithFeedback}
                    >
                      {copiedKey
                        ? t('common.copied', { defaultValue: 'Copied' })
                        : t('common.copy', { defaultValue: 'Copy' })}
                    </Button>
                    <Button
                      tier="secondary"
                      size="sm"
                      leftIcon={<Download size={14} />}
                      onClick={() => void onExportRecoveryKey()}
                    >
                      {t('settings.sync.export_recovery_key', { defaultValue: 'Export' })}
                    </Button>
                    {onDeleteRecoveryKey && (
                      <Button
                        tier="secondary"
                        tone="danger"
                        size="sm"
                        leftIcon={<Trash2 size={14} />}
                        onClick={() => void handleDeleteRecoveryKey()}
                        aria-label={t('settings.sync.delete_recovery_key', {
                          defaultValue: 'Delete key',
                        })}
                      >
                        {t('common.delete', { defaultValue: 'Delete' })}
                      </Button>
                    )}
                  </div>
                </div>
              </div>
            )}

            {/* Change Password Form */}
            <form
              className="sync-change-password-form"
              onSubmit={(event) => {
                event.preventDefault();
                if (nextPassword !== confirmPassword) {
                  setPasswordError(
                    t('settings.sync.validation_password_match', {
                      defaultValue: 'The new master password confirmation does not match.',
                    })
                  );
                  return;
                }
                setPasswordError(null);
                void onChangeMasterPassword(currentPassword, nextPassword).then(() => {
                  setCurrentPassword('');
                  setNextPassword('');
                  setConfirmPassword('');
                });
              }}
            >
              <div className="sync-security-form-header">
                <KeyRound size={15} />
                <span>
                  {t('settings.sync.change_password', { defaultValue: 'Change master password' })}
                </span>
              </div>

              <div style={{ padding: '0 4px 6px 4px' }}>
                <div className="sync-segmented-control">
                  <button
                    type="button"
                    className={`sync-segmented-btn ${passwordChangeMode === 'password' ? 'is-active' : ''}`}
                    onClick={() => setPasswordChangeMode('password')}
                  >
                    <KeyRound size={13} />
                    <span>
                      {t('settings.sync.change_password_mode_current', {
                        defaultValue: 'Use current password',
                      })}
                    </span>
                  </button>
                  <button
                    type="button"
                    className={`sync-segmented-btn ${passwordChangeMode === 'recovery' ? 'is-active' : ''}`}
                    onClick={() => setPasswordChangeMode('recovery')}
                  >
                    <ShieldCheck size={13} />
                    <span>
                      {t('settings.sync.change_password_mode_recovery', {
                        defaultValue: 'Reset with recovery key',
                      })}
                    </span>
                  </button>
                </div>
              </div>

              <div className="sync-change-password-fields">
                {passwordChangeMode === 'password' ? (
                  <SettingsItem
                    title={t('settings.sync.current_password', {
                      defaultValue: 'Current password',
                    })}
                  >
                    <PasswordInput
                      autoComplete="current-password"
                      value={currentPassword}
                      onChange={(event) => setCurrentPassword(event.target.value)}
                      disabled={isBusy}
                      style={{ width: '100%', maxWidth: '280px' }}
                    />
                  </SettingsItem>
                ) : (
                  <SettingsItem
                    title={t('settings.sync.use_recovery_key', {
                      defaultValue: 'Emergency recovery key',
                    })}
                    hint={t('settings.sync.recovery_key_placeholder', {
                      defaultValue: 'Paste the recovery key saved during vault creation',
                    })}
                  >
                    <input
                      type="text"
                      className="settings-input sync-monospace-input"
                      placeholder={t('settings.sync.recovery_key_placeholder', {
                        defaultValue: 'Paste the recovery key saved during vault creation',
                      })}
                      value={currentPassword}
                      onChange={(event) => setCurrentPassword(event.target.value)}
                      disabled={isBusy}
                      style={{ width: '100%', maxWidth: '380px' }}
                    />
                  </SettingsItem>
                )}

                <SettingsItem
                  title={t('settings.sync.next_password', { defaultValue: 'New master password' })}
                >
                  <PasswordInput
                    autoComplete="new-password"
                    value={nextPassword}
                    onChange={(event) => setNextPassword(event.target.value)}
                    disabled={isBusy}
                    style={{ width: '100%', maxWidth: '280px' }}
                  />
                </SettingsItem>

                <SettingsItem
                  title={t('settings.sync.confirm_next_password', {
                    defaultValue: 'Confirm new master password',
                  })}
                >
                  <PasswordInput
                    autoComplete="new-password"
                    value={confirmPassword}
                    onChange={(event) => setConfirmPassword(event.target.value)}
                    disabled={isBusy}
                    style={{ width: '100%', maxWidth: '280px' }}
                  />
                </SettingsItem>
              </div>

              {passwordError && (
                <div className="sync-banner-box is-error" role="alert" style={{ marginTop: '8px' }}>
                  <AlertCircle size={15} />
                  <span>{passwordError}</span>
                </div>
              )}

              <div className="sync-change-password-actions">
                <Button
                  type="submit"
                  tier="secondary"
                  size="sm"
                  loading={busyAction === 'change_master_password'}
                  leftIcon={<KeyRound size={14} />}
                  disabled={isBusy || !currentPassword || !nextPassword || !confirmPassword}
                >
                  {busyAction === 'change_master_password'
                    ? t('settings.sync.changing_password', {
                        defaultValue: 'Updating password...',
                      })
                    : t('settings.sync.change_password_action', {
                        defaultValue: 'Update password',
                      })}
                </Button>
              </div>
            </form>
          </div>
        </SettingsAccordion>
      </SettingsSection>

      {/* Conflict Center */}
      {conflictCenterSlot && <SettingsSection>{conflictCenterSlot}</SettingsSection>}

      {/* Disconnect Danger Zone */}
      <SettingsSection
        title={t('settings.sync.danger_zone_title', { defaultValue: 'Danger Zone' })}
      >
        <SettingsItem
          title={t('settings.sync.disconnect_title', { defaultValue: 'Disconnect this device' })}
          hint={t('settings.sync.disconnect_hint', {
            defaultValue: 'Local data stays on this device. The remote vault is not deleted.',
          })}
        >
          <Button
            tier="secondary"
            tone="danger"
            size="sm"
            leftIcon={<Unplug size={15} />}
            onClick={() => void onDisconnect()}
            disabled={isBusy}
          >
            {t('settings.sync.disconnect', { defaultValue: 'Disconnect' })}
          </Button>
        </SettingsItem>
      </SettingsSection>
      {/* Pairing Modal */}
      <Modal
        isOpen={showPairingModal}
        onClose={() => setShowPairingModal(false)}
        title={t('settings.sync.pair_device_modal_title', { defaultValue: 'Pair New Device' })}
        size="md"
        footer={
          <>
            <Button tier="secondary" onClick={() => setShowPairingModal(false)}>
              {t('common.close', { defaultValue: 'Close' })}
            </Button>
            <Button
              tier="primary"
              feedback={copiedToken ? 'success' : 'idle'}
              leftIcon={copiedToken ? <Check size={14} /> : <Copy size={14} />}
              onClick={handleCopyPairingToken}
            >
              {copiedToken
                ? t('common.copied', { defaultValue: 'Copied' })
                : t('settings.sync.copy_pairing_token', { defaultValue: 'Copy pairing code' })}
            </Button>
          </>
        }
      >
        <div className="sync-pairing-modal-body">
          <p className="sync-pairing-modal-desc">
            {t('settings.sync.pairing_modal_desc', {
              defaultValue:
                'Generate an encrypted pairing QR & code (sonasync://v3) so your second device joins cleanly with minimal manual typing.',
            })}
          </p>

          {onCreatePairingBundle && (
            <div className="sync-v3-pairing-generator">
              <div className="sync-segmented-control" role="tablist">
                <button
                  type="button"
                  role="tab"
                  aria-selected={pairingSecretMode === 'pin'}
                  className={`sync-segmented-btn${pairingSecretMode === 'pin' ? ' is-active' : ''}`}
                  onClick={() => {
                    setPairingSecretMode('pin');
                    setGeneratedBundle(null);
                  }}
                >
                  {t('settings.sync.pairing_mode_pin', {
                    defaultValue: '6-digit One-Time PIN (Recommended)',
                  })}
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={pairingSecretMode === 'master_password'}
                  className={`sync-segmented-btn${pairingSecretMode === 'master_password' ? ' is-active' : ''}`}
                  onClick={() => {
                    setPairingSecretMode('master_password');
                    setGeneratedBundle(null);
                  }}
                >
                  {t('settings.sync.pairing_mode_master', { defaultValue: 'Master Password' })}
                </button>
              </div>

              <div className="sync-scope-toggle-row">
                <span className="sync-scope-toggle-title">
                  {t('settings.sync.pairing_include_provider_secret', {
                    defaultValue: 'Include cloud storage password / secret key inside token',
                  })}
                </span>
                <Switch
                  id="sync-pairing-include-provider-secret"
                  checked={pairingIncludeSecret}
                  onChange={(checked) => {
                    setPairingIncludeSecret(checked);
                    setGeneratedBundle(null);
                  }}
                />
              </div>

              {pairingSecretMode === 'master_password' && (
                <PasswordInput
                  id="sync-pairing-gen-master-password"
                  ariaLabel={t('settings.sync.master_password', {
                    defaultValue: 'Master password',
                  })}
                  value={pairingMasterPassword}
                  onChange={(e) => setPairingMasterPassword(e.target.value)}
                  placeholder={t('settings.sync.enter_master_password', {
                    defaultValue: 'Enter vault master password',
                  })}
                />
              )}

              <Button
                tier="primary"
                size="sm"
                leftIcon={<QrCode size={14} />}
                loading={busyAction === 'create_pairing'}
                disabled={
                  busyAction === 'create_pairing' ||
                  (pairingSecretMode === 'master_password' && !pairingMasterPassword)
                }
                onClick={() => void handleGenerateEncryptedPairing()}
              >
                {t('settings.sync.generate_pairing_code_btn', {
                  defaultValue: 'Generate Encrypted Pairing QR & Token',
                })}
              </Button>
            </div>
          )}

          {generatedBundle?.pin && (
            <div className="sync-pairing-pin-box">
              <span className="sync-pairing-pin-label">
                {t('settings.sync.pairing_pin_label', { defaultValue: '6-digit Pairing PIN' })}
              </span>
              <strong className="sync-pairing-pin-value">{generatedBundle.pin}</strong>
            </div>
          )}

          {pairingQrDataUrl && (
            <div className="sync-pairing-qr-wrapper">
              <img
                src={pairingQrDataUrl}
                alt={t('settings.sync.pairing_qr_alt', {
                  defaultValue: 'Sona Sync Pairing QR Code',
                })}
                className="sync-pairing-qr-image"
              />
            </div>
          )}

          <div className="sync-pairing-summary-card">
            <div className="sync-pairing-summary-row">
              <span>{t('settings.sync.server_url', { defaultValue: 'Server URL' })}</span>
              <Tooltip
                content={pairingInfo?.serverUrl || pairingInfo?.endpoint || undefined}
                placement="top"
                onlyWhenTruncated
                disabled={!pairingInfo?.serverUrl && !pairingInfo?.endpoint}
              >
                <code>{pairingInfo?.serverUrl || pairingInfo?.endpoint || '—'}</code>
              </Tooltip>
            </div>
            <div className="sync-pairing-summary-row">
              <span>{t('settings.sync.username', { defaultValue: 'Username' })}</span>
              <strong>{pairingInfo?.username || pairingInfo?.accessKeyId || '—'}</strong>
            </div>
            <div className="sync-pairing-summary-row">
              <span>{t('settings.sync.vault_id', { defaultValue: 'Vault ID' })}</span>
              <code>{status.vaultId}</code>
            </div>
          </div>

          {displayedPairingToken && (
            <div className="sync-pairing-token-container">
              <div className="sync-pairing-token-header">
                <span className="sync-pairing-token-label">
                  <Link2 size={13} />
                  {t('settings.sync.pairing_token_label', { defaultValue: 'Pairing code' })}
                </span>
                <Button
                  tier="secondary"
                  size="sm"
                  feedback={copiedToken ? 'success' : 'idle'}
                  leftIcon={copiedToken ? <Check size={13} /> : <Copy size={13} />}
                  className="sync-token-copy-inline-btn"
                  onClick={handleCopyPairingToken}
                >
                  {copiedToken
                    ? t('common.copied', { defaultValue: 'Copied' })
                    : t('common.copy', { defaultValue: 'Copy' })}
                </Button>
              </div>
              <textarea
                readOnly
                className="sync-pairing-token-textarea"
                value={displayedPairingToken}
                onClick={(e) => (e.target as HTMLTextAreaElement).select()}
                rows={3}
                spellCheck={false}
                aria-label={t('settings.sync.pairing_token_label', {
                  defaultValue: 'Pairing code',
                })}
              />
            </div>
          )}

          <div className="sync-pairing-steps-guide">
            <div className="sync-pairing-step-item">
              <span className="sync-step-badge">1</span>
              <span>
                {t('settings.sync.pair_step_1', {
                  defaultValue: 'Open Sona on your second device',
                })}
              </span>
            </div>
            <div className="sync-pairing-step-item">
              <span className="sync-step-badge">2</span>
              <span>
                {t('settings.sync.pair_step_2', {
                  defaultValue: 'Go to Settings -> Cloud Sync -> click "Import pairing code"',
                })}
              </span>
            </div>
            <div className="sync-pairing-step-item">
              <span className="sync-step-badge">3</span>
              <span>
                {t('settings.sync.pair_step_3', {
                  defaultValue: 'Paste the code above and enter your master password',
                })}
              </span>
            </div>
          </div>

          <div className="sync-banner-box is-security" style={{ marginTop: '2px' }}>
            <ShieldCheck size={15} />
            <span>
              {t('settings.sync.pairing_security_note', {
                defaultValue:
                  'The pairing code contains server metadata only. You will still need to enter your Master Password on the second device to unlock.',
              })}
            </span>
          </div>
        </div>
      </Modal>
    </div>
  );
}

export default SyncConnectedPanel;
