import { useEffect } from 'react';
import { historyService } from '../services/historyService';
import { APP_SETTING_UPDATED_EVENT, STORE_KEY_CONFIG } from '../services/storageService';
import { documentMutationCoordinator } from '../services/task/documentMutationCoordinator';
import {
  type AgentRecordingStatusPayload,
  TauriEvent,
  type TranscriptUpdatedPayload,
  type UiRecordingStopRequestedPayload,
} from '../services/tauri/events';
import { listen, type UnlistenFn } from '../services/tauri/platform/events';
import { subscribeToRemoteSyncApplied } from '../services/tauri/syncLocalChangeBus';
import { useConfigStore } from '../stores/configStore';
import { useHistoryStore } from '../stores/historyStore';
import { useMcpStore } from '../stores/mcpStore';
import { useTaskLedgerStore } from '../stores/taskLedgerStore';
import { setSegmentsForHistory, stopActiveRecording } from '../stores/transcriptCoordinator';
import { useTranscriptStore } from '../stores/transcriptStore';
import type { AppConfig } from '../types/config';
import type { McpActivityLogEntry, McpMutationNotice } from '../types/mcp';
import { logger } from '../utils/logger';
import { rebaselineTranscriptAutoSave } from './useAutoSaveTranscript';

/**
 * Hook to synchronize MCP / Agent Control background activities with the desktop UI:
 * 1. Agent live recording status & history draft updates
 * 2. Background transcript mutations (auto-refreshing historyStore)
 * 3. Batch transcription progress for MCP tasks in the Task Ledger
 */
export function useAgentControlSync(): void {
  useEffect(() => {
    let isMounted = true;
    const unlisteners: UnlistenFn[] = [];

    const setupListeners = async () => {
      try {
        // 1. Listen for Agent Recording status changes
        const unlistenRec = await listen<AgentRecordingStatusPayload>(
          TauriEvent.agent.recordingStatus,
          async (event) => {
            if (!isMounted) return;
            const { active, isPaused = false, historyId } = event.payload;
            logger.info(
              `[AgentControlSync] Agent recording status changed: active=${active}, isPaused=${isPaused}, historyId=${historyId ?? 'none'}`
            );
            if (
              !active &&
              useTranscriptStore.getState().isRecording &&
              !useTranscriptStore.getState().isAgentRecording
            ) {
              await stopActiveRecording();
            }
            useTranscriptStore.getState().setIsRecording(active);
            useTranscriptStore.getState().setIsPaused(active ? isPaused : false);
            useTranscriptStore.getState().setIsAgentRecording(active, historyId ?? null);
            void useHistoryStore.getState().loadItems();
          }
        );
        if (isMounted) unlisteners.push(unlistenRec);
        else unlistenRec();

        // 1b. Listen for UI recording stop requested by Agent
        const unlistenStopReq = await listen<UiRecordingStopRequestedPayload>(
          TauriEvent.agent.uiRecordingStopRequested,
          async (event) => {
            if (!isMounted) return;
            const discard = event.payload?.discard ?? false;
            logger.info(
              `[AgentControlSync] UI recording stop requested by agent (discard=${discard})`
            );
            await stopActiveRecording({ discard });
          }
        );
        if (isMounted) unlisteners.push(unlistenStopReq);
        else unlistenStopReq();

        // 2. Listen for background transcript updates (transcribe_file, translation, summary mutations)
        const unlistenTrans = await listen<TranscriptUpdatedPayload>(
          TauriEvent.agent.transcriptUpdated,
          async (event) => {
            if (!isMounted) return;
            const historyId = event.payload?.historyId;
            logger.info(
              `[AgentControlSync] Transcript updated for historyId=${historyId}, refreshing history`
            );
            void useHistoryStore.getState().loadItems();
            const transcriptState = useTranscriptStore.getState();
            const hasMatchingSession = Boolean(
              historyId &&
                Object.entries(transcriptState.sessions).some(
                  ([sessionId, session]) =>
                    sessionId !== transcriptState.recordingSessionId &&
                    (sessionId === historyId || session.sourceHistoryId === historyId)
                )
            );
            if (historyId && hasMatchingSession) {
              const reloadMatchingSession = async () => {
                try {
                  const updatedSegments = await historyService.loadTranscript(historyId);
                  const latestTranscriptState = useTranscriptStore.getState();
                  const stillHasMatchingSession = Object.entries(
                    latestTranscriptState.sessions
                  ).some(
                    ([sessionId, session]) =>
                      sessionId !== latestTranscriptState.recordingSessionId &&
                      (sessionId === historyId || session.sourceHistoryId === historyId)
                  );
                  if (isMounted && updatedSegments && stillHasMatchingSession) {
                    setSegmentsForHistory(historyId, updatedSegments);
                    rebaselineTranscriptAutoSave(historyId, updatedSegments);
                  }
                  // 8. Refresh any open non-recording transcript sessions when remote cloud sync applies changes
                  const unsubSyncApplied = subscribeToRemoteSyncApplied(() => {
                    if (!isMounted) return;
                    const transcriptState = useTranscriptStore.getState();
                    const historyIdsToReload = new Set<string>();
                    for (const [sessionId, session] of Object.entries(transcriptState.sessions)) {
                      if (sessionId === transcriptState.recordingSessionId) continue;
                      const targetHistoryId = session.sourceHistoryId ?? sessionId;
                      if (targetHistoryId) {
                        historyIdsToReload.add(targetHistoryId);
                      }
                    }
                    for (const historyId of historyIdsToReload) {
                      const reloadSession = async () => {
                        try {
                          const updatedSegments = await historyService.loadTranscript(historyId);
                          if (isMounted && updatedSegments) {
                            setSegmentsForHistory(historyId, updatedSegments);
                            rebaselineTranscriptAutoSave(historyId, updatedSegments);
                          }
                        } catch (error) {
                          logger.error(
                            '[AgentControlSync] Failed to reload transcript segments after cloud sync:',
                            error
                          );
                        }
                      };
                      if (documentMutationCoordinator.isLocked(null, historyId)) {
                        void documentMutationCoordinator.runExclusive(
                          { historyId },
                          { taskType: 'cloudSyncReload', lockEditor: false },
                          reloadSession
                        );
                      } else {
                        void reloadSession();
                      }
                    }
                  });
                  if (isMounted) unlisteners.push(unsubSyncApplied);
                  else unsubSyncApplied();
                } catch (error) {
                  logger.error(
                    '[AgentControlSync] Failed to reload matching transcript segments:',
                    error
                  );
                }
              };

              if (documentMutationCoordinator.isLocked(null, historyId)) {
                void documentMutationCoordinator.runExclusive(
                  { historyId },
                  { taskType: 'agentSyncReload', lockEditor: false },
                  reloadMatchingSession
                );
              } else {
                await reloadMatchingSession();
              }
            }
          }
        );
        if (isMounted) unlisteners.push(unlistenTrans);
        else unlistenTrans();

        // 3. Listen for batch file transcription progress to update Task Ledger
        const unlistenBatch = await listen<unknown>(TauriEvent.app.batchProgress, (event) => {
          if (!isMounted) return;
          if (!Array.isArray(event.payload) || event.payload.length < 2) return;
          const [, progress, instanceId] = event.payload;
          if (typeof instanceId !== 'string' || !instanceId) return;

          const numericProgress = typeof progress === 'number' ? progress : Number(progress);
          if (!Number.isFinite(numericProgress)) return;

          const tasks = useTaskLedgerStore.getState().tasks;
          const targetTask = tasks.find((t) => t.id === instanceId);
          if (targetTask) {
            void useTaskLedgerStore
              .getState()
              .patchTask(instanceId, { progress: numericProgress }, { transient: true });
          }
        });
        if (isMounted) unlisteners.push(unlistenBatch);
        else unlistenBatch();

        // 4. Listen for MCP status changes
        const unlistenMcpStatus = await listen<void>(TauriEvent.mcp.statusChanged, () => {
          if (!isMounted) return;
          void useMcpStore.getState().fetchStatus();
        });
        if (isMounted) unlisteners.push(unlistenMcpStatus);
        else unlistenMcpStatus();

        // 5. Listen for MCP activity logs
        const unlistenMcpActivity = await listen<McpActivityLogEntry>(
          TauriEvent.mcp.activity,
          (event) => {
            if (!isMounted) return;
            if (event.payload) {
              useMcpStore.getState().addLogEntry(event.payload);
            }
          }
        );
        if (isMounted) unlisteners.push(unlistenMcpActivity);
        else unlistenMcpActivity();

        // 6. Listen for MCP mutation notice
        const unlistenMcpMutation = await listen<McpMutationNotice>(
          TauriEvent.mcp.mutationNotice,
          (event) => {
            if (!isMounted) return;
            logger.info('[AgentControlSync] MCP mutation notice:', event.payload);
          }
        );
        if (isMounted) unlisteners.push(unlistenMcpMutation);
        else unlistenMcpMutation();

        // 7. Listen for setting updates from Agent Control / external callers
        const unlistenSetting = await listen<{ key: string; value: unknown }>(
          APP_SETTING_UPDATED_EVENT,
          (event) => {
            if (!isMounted) return;
            const { key, value } = event.payload ?? {};
            if (!key) return;
            const currentConfig = useConfigStore.getState().config;
            if (key === STORE_KEY_CONFIG && typeof value === 'object' && value !== null) {
              const incoming = value as Record<string, unknown>;
              let changed = false;
              for (const [k, v] of Object.entries(incoming)) {
                if (JSON.stringify(currentConfig[k as keyof AppConfig]) !== JSON.stringify(v)) {
                  changed = true;
                  break;
                }
              }
              if (changed) {
                useConfigStore.getState().setConfig(value as Partial<AppConfig>);
              }
            } else if (!key.startsWith('sona-') && key in currentConfig) {
              const currentVal = currentConfig[key as keyof AppConfig];
              if (JSON.stringify(currentVal) !== JSON.stringify(value)) {
                useConfigStore.getState().setConfig({ [key]: value } as Partial<AppConfig>);
              }
            }
          }
        );
        if (isMounted) unlisteners.push(unlistenSetting);
        else unlistenSetting();
        // 8. Refresh any open non-recording transcript sessions when remote cloud sync applies changes
        const unsubSyncApplied = subscribeToRemoteSyncApplied(() => {
          if (!isMounted) return;
          const transcriptState = useTranscriptStore.getState();
          const historyIdsToReload = new Set<string>();
          for (const [sessionId, session] of Object.entries(transcriptState.sessions)) {
            if (sessionId === transcriptState.recordingSessionId) continue;
            const targetHistoryId = session.sourceHistoryId ?? sessionId;
            if (targetHistoryId) {
              historyIdsToReload.add(targetHistoryId);
            }
          }
          for (const historyId of historyIdsToReload) {
            const reloadSession = async () => {
              try {
                const updatedSegments = await historyService.loadTranscript(historyId);
                if (isMounted && updatedSegments) {
                  setSegmentsForHistory(historyId, updatedSegments);
                  rebaselineTranscriptAutoSave(historyId, updatedSegments);
                }
              } catch (error) {
                logger.error(
                  '[AgentControlSync] Failed to reload transcript segments after cloud sync:',
                  error
                );
              }
            };
            if (documentMutationCoordinator.isLocked(null, historyId)) {
              void documentMutationCoordinator.runExclusive(
                { historyId },
                { taskType: 'cloudSyncReload', lockEditor: false },
                reloadSession
              );
            } else {
              void reloadSession();
            }
          }
        });
        if (isMounted) unlisteners.push(unsubSyncApplied);
        else unsubSyncApplied();
      } catch (error) {
        logger.error('[AgentControlSync] Failed to setup listeners:', error);
      }
    };

    void setupListeners();

    return () => {
      isMounted = false;
      for (const unlisten of unlisteners) {
        unlisten();
      }
    };
  }, []);
}
