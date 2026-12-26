import { useCallback, useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { v4 as uuidv4 } from 'uuid';
import {
  createTaskTarget,
  resolveLatestSegmentsForTarget,
  runWithDocumentLock,
} from '../services/task/taskTarget';
import { transcriptAutoSaveRuntime } from '../services/transcriptAutoSaveRuntime';
import { transcriptSnapshotService } from '../services/transcriptSnapshotService';
import { getAutoSaveLifecycleHooks } from '../stores/autoSaveHooks';
import { useDialogStore } from '../stores/dialogStore';
import { useHistoryStore } from '../stores/historyStore';
import { setSegmentsForHistory } from '../stores/transcriptCoordinator';
import { useTranscriptSessionStore } from '../stores/transcriptSessionStore';
import { useTranscriptStore } from '../stores/transcriptStore';
import type { TranscriptSegment } from '../types/transcript';
import type {
  TranscriptDiffRow,
  TranscriptSnapshotMetadata,
  TranscriptSnapshotRecord,
} from '../types/transcriptSnapshot';

interface UseVersionPanelProps {
  isOpen: boolean;
  historyId: string | null;
  sessionId?: string | null;
}

export function useVersionPanel({ isOpen, historyId, sessionId }: UseVersionPanelProps) {
  const { t } = useTranslation();
  const confirm = useDialogStore((state) => state.confirm);
  const showError = useDialogStore((state) => state.showError);
  const commitSystemTranscriptUpdate = useHistoryStore(
    (state) => state.commitSystemTranscriptUpdate
  );
  const commitTranscriptEdit = useHistoryStore((state) => state.commitTranscriptEdit);
  const boundSessionSegments = useTranscriptStore((state) =>
    sessionId ? state.sessions[sessionId]?.segments : undefined
  );
  const activeSessionSegments = useTranscriptSessionStore((state) => state.segments);
  const currentSegments = boundSessionSegments ?? activeSessionSegments;

  const [snapshots, setSnapshots] = useState<TranscriptSnapshotMetadata[]>([]);
  const [selectedSnapshotId, setSelectedSnapshotId] = useState<string | null>(null);
  const [selectedRecord, setSelectedRecord] = useState<TranscriptSnapshotRecord | null>(null);
  const [diffRows, setDiffRows] = useState<TranscriptDiffRow[]>([]);
  const [changedCount, setChangedCount] = useState(0);
  const [addedCount, setAddedCount] = useState(0);
  const [removedCount, setRemovedCount] = useState(0);
  const [modifiedCount, setModifiedCount] = useState(0);
  const [selectedRowIds, setSelectedRowIds] = useState<Set<string>>(new Set());
  const [isLoading, setIsLoading] = useState(false);
  const [isDiffLoading, setIsDiffLoading] = useState(false);
  const [isBusy, setIsBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);

  const loadSnapshots = useCallback(
    async (preferredSnapshotId?: string | null) => {
      if (!historyId) {
        setSnapshots([]);
        setSelectedSnapshotId(null);
        setSelectedRowIds(new Set());
        return;
      }

      setIsLoading(true);
      setError(null);
      try {
        if (transcriptAutoSaveRuntime.hasPendingWork(historyId)) {
          await transcriptAutoSaveRuntime.flushPending(historyId).catch(() => {});
        }
        const nextSnapshots = await transcriptSnapshotService.listSnapshots(historyId);
        setSnapshots(nextSnapshots);
        const nextSelectedId =
          preferredSnapshotId &&
          nextSnapshots.some((snapshot) => snapshot.id === preferredSnapshotId)
            ? preferredSnapshotId
            : nextSnapshots[0]?.id || null;
        setSelectedSnapshotId(nextSelectedId);
        setSelectedRowIds(new Set());
      } catch {
        setError(t('versions.error_load'));
        setSnapshots([]);
        setSelectedSnapshotId(null);
        setSelectedRowIds(new Set());
      } finally {
        setIsLoading(false);
      }
    },
    [historyId, t]
  );

  useEffect(() => {
    if (!isOpen) {
      setStatusMessage(null);
      return;
    }

    setStatusMessage(null);
    let cancelled = false;
    queueMicrotask(() => {
      if (!cancelled) {
        void loadSnapshots();
      }
    });

    return () => {
      cancelled = true;
    };
  }, [isOpen, loadSnapshots]);

  useEffect(() => {
    let cancelled = false;

    queueMicrotask(() => {
      if (cancelled) {
        return;
      }

      if (!isOpen || !historyId || !selectedSnapshotId) {
        setSelectedRecord(null);
        return;
      }

      setError(null);
      setSelectedRecord(null);

      void transcriptSnapshotService
        .loadSnapshot(historyId, selectedSnapshotId)
        .then((record) => {
          if (!cancelled) {
            setSelectedRecord(record);
          }
        })
        .catch(() => {
          if (!cancelled) {
            setError(t('versions.error_load_snapshot'));
          }
        });
    });

    return () => {
      cancelled = true;
    };
  }, [historyId, isOpen, selectedSnapshotId, t]);

  useEffect(() => {
    let cancelled = false;

    queueMicrotask(() => {
      if (cancelled) {
        return;
      }

      if (!isOpen || !selectedRecord) {
        setDiffRows([]);
        setChangedCount(0);
        setAddedCount(0);
        setRemovedCount(0);
        setModifiedCount(0);
        setIsDiffLoading(false);
        return;
      }

      setIsDiffLoading(true);
      setError(null);
      void transcriptSnapshotService
        .buildDiff(selectedRecord.segments, currentSegments)
        .then((result) => {
          if (cancelled) {
            return;
          }

          setDiffRows(result.rows);
          setChangedCount(result.changedCount);
          const derivedAdded =
            result.addedCount ?? result.rows.filter((row) => row.status === 'added').length;
          const derivedRemoved =
            result.removedCount ?? result.rows.filter((row) => row.status === 'removed').length;
          const derivedModified =
            result.modifiedCount ?? result.rows.filter((row) => row.status === 'modified').length;
          setAddedCount(derivedAdded);
          setRemovedCount(derivedRemoved);
          setModifiedCount(derivedModified);
          setSelectedRowIds((current) => {
            const changedRowIds = new Set(
              result.rows.filter((row) => row.status !== 'unchanged').map((row) => row.id)
            );
            const next = new Set(Array.from(current).filter((rowId) => changedRowIds.has(rowId)));
            return next.size === current.size ? current : next;
          });
        })
        .catch(() => {
          if (cancelled) {
            return;
          }

          setDiffRows([]);
          setChangedCount(0);
          setAddedCount(0);
          setRemovedCount(0);
          setModifiedCount(0);
          setError(t('versions.error_load_snapshot'));
        })
        .finally(() => {
          if (!cancelled) {
            setIsDiffLoading(false);
          }
        });
    });

    return () => {
      cancelled = true;
    };
  }, [currentSegments, isOpen, selectedRecord, t]);

  const changedRows = useMemo(
    () => diffRows.filter((row) => row.status !== 'unchanged'),
    [diffRows]
  );

  const toggleRow = useCallback((rowId: string) => {
    setSelectedRowIds((current) => {
      const next = new Set(current);
      if (next.has(rowId)) {
        next.delete(rowId);
      } else {
        next.add(rowId);
      }
      return next;
    });
  }, []);

  const handleToggleAll = useCallback(() => {
    setSelectedRowIds((current) =>
      current.size === changedRows.length ? new Set() : new Set(changedRows.map((row) => row.id))
    );
  }, [changedRows]);

  const commitRestoredSegmentsAtomically = useCallback(
    async (baseSegments: TranscriptSegment[], nextSegments: TranscriptSegment[]) => {
      if (!historyId) {
        return;
      }

      const notifyCommitted = (segments: TranscriptSegment[]) => {
        setSegmentsForHistory(historyId, segments);
        getAutoSaveLifecycleHooks()?.rebaseline(historyId, segments);
        const listeners = useHistoryStore.getState().transcriptUpdateListeners;
        if (listeners) {
          for (const listener of listeners) {
            listener(historyId, segments);
          }
        }
      };

      if (typeof commitTranscriptEdit === 'function') {
        const result = await commitTranscriptEdit(
          historyId,
          uuidv4(),
          baseSegments,
          nextSegments,
          'restore'
        );
        if (result?.status === 'committed') {
          notifyCommitted(nextSegments);
          return;
        }
        if (result?.status === 'unchanged') {
          return;
        }
        if (result?.status === 'conflict') {
          const retryResult = await commitTranscriptEdit(
            historyId,
            uuidv4(),
            result.currentSegments,
            nextSegments,
            'restore'
          );
          if (retryResult?.status === 'committed') {
            notifyCommitted(nextSegments);
            return;
          }
          if (retryResult?.status === 'unchanged') {
            return;
          }
          await commitSystemTranscriptUpdate(historyId, nextSegments);
          return;
        }
      }

      await commitSystemTranscriptUpdate(historyId, nextSegments);
    },
    [commitSystemTranscriptUpdate, commitTranscriptEdit, historyId]
  );

  const restoreRows = useCallback(
    async (rowIds: Iterable<string>, confirmMessage: string, confirmTitle: string) => {
      if (!historyId || !selectedRecord) {
        return false;
      }
      const targetRowIds = new Set(rowIds);
      if (targetRowIds.size === 0) {
        return false;
      }

      const confirmed = await confirm(confirmMessage, {
        title: confirmTitle,
        confirmLabel: confirmTitle,
        variant: 'warning',
      });
      if (!confirmed) {
        return false;
      }

      setIsBusy(true);
      setError(null);
      try {
        const target = createTaskTarget({ sessionId: sessionId ?? null, historyId });
        await runWithDocumentLock(target, { taskType: 'versionRestore' }, async () => {
          const latestSegments = await resolveLatestSegmentsForTarget(target, currentSegments);
          const latestDiff = await transcriptSnapshotService.buildDiff(
            selectedRecord.segments,
            latestSegments
          );
          const restoredSegments = await transcriptSnapshotService.restoreDiffRows(
            latestDiff.rows,
            targetRowIds
          );
          await commitRestoredSegmentsAtomically(latestSegments, restoredSegments);
        });
        await loadSnapshots(selectedSnapshotId);
        return true;
      } catch (restoreError) {
        await showError({
          code: 'versions.restore_selected_failed',
          messageKey: 'versions.error_restore_selected',
          cause: restoreError,
        });
        return false;
      } finally {
        setIsBusy(false);
      }
    },
    [
      commitRestoredSegmentsAtomically,
      confirm,
      currentSegments,
      historyId,
      loadSnapshots,
      selectedRecord,
      selectedSnapshotId,
      sessionId,
      showError,
    ]
  );

  const handleRestoreSelected = useCallback(async (): Promise<boolean> => {
    return restoreRows(
      selectedRowIds,
      t('versions.restore_selected_confirm', { count: selectedRowIds.size }),
      t('versions.restore_selected')
    );
  }, [restoreRows, selectedRowIds, t]);

  const handleRestoreSingleRow = useCallback(
    async (rowId: string): Promise<boolean> => {
      const ok = await restoreRows(
        [rowId],
        t('versions.restore_single_confirm'),
        t('versions.restore_single')
      );
      if (ok) {
        setStatusMessage(t('versions.status_row_restored'));
      }
      return ok;
    },
    [restoreRows, t]
  );

  const handleRestoreAll = useCallback(async (): Promise<boolean> => {
    if (!historyId || !selectedRecord) {
      return false;
    }

    const confirmed = await confirm(t('versions.restore_all_confirm'), {
      title: t('versions.restore_all'),
      confirmLabel: t('versions.restore_all'),
      variant: 'warning',
    });
    if (!confirmed) {
      return false;
    }

    setIsBusy(true);
    setError(null);
    try {
      const target = createTaskTarget({ sessionId: sessionId ?? null, historyId });
      await runWithDocumentLock(target, { taskType: 'versionRestore' }, async () => {
        const latestSegments = await resolveLatestSegmentsForTarget(target, currentSegments);
        await commitRestoredSegmentsAtomically(latestSegments, selectedRecord.segments);
      });
      await loadSnapshots();
      return true;
    } catch (restoreError) {
      await showError({
        code: 'versions.restore_all_failed',
        messageKey: 'versions.error_restore_all',
        cause: restoreError,
      });
      return false;
    } finally {
      setIsBusy(false);
    }
  }, [
    commitRestoredSegmentsAtomically,
    confirm,
    currentSegments,
    historyId,
    loadSnapshots,
    selectedRecord,
    sessionId,
    showError,
    t,
  ]);

  const handleCreateCheckpoint = useCallback(
    async (label?: string, pinned = false): Promise<boolean> => {
      if (!historyId || currentSegments.length === 0) {
        return false;
      }

      setIsBusy(true);
      setError(null);
      try {
        if (transcriptAutoSaveRuntime.hasPendingWork(historyId)) {
          await transcriptAutoSaveRuntime.flushPending(historyId).catch(() => {});
        }
        const created = await transcriptSnapshotService.createManualCheckpoint(
          historyId,
          currentSegments,
          { label: label?.trim() || null, pinned }
        );
        await loadSnapshots(created?.id ?? selectedSnapshotId);
        setStatusMessage(t('versions.status_checkpoint_saved'));
        return Boolean(created);
      } catch {
        setError(t('versions.error_create_checkpoint'));
        return false;
      } finally {
        setIsBusy(false);
      }
    },
    [currentSegments, historyId, loadSnapshots, selectedSnapshotId, t]
  );

  const handleTogglePin = useCallback(
    async (snapshot: TranscriptSnapshotMetadata): Promise<void> => {
      if (!historyId || snapshot.reason === 'initial') {
        return;
      }

      setIsBusy(true);
      setError(null);
      try {
        await transcriptSnapshotService.updateSnapshotMeta(historyId, snapshot.id, {
          pinned: !snapshot.pinned,
        });
        await loadSnapshots(selectedSnapshotId);
        setStatusMessage(
          snapshot.pinned ? t('versions.status_unpinned') : t('versions.status_pinned')
        );
      } catch {
        setError(t('versions.error_update_meta'));
      } finally {
        setIsBusy(false);
      }
    },
    [historyId, loadSnapshots, selectedSnapshotId, t]
  );

  const handleUpdateLabel = useCallback(
    async (snapshotId: string, label: string | null): Promise<boolean> => {
      if (!historyId) {
        return false;
      }

      setIsBusy(true);
      setError(null);
      try {
        await transcriptSnapshotService.updateSnapshotMeta(historyId, snapshotId, {
          label: label?.trim() ? label.trim() : null,
        });
        await loadSnapshots(selectedSnapshotId);
        setStatusMessage(t('versions.status_label_saved'));
        return true;
      } catch {
        setError(t('versions.error_update_meta'));
        return false;
      } finally {
        setIsBusy(false);
      }
    },
    [historyId, loadSnapshots, selectedSnapshotId, t]
  );

  const handleDeleteSnapshot = useCallback(
    async (snapshot: TranscriptSnapshotMetadata): Promise<void> => {
      if (!historyId || snapshot.reason === 'initial') {
        return;
      }

      const confirmed = await confirm(t('versions.delete_confirm'), {
        title: t('versions.delete_snapshot'),
        confirmLabel: t('versions.delete_snapshot'),
        variant: 'warning',
      });
      if (!confirmed) {
        return;
      }

      setIsBusy(true);
      setError(null);
      try {
        await transcriptSnapshotService.deleteSnapshot(historyId, snapshot.id);
        const remaining = snapshots.filter((item) => item.id !== snapshot.id);
        const nextPreferred =
          selectedSnapshotId === snapshot.id ? (remaining[0]?.id ?? null) : selectedSnapshotId;
        await loadSnapshots(nextPreferred);
        setStatusMessage(t('versions.status_deleted'));
      } catch {
        setError(t('versions.error_delete_snapshot'));
      } finally {
        setIsBusy(false);
      }
    },
    [confirm, historyId, loadSnapshots, selectedSnapshotId, snapshots, t]
  );

  return {
    snapshots,
    selectedSnapshotId,
    setSelectedSnapshotId,
    selectedRecord,
    diffRows,
    changedCount,
    addedCount,
    removedCount,
    modifiedCount,
    changedRows,
    selectedRowIds,
    setSelectedRowIds,
    isLoading,
    isDiffLoading,
    isBusy,
    error,
    statusMessage,
    toggleRow,
    handleToggleAll,
    handleRestoreSelected,
    handleRestoreSingleRow,
    handleRestoreAll,
    handleCreateCheckpoint,
    handleTogglePin,
    handleUpdateLabel,
    handleDeleteSnapshot,
  };
}
