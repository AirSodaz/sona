import type { NetworkProxyConfig } from '../../types/config';
import { TauriCommand } from './commands';
import type { TauriCommandArgs, TauriCommandResult } from './contracts';
import { createTauriChannel, invokeTauri } from './invoke';

export type NetworkStatusSnapshot = TauriCommandResult<typeof TauriCommand.network.getStatus>;
export type ProxyTestResult = TauriCommandResult<typeof TauriCommand.network.testProxy>;
export type AppUpdateCheckDto = TauriCommandResult<typeof TauriCommand.network.checkAppUpdate>;
export type PendingAppUpdateDto = TauriCommandResult<
  typeof TauriCommand.network.getPendingAppUpdate
>;
export type AppUpdateDownloadResult = TauriCommandResult<
  typeof TauriCommand.network.downloadAndInstallAppUpdate
>;

export type AppUpdateDownloadEvent =
  | { event: 'Started'; data: { contentLength?: number | null } }
  | { event: 'Progress'; data: { downloadedBytes: number; totalBytes?: number | null } }
  | { event: 'Verifying' }
  | { event: 'Finished' };

export async function getNetworkStatus(): Promise<NetworkStatusSnapshot> {
  return invokeTauri(TauriCommand.network.getStatus);
}

export async function testNetworkProxy(
  proxy: NetworkProxyConfig,
  targetUrl?: string
): Promise<ProxyTestResult> {
  return invokeTauri(TauriCommand.network.testProxy, { proxy, targetUrl });
}

export async function checkAppUpdateWithNetwork(
  args: TauriCommandArgs<typeof TauriCommand.network.checkAppUpdate> = {}
): Promise<AppUpdateCheckDto> {
  return invokeTauri(TauriCommand.network.checkAppUpdate, args);
}

export async function downloadAndInstallAppUpdate(
  onEvent: (event: AppUpdateDownloadEvent) => void,
  options: Omit<
    TauriCommandArgs<typeof TauriCommand.network.downloadAndInstallAppUpdate>,
    'onEvent'
  > = {}
): Promise<AppUpdateDownloadResult> {
  const channel = createTauriChannel<AppUpdateDownloadEvent>(onEvent);
  return invokeTauri(TauriCommand.network.downloadAndInstallAppUpdate, {
    ...options,
    onEvent: channel,
  });
}

export async function cancelAppUpdateDownload(): Promise<boolean> {
  return invokeTauri(TauriCommand.network.cancelAppUpdateDownload);
}

export async function getPendingAppUpdate(): Promise<PendingAppUpdateDto> {
  return invokeTauri(TauriCommand.network.getPendingAppUpdate);
}

export async function applyPendingAppUpdate(restartAfterInstall: boolean): Promise<void> {
  return invokeTauri(TauriCommand.network.applyPendingAppUpdate, {
    restartAfterInstall,
  });
}
