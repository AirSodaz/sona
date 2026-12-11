import { AlertCircle, CheckCircle2, DatabaseZap, ExternalLink, Server } from 'lucide-react';
import type React from 'react';
import { useTranslation } from 'react-i18next';
import type {
  AnySyncProviderConfig,
  S3ObjectStoreConfig,
  WebDavObjectStoreConfig,
} from '../../../types/sync';
import { Dropdown, type DropdownOption } from '../../Dropdown';
import { Button } from '../../ui/Button';
import { SegmentedSubTabs } from '../SegmentedSubTabs';
import { SettingsItem } from '../SettingsLayout';
import { PasswordInput } from './PasswordInput';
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
import { validateSyncServerUrl } from './syncUrl';

export function validateProviderFields(
  protocolType: SyncProtocolType,
  provider: WebDavObjectStoreConfig,
  s3Provider: S3ObjectStoreConfig
): 'http_not_local' | 'unsupported_scheme' | 'https' | 'incomplete' | 'invalid' | null {
  if (protocolType === 's3') {
    const urlValidation = validateSyncServerUrl(s3Provider.endpoint);
    if (!urlValidation.valid) {
      return (
        (urlValidation.error as 'http_not_local' | 'unsupported_scheme' | 'https' | 'invalid') ??
        'invalid'
      );
    }
    if (
      !s3Provider.bucket.trim() ||
      !s3Provider.region.trim() ||
      !s3Provider.accessKeyId.trim() ||
      !s3Provider.secretAccessKey
    ) {
      return 'incomplete';
    }
    return null;
  }

  const urlValidation = validateSyncServerUrl(provider.serverUrl);
  if (!urlValidation.valid) {
    return (
      (urlValidation.error as 'http_not_local' | 'unsupported_scheme' | 'https' | 'invalid') ??
      'invalid'
    );
  }
  if (!provider.remoteRoot.trim() || !provider.username.trim() || !provider.password) {
    return 'incomplete';
  }
  return null;
}

interface SyncProviderFieldsProps {
  protocolType: SyncProtocolType;
  onProtocolChange: (next: SyncProtocolType) => void;
  selectedPresetId: WellKnownSyncProviderId;
  onSelectPresetId: (id: WellKnownSyncProviderId) => void;
  provider: WebDavObjectStoreConfig;
  onUpdateProvider: (patch: Partial<WebDavObjectStoreConfig>) => void;
  selectedS3PresetId: WellKnownS3ProviderId;
  onSelectS3PresetId: (id: WellKnownS3ProviderId) => void;
  s3Provider: S3ObjectStoreConfig;
  onUpdateS3Provider: (patch: Partial<S3ObjectStoreConfig>) => void;
  isBusy: boolean;
  isTesting: boolean;
  testSuccess: string | null;
  testError: string | null;
  onTestConnection: () => void;
  onClearTestFeedback?: () => void;
  showProtocolSwitcher?: boolean;
  includeAdvancedRemoteFields?: boolean;
  /** Stack the secret row's title/hint above its controls (narrow containers such as the edit-storage modal). */
  stackSecretRow?: boolean;
  idPrefix?: string;
}

export function SyncProviderFields({
  protocolType,
  onProtocolChange,
  selectedPresetId,
  onSelectPresetId,
  provider,
  onUpdateProvider,
  selectedS3PresetId,
  onSelectS3PresetId,
  s3Provider,
  onUpdateS3Provider,
  isBusy,
  isTesting,
  testSuccess,
  testError,
  onTestConnection,
  onClearTestFeedback,
  showProtocolSwitcher = true,
  includeAdvancedRemoteFields = false,
  stackSecretRow = false,
  idPrefix = 'sync',
}: SyncProviderFieldsProps): React.JSX.Element {
  const { t } = useTranslation();

  const currentS3PresetMeta = S3_PROVIDER_PRESETS.find((p) => p.id === selectedS3PresetId);
  const currentPresetMeta = SYNC_PROVIDER_PRESETS.find((p) => p.id === selectedPresetId);

  const s3ProviderOptions: DropdownOption[] = S3_PROVIDER_PRESETS.map((p) => ({
    value: p.id,
    label: t(p.nameKey, { defaultValue: p.defaultName }),
  }));

  const providerOptions: DropdownOption[] = SYNC_PROVIDER_PRESETS.map((p) => ({
    value: p.id,
    label: t(p.nameKey, { defaultValue: p.defaultName }),
  }));

  const handlePresetChange = (id: string) => {
    const presetId = id as WellKnownSyncProviderId;
    onSelectPresetId(presetId);
    const meta = SYNC_PROVIDER_PRESETS.find((p) => p.id === presetId);
    if (!meta) return;
    onUpdateProvider({
      serverUrl:
        presetId === 'custom' ? provider.serverUrl : prefillEndpointTemplate(meta.defaultServerUrl),
      remoteRoot: meta.defaultRemoteRoot || provider.remoteRoot,
    });
    onClearTestFeedback?.();
  };

  const handleS3PresetChange = (id: string) => {
    const presetId = id as WellKnownS3ProviderId;
    onSelectS3PresetId(presetId);
    const meta = S3_PROVIDER_PRESETS.find((p) => p.id === presetId);
    if (!meta) return;
    onUpdateS3Provider({
      endpoint:
        presetId === 's3-custom'
          ? s3Provider.endpoint
          : prefillEndpointTemplate(meta.defaultEndpoint),
      region: meta.defaultRegion || s3Provider.region,
      bucket: meta.defaultBucket || s3Provider.bucket,
      remoteRoot: meta.defaultRemoteRoot || s3Provider.remoteRoot,
      forcePathStyle: meta.defaultForcePathStyle,
    });
    onClearTestFeedback?.();
  };

  const handleWebDavChange = (patch: Partial<WebDavObjectStoreConfig>) => {
    if (patch.serverUrl !== undefined) {
      const detected = detectProviderPresetId(patch.serverUrl);
      if (detected !== selectedPresetId) {
        onSelectPresetId(detected);
      }
    }
    onUpdateProvider(patch);
    onClearTestFeedback?.();
  };

  const handleS3Change = (patch: Partial<S3ObjectStoreConfig>) => {
    if (patch.endpoint !== undefined) {
      const detected = detectS3ProviderPresetId(patch.endpoint);
      if (detected !== selectedS3PresetId) {
        onSelectS3PresetId(detected);
      }
    }
    onUpdateS3Provider(patch);
    onClearTestFeedback?.();
  };

  return (
    <>
      {showProtocolSwitcher && (
        <SettingsItem
          id={idPrefix === 'sync' ? 'settings-sync-webdav' : undefined}
          title={t('settings.sync.storage_type_label', { defaultValue: 'Storage protocol' })}
          hint={t('settings.sync.storage_type_hint', {
            defaultValue: 'Choose between S3-compatible bucket storage and WebDAV cloud storage',
          })}
        >
          <SegmentedSubTabs<SyncProtocolType>
            size="sm"
            ariaLabel={t('settings.sync.storage_type_label', { defaultValue: 'Storage protocol' })}
            activeTab={protocolType}
            onChange={(next) => {
              onProtocolChange(next);
              onClearTestFeedback?.();
            }}
            disabled={isBusy}
            items={[
              {
                value: 's3',
                id: `${idPrefix}-type-s3-btn`,
                icon: <DatabaseZap size={14} />,
                label: t('settings.sync.protocol_s3', {
                  defaultValue: 'Object Storage Bucket (S3)',
                }),
              },
              {
                value: 'webdav',
                id: `${idPrefix}-type-webdav-btn`,
                icon: <Server size={14} />,
                label: t('settings.sync.protocol_webdav', { defaultValue: 'WebDAV' }),
              },
            ]}
          />
        </SettingsItem>
      )}

      {protocolType === 's3' ? (
        <>
          <SettingsItem
            title={t('settings.sync.choose_s3_provider_label', {
              defaultValue: 'Bucket provider',
            })}
            hint={
              currentS3PresetMeta?.authDocUrl ? (
                <a
                  href={currentS3PresetMeta.authDocUrl}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="sync-auth-link"
                >
                  <span>
                    {t('settings.sync.view_auth_guide', { defaultValue: 'View setup guide' })}
                  </span>
                  <ExternalLink size={12} />
                </a>
              ) : undefined
            }
          >
            <Dropdown
              id={`${idPrefix}-s3-provider-preset`}
              value={selectedS3PresetId}
              onChange={handleS3PresetChange}
              options={s3ProviderOptions}
              disabled={isBusy}
              style={{ width: '100%', maxWidth: '380px' }}
            />
          </SettingsItem>

          <SettingsItem
            title={t('settings.sync.s3_endpoint', { defaultValue: 'API Endpoint URL' })}
            hint={t('settings.sync.s3_endpoint_hint', {
              defaultValue:
                'S3-compatible API endpoint URL (e.g. https://<account_id>.r2.cloudflarestorage.com)',
            })}
          >
            <input
              id={`${idPrefix}-s3-endpoint`}
              className="settings-input"
              type="url"
              aria-label={t('settings.sync.s3_endpoint', { defaultValue: 'API Endpoint URL' })}
              placeholder={currentS3PresetMeta?.defaultEndpoint || 'https://s3.amazonaws.com'}
              value={s3Provider.endpoint}
              onChange={(e) => handleS3Change({ endpoint: e.target.value })}
              disabled={isBusy}
              style={{ width: '100%', maxWidth: '380px' }}
            />
          </SettingsItem>

          <SettingsItem
            title={t('settings.sync.s3_bucket', { defaultValue: 'Bucket name' })}
            hint={t('settings.sync.s3_bucket_hint', {
              defaultValue: 'The S3 bucket where Sona will store encrypted sync vaults',
            })}
          >
            <input
              id={`${idPrefix}-s3-bucket`}
              className="settings-input"
              type="text"
              aria-label={t('settings.sync.s3_bucket', { defaultValue: 'Bucket name' })}
              placeholder="sona-sync"
              value={s3Provider.bucket}
              onChange={(e) => handleS3Change({ bucket: e.target.value })}
              disabled={isBusy}
              style={{ width: '100%', maxWidth: '380px' }}
            />
          </SettingsItem>

          <SettingsItem
            title={t('settings.sync.s3_region', { defaultValue: 'Region' })}
            hint={t('settings.sync.s3_region_hint', {
              defaultValue: 'Bucket region (use "auto" for Cloudflare R2)',
            })}
          >
            <input
              id={`${idPrefix}-s3-region`}
              className="settings-input"
              type="text"
              aria-label={t('settings.sync.s3_region', { defaultValue: 'Region' })}
              placeholder="us-east-1"
              value={s3Provider.region}
              onChange={(e) => handleS3Change({ region: e.target.value })}
              disabled={isBusy}
              style={{ width: '100%', maxWidth: '380px' }}
            />
          </SettingsItem>

          <SettingsItem
            title={t('settings.sync.s3_access_key_id', { defaultValue: 'Access Key ID' })}
          >
            <input
              id={`${idPrefix}-s3-ak`}
              className="settings-input"
              type="text"
              aria-label={t('settings.sync.s3_access_key_id', { defaultValue: 'Access Key ID' })}
              placeholder={currentS3PresetMeta?.accessKeyPlaceholder || 'Access Key ID'}
              value={s3Provider.accessKeyId}
              onChange={(e) => handleS3Change({ accessKeyId: e.target.value })}
              disabled={isBusy}
              style={{ width: '100%', maxWidth: '380px' }}
            />
          </SettingsItem>

          <SettingsItem
            className={`sync-provider-secret-row${stackSecretRow ? ' is-stacked' : ''}`}
            layout={stackSecretRow ? 'vertical' : 'horizontal'}
            title={t('settings.sync.s3_secret_access_key', {
              defaultValue: 'Secret Access Key',
            })}
            hint={
              currentS3PresetMeta
                ? t(currentS3PresetMeta.helpKey, {
                    defaultValue: currentS3PresetMeta.helpDefault,
                  })
                : undefined
            }
          >
            <div
              style={{
                display: 'flex',
                flexDirection: 'column',
                gap: '6px',
                width: '100%',
                maxWidth: '380px',
              }}
            >
              <div style={{ display: 'flex', gap: '8px', alignItems: 'center' }}>
                <PasswordInput
                  id={`${idPrefix}-s3-sk`}
                  ariaLabel={t('settings.sync.s3_secret_access_key', {
                    defaultValue: 'Secret Access Key',
                  })}
                  value={s3Provider.secretAccessKey}
                  onChange={(e) => handleS3Change({ secretAccessKey: e.target.value })}
                  disabled={isBusy}
                  style={{ flex: 1 }}
                />
                <Button
                  tier="secondary"
                  loading={isTesting}
                  feedback={testSuccess ? 'success' : 'idle'}
                  leftIcon={testSuccess ? <CheckCircle2 size={16} /> : <Server size={16} />}
                  onClick={onTestConnection}
                  disabled={isBusy}
                  style={{ minWidth: '110px', justifyContent: 'center', whiteSpace: 'nowrap' }}
                >
                  {testSuccess
                    ? t('common.connected', { defaultValue: 'Connected' })
                    : t('settings.sync.test_provider_btn', { defaultValue: 'Test connection' })}
                </Button>
              </div>
              {testError && (
                <div
                  className="sync-banner-box is-error"
                  role="alert"
                  style={{ padding: '6px 10px', marginTop: '2px' }}
                >
                  <AlertCircle size={14} />
                  <span style={{ fontSize: '0.8rem' }}>{testError}</span>
                </div>
              )}
            </div>
          </SettingsItem>

          {includeAdvancedRemoteFields && (
            <SettingsItem title={t('settings.sync.remote_root', { defaultValue: 'Remote root' })}>
              <input
                id={`${idPrefix}-s3-remote-root`}
                className="settings-input"
                type="text"
                aria-label={t('settings.sync.remote_root', { defaultValue: 'Remote root' })}
                value={s3Provider.remoteRoot}
                onChange={(e) => handleS3Change({ remoteRoot: e.target.value })}
                disabled={isBusy}
                style={{ width: '100%', maxWidth: '380px' }}
              />
            </SettingsItem>
          )}
        </>
      ) : (
        <>
          <SettingsItem
            title={t('settings.sync.choose_provider_label', { defaultValue: 'Storage provider' })}
            hint={
              currentPresetMeta?.authDocUrl ? (
                <a
                  href={currentPresetMeta.authDocUrl}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="sync-auth-link"
                >
                  <span>
                    {t('settings.sync.view_auth_guide', { defaultValue: 'View setup guide' })}
                  </span>
                  <ExternalLink size={12} />
                </a>
              ) : undefined
            }
          >
            <Dropdown
              id={`${idPrefix}-provider-preset`}
              value={selectedPresetId}
              onChange={handlePresetChange}
              options={providerOptions}
              disabled={isBusy}
              style={{ width: '100%', maxWidth: '380px' }}
            />
          </SettingsItem>

          <SettingsItem
            title={t('settings.sync.server_url', { defaultValue: 'Server URL' })}
            hint={t('settings.sync.server_url_hint', {
              defaultValue: 'WebDAV endpoint URL (HTTPS or local/LAN HTTP)',
            })}
          >
            <input
              id={`${idPrefix}-server-url`}
              className="settings-input"
              type="url"
              aria-label={t('settings.sync.server_url', { defaultValue: 'Server URL' })}
              placeholder={
                currentPresetMeta?.defaultServerUrl ||
                'https://dav.example.com/remote.php/dav/files/you/'
              }
              value={provider.serverUrl}
              onChange={(e) => handleWebDavChange({ serverUrl: e.target.value })}
              disabled={isBusy}
              style={{ width: '100%', maxWidth: '380px' }}
            />
          </SettingsItem>

          <SettingsItem title={t('settings.sync.username', { defaultValue: 'Username' })}>
            <input
              id={`${idPrefix}-username`}
              className="settings-input"
              type="text"
              aria-label={t('settings.sync.username', { defaultValue: 'Username' })}
              placeholder={currentPresetMeta?.usernamePlaceholder || 'username'}
              value={provider.username}
              onChange={(e) => handleWebDavChange({ username: e.target.value })}
              disabled={isBusy}
              style={{ width: '100%', maxWidth: '380px' }}
            />
          </SettingsItem>

          <SettingsItem
            className={`sync-provider-secret-row${stackSecretRow ? ' is-stacked' : ''}`}
            layout={stackSecretRow ? 'vertical' : 'horizontal'}
            title={t('settings.sync.password', { defaultValue: 'Password' })}
            hint={
              currentPresetMeta
                ? t(currentPresetMeta.helpKey, { defaultValue: currentPresetMeta.helpDefault })
                : undefined
            }
          >
            <div
              style={{
                display: 'flex',
                flexDirection: 'column',
                gap: '6px',
                width: '100%',
                maxWidth: '380px',
              }}
            >
              <div style={{ display: 'flex', gap: '8px', alignItems: 'center' }}>
                <PasswordInput
                  id={`${idPrefix}-password`}
                  ariaLabel={t('settings.sync.password', { defaultValue: 'Password' })}
                  value={provider.password}
                  onChange={(e) => handleWebDavChange({ password: e.target.value })}
                  disabled={isBusy}
                  style={{ flex: 1 }}
                />
                <Button
                  tier="secondary"
                  loading={isTesting}
                  feedback={testSuccess ? 'success' : 'idle'}
                  leftIcon={testSuccess ? <CheckCircle2 size={16} /> : <Server size={16} />}
                  onClick={onTestConnection}
                  disabled={isBusy}
                  style={{ minWidth: '110px', justifyContent: 'center', whiteSpace: 'nowrap' }}
                >
                  {testSuccess
                    ? t('common.connected', { defaultValue: 'Connected' })
                    : t('settings.sync.test_provider_btn', { defaultValue: 'Test connection' })}
                </Button>
              </div>
              {testError && (
                <div
                  className="sync-banner-box is-error"
                  role="alert"
                  style={{ padding: '6px 10px', marginTop: '2px' }}
                >
                  <AlertCircle size={14} />
                  <span style={{ fontSize: '0.8rem' }}>{testError}</span>
                </div>
              )}
            </div>
          </SettingsItem>

          {includeAdvancedRemoteFields && (
            <SettingsItem title={t('settings.sync.remote_root', { defaultValue: 'Remote root' })}>
              <input
                id={`${idPrefix}-webdav-remote-root`}
                className="settings-input"
                type="text"
                aria-label={t('settings.sync.remote_root', { defaultValue: 'Remote root' })}
                value={provider.remoteRoot}
                onChange={(e) => handleWebDavChange({ remoteRoot: e.target.value })}
                disabled={isBusy}
                style={{ width: '100%', maxWidth: '380px' }}
              />
            </SettingsItem>
          )}
        </>
      )}
    </>
  );
}

export type ActiveProviderPayload = AnySyncProviderConfig;
