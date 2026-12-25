import type {
  TranscriptDiffChangedField,
  TranscriptDiffStatus,
  TranscriptInlineDiffKind,
  TranscriptInlineDiffSpan,
  TranscriptSnapshotMetadata,
  TranscriptSnapshotReason,
} from '../bindings';
import type { TranscriptSegment } from './transcript';

export type {
  TranscriptDiffChangedField,
  TranscriptDiffStatus,
  TranscriptInlineDiffKind,
  TranscriptInlineDiffSpan,
  TranscriptSnapshotMetadata,
  TranscriptSnapshotReason,
};

export interface TranscriptSnapshotCreateOptions {
  label?: string | null;
  pinned?: boolean;
  allowDuplicate?: boolean;
}

export interface TranscriptSnapshotMetaPatch {
  label?: string | null;
  pinned?: boolean;
}

export interface TranscriptSnapshotRecord {
  metadata: TranscriptSnapshotMetadata;
  segments: TranscriptSegment[];
}

export interface TranscriptDiffRow {
  id: string;
  status: TranscriptDiffStatus;
  snapshotSegment?: TranscriptSegment;
  currentSegment?: TranscriptSegment;
  snapshotIndex: number | null;
  currentIndex: number | null;
  changedFields?: TranscriptDiffChangedField[];
  textDiff?: TranscriptInlineDiffSpan[];
  translationDiff?: TranscriptInlineDiffSpan[];
}

export interface TranscriptDiffResult {
  rows: TranscriptDiffRow[];
  changedCount: number;
  addedCount?: number;
  removedCount?: number;
  modifiedCount?: number;
}
