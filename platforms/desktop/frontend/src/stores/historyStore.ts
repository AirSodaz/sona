import { create } from 'zustand';
import { historyService, type TranscriptEditCommitResult } from '../services/historyService';
import type { HistoryAudioStatus, HistoryItem, HistoryItemMetaUpdate } from '../types/history';
import type { TranscriptSegment } from '../types/transcript';
import type { TranscriptSnapshotReason } from '../types/transcriptSnapshot';
import { extractErrorMessage } from '../utils/errorUtils';
import { logger } from '../utils/logger';
import { getAutoSaveLifecycleHooks } from './autoSaveHooks';
import {
  evictTranscriptSessionsByHistoryIds,
  setSegmentsForHistory,
} from './transcriptCoordinator';
import { useTranscriptSessionStore } from './transcriptSessionStore';
import { useTranscriptSidecarStore } from './transcriptSidecarStore';
import { useTranscriptStore } from './transcriptStore';

export type HistoryTranscriptUpdateListener = (id: string, segments: TranscriptSegment[]) => void;

export function addHistoryTranscriptUpdateListener(
  listener: HistoryTranscriptUpdateListener
): () => void {
  return useHistoryStore.getState().addTranscriptUpdateListener(listener);
}

export interface HistoryState {
  items: HistoryItem[];
  isLoading: boolean;
  error: string | null;
  transcriptUpdateListeners: Set<HistoryTranscriptUpdateListener>;
  addTranscriptUpdateListener: (listener: HistoryTranscriptUpdateListener) => () => void;

  // Actions
  loadItems: () => Promise<void>;
  addItem: (item: HistoryItem) => void;
  upsertItem: (item: HistoryItem) => void;
  deleteItem: (id: string) => Promise<void>;
  deleteItems: (ids: string[]) => Promise<void>;
  refresh: () => Promise<void>;
  /**
   * Updates a saved transcript and synchronizes derived metadata back into the in-memory history list.
   *
   * @param id The history item ID.
   * @param segments The latest transcript segments.
   * @return A promise that resolves when the update is complete.
   */
  updateTranscript: (id: string, segments: TranscriptSegment[]) => Promise<void>;
  /** Publish an already persisted transcript to sessions, auto-save and listeners. */
  publishSystemTranscript: (id: string, segments: TranscriptSegment[]) => void;
  /**
   * Single canonical system writeback entry: persists segments to disk, updates history item metadata,
   * updates all resident transcript sessions linked to `historyId`, and rebaselines auto-save.
   */
  commitSystemTranscriptUpdate: (id: string, segments: TranscriptSegment[]) => Promise<HistoryItem>;
  commitTranscriptEdit: (
    id: string,
    editSessionId: string,
    baseSegments: TranscriptSegment[],
    editedSegments: TranscriptSegment[],
    reason?: TranscriptSnapshotReason,
    snapshotLabel?: string | null
  ) => Promise<TranscriptEditCommitResult>;
  setItemAudioStatus: (id: string, audioStatus: HistoryAudioStatus) => void;
  /**
   * Updates metadata fields for a specific history item in the in-memory list and on disk.
   *
   * @param id The history item ID.
   * @param updates Partial fields to merge into the item.
   * @return A promise that resolves when the update is complete.
   */
  updateItemMeta: (id: string, updates: HistoryItemMetaUpdate) => Promise<void>;
}

export const useHistoryStore = create<HistoryState>((set, get) => ({
  items: [],
  isLoading: false,
  error: null,

  transcriptUpdateListeners: new Set(),
  addTranscriptUpdateListener: (listener) => {
    set((state) => {
      const next = new Set(state.transcriptUpdateListeners);
      next.add(listener);
      return { transcriptUpdateListeners: next };
    });
    return () => {
      set((state) => {
        const next = new Set(state.transcriptUpdateListeners);
        next.delete(listener);
        return { transcriptUpdateListeners: next };
      });
    };
  },
  loadItems: async () => {
    set({ isLoading: true, error: null });
    try {
      const items = await historyService.getAll();
      set({ items: items || [] }); // Ensure array
    } catch (error) {
      const errorMessage = extractErrorMessage(error);
      logger.error('Failed to load history items:', error);
      set({ error: errorMessage || 'Failed to load history' });
    } finally {
      set({ isLoading: false });
    }
  },

  addItem: (item) => {
    set((state) => ({
      items: [item, ...state.items.filter((existing) => existing.id !== item.id)],
    }));
  },

  upsertItem: (item) => {
    set((state) => {
      const existingIndex = state.items.findIndex((existing) => existing.id === item.id);
      if (existingIndex === -1) {
        return {
          items: [item, ...state.items],
        };
      }

      const nextItems = [...state.items];
      nextItems[existingIndex] = item;
      return {
        items: nextItems,
      };
    });
  },

  deleteItem: async (id) => {
    // Optimistic update
    const originalItems = get().items;
    set((state) => ({
      items: state.items.filter((i) => i.id !== id),
    }));

    try {
      getAutoSaveLifecycleHooks()?.cancelPending([id]);
      await historyService.deleteRecording(id);
      getAutoSaveLifecycleHooks()?.cancelPending([id]);
      useTranscriptSidecarStore.getState().clearSummaryState(id);

      // Evict matching active or background transcript sessions
      evictTranscriptSessionsByHistoryIds([id]);
    } catch (error) {
      logger.error('Failed to delete history item:', error);
      // Revert
      set({ items: originalItems, error: 'Failed to delete item' });
    }
  },

  deleteItems: async (ids) => {
    const originalItems = get().items;
    set((state) => ({
      items: state.items.filter((i) => !ids.includes(i.id)),
    }));

    try {
      getAutoSaveLifecycleHooks()?.cancelPending(ids);
      await historyService.deleteRecordings(ids);
      getAutoSaveLifecycleHooks()?.cancelPending(ids);
      ids.forEach((id) => {
        useTranscriptSidecarStore.getState().clearSummaryState(id);
      });

      // Evict matching active or background transcript sessions
      evictTranscriptSessionsByHistoryIds(ids);
    } catch (error) {
      logger.error('Failed to delete history items:', error);
      set({ items: originalItems, error: 'Failed to delete items' });
    }
  },

  refresh: async () => {
    await get().loadItems();
  },

  updateTranscript: async (id, segments) => {
    try {
      const updatedItem = await historyService.updateTranscript(id, segments);

      set((state) => ({
        items: state.items.map((item) => (item.id === id ? { ...item, ...updatedItem } : item)),
      }));
      const hasOpenSession =
        useTranscriptSessionStore.getState().sourceHistoryId === id ||
        Object.values(useTranscriptStore.getState().sessions).some(
          (session) => session.sourceHistoryId === id
        );
      if (hasOpenSession) {
        for (const listener of get().transcriptUpdateListeners) {
          listener(id, segments);
        }
      }
    } catch (error) {
      const errorMessage = extractErrorMessage(error);
      logger.error('Failed to update history transcript:', error);
      set({ error: errorMessage || 'Failed to update history transcript' });
      throw error;
    }
  },

  publishSystemTranscript: (id, segments) => {
    setSegmentsForHistory(id, segments);
    getAutoSaveLifecycleHooks()?.rebaseline(id, segments);
    for (const listener of get().transcriptUpdateListeners) {
      listener(id, segments);
    }
  },

  commitSystemTranscriptUpdate: async (id, segments) => {
    try {
      const updatedItem = await historyService.updateTranscript(id, segments);
      set((state) => ({
        items: state.items.map((item) => (item.id === id ? { ...item, ...updatedItem } : item)),
      }));
      get().publishSystemTranscript(id, segments);
      return updatedItem;
    } catch (error) {
      const errorMessage = extractErrorMessage(error);
      logger.error('Failed to commit system transcript update:', error);
      set({ error: errorMessage || 'Failed to commit system transcript update' });
      throw error;
    }
  },

  commitTranscriptEdit: async (
    id,
    editSessionId,
    baseSegments,
    editedSegments,
    reason,
    snapshotLabel
  ) => {
    try {
      const result =
        snapshotLabel !== undefined
          ? await historyService.commitTranscriptEdit(
              id,
              editSessionId,
              baseSegments,
              editedSegments,
              reason,
              snapshotLabel
            )
          : reason !== undefined
            ? await historyService.commitTranscriptEdit(
                id,
                editSessionId,
                baseSegments,
                editedSegments,
                reason
              )
            : await historyService.commitTranscriptEdit(
                id,
                editSessionId,
                baseSegments,
                editedSegments
              );
      if (result?.status === 'committed') {
        set((state) => ({
          items: state.items.map((item) => (item.id === id ? { ...item, ...result.item } : item)),
        }));
      }
      return result;
    } catch (error) {
      const errorMessage = extractErrorMessage(error);
      logger.error('Failed to commit history transcript edit:', error);
      set({ error: errorMessage || 'Failed to commit history transcript edit' });
      throw error;
    }
  },

  setItemAudioStatus: (id, audioStatus) => {
    set((state) => ({
      items: state.items.map((item) => (item.id === id ? { ...item, audioStatus } : item)),
    }));
  },

  updateItemMeta: async (id, updates) => {
    const originalItems = get().items;

    // Optimistic update
    set((state) => ({
      items: state.items.map((item) => {
        if (item.id !== id) return item;
        const { icon, ...rest } = updates;
        return {
          ...item,
          ...rest,
          ...(icon !== undefined ? { icon: icon ?? undefined } : {}),
        };
      }),
    }));

    try {
      await historyService.updateItemMeta(id, updates);
    } catch (error) {
      logger.error('Failed to update history item meta:', error);
      // Revert
      set({ items: originalItems, error: 'Failed to update item metadata' });
      throw error;
    }
  },
}));
