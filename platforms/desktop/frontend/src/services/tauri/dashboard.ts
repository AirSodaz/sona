import type {
  DashboardProjectScope,
  DashboardSnapshot,
  DashboardTimeRange,
} from '../../types/dashboard';
import { TauriCommand } from './commands';
import { invokeTauri } from './invoke';

export type DashboardSnapshotRequest = {
  deep: boolean;
  range?: DashboardTimeRange;
  scope?: DashboardProjectScope;
};

export async function getDashboardSnapshot(
  request: DashboardSnapshotRequest
): Promise<DashboardSnapshot> {
  return invokeTauri(TauriCommand.dashboard.getSnapshot, { request });
}
