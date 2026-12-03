import { beforeEach, describe, expect, it, vi } from 'vitest';
import { setTestConfig } from '../../test-utils/configTestUtils';
import {
  checkDownloadOnMeteredNetwork,
  confirmDownloadOnMeteredNetwork,
} from '../networkDownloadGuard';
import { getNetworkStatus } from '../tauri/network';

const alertMock = vi.fn().mockResolvedValue(undefined);
const confirmMock = vi.fn().mockResolvedValue(true);

vi.mock('../tauri/network', () => ({
  getNetworkStatus: vi.fn(),
}));

vi.mock('../../stores/dialogStore', () => ({
  useDialogStore: {
    getState: () => ({
      alert: alertMock,
      confirm: confirmMock,
    }),
  },
}));

describe('networkDownloadGuard', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    setTestConfig({ meteredDownloadPolicy: 'ask' });
  });

  it('allows immediately when policy is allow without calling getNetworkStatus', async () => {
    setTestConfig({ meteredDownloadPolicy: 'allow' });
    const result = await checkDownloadOnMeteredNetwork({ itemLabel: 'Model A' });
    expect(result).toEqual({ allowed: true, reason: 'allowed' });
    expect(getNetworkStatus).not.toHaveBeenCalled();
  });

  it('allows when OS network is unmetered or status lookup fails', async () => {
    vi.mocked(getNetworkStatus).mockResolvedValueOnce({ isMetered: false, source: 'windows' });
    expect(await confirmDownloadOnMeteredNetwork()).toBe(true);

    vi.mocked(getNetworkStatus).mockRejectedValueOnce(new Error('ipc unavailable'));
    expect(await confirmDownloadOnMeteredNetwork()).toBe(true);
  });

  it('blocks on metered network when policy is block and respects suppressBlockedAlert', async () => {
    setTestConfig({ meteredDownloadPolicy: 'block' });
    vi.mocked(getNetworkStatus).mockResolvedValue({ isMetered: true, source: 'windows' });

    const first = await checkDownloadOnMeteredNetwork();
    expect(first).toEqual({ allowed: false, reason: 'blocked' });
    expect(alertMock).toHaveBeenCalledTimes(1);

    const second = await checkDownloadOnMeteredNetwork({ suppressBlockedAlert: true });
    expect(second).toEqual({ allowed: false, reason: 'blocked' });
    expect(alertMock).toHaveBeenCalledTimes(1);
  });

  it('prompts confirmation on metered network when policy is ask and distinguishes cancel', async () => {
    setTestConfig({ meteredDownloadPolicy: 'ask' });
    vi.mocked(getNetworkStatus).mockResolvedValue({ isMetered: true, source: 'windows' });

    confirmMock.mockResolvedValueOnce(false);
    expect(await checkDownloadOnMeteredNetwork({ itemLabel: 'Whisper' })).toEqual({
      allowed: false,
      reason: 'cancelled',
    });

    confirmMock.mockResolvedValueOnce(true);
    expect(await checkDownloadOnMeteredNetwork({ itemLabel: 'Whisper' })).toEqual({
      allowed: true,
      reason: 'allowed',
    });
  });
});
