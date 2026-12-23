import {
  act,
  fireEvent,
  screen,
  render as testingLibraryRender,
  waitFor,
} from '@testing-library/react';
import type { ReactElement } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { historyService } from '../../services/historyService';
import { projectService } from '../../services/projectService';
import { useDocumentMutationLockStore } from '../../services/task/documentMutationCoordinator';
import { transcriptAutoSaveRuntime } from '../../services/transcriptAutoSaveRuntime';
import { useBatchQueueStore } from '../../stores/batchQueueStore';
import { useConfigStore } from '../../stores/configStore';
import { useDialogStore } from '../../stores/dialogStore';
import { useEmbyHistoryStore } from '../../stores/embyHistoryStore';
import { useHistoryStore } from '../../stores/historyStore';
import { useProjectStore } from '../../stores/projectStore';
import { useTaskLedgerStore } from '../../stores/taskLedgerStore';
import { useTranscriptRuntimeStore } from '../../stores/transcriptRuntimeStore';
import { DEFAULT_SESSION_DATA } from '../../stores/transcriptStore';
import {
  resetTranscriptStores,
  useTranscriptStore,
} from '../../test-utils/transcriptStoreTestUtils';
import type { HistoryItem as HistoryItemType } from '../../types/history';
import { ContextMenuProvider } from '../context-menu/ContextMenuProvider';
import { ProjectsView } from '../ProjectsView';
import { ProjectsResults } from '../projects/ProjectsResults';

window.HTMLElement.prototype.scrollIntoView = vi.fn();

const render = (ui: ReactElement) =>
  testingLibraryRender(<ContextMenuProvider>{ui}</ContextMenuProvider>);
const virtuosoScrollToIndexMock = vi.hoisted(() => vi.fn());
const virtuosoGridScrollToIndexMock = vi.hoisted(() => vi.fn());
const workspaceQueryBackendMock = vi.hoisted(() => ({
  impl: null as null | ((args: any, items: any[]) => any),
}));
const aiRenameModuleState = vi.hoisted(() => ({
  loadCount: 0,
  generateAiTitleForHistoryItem: vi.fn().mockResolvedValue('AI Project Title'),
}));
const resyncMediaServerSubtitlesMock = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));

vi.mock('../../services/mediaServer/mediaServerService', async (importOriginal) => {
  const actual =
    await importOriginal<typeof import('../../services/mediaServer/mediaServerService')>();
  return {
    ...actual,
    resyncMediaServerSubtitles: resyncMediaServerSubtitlesMock,
  };
});

vi.mock('../../services/projectService', () => ({
  projectService: {
    getAll: vi.fn().mockResolvedValue([]),
    getActiveProjectId: vi.fn().mockResolvedValue(null),
    create: vi.fn().mockImplementation(async ({ name, description, icon }: any) => ({
      id: 'project-new',
      name,
      description,
      icon: icon ?? '',
      createdAt: 1,
      updatedAt: 1,
    })),
    update: vi.fn().mockImplementation(async (id: string, updates: any) => ({
      id,
      name: updates.name || 'Alpha',
      description: updates.description || '',
      icon: updates.icon ?? '🧪',
      createdAt: 1,
      updatedAt: 2,
    })),
    delete: vi.fn().mockResolvedValue(undefined),
    setActiveProjectId: vi.fn().mockResolvedValue(undefined),
  },
}));

vi.mock('../../services/historyService', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../services/historyService')>();
  return {
    ...actual,
    historyService: {
      ...actual.historyService,
      getAll: vi.fn().mockResolvedValue([]),
      loadTranscript: vi.fn().mockResolvedValue([]),
      getAudioUrl: vi.fn().mockResolvedValue('asset:///audio.wav'),
      updateTranscript: vi.fn().mockResolvedValue(undefined),
      commitTranscriptEdit: vi.fn().mockResolvedValue({ status: 'unchanged' }),
      updateItemMeta: vi.fn().mockResolvedValue(undefined),
      updateProjectAssignments: vi.fn().mockResolvedValue(undefined),
      deleteRecording: vi.fn().mockResolvedValue(undefined),
      deleteRecordings: vi.fn().mockResolvedValue(undefined),
      restoreRecordings: vi.fn().mockResolvedValue(undefined),
      purgeRecordings: vi.fn().mockResolvedValue(undefined),
      openHistoryFolder: vi.fn().mockResolvedValue(undefined),
    },
  };
});

vi.mock('../../services/aiRenameService', () => {
  aiRenameModuleState.loadCount += 1;
  return {
    generateAiTitleForHistoryItem: aiRenameModuleState.generateAiTitleForHistoryItem,
  };
});

vi.mock('../../services/tauri/history', () => {
  const summarize = (items: any[]) => ({
    totalItems: items.length,
    totalDuration: items.reduce((total, item) => total + Number(item.duration || 0), 0),
    latestTimestamp: items.reduce<number | null>((latest, item) => {
      const timestamp = Number(item.timestamp || 0);
      return latest === null || timestamp > latest ? timestamp : latest;
    }, null),
    recordingCount: items.filter((item) => item.type !== 'batch').length,
    batchCount: items.filter((item) => item.type === 'batch').length,
  });

  return {
    historyQueryWorkspace: vi.fn(async (args: any) => {
      const { scope } = args;
      const { useHistoryStore } = await import('../../stores/historyStore');
      const items = useHistoryStore.getState().items;
      if (workspaceQueryBackendMock.impl) {
        return workspaceQueryBackendMock.impl(args, items);
      }

      const scopedItems = items.filter((item: any) => {
        const projectId = item.projectId ?? null;
        const isDeleted = item.deletedAt != null;
        if (scope.kind === 'all') {
          return !isDeleted;
        }
        if (scope.kind === 'inbox') {
          return !isDeleted && !projectId;
        }
        if (scope.kind === 'trash') {
          return isDeleted;
        }
        return !isDeleted && projectId === scope.projectId;
      });
      const byProjectId: Record<string, number> = {};
      let inbox = 0;
      let trash = 0;
      items.forEach((item: any) => {
        if (item.deletedAt != null) {
          trash += 1;
          return;
        }
        const projectId = item.projectId ?? null;
        if (projectId) {
          byProjectId[projectId] = (byProjectId[projectId] || 0) + 1;
        } else {
          inbox += 1;
        }
      });

      return {
        filteredItems: scopedItems,
        searchMatchByItemId: Object.fromEntries(scopedItems.map((item: any) => [item.id, null])),
        filteredItemCount: scopedItems.length,
        hasMore: false,
        summary: summarize(scopedItems),
        itemCounts: {
          inbox,
          trash,
          byProjectId,
        },
      };
    }),
  };
});

vi.mock('../transcript/TranscriptWorkbench', () => ({
  TranscriptWorkbench: ({ title, onClose }: any) => (
    <div>
      <div>TranscriptEditor</div>
      <button>Detail Focus</button>
      <button onClick={onClose}>Close</button>
      {title && <div>{title}</div>}
    </div>
  ),
}));

vi.mock('../TranscriptEditor', () => ({
  TranscriptEditor: () => <div>TranscriptEditor</div>,
}));

vi.mock('../AudioPlayer', () => ({
  AudioPlayer: () => <div>AudioPlayer</div>,
}));

vi.mock('../ErrorBoundary', () => ({
  ErrorBoundary: ({ children }: any) => <div>{children}</div>,
}));

vi.mock('../history/HistoryItem', () => ({
  HistoryItem: ({
    item,
    onLoad,
    isSelectionMode,
    isSelected,
    isKeyboardActive,
    onToggleSelection,
    onRename,
    searchQuery,
    searchSnippet,
    showProjectBadge = true,
    onOpenContextMenu,
    isContextMenuOpen,
    isLoadDisabled,
    isRenameDisabled,
    isDeleteDisabled,
  }: any) => (
    <div
      id={`workspace-search-result-${item.id}`}
      data-testid={`history-item-${item.id}`}
      data-search-query={searchQuery || ''}
      data-keyboard-active={isKeyboardActive ? 'true' : 'false'}
      data-context-menu-open={isContextMenuOpen ? 'true' : 'false'}
      data-load-disabled={isLoadDisabled ? 'true' : 'false'}
      data-rename-disabled={isRenameDisabled ? 'true' : 'false'}
      data-delete-disabled={isDeleteDisabled ? 'true' : 'false'}
      onContextMenu={(event) => {
        event.preventDefault();
        if (isSelectionMode) {
          return;
        }
        onOpenContextMenu?.(item.id, {
          anchor: event.currentTarget,
          point: { x: event.clientX, y: event.clientY },
          invocation: 'pointer',
        });
      }}
    >
      <button onClick={() => onLoad(item)}>{item.title}</button>
      {showProjectBadge && <span>{`Project ${item.projectId ?? 'inbox'}`}</span>}
      {searchQuery && <span>{`Query ${searchQuery}`}</span>}
      {searchSnippet?.text && <span>{`Snippet ${searchSnippet.text}`}</span>}
      {isSelected && <span>{`Active ${item.id}`}</span>}
      {onRename && !isSelectionMode && (
        <button onClick={() => onRename(item.id)}>{`Rename ${item.title}`}</button>
      )}
      {isSelectionMode && (
        <button onClick={() => onToggleSelection?.(item.id)}>
          {isSelected ? `Selected ${item.id}` : `Select ${item.id}`}
        </button>
      )}
    </div>
  ),
}));

vi.mock('react-virtuoso', async () => {
  const React = await import('react');
  const renderLimit = 20;
  const Virtuoso = React.forwardRef(
    ({ className, components, context, data = [], itemContent, onScroll }: any, ref) => {
      React.useImperativeHandle(ref, () => ({
        scrollToIndex: virtuosoScrollToIndexMock,
        scrollTo: vi.fn(),
        scrollBy: vi.fn(),
        getState: vi.fn(),
      }));

      const Header = components?.Header;
      const Footer = components?.Footer;
      const List = components?.List;
      const items = data
        .slice(0, renderLimit)
        .map((item: any, index: number) => itemContent(index, item, context));
      return (
        <div className={className} onScroll={onScroll} data-testid="projects-virtuoso-list">
          {Header && <Header context={context} />}
          {List ? <List context={context}>{items}</List> : items}
          {Footer && <Footer context={context} />}
        </div>
      );
    }
  );
  const VirtuosoGrid = React.forwardRef(
    ({ className, components, data = [], itemContent, listClassName, onScroll }: any, ref) => {
      React.useImperativeHandle(ref, () => ({
        scrollToIndex: virtuosoGridScrollToIndexMock,
        scrollTo: vi.fn(),
        scrollBy: vi.fn(),
      }));

      const Header = components?.Header;
      const Footer = components?.Footer;
      return (
        <div className={className} onScroll={onScroll} data-testid="projects-virtuoso-grid">
          {Header && <Header />}
          <div className={listClassName}>
            {data.slice(0, renderLimit).map((item: any, index: number) => itemContent(index, item))}
          </div>
          {Footer && <Footer />}
        </div>
      );
    }
  );

  return { Virtuoso, VirtuosoGrid };
});

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: any) => {
      if (typeof options?.defaultValue === 'string') {
        return options.defaultValue.replace(/\{\{(\w+)\}\}/g, (_: string, variable: string) =>
          String(options?.[variable] ?? '')
        );
      }
      return key;
    },
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
}));

describe('ProjectsView', () => {
  const getButtonByContent = (label: string) => {
    const button = screen
      .getAllByRole('button')
      .find(
        (candidate) => candidate.tagName === 'BUTTON' && candidate.textContent?.includes(label)
      );
    expect(button).not.toBeNull();
    return button as HTMLButtonElement;
  };

  const getRailItemIcon = (button: HTMLElement) => button.querySelector('.projects-rail-item-icon');

  const getMainTitleIcon = () => document.querySelector('.projects-main-title-icon');

  const getDetailPlaceholder = () => document.querySelector('.projects-detail-pane');

  const selectDropdownOption = (ariaLabel: string, optionLabel: string) => {
    fireEvent.click(screen.getByRole('button', { name: ariaLabel }));
    const option = screen.getByRole('option', { name: optionLabel });
    fireEvent.mouseDown(option);
    fireEvent.click(option);
  };

  const openFilterMenu = () => {
    if (screen.queryByRole('dialog', { name: 'Filter' })) {
      return;
    }

    fireEvent.click(screen.getByRole('button', { name: 'Filter' }));
  };

  const waitForInitialHistoryLoad = async () => {
    const [{ historyService }, { historyQueryWorkspace }] = await Promise.all([
      import('../../services/historyService'),
      import('../../services/tauri/history'),
    ]);

    await waitFor(() => {
      expect(historyService.getAll).toHaveBeenCalled();
      expect(useHistoryStore.getState().isLoading).toBe(false);
      expect(historyQueryWorkspace).toHaveBeenCalled();
      expect(document.querySelector('.projects-list-empty')).toBeNull();
    });
  };

  const clickAsync = async (element: HTMLElement) => {
    await act(async () => {
      fireEvent.click(element);
    });
  };

  const createHistoryItems = (count: number, projectId: string | null = null) =>
    Array.from({ length: count }, (_, index) => ({
      id: `hist-${index}`,
      title: `History ${index}`,
      timestamp: Date.now() - index,
      duration: 12 + index,
      audioPath: `audio-${index}.wav`,
      transcriptPath: `hist-${index}.json`,
      previewText: `Preview ${index}`,
      type: 'recording',
      projectId,
    }));

  const summarizeWorkspaceItems = (items: any[]) => ({
    totalItems: items.length,
    totalDuration: items.reduce((total, item) => total + Number(item.duration || 0), 0),
    latestTimestamp: items.reduce<number | null>((latest, item) => {
      const timestamp = Number(item.timestamp || 0);
      return latest === null || timestamp > latest ? timestamp : latest;
    }, null),
    recordingCount: items.filter((item) => item.type !== 'batch').length,
    batchCount: items.filter((item) => item.type === 'batch').length,
  });

  const buildWorkspaceQueryResult = ({
    filteredItems,
    scopedItems = filteredItems,
    searchMatchByItemId = {},
    allItems = scopedItems,
  }: {
    filteredItems: any[];
    scopedItems?: any[];
    searchMatchByItemId?: Record<string, any>;
    allItems?: any[];
  }) => {
    const byProjectId: Record<string, number> = {};
    let inbox = 0;
    let trash = 0;
    allItems.forEach((item) => {
      if (item.deletedAt != null) {
        trash += 1;
        return;
      }
      const projectId = item.projectId ?? null;
      if (projectId) {
        byProjectId[projectId] = (byProjectId[projectId] || 0) + 1;
      } else {
        inbox += 1;
      }
    });

    return {
      filteredItems,
      searchMatchByItemId: Object.fromEntries(
        filteredItems.map((item) => [item.id, searchMatchByItemId[item.id] ?? null])
      ),
      filteredItemCount: filteredItems.length,
      hasMore: false,
      summary: summarizeWorkspaceItems(scopedItems),
      itemCounts: {
        inbox,
        trash,
        byProjectId,
      },
    };
  };

  const makeSearchMatch = (text: string, field = 'previewText') => ({
    matchedField: field,
    titleMatch: field === 'title' ? { start: 0, end: text.length } : null,
    displaySnippet: {
      text,
      highlightStart: 0,
      highlightEnd: text.length,
    },
  });

  beforeEach(async () => {
    vi.clearAllMocks();
    resetTranscriptStores();
    workspaceQueryBackendMock.impl = null;

    useProjectStore.setState({
      projects: [
        {
          id: 'project-1',
          name: 'Alpha',
          description: 'Project alpha',
          icon: '🧪',
          createdAt: 1,
          updatedAt: 1,
        },
      ],
      activeProjectId: null,
      isLoading: false,
      error: null,
    });

    useHistoryStore.setState({
      items: [
        {
          id: 'hist-inbox',
          title: 'Inbox Item',
          timestamp: Date.now(),
          duration: 12,
          audioPath: 'audio.wav',
          transcriptPath: 'hist-inbox.json',
          previewText: 'Preview',
          projectId: null,
        },
      ],
      isLoading: false,
      error: null,
    } as any);

    const { historyService } = await import('../../services/historyService');
    (historyService.getAll as any).mockImplementation(async () => useHistoryStore.getState().items);

    useTranscriptStore.setState({
      mode: 'projects',
      sourceHistoryId: null,
      audioUrl: null,
      segments: [],
      isRecording: false,
      recordingSessionId: null,
    });

    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        translationLanguage: 'en',
        polishPresetId: 'lecture',
        polishCustomPresets: [],
        polishKeywordSets: [
          { id: 'kw-1', name: 'Brand Terms', enabled: true, keywords: 'Sona' },
          { id: 'kw-2', name: 'Style Guide', enabled: false, keywords: 'Sentence case' },
        ],
      },
    });

    useDialogStore.setState({
      ...useDialogStore.getState(),
      confirm: vi.fn().mockResolvedValue(true),
      checkboxConfirm: vi.fn().mockResolvedValue({ confirmed: true, checked: false }),
      showError: vi.fn().mockResolvedValue(undefined),
    });
    useBatchQueueStore.setState({ queueItems: [], activeItemId: null });
    useTaskLedgerStore.setState({ tasks: [] });
    useDocumentMutationLockStore.setState({ locks: {} });
  });

  it('renders All Items and Trash in the scopes section, and Inbox pinned at the top of the projects list', async () => {
    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    const scopesContainer = document.querySelector('.projects-rail-scopes');
    expect(scopesContainer).not.toBeNull();
    const scopeButtons = scopesContainer!.querySelectorAll('.projects-rail-item');
    expect(scopeButtons).toHaveLength(2);
    expect(scopeButtons[0].textContent).toContain('All Items');
    expect(scopeButtons[1].textContent).toContain('Trash');

    const railList = document.querySelector('.projects-rail-list');
    expect(railList).not.toBeNull();
    const railItems = railList!.querySelectorAll('.projects-rail-item');
    expect(railItems.length).toBeGreaterThanOrEqual(2);
    expect(railItems[0].textContent).toContain('Inbox');
    expect(railItems[1].textContent).toContain('Alpha');

    expect(screen.getAllByRole('button', { name: 'New Project' })).toHaveLength(1);
  });

  it('loads the AI rename service only when the AI rename action is used', async () => {
    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    expect(aiRenameModuleState.loadCount).toBe(0);

    fireEvent.click(screen.getByRole('button', { name: 'Rename Inbox Item' }));
    expect(aiRenameModuleState.loadCount).toBe(0);

    fireEvent.click(screen.getByRole('button', { name: 'AI Auto-rename' }));

    await waitFor(() => {
      expect(aiRenameModuleState.generateAiTitleForHistoryItem).toHaveBeenCalledWith('hist-inbox');
    });
    expect(aiRenameModuleState.loadCount).toBe(1);
    await waitFor(() => {
      screen.getByDisplayValue('AI Project Title');
    });
  });

  it('opens the history context menu and reuses the existing rename flow', async () => {
    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    const historyItem = screen.getByTestId('history-item-hist-inbox');
    fireEvent.contextMenu(historyItem, { clientX: 160, clientY: 220 });

    screen.getByRole('menu', { name: 'Actions for Inbox Item' });
    screen.getByRole('menuitem', { name: 'Open' });
    screen.getByRole('menuitem', { name: 'Rename' });
    screen.getByRole('menuitem', { name: 'Delete' });
    expect(historyItem.dataset.contextMenuOpen).toBe('true');
    expect(useTranscriptStore.getState().sourceHistoryId).toBeNull();

    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));

    expect(await screen.findByDisplayValue('Inbox Item')).toBeDefined();
    expect(screen.queryByRole('menu')).toBeNull();
    expect(useTranscriptStore.getState().sourceHistoryId).toBeNull();
  });

  it('does not submit a rename after the target is removed', async () => {
    const { historyService } = await import('../../services/historyService');

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(screen.getByTestId('history-item-hist-inbox'), {
      clientX: 160,
      clientY: 220,
    });
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    expect(await screen.findByDisplayValue('Inbox Item')).toBeDefined();

    act(() => {
      useHistoryStore.setState({ items: [] });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));

    expect(historyService.updateItemMeta).not.toHaveBeenCalled();
  });

  it('does not submit a rename after the target becomes the active live draft', async () => {
    const { historyService } = await import('../../services/historyService');

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(screen.getByTestId('history-item-hist-inbox'), {
      clientX: 160,
      clientY: 220,
    });
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }));
    expect(await screen.findByDisplayValue('Inbox Item')).toBeDefined();

    act(() => {
      const currentItem = useHistoryStore.getState().items[0];
      useHistoryStore.setState({
        items: [
          {
            ...currentItem,
            status: 'draft',
            draftSource: 'live_record',
          },
        ],
      } as any);
      useTranscriptStore.setState({
        sourceHistoryId: 'hist-inbox',
        isRecording: true,
      });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));

    expect(historyService.updateItemMeta).not.toHaveBeenCalled();
  });

  it('opens project settings for a project selected from the rail context menu', async () => {
    const { projectService } = await import('../../services/projectService');

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    const projectButton = getButtonByContent('Alpha');
    fireEvent.contextMenu(projectButton, { clientX: 92, clientY: 148 });

    screen.getByRole('menu', { name: 'Actions for Alpha' });
    screen.getByRole('menuitem', { name: 'Open' });
    screen.getByRole('menuitem', { name: 'Project Settings' });

    fireEvent.click(screen.getByRole('menuitem', { name: 'Project Settings' }));

    await waitFor(() => {
      expect(projectService.setActiveProjectId).not.toHaveBeenCalled();
      screen.getByText('Project settings');
    });
  });

  it('closes an open workspace menu when its target is removed', async () => {
    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(screen.getByTestId('history-item-hist-inbox'), {
      clientX: 120,
      clientY: 180,
    });
    screen.getByRole('menu', { name: 'Actions for Inbox Item' });

    act(() => {
      useHistoryStore.setState({ items: [] });
    });

    await waitFor(() => {
      expect(screen.queryByRole('menu')).toBeNull();
    });
  });

  it('closes an open workspace menu when the target metadata changes', async () => {
    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(screen.getByTestId('history-item-hist-inbox'), {
      clientX: 120,
      clientY: 180,
    });
    screen.getByRole('menu', { name: 'Actions for Inbox Item' });

    act(() => {
      const currentItem = useHistoryStore.getState().items[0];
      useHistoryStore.setState({
        items: [{ ...currentItem, title: 'Updated Inbox Item' }],
      } as any);
    });

    await waitFor(() => {
      expect(screen.queryByRole('menu')).toBeNull();
    });
  });

  it('resolves the latest history item when a context action runs', async () => {
    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(screen.getByTestId('history-item-hist-inbox'), {
      clientX: 120,
      clientY: 180,
    });
    const renameAction = screen.getByRole('menuitem', { name: 'Rename' });

    act(() => {
      const currentItem = useHistoryStore.getState().items[0];
      useHistoryStore.setState({
        items: [{ ...currentItem, title: 'Latest Inbox Item' }],
      } as any);
      fireEvent.click(renameAction);
    });

    expect(await screen.findByDisplayValue('Latest Inbox Item')).toBeDefined();
  });

  it('rechecks the live draft lock when a context action runs', async () => {
    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(screen.getByTestId('history-item-hist-inbox'), {
      clientX: 120,
      clientY: 180,
    });
    const deleteAction = screen.getByRole('menuitem', { name: 'Delete' });

    act(() => {
      const currentItem = useHistoryStore.getState().items[0];
      useHistoryStore.setState({
        items: [
          {
            ...currentItem,
            status: 'draft',
            draftSource: 'live_record',
          },
        ],
      } as any);
      useTranscriptStore.setState({
        sourceHistoryId: 'hist-inbox',
        isRecording: true,
      });
      fireEvent.click(deleteAction);
    });

    expect(useDialogStore.getState().confirm).not.toHaveBeenCalled();
  });

  it('allows project rail Open action to switch browseScope during active recording without mutating activeProjectId', async () => {
    useProjectStore.setState({ activeProjectId: null });
    const liveItems: HistoryItemType[] = [
      {
        id: 'hist-live',
        title: 'Live Draft',
        timestamp: Date.now(),
        duration: 12,
        audioPath: 'live.wav',
        transcriptPath: 'hist-live.json',
        previewText: 'Live preview',
        type: 'recording',
        projectId: 'project-1',
        status: 'draft',
        draftSource: 'live_record',
      },
    ];
    useHistoryStore.setState({ items: liveItems });
    useTranscriptStore.setState({
      sourceHistoryId: 'hist-live',
      recordingSessionId: 'hist-live',
      isRecording: true,
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(getButtonByContent('Alpha'), { clientX: 80, clientY: 120 });
    const openAction = screen.getByRole('menuitem', { name: 'Open' });
    expect((openAction as HTMLButtonElement).disabled).toBe(false);

    await clickAsync(openAction);

    expect(screen.getByRole('heading', { name: 'Alpha' })).toBeDefined();
    expect(projectService.setActiveProjectId).not.toHaveBeenCalled();
    expect(useProjectStore.getState().activeProjectId).toBeNull();
  });

  it('opens and deletes history items through the context menu actions', async () => {
    const { historyService } = await import('../../services/historyService');

    const firstRender = render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(await screen.findByTestId('history-item-hist-inbox'), {
      clientX: 120,
      clientY: 180,
    });
    fireEvent.click(screen.getByRole('menuitem', { name: 'Open' }));

    await waitFor(() => {
      expect(useTranscriptStore.getState().sourceHistoryId).toBe('hist-inbox');
      expect(getDetailPlaceholder()).not.toBeNull();
    });

    firstRender.unmount();
    useTranscriptStore.setState({ sourceHistoryId: null, segments: [], audioUrl: null });
    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(await screen.findByTestId('history-item-hist-inbox'), {
      clientX: 120,
      clientY: 180,
    });
    await clickAsync(screen.getByRole('menuitem', { name: 'Delete' }));

    await waitFor(() => {
      expect(historyService.deleteRecording).toHaveBeenCalledWith('hist-inbox');
    });
  });
  it('does not delete history item when audio and transcript files are missing', async () => {
    vi.mocked(historyService.loadTranscript).mockResolvedValueOnce(null as any);
    vi.mocked(historyService.getAudioUrl).mockResolvedValueOnce(null as any);

    const deleteItemSpy = vi.fn().mockResolvedValue(undefined);
    useHistoryStore.setState({
      deleteItem: deleteItemSpy,
      items: [
        {
          id: 'hist-missing',
          title: 'Missing File Item',
          timestamp: Date.now(),
          duration: 120,
          audioPath: 'missing.wav',
          transcriptPath: 'missing.json',
          previewText: 'Missing preview',
          searchContent: 'Missing preview',
          type: 'recording',
          projectId: null,
        },
      ],
    } as any);

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.click(screen.getByRole('button', { name: 'Missing File Item' }));

    await waitFor(() => {
      expect(useDialogStore.getState().showError).toHaveBeenCalledWith({
        code: 'history.missing_files_deleted',
        messageKey: 'errors.history.missing_files_deleted',
        showCause: false,
      });
    });

    expect(deleteItemSpy).not.toHaveBeenCalled();
    expect(useHistoryStore.getState().items.some((i) => i.id === 'hist-missing')).toBe(true);
  });

  it('directly purges a history item when direct delete checkbox is checked in confirmation dialog', async () => {
    const { historyService } = await import('../../services/historyService');
    const checkboxConfirmSpy = vi.fn().mockResolvedValue({ confirmed: true, checked: true });
    useDialogStore.setState({
      ...useDialogStore.getState(),
      checkboxConfirm: checkboxConfirmSpy,
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(screen.getByTestId('history-item-hist-inbox'), {
      clientX: 120,
      clientY: 180,
    });
    await clickAsync(screen.getByRole('menuitem', { name: 'Delete' }));

    await waitFor(() => {
      expect(checkboxConfirmSpy).toHaveBeenCalledWith(
        'Move this item to Trash?',
        expect.objectContaining({
          title: 'Move to Trash',
          confirmLabel: 'Move to Trash',
          variant: 'error',
          checkbox: expect.objectContaining({
            label: 'Directly delete permanently (bypass Trash)',
            checkedConfirmLabel: 'Delete Permanently',
            checkedNotice: 'This will permanently delete the records and cannot be undone.',
          }),
        })
      );
    });

    await waitFor(() => {
      expect(historyService.purgeRecordings).toHaveBeenCalledWith(['hist-inbox']);
      expect(historyService.deleteRecording).not.toHaveBeenCalled();
    });
  });

  it('does not delete a history item when confirmation dialog is cancelled', async () => {
    const { historyService } = await import('../../services/historyService');
    const checkboxConfirmSpy = vi.fn().mockResolvedValue({ confirmed: false, checked: false });
    useDialogStore.setState({
      ...useDialogStore.getState(),
      checkboxConfirm: checkboxConfirmSpy,
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(screen.getByTestId('history-item-hist-inbox'), {
      clientX: 120,
      clientY: 180,
    });
    await clickAsync(screen.getByRole('menuitem', { name: 'Delete' }));

    await waitFor(() => {
      expect(checkboxConfirmSpy).toHaveBeenCalled();
    });

    expect(historyService.purgeRecordings).not.toHaveBeenCalled();
    expect(historyService.deleteRecording).not.toHaveBeenCalled();
  });

  it('disables opening the current project while keeping project settings available', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    const projectButton = getButtonByContent('Alpha');
    vi.spyOn(projectButton, 'getBoundingClientRect').mockReturnValue({
      x: 24,
      y: 72,
      width: 280,
      height: 64,
      top: 72,
      right: 304,
      bottom: 136,
      left: 24,
      toJSON: () => ({}),
    });
    fireEvent.keyDown(projectButton, { key: 'F10', shiftKey: true });

    expect((screen.getByRole('menuitem', { name: 'Open' }) as HTMLButtonElement).disabled).toBe(
      true
    );
    expect(
      (screen.getByRole('menuitem', { name: 'Project Settings' }) as HTMLButtonElement).disabled
    ).toBe(false);
  });

  it('disables only delete for a project with an active live recording while keeping Open and Project Settings enabled', async () => {
    useProjectStore.setState({ activeProjectId: null });
    const liveItems: HistoryItemType[] = [
      {
        id: 'hist-live',
        title: 'Live Draft',
        timestamp: Date.now(),
        duration: 12,
        audioPath: 'live.wav',
        transcriptPath: 'hist-live.json',
        previewText: 'Live preview',
        type: 'recording',
        projectId: 'project-1',
        status: 'draft',
        draftSource: 'live_record',
      },
    ];
    useHistoryStore.setState({ items: liveItems });
    useTranscriptStore.setState({
      sourceHistoryId: 'hist-live',
      recordingSessionId: 'hist-live',
      isRecording: true,
      segments: [{ id: 'seg-live', start: 0, end: 1, text: 'Live', isFinal: true }],
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(getButtonByContent('Alpha'), { clientX: 80, clientY: 120 });
    expect((screen.getByRole('menuitem', { name: 'Open' }) as HTMLButtonElement).disabled).toBe(
      false
    );
    expect(
      (screen.getByRole('menuitem', { name: 'Project Settings' }) as HTMLButtonElement).disabled
    ).toBe(false);
    expect(
      (screen.getByRole('menuitem', { name: 'Delete Project' }) as HTMLButtonElement).disabled
    ).toBe(true);
  });

  it('locks only the current live draft actions when older live drafts remain', async () => {
    const liveDrafts = [
      {
        id: 'hist-old-draft',
        title: 'Old Live Draft',
        timestamp: Date.now() - 1000,
        duration: 8,
        audioPath: 'old-live.wav',
        transcriptPath: 'hist-old-draft.json',
        previewText: 'Old draft',
        type: 'recording',
        projectId: null,
        status: 'draft',
        draftSource: 'live_record',
      },
      {
        id: 'hist-current-draft',
        title: 'Current Live Draft',
        timestamp: Date.now(),
        duration: 4,
        audioPath: 'current-live.wav',
        transcriptPath: 'hist-current-draft.json',
        previewText: 'Current draft',
        type: 'recording',
        projectId: null,
        status: 'draft',
        draftSource: 'live_record',
      },
    ] as any;

    render(
      <ProjectsResults
        activeContextId={null}
        activeSearchResultId={null}
        filteredAndSortedItems={liveDrafts}
        filteredItemCount={liveDrafts.length}
        handleOpenItem={vi.fn()}
        initialLoadError={false}
        isAllItemsScope
        isHistoryLoading={false}
        isInitialLoading={false}
        isLoadingMore={false}
        isSelectionMode={false}
        loadMoreError={false}
        lockedHistoryId="hist-current-draft"
        onDeleteHistoryItem={vi.fn()}
        onLoadMore={vi.fn()}
        onOpenHistoryContextMenu={vi.fn()}
        onRenameHistoryItem={vi.fn()}
        onRetryInitialLoad={vi.fn()}
        onToggleSelection={vi.fn()}
        resetBrowseState={vi.fn()}
        scopeItemCount={liveDrafts.length}
        searchMatchByItemId={new Map()}
        searchQuery=""
        selectedHistoryId={null}
        selectedIds={[]}
        t={(_key, options) => String(options?.defaultValue ?? '')}
        viewMode="list"
      />
    );

    const oldDraft = screen.getByTestId('history-item-hist-old-draft');
    const currentDraft = screen.getByTestId('history-item-hist-current-draft');
    expect(oldDraft.dataset.loadDisabled).toBe('true');
    expect(oldDraft.dataset.renameDisabled).toBe('false');
    expect(oldDraft.dataset.deleteDisabled).toBe('false');
    expect(currentDraft.dataset.loadDisabled).toBe('false');
    expect(currentDraft.dataset.renameDisabled).toBe('true');
    expect(currentDraft.dataset.deleteDisabled).toBe('true');
  });

  it('closes an open workspace menu when the virtual results viewport scrolls', async () => {
    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(screen.getByTestId('history-item-hist-inbox'), {
      clientX: 120,
      clientY: 180,
    });
    screen.getByRole('menu', { name: 'Actions for Inbox Item' });

    fireEvent.scroll(screen.getByTestId('projects-virtuoso-list'));

    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('does not render hidden workspace detail or result DOM while inactive', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    useHistoryStore.setState({
      items: createHistoryItems(30, 'project-1'),
    } as any);
    useTranscriptStore.setState({
      sourceHistoryId: 'hist-0',
      segments: [{ id: 'seg-1', start: 0, end: 1, text: 'Hidden detail', isFinal: true }],
      audioUrl: 'asset:///audio.wav',
    });

    render(<ProjectsView isActive={false} />);
    await waitForInitialHistoryLoad();

    expect(
      document.querySelector('.projects-workbench[data-projects-inactive="true"]')
    ).not.toBeNull();
    expect(screen.queryByText('TranscriptEditor')).toBeNull();
    expect(screen.queryByTestId('history-item-hist-0')).toBeNull();
  });

  it('hides repeated project badges outside the All Items scope', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-project',
          title: 'Project Item',
          timestamp: Date.now(),
          duration: 180,
          audioPath: 'audio-1.wav',
          transcriptPath: 'hist-project.json',
          previewText: 'Project preview',
          type: 'recording',
          projectId: 'project-1',
        },
      ],
    } as any);

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    screen.getByText('Project Item');
    expect(screen.queryByText('Project project-1')).toBeNull();

    await clickAsync(getButtonByContent('All Items'));

    await waitFor(() => {
      screen.getByText('Project project-1');
    });
  });

  it('scrolls the virtualized workspace list to keyboard search results outside the mounted window', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    useHistoryStore.setState({
      items: createHistoryItems(60, 'project-1').map((item) => ({
        ...item,
        searchContent: 'Roadmap search hit',
      })),
    } as any);

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    const input = screen.getByRole('textbox', { name: 'Search in Alpha...' });
    fireEvent.change(input, { target: { value: 'roadmap' } });
    await waitFor(() => {
      screen.getByTestId('history-item-hist-0');
    });
    for (let index = 0; index < 25; index += 1) {
      fireEvent.keyDown(input, { key: 'ArrowDown' });
    }

    expect(virtuosoScrollToIndexMock).toHaveBeenLastCalledWith(
      expect.objectContaining({
        align: 'center',
        index: 24,
      })
    );
  });

  it('renders scope icons in the rail and main header consistently', async () => {
    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    const allItemsButton = getButtonByContent('All Items');
    const inboxButton = getButtonByContent('Inbox');
    const projectButton = getButtonByContent('Alpha');

    expect(getRailItemIcon(allItemsButton)).not.toBeNull();
    expect(getRailItemIcon(inboxButton)).not.toBeNull();
    expect(getRailItemIcon(projectButton)).not.toBeNull();
    expect(getRailItemIcon(projectButton)?.textContent).toContain('🧪');

    await clickAsync(allItemsButton);
    await waitFor(() => {
      screen.getByRole('heading', { name: 'All Items' });
      expect(getMainTitleIcon()).not.toBeNull();
    });

    await clickAsync(inboxButton);
    await waitFor(() => {
      screen.getByRole('heading', { name: 'Inbox' });
      expect(getMainTitleIcon()).not.toBeNull();
    });

    await clickAsync(projectButton);
    await waitFor(() => {
      screen.getByRole('heading', { name: 'Alpha' });
      expect(getMainTitleIcon()).not.toBeNull();
      expect(getMainTitleIcon()?.textContent).toContain('🧪');
    });
  });

  it('uses one contextual toolbar area for default controls and selection actions', async () => {
    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    screen.getByTestId('projects-toolbar-default');
    expect(screen.queryByTestId('projects-fab')).toBeNull();
    screen.getByRole('textbox', { name: 'Search Inbox...' });
    expect(screen.queryByTestId('projects-results-count')).toBeNull();
    screen.getByRole('button', { name: 'Filter' });
    screen.getByRole('button', { name: 'Open File Directory' });

    fireEvent.click(screen.getByRole('button', { name: 'Select' }));

    screen.getByTestId('projects-fab');
    screen.getByText('0 selected');
    expect(screen.queryByTestId('projects-results-count')).toBeNull();
  });

  it('creates a project from the modal and makes it the active browse scope without mutating activeProjectId', async () => {
    render(<ProjectsView />);

    fireEvent.click(screen.getByRole('button', { name: 'New Project' }));
    fireEvent.change(screen.getByPlaceholderText('Project name'), {
      target: { value: 'New Workspace' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Create Project' }));

    await waitFor(() => {
      expect(projectService.create).toHaveBeenCalled();
      expect(screen.getByRole('heading', { name: 'New Workspace' })).toBeDefined();
    });
    expect(projectService.setActiveProjectId).not.toHaveBeenCalled();
    expect(useProjectStore.getState().activeProjectId).toBeNull();
  });

  it('keeps project settings in a drawer and saves edits', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    const updateProjectSpy = vi.spyOn(useProjectStore.getState(), 'updateProject');

    render(<ProjectsView />);

    fireEvent.contextMenu(getButtonByContent('Alpha'), { clientX: 80, clientY: 120 });
    await act(async () => {
      fireEvent.click(screen.getByRole('menuitem', { name: 'Project Settings' }));
      await Promise.resolve();
    });
    fireEvent.change(await screen.findByDisplayValue('Alpha'), {
      target: { value: 'Alpha Updated' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));

    await waitFor(() => {
      expect(updateProjectSpy).toHaveBeenCalledWith(
        'project-1',
        expect.objectContaining({ name: 'Alpha Updated', icon: '🧪' })
      );
    });

    expect(screen.queryByText('Project settings')).toBeNull();
  });

  it('keeps Project settings metadata-only and does not write processing defaults', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    const updateProjectSpy = vi.spyOn(useProjectStore.getState(), 'updateProject');

    render(<ProjectsView />);

    fireEvent.contextMenu(getButtonByContent('Alpha'), { clientX: 80, clientY: 120 });
    await act(async () => {
      fireEvent.click(screen.getByRole('menuitem', { name: 'Project Settings' }));
      await Promise.resolve();
    });
    expect(screen.queryByRole('checkbox', { name: 'Brand Terms' })).toBeNull();
    fireEvent.change(await screen.findByDisplayValue('Project alpha'), {
      target: { value: 'Metadata only' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));

    await waitFor(() => {
      expect(updateProjectSpy).toHaveBeenCalledWith(
        'project-1',
        expect.objectContaining({
          description: 'Metadata only',
        })
      );
    });
    expect(updateProjectSpy.mock.calls[0]?.[1]).not.toHaveProperty('defaults');
  });

  it('guards switching to Inbox when project settings drafts are dirty', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    const confirmSpy = vi.fn().mockResolvedValueOnce(false).mockResolvedValueOnce(true);
    useDialogStore.setState({
      ...useDialogStore.getState(),
      confirm: confirmSpy,
    });

    render(<ProjectsView />);

    fireEvent.contextMenu(getButtonByContent('Alpha'), { clientX: 80, clientY: 120 });
    await act(async () => {
      fireEvent.click(screen.getByRole('menuitem', { name: 'Project Settings' }));
      await Promise.resolve();
    });
    fireEvent.click(await screen.findByRole('button', { name: '🧪' }));
    fireEvent.click(await screen.findByRole('button', { name: '📄' }));

    fireEvent.click(getButtonByContent('Inbox'));
    await waitFor(() => {
      expect(confirmSpy).toHaveBeenCalledTimes(1);
    });
    expect(screen.getByRole('heading', { name: 'Alpha' })).toBeDefined();
    expect(useProjectStore.getState().activeProjectId).toBe('project-1');
    screen.getByText('Project settings');

    fireEvent.click(getButtonByContent('Inbox'));
    await waitFor(() => {
      expect(screen.getByRole('heading', { name: 'Inbox' })).toBeDefined();
    });
    expect(confirmSpy).toHaveBeenCalledTimes(2);
    expect(screen.queryByText('Project settings')).toBeNull();
    expect(useProjectStore.getState().activeProjectId).toBe('project-1');
  });

  it('guards closing project settings when icon-only edits are dirty', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    const confirmSpy = vi.fn().mockResolvedValueOnce(false).mockResolvedValueOnce(true);
    useDialogStore.setState({
      ...useDialogStore.getState(),
      confirm: confirmSpy,
    });

    render(<ProjectsView />);

    fireEvent.contextMenu(getButtonByContent('Alpha'), { clientX: 80, clientY: 120 });
    await act(async () => {
      fireEvent.click(screen.getByRole('menuitem', { name: 'Project Settings' }));
      await Promise.resolve();
    });
    fireEvent.click(await screen.findByRole('button', { name: '🧪' }));
    fireEvent.click(await screen.findByRole('button', { name: '📄' }));

    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(confirmSpy).toHaveBeenCalledTimes(1);
    });
    screen.getByText('Project settings');

    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(screen.queryByText('Project settings')).toBeNull();
    });
    expect(confirmSpy).toHaveBeenCalledTimes(2);
  });

  it('rehydrates the active project icon after discarding and switching projects', async () => {
    useProjectStore.setState({
      projects: [
        {
          id: 'project-1',
          name: 'Alpha',
          description: 'Project alpha',
          icon: '🧪',
          createdAt: 1,
          updatedAt: 1,
        },
        {
          id: 'project-2',
          name: 'Beta',
          description: 'Project beta',
          icon: '🎯',
          createdAt: 2,
          updatedAt: 2,
        },
      ],
      activeProjectId: 'project-1',
    });

    render(<ProjectsView />);

    fireEvent.contextMenu(getButtonByContent('Alpha'), { clientX: 80, clientY: 120 });
    await act(async () => {
      fireEvent.click(screen.getByRole('menuitem', { name: 'Project Settings' }));
      await Promise.resolve();
    });
    fireEvent.click(await screen.findByRole('button', { name: '🧪' }));
    fireEvent.click(await screen.findByRole('button', { name: '📄' }));

    await clickAsync(getButtonByContent('Beta'));
    await waitFor(() => {
      expect(screen.getByRole('heading', { name: 'Beta' })).toBeDefined();
    });
    expect(useProjectStore.getState().activeProjectId).toBe('project-1');

    fireEvent.contextMenu(getButtonByContent('Beta'), { clientX: 80, clientY: 160 });
    await act(async () => {
      fireEvent.click(screen.getByRole('menuitem', { name: 'Project Settings' }));
      await Promise.resolve();
    });
    expect(await screen.findByRole('button', { name: '🎯' })).toBeDefined();
    expect(screen.queryByRole('button', { name: '📄' })).toBeNull();
  });

  it('shows all history in All Items with global summary and project badges', async () => {
    const now = Date.now();
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-project',
          title: 'Project Item',
          timestamp: now - 1000,
          duration: 180,
          audioPath: 'audio-1.wav',
          transcriptPath: 'hist-project.json',
          previewText: 'Project preview',
          type: 'recording',
          projectId: 'project-1',
        },
        {
          id: 'hist-inbox',
          title: 'Inbox Item',
          timestamp: now,
          duration: 240,
          audioPath: 'audio-2.wav',
          transcriptPath: 'hist-inbox.json',
          previewText: 'Inbox preview',
          type: 'batch',
          projectId: null,
        },
      ],
    } as any);

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    await clickAsync(getButtonByContent('All Items'));
    await waitFor(() => {
      screen.getByRole('textbox', { name: 'Search All Items...' });
    });

    screen.getByTestId('projects-summary-chips');
    screen.getByText('Project Item');
    screen.getByText('Inbox Item');
    screen.getByText('Project project-1');
    screen.getByText('Project inbox');
    screen.getByRole('textbox', { name: 'Search All Items...' });
    expect(screen.getByTestId('projects-summary-total-items').textContent).toBe('2');
    expect(screen.getByTestId('projects-summary-type-split').textContent).toBe(
      '1 recordings / 1 imports'
    );
    expect(screen.queryByTestId('projects-results-count')).toBeNull();
    expect(screen.queryByTestId('projects-main-entry-actions')).toBeNull();
  });

  it('opens an item from All Items, restores project context, and keeps All Items active', async () => {
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-project',
          title: 'Project Item',
          timestamp: Date.now(),
          duration: 12,
          audioPath: 'audio.wav',
          transcriptPath: 'hist-project.json',
          previewText: 'Preview',
          projectId: 'project-1',
        },
      ],
    } as any);

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    const allItemsButton = getButtonByContent('All Items');
    await clickAsync(allItemsButton);
    await waitFor(() => {
      screen.getByRole('button', { name: 'Project Item' });
    });
    await clickAsync(screen.getByRole('button', { name: 'Project Item' }));

    await waitFor(() => {
      expect(getDetailPlaceholder()).not.toBeNull();
      expect(useTranscriptStore.getState().sourceHistoryId).toBe('hist-project');
      expect(useTranscriptStore.getState().sessions['hist-project']?.projectId).toBe('project-1');
    });

    expect(useProjectStore.getState().activeProjectId).toBeNull();
    expect(allItemsButton.className).toContain('active');
    expect(screen.queryByTestId('projects-main-entry-actions')).toBeNull();
  });

  it('opens a project item in the detail pane and closes it when switching out of scope', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-1',
          title: 'Project Item',
          timestamp: Date.now(),
          duration: 12,
          audioPath: 'audio.wav',
          transcriptPath: 'hist-1.json',
          previewText: 'Preview',
          projectId: 'project-1',
        },
      ],
    } as any);

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    await clickAsync(screen.getByRole('button', { name: 'Project Item' }));

    await waitFor(() => {
      expect(getDetailPlaceholder()).not.toBeNull();
      expect(useTranscriptStore.getState().sourceHistoryId).toBe('hist-1');
    });

    await clickAsync(getButtonByContent('Inbox'));

    await waitFor(() => {
      expect(getDetailPlaceholder()).toBeNull();
      expect(useTranscriptStore.getState().sourceHistoryId).toBeNull();
    });
  });

  it('closes the workspace detail pane when the active transcript is cleared externally', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-1',
          title: 'Project Item',
          timestamp: Date.now(),
          duration: 12,
          audioPath: 'audio.wav',
          transcriptPath: 'hist-1.json',
          previewText: 'Preview',
          projectId: 'project-1',
        },
      ],
    } as any);

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    await clickAsync(screen.getByRole('button', { name: 'Project Item' }));

    await waitFor(() => {
      expect(getDetailPlaceholder()).not.toBeNull();
    });

    await act(async () => {
      useTranscriptStore.getState().clearSegments();
    });

    await waitFor(() => {
      expect(getDetailPlaceholder()).toBeNull();
      screen.getByRole('textbox', { name: 'Search in Alpha...' });
    });
  });

  it('moves selected items to a project without replacing other assignments', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-1',
          title: 'Project Item',
          timestamp: Date.now(),
          duration: 12,
          audioPath: 'audio.wav',
          transcriptPath: 'hist-1.json',
          previewText: 'Preview',
          projectId: 'project-1',
        },
      ],
    } as any);

    const { historyService } = await import('../../services/historyService');

    render(<ProjectsView />);

    await screen.findByText('Project Item');
    fireEvent.click(screen.getByRole('button', { name: 'Select' }));
    fireEvent.click(screen.getByRole('button', { name: 'Select hist-1' }));
    fireEvent.click(screen.getByRole('button', { name: 'Assign Project' }));
    fireEvent.click(screen.getByRole('button', { name: 'Target Project' }));
    fireEvent.click(screen.getByRole('option', { name: 'Alpha' }));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));

    await waitFor(() => {
      expect(historyService.updateProjectAssignments).toHaveBeenCalledWith(['hist-1'], 'project-1');
    });
  });

  it('keeps Trash items read-only and supports restore and permanent deletion', async () => {
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-trash',
          title: 'Discarded Item',
          timestamp: Date.now(),
          duration: 12,
          audioPath: 'audio.wav',
          transcriptPath: 'hist-trash.json',
          previewText: 'Preview',
          projectId: 'project-1',
          deletedAt: Date.now(),
        },
      ],
    } as any);
    const { historyService } = await import('../../services/historyService');

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();
    await clickAsync(getButtonByContent('Trash'));

    const historyItem = await screen.findByTestId('history-item-hist-trash');
    expect(historyItem.dataset.loadDisabled).toBe('true');
    expect(historyItem.dataset.renameDisabled).toBe('true');
    expect(screen.queryByRole('button', { name: 'Rename Trash' })).toBeNull();

    fireEvent.contextMenu(historyItem, { clientX: 160, clientY: 220 });
    screen.getByRole('menuitem', { name: 'Restore' });
    screen.getByRole('menuitem', { name: 'Delete Permanently' });
    expect(screen.queryByRole('menuitem', { name: 'Open' })).toBeNull();

    fireEvent.click(screen.getByRole('menuitem', { name: 'Restore' }));
    await waitFor(() => {
      expect(historyService.restoreRecordings).toHaveBeenCalledWith(['hist-trash']);
    });
    await waitFor(() => {
      expect(screen.queryByRole('menu')).toBeNull();
    });

    fireEvent.contextMenu(screen.getByTestId('history-item-hist-trash'), {
      clientX: 160,
      clientY: 220,
    });
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete Permanently' }));
    await waitFor(() => {
      expect(historyService.purgeRecordings).toHaveBeenCalledWith(['hist-trash']);
    });
  });

  it('empties every item currently in Trash', async () => {
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-trash-a',
          title: 'Discarded A',
          timestamp: Date.now(),
          duration: 12,
          audioPath: 'audio-a.wav',
          transcriptPath: 'hist-trash-a.json',
          previewText: 'Preview',
          deletedAt: Date.now(),
        },
        {
          id: 'hist-trash-b',
          title: 'Discarded B',
          timestamp: Date.now() - 1,
          duration: 12,
          audioPath: 'audio-b.wav',
          transcriptPath: 'hist-trash-b.json',
          previewText: 'Preview',
          deletedAt: Date.now(),
        },
      ],
    } as any);
    const { historyService } = await import('../../services/historyService');

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();
    await clickAsync(getButtonByContent('Trash'));

    await screen.findByTestId('history-item-hist-trash-a');
    fireEvent.click(screen.getByRole('button', { name: 'Empty Trash' }));

    await waitFor(() => {
      expect(historyService.purgeRecordings).toHaveBeenCalledWith(['hist-trash-a', 'hist-trash-b']);
    });
  });

  it('supports bulk delete and opening the file directory from the workspace toolbar', async () => {
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-project',
          title: 'Project Item',
          timestamp: Date.now(),
          duration: 12,
          audioPath: 'audio.wav',
          transcriptPath: 'hist-project.json',
          previewText: 'Preview',
          projectId: 'project-1',
        },
      ],
    } as any);

    const { historyService } = await import('../../services/historyService');

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    await clickAsync(getButtonByContent('All Items'));
    await waitFor(() => {
      screen.getByRole('button', { name: 'Project Item' });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Select' }));
    fireEvent.click(screen.getByRole('button', { name: 'Select hist-project' }));
    await clickAsync(screen.getByRole('button', { name: 'Delete' }));

    await waitFor(() => {
      expect(historyService.deleteRecordings).toHaveBeenCalledWith(['hist-project']);
    });

    fireEvent.click(screen.getByRole('button', { name: 'Open File Directory' }));
    expect(historyService.openHistoryFolder).toHaveBeenCalled();
  });

  it('directly purges multiple items when direct delete checkbox is checked during bulk delete', async () => {
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-project-1',
          title: 'Project Item 1',
          timestamp: Date.now(),
          duration: 12,
          audioPath: 'audio-1.wav',
          transcriptPath: 'hist-project-1.json',
          previewText: 'Preview 1',
          projectId: 'project-1',
        },
      ],
    } as any);

    const { historyService } = await import('../../services/historyService');
    const checkboxConfirmSpy = vi.fn().mockResolvedValue({ confirmed: true, checked: true });
    useDialogStore.setState({
      ...useDialogStore.getState(),
      checkboxConfirm: checkboxConfirmSpy,
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    await clickAsync(getButtonByContent('All Items'));
    await waitFor(() => {
      screen.getByRole('button', { name: 'Project Item 1' });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Select' }));
    fireEvent.click(screen.getByRole('button', { name: 'Select hist-project-1' }));
    await clickAsync(screen.getByRole('button', { name: 'Delete' }));

    await waitFor(() => {
      expect(checkboxConfirmSpy).toHaveBeenCalledWith(
        'Move 1 items to Trash?',
        expect.objectContaining({
          title: 'Move to Trash',
          confirmLabel: 'Move to Trash',
          variant: 'error',
          checkbox: expect.objectContaining({
            label: 'Directly delete permanently (bypass Trash)',
            checkedConfirmLabel: 'Delete Permanently',
            checkedNotice: 'This will permanently delete the records and cannot be undone.',
          }),
        })
      );
    });

    await waitFor(() => {
      expect(historyService.purgeRecordings).toHaveBeenCalledWith(['hist-project-1']);
      expect(historyService.deleteRecordings).not.toHaveBeenCalled();
    });
  });

  it('does not delete multiple items when bulk delete confirmation is cancelled', async () => {
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-project-1',
          title: 'Project Item 1',
          timestamp: Date.now(),
          duration: 12,
          audioPath: 'audio-1.wav',
          transcriptPath: 'hist-project-1.json',
          previewText: 'Preview 1',
          projectId: 'project-1',
        },
      ],
    } as any);

    const { historyService } = await import('../../services/historyService');
    const checkboxConfirmSpy = vi.fn().mockResolvedValue({ confirmed: false, checked: false });
    useDialogStore.setState({
      ...useDialogStore.getState(),
      checkboxConfirm: checkboxConfirmSpy,
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    await clickAsync(getButtonByContent('All Items'));
    await waitFor(() => {
      screen.getByRole('button', { name: 'Project Item 1' });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Select' }));
    fireEvent.click(screen.getByRole('button', { name: 'Select hist-project-1' }));
    await clickAsync(screen.getByRole('button', { name: 'Delete' }));

    await waitFor(() => {
      expect(checkboxConfirmSpy).toHaveBeenCalled();
    });

    expect(historyService.purgeRecordings).not.toHaveBeenCalled();
    expect(historyService.deleteRecordings).not.toHaveBeenCalled();
  });

  it('searches, filters, and sorts only within the current browse scope', async () => {
    const now = Date.now();
    useProjectStore.setState({ activeProjectId: 'project-1' });
    const items = [
      {
        id: 'hist-recording',
        title: 'Client Call',
        timestamp: now - 2 * 24 * 60 * 60 * 1000,
        duration: 180,
        audioPath: 'audio-1.wav',
        transcriptPath: 'hist-recording.json',
        previewText: 'Quarterly planning',
        searchContent: 'Quarterly roadmap follow up',
        type: 'recording',
        projectId: 'project-1',
      },
      {
        id: 'hist-batch-old',
        title: 'Imported Deck',
        timestamp: now - 10 * 24 * 60 * 60 * 1000,
        duration: 320,
        audioPath: 'audio-2.wav',
        transcriptPath: 'hist-batch-old.json',
        previewText: 'Slides transcript',
        searchContent: 'Deck transcript import',
        type: 'batch',
        projectId: 'project-1',
      },
      {
        id: 'hist-batch-recent',
        title: 'Workshop Import',
        timestamp: now - 24 * 60 * 60 * 1000,
        duration: 240,
        audioPath: 'audio-3.wav',
        transcriptPath: 'hist-batch-recent.json',
        previewText: 'Workshop notes',
        searchContent: 'Training import summary',
        type: 'batch',
        projectId: 'project-1',
      },
      {
        id: 'hist-inbox',
        title: 'Inbox Item',
        timestamp: now,
        duration: 60,
        audioPath: 'audio-4.wav',
        transcriptPath: 'hist-inbox.json',
        previewText: 'Inbox only',
        searchContent: 'Should never appear',
        type: 'recording',
        projectId: null,
      },
    ];
    useHistoryStore.setState({ items } as any);
    const projectItems = items.filter((item) => item.projectId === 'project-1');
    workspaceQueryBackendMock.impl = ({ query, filterType, dateFilter }) => {
      if (query === 'roadmap') {
        return buildWorkspaceQueryResult({
          filteredItems: [items[0]],
          scopedItems: projectItems,
          allItems: items,
          searchMatchByItemId: {
            'hist-recording': makeSearchMatch('Quarterly roadmap follow up'),
          },
        });
      }

      if (filterType === 'batch' && dateFilter === 'week') {
        return buildWorkspaceQueryResult({
          filteredItems: [items[2]],
          scopedItems: projectItems,
          allItems: items,
        });
      }

      if (filterType === 'batch') {
        return buildWorkspaceQueryResult({
          filteredItems: [items[1], items[2]],
          scopedItems: projectItems,
          allItems: items,
        });
      }

      return buildWorkspaceQueryResult({
        filteredItems: projectItems,
        scopedItems: projectItems,
        allItems: items,
      });
    };

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.change(screen.getByRole('textbox', { name: 'Search in Alpha...' }), {
      target: { value: 'roadmap' },
    });

    await waitFor(() => {
      screen.getByText('Client Call');
      expect(screen.queryByText('Imported Deck')).toBeNull();
      screen.getByText('Query roadmap');
      screen.getByText(/Snippet Quarterly roadmap follow up/i);
      expect(screen.queryByText('Inbox Item')).toBeNull();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Clear search' }));

    openFilterMenu();
    selectDropdownOption('Filter by type', 'Batch imports');
    await waitFor(() => {
      expect(screen.getAllByText(/Batch imports/i).length).toBeGreaterThan(0);
      expect(screen.queryByText('Client Call')).toBeNull();
      screen.getByText('Imported Deck');
      screen.getByText('Workshop Import');
    });

    openFilterMenu();
    selectDropdownOption('Filter by date', 'Last 7 days');
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Filter' }).textContent).toContain('2');
      expect(screen.queryByText('Imported Deck')).toBeNull();
      screen.getByText('Workshop Import');
    });

    selectDropdownOption('Sort items', 'Title A-Z');
    await waitFor(() => {
      const orderedItems = screen
        .getAllByTestId(/history-item-/)
        .map((item) => item.textContent || '');
      expect(orderedItems[0]).toContain('Workshop Import');
    });
  });

  it('opens the filter popover and clears active filters without affecting sort controls', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    const items = [
      {
        id: 'hist-recording',
        title: 'Client Call',
        timestamp: Date.now() - 2 * 24 * 60 * 60 * 1000,
        duration: 180,
        audioPath: 'audio-1.wav',
        transcriptPath: 'hist-recording.json',
        previewText: 'Quarterly planning',
        searchContent: 'Quarterly roadmap follow up',
        type: 'recording',
        projectId: 'project-1',
      },
      {
        id: 'hist-batch',
        title: 'Workshop Import',
        timestamp: Date.now() - 24 * 60 * 60 * 1000,
        duration: 240,
        audioPath: 'audio-2.wav',
        transcriptPath: 'hist-batch.json',
        previewText: 'Workshop notes',
        searchContent: 'Training import summary',
        type: 'batch',
        projectId: 'project-1',
      },
    ];
    useHistoryStore.setState({ items } as any);
    workspaceQueryBackendMock.impl = ({ filterType }) =>
      buildWorkspaceQueryResult({
        filteredItems: filterType === 'batch' ? [items[1]] : items,
        scopedItems: items,
        allItems: items,
      });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    const filterBtn = screen.getByRole('button', { name: 'Filter' });
    expect(filterBtn.className).toContain('btn-ghost');
    expect(filterBtn.className).not.toContain('btn-secondary');

    openFilterMenu();
    screen.getByText('Refine the current workspace view by type or time.');

    selectDropdownOption('Filter by type', 'Batch imports');
    await waitFor(() => {
      expect(screen.queryByText('Client Call')).toBeNull();
      expect(screen.getAllByText(/Batch imports/i).length).toBeGreaterThan(0);
    });

    openFilterMenu();
    fireEvent.click(screen.getByRole('button', { name: 'Clear filters' }));

    screen.getByText(/All items/i);
    await waitFor(() => {
      screen.getByText('Client Call');
    });
    screen.getByRole('button', { name: 'Sort items' });
  });

  it('keeps the filter popover open when selecting a dropdown option via mousedown', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    const filterBtn = screen.getByRole('button', { name: 'Filter' });
    expect(filterBtn.className).toContain('btn-ghost');
    expect(filterBtn.className).not.toContain('btn-secondary');

    openFilterMenu();
    expect(screen.getByRole('dialog', { name: 'Filter' })).toBeTruthy();

    // Open "Filter by type" dropdown
    fireEvent.click(screen.getByRole('button', { name: 'Filter by type' }));
    const option = screen.getByRole('option', { name: 'Recordings' });

    // mousedown on portaled dropdown item should NOT close filter dialog
    fireEvent.mouseDown(option);
    expect(screen.getByRole('dialog', { name: 'Filter' })).toBeTruthy();

    // Click applies selection and filter popover remains open
    fireEvent.click(option);
    expect(screen.getByRole('dialog', { name: 'Filter' })).toBeTruthy();
  });

  it('focuses the workspace search with Ctrl+F when the detail pane is not focused', async () => {
    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    const input = screen.getByRole('textbox', { name: 'Search Inbox...' });
    fireEvent.keyDown(window, { key: 'f', ctrlKey: true });

    expect(document.activeElement).toBe(input);
  });

  it('does not steal Ctrl+F when focus is already inside the detail pane', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-project',
          title: 'Project Item',
          timestamp: Date.now(),
          duration: 120,
          audioPath: 'audio-1.wav',
          transcriptPath: 'hist-project.json',
          previewText: 'Roadmap preview',
          searchContent: 'Roadmap preview',
          type: 'recording',
          projectId: 'project-1',
        },
      ],
    } as any);

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();
    const item = await screen.findByRole('button', { name: 'Project Item' });
    fireEvent.click(item);
    await waitFor(() => {
      expect(getDetailPlaceholder()).not.toBeNull();
    });

    const detailHost = document.createElement('div');
    detailHost.className = 'projects-detail-pane';
    const detailButton = document.createElement('button');
    detailButton.textContent = 'Detail Focus';
    detailHost.appendChild(detailButton);
    document.body.appendChild(detailHost);
    detailButton.focus();
    fireEvent.keyDown(window, { key: 'f', ctrlKey: true });

    expect(document.activeElement).toBe(detailButton);
    detailHost.remove();
  });

  it('navigates workspace search results with arrow keys and opens the active result on Enter', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-1',
          title: 'Alpha Plan',
          timestamp: Date.now(),
          duration: 120,
          audioPath: 'audio-1.wav',
          transcriptPath: 'hist-1.json',
          previewText: 'Roadmap preview',
          searchContent: 'Roadmap preview',
          type: 'recording',
          projectId: 'project-1',
        },
        {
          id: 'hist-2',
          title: 'Beta Plan',
          timestamp: Date.now() - 1000,
          duration: 90,
          audioPath: 'audio-2.wav',
          transcriptPath: 'hist-2.json',
          previewText: 'Roadmap notes',
          searchContent: 'Roadmap notes',
          type: 'recording',
          projectId: 'project-1',
        },
      ],
    } as any);

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    const input = screen.getByRole('textbox', { name: 'Search in Alpha...' });
    fireEvent.change(input, { target: { value: 'roadmap' } });
    await waitFor(() => {
      screen.getByTestId('history-item-hist-1');
    });
    fireEvent.keyDown(input, { key: 'ArrowDown' });

    expect(screen.getByTestId('history-item-hist-1').getAttribute('data-keyboard-active')).toBe(
      'true'
    );

    fireEvent.keyDown(input, { key: 'ArrowDown' });
    expect(screen.getByTestId('history-item-hist-2').getAttribute('data-keyboard-active')).toBe(
      'true'
    );

    fireEvent.keyDown(input, { key: 'Enter' });

    await waitFor(() => {
      expect(getDetailPlaceholder()).not.toBeNull();
      expect(useTranscriptStore.getState().sourceHistoryId).toBe('hist-2');
    });
  });

  it('refreshes workspace search results and snippets immediately after a transcript metadata sync', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    const item = {
      id: 'hist-1',
      title: 'Alpha Plan',
      timestamp: Date.now(),
      duration: 120,
      audioPath: 'audio-1.wav',
      transcriptPath: 'hist-1.json',
      previewText: 'Meeting notes',
      searchContent: 'Meeting notes',
      type: 'recording',
      projectId: 'project-1',
    };
    useHistoryStore.setState({ items: [item] } as any);
    let roadmapQueryCount = 0;
    workspaceQueryBackendMock.impl = ({ query }, currentItems) => {
      if (query === 'roadmap') {
        roadmapQueryCount += 1;
        if (roadmapQueryCount === 1) {
          return buildWorkspaceQueryResult({
            filteredItems: [],
            scopedItems: currentItems,
            allItems: currentItems,
          });
        }

        return buildWorkspaceQueryResult({
          filteredItems: currentItems,
          scopedItems: currentItems,
          allItems: currentItems,
          searchMatchByItemId: {
            'hist-1': makeSearchMatch('Fresh roadmap notes...'),
          },
        });
      }

      return buildWorkspaceQueryResult({
        filteredItems: currentItems,
        scopedItems: currentItems,
        allItems: currentItems,
      });
    };

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    const input = screen.getByRole('textbox', { name: 'Search in Alpha...' });
    fireEvent.change(input, { target: { value: 'roadmap' } });

    await waitFor(() => {
      screen.getByText('No matching items');
    });

    await act(async () => {
      await useHistoryStore
        .getState()
        .updateTranscript('hist-1', [
          { id: 'seg-1', start: 0, end: 1, text: 'Fresh roadmap notes', isFinal: true },
        ]);
    });

    await waitFor(() => {
      expect(screen.queryByText('No matching items')).toBeNull();
      screen.getByRole('button', { name: 'Alpha Plan' });
      screen.getByText('Snippet Fresh roadmap notes...');
    });
  });

  it('disables active-result keyboard navigation while selection mode is enabled', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-1',
          title: 'Alpha Plan',
          timestamp: Date.now(),
          duration: 120,
          audioPath: 'audio-1.wav',
          transcriptPath: 'hist-1.json',
          previewText: 'Roadmap preview',
          searchContent: 'Roadmap preview',
          type: 'recording',
          projectId: 'project-1',
        },
      ],
    } as any);

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.click(screen.getByRole('button', { name: 'Select' }));
    const input = screen.getByRole('textbox', { name: 'Search in Alpha...' });
    fireEvent.change(input, { target: { value: 'roadmap' } });
    await waitFor(() => {
      screen.getByTestId('history-item-hist-1');
    });
    fireEvent.keyDown(input, { key: 'ArrowDown' });

    expect(screen.getByTestId('history-item-hist-1').getAttribute('data-keyboard-active')).toBe(
      'false'
    );
  });

  it('clears the query on first Escape and blurs the search box on second Escape', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-1',
          title: 'Alpha Plan',
          timestamp: Date.now(),
          duration: 120,
          audioPath: 'audio-1.wav',
          transcriptPath: 'hist-1.json',
          previewText: 'Roadmap preview',
          searchContent: 'Roadmap preview',
          type: 'recording',
          projectId: 'project-1',
        },
      ],
    } as any);

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    const input = screen.getByRole('textbox', { name: 'Search in Alpha...' }) as HTMLInputElement;
    input.focus();
    fireEvent.change(input, { target: { value: 'roadmap' } });
    fireEvent.keyDown(input, { key: 'Escape' });

    expect(input.value).toBe('');
    expect(document.activeElement).toBe(input);

    fireEvent.keyDown(input, { key: 'Escape' });
    expect(document.activeElement).not.toBe(input);
  });

  it('shows a no-results state and trims hidden selections without dropping the open detail pane', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });
    const items = [
      {
        id: 'hist-1',
        title: 'Project Item',
        timestamp: Date.now() - 500,
        duration: 120,
        audioPath: 'audio-1.wav',
        transcriptPath: 'hist-1.json',
        previewText: 'Preview',
        searchContent: 'Preview',
        type: 'recording',
        projectId: 'project-1',
      },
      {
        id: 'hist-2',
        title: 'Batch Item',
        timestamp: Date.now() - 1000,
        duration: 360,
        audioPath: 'audio-2.wav',
        transcriptPath: 'hist-2.json',
        previewText: 'Batch preview',
        searchContent: 'Batch preview',
        type: 'batch',
        projectId: 'project-1',
      },
    ];
    useHistoryStore.setState({ items } as any);
    workspaceQueryBackendMock.impl = ({ query }) =>
      buildWorkspaceQueryResult({
        filteredItems: query === 'missing item' ? [] : items,
        scopedItems: items,
        allItems: items,
      });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.click(screen.getByRole('button', { name: 'Select' }));
    fireEvent.click(screen.getByRole('button', { name: 'Select hist-1' }));

    fireEvent.change(screen.getByRole('textbox', { name: 'Search in Alpha...' }), {
      target: { value: 'missing item' },
    });

    await waitFor(() => {
      screen.getByText('No matching items');
      expect(screen.queryByText('No items in this workspace yet.')).toBeNull();
      expect(screen.getByRole('button', { name: 'Assign Project' }).hasAttribute('disabled')).toBe(
        true
      );
    });

    fireEvent.click(screen.getByRole('button', { name: 'Clear filters' }));
    await waitFor(() => {
      screen.getByRole('button', { name: 'Project Item' });
    });
  });

  it('navigates to create mode when clicking a draft item without opening detail pane in projects', async () => {
    const setModeSpy = vi.fn();
    useTranscriptRuntimeStore.setState({ setMode: setModeSpy });
    useHistoryStore.setState({
      items: [
        {
          id: 'live-draft-1',
          title: 'Live Recording Draft',
          timestamp: Date.now(),
          duration: 30,
          audioPath: 'draft.wav',
          transcriptPath: 'live-draft-1.json',
          previewText: 'Draft recording',
          type: 'recording',
          projectId: null,
          status: 'draft',
          draftSource: 'live_record',
        },
        {
          id: 'batch-draft-1',
          title: 'Batch Draft',
          timestamp: Date.now() - 1000,
          duration: 45,
          audioPath: 'batch.wav',
          transcriptPath: 'batch-draft-1.json',
          previewText: 'Draft import',
          type: 'batch',
          projectId: null,
          status: 'draft',
        },
      ],
    } as any);

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    // Click live draft -> switches to create mode with live focus and binds the draft session
    await clickAsync(screen.getByRole('button', { name: 'Live Recording Draft' }));
    expect(setModeSpy).toHaveBeenCalledWith('create', 'live');
    expect(getDetailPlaceholder()).toBeNull();
    await waitFor(() => {
      expect(useTranscriptStore.getState().sourceHistoryId).toBe('live-draft-1');
    });

    // Click batch draft -> switches to create mode with batch focus and binds the draft session
    await clickAsync(screen.getByRole('button', { name: 'Batch Draft' }));
    expect(setModeSpy).toHaveBeenCalledWith('create', 'batch');
    expect(getDetailPlaceholder()).toBeNull();
    await waitFor(() => {
      expect(useTranscriptStore.getState().sourceHistoryId).toBe('batch-draft-1');
    });
  });

  it('keeps projects-main visible during background recording and allows opening completed records', async () => {
    useHistoryStore.setState({
      items: [
        {
          id: 'live-draft-1',
          title: 'Live Recording Draft',
          timestamp: Date.now(),
          duration: 15,
          audioPath: 'live.wav',
          transcriptPath: 'live-draft-1.json',
          previewText: 'Draft recording',
          type: 'recording',
          projectId: null,
          status: 'draft',
          draftSource: 'live_record',
        },
        {
          id: 'hist-completed',
          title: 'Completed Call',
          timestamp: Date.now() - 5000,
          duration: 120,
          audioPath: 'completed.wav',
          transcriptPath: 'hist-completed.json',
          previewText: 'Meeting notes',
          type: 'recording',
          projectId: null,
          status: 'complete',
        },
      ],
    } as any);

    useTranscriptStore.setState({
      isRecording: true,
      recordingSessionId: 'live-draft-1',
      activeSessionId: 'live-draft-1',
      sessions: {
        default: { ...DEFAULT_SESSION_DATA },
        'live-draft-1': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: 'live-draft-1',
          segments: [
            { id: 'seg-1', text: 'Live transcription...', start: 0, end: 1, isFinal: false },
          ],
        },
      },
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    // 1. Verify projects-main list is visible, NOT detail pane, and in-progress recording is excluded from list
    expect(document.querySelector('.projects-main')).not.toBeNull();
    expect(getDetailPlaceholder()).toBeNull();
    expect(screen.queryByRole('button', { name: 'Live Recording Draft' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Completed Call' })).not.toBeNull();
    // 2. Open completed record in projects
    await clickAsync(screen.getByRole('button', { name: 'Completed Call' }));

    // 3. Verify detail pane renders for the completed item
    await waitFor(() => {
      expect(getDetailPlaceholder()).not.toBeNull();
      expect(useTranscriptStore.getState().sourceHistoryId).toBe('hist-completed');
    });

    // 4. Close completed record -> returns to projects-main
    await clickAsync(screen.getByRole('button', { name: 'Close' }));
    await waitFor(() => {
      expect(getDetailPlaceholder()).toBeNull();
      expect(document.querySelector('.projects-main')).not.toBeNull();
    });

    // 5. Verify background recording segments were NOT wiped out by projects interactions
    expect(useTranscriptStore.getState().sessions['live-draft-1'].segments).toHaveLength(1);
    expect(useTranscriptStore.getState().sessions['live-draft-1'].segments[0].text).toBe(
      'Live transcription...'
    );
  });

  it('allows switching browseScope during background recording without mutating activeProjectId', async () => {
    vi.mocked(projectService.setActiveProjectId).mockClear();
    const items: HistoryItemType[] = [
      {
        id: 'live-draft-1',
        title: 'Live Recording Draft',
        timestamp: Date.now(),
        duration: 30,
        audioPath: 'draft.wav',
        transcriptPath: 'live-draft-1.json',
        previewText: 'Live recording in progress',
        type: 'recording',
        projectId: null,
        status: 'draft',
        draftSource: 'live_record',
      },
      {
        id: 'hist-completed',
        title: 'Completed Call',
        timestamp: Date.now() - 5000,
        duration: 120,
        audioPath: 'completed.wav',
        transcriptPath: 'hist-completed.json',
        previewText: 'Meeting notes',
        type: 'recording',
        projectId: null,
        status: 'complete',
      },
    ];
    useHistoryStore.setState({ items });

    useTranscriptStore.setState({
      isRecording: true,
      recordingSessionId: 'live-draft-1',
      activeSessionId: 'live-draft-1',
      sessions: {
        default: { ...DEFAULT_SESSION_DATA },
        'live-draft-1': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: 'live-draft-1',
          segments: [
            { id: 'seg-1', text: 'Live transcription...', start: 0, end: 1, isFinal: false },
          ],
        },
      },
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    // 1. Open completed record in projects detail
    await clickAsync(screen.getByRole('button', { name: 'Completed Call' }));
    await waitFor(() => {
      expect(useTranscriptStore.getState().sourceHistoryId).toBe('hist-completed');
    });

    vi.mocked(projectService.setActiveProjectId).mockClear();

    // 2. Switch browse scope to Alpha while recording in background
    await clickAsync(getButtonByContent('Alpha'));

    expect(screen.getByRole('heading', { name: 'Alpha' })).toBeDefined();
    expect(projectService.setActiveProjectId).not.toHaveBeenCalled();
    expect(useTranscriptStore.getState().sessions['live-draft-1']?.segments[0]?.text).toBe(
      'Live transcription...'
    );
  });

  it('preserves Create tab session when switching browse scope with no Projects detail open', async () => {
    useTranscriptStore.setState({
      mode: 'projects',
      activeSessionId: 'create-1',
      createLiveSessionId: 'create-1',
      sessions: {
        default: { ...DEFAULT_SESSION_DATA },
        'create-1': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: 'create-1',
          segments: [{ id: 'seg-c1', text: 'Create draft text', start: 0, end: 1, isFinal: true }],
        },
      },
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    await clickAsync(getButtonByContent('Alpha'));

    expect(useTranscriptStore.getState().sessions['create-1'].segments).toHaveLength(1);
    expect(useTranscriptStore.getState().sessions['create-1'].segments[0].text).toBe(
      'Create draft text'
    );
  });

  it('keeps Open, Project Settings, Set as Active, and selection mode unlocked during background recording while disabling delete only for active recording project', async () => {
    useProjectStore.setState({
      projects: [
        {
          id: 'project-1',
          name: 'Alpha',
          description: 'Project alpha',
          icon: '🧪',
          createdAt: 1,
          updatedAt: 1,
        },
        {
          id: 'project-2',
          name: 'Beta',
          description: 'Project beta',
          icon: '🎯',
          createdAt: 2,
          updatedAt: 2,
        },
      ],
    });
    const items: HistoryItemType[] = [
      {
        id: 'live-draft-1',
        title: 'Live Recording Draft',
        timestamp: Date.now(),
        duration: 30,
        audioPath: 'draft.wav',
        transcriptPath: 'live-draft-1.json',
        previewText: 'Live recording in progress',
        type: 'recording',
        projectId: 'project-1',
        status: 'draft',
        draftSource: 'live_record',
      },
      {
        id: 'hist-completed',
        title: 'Completed Call',
        timestamp: Date.now() - 5000,
        duration: 120,
        audioPath: 'completed.wav',
        transcriptPath: 'hist-completed.json',
        previewText: 'Meeting notes',
        type: 'recording',
        projectId: null,
        status: 'complete',
      },
    ];
    useHistoryStore.setState({ items });

    useTranscriptStore.setState({
      isRecording: true,
      recordingSessionId: 'live-draft-1',
      activeSessionId: 'live-draft-1',
      sessions: {
        default: { ...DEFAULT_SESSION_DATA },
        'live-draft-1': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: 'live-draft-1',
          projectId: 'project-1',
          segments: [
            { id: 'seg-1', text: 'Live transcription...', start: 0, end: 1, isFinal: false },
          ],
        },
      },
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    // Open and close a completed record
    await clickAsync(await screen.findByRole('button', { name: 'Completed Call' }));
    await waitFor(() => {
      expect(getDetailPlaceholder()).not.toBeNull();
    });
    await clickAsync(await screen.findByRole('button', { name: 'Close' }));
    await waitFor(() => {
      expect(getDetailPlaceholder()).toBeNull();
    });

    expect((screen.getByRole('button', { name: 'Select' }) as HTMLButtonElement).disabled).toBe(
      false
    );

    // Alpha owns the live recording: Open/Settings/Set as Active stay enabled, Delete is disabled
    fireEvent.contextMenu(getButtonByContent('Alpha'), { clientX: 80, clientY: 120 });
    expect((screen.getByRole('menuitem', { name: 'Open' }) as HTMLButtonElement).disabled).toBe(
      false
    );
    expect(
      (screen.getByRole('menuitem', { name: 'Set as Active' }) as HTMLButtonElement).disabled
    ).toBe(false);
    expect(
      (screen.getByRole('menuitem', { name: 'Project Settings' }) as HTMLButtonElement).disabled
    ).toBe(false);
    expect(
      (screen.getByRole('menuitem', { name: 'Delete Project' }) as HTMLButtonElement).disabled
    ).toBe(true);

    // Idle Beta remains fully deletable
    fireEvent.contextMenu(getButtonByContent('Beta'), { clientX: 80, clientY: 160 });
    expect(
      (screen.getByRole('menuitem', { name: 'Delete Project' }) as HTMLButtonElement).disabled
    ).toBe(false);
  });

  it('keeps Set as Active enabled in project and Inbox rail context menus during active recording', async () => {
    useProjectStore.setState({ activeProjectId: null });
    useTranscriptStore.setState({
      isRecording: true,
      recordingSessionId: 'live-draft-1',
      activeSessionId: 'live-draft-1',
      sessions: {
        default: { ...DEFAULT_SESSION_DATA },
        'live-draft-1': { ...DEFAULT_SESSION_DATA, sourceHistoryId: 'live-draft-1' },
      },
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(getButtonByContent('Alpha'), { clientX: 80, clientY: 120 });
    const setAlphaActive = screen.getByRole('menuitem', {
      name: 'Set as Active',
    }) as HTMLButtonElement;
    expect(setAlphaActive.disabled).toBe(false);
    await clickAsync(setAlphaActive);
    expect(useProjectStore.getState().activeProjectId).toBe('project-1');

    fireEvent.contextMenu(getButtonByContent('Inbox'), { clientX: 40, clientY: 90 });
    const setInboxActive = screen.getByRole('menuitem', {
      name: 'Set as Active',
    }) as HTMLButtonElement;
    expect(setInboxActive.disabled).toBe(false);
    await clickAsync(setInboxActive);
    expect(useProjectStore.getState().activeProjectId).toBeNull();
  });

  it('opens historical live_record drafts in the Projects detail pane when another live recording is active', async () => {
    vi.mocked(historyService.loadTranscript).mockResolvedValueOnce([
      { id: 'old-seg-1', text: 'Historical draft segment', start: 0, end: 1, isFinal: true },
    ]);
    useHistoryStore.setState({
      items: [
        {
          id: 'live-draft-1',
          title: 'Active Live Recording',
          timestamp: Date.now(),
          duration: 15,
          audioPath: 'active.wav',
          transcriptPath: 'live-draft-1.json',
          previewText: 'Recording now',
          type: 'recording',
          projectId: null,
          status: 'draft',
          draftSource: 'live_record',
        },
        {
          id: 'old-live-draft',
          title: 'Old Live Draft',
          timestamp: Date.now() - 5000,
          duration: 45,
          audioPath: 'old-draft.wav',
          transcriptPath: 'old-live-draft.json',
          previewText: 'Interrupted earlier',
          type: 'recording',
          projectId: null,
          status: 'draft',
          draftSource: 'live_record',
        },
      ],
    } as any);

    useTranscriptStore.setState({
      mode: 'projects',
      isRecording: true,
      recordingSessionId: 'live-draft-1',
      activeSessionId: 'live-draft-1',
      sessions: {
        default: { ...DEFAULT_SESSION_DATA },
        'live-draft-1': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: 'live-draft-1',
          segments: [
            { id: 'rec-1', text: 'Live still streaming', start: 0, end: 1, isFinal: false },
          ],
        },
      },
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    await clickAsync(screen.getByRole('button', { name: 'Old Live Draft' }));

    await waitFor(() => {
      expect(getDetailPlaceholder()).not.toBeNull();
    });
    expect(useTranscriptStore.getState().mode).toBe('projects');
    expect(useTranscriptStore.getState().recordingSessionId).toBe('live-draft-1');
    expect(useTranscriptStore.getState().activeSessionId).toBe('old-live-draft');
    expect(useTranscriptStore.getState().sessions['live-draft-1'].segments[0].text).toBe(
      'Live still streaming'
    );
  });

  it('flushes pending autosave before reloading from disk without flashing saved status', async () => {
    vi.mocked(historyService.commitTranscriptEdit).mockResolvedValue({
      status: 'committed',
      hash: 'next-hash',
    } as any);
    vi.mocked(historyService.loadTranscript).mockResolvedValue([
      { id: 'seg-1', text: 'Flushed edit', start: 0, end: 1, isFinal: true },
    ]);

    useHistoryStore.setState({
      items: [
        {
          id: 'hist-shared',
          title: 'Shared Doc',
          timestamp: Date.now(),
          duration: 30,
          audioPath: 'shared.wav',
          transcriptPath: 'hist-shared.json',
          previewText: 'Original',
          type: 'batch',
          projectId: null,
          status: 'complete',
        },
      ],
    } as any);

    useTranscriptStore.setState({
      mode: 'projects',
      activeSessionId: 'batch-slot-1',
      sessions: {
        default: { ...DEFAULT_SESSION_DATA },
        'batch-slot-1': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: 'hist-shared',
          segments: [{ id: 'seg-1', text: 'Original', start: 0, end: 1, isFinal: true }],
        },
      },
    });

    transcriptAutoSaveRuntime.rebaseline('hist-shared', [
      { id: 'seg-1', text: 'Original', start: 0, end: 1, isFinal: true },
    ]);
    transcriptAutoSaveRuntime.start();
    try {
      useTranscriptStore.getState().updateSegment('seg-1', { text: 'Flushed edit' });
      expect(transcriptAutoSaveRuntime.hasPendingWork('hist-shared')).toBe(true);

      render(<ProjectsView />);
      await waitForInitialHistoryLoad();

      await clickAsync(screen.getByRole('button', { name: 'Shared Doc' }));

      await waitFor(() => {
        expect(historyService.commitTranscriptEdit).toHaveBeenCalledWith(
          'hist-shared',
          expect.any(String),
          expect.any(Array),
          [expect.objectContaining({ text: 'Flushed edit' })]
        );
      });
      const commitOrder = vi.mocked(historyService.commitTranscriptEdit).mock
        .invocationCallOrder[0];
      const loadOrder = vi.mocked(historyService.loadTranscript).mock.invocationCallOrder[0];
      expect(commitOrder).toBeLessThan(loadOrder);
      expect(useTranscriptStore.getState().autoSaveStates['hist-shared']).toBeUndefined();
    } finally {
      transcriptAutoSaveRuntime.stop();
    }
  });

  it('excludes hidden live recording draft from summary chips while keeping selection mode unlocked on recording start', async () => {
    const items: HistoryItemType[] = [
      {
        id: 'live-draft-1',
        title: 'Live Recording Draft',
        timestamp: Date.now(),
        duration: 30,
        audioPath: 'draft.wav',
        transcriptPath: 'live-draft-1.json',
        previewText: 'Live recording',
        type: 'recording',
        projectId: null,
        status: 'draft',
        draftSource: 'live_record',
      },
      {
        id: 'hist-rec-1',
        title: 'Completed Call',
        timestamp: Date.now() - 1000,
        duration: 60,
        audioPath: 'call.wav',
        transcriptPath: 'hist-rec-1.json',
        previewText: 'Notes',
        type: 'recording',
        projectId: null,
        status: 'complete',
      },
      {
        id: 'hist-batch-1',
        title: 'Imported Lecture',
        timestamp: Date.now() - 2000,
        duration: 120,
        audioPath: 'lecture.mp3',
        transcriptPath: 'hist-batch-1.json',
        previewText: 'Slides',
        type: 'batch',
        projectId: null,
        status: 'complete',
      },
    ];
    useHistoryStore.setState({ items });

    useTranscriptStore.setState({
      mode: 'projects',
      isRecording: false,
      recordingSessionId: null,
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    await clickAsync(screen.getByRole('button', { name: 'Select' }));
    expect(screen.getByTestId('projects-fab')).toBeTruthy();

    act(() => {
      useTranscriptStore.setState({
        isRecording: true,
        recordingSessionId: 'live-draft-1',
        activeSessionId: 'live-draft-1',
      });
    });

    await waitFor(() => {
      expect(screen.getByTestId('projects-summary-total-items').textContent).toBe('2');
    });
    expect(screen.getByTestId('projects-fab')).toBeTruthy();
    expect(screen.getByTestId('projects-summary-type-split').textContent).toBe(
      '1 recordings / 1 imports'
    );
  });

  it('disables Delete Project button inside Project Settings modal only for the project owning active tasks', async () => {
    useProjectStore.setState({
      activeProjectId: 'project-1',
      projects: [
        {
          id: 'project-1',
          name: 'Alpha',
          description: 'Project alpha',
          icon: '🧪',
          createdAt: 1,
          updatedAt: 1,
        },
        {
          id: 'project-2',
          name: 'Beta',
          description: 'Project beta',
          icon: '🎯',
          createdAt: 2,
          updatedAt: 2,
        },
      ],
    });
    const items: HistoryItemType[] = [
      {
        id: 'live-draft-1',
        title: 'Live Draft',
        timestamp: Date.now(),
        duration: 10,
        audioPath: 'draft.wav',
        transcriptPath: 'live-draft-1.json',
        previewText: 'Live',
        type: 'recording',
        projectId: 'project-1',
        status: 'draft',
        draftSource: 'live_record',
      },
    ];
    useHistoryStore.setState({ items });
    useTranscriptStore.setState({
      mode: 'projects',
      isRecording: false,
      recordingSessionId: null,
      sessions: {
        default: { ...DEFAULT_SESSION_DATA },
        'live-draft-1': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: 'live-draft-1',
          projectId: 'project-1',
        },
      },
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(getButtonByContent('Alpha'), { clientX: 80, clientY: 120 });
    await act(async () => {
      fireEvent.click(screen.getByRole('menuitem', { name: 'Project Settings' }));
      await Promise.resolve();
    });

    const deleteButton = (await screen.findByRole('button', {
      name: 'Delete Project',
    })) as HTMLButtonElement;
    expect(deleteButton.disabled).toBe(false);

    act(() => {
      useTranscriptStore.setState({
        isRecording: true,
        recordingSessionId: 'live-draft-1',
      });
    });

    await waitFor(() => {
      expect(
        (screen.getByRole('button', { name: 'Delete Project' }) as HTMLButtonElement).disabled
      ).toBe(true);
    });
    const disabledDeleteWrap = screen.getByRole('button', { name: 'Delete Project' })
      .parentElement as HTMLElement;
    fireEvent.focus(disabledDeleteWrap);
    expect(screen.getByRole('tooltip').textContent).toBe(
      'Cannot delete project while tasks in this project are active or queued'
    );

    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    fireEvent.contextMenu(getButtonByContent('Beta'), { clientX: 80, clientY: 160 });
    await act(async () => {
      fireEvent.click(screen.getByRole('menuitem', { name: 'Project Settings' }));
      await Promise.resolve();
    });
    expect(
      (screen.getByRole('button', { name: 'Delete Project' }) as HTMLButtonElement).disabled
    ).toBe(false);
  });

  it('syncs renamed metadata into background sessions and re-binds detail session cleanly on tab activation', async () => {
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-completed',
          title: 'Completed Call',
          timestamp: Date.now() - 1000,
          duration: 60,
          audioPath: 'call.wav',
          transcriptPath: 'hist-completed.json',
          previewText: 'Notes',
          type: 'recording',
          projectId: null,
          status: 'complete',
          icon: 'system:mic',
        },
      ],
    } as any);

    useTranscriptStore.setState({
      mode: 'projects',
      activeSessionId: 'default',
      sessions: {
        default: { ...DEFAULT_SESSION_DATA },
        'batch-slot-1': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: 'hist-completed',
          title: 'Completed Call',
          icon: 'system:mic',
        },
      },
    });

    const view = testingLibraryRender(
      <ContextMenuProvider>
        <ProjectsView isActive={true} />
      </ContextMenuProvider>
    );
    await waitForInitialHistoryLoad();

    await clickAsync(await screen.findByRole('button', { name: 'Rename Completed Call' }));
    const titleInput = await screen.findByDisplayValue('Completed Call');
    fireEvent.change(titleInput, { target: { value: 'Renamed Background Session' } });
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    });

    await waitFor(() => {
      expect(useTranscriptStore.getState().sessions['batch-slot-1'].title).toBe(
        'Renamed Background Session'
      );
    });

    // Open item, switch away to Create ('create-1'), then return -> activeSessionId synchronously re-binds
    await clickAsync(screen.getByRole('button', { name: 'Renamed Background Session' }));
    await waitFor(() => {
      expect(getDetailPlaceholder()).not.toBeNull();
    });

    act(() => {
      useTranscriptStore.setState({
        activeSessionId: 'create-1',
        sessions: {
          ...useTranscriptStore.getState().sessions,
          'create-1': { ...DEFAULT_SESSION_DATA, sourceHistoryId: 'create-1' },
        },
      });
    });
    view.rerender(
      <ContextMenuProvider>
        <ProjectsView isActive={false} />
      </ContextMenuProvider>
    );
    expect(getDetailPlaceholder()).toBeNull();

    view.rerender(
      <ContextMenuProvider>
        <ProjectsView isActive={true} />
      </ContextMenuProvider>
    );
    expect(useTranscriptStore.getState().activeSessionId).toBe('hist-completed');
    expect(getDetailPlaceholder()).not.toBeNull();
  });

  it('ignores stale handleOpenItem loads when rapidly clicking another item or switching tabs away', async () => {
    useHistoryStore.setState({
      items: [
        {
          id: 'hist-slow',
          title: 'Slow Item',
          timestamp: Date.now() - 2000,
          duration: 60,
          audioPath: 'slow.wav',
          transcriptPath: 'hist-slow.json',
          previewText: 'Slow',
          type: 'recording',
          projectId: null,
          status: 'complete',
          icon: 'system:mic',
        },
        {
          id: 'hist-fast',
          title: 'Fast Item',
          timestamp: Date.now() - 1000,
          duration: 60,
          audioPath: 'fast.wav',
          transcriptPath: 'hist-fast.json',
          previewText: 'Fast',
          type: 'recording',
          projectId: null,
          status: 'complete',
          icon: 'system:mic',
        },
      ],
    } as any);

    const slowDeferred = Promise.withResolvers<any[]>();
    vi.mocked(historyService.loadTranscript).mockImplementation(async (id: string) => {
      if (id === 'hist-slow') {
        return slowDeferred.promise;
      }
      return [{ id: 'f-1', start: 0, end: 1, text: 'fast loaded', isFinal: true }];
    });

    useTranscriptStore.setState({ mode: 'projects', activeSessionId: 'default' });
    const view = testingLibraryRender(
      <ContextMenuProvider>
        <ProjectsView isActive={true} />
      </ContextMenuProvider>
    );
    await waitForInitialHistoryLoad();

    // Rapidly click Slow then Fast before Slow finishes loading
    await clickAsync(screen.getByRole('button', { name: 'Slow Item' }));
    await clickAsync(screen.getByRole('button', { name: 'Fast Item' }));

    await waitFor(() => {
      expect(useTranscriptStore.getState().activeSessionId).toBe('hist-fast');
    });

    // Late resolution of Slow must NOT overwrite Fast
    await act(async () => {
      slowDeferred.resolve([{ id: 's-1', start: 0, end: 1, text: 'slow late', isFinal: true }]);
      await Promise.resolve();
    });
    expect(useTranscriptStore.getState().activeSessionId).toBe('hist-fast');

    // Close detail pane so list item is visible again, then click Slow and switch tab away (isActive=false + mode='create')
    await clickAsync(screen.getByRole('button', { name: 'Close' }));
    const tabDeferred = Promise.withResolvers<any[]>();
    vi.mocked(historyService.loadTranscript).mockImplementationOnce(
      async () => tabDeferred.promise
    );
    await clickAsync(screen.getByRole('button', { name: 'Slow Item' }));

    act(() => {
      useTranscriptStore.setState({ mode: 'create', activeSessionId: 'default' });
    });
    view.rerender(
      <ContextMenuProvider>
        <ProjectsView isActive={false} />
      </ContextMenuProvider>
    );

    await act(async () => {
      tabDeferred.resolve([
        { id: 's-2', start: 0, end: 1, text: 'stale tab switch', isFinal: true },
      ]);
      await Promise.resolve();
    });

    expect(useTranscriptStore.getState().mode).toBe('create');
    expect(useTranscriptStore.getState().activeSessionId).toBe('default');
  });

  it('enforces per-project delete protection across recording, batch queue, and task ledger tasks while leaving idle projects deletable', async () => {
    useProjectStore.setState({
      activeProjectId: 'proj-a',
      projects: [
        { id: 'proj-a', name: 'Project A', createdAt: 1, updatedAt: 1 },
        { id: 'proj-b', name: 'Project B', createdAt: 2, updatedAt: 2 },
        { id: 'proj-c', name: 'Project C', createdAt: 3, updatedAt: 3 },
        { id: 'proj-d', name: 'Project D', createdAt: 4, updatedAt: 4 },
      ],
    });
    useTranscriptStore.setState({
      mode: 'projects',
      isRecording: true,
      recordingSessionId: 'rec-a',
      sessions: {
        default: { ...DEFAULT_SESSION_DATA },
        'rec-a': { ...DEFAULT_SESSION_DATA, projectId: 'proj-a' },
      },
    });
    useBatchQueueStore.setState({
      queueItems: [
        {
          id: 'batch-b',
          filename: 'b.wav',
          filePath: '/b.wav',
          status: 'processing',
          progress: 25,
          segments: [],
          projectId: 'proj-b',
        },
      ],
    });
    useTaskLedgerStore.setState({
      tasks: [
        {
          id: 'llm-c',
          kind: 'llmPolish',
          status: 'running',
          title: 'Polish C',
          progress: 10,
          createdAt: 1,
          updatedAt: 1,
          retryable: true,
          cancelable: true,
          recoverable: false,
          projectId: 'proj-c',
        },
      ],
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    for (const name of ['Project A', 'Project B', 'Project C']) {
      fireEvent.contextMenu(getButtonByContent(name), { clientX: 80, clientY: 120 });
      expect(
        (screen.getByRole('menuitem', { name: 'Delete Project' }) as HTMLButtonElement).disabled
      ).toBe(true);
    }

    fireEvent.contextMenu(getButtonByContent('Project D'), { clientX: 80, clientY: 160 });
    expect(
      (screen.getByRole('menuitem', { name: 'Delete Project' }) as HTMLButtonElement).disabled
    ).toBe(false);

    act(() => {
      useTaskLedgerStore.setState({
        tasks: [
          {
            id: 'llm-c',
            kind: 'llmPolish',
            status: 'succeeded',
            title: 'Polish C',
            progress: 100,
            createdAt: 1,
            updatedAt: 2,
            retryable: false,
            cancelable: false,
            recoverable: false,
            projectId: 'proj-c',
          },
        ],
      });
    });

    fireEvent.contextMenu(getButtonByContent('Project C'), { clientX: 80, clientY: 140 });
    expect(
      (screen.getByRole('menuitem', { name: 'Delete Project' }) as HTMLButtonElement).disabled
    ).toBe(false);
  });

  it('opens Inbox menu from rail menu button with Open/Enter and moves active badge on Set as Active without changing browseScope', async () => {
    useProjectStore.setState({ activeProjectId: 'project-1' });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    expect(screen.getByRole('heading', { name: 'Alpha' })).toBeDefined();
    expect(getButtonByContent('Alpha').querySelector('.projects-rail-active-badge')).not.toBeNull();
    expect(getButtonByContent('Inbox').querySelector('.projects-rail-active-badge')).toBeNull();

    const inboxMenuBtn = screen.getAllByRole('button', { name: 'More options' })[0];
    fireEvent.click(inboxMenuBtn, { detail: 1, clientX: 40, clientY: 80 });

    const menu = screen.getByRole('menu', { name: 'Inbox' });
    expect(menu).toBeDefined();
    const openItem = screen.getByRole('menuitem', { name: /Open/i });
    expect(openItem.textContent).toContain('Enter');

    await clickAsync(screen.getByRole('menuitem', { name: 'Set as Active' }));

    expect(useProjectStore.getState().activeProjectId).toBeNull();
    expect(screen.getByRole('heading', { name: 'Alpha' })).toBeDefined();
    expect(getButtonByContent('Alpha').querySelector('.projects-rail-active-badge')).toBeNull();
    expect(getButtonByContent('Inbox').querySelector('.projects-rail-active-badge')).not.toBeNull();
  });

  it('uses server-specific Jellyfin copy when resyncing from the history context menu', async () => {
    useEmbyHistoryStore.setState({
      contexts: {
        'hist-inbox': {
          serverId: 'srv-jf',
          serverType: 'jellyfin',
          serverUrl: 'http://localhost:8096',
          itemId: 'jf-1',
          itemName: 'Jellyfin Episode',
          audioStreamIndex: 0,
          subtitleMode: 'bilingual',
          targetLanguage: 'zh-CN',
        },
      },
    });
    vi.mocked(historyService.loadTranscript).mockResolvedValue([
      { id: 'seg-1', start: 0, end: 1, text: 'Hello', isFinal: true },
    ]);
    const alertSpy = vi.spyOn(useDialogStore.getState(), 'alert').mockResolvedValue(undefined);

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    fireEvent.contextMenu(screen.getByTestId('history-item-hist-inbox'), {
      clientX: 160,
      clientY: 220,
    });

    await clickAsync(screen.getByRole('menuitem', { name: 'Re-sync to Jellyfin' }));

    await waitFor(() => {
      expect(resyncMediaServerSubtitlesMock).toHaveBeenCalledTimes(1);
      expect(alertSpy).toHaveBeenCalledWith('Successfully synced subtitles to Jellyfin.', {
        title: 'Re-sync to Jellyfin',
        variant: 'success',
      });
    });

    alertSpy.mockRestore();
    useEmbyHistoryStore.setState({ contexts: {} });
  });

  it('sends icon: null when resetting a non-media-server item icon in RenameModal', async () => {
    vi.mocked(historyService.getAll).mockResolvedValue([
      {
        id: 'hist-emoji',
        title: 'Custom Icon Item',
        icon: '🎬',
        timestamp: 1000,
        duration: 10,
        audioPath: 'hist-emoji.wav',
        transcriptPath: 'hist-emoji.json',
        previewText: 'Hello',
        type: 'recording',
        projectId: null,
      },
    ]);

    let iconInsideStoreDuringPersist: string | undefined = 'initial';
    vi.mocked(historyService.updateItemMeta).mockImplementationOnce(async () => {
      iconInsideStoreDuringPersist = useHistoryStore.getState().items[0]?.icon;
    });

    render(<ProjectsView />);
    await waitForInitialHistoryLoad();

    await clickAsync(screen.getByRole('button', { name: 'Rename Custom Icon Item' }));
    await screen.findByDisplayValue('Custom Icon Item');
    await clickAsync(screen.getByRole('button', { name: '🎬' }));
    await clickAsync(screen.getByRole('button', { name: 'Reset' }));
    await clickAsync(screen.getByRole('button', { name: 'Save' }));

    await waitFor(() => {
      expect(historyService.updateItemMeta).toHaveBeenCalledWith('hist-emoji', {
        title: 'Custom Icon Item',
        icon: null,
      });
    });
    expect(iconInsideStoreDuringPersist).toBeUndefined();
  });
});
