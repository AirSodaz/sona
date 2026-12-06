import {
  AlertCircle,
  Check,
  CheckCircle2,
  ClipboardPaste,
  DatabaseZap,
  ImageUp,
  KeyRound,
  Link2,
  QrCode,
  Search,
  ShieldCheck,
  Sparkles,
} from 'lucide-react';
import React from 'react';
import { useTranslation } from 'react-i18next';
import {
  type AnySyncProviderConfig,
  type DiscoveredVaultSummary,
  defaultSyncScopeConfig,
  type S3ObjectStoreConfig,
  type SyncCreateRequest,
  type SyncCreateResult,
  type SyncJoinPreview,
  type SyncJoinRequest,
  type SyncJoinWithPairingTokenRequest,
  type SyncPresetV1,
  type SyncPreviewJoinRequest,
  type SyncProviderDescriptor,
  type SyncRunResult,
  type SyncScopeConfig,
  type SyncUpgradeVaultRequest,
  type WebDavObjectStoreConfig,
} from '../../../types/sync';
import { Modal } from '../../Modal';
import { Switch } from '../../Switch';
import { Button } from '../../ui/Button';
import { Tooltip } from '../../ui/Tooltip';
import { SegmentedSubTabs } from '../SegmentedSubTabs';
import {
  ScenarioCardTabs,
  SettingsAccordion,
  SettingsItem,
  SettingsSection,
} from '../SettingsLayout';
import { PasswordInput } from './PasswordInput';
import { SyncProviderFields, validateProviderFields } from './SyncProviderFields';
import {
  detectProviderPresetId,
  detectS3ProviderPresetId,
  prefillEndpointTemplate,
  S3_PROVIDER_PRESETS,
  SYNC_PROVIDER_PRESETS,
  type SyncProtocolType,
  type WellKnownS3ProviderId,
  type WellKnownSyncProviderId,
} from './SyncProviderPresets';
import { SyncScopeMatrix } from './SyncScopeMatrix';
import {
  decodePairingQrFromBlob,
  decodeSyncPairingToken,
  isEncryptedPairingToken,
  isS3PairingPayload,
  isWebDavPairingPayload,
} from './syncPairing';
import { matchedScopeTemplate } from './syncScope';

export type SyncSetupMode = 'create' | 'join' | 'pair';
type InternalSetupTab = 'storage' | 'pair';
type ResolvedStorageStep = 'configure' | 'create' | 'join';

export interface SyncSetupPanelProps {
  busyAction: string | null;
  onCreate: (request: SyncCreateRequest) => Promise<SyncCreateResult>;
  onJoin: (request: SyncJoinRequest) => Promise<SyncRunResult>;
  onPreviewJoin: (request: SyncPreviewJoinRequest) => Promise<SyncJoinPreview>;
  onTestProvider: (config: AnySyncProviderConfig) => Promise<SyncProviderDescriptor>;
  onDiscoverVaults?: (config: AnySyncProviderConfig) => Promise<DiscoveredVaultSummary[]>;
  onJoinWithPairingToken?: (request: SyncJoinWithPairingTokenRequest) => Promise<SyncRunResult>;
  onUpgradeVault?: (request: SyncUpgradeVaultRequest) => Promise<SyncPresetV1>;
  initialProtocolType?: SyncProtocolType;
  initialSetupMode?: SyncSetupMode;
}

function evaluatePasswordStrength(password: string): {
  level: 'empty' | 'weak' | 'fair' | 'strong';
  score: number;
} {
  if (!password) return { level: 'empty', score: 0 };
  let score = 0;
  if (password.length >= 8) score += 1;
  if (password.length >= 12) score += 1;
  if (/[a-z]/.test(password) && /[A-Z]/.test(password)) score += 1;
  if (/\d/.test(password) && /[^A-Za-z0-9]/.test(password)) score += 1;
  if (score <= 1) return { level: 'weak', score: 1 };
  if (score <= 2) return { level: 'fair', score: 2 };
  return { level: 'strong', score: 3 };
}

export function SyncSetupPanel({
  busyAction,
  onCreate,
  onJoin,
  onPreviewJoin,
  onTestProvider,
  onDiscoverVaults,
  onJoinWithPairingToken,
  onUpgradeVault,
  initialProtocolType,
  initialSetupMode = 'create',
}: SyncSetupPanelProps): React.JSX.Element {
  const { t } = useTranslation();

  // Entry mode: unified storage connect-and-discover vs QR/code pairing
  const [activeTab, setActiveTab] = React.useState<InternalSetupTab>(
    initialSetupMode === 'pair' ? 'pair' : 'storage'
  );
  const [storageStep, setStorageStep] = React.useState<ResolvedStorageStep>(
    initialSetupMode === 'join' ? 'join' : 'configure'
  );
  const setupMode: SyncSetupMode =
    activeTab === 'pair' ? 'pair' : storageStep === 'join' ? 'join' : 'create';
  const [discoveredSummary, setDiscoveredSummary] = React.useState<DiscoveredVaultSummary | null>(
    null
  );

  // Provider state
  const [protocolType, setProtocolType] = React.useState<SyncProtocolType>(
    initialProtocolType ?? 'webdav'
  );
  const [selectedPresetId, setSelectedPresetId] =
    React.useState<WellKnownSyncProviderId>('nutstore');
  const [provider, setProvider] = React.useState<WebDavObjectStoreConfig>({
    serverUrl: prefillEndpointTemplate(SYNC_PROVIDER_PRESETS[0].defaultServerUrl),
    remoteRoot: 'Sona',
    username: '',
    password: '',
  });
  const [selectedS3PresetId, setSelectedS3PresetId] =
    React.useState<WellKnownS3ProviderId>('cloudflare-r2');
  const [s3Provider, setS3Provider] = React.useState<S3ObjectStoreConfig>({
    endpoint: prefillEndpointTemplate(S3_PROVIDER_PRESETS[0].defaultEndpoint),
    region: S3_PROVIDER_PRESETS[0].defaultRegion,
    bucket: S3_PROVIDER_PRESETS[0].defaultBucket,
    remoteRoot: S3_PROVIDER_PRESETS[0].defaultRemoteRoot,
    accessKeyId: '',
    secretAccessKey: '',
    forcePathStyle: S3_PROVIDER_PRESETS[0].defaultForcePathStyle,
  });

  const activeProviderConfig: AnySyncProviderConfig = protocolType === 's3' ? s3Provider : provider;

  // Encryption & Scope state
  const [masterPassword, setMasterPassword] = React.useState('');
  const [confirmPassword, setConfirmPassword] = React.useState('');
  const [preset, setPreset] = React.useState<SyncPresetV1>('standard');
  const [scope, setScope] = React.useState<SyncScopeConfig>(() =>
    defaultSyncScopeConfig('standard')
  );
  const [vaultId, setVaultId] = React.useState('');
  const [createRecoveryKey, setCreateRecoveryKey] = React.useState(true);
  const [unlockMethod, setUnlockMethod] = React.useState<'password' | 'recovery'>('password');

  // Pairing state
  const [pairingTokenInput, setPairingTokenInput] = React.useState('');
  const [pairingSecretInput, setPairingSecretInput] = React.useState('');
  const [pairingOverrideProviderSecret, setPairingOverrideProviderSecret] = React.useState('');
  const [pairingSuccessNotice, setPairingSuccessNotice] = React.useState<string | null>(null);
  const [pairingTokenError, setPairingTokenError] = React.useState<string | null>(null);
  const [isDecodingQr, setIsDecodingQr] = React.useState(false);
  const qrFileInputRef = React.useRef<HTMLInputElement>(null);

  // Join preview & multi-vault resolution state
  const [upgradeRequiredVaultId, setUpgradeRequiredVaultId] = React.useState<string | null>(null);
  const [discoveredVaults, setDiscoveredVaults] = React.useState<DiscoveredVaultSummary[] | null>(
    null
  );
  const [selectedVaultToJoin, setSelectedVaultToJoin] = React.useState<string>('default');
  const [isCreatingNewVault, setIsCreatingNewVault] = React.useState(false);
  const [pendingJoinPreview, setPendingJoinPreview] = React.useState<{
    vaultId: string;
    preview: SyncJoinPreview;
  } | null>(null);

  // Feedback state
  const [validationError, setValidationError] = React.useState<string | null>(null);
  const [testSuccess, setTestSuccess] = React.useState<string | null>(null);
  const [testError, setTestError] = React.useState<string | null>(null);
  const [isTesting, setIsTesting] = React.useState(false);
  const [isConnecting, setIsConnecting] = React.useState(false);

  const isBusy = Boolean(busyAction) || isTesting || isConnecting || isDecodingQr;
  const passwordStrength = evaluatePasswordStrength(masterPassword);

  const clearFeedback = () => {
    setTestSuccess(null);
    setTestError(null);
    setValidationError(null);
  };

  const resetStorageDetection = () => {
    setStorageStep('configure');
    setDiscoveredSummary(null);
    setUpgradeRequiredVaultId(null);
    clearFeedback();
  };

  const validateAndReturnError = (): string | null => {
    const providerErr = validateProviderFields(protocolType, provider, s3Provider);
    if (
      providerErr === 'http_not_local' ||
      providerErr === 'unsupported_scheme' ||
      providerErr === 'https'
    ) {
      return t('settings.sync.error_https_required', {
        defaultValue: 'Server URL must use HTTPS or a local/LAN address.',
      });
    }
    if (providerErr) {
      return t('settings.sync.validation_fill_all', {
        defaultValue: 'Fill in all provider credentials.',
      });
    }
    return null;
  };

  const handleTestConnection = async () => {
    const fieldErr = validateAndReturnError();
    if (fieldErr) {
      setValidationError(fieldErr);
      return;
    }
    setValidationError(null);
    setTestError(null);
    setIsTesting(true);
    try {
      const descriptor = await onTestProvider(activeProviderConfig);
      setTestSuccess(descriptor.displayName || (protocolType === 's3' ? 'S3 Storage' : 'WebDAV'));
    } catch (error) {
      setTestSuccess(null);
      const msg = error instanceof Error ? error.message : String(error);
      setTestError(
        msg ||
          t('settings.sync.detect_failed', {
            defaultValue: 'Connection failed. Check credentials and server URL.',
          })
      );
    } finally {
      setIsTesting(false);
    }
  };

  const handleDecodeQrBlob = async (blob: Blob) => {
    setIsDecodingQr(true);
    setPairingTokenError(null);
    try {
      const decoded = await decodePairingQrFromBlob(blob);
      if (!decoded) {
        setPairingTokenError(
          t('settings.sync.qr_decode_empty', {
            defaultValue: 'No valid pairing QR code found in the selected image.',
          })
        );
        return;
      }
      setPairingTokenInput(decoded);
      if (!isEncryptedPairingToken(decoded)) {
        applyDecodedLegacyPairing(decoded);
      }
    } catch (error) {
      setPairingTokenError(
        error instanceof Error
          ? error.message
          : t('settings.sync.qr_decode_failed', { defaultValue: 'Failed to decode QR image.' })
      );
    } finally {
      setIsDecodingQr(false);
    }
  };

  const applyDecodedLegacyPairing = (token: string): boolean => {
    const decoded = decodeSyncPairingToken(token);
    if (!decoded) {
      setPairingTokenError(
        t('settings.sync.invalid_token', { defaultValue: 'Invalid pairing token format.' })
      );
      return false;
    }
    setPairingTokenError(null);
    if (isS3PairingPayload(decoded)) {
      setProtocolType('s3');
      setS3Provider({
        endpoint: decoded.endpoint,
        region: decoded.region,
        bucket: decoded.bucket,
        remoteRoot: decoded.remoteRoot,
        accessKeyId: decoded.accessKeyId,
        secretAccessKey: decoded.secretAccessKey || s3Provider.secretAccessKey,
        forcePathStyle: Boolean(decoded.forcePathStyle),
      });
      setSelectedS3PresetId(detectS3ProviderPresetId(decoded.endpoint));
    } else if (isWebDavPairingPayload(decoded)) {
      setProtocolType('webdav');
      setProvider({
        serverUrl: decoded.serverUrl,
        remoteRoot: decoded.remoteRoot,
        username: decoded.username,
        password: decoded.providerPassword || provider.password,
      });
      setSelectedPresetId(detectProviderPresetId(decoded.serverUrl));
    }
    setVaultId(decoded.vaultId);
    setPairingTokenInput('');
    setActiveTab('storage');
    setStorageStep('join');
    setDiscoveredSummary(null);
    setPairingSuccessNotice(
      t('settings.sync.pairing_applied_notice', {
        defaultValue: 'Imported connection parameters from device (Vault: {{vaultId}})',
        vaultId: decoded.vaultId,
      })
    );
    return true;
  };

  const isEncryptedV3Token = isEncryptedPairingToken(pairingTokenInput);

  const handleApplyPairingToken = async () => {
    const trimmed = pairingTokenInput.trim();
    if (!trimmed) return;
    if (isEncryptedPairingToken(trimmed)) {
      if (!onJoinWithPairingToken) {
        setPairingTokenError(
          t('settings.sync.v3_pairing_unsupported', {
            defaultValue: 'Encrypted pairing join is unavailable in this mode.',
          })
        );
        return;
      }
      if (!pairingSecretInput.trim()) {
        setPairingTokenError(
          t('settings.sync.pairing_secret_required', {
            defaultValue: 'Enter the 6-digit pairing PIN or master password.',
          })
        );
        return;
      }
      setPairingTokenError(null);
      setIsConnecting(true);
      try {
        await onJoinWithPairingToken({
          token: trimmed,
          secret: pairingSecretInput.trim(),
          ...(pairingOverrideProviderSecret.trim()
            ? { providerPassword: pairingOverrideProviderSecret }
            : {}),
          scope,
        });
        setPairingTokenInput('');
        setPairingSecretInput('');
        setPairingOverrideProviderSecret('');
      } catch (err) {
        setPairingTokenError(err instanceof Error ? err.message : String(err));
      } finally {
        setIsConnecting(false);
      }
      return;
    }
    applyDecodedLegacyPairing(trimmed);
  };

  const maybePromptV2Upgrade = (error: unknown, targetVaultId: string): boolean => {
    const message =
      error instanceof Error ? error.message.toLowerCase() : String(error).toLowerCase();
    if (
      onUpgradeVault &&
      (message.includes('vault version 2') ||
        message.includes('protocol version 2') ||
        message.includes('vault version 3') ||
        message.includes('protocol version 3') ||
        message.includes('legacy protocol version') ||
        message.includes('upgrade remote vault'))
    ) {
      setUpgradeRequiredVaultId(targetVaultId);
      return true;
    }
    return false;
  };

  const handleUpgradeAndJoin = async () => {
    if (!onUpgradeVault || !upgradeRequiredVaultId) return;
    setIsConnecting(true);
    try {
      await onUpgradeVault({
        provider: activeProviderConfig,
        vaultId: upgradeRequiredVaultId,
        masterPassword,
      });
      await onJoin({
        provider: activeProviderConfig,
        vaultId: upgradeRequiredVaultId,
        masterPassword,
        scope,
      });
      setUpgradeRequiredVaultId(null);
    } catch {
      // Structured error handled by parent
    } finally {
      setIsConnecting(false);
    }
  };

  const initiateJoinWithPreview = async (targetVaultId: string) => {
    try {
      const preview = await onPreviewJoin({
        provider: activeProviderConfig,
        vaultId: targetVaultId,
        masterPassword,
      });
      setPendingJoinPreview({ vaultId: targetVaultId, preview });
    } catch (err) {
      if (maybePromptV2Upgrade(err, targetVaultId)) {
        return;
      }
      throw err;
    }
  };

  const handleConfirmJoinPreview = async () => {
    if (!pendingJoinPreview) return;
    setIsConnecting(true);
    try {
      await onJoin({
        provider: activeProviderConfig,
        vaultId: pendingJoinPreview.vaultId,
        masterPassword,
        scope,
      });
      setPendingJoinPreview(null);
    } catch (err) {
      maybePromptV2Upgrade(err, pendingJoinPreview.vaultId);
    } finally {
      setIsConnecting(false);
    }
  };

  const handleDetectStorageAndContinue = async () => {
    const fieldErr = validateAndReturnError();
    if (fieldErr) {
      setValidationError(fieldErr);
      return;
    }
    setValidationError(null);
    setTestError(null);
    setUpgradeRequiredVaultId(null);
    setIsConnecting(true);
    try {
      if (onDiscoverVaults) {
        const vaults = await onDiscoverVaults(activeProviderConfig);
        if (vaults.length === 0) {
          setDiscoveredSummary(null);
          setVaultId('');
          setStorageStep('create');
          setUnlockMethod('password');
          setTestSuccess(
            t('settings.sync.storage_ready_new_vault', {
              defaultValue: 'Storage connected — no existing vault found. Ready to create one.',
            })
          );
          return;
        }
        if (vaults.length === 1) {
          setDiscoveredSummary(vaults[0]);
          setVaultId(vaults[0].vaultId);
          setStorageStep('join');
          setTestSuccess(
            t('settings.sync.vault_detected_single', {
              defaultValue: 'Found vault: {{vaultId}}',
              vaultId: vaults[0].vaultId,
            })
          );
          return;
        }
        setDiscoveredVaults(vaults);
        setSelectedVaultToJoin(vaults[0].vaultId);
        setIsCreatingNewVault(false);
        return;
      }
      const descriptor = await onTestProvider(activeProviderConfig);
      setTestSuccess(descriptor.displayName || (protocolType === 's3' ? 'S3 Storage' : 'WebDAV'));
      setStorageStep('create');
    } catch (err) {
      setTestSuccess(null);
      const msg = err instanceof Error ? err.message : String(err);
      setValidationError(
        msg ||
          t('settings.sync.discover_failed', {
            defaultValue: 'Failed to inspect remote storage. Check your URL and credentials.',
          })
      );
    } finally {
      setIsConnecting(false);
    }
  };

  const handleSaveAndSync = async () => {
    const fieldErr = validateAndReturnError();
    if (fieldErr) {
      setValidationError(fieldErr);
      return;
    }
    if (!masterPassword) {
      setValidationError(
        setupMode === 'join' && unlockMethod === 'recovery'
          ? t('settings.sync.validation_recovery_key', {
              defaultValue: 'Enter your emergency recovery key.',
            })
          : t('settings.sync.validation_master_password', {
              defaultValue: 'Enter a master password.',
            })
      );
      return;
    }
    if (setupMode === 'create' && masterPassword !== confirmPassword) {
      setValidationError(
        t('settings.sync.validation_password_match', {
          defaultValue: 'The master password confirmation does not match.',
        })
      );
      return;
    }

    setValidationError(null);
    setUpgradeRequiredVaultId(null);
    setIsConnecting(true);

    try {
      if (setupMode === 'join') {
        const trimmedId = vaultId.trim();
        if (trimmedId) {
          await initiateJoinWithPreview(trimmedId);
          return;
        }
        if (onDiscoverVaults) {
          const vaults = await onDiscoverVaults(activeProviderConfig);
          if (vaults.length === 0) {
            setValidationError(
              t('settings.sync.no_vaults_found', {
                defaultValue:
                  'No existing sync vaults found on this storage. Switch to "Create New Vault" to initialize one.',
              })
            );
            return;
          }
          if (vaults.length === 1) {
            await initiateJoinWithPreview(vaults[0].vaultId);
            return;
          }
          setDiscoveredVaults(vaults);
          setSelectedVaultToJoin(vaults[0].vaultId);
          setIsCreatingNewVault(false);
          return;
        }
        await initiateJoinWithPreview('default');
        return;
      }

      // setupMode === 'create'
      const requestedVaultId = vaultId.trim() || 'default';
      if (onDiscoverVaults && !vaultId.trim()) {
        const vaults = await onDiscoverVaults(activeProviderConfig);
        if (vaults.length === 1) {
          setDiscoveredVaults(vaults);
          setSelectedVaultToJoin(vaults[0].vaultId);
          setIsCreatingNewVault(false);
          return;
        }
        if (vaults.length > 1) {
          setDiscoveredVaults(vaults);
          setSelectedVaultToJoin(vaults[0].vaultId);
          setIsCreatingNewVault(false);
          return;
        }
      }

      await onCreate({
        provider: activeProviderConfig,
        preset,
        scope,
        masterPassword,
        createRecoveryKey,
        vaultId: requestedVaultId,
      });
    } catch (err) {
      const msg = err instanceof Error ? err.message : '';
      if (msg) {
        setValidationError(msg);
      }
    } finally {
      setIsConnecting(false);
    }
  };

  const handleConfirmMultiVaultSelection = async () => {
    if (isCreatingNewVault) {
      setDiscoveredSummary(null);
      setStorageStep('create');
      setUnlockMethod('password');
      setDiscoveredVaults(null);
      return;
    }
    const chosen = (discoveredVaults ?? []).find((v) => v.vaultId === selectedVaultToJoin) ?? null;
    setDiscoveredSummary(chosen);
    setVaultId(selectedVaultToJoin);
    setStorageStep('join');
    setDiscoveredVaults(null);
    if (masterPassword.trim()) {
      setIsConnecting(true);
      try {
        await initiateJoinWithPreview(selectedVaultToJoin);
      } catch {
        // Handled by parent / state
      } finally {
        setIsConnecting(false);
      }
    }
  };

  return (
    <div className="sync-setup-clean">
      {pairingSuccessNotice && (
        <div className="sync-banner-box is-info">
          <CheckCircle2 size={16} />
          <span>{pairingSuccessNotice}</span>
        </div>
      )}

      {/* Streamlined 2-way Setup Mode Selector */}
      <SettingsSection
        title={t('settings.sync.setup_mode_title', { defaultValue: 'Choose Setup Method' })}
        description={t('settings.sync.setup_mode_desc', {
          defaultValue:
            'Connect cloud storage to create or join a vault automatically, or pair instantly via QR / code from another device.',
        })}
      >
        <ScenarioCardTabs<InternalSetupTab>
          columns={2}
          ariaLabel="Sync setup mode"
          className="sync-entry-mode-tabs"
          activeTab={activeTab}
          disabled={isBusy}
          onChange={(mode) => {
            setActiveTab(mode);
            clearFeedback();
          }}
          items={[
            {
              value: 'storage',
              label: t('settings.sync.mode_storage_title', {
                defaultValue: 'Connect Cloud Storage',
              }),
              description: t('settings.sync.mode_storage_desc', {
                defaultValue:
                  'First device or manual setup: verify WebDAV / S3 and auto-detect existing vaults',
              }),
              icon: <DatabaseZap size={18} />,
            },
            {
              value: 'pair',
              label: t('settings.sync.mode_pair_title', { defaultValue: 'Pair via QR / Code' }),
              description: t('settings.sync.mode_pair_desc', {
                defaultValue:
                  'Fastest for adding a device: import encrypted pairing code or QR + 6-digit PIN',
              }),
              icon: <QrCode size={18} />,
            },
          ]}
        />
      </SettingsSection>

      {activeTab === 'pair' ? (
        <SettingsSection
          id="settings-sync-pairing"
          title={t('settings.sync.pairing_modal_title', { defaultValue: 'Import Pairing Code' })}
          description={t('settings.sync.pairing_modal_desc', {
            defaultValue:
              'Paste the pairing code (sonasync://v3?... or v1/v2) or import a pairing QR code image from your existing device.',
          })}
        >
          <SettingsItem
            title={t('settings.sync.pairing_import_card_title', {
              defaultValue: 'Pairing Credentials',
            })}
            layout="vertical"
          >
            <div
              className="sync-pairing-inline-body"
              onPaste={(event) => {
                const items = event.clipboardData?.items;
                if (!items) return;
                for (const item of items) {
                  if (item.type.startsWith('image/')) {
                    const file = item.getAsFile();
                    if (file) {
                      event.preventDefault();
                      void handleDecodeQrBlob(file);
                      return;
                    }
                  }
                }
              }}
            >
              <div className="sync-import-token-box">
                <div className="sync-import-token-header">
                  <span className="sync-import-token-label">
                    <Link2 size={13} />
                    {t('settings.sync.pairing_token_label', { defaultValue: 'Pairing code' })}
                  </span>
                  <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap' }}>
                    <input
                      ref={qrFileInputRef}
                      type="file"
                      accept="image/*"
                      style={{ display: 'none' }}
                      onChange={(e) => {
                        const file = e.target.files?.[0];
                        e.target.value = '';
                        if (file) {
                          void handleDecodeQrBlob(file);
                        }
                      }}
                    />
                    <Button
                      tier="secondary"
                      size="sm"
                      loading={isDecodingQr}
                      leftIcon={<ImageUp size={13} />}
                      onClick={() => qrFileInputRef.current?.click()}
                      disabled={isBusy}
                    >
                      {t('settings.sync.import_qr_image', { defaultValue: 'Import QR Image' })}
                    </Button>
                    <Button
                      tier="secondary"
                      size="sm"
                      leftIcon={<ClipboardPaste size={13} />}
                      onClick={async () => {
                        try {
                          if (navigator.clipboard?.read) {
                            const clipItems = await navigator.clipboard.read();
                            for (const clipItem of clipItems) {
                              const imageType = clipItem.types.find((tp) =>
                                tp.startsWith('image/')
                              );
                              if (imageType) {
                                const blob = await clipItem.getType(imageType);
                                await handleDecodeQrBlob(blob);
                                return;
                              }
                            }
                          }
                          const text = await navigator.clipboard.readText();
                          if (text) {
                            setPairingTokenInput(text.trim());
                            setPairingTokenError(null);
                          }
                        } catch {
                          // Clipboard access denied
                        }
                      }}
                      disabled={isBusy}
                    >
                      {t('common.paste', { defaultValue: 'Paste' })}
                    </Button>
                  </div>
                </div>
                <textarea
                  className="settings-input sync-monospace-input sync-token-textarea"
                  rows={4}
                  placeholder="sonasync://v3?data=... or paste a QR screenshot (Ctrl+V)"
                  value={pairingTokenInput}
                  onChange={(e) => {
                    setPairingTokenInput(e.target.value);
                    setPairingTokenError(null);
                  }}
                />
              </div>

              {isEncryptedV3Token && (
                <div className="sync-v3-pairing-secret-fields">
                  <label className="sync-field-label" htmlFor="sync-pairing-pin-or-password">
                    {t('settings.sync.pairing_secret_label', {
                      defaultValue: '6-digit Pairing PIN or Master Password',
                    })}
                  </label>
                  <PasswordInput
                    id="sync-pairing-pin-or-password"
                    ariaLabel={t('settings.sync.pairing_secret_label', {
                      defaultValue: '6-digit Pairing PIN or Master Password',
                    })}
                    value={pairingSecretInput}
                    onChange={(e) => {
                      setPairingSecretInput(e.target.value);
                      setPairingTokenError(null);
                    }}
                    placeholder="123456"
                  />
                  <label className="sync-field-label" htmlFor="sync-pairing-override-secret">
                    {t('settings.sync.pairing_override_secret_label', {
                      defaultValue: 'Cloud Storage Password (only if excluded from token)',
                    })}
                  </label>
                  <PasswordInput
                    id="sync-pairing-override-secret"
                    ariaLabel={t('settings.sync.pairing_override_secret_label', {
                      defaultValue: 'Cloud Storage Password',
                    })}
                    value={pairingOverrideProviderSecret}
                    onChange={(e) => setPairingOverrideProviderSecret(e.target.value)}
                    placeholder={t('common.optional', { defaultValue: 'Optional' })}
                  />
                </div>
              )}

              {pairingTokenError && (
                <div className="sync-banner-box is-error" role="alert">
                  <AlertCircle size={15} />
                  <span>{pairingTokenError}</span>
                </div>
              )}

              <div className="sync-banner-box is-security">
                <ShieldCheck size={15} />
                <span>
                  {isEncryptedV3Token
                    ? t('settings.sync.pairing_v3_security_note', {
                        defaultValue:
                          'Encrypted pairing tokens (sonasync://v3) protect your cloud credentials and vault key with Argon2id + XChaCha20-Poly1305 using your 6-digit PIN or Master Password.',
                      })
                    : t('settings.sync.pairing_security_note', {
                        defaultValue:
                          'The pairing code contains server metadata only. You will still need to enter your Master Password on the second device to unlock.',
                      })}
                </span>
              </div>

              <div className="sync-setup-footer">
                <Button
                  tier="primary"
                  loading={isConnecting}
                  leftIcon={<CheckCircle2 size={15} />}
                  onClick={() => void handleApplyPairingToken()}
                  disabled={
                    !pairingTokenInput.trim() ||
                    (isEncryptedV3Token && !pairingSecretInput.trim()) ||
                    isBusy
                  }
                >
                  {isEncryptedV3Token
                    ? t('settings.sync.pairing_join_action', {
                        defaultValue: 'Join with Pairing Code',
                      })
                    : t('common.import', { defaultValue: 'Import' })}
                </Button>
              </div>
            </div>
          </SettingsItem>
        </SettingsSection>
      ) : (
        <>
          {/* Section 1: Storage Provider */}
          <SettingsSection
            title={t('settings.sync.section_storage', {
              defaultValue: 'Cloud Storage Configuration',
            })}
            description={t('settings.sync.section_storage_desc', {
              defaultValue:
                'Configure your storage endpoint and credentials for encrypted data synchronization.',
            })}
          >
            <SyncProviderFields
              protocolType={protocolType}
              onProtocolChange={(next) => {
                setProtocolType(next);
                resetStorageDetection();
              }}
              selectedPresetId={selectedPresetId}
              onSelectPresetId={(id) => {
                setSelectedPresetId(id);
                resetStorageDetection();
              }}
              provider={provider}
              onUpdateProvider={(patch) => {
                setProvider((prev) => ({ ...prev, ...patch }));
                if (storageStep !== 'configure') {
                  resetStorageDetection();
                }
              }}
              selectedS3PresetId={selectedS3PresetId}
              onSelectS3PresetId={(id) => {
                setSelectedS3PresetId(id);
                resetStorageDetection();
              }}
              s3Provider={s3Provider}
              onUpdateS3Provider={(patch) => {
                setS3Provider((prev) => ({ ...prev, ...patch }));
                if (storageStep !== 'configure') {
                  resetStorageDetection();
                }
              }}
              isBusy={isBusy}
              isTesting={isTesting}
              testSuccess={testSuccess}
              testError={testError}
              onTestConnection={() => void handleTestConnection()}
              onClearTestFeedback={clearFeedback}
            />

            {storageStep !== 'configure' && (
              <div className="sync-banner-box is-info" style={{ marginTop: '12px' }}>
                <CheckCircle2 size={16} />
                <span style={{ flex: 1 }}>
                  {storageStep === 'join'
                    ? t('settings.sync.detected_join_banner', {
                        defaultValue:
                          'Existing vault "{{vaultId}}" detected on this storage. Enter your master password or recovery key to unlock and join.',
                        vaultId: discoveredSummary?.vaultId || vaultId || 'default',
                      })
                    : t('settings.sync.detected_create_banner', {
                        defaultValue:
                          'No existing vault found on this storage. Set a master password below to initialize a new encrypted vault.',
                      })}
                </span>
                <Button
                  tier="ghost"
                  size="sm"
                  onClick={() => {
                    if (storageStep === 'join') {
                      setStorageStep('create');
                      setUnlockMethod('password');
                      setDiscoveredSummary(null);
                    } else {
                      setStorageStep('join');
                    }
                  }}
                  disabled={isBusy}
                >
                  {storageStep === 'join'
                    ? t('settings.sync.switch_to_create_vault', {
                        defaultValue: 'Create new vault instead',
                      })
                    : t('settings.sync.switch_to_join_vault', {
                        defaultValue: 'Join existing vault',
                      })}
                </Button>
              </div>
            )}

            {storageStep === 'configure' && (
              <div className="sync-setup-footer" style={{ paddingTop: '14px' }}>
                {validationError && (
                  <div
                    className="sync-banner-box is-warning"
                    role="alert"
                    style={{ width: '100%', maxWidth: '460px' }}
                  >
                    <AlertCircle size={16} />
                    <span>{validationError}</span>
                  </div>
                )}
                <div
                  style={{ display: 'flex', gap: '10px', flexWrap: 'wrap', alignItems: 'center' }}
                >
                  <Button
                    tier="ghost"
                    size="sm"
                    onClick={() => {
                      setValidationError(null);
                      setStorageStep('create');
                    }}
                    disabled={isBusy}
                  >
                    {t('settings.sync.manual_configure_action', {
                      defaultValue: 'Configure manually',
                    })}
                  </Button>
                  <Button
                    tier="primary"
                    loading={isConnecting}
                    leftIcon={<Search size={16} />}
                    className="sync-save-btn"
                    onClick={() => void handleDetectStorageAndContinue()}
                    disabled={isBusy}
                  >
                    {isConnecting
                      ? t('settings.sync.connecting_and_detecting', {
                          defaultValue: 'Connecting and detecting storage...',
                        })
                      : t('settings.sync.connect_and_check_storage', {
                          defaultValue: 'Connect & Check Storage',
                        })}
                  </Button>
                </div>
              </div>
            )}
          </SettingsSection>

          {storageStep !== 'configure' && (
            <>
              {/* Section 2: End-to-End Encryption */}
              <SettingsSection
                id={unlockMethod !== 'password' ? 'settings-sync-encryption' : undefined}
                title={t('settings.sync.section_encryption', {
                  defaultValue: 'End-to-End Encryption',
                })}
                description={t('settings.sync.section_encryption_desc', {
                  defaultValue:
                    'Your transcripts and data are encrypted locally before uploading. The storage provider cannot read them.',
                })}
              >
                {setupMode === 'join' && (
                  <SettingsItem
                    title={t('settings.sync.unlock_mode', {
                      defaultValue: 'Authentication method',
                    })}
                    hint={t('settings.sync.unlock_mode_hint', {
                      defaultValue:
                        'Use master password for encryption, or existing recovery key to decrypt',
                    })}
                  >
                    <SegmentedSubTabs<'password' | 'recovery'>
                      size="sm"
                      ariaLabel={t('settings.sync.unlock_mode', {
                        defaultValue: 'Authentication method',
                      })}
                      activeTab={unlockMethod}
                      onChange={setUnlockMethod}
                      items={[
                        {
                          value: 'password',
                          label: (
                            <span>
                              {t('settings.sync.use_master_password', {
                                defaultValue: 'Master password',
                              })}
                            </span>
                          ),
                          icon: <KeyRound size={13} />,
                        },
                        {
                          value: 'recovery',
                          label: (
                            <span>
                              {t('settings.sync.use_recovery_key', {
                                defaultValue: 'Emergency recovery key',
                              })}
                            </span>
                          ),
                          icon: <ShieldCheck size={13} />,
                        },
                      ]}
                    />
                  </SettingsItem>
                )}

                {setupMode === 'create' || unlockMethod === 'password' ? (
                  <>
                    <SettingsItem
                      id="settings-sync-encryption"
                      title={t('settings.sync.master_password', {
                        defaultValue: 'Master password',
                      })}
                      hint={t('settings.sync.master_password_hint', {
                        defaultValue:
                          'Encrypts your sync data. All devices must use this password to unlock and sync.',
                      })}
                    >
                      <div style={{ width: '100%', maxWidth: '380px' }}>
                        <PasswordInput
                          id="sync-master-password"
                          ariaLabel={t('settings.sync.master_password', {
                            defaultValue: 'Master password',
                          })}
                          value={masterPassword}
                          onChange={(e) => setMasterPassword(e.target.value)}
                          disabled={isBusy}
                          style={{ width: '100%' }}
                        />
                        {setupMode === 'create' && masterPassword && (
                          <div className={`sync-password-strength is-${passwordStrength.level}`}>
                            <div className="sync-password-strength-bars">
                              {[1, 2, 3].map((step) => (
                                <span
                                  key={step}
                                  className={passwordStrength.score >= step ? 'is-filled' : ''}
                                />
                              ))}
                            </div>
                            <span>
                              {passwordStrength.level === 'weak'
                                ? t('settings.sync.password_weak', {
                                    defaultValue: 'Weak — use 12+ characters with mixed types',
                                  })
                                : passwordStrength.level === 'fair'
                                  ? t('settings.sync.password_fair', {
                                      defaultValue: 'Fair strength',
                                    })
                                  : t('settings.sync.password_strong', {
                                      defaultValue: 'Strong master password',
                                    })}
                            </span>
                          </div>
                        )}
                      </div>
                    </SettingsItem>

                    {setupMode === 'create' && (
                      <SettingsItem
                        title={t('settings.sync.confirm_password', {
                          defaultValue: 'Confirm password',
                        })}
                        hint={t('settings.sync.confirm_password_hint', {
                          defaultValue: 'Re-enter your master password',
                        })}
                      >
                        <PasswordInput
                          id="sync-confirm-password"
                          ariaLabel={t('settings.sync.confirm_password', {
                            defaultValue: 'Confirm password',
                          })}
                          value={confirmPassword}
                          onChange={(e) => setConfirmPassword(e.target.value)}
                          disabled={isBusy}
                          style={{ width: '100%', maxWidth: '380px' }}
                        />
                      </SettingsItem>
                    )}
                  </>
                ) : (
                  <SettingsItem
                    title={t('settings.sync.use_recovery_key', {
                      defaultValue: 'Emergency recovery key',
                    })}
                    hint={t('settings.sync.recovery_key_join_hint', {
                      defaultValue:
                        'If you forgot the master password, you can enter the emergency recovery key saved when this vault was created to decrypt and join.',
                    })}
                  >
                    <input
                      id="sync-recovery-key-input"
                      className="settings-input sync-monospace-input"
                      type="text"
                      aria-label={t('settings.sync.use_recovery_key', {
                        defaultValue: 'Emergency recovery key',
                      })}
                      placeholder={t('settings.sync.recovery_key_placeholder', {
                        defaultValue: 'Paste the recovery key saved during vault creation',
                      })}
                      value={masterPassword}
                      onChange={(e) => setMasterPassword(e.target.value)}
                      disabled={isBusy}
                      style={{ width: '100%', maxWidth: '380px' }}
                    />
                  </SettingsItem>
                )}
              </SettingsSection>

              {/* Section 3: Sync Scope & Advanced Settings */}
              <SettingsSection
                title={t('settings.sync.scope_selector_label', { defaultValue: 'Sync Scope' })}
                description={t('settings.sync.preset_hint', {
                  defaultValue:
                    'Choose which data domains participate in cloud sync on this device.',
                })}
              >
                <SettingsItem
                  title={t('settings.sync.preset', { defaultValue: 'Sync preset' })}
                  layout="vertical"
                >
                  <SyncScopeMatrix
                    compact
                    collapsibleDetails
                    value={scope}
                    disabled={isBusy}
                    onSelectPresetShortcut={(nextPreset) => setPreset(nextPreset)}
                    onChange={(next) => {
                      setScope(next);
                      const matched = matchedScopeTemplate(next);
                      if (matched === 'content' || matched === 'standard' || matched === 'full') {
                        setPreset(matched);
                      } else if (matched === 'privacy') {
                        setPreset('standard');
                      }
                    }}
                  />
                </SettingsItem>
              </SettingsSection>

              <SettingsSection>
                <SettingsAccordion
                  title={
                    <div className="settings-accordion-copy">
                      <div className="settings-accordion-copy-title">
                        {t('settings.sync.advanced_settings_title', {
                          defaultValue: 'Advanced Settings',
                        })}
                      </div>
                      <div className="settings-accordion-copy-hint">
                        {t('settings.sync.advanced_options', {
                          defaultValue: 'Remote directory, Vault ID, Recovery key option',
                        })}
                      </div>
                    </div>
                  }
                >
                  <SettingsItem
                    title={t('settings.sync.remote_root', { defaultValue: 'Remote root' })}
                    hint={t('settings.sync.remote_root_hint', {
                      defaultValue: 'Folder name on the remote storage, default is Sona',
                    })}
                  >
                    <input
                      id="sync-remote-root"
                      className="settings-input"
                      type="text"
                      aria-label={t('settings.sync.remote_root', { defaultValue: 'Remote root' })}
                      value={protocolType === 's3' ? s3Provider.remoteRoot : provider.remoteRoot}
                      onChange={(e) => {
                        if (protocolType === 's3') {
                          setS3Provider((prev) => ({ ...prev, remoteRoot: e.target.value }));
                        } else {
                          setProvider((prev) => ({ ...prev, remoteRoot: e.target.value }));
                        }
                      }}
                      disabled={isBusy}
                      style={{ width: '100%', maxWidth: '380px' }}
                    />
                  </SettingsItem>

                  {protocolType === 's3' && (
                    <SettingsItem
                      title={t('settings.sync.s3_force_path_style', {
                        defaultValue: 'Force Path-style URLs',
                      })}
                      hint={t('settings.sync.s3_force_path_style_hint', {
                        defaultValue:
                          'Required for MinIO and private IP gateways; public cloud providers generally leave this off',
                      })}
                    >
                      <Switch
                        id="sync-s3-force-path-style"
                        checked={Boolean(s3Provider.forcePathStyle)}
                        onChange={(val) =>
                          setS3Provider((prev) => ({ ...prev, forcePathStyle: val }))
                        }
                        disabled={isBusy}
                      />
                    </SettingsItem>
                  )}

                  <SettingsItem
                    title={t('settings.sync.vault_id_custom', { defaultValue: 'Target Vault ID' })}
                    hint={t('settings.sync.vault_id_custom_hint', {
                      defaultValue: 'Leave empty for auto-discovery or default vault ("default")',
                    })}
                  >
                    <input
                      id="sync-vault-id"
                      className="settings-input sync-monospace-input"
                      type="text"
                      aria-label={t('settings.sync.vault_id', { defaultValue: 'Vault ID' })}
                      placeholder="default"
                      value={vaultId}
                      onChange={(e) => setVaultId(e.target.value)}
                      disabled={isBusy}
                      style={{ width: '100%', maxWidth: '380px' }}
                    />
                  </SettingsItem>

                  {setupMode === 'create' && (
                    <SettingsItem
                      title={t('settings.sync.create_recovery_key_label', {
                        defaultValue: 'Emergency Recovery Key',
                      })}
                      hint={t('settings.sync.create_recovery_key_hint', {
                        defaultValue:
                          'Generate a recovery key to restore access if you forget your master password.',
                      })}
                    >
                      <Switch
                        id="sync-create-recovery-key"
                        aria-label={t('settings.sync.create_recovery_key_label', {
                          defaultValue: 'Emergency Recovery Key',
                        })}
                        checked={createRecoveryKey}
                        onChange={(checked) => setCreateRecoveryKey(checked)}
                        disabled={isBusy}
                      />
                    </SettingsItem>
                  )}
                </SettingsAccordion>
              </SettingsSection>

              {/* Submit Action Footer */}
              <div className="sync-setup-footer">
                {upgradeRequiredVaultId && onUpgradeVault && (
                  <div
                    className="sync-banner-box is-warning"
                    style={{ width: '100%', maxWidth: '460px' }}
                  >
                    <AlertCircle size={16} />
                    <div style={{ flex: 1 }}>
                      <div>
                        {t('settings.sync.v2_upgrade_prompt', {
                          defaultValue:
                            'Remote vault "{{vaultId}}" uses a legacy sync protocol. Upgrade it to v4 to enable ETag polling, segment-level sync, and granular scopes.',
                          vaultId: upgradeRequiredVaultId,
                        })}
                      </div>
                      <Button
                        tier="primary"
                        size="sm"
                        style={{ marginTop: '8px' }}
                        loading={isConnecting}
                        onClick={() => void handleUpgradeAndJoin()}
                      >
                        {t('settings.sync.upgrade_v2_to_v3_action', {
                          defaultValue: 'Upgrade Vault to v4 & Join',
                        })}
                      </Button>
                    </div>
                  </div>
                )}

                {validationError && (
                  <div
                    className="sync-banner-box is-warning"
                    role="alert"
                    style={{ width: '100%', maxWidth: '460px' }}
                  >
                    <AlertCircle size={16} />
                    <span>{validationError}</span>
                  </div>
                )}

                <Button
                  tier="primary"
                  loading={isConnecting}
                  leftIcon={<CheckCircle2 size={16} />}
                  className="sync-save-btn"
                  onClick={() => void handleSaveAndSync()}
                  disabled={isBusy}
                >
                  {isConnecting
                    ? t('settings.sync.connecting_and_detecting', {
                        defaultValue: 'Connecting and detecting storage...',
                      })
                    : storageStep === 'join'
                      ? t('settings.sync.preview_and_join', {
                          defaultValue: 'Preview & Join Vault',
                        })
                      : t('settings.sync.save_and_enable', { defaultValue: 'Create Vault & Sync' })}
                </Button>
              </div>
            </>
          )}
        </>
      )}

      {/* Join Merge Preview Modal */}
      <Modal
        isOpen={pendingJoinPreview !== null}
        onClose={() => setPendingJoinPreview(null)}
        title={t('settings.sync.join_preview_title', { defaultValue: 'Confirm Vault Merge' })}
        size="md"
        footer={
          <>
            <Button tier="secondary" onClick={() => setPendingJoinPreview(null)}>
              {t('common.cancel', { defaultValue: 'Cancel' })}
            </Button>
            <Button
              tier="primary"
              loading={isConnecting}
              leftIcon={<Check size={15} />}
              onClick={() => void handleConfirmJoinPreview()}
            >
              {t('settings.sync.confirm_join_btn', { defaultValue: 'Confirm & Merge Sync' })}
            </Button>
          </>
        }
      >
        {pendingJoinPreview && (
          <div className="sync-preview-modal-body">
            <p className="sync-pairing-modal-desc">
              {t('settings.sync.join_preview_desc', {
                defaultValue:
                  'Vault "{{vaultId}}" is ready to merge with this device. Review the projected sync operations before joining:',
                vaultId: pendingJoinPreview.vaultId,
              })}
            </p>
            <div className="sync-preview-grid">
              <div className="sync-preview-stat-card">
                <span>
                  {t('settings.sync.preview_local_ops', { defaultValue: 'Local items to share' })}
                </span>
                <strong>{pendingJoinPreview.preview.localOperationCount}</strong>
              </div>
              <div className="sync-preview-stat-card">
                <span>
                  {t('settings.sync.preview_remote_ops', {
                    defaultValue: 'Remote items to download',
                  })}
                </span>
                <strong>{pendingJoinPreview.preview.remoteOperationCount}</strong>
              </div>
              <div
                className={`sync-preview-stat-card ${pendingJoinPreview.preview.projectedConflictCount > 0 ? 'is-warning' : ''}`}
              >
                <span>
                  {t('settings.sync.preview_conflicts', {
                    defaultValue: 'Projected conflicts',
                  })}
                </span>
                <strong>{pendingJoinPreview.preview.projectedConflictCount}</strong>
              </div>
            </div>
            {pendingJoinPreview.preview.projectedConflictCount > 0 && (
              <div className="sync-banner-box is-warning">
                <AlertCircle size={15} />
                <span>
                  {t('settings.sync.preview_conflicts_hint', {
                    defaultValue:
                      'Some items were edited on both sides; you can review and choose versions in Conflict Center after merging.',
                  })}
                </span>
              </div>
            )}
          </div>
        )}
      </Modal>

      {/* Multi-Vault Resolution Modal */}
      <Modal
        isOpen={discoveredVaults !== null && discoveredVaults.length > 0}
        onClose={() => setDiscoveredVaults(null)}
        title={t('settings.sync.multi_vault_detected_title', {
          defaultValue: 'Existing Sync Vaults Detected',
        })}
        size="md"
        footer={
          <>
            <Button tier="secondary" onClick={() => setDiscoveredVaults(null)}>
              {t('common.cancel', { defaultValue: 'Cancel' })}
            </Button>
            <Button
              tier="primary"
              loading={isConnecting}
              leftIcon={<Check size={15} />}
              onClick={() => void handleConfirmMultiVaultSelection()}
            >
              {isConnecting
                ? t('common.connecting', { defaultValue: 'Connecting...' })
                : t('common.confirm', { defaultValue: 'Confirm' })}
            </Button>
          </>
        }
      >
        <div className="sync-multivault-modal-body">
          <p className="sync-multivault-modal-desc">
            {t('settings.sync.multi_vault_detected_desc', {
              defaultValue:
                'This storage already contains sync vaults. Choose which vault to join, or initialize a new independent vault:',
            })}
          </p>

          <div className="sync-multivault-options-container">
            <ScenarioCardTabs<string>
              ariaLabel={t('settings.sync.multi_vault_detected_title', {
                defaultValue: 'Existing Sync Vaults Detected',
              })}
              role="radiogroup"
              columns={1}
              className="sync-multivault-tabs"
              activeTab={isCreatingNewVault ? '__create_new__' : selectedVaultToJoin}
              onChange={(val) => {
                if (val === '__create_new__') {
                  setIsCreatingNewVault(true);
                } else {
                  setSelectedVaultToJoin(val);
                  setIsCreatingNewVault(false);
                }
              }}
              items={[
                ...(discoveredVaults ?? []).map((v) => {
                  const isSelected = !isCreatingNewVault && selectedVaultToJoin === v.vaultId;
                  return {
                    value: v.vaultId,
                    icon: <DatabaseZap size={18} />,
                    label: (
                      <span className="sync-multivault-label-row">
                        <Tooltip content={v.vaultId} placement="top" onlyWhenTruncated>
                          <strong className="sync-multivault-id">{v.vaultId}</strong>
                        </Tooltip>
                        <span className="sync-scope-tag is-badge">
                          {t(`settings.sync.preset_${v.preset}`, { defaultValue: v.preset })}
                        </span>
                        {v.needsUpgrade && (
                          <span className="sync-scope-tag is-badge is-warning">
                            {t('settings.sync.vault_v2_badge', { defaultValue: 'v2' })}
                          </span>
                        )}
                      </span>
                    ),
                    description:
                      v.vaultId === 'default'
                        ? t('settings.sync.vault_default_hint', { defaultValue: 'Default vault' })
                        : t('settings.sync.existing_vault_hint', {
                            defaultValue: 'Existing remote vault',
                          }),
                    trailing: (
                      <span
                        className={`sync-multivault-radio-dot ${isSelected ? 'is-active' : ''}`}
                        aria-hidden="true"
                      />
                    ),
                  };
                }),
                {
                  value: '__create_new__',
                  icon: <Sparkles size={18} />,
                  label: (
                    <span className="sync-multivault-label-row">
                      <strong className="sync-multivault-id">
                        {t('settings.sync.create_new_vault_option', {
                          defaultValue: 'Create a new independent vault',
                        })}
                      </strong>
                    </span>
                  ),
                  description: t('settings.sync.create_new_vault_option_desc', {
                    defaultValue: 'Initialize a separate workspace on this storage',
                  }),
                  trailing: (
                    <span
                      className={`sync-multivault-radio-dot ${isCreatingNewVault ? 'is-active' : ''}`}
                      aria-hidden="true"
                    />
                  ),
                },
              ]}
            />
          </div>
        </div>
      </Modal>
    </div>
  );
}

export default SyncSetupPanel;
