import type {
  HistoryWorkspaceQueryRequest as CoreHistoryWorkspaceQueryRequest,
  HistoryWorkspaceQueryResult as CoreHistoryWorkspaceQueryResult,
  HistoryImportedAudio,
  HistoryItemMetaPatch_Serialize,
  HistoryItemRecord,
  HistoryWorkspaceScope,
  SplitTranscriptSegmentResult_Serialize,
  TranscriptDiffResult_Serialize,
  TranscriptSnapshotRecord_Serialize,
} from '../../bindings';
import {
  type HistoryAudioCleanupReport,
  type HistoryItem,
  normalizeHistoryItemRecord,
} from '../../types/history';
import type { HistorySummaryPayload, TranscriptSegment } from '../../types/transcript';
import type {
  TranscriptDiffResult,
  TranscriptDiffRow,
  TranscriptSnapshotCreateOptions,
  TranscriptSnapshotMetadata,
  TranscriptSnapshotMetaPatch,
  TranscriptSnapshotReason,
  TranscriptSnapshotRecord,
} from '../../types/transcriptSnapshot';
import type { WorkspaceItemSearchMatch } from '../../utils/workspaceSearch';
import { TauriCommand } from './commands';
import type { TauriCommandArgs, TauriCommandResult } from './contracts';
import {
  normalizeTranscriptDiffRow,
  normalizeTranscriptSegment,
  toHistorySummaryPayloadTransport,
  toTranscriptDiffRowTransport,
  toTranscriptSegmentTransport,
} from './historyTransportUtils';
import { invokeTauri } from './invoke';

type HistoryDraftTransportHandle = TauriCommandResult<typeof TauriCommand.history.createLiveDraft>;
type CoreHistorySaveRecordingRequest = TauriCommandArgs<typeof TauriCommand.history.saveRecording>;
type CoreHistorySaveImportedFileRequest = TauriCommandArgs<
  typeof TauriCommand.history.saveImportedFile
>;
type HistorySaveRecordingRequest = Omit<CoreHistorySaveRecordingRequest, 'segments'> & {
  segments: TranscriptSegment[];
  projectId?: string | null;
};
type HistorySaveImportedFileRequest = Omit<
  CoreHistorySaveImportedFileRequest,
  'segments' | 'initialSegments'
> & {
  segments: TranscriptSegment[];
  initialSegments?: TranscriptSegment[] | null;
  projectId?: string | null;
};
type HistoryAudioCleanupRequest = TauriCommandArgs<typeof TauriCommand.history.cleanupAudio>;
export interface HistoryDraftHandle<TItem = HistoryItemRecord>
  extends Omit<HistoryDraftTransportHandle, 'item'> {
  item: TItem;
}

export type HistoryWorkspaceQueryScope =
  HistoryWorkspaceScope | { kind: 'inbox' } | { kind: 'project'; projectId: string };
export type HistoryWorkspaceQueryRequest = Omit<CoreHistoryWorkspaceQueryRequest, 'scope'> & {
  scope: HistoryWorkspaceQueryScope;
};
export type HistoryWorkspaceQueryResult = Omit<
  CoreHistoryWorkspaceQueryResult,
  'filteredItems' | 'searchMatchByItemId' | 'itemCounts'
> & {
  filteredItems: HistoryItem[];
  searchMatchByItemId: Record<string, WorkspaceItemSearchMatch | null>;
  itemCounts: {
    trash?: number;
    inbox?: number;
    byProjectId?: Record<string, number>;
  };
};

export async function historyPrepareAudio() {
  return invokeTauri(TauriCommand.history.prepareAudio);
}

export async function historyDiscardAudio(token: string): Promise<void> {
  return invokeTauri(TauriCommand.history.discardAudio, { token });
}

export async function historyListItems(opts?: {
  limit?: number;
  offset?: number;
}): Promise<HistoryItemRecord[]> {
  return invokeTauri(TauriCommand.history.listItems, opts ?? {});
}

export async function historyGetItem(historyId: string): Promise<HistoryItemRecord | null> {
  return invokeTauri(TauriCommand.history.getItem, { historyId });
}

export async function historyCreateLiveDraft(
  id: string | null,
  audioExtension: string,
  projectId: string | null,
  icon: string | null
): Promise<HistoryDraftHandle> {
  return invokeTauri(TauriCommand.history.createLiveDraft, {
    id,
    audioExtension,
    projectId,
    icon,
  });
}

export async function historyCompleteLiveDraft(
  historyId: string,
  segments: TranscriptSegment[],
  duration: number,
  initialSegments?: TranscriptSegment[] | null
): Promise<HistoryItemRecord> {
  return invokeTauri(TauriCommand.history.completeLiveDraft, {
    historyId,
    segments: segments.map(toTranscriptSegmentTransport),
    duration,
    ...(initialSegments && initialSegments.length > 0
      ? { initialSegments: initialSegments.map(toTranscriptSegmentTransport) }
      : {}),
  });
}

export async function historySaveRecording(
  request: HistorySaveRecordingRequest
): Promise<HistoryItemRecord> {
  const { projectId, ...rest } = request;
  if (projectId !== undefined)
    return historySaveRecordingToProject({ ...rest, projectId: projectId ?? null });
  return invokeTauri(TauriCommand.history.saveRecording, {
    ...rest,
    projectId: null,
    segments: rest.segments.map(toTranscriptSegmentTransport),
  });
}

export async function historySaveImportedFile(
  request: HistorySaveImportedFileRequest
): Promise<HistoryItemRecord> {
  const { projectId, initialSegments, ...rest } = request;
  if (projectId !== undefined)
    return historySaveImportedFileToProject({
      ...rest,
      projectId: projectId ?? null,
      initialSegments,
    });
  return invokeTauri(TauriCommand.history.saveImportedFile, {
    ...rest,
    projectId: null,
    segments: rest.segments.map(toTranscriptSegmentTransport),
    ...(initialSegments && initialSegments.length > 0
      ? { initialSegments: initialSegments.map(toTranscriptSegmentTransport) }
      : {}),
  });
}

export async function historyDeleteItems(ids: string[]): Promise<void> {
  await invokeTauri(TauriCommand.history.deleteItems, { ids });
}

export async function historyTrashItems(ids: string[], deletedAt = Date.now()): Promise<void> {
  await invokeTauri(TauriCommand.history.trashItems, { ids, deletedAt });
}

export async function historyRestoreItems(ids: string[]): Promise<void> {
  await invokeTauri(TauriCommand.history.restoreItems, { ids });
}

export async function historyPurgeItems(ids: string[]): Promise<void> {
  await invokeTauri(TauriCommand.history.purgeItems, { ids });
}

export async function historyLoadTranscript(
  historyId: string
): Promise<TranscriptSegment[] | null> {
  const segments = await invokeTauri(TauriCommand.history.loadTranscript, { historyId });
  return segments?.map(normalizeTranscriptSegment) ?? null;
}

export async function historyUpdateTranscript(
  historyId: string,
  segments: TranscriptSegment[]
): Promise<HistoryItemRecord> {
  return invokeTauri(TauriCommand.history.updateTranscript, {
    historyId,
    segments: segments.map(toTranscriptSegmentTransport),
  });
}

export async function historySaveRecordingToProject(request: {
  segments: TranscriptSegment[];
  duration: number;
  projectId: string | null;
  audioBytes?: number[] | null;
  nativeAudioPath?: string | null;
  audioExtension?: string | null;
}): Promise<HistoryItemRecord> {
  return invokeTauri(TauriCommand.history.saveRecordingToProject, {
    ...request,
    segments: request.segments.map(toTranscriptSegmentTransport),
  });
}

export async function historySaveImportedFileToProject(request: {
  id?: string | null;
  sourcePath: string;
  segments: TranscriptSegment[];
  initialSegments?: TranscriptSegment[] | null;
  duration: number;
  projectId: string | null;
  convertedSourcePath?: string | null;
  audio?: HistoryImportedAudio | null;
  draft?: boolean;
}): Promise<HistoryItemRecord> {
  const { initialSegments, ...rest } = request;
  return invokeTauri(TauriCommand.history.saveImportedFileToProject, {
    ...rest,
    segments: rest.segments.map(toTranscriptSegmentTransport),
    ...(initialSegments && initialSegments.length > 0
      ? { initialSegments: initialSegments.map(toTranscriptSegmentTransport) }
      : {}),
  });
}

export type HistoryCommitTranscriptEditResult =
  | { status: 'unchanged' }
  | {
      status: 'committed';
      item: HistoryItemRecord;
      snapshot?: TranscriptSnapshotMetadata | null;
    }
  | { status: 'conflict'; currentSegments: TranscriptSegment[] };

export async function historyCommitTranscriptEdit(
  historyId: string,
  editSessionId: string,
  baseSegments: TranscriptSegment[],
  editedSegments: TranscriptSegment[],
  reason?: TranscriptSnapshotReason,
  snapshotLabel?: string | null
): Promise<HistoryCommitTranscriptEditResult> {
  const result = await invokeTauri(TauriCommand.history.commitTranscriptEdit, {
    historyId,
    editSessionId,
    baseSegments: baseSegments.map(toTranscriptSegmentTransport),
    editedSegments: editedSegments.map(toTranscriptSegmentTransport),
    ...(reason !== undefined ? { reason } : {}),
    ...(snapshotLabel !== undefined ? { snapshotLabel } : {}),
  });
  if (result.status === 'conflict') {
    return {
      status: 'conflict',
      currentSegments: result.current_segments.map(normalizeTranscriptSegment),
    };
  }
  return result;
}

export async function historyCreateTranscriptSnapshot(
  historyId: string,
  reason: TranscriptSnapshotReason,
  segments: TranscriptSegment[],
  options?: TranscriptSnapshotCreateOptions
): Promise<TranscriptSnapshotMetadata> {
  return invokeTauri(TauriCommand.history.createTranscriptSnapshot, {
    historyId,
    reason,
    segments: segments.map(toTranscriptSegmentTransport),
    ...(options?.label !== undefined ? { label: options.label } : {}),
    ...(options?.pinned !== undefined ? { pinned: options.pinned } : {}),
    ...(options?.allowDuplicate !== undefined ? { allowDuplicate: options.allowDuplicate } : {}),
  });
}

export async function historyUpdateTranscriptSnapshotMeta(
  historyId: string,
  snapshotId: string,
  patch: TranscriptSnapshotMetaPatch
): Promise<TranscriptSnapshotMetadata> {
  return invokeTauri(TauriCommand.history.updateTranscriptSnapshotMeta, {
    historyId,
    snapshotId,
    ...(patch.label !== undefined ? { label: patch.label ?? '' } : {}),
    ...(patch.pinned !== undefined ? { pinned: patch.pinned } : {}),
  });
}

export async function historyDeleteTranscriptSnapshot(
  historyId: string,
  snapshotId: string
): Promise<void> {
  return invokeTauri(TauriCommand.history.deleteTranscriptSnapshot, {
    historyId,
    snapshotId,
  });
}

export async function historyListTranscriptSnapshots(
  historyId: string
): Promise<TranscriptSnapshotMetadata[]> {
  return invokeTauri(TauriCommand.history.listTranscriptSnapshots, {
    historyId,
  });
}

export async function historyLoadTranscriptSnapshot(
  historyId: string,
  snapshotId: string
): Promise<TranscriptSnapshotRecord | null> {
  const record: TranscriptSnapshotRecord_Serialize | null = await invokeTauri(
    TauriCommand.history.loadTranscriptSnapshot,
    { historyId, snapshotId }
  );
  return record ? { ...record, segments: record.segments.map(normalizeTranscriptSegment) } : null;
}

export async function historyBuildTranscriptDiff(
  snapshotSegments: TranscriptSegment[],
  currentSegments: TranscriptSegment[]
): Promise<TranscriptDiffResult> {
  const result: TranscriptDiffResult_Serialize = await invokeTauri(
    TauriCommand.history.buildTranscriptDiff,
    {
      snapshotSegments: snapshotSegments.map(toTranscriptSegmentTransport),
      currentSegments: currentSegments.map(toTranscriptSegmentTransport),
    }
  );
  return {
    ...result,
    rows: result.rows.map(normalizeTranscriptDiffRow),
  } satisfies TranscriptDiffResult;
}

export async function historyRestoreTranscriptDiffRows(
  rows: TranscriptDiffRow[],
  selectedRowIds: Iterable<string>
): Promise<TranscriptSegment[]> {
  const segments = await invokeTauri(TauriCommand.history.restoreTranscriptDiffRows, {
    rows: rows.map(toTranscriptDiffRowTransport),
    selectedRowIds: Array.from(selectedRowIds),
  });
  return segments.map(normalizeTranscriptSegment);
}

export async function historySplitTranscriptSegment(
  segment: TranscriptSegment,
  leftText: string,
  rightText: string,
  newSegmentId: string,
  leftTranslation?: string | null,
  rightTranslation?: string | null
): Promise<{ segmentLeft: TranscriptSegment; segmentRight: TranscriptSegment }> {
  const result: SplitTranscriptSegmentResult_Serialize = await invokeTauri(
    TauriCommand.history.splitTranscriptSegment,
    {
      segment: toTranscriptSegmentTransport(segment),
      leftText,
      rightText,
      newSegmentId,
      leftTranslation: leftTranslation ?? null,
      rightTranslation: rightTranslation ?? null,
    }
  );
  return {
    segmentLeft: normalizeTranscriptSegment(result.segmentLeft),
    segmentRight: normalizeTranscriptSegment(result.segmentRight),
  };
}

export async function historyUpdateItemMeta(
  historyId: string,
  updates: HistoryItemMetaPatch_Serialize
): Promise<void> {
  await invokeTauri(TauriCommand.history.updateItemMeta, {
    historyId,
    updates,
  });
}

export async function historyUpdateProjectAssignments(
  ids: string[],
  projectId: string | null
): Promise<void> {
  await invokeTauri(TauriCommand.history.updateProjectAssignments, {
    ids,
    projectId,
  });
}

export async function historyReassignProject(
  currentProjectId: string,
  nextProjectId: string | null
): Promise<void> {
  await invokeTauri(TauriCommand.history.reassignProject, {
    currentProjectId,
    nextProjectId,
  });
}

export async function historyLoadSummary(historyId: string): Promise<HistorySummaryPayload | null> {
  return invokeTauri(TauriCommand.history.loadSummary, { historyId });
}

export async function historySaveSummary(
  historyId: string,
  summaryPayload: HistorySummaryPayload
): Promise<void> {
  await invokeTauri(TauriCommand.history.saveSummary, {
    historyId,
    summaryPayload: toHistorySummaryPayloadTransport(summaryPayload),
  });
}

export async function historyDeleteSummary(historyId: string): Promise<void> {
  await invokeTauri(TauriCommand.history.deleteSummary, { historyId });
}

export async function historyResolveAudioPath(historyId: string): Promise<string | null> {
  return invokeTauri(TauriCommand.history.resolveAudioPath, { historyId });
}

export async function historyPreviewAudioCleanup(
  request: HistoryAudioCleanupRequest
): Promise<HistoryAudioCleanupReport> {
  return invokeTauri(TauriCommand.history.previewAudioCleanup, request);
}

export async function historyCleanupAudio(
  request: HistoryAudioCleanupRequest
): Promise<HistoryAudioCleanupReport> {
  return invokeTauri(TauriCommand.history.cleanupAudio, request);
}

export async function historyQueryWorkspace(
  request: HistoryWorkspaceQueryRequest
): Promise<HistoryWorkspaceQueryResult> {
  const result = await invokeTauri(
    TauriCommand.history.queryWorkspace,
    request as CoreHistoryWorkspaceQueryRequest
  );
  const searchMatchByItemId = Object.fromEntries(
    Object.entries(result.searchMatchByItemId).map(([itemId, match]) => {
      if (!match) return [itemId, null];
      const matchedField =
        match.matchedField === 'title' || match.matchedField === 'previewText'
          ? match.matchedField
          : 'searchContent';
      return [
        itemId,
        {
          ...match,
          titleMatch: match.titleMatch ?? null,
          matchedField,
        } satisfies WorkspaceItemSearchMatch,
      ];
    })
  );
  return {
    ...result,
    filteredItems: result.filteredItems.map(normalizeHistoryItemRecord),
    searchMatchByItemId,
    itemCounts: {
      ...result.itemCounts,
      trash: result.itemCounts.trash,
    },
  };
}

export async function historyOpenFolder(): Promise<void> {
  await invokeTauri(TauriCommand.history.openFolder);
}
