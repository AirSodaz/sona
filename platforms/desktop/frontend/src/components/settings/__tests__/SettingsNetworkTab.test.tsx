import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { getNetworkStatus, testNetworkProxy } from '../../../services/tauri/network';
import { useConfigStore } from '../../../stores/configStore';
import { setTestConfig } from '../../../test-utils/configTestUtils';
import { SettingsNetworkTab } from '../SettingsNetworkTab';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: { defaultValue?: string } & Record<string, unknown>) => {
      if (typeof options?.defaultValue === 'string') {
        return options.defaultValue.replace(/\{\{(\w+)\}\}/g, (_: string, variable: string) =>
          String(options?.[variable] ?? '')
        );
      }
      return key;
    },
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
}));

vi.mock('../../../services/tauri/network', () => ({
  getNetworkStatus: vi.fn().mockResolvedValue({ isMetered: false, source: 'windows' }),
  testNetworkProxy: vi.fn().mockResolvedValue({
    ok: true,
    latencyMs: 42,
    testedUrl: 'https://github.com',
    error: null,
  }),
}));

describe('SettingsNetworkTab', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    setTestConfig({
      networkProxy: {
        mode: 'system',
        url: '',
        username: '',
        password: '',
      },
      githubMirror: 'auto',
      githubCustomMirrorUrl: undefined,
      huggingfaceMirror: 'auto',
      huggingfaceCustomMirrorUrl: undefined,
      meteredDownloadPolicy: 'ask',
    });
  });

  it('switches proxy modes, updates custom proxy URL, and tests connection', async () => {
    render(<SettingsNetworkTab />);

    const proxyModeTrigger = await screen.findByRole('button', {
      name: 'Proxy Mode',
    });
    fireEvent.click(proxyModeTrigger);
    fireEvent.click(screen.getByRole('option', { name: 'Custom Proxy' }));

    // Mode stays unpersisted as 'system' until a valid proxy URL is entered
    expect(useConfigStore.getState().config.networkProxy?.mode).toBe('system');

    const urlInput = document.getElementById(
      'settings-network-proxy-url-input'
    ) as HTMLInputElement;
    expect(urlInput).not.toBeNull();
    fireEvent.change(urlInput, { target: { value: 'socks5://127.0.0.1:1080' } });

    await waitFor(() => {
      expect(useConfigStore.getState().config.networkProxy?.mode).toBe('custom');
      expect(useConfigStore.getState().config.networkProxy?.url).toBe('socks5://127.0.0.1:1080');
    });

    const testBtn = screen.getByRole('button', { name: 'Test Connection' });
    fireEvent.click(testBtn);

    await waitFor(() => {
      expect(testNetworkProxy).toHaveBeenCalledWith(
        expect.objectContaining({
          mode: 'custom',
          url: 'socks5://127.0.0.1:1080',
        })
      );
      expect(screen.getByText('Connected to https://github.com (42 ms)')).not.toBeNull();
    });
  });

  it('configures separate GitHub and Hugging Face mirrors including custom URLs', async () => {
    render(<SettingsNetworkTab />);

    const githubTrigger = await screen.findByRole('button', {
      name: 'GitHub Mirror',
    });
    fireEvent.click(githubTrigger);
    fireEvent.click(screen.getByRole('option', { name: 'Mirror 1 (gh-proxy.org)' }));

    await waitFor(() => {
      expect(useConfigStore.getState().config.githubMirror).toBe('ghproxy');
    });

    const hfTrigger = screen.getByRole('button', {
      name: 'Hugging Face Mirror',
    });
    fireEvent.click(hfTrigger);
    fireEvent.click(screen.getByRole('option', { name: 'Custom Mirror URL' }));

    expect(useConfigStore.getState().config.huggingfaceMirror).toBe('auto');

    const customHfInput = document.getElementById(
      'settings-network-huggingface-custom-url-input'
    ) as HTMLInputElement;
    expect(customHfInput).not.toBeNull();
    fireEvent.change(customHfInput, { target: { value: 'https://hf.example.com' } });

    await waitFor(() => {
      expect(useConfigStore.getState().config.huggingfaceMirror).toBe('custom');
      expect(useConfigStore.getState().config.huggingfaceCustomMirrorUrl).toBe(
        'https://hf.example.com'
      );
    });
  });

  it('updates metered download policy and shows current metered network status', async () => {
    vi.mocked(getNetworkStatus).mockResolvedValueOnce({
      isMetered: true,
      source: 'windows',
    });

    render(<SettingsNetworkTab />);

    await waitFor(() => {
      expect(screen.getByText('Metered Connection')).not.toBeNull();
    });

    const meteredTrigger = screen.getByRole('button', {
      name: 'Downloads on Metered Networks',
    });
    fireEvent.click(meteredTrigger);
    fireEvent.click(screen.getByRole('option', { name: 'Unmetered / Wi-Fi only' }));

    await waitFor(() => {
      expect(useConfigStore.getState().config.meteredDownloadPolicy).toBe('block');
    });
  });

  it('disables proxy test button for invalid proxy URLs and renders failed proxy test errors', async () => {
    render(<SettingsNetworkTab />);

    const proxyModeTrigger = await screen.findByRole('button', {
      name: 'Proxy Mode',
    });
    fireEvent.click(proxyModeTrigger);
    fireEvent.click(screen.getByRole('option', { name: 'Custom Proxy' }));

    expect(
      screen.getByText('Enter a valid proxy URL above to activate Custom Proxy mode.')
    ).not.toBeNull();
    const testBtn = screen.getByRole('button', { name: 'Test Connection' }) as HTMLButtonElement;
    expect(testBtn.disabled).toBe(true);

    const urlInput = document.getElementById(
      'settings-network-proxy-url-input'
    ) as HTMLInputElement;
    fireEvent.change(urlInput, { target: { value: 'socks5://[not-ipv6]:8080' } });
    expect(testBtn.disabled).toBe(true);
    expect(useConfigStore.getState().config.networkProxy?.mode).toBe('system');

    fireEvent.change(urlInput, { target: { value: 'http://127.0.0.1:7890' } });
    const usernameInput = document.getElementById(
      'settings-network-proxy-username-input'
    ) as HTMLInputElement;
    const passwordInput = document.getElementById(
      'settings-network-proxy-password-input'
    ) as HTMLInputElement;
    expect(document.getElementById('settings-network-proxy-bypass-input')).toBeNull();

    fireEvent.change(usernameInput, { target: { value: 'alice ' } });
    // Draft keeps trailing space while editing instead of snapping under cursor
    expect(usernameInput.value).toBe('alice ');
    fireEvent.change(passwordInput, { target: { value: 's3cr3t' } });

    await waitFor(() => {
      expect(useConfigStore.getState().config.networkProxy).toEqual({
        mode: 'custom',
        url: 'http://127.0.0.1:7890',
        username: 'alice',
        password: 's3cr3t',
      });
    });

    fireEvent.blur(usernameInput);
    expect(usernameInput.value).toBe('alice');

    vi.mocked(testNetworkProxy).mockResolvedValueOnce({
      ok: false,
      latencyMs: 12,
      testedUrl: 'https://github.com',
      error: 'Connection refused',
    });

    fireEvent.click(testBtn);

    await waitFor(() => {
      expect(screen.getByText('Connection failed: Connection refused')).not.toBeNull();
    });
  });

  it('preserves invalid custom proxy draft when unrelated network settings change', async () => {
    render(<SettingsNetworkTab />);

    const proxyModeTrigger = await screen.findByRole('button', { name: 'Proxy Mode' });
    fireEvent.click(proxyModeTrigger);
    fireEvent.click(screen.getByRole('option', { name: 'Custom Proxy' }));

    const urlInput = document.getElementById(
      'settings-network-proxy-url-input'
    ) as HTMLInputElement;
    fireEvent.change(urlInput, { target: { value: 'http://partial-draft' } });

    const meteredTrigger = screen.getByRole('button', {
      name: 'Downloads on Metered Networks',
    });
    fireEvent.click(meteredTrigger);
    fireEvent.click(screen.getByRole('option', { name: 'Always allow' }));

    await waitFor(() => {
      expect(useConfigStore.getState().config.meteredDownloadPolicy).toBe('allow');
    });
    expect(urlInput.value).toBe('http://partial-draft');
  });

  it('displays external env proxy mode cleanly and refreshes status / resets invalid draft when reactivated', async () => {
    setTestConfig({
      networkProxy: {
        mode: 'env',
        url: '',
      },
      githubMirror: 'auto',
      githubCustomMirrorUrl: undefined,
      huggingfaceMirror: 'auto',
      huggingfaceCustomMirrorUrl: undefined,
      meteredDownloadPolicy: 'ask',
    });

    const { rerender } = render(<SettingsNetworkTab isActive={false} />);
    expect(getNetworkStatus).not.toHaveBeenCalled();

    rerender(<SettingsNetworkTab isActive />);
    await waitFor(() => {
      expect(getNetworkStatus).toHaveBeenCalledTimes(1);
    });
    expect(screen.getByText('Environment Variables (External Config)')).not.toBeNull();

    const proxyModeTrigger = screen.getByRole('button', { name: 'Proxy Mode' });
    fireEvent.click(proxyModeTrigger);
    fireEvent.click(screen.getByRole('option', { name: 'Custom Proxy' }));

    const urlInput = document.getElementById(
      'settings-network-proxy-url-input'
    ) as HTMLInputElement;
    fireEvent.change(urlInput, { target: { value: 'http://bad-unsaved-draft' } });
    expect(urlInput.value).toBe('http://bad-unsaved-draft');

    // Closing Settings resets unpersisted invalid draft; reopening refreshes network status
    rerender(<SettingsNetworkTab isActive={false} />);
    rerender(<SettingsNetworkTab isActive />);

    await waitFor(() => {
      expect(getNetworkStatus).toHaveBeenCalledTimes(2);
    });
    expect(document.getElementById('settings-network-proxy-url-input')).toBeNull();
    expect(screen.getByText('Environment Variables (External Config)')).not.toBeNull();
  });
});
