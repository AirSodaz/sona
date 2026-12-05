import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { useDialogStore } from '../../../../stores/dialogStore';
import type { SyncStatusSnapshot } from '../../../../types/sync';
import { SyncConnectedPanel } from '../SyncConnectedPanel';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: { defaultValue?: string } & Record<string, unknown>) => {
      let val = options?.defaultValue ?? key;
      if (options) {
        for (const [k, v] of Object.entries(options)) {
          val = val.replace(new RegExp(`{{${k}}}`, 'g'), String(v));
        }
      }
      return val;
    },
    i18n: { language: 'en' },
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
}));

vi.mock('../../../../services/tauri/sync', () => ({
  getSyncPairingInfo: vi.fn().mockResolvedValue({
    providerId: 'webdav',
    vaultId: 'vault-xyz',
    serverUrl: 'https://dav.example.com/',
  }),
  hasSavedProviderCredential: vi.fn().mockResolvedValue(false),
}));

const mockStatus: SyncStatusSnapshot = {
  state: 'idle',
  providerId: 'webdav',
  vaultId: 'vault-xyz',
  preset: 'standard',
  lastSuccessAtMs: Date.now() - 10000,
  pendingOperationCount: 0,
  conflictCount: 0,
  nextRetryAtMs: null,
  lastError: null,
};

describe('SyncConnectedPanel', () => {
  const onChangeMasterPassword = vi.fn().mockResolvedValue(undefined);
  const onChangePreset = vi.fn().mockResolvedValue(undefined);
  const onCopyRecoveryKey = vi.fn().mockResolvedValue(undefined);
  const onDisconnect = vi.fn().mockResolvedValue(undefined);
  const onExportRecoveryKey = vi.fn().mockResolvedValue(undefined);
  const onGenerateRecoveryKey = vi.fn().mockResolvedValue(undefined);
  const onLock = vi.fn().mockResolvedValue(undefined);
  const onRunNow = vi.fn().mockResolvedValue(undefined);
  const onSetPaused = vi.fn().mockResolvedValue(undefined);
  const onUnlock = vi.fn().mockResolvedValue(undefined);
  const onUnlockWithRecovery = vi.fn().mockResolvedValue(undefined);
  const onDeleteRecoveryKey = vi.fn();

  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('renders horizontal scenario cards for preset selection and triggers apply', () => {
    render(
      <SyncConnectedPanel
        busyAction={null}
        recoveryKey={null}
        status={mockStatus}
        onChangeMasterPassword={onChangeMasterPassword}
        onChangePreset={onChangePreset}
        onCopyRecoveryKey={onCopyRecoveryKey}
        onDisconnect={onDisconnect}
        onExportRecoveryKey={onExportRecoveryKey}
        onGenerateRecoveryKey={onGenerateRecoveryKey}
        onLock={onLock}
        onRunNow={onRunNow}
        onSetPaused={onSetPaused}
        onUnlock={onUnlock}
        onUnlockWithRecovery={onUnlockWithRecovery}
        onDeleteRecoveryKey={onDeleteRecoveryKey}
      />
    );

    // Should find the 3 scenario card buttons
    expect(screen.getByRole('button', { name: /Content/i })).toBeDefined();
    expect(screen.getByRole('button', { name: /Standard/i })).toBeDefined();
    expect(screen.getByRole('button', { name: /Full/i })).toBeDefined();

    // Standard should be active initially
    const standardBtn = screen.getByRole('button', { name: /Standard/i });
    expect(standardBtn.className).toContain('active');

    // Click 'Content'
    const contentBtn = screen.getByRole('button', { name: /Content/i });
    fireEvent.click(contentBtn);

    // Apply button should appear
    const applyBtn = screen.getByRole('button', { name: /Apply preset change/i });
    expect(applyBtn).toBeDefined();

    fireEvent.click(applyBtn);
    expect(onChangePreset).toHaveBeenCalledWith('content');
  });

  it('allows canceling a staged preset change using the action bar cancel button', () => {
    const { container } = render(
      <SyncConnectedPanel
        busyAction={null}
        recoveryKey={null}
        status={mockStatus}
        onChangeMasterPassword={onChangeMasterPassword}
        onChangePreset={onChangePreset}
        onCopyRecoveryKey={onCopyRecoveryKey}
        onDisconnect={onDisconnect}
        onExportRecoveryKey={onExportRecoveryKey}
        onGenerateRecoveryKey={onGenerateRecoveryKey}
        onLock={onLock}
        onRunNow={onRunNow}
        onSetPaused={onSetPaused}
        onUnlock={onUnlock}
        onUnlockWithRecovery={onUnlockWithRecovery}
        onDeleteRecoveryKey={onDeleteRecoveryKey}
      />
    );

    // Click 'Content' to stage a change
    const contentBtn = screen.getByRole('button', { name: /Content/i });
    fireEvent.click(contentBtn);

    // Staged change action bar should appear
    expect(container.querySelector('.sync-preset-action-bar')).not.toBeNull();
    expect(container.querySelector('.sync-scope-tag.is-pending')).not.toBeNull();

    // Click Cancel
    const cancelBtn = screen.getByRole('button', { name: /Cancel/i });
    fireEvent.click(cancelBtn);

    // Action bar disappears and pending tag is removed
    expect(container.querySelector('.sync-preset-action-bar')).toBeNull();
    expect(container.querySelector('.sync-scope-tag.is-pending')).toBeNull();
    expect(onChangePreset).not.toHaveBeenCalled();
  });

  it('handles recovery key masking, partial view, copy, and delete with confirmation', async () => {
    const rawKey = 'secret-long-recovery-key-token-abcd-1234';
    useDialogStore.setState({
      confirm: vi.fn().mockResolvedValue(true) as never,
    });

    render(
      <SyncConnectedPanel
        busyAction={null}
        recoveryKey={rawKey}
        status={mockStatus}
        onChangeMasterPassword={onChangeMasterPassword}
        onChangePreset={onChangePreset}
        onCopyRecoveryKey={onCopyRecoveryKey}
        onDisconnect={onDisconnect}
        onExportRecoveryKey={onExportRecoveryKey}
        onGenerateRecoveryKey={onGenerateRecoveryKey}
        onLock={onLock}
        onRunNow={onRunNow}
        onSetPaused={onSetPaused}
        onUnlock={onUnlock}
        onUnlockWithRecovery={onUnlockWithRecovery}
        onDeleteRecoveryKey={onDeleteRecoveryKey}
      />
    );

    // Recovery card should be rendered
    expect(screen.getByText(/Active Recovery Key/i)).toBeDefined();

    // Initially masked with dots, not showing plaintext
    expect(screen.queryByText(rawKey)).toBeNull();
    expect(screen.getByText(/••••••••••••••••••••••••/)).toBeDefined();

    // Click View key to partially reveal
    const viewBtn = screen.getByRole('button', { name: /View key/i });
    fireEvent.click(viewBtn);

    // Should still NOT show full plaintext key
    expect(screen.queryByText(rawKey)).toBeNull();
    // But shows partial key with prefix and suffix
    expect(screen.getByText(/secret••••••••••••••••1234/)).toBeDefined();

    // Toggle hide
    const hideBtn = screen.getByRole('button', { name: /Hide key/i });
    fireEvent.click(hideBtn);
    expect(screen.getByText(/••••••••••••••••••••••••/)).toBeDefined();

    // Copy button calls onCopyRecoveryKey
    const copyBtn = screen.getByRole('button', { name: /Copy/i });
    fireEvent.click(copyBtn);
    expect(onCopyRecoveryKey).toHaveBeenCalled();

    // Click Delete button
    const deleteBtn = screen.getByRole('button', { name: /Delete key/i });
    fireEvent.click(deleteBtn);

    expect(useDialogStore.getState().confirm).toHaveBeenCalled();
    await waitFor(() => {
      expect(onDeleteRecoveryKey).toHaveBeenCalled();
    });
  });

  it('allows disconnecting/unbinding when vault is locked', async () => {
    const lockedStatus: SyncStatusSnapshot = {
      ...mockStatus,
      state: 'locked',
    };
    render(
      <SyncConnectedPanel
        busyAction={null}
        recoveryKey={null}
        status={lockedStatus}
        onChangeMasterPassword={onChangeMasterPassword}
        onChangePreset={onChangePreset}
        onCopyRecoveryKey={onCopyRecoveryKey}
        onDisconnect={onDisconnect}
        onExportRecoveryKey={onExportRecoveryKey}
        onGenerateRecoveryKey={onGenerateRecoveryKey}
        onLock={onLock}
        onRunNow={onRunNow}
        onSetPaused={onSetPaused}
        onUnlock={onUnlock}
        onUnlockWithRecovery={onUnlockWithRecovery}
        onDeleteRecoveryKey={onDeleteRecoveryKey}
      />
    );

    // Verify Disconnect button is present even in locked state
    const disconnectBtn = screen.getByRole('button', { name: /Disconnect/i });
    expect(disconnectBtn).toBeDefined();

    fireEvent.click(disconnectBtn);
    expect(onDisconnect).toHaveBeenCalled();
  });

  it('renders security accordion header with icon and title wrapper', () => {
    const { container } = render(
      <SyncConnectedPanel
        busyAction={null}
        recoveryKey={null}
        status={mockStatus}
        onChangeMasterPassword={onChangeMasterPassword}
        onChangePreset={onChangePreset}
        onCopyRecoveryKey={onCopyRecoveryKey}
        onDisconnect={onDisconnect}
        onExportRecoveryKey={onExportRecoveryKey}
        onGenerateRecoveryKey={onGenerateRecoveryKey}
        onLock={onLock}
        onRunNow={onRunNow}
        onSetPaused={onSetPaused}
        onUnlock={onUnlock}
        onUnlockWithRecovery={onUnlockWithRecovery}
        onDeleteRecoveryKey={onDeleteRecoveryKey}
      />
    );
    const titleEl = container.querySelector('.settings-accordion-copy-title.sync-security-title');
    expect(titleEl).not.toBeNull();
    expect(titleEl?.querySelector('svg')).not.toBeNull();
    expect(titleEl?.querySelector('span')?.textContent).toBe('Vault Security & Recovery');

    // Collapsed by default when no recovery key is available
    expect(container.querySelector('#settings-sync-recovery-key')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: /Vault Security & Recovery/ }));
    expect(container.querySelector('#settings-sync-recovery-key')).not.toBeNull();
  });

  it('opens the security accordion for a recovery-key deep link', () => {
    const { container, rerender } = render(
      <SyncConnectedPanel
        busyAction={null}
        recoveryKey={null}
        status={mockStatus}
        onChangeMasterPassword={onChangeMasterPassword}
        onChangePreset={onChangePreset}
        onCopyRecoveryKey={onCopyRecoveryKey}
        onDisconnect={onDisconnect}
        onExportRecoveryKey={onExportRecoveryKey}
        onGenerateRecoveryKey={onGenerateRecoveryKey}
        onLock={onLock}
        onRunNow={onRunNow}
        onSetPaused={onSetPaused}
        onUnlock={onUnlock}
        onUnlockWithRecovery={onUnlockWithRecovery}
        onDeleteRecoveryKey={onDeleteRecoveryKey}
      />
    );

    expect(container.querySelector('#settings-sync-recovery-key')).toBeNull();

    rerender(
      <SyncConnectedPanel
        busyAction={null}
        recoveryKey={null}
        status={mockStatus}
        navRequest={{ requestId: 1, targetId: 'settings-sync-recovery-key' }}
        onChangeMasterPassword={onChangeMasterPassword}
        onChangePreset={onChangePreset}
        onCopyRecoveryKey={onCopyRecoveryKey}
        onDisconnect={onDisconnect}
        onExportRecoveryKey={onExportRecoveryKey}
        onGenerateRecoveryKey={onGenerateRecoveryKey}
        onLock={onLock}
        onRunNow={onRunNow}
        onSetPaused={onSetPaused}
        onUnlock={onUnlock}
        onUnlockWithRecovery={onUnlockWithRecovery}
        onDeleteRecoveryKey={onDeleteRecoveryKey}
      />
    );

    expect(container.querySelector('#settings-sync-recovery-key')).not.toBeNull();
  });

  it('deep-linking with targetId: "settings-sync-encryption" expands the security accordion and mounts the change password form', () => {
    const { container, rerender } = render(
      <SyncConnectedPanel
        busyAction={null}
        recoveryKey={null}
        status={mockStatus}
        onChangeMasterPassword={onChangeMasterPassword}
        onChangePreset={onChangePreset}
        onCopyRecoveryKey={onCopyRecoveryKey}
        onDisconnect={onDisconnect}
        onExportRecoveryKey={onExportRecoveryKey}
        onGenerateRecoveryKey={onGenerateRecoveryKey}
        onLock={onLock}
        onRunNow={onRunNow}
        onSetPaused={onSetPaused}
        onUnlock={onUnlock}
        onUnlockWithRecovery={onUnlockWithRecovery}
        onDeleteRecoveryKey={onDeleteRecoveryKey}
      />
    );

    expect(container.querySelector('.sync-change-password-form')).toBeNull();

    rerender(
      <SyncConnectedPanel
        busyAction={null}
        recoveryKey={null}
        status={mockStatus}
        navRequest={{ requestId: 2, targetId: 'settings-sync-encryption' }}
        onChangeMasterPassword={onChangeMasterPassword}
        onChangePreset={onChangePreset}
        onCopyRecoveryKey={onCopyRecoveryKey}
        onDisconnect={onDisconnect}
        onExportRecoveryKey={onExportRecoveryKey}
        onGenerateRecoveryKey={onGenerateRecoveryKey}
        onLock={onLock}
        onRunNow={onRunNow}
        onSetPaused={onSetPaused}
        onUnlock={onUnlock}
        onUnlockWithRecovery={onUnlockWithRecovery}
        onDeleteRecoveryKey={onDeleteRecoveryKey}
      />
    );

    expect(container.querySelector('.sync-change-password-form')).not.toBeNull();
    expect(screen.getByText('Change master password')).toBeDefined();
  });

  it('initial mount with recoveryKey renders the security accordion open by default', () => {
    const { container } = render(
      <SyncConnectedPanel
        busyAction={null}
        recoveryKey="sona-vault-test-key-123"
        status={mockStatus}
        onChangeMasterPassword={onChangeMasterPassword}
        onChangePreset={onChangePreset}
        onCopyRecoveryKey={onCopyRecoveryKey}
        onDisconnect={onDisconnect}
        onExportRecoveryKey={onExportRecoveryKey}
        onGenerateRecoveryKey={onGenerateRecoveryKey}
        onLock={onLock}
        onRunNow={onRunNow}
        onSetPaused={onSetPaused}
        onUnlock={onUnlock}
        onUnlockWithRecovery={onUnlockWithRecovery}
        onDeleteRecoveryKey={onDeleteRecoveryKey}
      />
    );

    expect(container.querySelector('#settings-sync-recovery-key')).not.toBeNull();
    expect(container.querySelector('.sync-change-password-form')).not.toBeNull();
  });

  it('status hero card contains id="settings-sync-webdav"', () => {
    const { container } = render(
      <SyncConnectedPanel
        busyAction={null}
        recoveryKey={null}
        status={mockStatus}
        onChangeMasterPassword={onChangeMasterPassword}
        onChangePreset={onChangePreset}
        onCopyRecoveryKey={onCopyRecoveryKey}
        onDisconnect={onDisconnect}
        onExportRecoveryKey={onExportRecoveryKey}
        onGenerateRecoveryKey={onGenerateRecoveryKey}
        onLock={onLock}
        onRunNow={onRunNow}
        onSetPaused={onSetPaused}
        onUnlock={onUnlock}
        onUnlockWithRecovery={onUnlockWithRecovery}
        onDeleteRecoveryKey={onDeleteRecoveryKey}
      />
    );

    const heroCard = container.querySelector('#settings-sync-webdav');
    expect(heroCard).not.toBeNull();
    expect(heroCard?.classList.contains('sync-status-hero-card')).toBe(true);
  });

  it('allows single-password unlock when storage credential is saved in keychain', async () => {
    const lockedStatus: SyncStatusSnapshot = {
      ...mockStatus,
      state: 'locked',
    };
    render(
      <SyncConnectedPanel
        busyAction={null}
        recoveryKey={null}
        status={lockedStatus}
        hasSavedProviderCredential={vi.fn().mockResolvedValue(true)}
        onChangeMasterPassword={onChangeMasterPassword}
        onChangePreset={onChangePreset}
        onCopyRecoveryKey={onCopyRecoveryKey}
        onDisconnect={onDisconnect}
        onExportRecoveryKey={onExportRecoveryKey}
        onGenerateRecoveryKey={onGenerateRecoveryKey}
        onLock={onLock}
        onRunNow={onRunNow}
        onSetPaused={onSetPaused}
        onUnlock={onUnlock}
        onUnlockWithRecovery={onUnlockWithRecovery}
        onDeleteRecoveryKey={onDeleteRecoveryKey}
      />
    );

    await waitFor(() => {
      expect(screen.getByText(/Storage credential is saved in your OS keychain/i)).toBeDefined();
    });
    expect(screen.queryByLabelText('WebDAV password')).toBeNull();
    fireEvent.change(screen.getByLabelText('Master password'), {
      target: { value: 'master-only' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Unlock' }));

    await waitFor(() => {
      expect(onUnlock).toHaveBeenCalledWith({
        providerPassword: '',
        masterPassword: 'master-only',
      });
    });
  });

  it('supports granular module & credential scope toggles via onUpdateScope', async () => {
    const onUpdateScope = vi.fn().mockResolvedValue(undefined);
    render(
      <SyncConnectedPanel
        busyAction={null}
        recoveryKey={null}
        status={mockStatus}
        onChangeMasterPassword={onChangeMasterPassword}
        onChangePreset={onChangePreset}
        onUpdateScope={onUpdateScope}
        onCopyRecoveryKey={onCopyRecoveryKey}
        onDisconnect={onDisconnect}
        onExportRecoveryKey={onExportRecoveryKey}
        onGenerateRecoveryKey={onGenerateRecoveryKey}
        onLock={onLock}
        onRunNow={onRunNow}
        onSetPaused={onSetPaused}
        onUnlock={onUnlock}
        onUnlockWithRecovery={onUnlockWithRecovery}
        onDeleteRecoveryKey={onDeleteRecoveryKey}
      />
    );

    fireEvent.click(screen.getByRole('button', { name: /Customize Modules & Encrypted Secrets/i }));
    const mediaCredToggle = document.getElementById('sync-scope-cred-mediaServers')!;
    fireEvent.click(mediaCredToggle);

    const applyBtn = screen.getByRole('button', { name: /Apply preset change/i });
    fireEvent.click(applyBtn);

    await waitFor(() => {
      expect(onUpdateScope).toHaveBeenCalledWith(
        expect.objectContaining({
          credentials: expect.objectContaining({
            mediaServers: true,
          }),
        })
      );
    });
  });

  it('generates encrypted pairing PIN and QR bundle in pairing modal', async () => {
    const onCreatePairingBundle = vi.fn().mockResolvedValue({
      token: 'sonasync://v3?data=abc',
      pin: '654321',
      includesProviderSecret: true,
      includesVaultKey: true,
      vaultId: 'vault-xyz',
      providerId: 'webdav',
    });

    render(
      <SyncConnectedPanel
        busyAction={null}
        recoveryKey={null}
        status={mockStatus}
        onChangeMasterPassword={onChangeMasterPassword}
        onChangePreset={onChangePreset}
        onCreatePairingBundle={onCreatePairingBundle}
        onCopyRecoveryKey={onCopyRecoveryKey}
        onDisconnect={onDisconnect}
        onExportRecoveryKey={onExportRecoveryKey}
        onGenerateRecoveryKey={onGenerateRecoveryKey}
        onLock={onLock}
        onRunNow={onRunNow}
        onSetPaused={onSetPaused}
        onUnlock={onUnlock}
        onUnlockWithRecovery={onUnlockWithRecovery}
        onDeleteRecoveryKey={onDeleteRecoveryKey}
      />
    );

    fireEvent.click(screen.getByRole('button', { name: /Pair new device/i }));
    fireEvent.click(screen.getByRole('button', { name: /Generate Encrypted Pairing QR & Token/i }));

    await waitFor(() => {
      expect(onCreatePairingBundle).toHaveBeenCalledWith({
        mode: 'pin',
        includeProviderSecret: true,
      });
    });
    await waitFor(() => {
      expect(screen.getByText('654321')).toBeDefined();
      expect(screen.getByAltText(/Sona Sync Pairing QR Code/i)).toBeDefined();
    });
  });
});
