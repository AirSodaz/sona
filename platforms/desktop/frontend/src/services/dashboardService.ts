import type {
  DashboardProjectScope,
  DashboardSnapshot,
  DashboardTimeRange,
} from '../types/dashboard';
import { getDashboardSnapshot } from './tauri/dashboard';

export interface DashboardServicePorts {
  getDashboardSnapshot: typeof getDashboardSnapshot;
}

const DEFAULT_SCOPE: DashboardProjectScope = { kind: 'all' };

export class DashboardService {
  constructor(private readonly ports: DashboardServicePorts) {}

  async getFastSnapshot(
    range: DashboardTimeRange = '30d',
    scope: DashboardProjectScope = DEFAULT_SCOPE
  ): Promise<DashboardSnapshot> {
    return this.ports.getDashboardSnapshot({ deep: false, range, scope });
  }

  async getDeepSnapshot(
    range: DashboardTimeRange = '30d',
    scope: DashboardProjectScope = DEFAULT_SCOPE
  ): Promise<DashboardSnapshot> {
    return this.ports.getDashboardSnapshot({ deep: true, range, scope });
  }
}

export function createDashboardService(ports: DashboardServicePorts): DashboardService {
  return new DashboardService(ports);
}

export const dashboardService = createDashboardService({
  getDashboardSnapshot,
});
