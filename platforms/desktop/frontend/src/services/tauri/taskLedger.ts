import type {
  TaskLedgerPatch_Deserialize,
  TaskLedgerRecord_Deserialize,
  TaskLedgerRecord_Serialize,
  TaskLedgerSnapshot_Serialize,
} from '../../bindings';
import type { TaskLedgerPatch, TaskLedgerRecord, TaskLedgerSnapshot } from '../../types/taskLedger';
import { TauriCommand } from './commands';
import { invokeTauri } from './invoke';

function toTaskLedgerRecordTransport(record: TaskLedgerRecord): TaskLedgerRecord_Deserialize {
  return {
    ...record,
    stage: record.stage ?? null,
    historyId: record.historyId ?? null,
    projectId: record.projectId ?? null,
    filePath: record.filePath ?? null,
    automationRuleId: record.automationRuleId ?? null,
    sourceFingerprint: record.sourceFingerprint ?? null,
    errorMessage: record.errorMessage ?? null,
    templateId: record.templateId ?? null,
    targetLanguage: record.targetLanguage ?? null,
  };
}

function toTaskLedgerPatchTransport(patch: TaskLedgerPatch): TaskLedgerPatch_Deserialize {
  return {
    ...patch,
  };
}

function normalizeTaskLedgerRecord(record: TaskLedgerRecord_Serialize): TaskLedgerRecord {
  return {
    id: record.id,
    kind: record.kind,
    status: record.status,
    title: record.title,
    progress: record.progress,
    createdAt: record.createdAt,
    updatedAt: record.updatedAt,
    retryable: record.retryable,
    cancelable: record.cancelable,
    recoverable: record.recoverable,
    ...(record.stage != null ? { stage: record.stage } : {}),
    ...(record.historyId != null ? { historyId: record.historyId } : {}),
    ...(record.projectId != null ? { projectId: record.projectId } : {}),
    ...(record.filePath != null ? { filePath: record.filePath } : {}),
    ...(record.automationRuleId != null ? { automationRuleId: record.automationRuleId } : {}),
    ...(record.sourceFingerprint != null ? { sourceFingerprint: record.sourceFingerprint } : {}),
    ...(record.errorMessage != null ? { errorMessage: record.errorMessage } : {}),
    ...(record.templateId != null ? { templateId: record.templateId } : {}),
    ...(record.targetLanguage != null ? { targetLanguage: record.targetLanguage } : {}),
  };
}

function normalizeTaskLedgerSnapshot(snapshot: TaskLedgerSnapshot_Serialize): TaskLedgerSnapshot {
  return {
    ...snapshot,
    tasks: snapshot.tasks.map(normalizeTaskLedgerRecord),
  };
}

export async function taskLedgerLoadSnapshot(): Promise<TaskLedgerSnapshot> {
  const snapshot = await invokeTauri(TauriCommand.taskLedger.loadSnapshot);
  return normalizeTaskLedgerSnapshot(snapshot);
}

export async function taskLedgerUpsertTask(record: TaskLedgerRecord): Promise<TaskLedgerSnapshot> {
  const snapshot = await invokeTauri(TauriCommand.taskLedger.upsertTask, {
    record: toTaskLedgerRecordTransport(record),
  });
  return normalizeTaskLedgerSnapshot(snapshot);
}

export async function taskLedgerPatchTask(
  id: string,
  patch: TaskLedgerPatch
): Promise<TaskLedgerSnapshot> {
  const snapshot = await invokeTauri(TauriCommand.taskLedger.patchTask, {
    id,
    patch: toTaskLedgerPatchTransport(patch),
  });
  return normalizeTaskLedgerSnapshot(snapshot);
}

export async function taskLedgerRemoveTask(id: string): Promise<TaskLedgerSnapshot> {
  const snapshot = await invokeTauri(TauriCommand.taskLedger.removeTask, { id });
  return normalizeTaskLedgerSnapshot(snapshot);
}

export async function taskLedgerClearResolved(): Promise<TaskLedgerSnapshot> {
  const snapshot = await invokeTauri(TauriCommand.taskLedger.clearResolved);
  return normalizeTaskLedgerSnapshot(snapshot);
}
