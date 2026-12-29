import type React from 'react';
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { useTranslation } from 'react-i18next';
import { DEFAULT_PROJECT_COLOR } from '../constants/colors';
import { TranscriptSessionProvider } from '../contexts/TranscriptSessionContext';
import {
  flushPendingAutoSave,
  hasPendingAutoSave,
  resetAutoSaveBaselineIfTracked,
} from '../hooks/useAutoSaveTranscript';
import { historyService } from '../services/historyService';
import { resyncMediaServerSubtitles } from '../services/mediaServer/mediaServerService';
import { documentMutationCoordinator } from '../services/task/documentMutationCoordinator';
import {
  getProjectsWithActiveTasks,
  useProjectsWithActiveTasks,
} from '../services/task/taskProjectContext';
import { storageOpenPath } from '../services/tauri/storage';
import { useBatchQueueStore } from '../stores/batchQueueStore';
import { useConfigStore } from '../stores/configStore';
import { useDialogStore } from '../stores/dialogStore';
import { useEmbyHistoryStore } from '../stores/embyHistoryStore';
import { useHistoryStore } from '../stores/historyStore';
import { useProjectStore } from '../stores/projectStore';
import { useRetranscribeQueueStore } from '../stores/retranscribeQueueStore';
import {
  openTranscriptSession,
  updateSessionMetaByHistoryId,
} from '../stores/transcriptCoordinator';
import { useTranscriptRuntimeStore } from '../stores/transcriptRuntimeStore';
import { useTranscriptSessionStore } from '../stores/transcriptSessionStore';
import { DEFAULT_SESSION_DATA, useTranscriptStore } from '../stores/transcriptStore';
import type { EmbyTaskContext } from '../types/batchQueue';
import type { HistoryItem as HistoryItemType } from '../types/history';
import { isHistoryItemDraft } from '../types/history';
import type { ProjectRecord } from '../types/project';
import { logger } from '../utils/logger';
import { useContextMenu } from './context-menu/useContextMenu';
import { getMediaServerIconId, getMediaServerIconMeta, getMediaServerLabel } from './IconPicker';
import { useHistoryItemContextMenu } from './projects/context-menu/useHistoryItemContextMenu';
import { useProjectRailContextMenu } from './projects/context-menu/useProjectRailContextMenu';
import type { DashboardSectionTab } from './projects/dashboard/DashboardModal';
import { useProjectSettingsDraft } from './projects/hooks/useProjectSettingsDraft';
import { useWorkspaceBrowseState } from './projects/hooks/useWorkspaceBrowseState';
import {
  getLiveDraftLockState,
  type LiveDraftLockState,
  useWorkspaceItemMutations,
} from './projects/hooks/useWorkspaceItemMutations';
import { useWorkspaceSelectionState } from './projects/hooks/useWorkspaceSelectionState';
import { ProjectsHeader } from './projects/ProjectsHeader';
import { ProjectsModals } from './projects/ProjectsModals';
import { ProjectsRail } from './projects/ProjectsRail';
import { ProjectsResults } from './projects/ProjectsResults';
import { ProjectsSelectionBar } from './projects/ProjectsSelectionBar';
import { ProjectsToolbar } from './projects/ProjectsToolbar';
import type { RenameTarget } from './projects/types';
import { RetranscribeModal } from './retranscribe/RetranscribeModal';
import { TranscriptWorkbench } from './transcript/TranscriptWorkbench';

const DashboardModal = lazy(async () => {
  const module = await import('./projects/dashboard/DashboardModal');
  return { default: module.DashboardModal };
});

interface ProjectsViewProps {
  isActive?: boolean;
}
interface WorkspaceMenuSnapshot {
  contextId: string;
  revision: string;
}

function createWorkspaceMenuRevision(
  contextId: string,
  browseScope: string,
  viewMode: string,
  isSelectionMode: boolean,
  isActive: boolean,
  historyItems = useHistoryStore.getState().items,
  projects = useProjectStore.getState().projects,
  lockState?: LiveDraftLockState,
  activeTaskProjects = getProjectsWithActiveTasks()
): string {
  const historyPrefix = 'workspace:history:';
  const projectPrefix = 'workspace:project:';
  const transcriptState = useTranscriptStore.getState();
  const resolvedLockState =
    lockState ??
    getLiveDraftLockState(
      useTranscriptRuntimeStore.getState().isRecording,
      transcriptState.sessions[transcriptState.createLiveSessionId]?.sourceHistoryId ?? null,
      historyItems,
      transcriptState.recordingSessionId
    );
  const activeTaskProjectIds = Array.from(activeTaskProjects).sort();
  let target: unknown = null;

  if (contextId.startsWith(historyPrefix)) {
    const id = contextId.slice(historyPrefix.length);
    target = historyItems.find((item) => item.id === id) ?? null;
  } else if (contextId.startsWith(projectPrefix)) {
    const id = contextId.slice(projectPrefix.length);
    target = projects.find((project) => project.id === id) ?? null;
  }

  return JSON.stringify({
    target,
    browseScope,
    viewMode,
    isSelectionMode,
    isActive,
    lockState: resolvedLockState,
    activeTaskProjectIds,
  });
}

export function ProjectsView({ isActive = true }: ProjectsViewProps): React.JSX.Element {
  const { t } = useTranslation();
  const { activeContextId, closeContextMenu, openContextMenu } = useContextMenu();
  const projects = useProjectStore((state) => state.projects);
  const activeProjectId = useProjectStore((state) => state.activeProjectId);
  const createProject = useProjectStore((state) => state.createProject);
  const updateProject = useProjectStore((state) => state.updateProject);
  const deleteProject = useProjectStore((state) => state.deleteProject);
  const setActiveProjectId = useProjectStore((state) => state.setActiveProjectId);
  const reorderProjects = useProjectStore((state) => state.reorderProjects);

  const historyItems = useHistoryStore((state) => state.items);
  const isHistoryLoading = useHistoryStore((state) => state.isLoading);
  const loadHistoryItems = useHistoryStore((state) => state.loadItems);
  const refreshHistory = useHistoryStore((state) => state.refresh);

  const sourceHistoryId = useTranscriptStore(
    (state) => state.sessions[state.createLiveSessionId]?.sourceHistoryId ?? null
  );
  const isRecording = useTranscriptRuntimeStore((state) => state.isRecording);
  const recordingSessionId = useTranscriptStore((state) => state.recordingSessionId);
  const globalConfig = useConfigStore((state) => state.config);
  const setConfig = useConfigStore((state) => state.setConfig);
  const confirm = useDialogStore((state) => state.confirm);
  const checkboxConfirm = useDialogStore((state) => state.checkboxConfirm);
  const showError = useDialogStore((state) => state.showError);

  const viewMode = globalConfig.projectsViewMode || 'list';

  const [isCreateModalOpen, setIsCreateModalOpen] = useState(false);
  const [isDashboardOpen, setIsDashboardOpen] = useState(false);
  const [dashboardInitialTab, setDashboardInitialTab] = useState<DashboardSectionTab>('overview');
  const [dashboardInitialScope, setDashboardInitialScope] = useState<string>('all');
  const [newProjectName, setNewProjectName] = useState('');
  const [newProjectDescription, setNewProjectDescription] = useState('');
  const [newProjectColor, setNewProjectColor] = useState<string>(DEFAULT_PROJECT_COLOR);
  const [newProjectIcon, setNewProjectIcon] = useState('');
  const [isSelectionMode, setIsSelectionMode] = useState(false);
  const [selectedHistoryId, setSelectedHistoryId] = useState<string | null>(null);
  const [renameTarget, setRenameTarget] = useState<RenameTarget | null>(null);
  const [projectToDelete, setProjectToDelete] = useState<ProjectRecord | null>(null);
  const [projectAssignmentIds, setProjectAssignmentIds] = useState<string[]>([]);
  const filterMenuRef = useRef<HTMLDivElement>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const workspaceMenuSnapshotRef = useRef<WorkspaceMenuSnapshot | null>(null);
  const browseScopeRef = useRef('inbox');
  const syncingEmbyIdsRef = useRef<Set<string>>(new Set());
  const openRequestSeqRef = useRef(0);
  const isActiveRef = useRef(isActive);
  isActiveRef.current = isActive;
  const projectsWithActiveTasks = useProjectsWithActiveTasks();

  const [retranscribeRequest, setRetranscribeRequest] = useState<{
    items: HistoryItemType[];
    skippedCount: number;
    skippedIds: string[];
  } | null>(null);
  const retranscribeActiveJob = useRetranscribeQueueStore((state) => state.activeJob);
  const retranscribePendingCount = useRetranscribeQueueStore((state) => state.pending.length);
  const retranscribeQueueProgress = useRetranscribeQueueStore((state) => state.progress);
  const retranscribeSummary = useRetranscribeQueueStore((state) => state.lastSummary);

  const guardProjectDeletionBlocked = useCallback(
    (projectId: string): boolean => {
      if (!getProjectsWithActiveTasks().has(projectId)) {
        return false;
      }
      setProjectToDelete(null);
      void showError({
        code: 'projects.delete_blocked_active_tasks',
        messageKey: 'projects.delete_blocked_active_tasks',
        showCause: false,
      });
      return true;
    },
    [showError]
  );

  useEffect(() => {
    void loadHistoryItems();
  }, [loadHistoryItems]);

  useEffect(() => {
    const handleOpenDashboard = (event: Event) => {
      const detail = (event as CustomEvent<{ tab?: DashboardSectionTab; scope?: string }>).detail;
      const nextTab = detail?.tab === 'speakers' || detail?.tab === 'llm' ? detail.tab : 'overview';
      const nextScope = detail?.scope && detail.scope !== 'trash' ? detail.scope : 'all';
      setDashboardInitialTab(nextTab);
      setDashboardInitialScope(nextScope);
      setIsDashboardOpen(true);
    };
    window.addEventListener('sona:open-dashboard', handleOpenDashboard);
    return () => window.removeEventListener('sona:open-dashboard', handleOpenDashboard);
  }, []);

  const clearOpenedItem = useCallback(() => {
    const closingHistoryId = selectedHistoryId;
    setSelectedHistoryId(null);
    if (!closingHistoryId) {
      return;
    }
    const store = useTranscriptStore.getState();
    if (closingHistoryId !== store.recordingSessionId) {
      store.evictSession(closingHistoryId);
    }
  }, [selectedHistoryId]);
  const handleOpenItem = useCallback(
    async (item: HistoryItemType) => {
      if (item.deletedAt != null) {
        return;
      }
      const requestSeq = ++openRequestSeqRef.current;
      const isResidentProtected = (historyId: string): boolean => {
        const state = useTranscriptStore.getState();
        const existingSession = state.sessions[historyId];
        if (!existingSession || existingSession.sourceHistoryId !== historyId) {
          return false;
        }
        const llmState = state.llmStates[historyId];
        const summaryState = state.summaryStates[historyId];
        return Boolean(
          documentMutationCoordinator.isLocked(historyId, historyId) ||
            hasPendingAutoSave(historyId) ||
            llmState?.isPolishing ||
            llmState?.isTranslating ||
            llmState?.isRetranscribing ||
            summaryState?.isGenerating
        );
      };

      if (isHistoryItemDraft(item)) {
        const isBatch = item.type === 'batch';
        const transcriptState = useTranscriptStore.getState();
        const isRecordingActive = Boolean(
          transcriptState.isRecording || transcriptState.recordingSessionId
        );
        if (isBatch) {
          const queueItem = useBatchQueueStore
            .getState()
            .queueItems.find((candidate) => candidate.historyId === item.id);
          if (queueItem) {
            useBatchQueueStore.getState().setActiveItem(queueItem.id);
            useTranscriptRuntimeStore.getState().setMode('create', 'batch');
            return;
          }
        }
        // During an active live recording, keep Create bound to the recording and
        // inspect older live_record drafts in the Projects detail pane instead.
        if (isBatch || !isRecordingActive) {
          // Bind the Create pane to this specific draft instead of whatever content
          // was left active, loading its persisted transcript and audio.
          try {
            if (
              hasPendingAutoSave(item.id) &&
              !documentMutationCoordinator.isLocked(item.id, item.id)
            ) {
              await flushPendingAutoSave(item.id);
            }
            if (requestSeq !== openRequestSeqRef.current) {
              return;
            }
            const segments = (await historyService.loadTranscript(item.id)) ?? [];
            const url = await historyService.getAudioUrl(item.id);
            if (requestSeq !== openRequestSeqRef.current) {
              return;
            }
            useTranscriptRuntimeStore.getState().setMode('create', isBatch ? 'batch' : 'live');
            if (isBatch) {
              useTranscriptStore.getState().openBatchAdhocDraft({
                segments,
                sourceHistoryId: item.id,
                title: item.title,
                icon: item.icon,
                audioUrl: url,
                projectId: item.projectId ?? null,
              });
            } else {
              useTranscriptStore.getState().openLiveDraftSession({
                segments,
                sourceHistoryId: item.id,
                title: item.title,
                icon: item.icon,
                audioUrl: url,
                projectId: item.projectId ?? null,
              });
            }
            resetAutoSaveBaselineIfTracked(item.id, segments);
          } catch (error) {
            await showError({
              code: 'history.load_failed',
              messageKey: 'errors.history.load_failed',
              cause: error,
            });
          }
          return;
        }
      }
      const initialItem = useHistoryStore
        .getState()
        .items.find((candidate) => candidate.id === item.id);
      if (!initialItem) {
        return;
      }

      const activateProtectedSession = (latestItem: HistoryItemType) => {
        const store = useTranscriptStore.getState();
        store.updateSessionMetaByHistoryId(latestItem.id, {
          title: latestItem.title,
          icon: latestItem.icon ?? null,
        });
        if (isActiveRef.current) {
          store.activateSession(item.id);
        }
        setSelectedHistoryId(item.id);
      };

      if (isResidentProtected(item.id)) {
        activateProtectedSession(initialItem);
        return;
      }

      try {
        if (hasPendingAutoSave(item.id)) {
          await flushPendingAutoSave(item.id);
        }
        if (requestSeq !== openRequestSeqRef.current) {
          return;
        }
        let segments = await historyService.loadTranscript(item.id);
        const url = await historyService.getAudioUrl(item.id);
        if (requestSeq !== openRequestSeqRef.current) {
          return;
        }

        const latestItem = useHistoryStore
          .getState()
          .items.find((candidate) => candidate.id === item.id);
        if (!latestItem) {
          return;
        }
        if (isResidentProtected(item.id)) {
          activateProtectedSession(latestItem);
          return;
        }
        if (!segments && !url) {
          await showError({
            code: 'history.missing_files_deleted',
            messageKey: 'errors.history.missing_files_deleted',
            showCause: false,
          });
          return;
        }

        if (!segments) {
          segments = [];
        }

        if (isActiveRef.current) {
          openTranscriptSession({
            segments,
            sourceHistoryId: item.id,
            title: latestItem.title,
            icon: latestItem.icon,
            audioUrl: url,
            projectId: latestItem.projectId ?? null,
          });
        } else {
          useTranscriptStore.setState((state) => ({
            sessions: {
              ...state.sessions,
              [item.id]: {
                ...(state.sessions[item.id] || DEFAULT_SESSION_DATA),
                segments,
                sourceHistoryId: item.id,
                title: latestItem.title || '',
                icon: latestItem.icon || null,
                audioUrl: url ?? null,
                projectId: latestItem.projectId ?? null,
              },
            },
          }));
        }
        resetAutoSaveBaselineIfTracked(item.id, segments);
        setSelectedHistoryId(item.id);
      } catch (error) {
        await showError({
          code: 'history.load_failed',
          messageKey: 'errors.history.load_failed',
          cause: error,
        });
      }
    },
    [showError]
  );

  const browseHistoryItems = useMemo(() => {
    if (!isRecording || !recordingSessionId) {
      return historyItems;
    }
    return historyItems.filter((item) => item.id !== recordingSessionId);
  }, [historyItems, isRecording, recordingSessionId]);

  const browseState = useWorkspaceBrowseState({
    activeProjectId,
    historyItems: browseHistoryItems,
    projects,
    filterMenuRef,
    isSelectionMode,
    searchInputRef,
    t,
    onOpenItem: handleOpenItem,
  });

  const visibleFilteredAndSortedItems = useMemo(() => {
    if (!isRecording || !recordingSessionId) {
      return browseState.filteredAndSortedItems;
    }
    return browseState.filteredAndSortedItems.filter((item) => item.id !== recordingSessionId);
  }, [browseState.filteredAndSortedItems, isRecording, recordingSessionId]);

  const hiddenRecordingDraft = useMemo(() => {
    if (!isRecording || !recordingSessionId) {
      return null;
    }
    const draftItem = historyItems.find((item) => item.id === recordingSessionId);
    if (!draftItem || draftItem.deletedAt != null) {
      return null;
    }
    return draftItem;
  }, [historyItems, isRecording, recordingSessionId]);

  // The backend workspace query still counts the in-progress recording draft even
  // though it is hidden from the browse list; decrement its bucket so rail badges
  // match the visible items.
  const railItemCounts = useMemo(() => {
    if (!hiddenRecordingDraft) {
      return browseState.itemCounts;
    }
    const bucketKey = hiddenRecordingDraft.projectId || null;
    const current = browseState.itemCounts.get(bucketKey) ?? 0;
    if (current <= 0) {
      return browseState.itemCounts;
    }
    const adjusted = new Map(browseState.itemCounts);
    adjusted.set(bucketKey, current - 1);
    return adjusted;
  }, [browseState.itemCounts, hiddenRecordingDraft]);
  const projectSettingsDraft = useProjectSettingsDraft({
    browseProject: browseState.browseProject,
    confirm,
    t,
  });

  const selectionState = useWorkspaceSelectionState({
    browseProjectId: browseState.browseProjectId,
    isAllItemsScope: browseState.isAllItemsScope,
    isSelectionMode,
    projects,
    setIsSelectionMode,
  });
  const syncVisibleItems = selectionState.syncVisibleItems;
  const clearSelection = selectionState.clearSelection;

  const {
    handleDeleteHistoryItem,
    handleDeleteHistoryItems,
    handleDeleteSelected,
    handleRestoreHistoryItems,
    handleMoveToInbox,
    handleEmptyTrash,
  } = useWorkspaceItemMutations({
    isTrashScope: browseState.isTrashScope,
    sourceHistoryId,
    selectedIds: selectionState.selectedIds,
    trashCount: browseState.itemCounts.get('trash') || 0,
    filteredAndSortedItems: visibleFilteredAndSortedItems,
    clearOpenedItem,
    clearSelection: selectionState.clearSelection,
    refreshHistory,
    confirm,
    checkboxConfirm,
    t,
  });

  useEffect(() => {
    browseScopeRef.current = browseState.browseScope;
  }, [browseState.browseScope]);

  useEffect(() => {
    if (!activeContextId?.startsWith('workspace:')) {
      workspaceMenuSnapshotRef.current = null;
      return;
    }

    const snapshot = workspaceMenuSnapshotRef.current;
    if (!snapshot || snapshot.contextId !== activeContextId) {
      closeContextMenu();
      return;
    }

    const lockState = getLiveDraftLockState(
      isRecording,
      sourceHistoryId,
      historyItems,
      recordingSessionId
    );
    const latestRevision = createWorkspaceMenuRevision(
      activeContextId,
      browseState.browseScope,
      viewMode,
      selectionState.isSelectionMode,
      isActive,
      historyItems,
      projects,
      lockState,
      projectsWithActiveTasks
    );
    if (latestRevision !== snapshot.revision) {
      closeContextMenu();
    }
  }, [
    activeContextId,
    browseState.browseScope,
    closeContextMenu,
    historyItems,
    isActive,
    isRecording,
    projects,
    projectsWithActiveTasks,
    recordingSessionId,
    selectionState.isSelectionMode,
    sourceHistoryId,
    viewMode,
  ]);

  useEffect(() => {
    if (!isActive) {
      return;
    }

    syncVisibleItems(visibleFilteredAndSortedItems);
  }, [visibleFilteredAndSortedItems, isActive, syncVisibleItems]);

  const itemMatchesBrowseScope = useCallback(
    (item: HistoryItemType) => {
      if (browseState.isTrashScope) {
        return item.deletedAt != null;
      }
      if (item.deletedAt != null) {
        return false;
      }
      if (browseState.isAllItemsScope) {
        return true;
      }
      if (browseState.isInboxScope) {
        return !item.projectId || item.projectId === 'inbox';
      }
      return item.projectId === browseState.browseProjectId;
    },
    [
      browseState.browseProjectId,
      browseState.isAllItemsScope,
      browseState.isInboxScope,
      browseState.isTrashScope,
    ]
  );

  const hiddenDraftInBackendSnapshot = useMemo(
    () =>
      Boolean(
        hiddenRecordingDraft &&
          !browseState.isInitialLoading &&
          !browseState.initialLoadError &&
          itemMatchesBrowseScope(hiddenRecordingDraft) &&
          (browseState.filteredAndSortedItems.some((item) => item.id === hiddenRecordingDraft.id) ||
            (browseState.hasActiveFilters && browseState.scopeItemCount > 0) ||
            browseState.scopeItemCount >= 100)
      ),
    [
      browseState.filteredAndSortedItems,
      browseState.hasActiveFilters,
      browseState.initialLoadError,
      browseState.isInitialLoading,
      browseState.scopeItemCount,
      hiddenRecordingDraft,
      itemMatchesBrowseScope,
    ]
  );

  const adjustedScopeItemCount = hiddenDraftInBackendSnapshot
    ? Math.max(0, browseState.scopeItemCount - 1)
    : browseState.scopeItemCount;

  const hiddenDraftInFilteredResults = useMemo(
    () =>
      Boolean(
        hiddenDraftInBackendSnapshot &&
          hiddenRecordingDraft &&
          (!browseState.hasActiveFilters ||
            browseState.filteredAndSortedItems.some((item) => item.id === hiddenRecordingDraft.id))
      ),
    [
      browseState.filteredAndSortedItems,
      browseState.hasActiveFilters,
      hiddenDraftInBackendSnapshot,
      hiddenRecordingDraft,
    ]
  );

  const adjustedFilteredItemCount = hiddenDraftInFilteredResults
    ? Math.max(0, browseState.filteredItemCount - 1)
    : browseState.filteredItemCount;

  const adjustedSummaryChips = useMemo(() => {
    if (!hiddenDraftInBackendSnapshot || !hiddenRecordingDraft) {
      return browseState.summaryChips;
    }

    return browseState.summaryChips.map((chip) => {
      if (chip.key === 'items') {
        return { ...chip, value: String(adjustedScopeItemCount) };
      }
      return chip;
    });
  }, [
    adjustedScopeItemCount,
    browseState.summaryChips,
    hiddenDraftInBackendSnapshot,
    hiddenRecordingDraft,
  ]);

  const selectedSessionHasContent = useTranscriptStore((state) => {
    if (!selectedHistoryId) {
      return false;
    }
    const session = state.sessions[selectedHistoryId];
    return Boolean(session?.sourceHistoryId) || (session?.segments.length ?? 0) > 0;
  });
  const activeSessionId = useTranscriptStore((state) => state.activeSessionId);
  const activateSession = useTranscriptStore((state) => state.activateSession);

  const effectiveSelectedHistoryId = useMemo(() => {
    if (!selectedHistoryId) {
      return null;
    }

    const selectedItemStillVisible = historyItems.some(
      (item) => item.id === selectedHistoryId && itemMatchesBrowseScope(item)
    );
    if (!selectedItemStillVisible) {
      return null;
    }

    if (!selectedSessionHasContent) {
      return null;
    }

    return selectedHistoryId;
  }, [historyItems, itemMatchesBrowseScope, selectedHistoryId, selectedSessionHasContent]);
  const selectedItem = useMemo(
    () => historyItems.find((item) => item.id === effectiveSelectedHistoryId) || null,
    [effectiveSelectedHistoryId, historyItems]
  );

  // The Create workbench shares the active-session pointer; when returning to the
  // Projects tab, synchronously re-bind before paint so the detail workbench never
  // flashes Create's active session on the first frame.
  useLayoutEffect(() => {
    if (!isActive || !effectiveSelectedHistoryId) {
      return;
    }
    if (activeSessionId !== effectiveSelectedHistoryId) {
      activateSession(effectiveSelectedHistoryId);
    }
  }, [isActive, effectiveSelectedHistoryId, activeSessionId, activateSession]);
  const projectAssignmentItems = useMemo(() => {
    const candidates = new Map<string, HistoryItemType>();
    historyItems.forEach((item) => {
      candidates.set(item.id, item);
    });
    browseState.filteredAndSortedItems.forEach((item) => {
      candidates.set(item.id, item);
    });
    return projectAssignmentIds
      .map((id) => candidates.get(id))
      .filter((item): item is HistoryItemType => !!item && item.deletedAt == null);
  }, [browseState.filteredAndSortedItems, historyItems, projectAssignmentIds]);

  useEffect(() => {
    if (!isActive) return;

    if (effectiveSelectedHistoryId === null && selectedHistoryId) {
      queueMicrotask(() => {
        clearOpenedItem();
      });
    }
  }, [effectiveSelectedHistoryId, selectedHistoryId, isActive, clearOpenedItem]);
  const handleSwitchBrowseScope = async (nextScope: string): Promise<boolean> => {
    const isProjectScope = nextScope !== 'all' && nextScope !== 'untagged' && nextScope !== 'trash';
    if (
      isProjectScope &&
      !useProjectStore.getState().projects.some((project) => project.id === nextScope)
    ) {
      return false;
    }

    const shouldDiscard = await projectSettingsDraft.confirmDiscardProjectSettingsChanges();
    if (!shouldDiscard) {
      return false;
    }

    if (
      isProjectScope &&
      !useProjectStore.getState().projects.some((project) => project.id === nextScope)
    ) {
      return false;
    }

    if (projectSettingsDraft.isSettingsOpen) {
      projectSettingsDraft.discardProjectSettingsDraft();
    }

    selectionState.clearSelection();
    browseState.setIsFilterMenuOpen(false);
    browseState.setBrowseScope(nextScope);

    // Auto-close active editor/session on switching browse scope
    clearOpenedItem();
    return true;
  };

  const handleOpenProjectSettings = async (id: string) => {
    let project = useProjectStore.getState().projects.find((item) => item.id === id);
    const isCurrentProject = browseScopeRef.current === id;
    if (!project) {
      return;
    }

    if (!isCurrentProject) {
      const didSwitch = await handleSwitchBrowseScope(id);
      if (!didSwitch) {
        return;
      }
    }

    project = useProjectStore.getState().projects.find((item) => item.id === id);
    if (!project) {
      return;
    }

    projectSettingsDraft.resetProjectSettingsDraft(project);
    projectSettingsDraft.setIsSettingsOpen(true);
  };

  const handleRenameHistoryItem = async (id: string) => {
    const item =
      useHistoryStore.getState().items.find((historyItem) => historyItem.id === id) ??
      browseState.filteredAndSortedItems.find((historyItem) => historyItem.id === id);
    const lockState = getLiveDraftLockState();
    if (!item || (lockState.isLocked && id === lockState.sourceHistoryId)) {
      return;
    }

    const embyContext = useEmbyHistoryStore.getState().getContext(id);
    const resetIconValue = embyContext
      ? getMediaServerIconId(embyContext.serverType)
      : getMediaServerIconMeta(item.icon)
        ? item.icon
        : undefined;
    setRenameTarget({
      id,
      title: item.title,
      icon: item.icon,
      resetIconValue,
      type: item.type,
    });
  };

  const handlePerformRename = async (newTitle: string, newIcon?: string) => {
    if (!renameTarget) {
      return;
    }

    const targetId = renameTarget.id;
    const target = useHistoryStore.getState().items.find((item) => item.id === targetId);
    const lockState = getLiveDraftLockState();
    if (!target || (lockState.isLocked && lockState.sourceHistoryId === targetId)) {
      return;
    }

    const trimmedTitle = newTitle.trim();
    await useHistoryStore
      .getState()
      .updateItemMeta(targetId, { title: trimmedTitle, icon: newIcon || null });
    await useHistoryStore.getState().refresh();

    updateSessionMetaByHistoryId(targetId, {
      title: trimmedTitle,
      icon: newIcon || null,
    });

    setRenameTarget(null);
  };

  const handleCreateProject = async () => {
    if (!newProjectName.trim()) {
      return;
    }

    const project = await createProject({
      name: newProjectName.trim(),
      description: newProjectDescription.trim(),
      color: newProjectColor,
      icon: newProjectIcon,
    });

    if (!project) {
      return;
    }

    setNewProjectName('');
    setNewProjectDescription('');
    setNewProjectColor(DEFAULT_PROJECT_COLOR);
    setNewProjectIcon('');
    setIsCreateModalOpen(false);
    browseState.setBrowseScope(project.id);
  };

  const handleSaveProject = async () => {
    if (!browseState.browseProject) {
      return;
    }

    await updateProject(browseState.browseProject.id, {
      name: projectSettingsDraft.draftName.trim() || browseState.browseProject.name,
      description: projectSettingsDraft.draftDescription,
      icon: projectSettingsDraft.draftIcon,
      color: projectSettingsDraft.draftColor,
      pipeline: projectSettingsDraft.draftPipeline,
    });
    projectSettingsDraft.setIsSettingsOpen(false);
  };

  const handleDeleteProject = async () => {
    if (!browseState.browseProject) {
      return;
    }
    const project = browseState.browseProject;
    if (guardProjectDeletionBlocked(project.id)) {
      return;
    }
    const shouldDiscard = await projectSettingsDraft.confirmDiscardProjectSettingsChanges();
    if (!shouldDiscard) {
      return;
    }
    if (guardProjectDeletionBlocked(project.id)) {
      return;
    }

    if (projectSettingsDraft.isSettingsOpen) {
      projectSettingsDraft.discardProjectSettingsDraft(project);
    }
    setProjectToDelete(project);
  };

  const handleToggleSelectionMode = () => {
    browseState.setIsFilterMenuOpen(false);
    selectionState.toggleSelectionMode();
  };

  const handleCopyTranscript = async (item: HistoryItemType) => {
    try {
      const segments = await historyService.loadTranscript(item.id);
      const text =
        segments
          ?.map((s) => s.text)
          .join('\n')
          .trim() ||
        item.previewText ||
        item.title;
      if (text) {
        await navigator.clipboard.writeText(text);
      }
    } catch (error) {
      logger.error('Failed to copy transcript:', error);
    }
  };

  const handleCopyTranscripts = async (items: HistoryItemType[]) => {
    try {
      const texts: string[] = [];
      for (const item of items) {
        const segments = await historyService.loadTranscript(item.id);
        const text =
          segments
            ?.map((s) => s.text)
            .join('\n')
            .trim() ||
          item.previewText ||
          item.title;
        if (text) {
          texts.push(`=== ${item.title} ===\n${text}`);
        }
      }
      if (texts.length > 0) {
        await navigator.clipboard.writeText(texts.join('\n\n'));
      }
    } catch (error) {
      logger.error('Failed to copy transcripts:', error);
    }
  };

  const handleCopyTitle = async (item: HistoryItemType) => {
    try {
      await navigator.clipboard.writeText(item.title);
    } catch (error) {
      logger.error('Failed to copy title:', error);
    }
  };

  const handleShowInFolder = async (item: HistoryItemType) => {
    try {
      const fullPath = await historyService.getAudioAbsolutePath(item.id);
      if (fullPath) {
        await storageOpenPath(fullPath);
      } else {
        await historyService.openHistoryFolder();
      }
    } catch (error) {
      logger.error('Failed to reveal file:', error);
      await historyService.openHistoryFolder();
    }
  };

  const handleResyncEmby = async (item: HistoryItemType, context: EmbyTaskContext) => {
    if (syncingEmbyIdsRef.current.has(item.id)) return;
    syncingEmbyIdsRef.current.add(item.id);
    const serverLabel = getMediaServerLabel(context.serverType);
    try {
      const activeSession = useTranscriptSessionStore.getState();
      const segments =
        activeSession.sourceHistoryId === item.id && activeSession.segments.length > 0
          ? activeSession.segments
          : await historyService.loadTranscript(item.id);
      if (!segments || segments.length === 0) {
        await showError({
          code: 'emby.resync_failed',
          messageKey: 'errors.common.operation_failed',
          cause: new Error(
            t('media_server.resync_no_segments', {
              server: serverLabel,
              defaultValue: `Cannot re-sync to ${serverLabel}: Transcript has no segments.`,
            })
          ),
        });
        return;
      }
      await resyncMediaServerSubtitles(segments, context);
      await useDialogStore.getState().alert(
        t('media_server.resync_success', {
          server: serverLabel,
          defaultValue: `Successfully synced subtitles to ${serverLabel}.`,
        }),
        {
          title: t('media_server.resync', {
            server: serverLabel,
            defaultValue: `Re-sync to ${serverLabel}`,
          }),
          variant: 'success',
        }
      );
    } catch (error) {
      await showError({
        code: 'emby.resync_failed',
        messageKey: 'errors.common.operation_failed',
        cause: error,
      });
    } finally {
      syncingEmbyIdsRef.current.delete(item.id);
    }
  };
  const { openRailContextMenu } = useProjectRailContextMenu({
    activeProjectId,
    browseScope: browseState.browseScope,
    isProjectDeleteBlocked: (projectId) => projectsWithActiveTasks.has(projectId),
    onDeleteProject: (project) => {
      if (guardProjectDeletionBlocked(project.id)) {
        return;
      }
      setProjectToDelete(project);
    },
    onEmptyTrash: handleEmptyTrash,
    onOpenCreateModal: () => setIsCreateModalOpen(true),
    onOpenProjectSettings: (id) => void handleOpenProjectSettings(id),
    onSetActiveProjectId: (id) => void setActiveProjectId(id),
    onSwitchScope: handleSwitchBrowseScope,
    openContextMenu,
    projects,
    t,
    trashCount: browseState.itemCounts.get('trash') || 0,
    onMenuOpened: (contextId) => {
      workspaceMenuSnapshotRef.current = {
        contextId,
        revision: createWorkspaceMenuRevision(
          contextId,
          browseScopeRef.current,
          viewMode,
          selectionState.isSelectionMode,
          isActive
        ),
      };
    },
  });

  const { openHistoryContextMenu } = useHistoryItemContextMenu({
    getItemById: (id) =>
      useHistoryStore.getState().items.find((historyItem) => historyItem.id === id) ??
      browseState.filteredAndSortedItems.find((historyItem) => historyItem.id === id),
    isAllSelected: selectionState.isAllSelected,
    isLockedLiveDraft: (id) => {
      const lockState = getLiveDraftLockState();
      return lockState.isLocked && id === lockState.sourceHistoryId;
    },
    isOpenDisabled: () => false,
    isTrashScope: browseState.isTrashScope,
    onAssignProject: (ids) => {
      setProjectAssignmentIds(ids);
    },
    onClearSelection: selectionState.clearSelection,
    onCopyTitle: handleCopyTitle,
    onCopyTranscript: handleCopyTranscript,
    onCopyTranscripts: handleCopyTranscripts,
    onDeleteHistoryItem: (id) => {
      void handleDeleteHistoryItem(id);
    },
    onDeleteHistoryItems: (ids) => {
      void handleDeleteHistoryItems(ids);
    },
    onMoveToInbox: (ids) => {
      void handleMoveToInbox(ids);
    },
    onOpenItem: (item) => {
      void handleOpenItem(item);
    },
    onRenameHistoryItem: (id) => {
      void handleRenameHistoryItem(id);
    },
    onResyncEmby: (item, context) => handleResyncEmby(item, context),
    onRestoreHistoryItems: (ids) => {
      void handleRestoreHistoryItems(ids);
    },
    onRetranscribeItems: (eligibleItems, skippedCount, skippedIds = []) => {
      setRetranscribeRequest({ items: eligibleItems, skippedCount, skippedIds });
    },
    onSelectAllVisible: selectionState.handleToggleSelectAll,
    onShowInFolder: (item) => {
      void handleShowInFolder(item);
    },
    openContextMenu,
    selectedIds: selectionState.selectedIds,
    t,
    onMenuOpened: (contextId) => {
      workspaceMenuSnapshotRef.current = {
        contextId,
        revision: createWorkspaceMenuRevision(
          contextId,
          browseScopeRef.current,
          viewMode,
          selectionState.isSelectionMode,
          isActive
        ),
      };
    },
  });

  if (!isActive) {
    return (
      <div className="projects-workbench" data-projects-inactive="true" hidden aria-hidden="true" />
    );
  }

  return (
    <div className={`projects-workbench ${selectedItem ? 'with-detail' : ''}`}>
      <ProjectsRail
        activeContextId={activeContextId}
        activeProjectId={activeProjectId}
        browseProjectId={browseState.browseProjectId}
        historyItemsCount={browseHistoryItems.length}
        inboxCount={railItemCounts.get(null) || 0}
        isAllItemsScope={browseState.isAllItemsScope}
        isInboxScope={browseState.isInboxScope}
        isTrashScope={browseState.isTrashScope}
        trashCount={railItemCounts.get('trash') || 0}
        itemCounts={railItemCounts}
        onOpenCreateModal={() => setIsCreateModalOpen(true)}
        onReorderProjects={reorderProjects}
        onSwitchScope={handleSwitchBrowseScope}
        onOpenProjectContextMenu={openRailContextMenu}
        projects={projects}
        t={t}
      />

      {!selectedItem && (
        <section className="projects-main">
          <ProjectsHeader
            headerDescription={browseState.headerDescription}
            headerIcon={browseState.headerIcon}
            headerTitle={browseState.headerTitle}
            isScrolled={browseState.isScrolled}
            isTrashScope={browseState.isTrashScope}
            onEmptyTrash={() => void handleEmptyTrash()}
            onOpenDashboard={
              browseState.isTrashScope
                ? undefined
                : () => {
                    setDashboardInitialTab('overview');
                    setDashboardInitialScope(browseState.browseScope);
                    setIsDashboardOpen(true);
                  }
            }
            trashItemCount={browseState.itemCounts.get('trash') || 0}
            summaryChips={adjustedSummaryChips}
            t={t}
          />

          <ProjectsToolbar
            activeFilterCount={browseState.activeFilterCount}
            currentSearchResultId={browseState.activeSearchResultId}
            dateFilter={browseState.dateFilter}
            dateFilterOptions={browseState.dateFilterOptions}
            filterMenuHint={browseState.filterPopoverHint}
            filterMenuRef={filterMenuRef}
            filterType={browseState.filterType}
            filterTypeOptions={browseState.filterTypeOptions}
            filteredResultsCount={adjustedFilteredItemCount}
            isFilterMenuOpen={browseState.isFilterMenuOpen}
            isSelectionMode={selectionState.isSelectionMode}
            onClearSearch={() => browseState.setSearchQuery('')}
            onOpenHistoryFolder={() => historyService.openHistoryFolder()}
            onResetBrowseState={browseState.resetBrowseState}
            onSearchInputKeyDown={browseState.handleWorkspaceSearchInputKeyDown}
            onSearchQueryChange={browseState.setSearchQuery}
            onSetDateFilter={browseState.setDateFilter}
            onSetFilterMenuOpen={browseState.setIsFilterMenuOpen}
            onSetFilterType={browseState.setFilterType}
            onSetSortOrder={browseState.setSortOrder}
            onSetViewMode={(nextViewMode) => setConfig({ projectsViewMode: nextViewMode })}
            onToggleSelectionMode={handleToggleSelectionMode}
            scopedItemsCount={adjustedScopeItemCount}
            searchInputLabel={browseState.searchInputLabel}
            searchInputRef={searchInputRef}
            searchQuery={browseState.searchQuery}
            sortOptions={browseState.sortOptions}
            sortOrder={browseState.sortOrder}
            t={t}
            viewMode={viewMode}
          />

          {selectionState.isSelectionMode && (
            <ProjectsSelectionBar
              isTrashScope={browseState.isTrashScope}
              onCancel={clearSelection}
              onDeleteSelected={() => void handleDeleteSelected()}
              onAssignProject={() => setProjectAssignmentIds(selectionState.selectedIds)}
              onRestoreSelected={() => void handleRestoreHistoryItems(selectionState.selectedIds)}
              onToggleSelectAll={selectionState.handleToggleSelectAll}
              selectedIds={selectionState.selectedIds}
              totalVisibleItems={visibleFilteredAndSortedItems.length}
              t={t}
            />
          )}

          {(retranscribeActiveJob || retranscribeSummary) && (
            <div
              role="status"
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: '12px',
                padding: '8px 16px',
                fontSize: '0.82rem',
                background: 'var(--color-bg-secondary)',
                borderBottom: '1px solid var(--color-border)',
              }}
            >
              {retranscribeActiveJob ? (
                <>
                  <span>
                    {retranscribePendingCount > 0
                      ? t('retranscribe.queue_progress', {
                          title: retranscribeActiveJob.title,
                          percent: Math.floor(retranscribeQueueProgress),
                          remaining: retranscribePendingCount,
                          defaultValue: `Re-transcribing "${retranscribeActiveJob.title}" (${Math.floor(retranscribeQueueProgress)}%) · ${retranscribePendingCount} queued`,
                        })
                      : t('retranscribe.queue_progress_single', {
                          title: retranscribeActiveJob.title,
                          percent: Math.floor(retranscribeQueueProgress),
                          defaultValue: `Re-transcribing "${retranscribeActiveJob.title}" (${Math.floor(retranscribeQueueProgress)}%)`,
                        })}
                  </span>
                  <button
                    type="button"
                    className="btn btn-ghost btn-sm"
                    onClick={() => useRetranscribeQueueStore.getState().cancelAll()}
                  >
                    {t('common.cancel', { defaultValue: 'Cancel' })}
                  </button>
                </>
              ) : retranscribeSummary ? (
                <>
                  <span>
                    {[
                      t('retranscribe.queue_summary', {
                        completed: retranscribeSummary.completed,
                        skipped: retranscribeSummary.skipped,
                        failed: retranscribeSummary.failed,
                        defaultValue: `Re-transcribed: ${retranscribeSummary.completed} completed · ${retranscribeSummary.skipped} skipped · ${retranscribeSummary.failed} failed`,
                      }),
                      ...(retranscribeSummary.conflicts > 0
                        ? [
                            t('retranscribe.queue_summary_conflicts', {
                              count: retranscribeSummary.conflicts,
                              defaultValue: `${retranscribeSummary.conflicts} conflicts`,
                            }),
                          ]
                        : []),
                      ...(retranscribeSummary.unchanged > 0
                        ? [
                            t('retranscribe.queue_summary_unchanged', {
                              count: retranscribeSummary.unchanged,
                              defaultValue: `${retranscribeSummary.unchanged} unchanged`,
                            }),
                          ]
                        : []),
                      ...(retranscribeSummary.cancelled
                        ? [
                            t('retranscribe.queue_summary_cancelled', {
                              defaultValue: 'Cancelled',
                            }),
                          ]
                        : []),
                    ].join(' · ')}
                  </span>
                  <button
                    type="button"
                    className="btn btn-ghost btn-sm"
                    onClick={() => useRetranscribeQueueStore.getState().clearSummary()}
                  >
                    {t('common.close', { defaultValue: 'Close' })}
                  </button>
                </>
              ) : null}
            </div>
          )}

          <ProjectsResults
            activeContextId={activeContextId}
            activeSearchResultId={browseState.activeSearchResultId}
            filteredAndSortedItems={visibleFilteredAndSortedItems}
            handleOpenItem={handleOpenItem}
            initialLoadError={browseState.initialLoadError}
            isAllItemsScope={browseState.isAllItemsScope}
            isHistoryLoading={isHistoryLoading}
            isInitialLoading={browseState.isInitialLoading}
            isLoadingMore={browseState.isLoadingMore}
            isSelectionMode={selectionState.isSelectionMode}
            isTrashScope={browseState.isTrashScope}
            loadMoreError={browseState.loadMoreError}
            lockedHistoryId={null}
            onDeleteHistoryItem={handleDeleteHistoryItem}
            onLoadMore={browseState.loadMore}
            onRenameHistoryItem={handleRenameHistoryItem}
            onOpenHistoryContextMenu={openHistoryContextMenu}
            onRetryInitialLoad={browseState.retryInitialLoad}
            onScroll={browseState.handleScroll}
            onToggleSelection={selectionState.toggleSelection}
            resetBrowseState={browseState.resetBrowseState}
            filteredItemCount={adjustedFilteredItemCount}
            scopeItemCount={adjustedScopeItemCount}
            searchMatchByItemId={browseState.searchMatchByItemId}
            searchQuery={browseState.searchQuery}
            selectedHistoryId={effectiveSelectedHistoryId}
            selectedIds={selectionState.selectedIds}
            t={t}
            viewMode={viewMode}
          />
        </section>
      )}

      {selectedItem && effectiveSelectedHistoryId && (
        <aside className="projects-detail-pane">
          <TranscriptSessionProvider sessionId={effectiveSelectedHistoryId} isActive={isActive}>
            <TranscriptWorkbench
              isActive={isActive}
              onClose={clearOpenedItem}
              title={selectedItem.title}
              defaultIconType={selectedItem.type}
            />
          </TranscriptSessionProvider>
        </aside>
      )}

      <ProjectsModals
        isCreateModalOpen={isCreateModalOpen}
        newProjectName={newProjectName}
        newProjectDescription={newProjectDescription}
        newProjectColor={newProjectColor}
        newProjectIcon={newProjectIcon}
        onNewProjectNameChange={setNewProjectName}
        onNewProjectDescriptionChange={setNewProjectDescription}
        onNewProjectColorChange={setNewProjectColor}
        onNewProjectIconChange={setNewProjectIcon}
        onCloseCreateModal={() => setIsCreateModalOpen(false)}
        onCreateProject={handleCreateProject}
        isSettingsOpen={projectSettingsDraft.isSettingsOpen}
        browseProject={browseState.browseProject}
        draftName={projectSettingsDraft.draftName}
        draftDescription={projectSettingsDraft.draftDescription}
        draftIcon={projectSettingsDraft.draftIcon}
        draftColor={projectSettingsDraft.draftColor}
        draftPipeline={projectSettingsDraft.draftPipeline}
        onDraftPipelineChange={projectSettingsDraft.setDraftPipeline}
        onCloseSettings={projectSettingsDraft.handleRequestCloseProjectSettings}
        onSaveProject={handleSaveProject}
        onDeleteProject={handleDeleteProject}
        disableDeleteProject={Boolean(
          browseState.browseProject && projectsWithActiveTasks.has(browseState.browseProject.id)
        )}
        deleteDisabledReason={t('projects.delete_blocked_active_tasks', {
          defaultValue: 'Cannot delete project while tasks in this project are active or queued',
        })}
        onDraftNameChange={projectSettingsDraft.setDraftName}
        onDraftDescriptionChange={projectSettingsDraft.setDraftDescription}
        onDraftIconChange={projectSettingsDraft.setDraftIcon}
        onDraftColorChange={projectSettingsDraft.setDraftColor}
        renameTarget={renameTarget}
        onCloseRenameModal={() => setRenameTarget(null)}
        onPerformRename={handlePerformRename}
        onAiAction={async () => {
          if (!renameTarget) {
            return '';
          }
          const item = historyItems.find((historyItem) => historyItem.id === renameTarget.id);
          if (!item) {
            return '';
          }
          const { generateAiTitleForHistoryItem } = await import('../services/aiRenameService');
          return await generateAiTitleForHistoryItem(item.id);
        }}
        isAssignmentOpen={projectAssignmentIds.length > 0}
        assignmentItems={projectAssignmentItems}
        projects={projects}
        onCloseAssignmentModal={() => setProjectAssignmentIds([])}
        onApplyAssignment={async (projectId) => {
          await useProjectStore.getState().moveItemsToProject(projectAssignmentIds, projectId);
          await refreshHistory();
          selectionState.clearSelection();
        }}
        projectToDelete={projectToDelete}
        deleteItemCount={
          projectToDelete
            ? historyItems.filter(
                (item) => !item.deletedAt && item.projectId === projectToDelete.id
              ).length
            : 0
        }
        onCloseDeleteModal={() => setProjectToDelete(null)}
        onConfirmDelete={async (cascadeAction) => {
          if (!projectToDelete) return;
          const pid = projectToDelete.id;
          if (guardProjectDeletionBlocked(pid)) {
            return;
          }
          if (selectedItem?.projectId === pid || browseState.browseProjectId === pid) {
            clearOpenedItem();
          }
          if (browseState.browseProjectId === pid) {
            browseState.setBrowseScope('untagged');
          }
          await deleteProject(pid, cascadeAction);
          await refreshHistory();
          setProjectToDelete(null);
        }}
      />
      <RetranscribeModal
        isOpen={retranscribeRequest !== null}
        onClose={() => setRetranscribeRequest(null)}
        targetTitle={
          retranscribeRequest && retranscribeRequest.items.length === 1
            ? retranscribeRequest.items[0].title
            : undefined
        }
        targetCount={retranscribeRequest?.items.length ?? 0}
        skippedCount={retranscribeRequest?.skippedCount ?? 0}
        onConfirm={(options, catalog) => {
          if (!retranscribeRequest) return;
          useRetranscribeQueueStore.getState().enqueueBatch(
            retranscribeRequest.items.map((entry) => ({
              historyId: entry.id,
              title: entry.title,
            })),
            options,
            catalog,
            retranscribeRequest.skippedCount,
            retranscribeRequest.skippedIds,
            retranscribeRequest.items.length === 1 ? { showErrorDialog: true } : undefined
          );
          setRetranscribeRequest(null);
          selectionState.clearSelection();
        }}
      />
      {isDashboardOpen && (
        <Suspense fallback={null}>
          <DashboardModal
            isOpen={isDashboardOpen}
            initialTab={dashboardInitialTab}
            initialScope={dashboardInitialScope}
            projects={projects}
            onClose={() => setIsDashboardOpen(false)}
            onNavigateToScope={(scope) => {
              setIsDashboardOpen(false);
              void handleSwitchBrowseScope(scope);
            }}
            onOpenLlmSettings={() => {
              setIsDashboardOpen(false);
              window.dispatchEvent(
                new CustomEvent('sona:open-settings-tab', { detail: { tab: 'llm_service' } })
              );
            }}
          />
        </Suspense>
      )}
    </div>
  );
}

export default ProjectsView;
