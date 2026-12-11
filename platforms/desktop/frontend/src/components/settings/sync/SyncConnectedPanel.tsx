import {
  AlertCircle,
  AlertTriangle,
  ArrowUpRight,
  Check,
  Clock,
  Copy,
  Download,
  Edit3,
  Eye,
  EyeOff,
  History,
  KeyRound,
  Laptop,
  Layers,
  Link2,
  Lock,
  Monitor,
  Pause,
  Play,
  QrCode,
  RefreshCw,
  Server,
  ShieldCheck,
  Smartphone,
  Sparkles,
  Terminal,
  Trash2,
  Unplug,
} from 'lucide-react';
import React from 'react';
import { useTranslation } from 'react-i18next';
import {
  hasSavedProviderCredential as fetchHasSavedProviderCredential,
  getSyncPairingInfo,
  testSyncProvider,
} from '../../../services/tauri/sync';
import { useSetConfig, useUIConfig } from '../../../stores/configStore';
import { useDialogStore } from '../../../stores/dialogStore';
import type {
  AnySyncProviderConfig,
  PairingBundle,
  PairingSecretMode,
  S3ObjectStoreConfig,
  SyncActivityEntry,
  SyncCreatePairingBundleRequest,
  SyncDevicePlatform,
  SyncDeviceRecord,
  SyncPairingInfo,
  SyncPresetV1,
  SyncRunResult,
  SyncScopeConfig,
  SyncStatusSnapshot,
  SyncUnlockRecoveryRequest,
  SyncUnlockRequest,
  WebDavObjectStoreConfig,
} from '../../../types/sync';
import { Checkbox } from '../../Checkbox';
import { Dropdown, type DropdownOption } from '../../Dropdown';
import { Modal } from '../../Modal';
import { Switch } from '../../Switch';
import { Button, IconButton } from '../../ui/Button';
import { Tooltip } from '../../ui/Tooltip';
import { SegmentedSubTabs } from '../SegmentedSubTabs';
import { SettingsAccordion, SettingsItem, SettingsSection } from '../SettingsLayout';
import { PasswordInput } from './PasswordInput';
import { SyncProviderFields, validateProviderFields } from './SyncProviderFields';
import {
  detectProviderPresetId,
  detectS3ProviderPresetId,
  type SyncProtocolType,
  type WellKnownS3ProviderId,
  type WellKnownSyncProviderId,
} from './SyncProviderPresets';
import { SyncScopeMatrix } from './SyncScopeMatrix';
import { generatePairingQrDataUrl } from './syncPairing';
import { isPresetShrink } from './syncPreset';
import { isSyncScopeEqual, matchedScopeTemplate, resolveScopeFromStatus } from './syncScope';

export interface SettingsSyncNavRequest {
  requestId: number;
  targetId?: string;
}

interface SyncConnectedPanelProps {
  busyAction: string | null;
  recoveryKey: string | null;
  requireRecoveryBackupConfirm?: boolean;
  onAcknowledgeRecoveryBackup?: () => void;
  status: SyncStatusSnapshot;
  lastRunResult?: SyncRunResult | null;
  devices?: SyncDeviceRecord[];
  activityLogs?: SyncActivityEntry[];
  navRequest?: SettingsSyncNavRequest;
  onChangeMasterPassword: (currentPassword: string, nextPassword: string) => Promise<void>;
  onChangePreset: (preset: SyncPresetV1) => Promise<void>;
  onUpdateScope?: (scope: SyncScopeConfig) => Promise<void>;
  onUpgradeCurrentVault?: (masterPassword: string, providerPassword?: string) => Promise<void>;
  onUpdateProviderConfig?: (provider: AnySyncProviderConfig) => Promise<void>;
  onRefreshDevices?: () => Promise<void>;
  onRefreshActivityLogs?: () => Promise<void>;
  onRenameDevice?: (displayName: string) => Promise<void>;
  onRemoveDevice?: (deviceId: string, deviceName: string) => Promise<void>;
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

function isAuthSyncError(error: { code: string; message: string } | null | undefined): boolean {
  if (!error) return false;
  if (error.code === 'provider_auth_error') return true;
  const msg = error.message.toLowerCase();
  return (
    msg.includes('401') ||
    msg.includes('403') ||
    msg.includes('unauthorized') ||
    msg.includes('forbidden') ||
    msg.includes('invalidaccesskeyid') ||
    msg.includes('signaturedoesnotmatch') ||
    msg.includes('accessdenied') ||
    msg.includes('authentication')
  );
}

function DevicePlatformIcon({ platform }: { platform: SyncDevicePlatform }): React.JSX.Element {
  switch (platform) {
    case 'android':
      return <Smartphone size={16} />;
    case 'cli':
      return <Terminal size={16} />;
    case 'desktop_macos':
    case 'desktop_windows':
    case 'desktop_linux':
      return <Laptop size={16} />;
    default:
      return <Monitor size={16} />;
  }
}

export function SyncConnectedPanel({
  busyAction,
  recoveryKey,
  requireRecoveryBackupConfirm = false,
  onAcknowledgeRecoveryBackup,
  status,
  lastRunResult,
  devices = [],
  activityLogs = [],
  navRequest,
  onChangeMasterPassword,
  onChangePreset,
  onUpdateScope,
  onUpgradeCurrentVault,
  onUpdateProviderConfig,
  onRefreshDevices,
  onRefreshActivityLogs,
  onRenameDevice,
  onRemoveDevice,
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
  const uiConfig = useUIConfig();
  const setConfig = useSetConfig();

  const syncAutoEnabled = uiConfig.syncAutoEnabled ?? true;
  const syncIntervalMinutes = uiConfig.syncIntervalMinutes ?? 5;
  const syncHeaderPillMode = uiConfig.syncHeaderPillMode ?? 'always';

  const [unlockMode, setUnlockMode] = React.useState<'password' | 'recovery'>('password');
  const [providerPassword, setProviderPassword] = React.useState('');
  const [savedProviderSecret, setSavedProviderSecret] = React.useState(false);
  const [showManualProviderPassword, setShowManualProviderPassword] = React.useState(false);
  const [masterPassword, setMasterPassword] = React.useState('');
  const [recoveryInput, setRecoveryInput] = React.useState('');

  // Scope state
  const committedScope = React.useMemo(() => resolveScopeFromStatus(status), [status]);
  const committedTemplate = matchedScopeTemplate(committedScope);
  const [userSelectedScope, setUserSelectedScope] = React.useState<SyncScopeConfig | null>(null);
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

  // Password change state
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
  const [showUpgradeModal, setShowUpgradeModal] = React.useState(false);
  const [upgradePassword, setUpgradePassword] = React.useState('');
  const [generatedBundle, setGeneratedBundle] = React.useState<PairingBundle | null>(null);
  const [pairingQrDataUrl, setPairingQrDataUrl] = React.useState<string | null>(null);
  const [copiedToken, setCopiedToken] = React.useState(false);
  const [copiedKey, setCopiedKey] = React.useState(false);
  const [pairingInfo, setPairingInfo] = React.useState<SyncPairingInfo | null>(null);
  const [isKeyRevealed, setIsKeyRevealed] = React.useState(false);
  const [backupConfirmed, setBackupConfirmed] = React.useState(false);

  // Device rename & Devices/Activity Accordion state
  const [diagnosticsOpen, setDiagnosticsOpen] = React.useState(false);
  const [isRenamingDevice, setIsRenamingDevice] = React.useState(false);
  const [deviceNameDraft, setDeviceNameDraft] = React.useState('');

  // Edit Storage Config Modal state
  const [showEditProviderModal, setShowEditProviderModal] = React.useState(false);
  const [editProtocolType, setEditProtocolType] = React.useState<SyncProtocolType>('webdav');
  const [editPresetId, setEditPresetId] = React.useState<WellKnownSyncProviderId>('custom');
  const [editWebDav, setEditWebDav] = React.useState<WebDavObjectStoreConfig>({
    serverUrl: '',
    remoteRoot: 'Sona',
    username: '',
    password: '',
  });
  const [editS3PresetId, setEditS3PresetId] = React.useState<WellKnownS3ProviderId>('s3-custom');
  const [editS3, setEditS3] = React.useState<S3ObjectStoreConfig>({
    endpoint: '',
    region: 'us-east-1',
    bucket: '',
    remoteRoot: 'sona',
    accessKeyId: '',
    secretAccessKey: '',
    forcePathStyle: false,
  });
  const [editTestSuccess, setEditTestSuccess] = React.useState<string | null>(null);
  const [editTestError, setEditTestError] = React.useState<string | null>(null);
  const [editValidationError, setEditValidationError] = React.useState<string | null>(null);
  const [isTestingEdit, setIsTestingEdit] = React.useState(false);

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
    if (requireRecoveryBackupConfirm) {
      setBackupConfirmed(false);
    }
  }, [requireRecoveryBackupConfirm]);

  React.useEffect(() => {
    if (
      navRequestId !== undefined &&
      (navTargetId === 'settings-sync-recovery-key' || navTargetId === 'settings-sync-encryption')
    ) {
      setSecurityOpen(true);
    }
  }, [navRequestId, navTargetId]);

  const loadPairingInfo = React.useCallback(async () => {
    if (!status.vaultId) {
      setPairingInfo(null);
      return;
    }
    try {
      const info = typeof getSyncPairingInfo === 'function' ? await getSyncPairingInfo() : null;
      if (info) {
        setPairingInfo(info);
      }
    } catch {
      // Best-effort
    }
  }, [status.vaultId]);

  React.useEffect(() => {
    void loadPairingInfo();
  }, [loadPairingInfo]);

  // The accordion header shows device/log counts, so load them on mount as well as
  // on every expand; otherwise the header reads "0 · 0" until the user opens it.
  const diagnosticsFetchedRef = React.useRef(false);
  React.useEffect(() => {
    if (!diagnosticsFetchedRef.current) {
      diagnosticsFetchedRef.current = true;
    } else if (!diagnosticsOpen) {
      return;
    }
    void onRefreshDevices?.();
    void onRefreshActivityLogs?.();
  }, [diagnosticsOpen, onRefreshActivityLogs, onRefreshDevices]);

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

  const closePairingModal = React.useCallback(() => {
    setShowPairingModal(false);
    setGeneratedBundle(null);
    setPairingQrDataUrl(null);
    setPairingMasterPassword('');
    setCopiedToken(false);
  }, []);

  const openEditProviderModal = () => {
    const isS3 =
      status.providerId === 's3' ||
      pairingInfo?.providerId === 's3' ||
      Boolean(pairingInfo?.endpoint);
    if (isS3) {
      const endpoint = pairingInfo?.endpoint || '';
      setEditProtocolType('s3');
      setEditS3PresetId(detectS3ProviderPresetId(endpoint));
      setEditS3({
        endpoint,
        region: pairingInfo?.region || 'us-east-1',
        bucket: pairingInfo?.bucket || '',
        remoteRoot: pairingInfo?.remoteRoot || 'sona',
        accessKeyId: pairingInfo?.accessKeyId || '',
        secretAccessKey: '',
        forcePathStyle: Boolean(pairingInfo?.forcePathStyle),
      });
    } else {
      const serverUrl = pairingInfo?.serverUrl || '';
      setEditProtocolType('webdav');
      setEditPresetId(detectProviderPresetId(serverUrl));
      setEditWebDav({
        serverUrl,
        remoteRoot: pairingInfo?.remoteRoot || 'Sona',
        username: pairingInfo?.username || '',
        password: '',
      });
    }
    setEditTestSuccess(null);
    setEditTestError(null);
    setEditValidationError(null);
    setShowEditProviderModal(true);
  };

  const handleTestEditProvider = async () => {
    const err = validateProviderFields(editProtocolType, editWebDav, editS3);
    if (err) {
      setEditValidationError(
        err === 'incomplete'
          ? t('settings.sync.validation_fill_all', {
              defaultValue: 'Fill in all provider credentials.',
            })
          : t('settings.sync.error_https_required', {
              defaultValue: 'Server URL must use HTTPS or a local/LAN address.',
            })
      );
      return;
    }
    setEditValidationError(null);
    setEditTestError(null);
    setIsTestingEdit(true);
    try {
      const config = editProtocolType === 's3' ? editS3 : editWebDav;
      const descriptor = await testSyncProvider(config);
      setEditTestSuccess(descriptor.displayName || editProtocolType.toUpperCase());
    } catch (error) {
      setEditTestSuccess(null);
      setEditTestError(error instanceof Error ? error.message : String(error));
    } finally {
      setIsTestingEdit(false);
    }
  };

  const handleSaveEditProvider = async () => {
    if (!onUpdateProviderConfig) return;
    const err = validateProviderFields(editProtocolType, editWebDav, editS3);
    if (err) {
      setEditValidationError(
        err === 'incomplete'
          ? t('settings.sync.validation_fill_all', {
              defaultValue: 'Fill in all provider credentials.',
            })
          : t('settings.sync.error_https_required', {
              defaultValue: 'Server URL must use HTTPS or a local/LAN address.',
            })
      );
      return;
    }
    setEditValidationError(null);
    try {
      await onUpdateProviderConfig(editProtocolType === 's3' ? editS3 : editWebDav);
      setShowEditProviderModal(false);
      await loadPairingInfo();
    } catch {
      // Error surfaced by controller
    }
  };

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

  const isS3Provider =
    status.providerId === 's3' ||
    pairingInfo?.providerId === 's3' ||
    Boolean(pairingInfo?.endpoint);
  const serverUrl = pairingInfo?.serverUrl || pairingInfo?.endpoint;
  const serverHost = React.useMemo(() => {
    if (!serverUrl) return null;
    try {
      return new URL(serverUrl).host;
    } catch {
      return null;
    }
  }, [serverUrl]);

  const currentDevice = devices.find((d) => d.isCurrentDevice);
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

  const displayedPairingToken = generatedBundle?.token ?? '';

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

  const intervalOptions: DropdownOption[] = [
    { value: '1', label: t('settings.sync.interval_1m', { defaultValue: 'Every 1 minute' }) },
    { value: '5', label: t('settings.sync.interval_5m', { defaultValue: 'Every 5 minutes' }) },
    { value: '15', label: t('settings.sync.interval_15m', { defaultValue: 'Every 15 minutes' }) },
    { value: '30', label: t('settings.sync.interval_30m', { defaultValue: 'Every 30 minutes' }) },
    { value: '60', label: t('settings.sync.interval_60m', { defaultValue: 'Every 60 minutes' }) },
  ];

  const pillModeOptions: DropdownOption[] = [
    {
      value: 'always',
      label: t('settings.sync.pill_mode_always', { defaultValue: 'Always show in header' }),
    },
    {
      value: 'errors_only',
      label: t('settings.sync.pill_mode_errors', {
        defaultValue: 'Only when syncing or attention needed',
      }),
    },
    {
      value: 'hidden',
      label: t('settings.sync.pill_mode_hidden', { defaultValue: 'Hide header capsule' }),
    },
  ];

  if (status.state === 'locked') {
    const needsProviderPassword = !savedProviderSecret || showManualProviderPassword;
    const canUnlock =
      (!needsProviderPassword || providerPassword.length > 0) &&
      (unlockMode === 'password' ? masterPassword.length > 0 : recoveryInput.length > 0);
    const effectiveProviderPassword = needsProviderPassword ? providerPassword : '';
    const providerSecretLabel = isS3Provider
      ? t('settings.sync.s3_secret_access_key', { defaultValue: 'Secret Access Key' })
      : t('settings.sync.provider_password', { defaultValue: 'WebDAV password' });
    const providerSecretHint = isS3Provider
      ? t('settings.sync.s3_secret_access_key_hint', {
          defaultValue: 'Enter your S3 Secret Access Key',
        })
      : t('settings.sync.provider_password_hint', {
          defaultValue: 'Enter your WebDAV application password',
        });

    return (
      <form
        className="sync-form sync-unlock-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (status.upgradeAvailable && onUpgradeCurrentVault) {
            const secret = unlockMode === 'password' ? masterPassword : recoveryInput;
            void onUpgradeCurrentVault(secret, effectiveProviderPassword || undefined);
            return;
          }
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
              {serverHost ? ` · ${serverHost}` : ''}
              {pairingInfo?.bucket ? ` (${pairingInfo.bucket})` : ''}
            </span>
          </div>
        </div>

        {status.upgradeAvailable && onUpgradeCurrentVault && (
          <div
            className="sync-banner-box is-info"
            role="status"
            style={{ flexDirection: 'column', alignItems: 'stretch', gap: '6px' }}
          >
            <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
              <AlertCircle size={15} />
              <strong>
                {t('settings.sync.v4_upgrade_title', {
                  defaultValue: 'Vault Upgrade Available (v4)',
                })}
              </strong>
            </div>
            <span>
              {t('settings.sync.locked_v4_upgrade_desc', {
                defaultValue:
                  'This vault uses legacy protocol v{{version}}. Enter your credentials below to upgrade to v4 and unlock sync.',
                version: status.protocolVersion ?? 3,
              })}
            </span>
          </div>
        )}

        <SegmentedSubTabs<'password' | 'recovery'>
          size="sm"
          ariaLabel={t('settings.sync.unlock_mode', { defaultValue: 'Unlock method' })}
          activeTab={unlockMode}
          onChange={setUnlockMode}
          disabled={isBusy}
          items={[
            {
              value: 'password',
              icon: <KeyRound size={15} />,
              label: (
                <span>
                  {t('settings.sync.master_password', { defaultValue: 'Master password' })}
                </span>
              ),
            },
            {
              value: 'recovery',
              icon: <ShieldCheck size={15} />,
              label: (
                <span>{t('settings.sync.recovery_key', { defaultValue: 'Recovery key' })}</span>
              ),
            },
          ]}
        />

        {needsProviderPassword ? (
          <SettingsItem title={providerSecretLabel} hint={providerSecretHint}>
            <PasswordInput
              id="sync-unlock-provider-password"
              autoComplete="current-password"
              ariaLabel={providerSecretLabel}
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
            loading={busyAction === 'unlock' || busyAction === 'upgrade_vault'}
            leftIcon={<KeyRound size={16} />}
            disabled={isBusy || !canUnlock}
          >
            {status.upgradeAvailable && onUpgradeCurrentVault
              ? busyAction === 'upgrade_vault'
                ? t('settings.sync.upgrading', { defaultValue: 'Upgrading...' })
                : t('settings.sync.v4_upgrade_and_unlock_action', {
                    defaultValue: 'Upgrade to v4 & Unlock',
                  })
              : busyAction === 'unlock'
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
                {status.providerId === 'webdav'
                  ? 'WebDAV'
                  : status.providerId === 's3'
                    ? 'S3'
                    : status.providerId || 'Encrypted'}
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
                  <Tooltip content={serverUrl || undefined} placement="top" disabled={!serverUrl}>
                    <span className="sync-hero-server-url">{serverHost}</span>
                  </Tooltip>
                </>
              )}
              {currentDevice && (
                <>
                  <span className="sync-meta-divider">·</span>
                  {isRenamingDevice ? (
                    <span className="sync-inline-rename">
                      <input
                        className="settings-input"
                        value={deviceNameDraft}
                        onChange={(e) => setDeviceNameDraft(e.target.value)}
                        style={{ height: '24px', fontSize: '0.78rem', width: '150px' }}
                        aria-label={t('settings.sync.device_name_label', {
                          defaultValue: 'Device name',
                        })}
                      />
                      <Button
                        tier="primary"
                        size="sm"
                        disabled={!deviceNameDraft.trim() || isBusy}
                        onClick={() => {
                          void onRenameDevice?.(deviceNameDraft).then(() =>
                            setIsRenamingDevice(false)
                          );
                        }}
                      >
                        {t('common.save', { defaultValue: 'Save' })}
                      </Button>
                      <Button tier="ghost" size="sm" onClick={() => setIsRenamingDevice(false)}>
                        {t('common.cancel', { defaultValue: 'Cancel' })}
                      </Button>
                    </span>
                  ) : (
                    <span className="sync-inline-device-name">
                      <Laptop size={12} />
                      <span>{currentDevice.displayName}</span>
                      {onRenameDevice && (
                        <IconButton
                          tier="ghost"
                          size="xs"
                          icon={<Edit3 size={12} />}
                          aria-label={t('settings.sync.rename_device', {
                            defaultValue: 'Rename device',
                          })}
                          tooltip={t('settings.sync.rename_device', {
                            defaultValue: 'Rename device',
                          })}
                          onClick={() => {
                            setDeviceNameDraft(currentDevice.displayName);
                            setIsRenamingDevice(true);
                          }}
                        />
                      )}
                    </span>
                  )}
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
            {lastRunResult && (
              <span className="sync-metric-sub">
                {t('settings.sync.last_run_counts', {
                  defaultValue: '↓{{pulled}} · ↑{{pushed}}',
                  pulled: lastRunResult.appliedOperationCount || lastRunResult.pulledSegmentCount,
                  pushed: lastRunResult.publishedOperationCount || lastRunResult.pushedSegmentCount,
                })}
              </span>
            )}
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
              {committedTemplate === 'privacy'
                ? t('settings.sync.preset_privacy', { defaultValue: 'No Secrets' })
                : committedTemplate === 'custom'
                  ? t('settings.sync.preset_custom', { defaultValue: 'Custom' })
                  : t(`settings.sync.preset_${status.preset ?? committedTemplate}`, {
                      defaultValue: status.preset ?? '-',
                    })}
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
              {isAuthSyncError(status.lastError) && onUpdateProviderConfig && (
                <Button
                  tier="secondary"
                  size="sm"
                  onClick={openEditProviderModal}
                  style={{ marginLeft: 'auto' }}
                >
                  {t('settings.sync.update_credentials_cta', {
                    defaultValue: 'Update Storage Credentials',
                  })}
                </Button>
              )}
            </div>
            <span>
              {isAuthSyncError(status.lastError)
                ? t('settings.sync.auth_error_repair_hint', {
                    defaultValue:
                      'Cloud storage rejected the current credentials (401/403). Update your storage password/key or re-pair from an up-to-date device.',
                  })
                : status.lastError.code === 'rate_limited'
                  ? t('settings.sync.rate_limit_hint', {
                      defaultValue:
                        'Cloud provider rate limit reached. Sync will resume automatically at the next scheduled retry ({{retry}}).',
                      retry: retryLabel,
                    })
                  : status.lastError.message}
            </span>
          </div>
        )}

        {/* Protocol v2/v3 -> v4 Upgrade Prompt */}
        {status.upgradeAvailable && onUpgradeCurrentVault && (
          <div
            className="sync-banner-box is-info"
            role="status"
            style={{ flexDirection: 'column', alignItems: 'stretch', gap: '8px' }}
          >
            <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
              <AlertCircle size={15} />
              <strong>
                {t('settings.sync.v4_upgrade_title', {
                  defaultValue: 'Vault Upgrade Available (v4)',
                })}
              </strong>
              <Button
                tier="secondary"
                size="sm"
                onClick={() => {
                  setUpgradePassword('');
                  setShowUpgradeModal(true);
                }}
                disabled={isBusy}
                style={{ marginLeft: 'auto' }}
              >
                {t('settings.sync.v4_upgrade_action', {
                  defaultValue: 'Upgrade Vault',
                })}
              </Button>
            </div>
            <span>
              {t('settings.sync.v4_upgrade_desc', {
                defaultValue:
                  'This vault uses legacy protocol v{{version}}. Upgrade to v4 for single-request ETag polling and segment-level transcript sync.',
                version: status.protocolVersion ?? 3,
              })}
            </span>
          </div>
        )}

        <Modal
          isOpen={Boolean(showUpgradeModal && onUpgradeCurrentVault)}
          onClose={() => {
            if (!isBusy) setShowUpgradeModal(false);
          }}
          title={t('settings.sync.v4_upgrade_title', {
            defaultValue: 'Vault Upgrade Available (v4)',
          })}
          size="sm"
          footer={
            <>
              <Button tier="ghost" onClick={() => setShowUpgradeModal(false)} disabled={isBusy}>
                {t('common.cancel', { defaultValue: 'Cancel' })}
              </Button>
              <Button
                tier="primary"
                disabled={upgradePassword.length === 0 || isBusy}
                onClick={() => {
                  const pwd = upgradePassword;
                  setShowUpgradeModal(false);
                  if (onUpgradeCurrentVault) {
                    void onUpgradeCurrentVault(pwd);
                  }
                }}
              >
                {t('settings.sync.v4_upgrade_action', {
                  defaultValue: 'Upgrade Vault',
                })}
              </Button>
            </>
          }
        >
          <div style={{ display: 'flex', flexDirection: 'column', gap: '12px' }}>
            <p style={{ margin: 0, fontSize: '0.88rem', lineHeight: 1.5 }}>
              {t('settings.sync.v4_upgrade_confirm_desc', {
                defaultValue:
                  'Enter your Master Password or Recovery Key to upgrade the vault header to v4. Existing data stays intact.',
              })}
            </p>
            <PasswordInput
              value={upgradePassword}
              onChange={(e) => setUpgradePassword(e.target.value)}
              placeholder={t('settings.sync.master_password_placeholder', {
                defaultValue: 'Master Password or Recovery Key',
              })}
            />
          </div>
        </Modal>
      </div>

      {/* Section: Storage & Sync Policy */}
      <SettingsSection
        title={t('settings.sync.policy_section_title', {
          defaultValue: 'Storage & Sync Policy',
        })}
        description={t('settings.sync.policy_section_desc', {
          defaultValue:
            'Inspect or update storage credentials without disconnecting, and control automatic sync cadence.',
        })}
      >
        <SettingsItem
          title={t('settings.sync.storage_endpoint_label', {
            defaultValue: 'Connected storage',
          })}
          hint={
            pairingInfo
              ? `${isS3Provider ? pairingInfo.bucket || 'S3' : pairingInfo.username || 'WebDAV'} · /${pairingInfo.remoteRoot || 'Sona'}`
              : serverUrl || '-'
          }
        >
          {onUpdateProviderConfig && (
            <Button
              tier="secondary"
              size="sm"
              leftIcon={<Server size={14} />}
              onClick={openEditProviderModal}
              disabled={isBusy}
            >
              {t('settings.sync.edit_storage_btn', {
                defaultValue: 'Edit Storage & Credentials',
              })}
            </Button>
          )}
        </SettingsItem>

        <SettingsItem
          title={t('settings.sync.auto_sync_label', { defaultValue: 'Automatic background sync' })}
          hint={t('settings.sync.auto_sync_hint', {
            defaultValue:
              'Automatically sync after local edits, window focus, and periodic intervals.',
          })}
        >
          <Switch
            id="sync-auto-enabled-switch"
            checked={syncAutoEnabled}
            onChange={(checked) => setConfig({ syncAutoEnabled: checked })}
          />
        </SettingsItem>

        {syncAutoEnabled && (
          <SettingsItem
            title={t('settings.sync.sync_interval_label', { defaultValue: 'Sync interval' })}
            hint={t('settings.sync.sync_interval_hint', {
              defaultValue: 'How often to check for remote changes while active',
            })}
          >
            <Dropdown
              id="sync-interval-select"
              value={String(syncIntervalMinutes)}
              onChange={(val) => setConfig({ syncIntervalMinutes: Number(val) || 5 })}
              options={intervalOptions}
              style={{ width: '210px' }}
            />
          </SettingsItem>
        )}

        <SettingsItem
          title={t('settings.sync.header_pill_mode_label', {
            defaultValue: 'Header status capsule',
          })}
          hint={t('settings.sync.header_pill_mode_hint', {
            defaultValue: 'Control when the cloud sync capsule appears in the top bar',
          })}
        >
          <Dropdown
            id="sync-header-pill-mode-select"
            value={syncHeaderPillMode}
            onChange={(val) =>
              setConfig({ syncHeaderPillMode: val as 'always' | 'errors_only' | 'hidden' })
            }
            options={pillModeOptions}
            style={{ width: '240px' }}
          />
        </SettingsItem>
      </SettingsSection>

      {/* Section: Sync Scope */}
      <SettingsSection
        title={t('settings.sync.scope_selector_label', { defaultValue: 'Sync Scope' })}
        description={t('settings.sync.preset_hint', {
          defaultValue: 'Choose which data domains participate in cloud sync on this device.',
        })}
      >
        <SettingsItem
          title={t('settings.sync.preset', { defaultValue: 'Sync preset' })}
          layout="vertical"
        >
          <SyncScopeMatrix
            collapsibleDetails
            value={selectedScope}
            committedScope={committedScope}
            committedPreset={status.preset ?? null}
            onChange={(next) => setUserSelectedScope(next)}
            disabled={isBusy}
            hasPendingChanges={hasScopeChanges}
            applying={busyAction === 'change_preset' || busyAction === 'update_scope'}
            onApply={() => void handleApplyPreset()}
            onCancel={() => setUserSelectedScope(null)}
            isShrink={Boolean(
              !onUpdateScope && status.preset && isPresetShrink(status.preset, selectedPreset)
            )}
            actionTitle={(() => {
              const currentLabel = getPresetLabel(status.preset ?? null);
              const targetLabel =
                matchedSelectedTemplate === 'custom' || matchedSelectedTemplate === 'privacy'
                  ? matchedSelectedTemplate === 'privacy'
                    ? t('settings.sync.preset_privacy', { defaultValue: 'No Secrets' })
                    : t('settings.sync.preset_custom', { defaultValue: 'Custom' })
                  : getPresetLabel(selectedPreset);
              return t('settings.sync.preset_change_desc', {
                from: currentLabel,
                to: targetLabel,
                defaultValue: `Scope will change from "${currentLabel}" to "${targetLabel}"`,
              });
            })()}
          />
        </SettingsItem>
      </SettingsSection>

      {/* Devices & Activity Log Accordion */}
      <SettingsSection>
        <SettingsAccordion
          isOpen={diagnosticsOpen}
          onToggle={() => setDiagnosticsOpen((prev) => !prev)}
          title={
            <div className="settings-accordion-copy">
              <div className="settings-accordion-copy-title">
                <History size={16} />
                <span>
                  {t('settings.sync.devices_and_activity_title', {
                    defaultValue: 'Connected Devices & Activity Log',
                  })}
                </span>
              </div>
              <div className="settings-accordion-copy-hint">
                {t('settings.sync.devices_and_activity_hint', {
                  defaultValue:
                    'View paired devices in this vault and inspect recent sync transfers.',
                  devices: devices.length,
                  logs: Math.min(activityLogs.length, 15),
                })}
              </div>
            </div>
          }
        >
          <div className="sync-diagnostics-body">
            {/* Devices List */}
            <div className="sync-subpanel-block">
              <div className="sync-subpanel-header">
                <strong>
                  {t('settings.sync.devices_list_title', { defaultValue: 'Vault Devices' })}
                </strong>
                {onRefreshDevices && (
                  <Button
                    tier="ghost"
                    size="sm"
                    leftIcon={<RefreshCw size={13} />}
                    onClick={() => void onRefreshDevices()}
                    disabled={isBusy}
                  >
                    {t('common.refresh', { defaultValue: 'Refresh' })}
                  </Button>
                )}
              </div>
              {devices.length === 0 ? (
                <div className="sync-empty-state">
                  {t('settings.sync.no_devices_loaded', {
                    defaultValue: 'No device profiles loaded yet.',
                  })}
                </div>
              ) : (
                <div className="sync-device-list">
                  {devices.map((device) => (
                    <div key={device.deviceId} className="sync-device-row">
                      <div className="sync-device-row-main">
                        <DevicePlatformIcon platform={device.platform} />
                        <div className="sync-device-meta">
                          <div className="sync-device-name-line">
                            <strong>{device.displayName}</strong>
                            {device.isCurrentDevice && (
                              <span className="sync-scope-tag is-current">
                                {t('settings.sync.this_device', { defaultValue: 'This device' })}
                              </span>
                            )}
                          </div>
                          <small>
                            {device.lastSyncedAtMs
                              ? `${t('settings.sync.last_success', { defaultValue: 'Last sync' })}: ${formatFriendlyTime(
                                  device.lastSyncedAtMs,
                                  '-',
                                  t
                                )}`
                              : t('settings.sync.never', { defaultValue: 'Never' })}
                            {' · '}
                            <code>{device.deviceId.slice(0, 8)}</code>
                          </small>
                        </div>
                      </div>
                      {!device.isCurrentDevice && onRemoveDevice && (
                        <Button
                          tier="secondary"
                          tone="danger"
                          size="sm"
                          onClick={() => void onRemoveDevice(device.deviceId, device.displayName)}
                          disabled={isBusy}
                        >
                          {t('common.remove', { defaultValue: 'Remove' })}
                        </Button>
                      )}
                    </div>
                  ))}
                </div>
              )}
            </div>

            {/* Activity Log */}
            <div className="sync-subpanel-block">
              <div className="sync-subpanel-header">
                <strong>
                  {t('settings.sync.activity_log_title', {
                    defaultValue: 'Recent Sync Activity',
                  })}
                </strong>
                {onRefreshActivityLogs && (
                  <Button
                    tier="ghost"
                    size="sm"
                    leftIcon={<RefreshCw size={13} />}
                    onClick={() => void onRefreshActivityLogs()}
                    disabled={isBusy}
                  >
                    {t('common.refresh', { defaultValue: 'Refresh' })}
                  </Button>
                )}
              </div>
              {activityLogs.length === 0 ? (
                <div className="sync-empty-state">
                  {t('settings.sync.no_activity_logs', {
                    defaultValue: 'No sync runs recorded on this device yet.',
                  })}
                </div>
              ) : (
                <div className="sync-activity-list">
                  {activityLogs.slice(0, 15).map((entry) => (
                    <div key={entry.id} className={`sync-activity-row is-${entry.outcome}`}>
                      <div className="sync-activity-top">
                        <span className={`sync-activity-outcome is-${entry.outcome}`}>
                          {t(`settings.sync.outcome_${entry.outcome}`, {
                            defaultValue: entry.outcome,
                          })}
                        </span>
                        <span className="sync-activity-trigger">
                          {t(`settings.sync.trigger_${entry.trigger}`, {
                            defaultValue: entry.trigger,
                          })}
                        </span>
                        <span className="sync-activity-time">
                          {formatFriendlyTime(entry.timestampMs, '-', t)} · {entry.durationMs}ms
                        </span>
                      </div>
                      {entry.outcome === 'error' ? (
                        <div className="sync-activity-error">
                          {entry.errorCode}: {entry.errorMessage}
                        </div>
                      ) : (
                        <div className="sync-activity-counts">
                          {t('settings.sync.activity_counts_detail', {
                            defaultValue: '↓{{pulled}} applied · ↑{{pushed}} published',
                            // Prefer operation counts; segment counts are the fallback the
                            // locale wording ("applied"/"published") does not describe.
                            pulled: entry.appliedCount || entry.pulledCount,
                            pushed: entry.publishedCount || entry.pushedCount,
                          })}
                        </div>
                      )}
                    </div>
                  ))}
                </div>
              )}
            </div>
          </div>
        </SettingsAccordion>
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
                    {isKeyRevealed ? recoveryKey : '••••••••••••••••••••••••'}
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

              <div className="sync-banner-box is-info" style={{ marginBottom: '10px' }}>
                <AlertCircle size={14} />
                <span>
                  {t('settings.sync.change_password_multidevice_note', {
                    defaultValue:
                      'Other connected devices will require the new master password the next time they unlock.',
                  })}
                </span>
              </div>

              <div style={{ padding: '0 4px 6px 4px' }}>
                <SegmentedSubTabs<'password' | 'recovery'>
                  size="sm"
                  ariaLabel={t('settings.sync.change_password', {
                    defaultValue: 'Change master password',
                  })}
                  activeTab={passwordChangeMode}
                  onChange={setPasswordChangeMode}
                  disabled={isBusy}
                  items={[
                    {
                      value: 'password',
                      icon: <KeyRound size={13} />,
                      label: t('settings.sync.change_password_mode_current', {
                        defaultValue: 'Use current password',
                      }),
                    },
                    {
                      value: 'recovery',
                      icon: <ShieldCheck size={13} />,
                      label: t('settings.sync.change_password_mode_recovery', {
                        defaultValue: 'Reset with recovery key',
                      }),
                    },
                  ]}
                />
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
                  loading={busyAction === 'change_password'}
                  leftIcon={<KeyRound size={14} />}
                  disabled={isBusy || !currentPassword || !nextPassword || !confirmPassword}
                >
                  {busyAction === 'change_password'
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
        onClose={closePairingModal}
        title={t('settings.sync.pair_device_modal_title', { defaultValue: 'Pair New Device' })}
        size="md"
        footer={
          <>
            <Button tier="secondary" onClick={closePairingModal}>
              {t('common.close', { defaultValue: 'Close' })}
            </Button>
            <Button
              tier="primary"
              feedback={copiedToken ? 'success' : 'idle'}
              leftIcon={copiedToken ? <Check size={14} /> : <Copy size={14} />}
              disabled={!displayedPairingToken}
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
              <SegmentedSubTabs<'pin' | 'master_password'>
                size="sm"
                ariaLabel={t('settings.sync.pairing_secret_label', {
                  defaultValue: 'Pairing secret mode',
                })}
                activeTab={pairingSecretMode}
                onChange={(nextMode) => {
                  setPairingSecretMode(nextMode);
                  setGeneratedBundle(null);
                  setPairingQrDataUrl(null);
                }}
                disabled={busyAction === 'create_pairing'}
                items={[
                  {
                    value: 'pin',
                    label: t('settings.sync.pairing_mode_pin', {
                      defaultValue: '6-digit One-Time PIN (Recommended)',
                    }),
                  },
                  {
                    value: 'master_password',
                    label: t('settings.sync.pairing_mode_master', {
                      defaultValue: 'Master Password',
                    }),
                  },
                ]}
              />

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
                    setPairingQrDataUrl(null);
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
            <>
              <div className="sync-pairing-pin-box">
                <span className="sync-pairing-pin-label">
                  {t('settings.sync.pairing_pin_label', { defaultValue: '6-digit Pairing PIN' })}
                </span>
                <strong className="sync-pairing-pin-value">{generatedBundle.pin}</strong>
              </div>
              <div className="sync-banner-box is-warning">
                <AlertCircle size={14} />
                <span>
                  {t('settings.sync.pairing_pin_ephemeral_note', {
                    defaultValue:
                      'One-time PIN: it will disappear once you close this window. Scan the QR code or copy the token now.',
                  })}
                </span>
              </div>
            </>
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

          <div className="sync-banner-box is-security" style={{ marginTop: '2px' }}>
            <ShieldCheck size={15} />
            <span>
              {t('settings.sync.pairing_security_note', {
                defaultValue:
                  'Your storage credentials and vault key are sealed with Argon2id + XChaCha20-Poly1305.',
              })}
            </span>
          </div>
        </div>
      </Modal>

      {/* Edit Storage & Credentials Modal */}
      <Modal
        isOpen={showEditProviderModal}
        onClose={() => setShowEditProviderModal(false)}
        title={t('settings.sync.edit_storage_modal_title', {
          defaultValue: 'Edit Storage Configuration & Credentials',
        })}
        size="md"
        footer={
          <>
            <Button tier="secondary" onClick={() => setShowEditProviderModal(false)}>
              {t('common.cancel', { defaultValue: 'Cancel' })}
            </Button>
            <Button
              tier="primary"
              loading={busyAction === 'update_provider'}
              onClick={() => void handleSaveEditProvider()}
              disabled={isBusy || isTestingEdit}
            >
              {t('common.save', { defaultValue: 'Save' })}
            </Button>
          </>
        }
      >
        <div style={{ display: 'flex', flexDirection: 'column', gap: '10px' }}>
          <div className="settings-section-content">
            <SyncProviderFields
              idPrefix="sync-edit"
              protocolType={editProtocolType}
              onProtocolChange={(next) => {
                setEditProtocolType(next);
                setEditTestSuccess(null);
                setEditTestError(null);
                setEditValidationError(null);
              }}
              selectedPresetId={editPresetId}
              onSelectPresetId={setEditPresetId}
              provider={editWebDav}
              onUpdateProvider={(patch) => setEditWebDav((prev) => ({ ...prev, ...patch }))}
              selectedS3PresetId={editS3PresetId}
              onSelectS3PresetId={setEditS3PresetId}
              s3Provider={editS3}
              onUpdateS3Provider={(patch) => setEditS3((prev) => ({ ...prev, ...patch }))}
              isBusy={isBusy}
              isTesting={isTestingEdit}
              testSuccess={editTestSuccess}
              testError={editTestError}
              onTestConnection={() => void handleTestEditProvider()}
              showProtocolSwitcher={false}
              includeAdvancedRemoteFields={true}
              stackSecretRow={true}
              onClearTestFeedback={() => {
                setEditTestSuccess(null);
                setEditTestError(null);
                setEditValidationError(null);
              }}
            />
          </div>
          {editValidationError && (
            <div className="sync-banner-box is-warning" role="alert">
              <AlertCircle size={15} />
              <span>{editValidationError}</span>
            </div>
          )}
        </div>
      </Modal>

      {/* Mandatory Recovery Key Backup Wizard Modal (post-creation) */}
      <Modal
        isOpen={Boolean(requireRecoveryBackupConfirm && recoveryKey)}
        onClose={() => {
          if (backupConfirmed) {
            onAcknowledgeRecoveryBackup?.();
          }
        }}
        closeOnOverlayClick={false}
        closeOnEsc={false}
        hideCloseButton={true}
        title={t('settings.sync.backup_wizard_title', {
          defaultValue: 'Back Up Your Emergency Recovery Key',
        })}
        size="md"
        footer={
          <Button
            tier="primary"
            disabled={!backupConfirmed}
            leftIcon={<Check size={15} />}
            onClick={() => onAcknowledgeRecoveryBackup?.()}
          >
            {t('settings.sync.backup_wizard_done', { defaultValue: 'Continue to Sync' })}
          </Button>
        }
      >
        {recoveryKey && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: '14px' }}>
            <div className="sync-banner-box is-warning">
              <ShieldCheck size={16} />
              <span>
                {t('settings.sync.backup_wizard_desc', {
                  defaultValue:
                    'Your vault is encrypted end-to-end. If you forget your master password, this recovery key is the ONLY way to recover your cloud data.',
                })}
              </span>
            </div>
            <div className="sync-recovery-box">
              <code className="sync-recovery-key-text">{recoveryKey}</code>
              <div className="sync-recovery-actions">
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
                  {t('settings.sync.export_recovery_key', { defaultValue: 'Export .txt' })}
                </Button>
              </div>
            </div>
            <Checkbox
              checked={backupConfirmed}
              onChange={setBackupConfirmed}
              label={t('settings.sync.backup_wizard_checkbox', {
                defaultValue: 'I have stored this recovery key in a safe place',
              })}
            />
          </div>
        )}
      </Modal>
    </div>
  );
}

export default SyncConnectedPanel;
