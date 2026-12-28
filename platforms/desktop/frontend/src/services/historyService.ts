import type {
  HistoryAudioJob,
  HistoryImportedAudio,
  HistoryItemRecord,
  SplitTranscriptSegmentResult_Serialize,
  TranscriptDiffResult_Serialize,
  TranscriptSegment_Serialize,
  TranscriptSnapshotRecord_Serialize,
} from '../bindings';
import {
  getPlatform,
  type IAssetPort,
  type ITransport,
  type PlatformContext,
  TauriCommand,
} from '../platform';
import {
  type HistoryAudioCleanupReport,
  type HistoryItem,
  type HistoryItemMetaUpdate,
  isHistoryItemDraft,
  normalizeHistoryItemRecord as normalizeHistoryItem,
} from '../types/history';
import type { HistorySummaryPayload, TranscriptSegment } from '../types/transcript';
import type {
  TranscriptDiffResult,
  TranscriptDiffRow,
  TranscriptSnapshotCreateOptions,
  TranscriptSnapshotMetadata,
  TranscriptSnapshotMetaPatch,
  TranscriptSnapshotReason,
  TranscriptSnapshotRecord,
} from '../types/transcriptSnapshot';
import { logger } from '../utils/logger';
import {
  inferAudioExtensionFromBlob,
  inferAudioExtensionFromPath,
  normalizeTranscriptDiffRow,
  normalizeTranscriptSegment,
  toHistorySummaryPayloadTransport,
  toTranscriptDiffRowTransport,
  toTranscriptSegmentTransport,
} from './historyTransportUtils';

export interface LiveRecordingDraftHandle {
  item: HistoryItem;
  audioAbsolutePath: string;
}

export type TranscriptEditCommitResult =
  | { status: 'unchanged' }
  | { status: 'committed'; item: HistoryItem; snapshot?: TranscriptSnapshotMetadata | null }
  | { status: 'conflict'; currentSegments: TranscriptSegment[] };

interface SaveRecordingInternalRequest {
  segments: TranscriptSegment[];
  duration: number;
  projectId?: string | null;
  audioBytes?: number[] | null;
  nativeAudioPath?: string | null;
  audioExtension?: string | null;
}

interface SaveImportedFileInternalRequest {
  audio?: HistoryImportedAudio;
  draft?: boolean;
  sourcePath: string;
  segments: TranscriptSegment[];
  initialSegments?: TranscriptSegment[] | null;
  duration: number;
  projectId?: string | null;
  convertedSourcePath?: string | null;
  id?: string | null;
}

export interface IHistoryOperations {
  prepareAudio?: () => Promise<HistoryAudioJob>;
  discardAudio?: (token: string) => Promise<void>;
  getItem?: (historyId: string) => Promise<unknown>;
  listItems: (opts?: { limit?: number; offset?: number }) => Promise<unknown[]>;
  createLiveDraft: (
    id: string | null,
    audioExtension: string,
    projectId: string | null,
    icon: string | null
  ) => Promise<{ item: unknown; audioAbsolutePath?: string }>;
  completeLiveDraft: (
    historyId: string,
    segments: TranscriptSegment[],
    duration: number,
    initialSegments?: TranscriptSegment[] | null
  ) => Promise<unknown>;
  cleanupAudio: (request: {
    retentionDays: number | null;
    excludeHistoryId: string | null;
    excludeHistoryIds?: string[] | null;
  }) => Promise<HistoryAudioCleanupReport>;
  deleteItems: (ids: string[]) => Promise<void>;
  purgeItems: (ids: string[]) => Promise<void>;
  restoreItems: (ids: string[]) => Promise<void>;
  trashItems: (ids: string[], deletedAt?: number) => Promise<void>;
  deleteSummary: (historyId: string) => Promise<void>;
  createTranscriptSnapshot: (
    historyId: string,
    reason: TranscriptSnapshotReason,
    segments: TranscriptSegment[],
    options?: TranscriptSnapshotCreateOptions
  ) => Promise<TranscriptSnapshotMetadata>;
  updateTranscriptSnapshotMeta?: (
    historyId: string,
    snapshotId: string,
    patch: TranscriptSnapshotMetaPatch
  ) => Promise<TranscriptSnapshotMetadata>;
  deleteTranscriptSnapshot?: (historyId: string, snapshotId: string) => Promise<void>;
  commitTranscriptEdit: (
    historyId: string,
    editSessionId: string,
    baseSegments: TranscriptSegment[],
    editedSegments: TranscriptSegment[],
    reason?: TranscriptSnapshotReason,
    snapshotLabel?: string | null
  ) => Promise<TranscriptEditCommitResult>;
  buildTranscriptDiff: (
    snapshotSegments: TranscriptSegment[],
    currentSegments: TranscriptSegment[]
  ) => Promise<TranscriptDiffResult>;
  splitTranscriptSegment?: (
    segment: TranscriptSegment,
    leftText: string,
    rightText: string,
    newSegmentId: string,
    leftTranslation?: string | null,
    rightTranslation?: string | null
  ) => Promise<{ segmentLeft: TranscriptSegment; segmentRight: TranscriptSegment }>;
  loadSummary: (historyId: string) => Promise<HistorySummaryPayload | null>;
  loadTranscript: (historyId: string) => Promise<TranscriptSegment[] | null>;
  listTranscriptSnapshots: (historyId: string) => Promise<TranscriptSnapshotMetadata[]>;
  loadTranscriptSnapshot: (
    historyId: string,
    snapshotId: string
  ) => Promise<TranscriptSnapshotRecord | null>;
  openFolder: () => Promise<void>;
  previewAudioCleanup: (request: {
    retentionDays: number | null;
    excludeHistoryId: string | null;
    excludeHistoryIds?: string[] | null;
  }) => Promise<HistoryAudioCleanupReport>;
  reassignProject: (currentProjectId: string, nextProjectId: string | null) => Promise<void>;
  restoreTranscriptDiffRows: (
    rows: TranscriptDiffRow[],
    selectedRowIds: Iterable<string>
  ) => Promise<TranscriptSegment[]>;
  resolveAudioPath: (historyId: string) => Promise<string | null>;
  saveImportedFile: (request: SaveImportedFileInternalRequest) => Promise<unknown>;
  saveImportedFileToProject?: (request: SaveImportedFileInternalRequest) => Promise<unknown>;
  saveRecording: (request: SaveRecordingInternalRequest) => Promise<unknown>;
  saveRecordingToProject?: (request: SaveRecordingInternalRequest) => Promise<unknown>;
  saveSummary: (historyId: string, summaryPayload: HistorySummaryPayload) => Promise<void>;
  updateItemMeta: (id: string, updates: HistoryItemMetaUpdate) => Promise<void>;
  updateProjectAssignments: (ids: string[], projectId: string | null) => Promise<void>;
  updateTranscript: (historyId: string, segments: TranscriptSegment[]) => Promise<unknown>;
  convertAudioSrc: (filePath: string) => string;
}

export interface HistoryServiceLegacyPorts {
  historyPrepareAudio?: () => Promise<HistoryAudioJob>;
  historyDiscardAudio?: (token: string) => Promise<void>;
  historyGetItem?: (historyId: string) => Promise<unknown>;
  historyListItems: (opts?: { limit?: number; offset?: number }) => Promise<unknown[]>;
  historyCreateLiveDraft: (
    id: string | null,
    audioExtension: string,
    projectId: string | null,
    icon: string | null
  ) => Promise<{ item: unknown; audioAbsolutePath?: string }>;
  historyCompleteLiveDraft: (
    historyId: string,
    segments: TranscriptSegment[],
    duration: number,
    initialSegments?: TranscriptSegment[] | null
  ) => Promise<unknown>;
  historyCleanupAudio: (request: {
    retentionDays: number | null;
    excludeHistoryId: string | null;
    excludeHistoryIds?: string[] | null;
  }) => Promise<HistoryAudioCleanupReport>;
  historyDeleteItems: (ids: string[]) => Promise<void>;
  historyPurgeItems: (ids: string[]) => Promise<void>;
  historyRestoreItems: (ids: string[]) => Promise<void>;
  historyTrashItems: (ids: string[], deletedAt?: number) => Promise<void>;
  historyDeleteSummary: (historyId: string) => Promise<void>;
  historyCreateTranscriptSnapshot: (
    historyId: string,
    reason: TranscriptSnapshotReason,
    segments: TranscriptSegment[],
    options?: TranscriptSnapshotCreateOptions
  ) => Promise<TranscriptSnapshotMetadata>;
  historyUpdateTranscriptSnapshotMeta?: (
    historyId: string,
    snapshotId: string,
    patch: TranscriptSnapshotMetaPatch
  ) => Promise<TranscriptSnapshotMetadata>;
  historyDeleteTranscriptSnapshot?: (historyId: string, snapshotId: string) => Promise<void>;
  historyCommitTranscriptEdit: (
    historyId: string,
    editSessionId: string,
    baseSegments: TranscriptSegment[],
    editedSegments: TranscriptSegment[],
    reason?: TranscriptSnapshotReason,
    snapshotLabel?: string | null
  ) => Promise<
    | { status: 'unchanged' }
    | {
        status: 'committed';
        item: HistoryItemRecord;
        snapshot?: TranscriptSnapshotMetadata | null;
      }
    | { status: 'conflict'; currentSegments: TranscriptSegment[] }
  >;
  historyBuildTranscriptDiff: (
    snapshotSegments: TranscriptSegment[],
    currentSegments: TranscriptSegment[]
  ) => Promise<TranscriptDiffResult>;
  historyLoadSummary: (historyId: string) => Promise<HistorySummaryPayload | null>;
  historyLoadTranscript: (historyId: string) => Promise<TranscriptSegment[] | null>;
  historyListTranscriptSnapshots: (historyId: string) => Promise<TranscriptSnapshotMetadata[]>;
  historyLoadTranscriptSnapshot: (
    historyId: string,
    snapshotId: string
  ) => Promise<TranscriptSnapshotRecord | null>;
  historyOpenFolder: () => Promise<void>;
  historyPreviewAudioCleanup: (request: {
    retentionDays: number | null;
    excludeHistoryId: string | null;
    excludeHistoryIds?: string[] | null;
  }) => Promise<HistoryAudioCleanupReport>;
  historyReassignProject: (currentProjectId: string, nextProjectId: string | null) => Promise<void>;
  historyRestoreTranscriptDiffRows: (
    rows: TranscriptDiffRow[],
    selectedRowIds: Iterable<string>
  ) => Promise<TranscriptSegment[]>;
  historySplitTranscriptSegment?: (
    segment: TranscriptSegment,
    leftText: string,
    rightText: string,
    newSegmentId: string,
    leftTranslation?: string | null,
    rightTranslation?: string | null
  ) => Promise<{ segmentLeft: TranscriptSegment; segmentRight: TranscriptSegment }>;
  historyResolveAudioPath: (historyId: string) => Promise<string | null>;
  historySaveImportedFile: (request: SaveImportedFileInternalRequest) => Promise<unknown>;
  historySaveImportedFileToProject?: (request: SaveImportedFileInternalRequest) => Promise<unknown>;
  historySaveRecording: (request: SaveRecordingInternalRequest) => Promise<unknown>;
  historySaveRecordingToProject?: (request: SaveRecordingInternalRequest) => Promise<unknown>;
  historySaveSummary: (historyId: string, summaryPayload: HistorySummaryPayload) => Promise<void>;
  historyUpdateItemMeta: (id: string, updates: HistoryItemMetaUpdate) => Promise<void>;
  historyUpdateProjectAssignments: (ids: string[], projectId: string | null) => Promise<void>;
  historyUpdateTranscript: (historyId: string, segments: TranscriptSegment[]) => Promise<unknown>;
  convertManagedAudioFileSrc: (filePath: string) => string;
}

export interface HistoryServiceTransportDependencies {
  transport: ITransport;
  assets?: IAssetPort;
}

export type HistoryServiceInput =
  HistoryServiceTransportDependencies | PlatformContext | HistoryServiceLegacyPorts;

export type HistoryServicePorts = HistoryServiceInput;

function createOperationsFromLegacyPorts(ports: HistoryServiceLegacyPorts): IHistoryOperations {
  const saveImportedFileToProject = ports.historySaveImportedFileToProject;
  const saveRecordingToProject = ports.historySaveRecordingToProject;
  const updateSnapshotMeta = ports.historyUpdateTranscriptSnapshotMeta;
  const deleteSnapshot = ports.historyDeleteTranscriptSnapshot;
  const splitTranscriptSegmentPort = ports.historySplitTranscriptSegment;
  return {
    getItem: ports.historyGetItem,
    listItems: (opts) => ports.historyListItems(opts),
    createLiveDraft: (id, audioExtension, projectId, icon) =>
      ports.historyCreateLiveDraft(id, audioExtension, projectId, icon),
    completeLiveDraft: (historyId, segments, duration, initialSegments) =>
      ports.historyCompleteLiveDraft(historyId, segments, duration, initialSegments),
    cleanupAudio: (request) => ports.historyCleanupAudio(request),
    deleteItems: (ids) => ports.historyDeleteItems(ids),
    purgeItems: (ids) => ports.historyPurgeItems(ids),
    restoreItems: (ids) => ports.historyRestoreItems(ids),
    trashItems: (ids, deletedAt) => ports.historyTrashItems(ids, deletedAt),
    deleteSummary: (historyId) => ports.historyDeleteSummary(historyId),
    createTranscriptSnapshot: (historyId, reason, segments, options) =>
      ports.historyCreateTranscriptSnapshot(historyId, reason, segments, options),
    updateTranscriptSnapshotMeta: updateSnapshotMeta
      ? (historyId, snapshotId, patch) => updateSnapshotMeta(historyId, snapshotId, patch)
      : undefined,
    deleteTranscriptSnapshot: deleteSnapshot
      ? (historyId, snapshotId) => deleteSnapshot(historyId, snapshotId)
      : undefined,
    commitTranscriptEdit: async (
      historyId,
      editSessionId,
      baseSegments,
      editedSegments,
      reason,
      snapshotLabel
    ) => {
      const result =
        snapshotLabel !== undefined
          ? await ports.historyCommitTranscriptEdit(
              historyId,
              editSessionId,
              baseSegments,
              editedSegments,
              reason,
              snapshotLabel
            )
          : await ports.historyCommitTranscriptEdit(
              historyId,
              editSessionId,
              baseSegments,
              editedSegments,
              reason
            );
      if (result.status === 'committed') {
        return {
          status: 'committed',
          item: normalizeHistoryItem(result.item),
          snapshot: result.snapshot,
        };
      }
      return result;
    },
    buildTranscriptDiff: (snapshotSegments, currentSegments) =>
      ports.historyBuildTranscriptDiff(snapshotSegments, currentSegments),
    splitTranscriptSegment: splitTranscriptSegmentPort
      ? (segment, leftText, rightText, newSegmentId, leftTranslation, rightTranslation) =>
          splitTranscriptSegmentPort(
            segment,
            leftText,
            rightText,
            newSegmentId,
            leftTranslation,
            rightTranslation
          )
      : undefined,
    loadSummary: (historyId) => ports.historyLoadSummary(historyId),
    loadTranscript: (historyId) => ports.historyLoadTranscript(historyId),
    listTranscriptSnapshots: (historyId) => ports.historyListTranscriptSnapshots(historyId),
    loadTranscriptSnapshot: (historyId, snapshotId) =>
      ports.historyLoadTranscriptSnapshot(historyId, snapshotId),
    openFolder: () => ports.historyOpenFolder(),
    previewAudioCleanup: (request) => ports.historyPreviewAudioCleanup(request),
    reassignProject: (currentProjectId, nextProjectId) =>
      ports.historyReassignProject(currentProjectId, nextProjectId),
    restoreTranscriptDiffRows: (rows, selectedRowIds) =>
      ports.historyRestoreTranscriptDiffRows(rows, selectedRowIds),
    resolveAudioPath: (historyId) => ports.historyResolveAudioPath(historyId),
    prepareAudio: ports.historyPrepareAudio,
    discardAudio: ports.historyDiscardAudio,
    saveImportedFile: (request) => ports.historySaveImportedFile(request),
    saveImportedFileToProject: saveImportedFileToProject
      ? (request) => saveImportedFileToProject(request)
      : undefined,
    saveRecording: (request) => ports.historySaveRecording(request),
    saveRecordingToProject: saveRecordingToProject
      ? (request) => saveRecordingToProject(request)
      : undefined,
    saveSummary: (historyId, summaryPayload) => ports.historySaveSummary(historyId, summaryPayload),
    updateItemMeta: (id, updates) => ports.historyUpdateItemMeta(id, updates),
    updateProjectAssignments: (ids, projectId) =>
      ports.historyUpdateProjectAssignments(ids, projectId),
    updateTranscript: (historyId, segments) => ports.historyUpdateTranscript(historyId, segments),
    convertAudioSrc: (filePath) => ports.convertManagedAudioFileSrc(filePath),
  };
}

function createOperationsFromTransport(
  transport: ITransport,
  assetPort?: IAssetPort
): IHistoryOperations {
  return {
    getItem: (historyId) => transport.invoke(TauriCommand.history.getItem, { historyId }),
    listItems: (opts) => transport.invoke(TauriCommand.history.listItems, opts ?? {}),
    createLiveDraft: (id, audioExtension, projectId, icon) =>
      transport.invoke(TauriCommand.history.createLiveDraft, {
        id,
        audioExtension,
        projectId,
        icon,
      }),
    completeLiveDraft: (historyId, segments, duration, initialSegments) =>
      transport.invoke(TauriCommand.history.completeLiveDraft, {
        historyId,
        segments: segments.map(toTranscriptSegmentTransport),
        duration,
        ...(initialSegments && initialSegments.length > 0
          ? { initialSegments: initialSegments.map(toTranscriptSegmentTransport) }
          : {}),
      }),
    cleanupAudio: (request) => transport.invoke(TauriCommand.history.cleanupAudio, request),
    deleteItems: (ids) => transport.invoke(TauriCommand.history.deleteItems, { ids }),
    purgeItems: (ids) => transport.invoke(TauriCommand.history.purgeItems, { ids }),
    restoreItems: (ids) => transport.invoke(TauriCommand.history.restoreItems, { ids }),
    trashItems: (ids, deletedAt) =>
      transport.invoke(TauriCommand.history.trashItems, {
        ids,
        deletedAt: deletedAt ?? Date.now(),
      }),
    deleteSummary: (historyId) =>
      transport.invoke(TauriCommand.history.deleteSummary, { historyId }),
    createTranscriptSnapshot: (historyId, reason, segments, options) =>
      transport.invoke(TauriCommand.history.createTranscriptSnapshot, {
        historyId,
        reason,
        segments: segments.map(toTranscriptSegmentTransport),
        ...(options?.label !== undefined ? { label: options.label } : {}),
        ...(options?.pinned !== undefined ? { pinned: options.pinned } : {}),
        ...(options?.allowDuplicate !== undefined
          ? { allowDuplicate: options.allowDuplicate }
          : {}),
      }),
    updateTranscriptSnapshotMeta: (historyId, snapshotId, patch) =>
      transport.invoke(TauriCommand.history.updateTranscriptSnapshotMeta, {
        historyId,
        snapshotId,
        ...(patch.label !== undefined ? { label: patch.label ?? '' } : {}),
        ...(patch.pinned !== undefined ? { pinned: patch.pinned } : {}),
      }),
    deleteTranscriptSnapshot: (historyId, snapshotId) =>
      transport.invoke(TauriCommand.history.deleteTranscriptSnapshot, {
        historyId,
        snapshotId,
      }),
    commitTranscriptEdit: async (
      historyId,
      editSessionId,
      baseSegments,
      editedSegments,
      reason,
      snapshotLabel
    ) => {
      const result = await transport.invoke<{
        status: 'unchanged' | 'committed' | 'conflict';
        item?: unknown;
        snapshot?: TranscriptSnapshotMetadata;
        current_segments?: TranscriptSegment_Serialize[];
      }>(TauriCommand.history.commitTranscriptEdit, {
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
          currentSegments: (result.current_segments ?? []).map(normalizeTranscriptSegment),
        };
      }
      if (result.status === 'committed') {
        if (!result.item) {
          throw new Error('Committed edit result missing item');
        }
        return {
          status: 'committed',
          item: normalizeHistoryItem(result.item as Partial<HistoryItemRecord>),
          snapshot: result.snapshot ?? null,
        };
      }
      return { status: 'unchanged' };
    },
    buildTranscriptDiff: async (snapshotSegments, currentSegments) => {
      const result = await transport.invoke<TranscriptDiffResult_Serialize>(
        TauriCommand.history.buildTranscriptDiff,
        {
          snapshotSegments: snapshotSegments.map(toTranscriptSegmentTransport),
          currentSegments: currentSegments.map(toTranscriptSegmentTransport),
        }
      );
      return {
        rows: result.rows.map(normalizeTranscriptDiffRow),
        changedCount: result.changedCount,
        addedCount: result.addedCount,
        removedCount: result.removedCount,
        modifiedCount: result.modifiedCount,
      };
    },
    splitTranscriptSegment: async (
      segment,
      leftText,
      rightText,
      newSegmentId,
      leftTranslation,
      rightTranslation
    ) => {
      const result = await transport.invoke<SplitTranscriptSegmentResult_Serialize>(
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
    },
    loadSummary: (historyId) => transport.invoke(TauriCommand.history.loadSummary, { historyId }),
    loadTranscript: async (historyId) => {
      const segments = await transport.invoke<TranscriptSegment_Serialize[] | null>(
        TauriCommand.history.loadTranscript,
        { historyId }
      );
      return segments ? segments.map(normalizeTranscriptSegment) : null;
    },
    listTranscriptSnapshots: (historyId) =>
      transport.invoke(TauriCommand.history.listTranscriptSnapshots, { historyId }),
    loadTranscriptSnapshot: async (historyId, snapshotId) => {
      const record = await transport.invoke<TranscriptSnapshotRecord_Serialize | null>(
        TauriCommand.history.loadTranscriptSnapshot,
        { historyId, snapshotId }
      );
      return record
        ? { ...record, segments: record.segments.map(normalizeTranscriptSegment) }
        : null;
    },
    openFolder: () => transport.invoke(TauriCommand.history.openFolder),
    previewAudioCleanup: (request) =>
      transport.invoke(TauriCommand.history.previewAudioCleanup, request),
    reassignProject: (currentProjectId, nextProjectId) =>
      transport.invoke(TauriCommand.history.reassignProject, { currentProjectId, nextProjectId }),
    restoreTranscriptDiffRows: async (rows, selectedRowIds) => {
      const result = await transport.invoke<TranscriptSegment_Serialize[]>(
        TauriCommand.history.restoreTranscriptDiffRows,
        {
          rows: rows.map(toTranscriptDiffRowTransport),
          selectedRowIds: Array.from(selectedRowIds),
        }
      );
      return result.map(normalizeTranscriptSegment);
    },
    resolveAudioPath: (historyId) =>
      transport.invoke(TauriCommand.history.resolveAudioPath, { historyId }),
    prepareAudio: () => transport.invoke(TauriCommand.history.prepareAudio),
    discardAudio: (token) => transport.invoke(TauriCommand.history.discardAudio, { token }),
    saveImportedFile: (request) => {
      const { projectId, initialSegments, ...rest } = request;
      const mappedInitial =
        initialSegments && initialSegments.length > 0
          ? { initialSegments: initialSegments.map(toTranscriptSegmentTransport) }
          : {};
      if (projectId !== undefined) {
        return transport.invoke(TauriCommand.history.saveImportedFileToProject, {
          ...rest,
          projectId: projectId ?? null,
          segments: rest.segments.map(toTranscriptSegmentTransport),
          ...mappedInitial,
        });
      }
      return transport.invoke(TauriCommand.history.saveImportedFile, {
        ...rest,
        projectId: null,
        segments: rest.segments.map(toTranscriptSegmentTransport),
        ...mappedInitial,
      });
    },
    saveImportedFileToProject: (request) => {
      const { initialSegments, ...rest } = request;
      return transport.invoke(TauriCommand.history.saveImportedFileToProject, {
        ...rest,
        segments: rest.segments.map(toTranscriptSegmentTransport),
        ...(initialSegments && initialSegments.length > 0
          ? { initialSegments: initialSegments.map(toTranscriptSegmentTransport) }
          : {}),
      });
    },
    saveRecording: (request) => {
      const { projectId, ...rest } = request;
      if (projectId !== undefined) {
        return transport.invoke(TauriCommand.history.saveRecordingToProject, {
          ...rest,
          projectId: projectId ?? null,
          segments: rest.segments.map(toTranscriptSegmentTransport),
        });
      }
      return transport.invoke(TauriCommand.history.saveRecording, {
        ...rest,
        projectId: null,
        segments: rest.segments.map(toTranscriptSegmentTransport),
      });
    },
    saveRecordingToProject: (request) =>
      transport.invoke(TauriCommand.history.saveRecordingToProject, {
        ...request,
        segments: request.segments.map(toTranscriptSegmentTransport),
      }),
    saveSummary: (historyId, summaryPayload) =>
      transport.invoke(TauriCommand.history.saveSummary, {
        historyId,
        summaryPayload: toHistorySummaryPayloadTransport(summaryPayload),
      }),
    updateItemMeta: (id, updates) =>
      transport.invoke(TauriCommand.history.updateItemMeta, { historyId: id, updates }),
    updateProjectAssignments: (ids, projectId) =>
      transport.invoke(TauriCommand.history.updateProjectAssignments, { ids, projectId }),
    updateTranscript: (historyId, segments) =>
      transport.invoke(TauriCommand.history.updateTranscript, {
        historyId,
        segments: segments.map(toTranscriptSegmentTransport),
      }),
    convertAudioSrc: (filePath) => (assetPort ? assetPort.convertAudioSrc(filePath) : filePath),
  };
}

export class HistoryService {
  private readonly ops: IHistoryOperations;

  constructor(input?: HistoryServiceInput) {
    if (!input) {
      const platform = getPlatform();
      this.ops = createOperationsFromTransport(platform.transport, platform.ports.assets);
    } else if ('transport' in input) {
      const assets =
        'assets' in input && input.assets
          ? input.assets
          : 'ports' in input && input.ports && 'assets' in input.ports
            ? input.ports.assets
            : undefined;
      this.ops = createOperationsFromTransport(input.transport, assets);
    } else if ('historyListItems' in input) {
      this.ops = createOperationsFromLegacyPorts(input as HistoryServiceLegacyPorts);
    } else {
      const platform = getPlatform();
      this.ops = createOperationsFromTransport(platform.transport, platform.ports.assets);
    }
  }

  async getItem(historyId: string): Promise<HistoryItem | null> {
    if (!this.ops.getItem) {
      return (await this.getAll()).find((item) => item.id === historyId) ?? null;
    }
    const item = await this.ops.getItem(historyId);
    return item ? normalizeHistoryItem(item as Partial<HistoryItemRecord>) : null;
  }

  async getAll(): Promise<HistoryItem[]> {
    const items = await this.ops.listItems();
    return Array.isArray(items)
      ? items.map((item) => normalizeHistoryItem(item as Partial<HistoryItemRecord>))
      : [];
  }

  async createLiveRecordingDraft(
    audioExtension: string,
    projectId: string | null = null,
    icon: string | null = 'system:mic',
    id?: string
  ): Promise<LiveRecordingDraftHandle> {
    const result = await this.ops.createLiveDraft(id ?? null, audioExtension, projectId, icon);

    return {
      item: normalizeHistoryItem(result?.item as Partial<HistoryItemRecord>),
      audioAbsolutePath: result?.audioAbsolutePath || '',
    };
  }

  async completeLiveRecordingDraft(
    historyId: string,
    segments: TranscriptSegment[],
    duration: number,
    initialSegments?: TranscriptSegment[] | null
  ): Promise<HistoryItem> {
    const item = await this.ops.completeLiveDraft(historyId, segments, duration, initialSegments);
    return normalizeHistoryItem(item as Partial<HistoryItemRecord>);
  }

  async discardLiveRecordingDraft(historyId: string): Promise<void> {
    await this.ops.purgeItems([historyId]);
  }

  async saveNativeRecording(
    absoluteWavPath: string,
    segments: TranscriptSegment[],
    duration: number,
    projectId: string | null = null
  ): Promise<HistoryItem | null> {
    logger.info('[History] Saving native recording...', {
      absoluteWavPath,
      segments: segments.length,
      duration,
    });
    if (!segments || segments.length === 0) {
      logger.info('[History] Empty transcript, skipping save.');
      return null;
    }
    const item = await this.ops.saveRecording({
      segments,
      duration,
      projectId,
      nativeAudioPath: absoluteWavPath,
      audioExtension: inferAudioExtensionFromPath(absoluteWavPath, 'wav'),
    });
    return normalizeHistoryItem(item as Partial<HistoryItemRecord>);
  }

  async saveNativeRecordingToProject(
    absoluteWavPath: string,
    segments: TranscriptSegment[],
    duration: number,
    projectId: string | null
  ): Promise<HistoryItem | null> {
    if (this.ops.saveRecordingToProject) {
      const res = await this.ops.saveRecordingToProject({
        segments,
        duration,
        projectId,
        nativeAudioPath: absoluteWavPath,
        audioExtension: inferAudioExtensionFromPath(absoluteWavPath, 'wav'),
      });
      return normalizeHistoryItem(res as Partial<HistoryItemRecord>);
    }
    return this.saveNativeRecording(absoluteWavPath, segments, duration, projectId);
  }

  async saveRecording(
    audioBlob: Blob,
    segments: TranscriptSegment[],
    duration: number,
    projectId: string | null = null
  ): Promise<HistoryItem | null> {
    logger.info('[History] Saving recording...', {
      blobSize: audioBlob.size,
      segments: segments.length,
      duration,
    });
    if (!segments || segments.length === 0) {
      logger.info('[History] Empty transcript, skipping save.');
      return null;
    }
    const audioBytes = Array.from(new Uint8Array(await audioBlob.arrayBuffer()));
    const item = await this.ops.saveRecording({
      segments,
      duration,
      projectId,
      audioBytes,
      audioExtension: inferAudioExtensionFromBlob(audioBlob),
    });
    return normalizeHistoryItem(item as Partial<HistoryItemRecord>);
  }

  async saveRecordingToProject(
    audioBlob: Blob,
    segments: TranscriptSegment[],
    duration: number,
    projectId: string | null
  ): Promise<HistoryItem | null> {
    return this.saveRecording(audioBlob, segments, duration, projectId);
  }

  async prepareAudio(): Promise<HistoryAudioJob> {
    if (!this.ops.prepareAudio) throw new Error('Managed history audio is unavailable');
    return this.ops.prepareAudio();
  }

  async discardAudio(token: string): Promise<void> {
    await this.ops.discardAudio?.(token);
  }

  async saveImportedFile(
    filePath: string,
    segments: TranscriptSegment[],
    duration: number = 0,
    convertedFilePath?: string,
    projectId: string | null = null,
    id?: string,
    audio?: HistoryImportedAudio,
    initialSegments?: TranscriptSegment[] | null
  ): Promise<HistoryItem | null> {
    logger.info('[History] Saving imported file...', { filePath, segments: segments.length });
    if (!segments || segments.length === 0) {
      logger.info('[History] Empty transcript, skipping save.');
      return null;
    }
    const item = await this.ops.saveImportedFile({
      audio,
      sourcePath: filePath,
      segments,
      ...(initialSegments && initialSegments.length > 0 ? { initialSegments } : {}),
      duration,
      projectId,
      convertedSourcePath: convertedFilePath,
      id: id ?? null,
    });
    return normalizeHistoryItem(item as Partial<HistoryItemRecord>);
  }

  async saveImportedFileToProject(
    filePath: string,
    segments: TranscriptSegment[],
    duration: number,
    convertedFilePath: string | undefined,
    projectId: string | null,
    id?: string,
    audio?: HistoryImportedAudio,
    initialSegments?: TranscriptSegment[] | null
  ): Promise<HistoryItem | null> {
    if (!segments || segments.length === 0) {
      logger.info('[History] Empty transcript, skipping project import save.');
      return null;
    }
    if (this.ops.saveImportedFileToProject) {
      const res = await this.ops.saveImportedFileToProject({
        id,
        audio,
        sourcePath: filePath,
        segments,
        ...(initialSegments && initialSegments.length > 0 ? { initialSegments } : {}),
        duration,
        projectId,
        convertedSourcePath: convertedFilePath,
      });
      return normalizeHistoryItem(res as Partial<HistoryItemRecord>);
    }
    return this.saveImportedFile(
      filePath,
      segments,
      duration,
      convertedFilePath,
      projectId,
      id,
      audio,
      initialSegments
    );
  }

  async deleteRecording(id: string): Promise<void> {
    await this.ops.deleteItems([id]);
  }

  async deleteRecordings(ids: string[]): Promise<void> {
    try {
      await this.ops.deleteItems(ids);
    } catch (error) {
      logger.error('Failed to delete recordings:', error);
      throw error;
    }
  }

  async trashRecordings(ids: string[]): Promise<void> {
    if (ids.length > 0) {
      await this.ops.trashItems(ids);
    }
  }

  async restoreRecordings(ids: string[]): Promise<void> {
    if (ids.length > 0) {
      await this.ops.restoreItems(ids);
    }
  }

  async purgeRecordings(ids: string[]): Promise<void> {
    if (ids.length > 0) {
      await this.ops.purgeItems(ids);
    }
  }

  async loadTranscript(historyId: string): Promise<TranscriptSegment[] | null> {
    return await this.ops.loadTranscript(historyId);
  }

  async updateTranscript(historyId: string, segments: TranscriptSegment[]): Promise<HistoryItem> {
    try {
      const item = await this.ops.updateTranscript(historyId, segments);
      return normalizeHistoryItem(item as Partial<HistoryItemRecord>);
    } catch (error) {
      logger.error('[History] Failed to update transcript:', error);
      throw error;
    }
  }

  async commitTranscriptEdit(
    historyId: string,
    editSessionId: string,
    baseSegments: TranscriptSegment[],
    editedSegments: TranscriptSegment[],
    reason?: TranscriptSnapshotReason,
    snapshotLabel?: string | null
  ): Promise<TranscriptEditCommitResult> {
    return snapshotLabel !== undefined
      ? await this.ops.commitTranscriptEdit(
          historyId,
          editSessionId,
          baseSegments,
          editedSegments,
          reason,
          snapshotLabel
        )
      : await this.ops.commitTranscriptEdit(
          historyId,
          editSessionId,
          baseSegments,
          editedSegments,
          reason
        );
  }

  async createTranscriptSnapshot(
    historyId: string,
    reason: TranscriptSnapshotReason,
    segments: TranscriptSegment[],
    options?: TranscriptSnapshotCreateOptions
  ): Promise<TranscriptSnapshotMetadata> {
    return options !== undefined
      ? this.ops.createTranscriptSnapshot(historyId, reason, segments, options)
      : this.ops.createTranscriptSnapshot(historyId, reason, segments);
  }

  async updateTranscriptSnapshotMeta(
    historyId: string,
    snapshotId: string,
    patch: TranscriptSnapshotMetaPatch
  ): Promise<TranscriptSnapshotMetadata> {
    if (!this.ops.updateTranscriptSnapshotMeta) {
      throw new Error('Updating transcript snapshot metadata is unavailable.');
    }
    return this.ops.updateTranscriptSnapshotMeta(historyId, snapshotId, patch);
  }

  async deleteTranscriptSnapshot(historyId: string, snapshotId: string): Promise<void> {
    if (!this.ops.deleteTranscriptSnapshot) {
      throw new Error('Deleting transcript snapshots is unavailable.');
    }
    return this.ops.deleteTranscriptSnapshot(historyId, snapshotId);
  }

  async listTranscriptSnapshots(historyId: string): Promise<TranscriptSnapshotMetadata[]> {
    return this.ops.listTranscriptSnapshots(historyId);
  }

  async loadTranscriptSnapshot(
    historyId: string,
    snapshotId: string
  ): Promise<TranscriptSnapshotRecord | null> {
    return this.ops.loadTranscriptSnapshot(historyId, snapshotId);
  }

  async buildTranscriptDiff(
    snapshotSegments: TranscriptSegment[],
    currentSegments: TranscriptSegment[]
  ): Promise<TranscriptDiffResult> {
    return this.ops.buildTranscriptDiff(snapshotSegments, currentSegments);
  }

  async restoreTranscriptDiffRows(
    rows: TranscriptDiffRow[],
    selectedRowIds: Iterable<string>
  ): Promise<TranscriptSegment[]> {
    return this.ops.restoreTranscriptDiffRows(rows, selectedRowIds);
  }

  async splitTranscriptSegment(
    segment: TranscriptSegment,
    leftText: string,
    rightText: string,
    newSegmentId: string,
    leftTranslation?: string | null,
    rightTranslation?: string | null
  ): Promise<{ segmentLeft: TranscriptSegment; segmentRight: TranscriptSegment } | null> {
    if (!this.ops.splitTranscriptSegment) {
      return null;
    }
    return this.ops.splitTranscriptSegment(
      segment,
      leftText,
      rightText,
      newSegmentId,
      leftTranslation,
      rightTranslation
    );
  }

  async updateItemMeta(id: string, updates: HistoryItemMetaUpdate): Promise<void> {
    await this.ops.updateItemMeta(id, updates);
  }

  async updateProjectAssignments(ids: string[], projectId: string | null): Promise<void> {
    if (ids.length === 0) {
      return;
    }
    await this.ops.updateProjectAssignments(ids, projectId);
  }

  async updateProjectAssignmentsByCurrentProject(
    currentProjectId: string,
    nextProjectId: string | null
  ): Promise<void> {
    await this.ops.reassignProject(currentProjectId, nextProjectId);
  }

  async loadSummary(historyId: string): Promise<HistorySummaryPayload | null> {
    return await this.ops.loadSummary(historyId);
  }

  async saveSummary(historyId: string, summaryPayload: HistorySummaryPayload): Promise<void> {
    try {
      await this.ops.saveSummary(historyId, summaryPayload);
    } catch (error) {
      logger.error('[History] Failed to save summary sidecar:', error);
      throw error;
    }
  }

  async deleteSummary(historyId: string): Promise<void> {
    await this.ops.deleteSummary(historyId);
  }

  async getAudioAbsolutePath(historyId: string): Promise<string | null> {
    return await this.ops.resolveAudioPath(historyId);
  }

  async getAudioUrl(historyId: string): Promise<string | null> {
    const fullPath = await this.getAudioAbsolutePath(historyId);
    return fullPath ? this.ops.convertAudioSrc(fullPath) : null;
  }

  async previewAudioCleanup(
    retentionDays: number | null,
    excludeHistoryId: string | null = null,
    excludeHistoryIds?: string[] | null
  ): Promise<HistoryAudioCleanupReport> {
    const normalizedIds =
      excludeHistoryIds && excludeHistoryIds.length > 0
        ? Array.from(
            new Set(
              [excludeHistoryId, ...excludeHistoryIds].filter((id): id is string => Boolean(id))
            )
          )
        : null;
    return this.ops.previewAudioCleanup({
      retentionDays,
      excludeHistoryId,
      ...(normalizedIds && normalizedIds.length > 0 ? { excludeHistoryIds: normalizedIds } : {}),
    });
  }

  async cleanupAudio(
    retentionDays: number | null,
    excludeHistoryId: string | null = null,
    excludeHistoryIds?: string[] | null
  ): Promise<HistoryAudioCleanupReport> {
    const normalizedIds =
      excludeHistoryIds && excludeHistoryIds.length > 0
        ? Array.from(
            new Set(
              [excludeHistoryId, ...excludeHistoryIds].filter((id): id is string => Boolean(id))
            )
          )
        : null;
    return this.ops.cleanupAudio({
      retentionDays,
      excludeHistoryId,
      ...(normalizedIds && normalizedIds.length > 0 ? { excludeHistoryIds: normalizedIds } : {}),
    });
  }

  async openHistoryFolder(): Promise<void> {
    await this.ops.openFolder();
  }
}

export function isHistoryItemRetranscribable(
  item: Pick<HistoryItem, 'status' | 'deletedAt' | 'audioPath' | 'audioStatus'> | null | undefined
): boolean {
  if (!item) {
    return false;
  }
  if (isHistoryItemDraft(item)) {
    return false;
  }
  if (item.deletedAt != null) {
    return false;
  }
  if (!item.audioPath?.trim()) {
    return false;
  }
  return item.audioStatus !== 'missing' && item.audioStatus !== 'removed';
}

export function createHistoryService(input?: HistoryServiceInput): HistoryService {
  return new HistoryService(input);
}

export const historyService = createHistoryService();
