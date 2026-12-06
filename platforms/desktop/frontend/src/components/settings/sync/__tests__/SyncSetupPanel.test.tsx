import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, type Mock, vi } from 'vitest';
import type { DiscoveredVaultSummary } from '../../../../types/sync';
import { SyncSetupPanel } from '../SyncSetupPanel';

function makeLegacyToken(payload: unknown, version: 'v1' | 'v2'): string {
  const bytes = new TextEncoder().encode(JSON.stringify(payload));
  let binary = '';
  for (let i = 0; i < bytes.byteLength; i++) {
    binary += String.fromCharCode(bytes[i]);
  }
  return `sonasync://${version}?data=${encodeURIComponent(btoa(binary))}`;
}

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) => {
      let value = String(options?.defaultValue ?? key);
      if (options) {
        for (const [k, v] of Object.entries(options)) {
          value = value.replace(new RegExp(`{{${k}}}`, 'g'), String(v));
        }
      }
      return value;
    },
  }),
}));

describe('SyncSetupPanel 3-Way Flow', () => {
  let onCreate: Mock;
  let onJoin: Mock;
  let onPreviewJoin: Mock;
  let onTestProvider: Mock;

  beforeEach(() => {
    onCreate = vi.fn().mockResolvedValue({
      vaultId: 'default',
      deviceId: 'dev-1',
      recoveryKey: null,
      status: { state: 'idle' },
    });
    onJoin = vi.fn().mockResolvedValue({ appliedOperationCount: 0 });
    onPreviewJoin = vi.fn().mockResolvedValue({
      localOperationCount: 2,
      remoteOperationCount: 5,
      projectedConflictCount: 1,
    });
    onTestProvider = vi.fn().mockResolvedValue({
      id: 'webdav',
      displayName: 'WebDAV Server',
    });
  });

  function fillStorageCredentials() {
    fireEvent.change(screen.getByLabelText(/Server URL/i), {
      target: { value: 'https://dav.example.com/' },
    });
    fireEvent.change(screen.getByLabelText(/Username/i), { target: { value: 'alice' } });
    fireEvent.change(screen.getByLabelText(/^Password$/i), { target: { value: 'secret' } });
  }

  function fillCreateFields(password = 'master-password-123') {
    fillStorageCredentials();
    fireEvent.change(screen.getByLabelText(/^Master password$/i), { target: { value: password } });
    fireEvent.change(screen.getByLabelText(/^Confirm password$/i), { target: { value: password } });
  }

  it('tests provider connection when clicking Test connection button', async () => {
    render(
      <SyncSetupPanel
        busyAction={null}
        onCreate={onCreate}
        onJoin={onJoin}
        onPreviewJoin={onPreviewJoin}
        onTestProvider={onTestProvider}
      />
    );

    fillStorageCredentials();
    fireEvent.click(screen.getByRole('button', { name: /Test connection/i }));

    await waitFor(() => {
      expect(onTestProvider).toHaveBeenCalledWith(
        expect.objectContaining({
          serverUrl: 'https://dav.example.com/',
          username: 'alice',
          password: 'secret',
        })
      );
    });
  });

  it('auto-resolves to create mode when 0 vaults exist on server', async () => {
    const onDiscoverVaults = vi.fn().mockResolvedValue([]);

    render(
      <SyncSetupPanel
        busyAction={null}
        onCreate={onCreate}
        onJoin={onJoin}
        onPreviewJoin={onPreviewJoin}
        onTestProvider={onTestProvider}
        onDiscoverVaults={onDiscoverVaults}
      />
    );

    fillStorageCredentials();
    fireEvent.click(screen.getByRole('button', { name: /Connect & Check Storage/i }));

    await waitFor(() => {
      expect(onDiscoverVaults).toHaveBeenCalledTimes(1);
      expect(screen.getByLabelText(/^Master password$/i)).toBeDefined();
      expect(screen.getByLabelText(/^Confirm password$/i)).toBeDefined();
    });

    fireEvent.change(screen.getByLabelText(/^Master password$/i), {
      target: { value: 'master-password-123' },
    });
    fireEvent.change(screen.getByLabelText(/^Confirm password$/i), {
      target: { value: 'master-password-123' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Create Vault & Sync/i }));

    await waitFor(() => {
      expect(onCreate).toHaveBeenCalledWith(
        expect.objectContaining({
          vaultId: 'default',
          masterPassword: 'master-password-123',
        })
      );
    });
  });

  it('surfaces discovery error explicitly without falling back to create', async () => {
    const onDiscoverVaults = vi.fn().mockRejectedValue(new Error('401 Unauthorized'));

    render(
      <SyncSetupPanel
        busyAction={null}
        onCreate={onCreate}
        onJoin={onJoin}
        onPreviewJoin={onPreviewJoin}
        onTestProvider={onTestProvider}
        onDiscoverVaults={onDiscoverVaults}
      />
    );

    fillStorageCredentials();
    fireEvent.click(screen.getByRole('button', { name: /Connect & Check Storage/i }));

    await waitFor(() => {
      expect(screen.getByText(/401 Unauthorized/i)).toBeDefined();
    });
    expect(onCreate).not.toHaveBeenCalled();
    expect(onJoin).not.toHaveBeenCalled();
  });

  it('auto-resolves to join mode, runs pre-join preview, and confirms merge when 1 vault is discovered', async () => {
    const existingVaults: DiscoveredVaultSummary[] = [
      { vaultId: 'existing-vault-abc', preset: 'standard' },
    ];
    const onDiscoverVaults = vi.fn().mockResolvedValue(existingVaults);

    render(
      <SyncSetupPanel
        busyAction={null}
        onCreate={onCreate}
        onJoin={onJoin}
        onPreviewJoin={onPreviewJoin}
        onTestProvider={onTestProvider}
        onDiscoverVaults={onDiscoverVaults}
      />
    );

    fillStorageCredentials();
    fireEvent.click(screen.getByRole('button', { name: /Connect & Check Storage/i }));

    await waitFor(() => {
      expect(screen.getByRole('button', { name: /Preview & Join Vault/i })).toBeDefined();
      expect(screen.queryByLabelText(/^Confirm password$/i)).toBeNull();
    });

    fireEvent.change(screen.getByLabelText(/^Master password$/i), {
      target: { value: 'master-password-123' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Preview & Join Vault/i }));

    await waitFor(() => {
      expect(onPreviewJoin).toHaveBeenCalledWith(
        expect.objectContaining({
          vaultId: 'existing-vault-abc',
          masterPassword: 'master-password-123',
        })
      );
      expect(screen.getByText(/Confirm Vault Merge/i)).toBeDefined();
      expect(screen.getByText('5')).toBeDefined();
    });

    fireEvent.click(screen.getByRole('button', { name: /Confirm & Merge Sync/i }));

    await waitFor(() => {
      expect(onJoin).toHaveBeenCalledWith(
        expect.objectContaining({
          vaultId: 'existing-vault-abc',
          masterPassword: 'master-password-123',
        })
      );
    });
  });

  it('presents multi-vault selection and then join preview when multiple vaults are discovered', async () => {
    const multipleVaults: DiscoveredVaultSummary[] = [
      { vaultId: 'personal-vault', preset: 'standard' },
      { vaultId: 'work-vault', preset: 'full' },
    ];
    const onDiscoverVaults = vi.fn().mockResolvedValue(multipleVaults);

    render(
      <SyncSetupPanel
        busyAction={null}
        onCreate={onCreate}
        onJoin={onJoin}
        onPreviewJoin={onPreviewJoin}
        onTestProvider={onTestProvider}
        onDiscoverVaults={onDiscoverVaults}
      />
    );

    fillStorageCredentials();
    fireEvent.click(screen.getByRole('button', { name: /Connect & Check Storage/i }));

    await waitFor(() => {
      expect(screen.getByText(/Existing Sync Vaults Detected/i)).toBeDefined();
      expect(screen.getByText('work-vault')).toBeDefined();
    });

    fireEvent.click(screen.getByText('work-vault'));
    fireEvent.click(screen.getByRole('button', { name: /Confirm/i }));

    await waitFor(() => {
      expect(screen.getByRole('button', { name: /Preview & Join Vault/i })).toBeDefined();
    });
    fireEvent.change(screen.getByLabelText(/^Master password$/i), {
      target: { value: 'master-password-123' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Preview & Join Vault/i }));

    await waitFor(() => {
      expect(onPreviewJoin).toHaveBeenCalledWith(
        expect.objectContaining({ vaultId: 'work-vault' })
      );
    });

    fireEvent.click(screen.getByRole('button', { name: /Confirm & Merge Sync/i }));
    await waitFor(() => {
      expect(onJoin).toHaveBeenCalledWith(
        expect.objectContaining({
          vaultId: 'work-vault',
          masterPassword: 'master-password-123',
        })
      );
    });
  });

  it('imports legacy v1/v2 pairing token and switches to join mode with populated fields', async () => {
    render(
      <SyncSetupPanel
        busyAction={null}
        onCreate={onCreate}
        onJoin={onJoin}
        onPreviewJoin={onPreviewJoin}
        onTestProvider={onTestProvider}
      />
    );

    fireEvent.click(screen.getByRole('tab', { name: /Pair via QR \/ Code/i }));
    const token = makeLegacyToken(
      {
        v: 1,
        providerId: 'webdav',
        serverUrl: 'https://dav.paired.com/remote/',
        remoteRoot: 'MySync',
        username: 'paired-user',
        providerPassword: 'paired-password',
        vaultId: 'paired-vault-123',
      },
      'v1'
    );

    const textarea = screen.getByPlaceholderText(/sonasync:\/\/v3\?data=/i);
    fireEvent.change(textarea, { target: { value: token } });
    fireEvent.click(screen.getByRole('button', { name: /^Import$/i }));

    await waitFor(() => {
      expect((screen.getByLabelText(/Server URL/i) as HTMLInputElement).value).toBe(
        'https://dav.paired.com/remote/'
      );
      expect((screen.getByLabelText(/Username/i) as HTMLInputElement).value).toBe('paired-user');
    });
  });

  it('imports S3 legacy pairing token and switches protocol', async () => {
    render(
      <SyncSetupPanel
        busyAction={null}
        onCreate={onCreate}
        onJoin={onJoin}
        onPreviewJoin={onPreviewJoin}
        onTestProvider={onTestProvider}
      />
    );

    fireEvent.click(screen.getByRole('tab', { name: /Pair via QR \/ Code/i }));
    const s3Token = makeLegacyToken(
      {
        v: 2,
        providerId: 's3',
        endpoint: 'https://r2-test.cloudflarestorage.com',
        region: 'auto',
        bucket: 'my-paired-bucket',
        remoteRoot: 'custom-sync',
        accessKeyId: 'AKIA_PAIRED',
        secretAccessKey: 'SECRET_PAIRED',
        forcePathStyle: false,
        vaultId: 's3-vault-456',
      },
      'v2'
    );

    const textarea = screen.getByPlaceholderText(/sonasync:\/\/v3\?data=/i);
    fireEvent.change(textarea, { target: { value: s3Token } });
    fireEvent.click(screen.getByRole('button', { name: /^Import$/i }));

    await waitFor(() => {
      expect((screen.getByLabelText(/API Endpoint URL/i) as HTMLInputElement).value).toBe(
        'https://r2-test.cloudflarestorage.com'
      );
      expect((screen.getByLabelText(/Bucket name/i) as HTMLInputElement).value).toBe(
        'my-paired-bucket'
      );
    });
  });

  it('displays inline error when invalid pairing token is entered', () => {
    render(
      <SyncSetupPanel
        busyAction={null}
        onCreate={onCreate}
        onJoin={onJoin}
        onPreviewJoin={onPreviewJoin}
        onTestProvider={onTestProvider}
      />
    );

    fireEvent.click(screen.getByRole('tab', { name: /Pair via QR \/ Code/i }));
    const textarea = screen.getByPlaceholderText(/sonasync:\/\/v3\?data=/i);
    fireEvent.change(textarea, { target: { value: 'invalid-token-string' } });
    fireEvent.click(screen.getByRole('button', { name: /^Import$/i }));

    expect(screen.getByRole('alert')).toBeDefined();
    expect(screen.getByText(/Invalid pairing token format/i)).toBeDefined();
  });

  it('allows changing sync preset and toggling recovery key creation', async () => {
    const onDiscoverVaults = vi.fn().mockResolvedValue([]);
    render(
      <SyncSetupPanel
        busyAction={null}
        onCreate={onCreate}
        onJoin={onJoin}
        onPreviewJoin={onPreviewJoin}
        onTestProvider={onTestProvider}
        onDiscoverVaults={onDiscoverVaults}
      />
    );

    fillStorageCredentials();
    fireEvent.click(screen.getByRole('button', { name: /Connect & Check Storage/i }));
    await waitFor(() => {
      expect(screen.getByLabelText(/^Master password$/i)).toBeDefined();
    });
    fillCreateFields();
    fireEvent.click(screen.getByRole('button', { name: /^Full/i }));
    fireEvent.click(screen.getByRole('button', { name: /Advanced Settings/i }));
    fireEvent.click(screen.getByRole('switch', { name: /Emergency Recovery Key/i }));
    fireEvent.click(screen.getByRole('button', { name: /Create Vault & Sync/i }));

    await waitFor(() => {
      expect(onCreate).toHaveBeenCalledWith(
        expect.objectContaining({
          preset: 'full',
          createRecoveryKey: false,
        })
      );
    });
  });

  it('rejects remote HTTP endpoint and accepts local HTTP endpoint', async () => {
    render(
      <SyncSetupPanel
        busyAction={null}
        onCreate={onCreate}
        onJoin={onJoin}
        onPreviewJoin={onPreviewJoin}
        onTestProvider={onTestProvider}
      />
    );

    fillStorageCredentials();
    fireEvent.change(screen.getByLabelText(/Server URL/i), {
      target: { value: 'http://dav.example.com/' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Test connection/i }));

    await waitFor(() => {
      expect(screen.getByText(/Server URL must use HTTPS or a local\/LAN address/i)).toBeDefined();
    });
    expect(onTestProvider).not.toHaveBeenCalled();

    fireEvent.change(screen.getByLabelText(/Server URL/i), {
      target: { value: 'http://localhost:8080/dav/' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Test connection/i }));

    await waitFor(() => {
      expect(onTestProvider).toHaveBeenCalledWith(
        expect.objectContaining({ serverUrl: 'http://localhost:8080/dav/' })
      );
    });
  });

  it('switches to S3 bucket protocol and tests connection', async () => {
    render(
      <SyncSetupPanel
        busyAction={null}
        onCreate={onCreate}
        onJoin={onJoin}
        onPreviewJoin={onPreviewJoin}
        onTestProvider={onTestProvider}
      />
    );

    fireEvent.click(screen.getByRole('tab', { name: /Object Storage Bucket/i }));
    fireEvent.click(screen.getByRole('button', { name: /Test connection/i }));

    await waitFor(() => {
      expect(screen.getByText(/Fill in all provider credentials/i)).toBeDefined();
    });

    fireEvent.change(screen.getByLabelText(/API Endpoint URL/i), {
      target: { value: 'https://r2.cloudflarestorage.com' },
    });
    fireEvent.change(screen.getByLabelText(/Bucket name/i), { target: { value: 'my-bucket' } });
    fireEvent.change(screen.getByLabelText(/Access Key ID/i), { target: { value: 'my-ak-id' } });
    fireEvent.change(screen.getByLabelText(/Secret Access Key/i), {
      target: { value: 'my-sk-secret' },
    });
    fireEvent.click(screen.getByRole('button', { name: /Test connection/i }));

    await waitFor(() => {
      expect(onTestProvider).toHaveBeenCalledWith(
        expect.objectContaining({
          endpoint: 'https://r2.cloudflarestorage.com',
          bucket: 'my-bucket',
        })
      );
    });
  });

  it('joins directly via encrypted sonasync://v3 pairing token and 6-digit PIN', async () => {
    const onJoinWithPairingToken = vi.fn().mockResolvedValue({ appliedOperationCount: 4 });
    render(
      <SyncSetupPanel
        busyAction={null}
        onCreate={onCreate}
        onJoin={onJoin}
        onPreviewJoin={onPreviewJoin}
        onTestProvider={onTestProvider}
        onJoinWithPairingToken={onJoinWithPairingToken}
      />
    );

    fireEvent.click(screen.getByRole('tab', { name: /Pair via QR \/ Code/i }));
    const textarea = screen.getByPlaceholderText(/sonasync:\/\/v3\?data=/i);
    fireEvent.change(textarea, { target: { value: 'sonasync://v3?data=encryptedPayload' } });

    const pinInput = screen.getByLabelText(/6-digit Pairing PIN or Master Password/i);
    fireEvent.change(pinInput, { target: { value: '123456' } });
    fireEvent.click(screen.getByRole('button', { name: /Join with Pairing Code/i }));

    await waitFor(() => {
      expect(onJoinWithPairingToken).toHaveBeenCalledWith(
        expect.objectContaining({
          token: 'sonasync://v3?data=encryptedPayload',
          secret: '123456',
        })
      );
    });
  });
});
