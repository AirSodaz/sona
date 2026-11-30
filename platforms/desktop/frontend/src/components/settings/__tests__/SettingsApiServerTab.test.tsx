import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { TauriCommand } from '../../../services/tauri/commands';
import { invokeTauri } from '../../../services/tauri/invoke';
import { useDialogStore } from '../../../stores/dialogStore';
import { buildTestConfig } from '../../../test-utils/configTestUtils';
import { SettingsApiServerTab } from '../SettingsApiServerTab';

vi.mock('react-i18next', async (importOriginal) => {
  const actual = await importOriginal<typeof import('react-i18next')>();
  return {
    ...actual,
    useTranslation: () => ({
      t: (key: string, options?: Record<string, unknown>) => {
        return (options?.defaultValue as string) || key;
      },
    }),
  };
});

vi.mock('../../../services/tauri/invoke', () => ({
  invokeTauri: vi.fn().mockResolvedValue('OK'),
}));

const mockUpdateConfig = vi.fn();
let currentConfig = buildTestConfig({
  httpServerEnabled: false,
  httpServerHost: '127.0.0.1',
  httpServerPort: 14200,
  httpServerApiKey: 'original-key',
});

vi.mock('../../../stores/configStore', async () => {
  const actual = await vi.importActual<typeof import('../../../stores/configStore')>(
    '../../../stores/configStore'
  );
  return {
    ...actual,
    useApiServerConfig: () => currentConfig,
    useSetConfig: () => mockUpdateConfig,
  };
});

describe('SettingsApiServerTab', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useDialogStore.setState({ confirm: vi.fn().mockResolvedValue(true) });
    currentConfig = buildTestConfig({
      httpServerEnabled: false,
      httpServerHost: '127.0.0.1',
      httpServerPort: 14200,
      httpServerApiKey: 'original-key',
    });
  });

  it('renders all settings elements and sub-labels (hints)', async () => {
    await act(async () => {
      render(<SettingsApiServerTab />);
    });

    screen.getByText('API Server');
    screen.getByRole('switch', { name: 'Enable API Server' });
    screen.getByText('Network & Security');
    screen.getByText('Host');
    screen.getByText('Port');
    screen.getByText('API Key');

    // Verify sub-label hints render
    screen.getByText(/Expose an HTTP API for external headless integration/);
    screen.getByText(/Bind address for the server/);
    screen.getByText('TCP port for the API server. Must be between 1 and 65535 (default: 14200).');
    screen.getByText('Optional Bearer token for authenticating HTTP requests.');
  });

  it('correctly maps the active inputs to the configuration store', async () => {
    await act(async () => {
      render(<SettingsApiServerTab />);
    });

    const hostInput = screen.getByDisplayValue('127.0.0.1') as HTMLInputElement;
    const portInput = screen.getByDisplayValue('14200') as HTMLInputElement;
    const apiKeyInput = screen.getByDisplayValue('original-key') as HTMLInputElement;

    expect(hostInput).toBeDefined();
    expect(portInput).toBeDefined();
    expect(apiKeyInput).toBeDefined();
  });

  it('triggers config updates on host/port/key input changes', async () => {
    await act(async () => {
      render(<SettingsApiServerTab />);
    });

    const hostInput = screen.getByDisplayValue('127.0.0.1');
    await act(async () => {
      fireEvent.change(hostInput, { target: { value: '192.168.1.1' } });
    });
    expect(mockUpdateConfig).toHaveBeenCalledWith({ httpServerHost: '192.168.1.1' });

    const portInput = screen.getByDisplayValue('14200');
    await act(async () => {
      fireEvent.change(portInput, { target: { value: '15000' } });
    });
    expect(mockUpdateConfig).toHaveBeenCalledWith({ httpServerPort: 15000 });

    const apiKeyInput = screen.getByDisplayValue('original-key');
    await act(async () => {
      fireEvent.change(apiKeyInput, { target: { value: 'new-custom-key' } });
    });
    expect(mockUpdateConfig).toHaveBeenCalledWith({ httpServerApiKey: 'new-custom-key' });
  });

  it('handles Generate API Key after confirmation', async () => {
    const confirmSpy = vi.fn().mockResolvedValue(true);
    useDialogStore.setState({ confirm: confirmSpy });

    await act(async () => {
      render(<SettingsApiServerTab />);
    });

    const generateBtn = screen.getByRole('button', { name: 'Generate' });
    await act(async () => {
      fireEvent.click(generateBtn);
    });

    expect(confirmSpy).toHaveBeenCalled();
    expect(mockUpdateConfig).toHaveBeenCalled();
    const arg = mockUpdateConfig.mock.calls[0]?.[0];
    expect(arg.httpServerApiKey).toBeDefined();
    expect(arg.httpServerApiKey).not.toBe('original-key');
  });

  it('does not regenerate API key if confirmation is cancelled', async () => {
    const confirmSpy = vi.fn().mockResolvedValue(false);
    useDialogStore.setState({ confirm: confirmSpy });

    await act(async () => {
      render(<SettingsApiServerTab />);
    });

    const generateBtn = screen.getByRole('button', { name: 'Generate' });
    await act(async () => {
      fireEvent.click(generateBtn);
    });

    expect(confirmSpy).toHaveBeenCalled();
    expect(mockUpdateConfig).not.toHaveBeenCalled();
  });

  it('renders custom Portal tooltips on action buttons', async () => {
    await act(async () => {
      render(<SettingsApiServerTab />);
    });

    const generateBtn = screen.getByRole('button', { name: 'Generate' });
    const copyBtn = screen.getByRole('button', { name: 'Copy' });

    fireEvent.focus(generateBtn);
    expect(screen.getByRole('tooltip').textContent).toBe('Generate');
    expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('top');
    fireEvent.blur(generateBtn);

    fireEvent.focus(copyBtn);
    expect(screen.getByRole('tooltip').textContent).toBe('Copy');
    expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('top');
  });

  it('updates dynamic Copy Key tooltip upon clicking copy', async () => {
    // Mock navigator.clipboard
    const mockWriteText = vi.fn().mockResolvedValue(undefined);
    Object.assign(navigator, {
      clipboard: {
        writeText: mockWriteText,
      },
    });

    await act(async () => {
      render(<SettingsApiServerTab />);
    });

    const copyBtn = screen.getByRole('button', { name: 'Copy' });
    await act(async () => {
      fireEvent.click(copyBtn);
    });

    expect(mockWriteText).toHaveBeenCalledWith('original-key');

    // Tooltip should switch to 'Copied!' reactively
    await waitFor(() => {
      const copiedBtn = screen.getByRole('button', { name: 'Copied!' });
      fireEvent.focus(copiedBtn);
      expect(screen.getByRole('tooltip').textContent).toBe('Copied!');
    });
  });

  it('loads Server Status and Job Queue through Tauri IPC without browser fetch', async () => {
    currentConfig.httpServerEnabled = true;
    const browserFetch = vi.fn().mockRejectedValue(new Error('browser fetch must not be used'));
    global.fetch = browserFetch as typeof fetch;
    vi.mocked(invokeTauri).mockResolvedValueOnce({
      health: { status: 'ok', uptime: 3600, activeJobs: 1, pendingJobs: 0, cacheSpaceBytes: 0 },
      info: {
        platform: 'win32',
        gpuAvailable: true,
        models: [],
        vadInstalled: true,
        punctuationInstalled: true,
      },
      jobs: { 'test-job': 'Processing' },
    } as never);

    await act(async () => {
      render(<SettingsApiServerTab />);
    });

    screen.getByText('Server Status');
    screen.getByText('Job Queue');

    await waitFor(() => {
      screen.getByText('Running');
      screen.getByText('1h 0m 0s');
      screen.getByText('Processing');
    });
    expect(invokeTauri).toHaveBeenCalledWith('get_api_server_dashboard_snapshot');
    expect(browserFetch).not.toHaveBeenCalled();
  });

  it('starts the API server with GPU acceleration, the 50MB upload default, and normalized whitelist sync', async () => {
    vi.useFakeTimers();
    vi.mocked(invokeTauri)
      .mockRejectedValueOnce(new Error('API server is not running'))
      .mockResolvedValueOnce('127.0.0.0/8,::1/128');
    currentConfig = buildTestConfig({
      httpServerEnabled: true,
      httpServerHost: '127.0.0.1',
      httpServerPort: 14200,
      httpServerApiKey: 'original-key',
      gpuAcceleration: 'cuda',
      httpServerMaxUploadSizeMB: undefined,
      httpServerIpWhitelist: 'localhost',
    });
    global.fetch = vi.fn().mockResolvedValue({ ok: false }) as any;

    await act(async () => {
      render(<SettingsApiServerTab />);
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    await act(async () => {
      await Promise.resolve();
    });

    expect(invokeTauri).toHaveBeenCalledWith(
      TauriCommand.apiServer.start,
      expect.objectContaining({
        gpuAcceleration: 'cuda',
        maxUploadSizeMb: 50,
      })
    );
    expect(mockUpdateConfig).toHaveBeenCalledWith({ httpServerIpWhitelist: '127.0.0.0/8,::1/128' });
    vi.useRealTimers();
  });

  it('suppresses "not running" error during initial startup polling', async () => {
    currentConfig.httpServerEnabled = true;
    vi.mocked(invokeTauri).mockRejectedValueOnce(new Error('Server is not running'));

    await act(async () => {
      render(<SettingsApiServerTab />);
    });

    expect(screen.queryByText(/Server is not running/i)).toBeNull();
  });

  it('displays real errors that are not "not running"', async () => {
    currentConfig.httpServerEnabled = true;
    vi.mocked(invokeTauri).mockRejectedValueOnce(new Error('Port 14200 already bound'));

    await act(async () => {
      render(<SettingsApiServerTab />);
    });

    await waitFor(() => {
      expect(screen.getByText(/Port 14200 already bound/)).toBeDefined();
    });
  });

  it('copies formatted endpoint URL to clipboard when Copy Endpoint button is clicked', async () => {
    const writeTextMock = vi.fn().mockResolvedValue(undefined);
    Object.assign(navigator, {
      clipboard: {
        writeText: writeTextMock,
      },
    });

    currentConfig = buildTestConfig({
      httpServerEnabled: true,
      httpServerHost: '127.0.0.1',
      httpServerPort: 14200,
    });

    await act(async () => {
      render(<SettingsApiServerTab />);
    });

    const copyBtn = screen.getByRole('button', { name: /Copy Endpoint/i });
    await act(async () => {
      fireEvent.click(copyBtn);
    });

    expect(writeTextMock).toHaveBeenCalledWith('http://127.0.0.1:14200');
  });

  it('does not restart the server on mount when server is already running with unchanged config', async () => {
    vi.useFakeTimers();
    vi.mocked(invokeTauri).mockResolvedValue({
      health: { status: 'ok', uptime: 100, activeJobs: 0, pendingJobs: 0, cacheSpaceBytes: 0 },
      info: {
        platform: 'win32',
        gpuAvailable: true,
        models: [],
        vadInstalled: true,
        punctuationInstalled: true,
      },
      jobs: {},
    } as never);

    currentConfig = buildTestConfig({
      httpServerEnabled: true,
      httpServerHost: '127.0.0.1',
      httpServerPort: 14200,
      httpServerApiKey: 'original-key',
    });

    await act(async () => {
      render(<SettingsApiServerTab />);
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });

    expect(invokeTauri).not.toHaveBeenCalledWith(TauriCommand.apiServer.start, expect.anything());
    vi.useRealTimers();
  });

  it('shows GPU acceleration as Disabled when gpuAcceleration is configured to cpu', async () => {
    currentConfig = buildTestConfig({
      httpServerEnabled: true,
      httpServerHost: '127.0.0.1',
      httpServerPort: 14200,
      httpServerApiKey: 'original-key',
      gpuAcceleration: 'cpu',
    });
    vi.mocked(invokeTauri).mockResolvedValueOnce({
      health: { status: 'ok', uptime: 120, activeJobs: 0, pendingJobs: 0, cacheSpaceBytes: 0 },
      info: {
        platform: 'win32',
        gpuAvailable: true,
        models: [],
        vadInstalled: true,
        punctuationInstalled: true,
      },
      jobs: {},
    } as never);

    await act(async () => {
      render(<SettingsApiServerTab />);
    });

    await waitFor(() => {
      screen.getByText('Disabled');
    });
  });

  it('shows GPU acceleration as Disabled when server reports gpuAvailable=false despite gpuBackends', async () => {
    currentConfig = buildTestConfig({
      httpServerEnabled: true,
      httpServerHost: '127.0.0.1',
      httpServerPort: 14200,
      httpServerApiKey: 'original-key',
      gpuAcceleration: 'auto',
    });
    vi.mocked(invokeTauri).mockResolvedValueOnce({
      health: { status: 'ok', uptime: 120, activeJobs: 0, pendingJobs: 0, cacheSpaceBytes: 0 },
      info: {
        platform: 'win32',
        gpuAvailable: false,
        gpuBackends: {
          cuda: false,
          vulkan: true,
          metal: false,
          llamaCpp: { cuda: false, vulkan: true, metal: false },
          onnx: { cuda: false, vulkan: false, metal: false },
        },
        models: [],
        vadInstalled: true,
        punctuationInstalled: true,
      },
      jobs: {},
    } as never);

    await act(async () => {
      render(<SettingsApiServerTab />);
    });

    await waitFor(() => {
      screen.getByText('Disabled');
    });
  });
});
