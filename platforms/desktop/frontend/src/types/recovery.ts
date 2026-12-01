import type {
  RecoveredQueueItem_Serialize as CoreRecoveredQueueItem,
  RecoverySnapshot_Serialize as CoreRecoverySnapshot,
} from '../bindings';
import type { AutomationExportConfig, AutomationStageConfig } from './automation';
import type { AppConfig } from './config';
import type { TranscriptSegment } from './transcript';

export type { RecoveryItemStage, RecoveryResolution, RecoverySource } from '../bindings';

export interface RecoveredQueueItem
  extends Omit<
    CoreRecoveredQueueItem,
    | 'segments'
    | 'historyId'
    | 'historyTitle'
    | 'automationRuleId'
    | 'automationRuleName'
    | 'resolvedConfigSnapshot'
    | 'exportConfig'
    | 'stageConfig'
    | 'sourceFingerprint'
    | 'projectId'
    | 'fileStat'
    | 'exportFileNamePrefix'
    | 'lastError'
  > {
  segments: TranscriptSegment[];
  projectId?: string | null;
  historyId?: string;
  historyTitle?: string;
  automationRuleId?: string;
  automationRuleName?: string;
  resolvedConfigSnapshot?: AppConfig;
  exportConfig?: AutomationExportConfig | null;
  stageConfig?: AutomationStageConfig | null;
  lastError?: string | null;
  sourceFingerprint?: string;
  fileStat?: {
    size: number;
    mtimeMs: number;
  };
  exportFileNamePrefix?: string;
}

export interface RecoverySnapshot extends Omit<CoreRecoverySnapshot, 'items'> {
  items: RecoveredQueueItem[];
}
