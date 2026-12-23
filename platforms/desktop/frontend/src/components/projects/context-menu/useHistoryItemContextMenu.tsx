import {
  Copy,
  FileText,
  FolderOpen,
  FolderSearch,
  Inbox,
  ListChecks,
  Pencil,
  RotateCcw,
  Tags,
  Trash2,
  X,
} from 'lucide-react';
import React from 'react';
import { isHistoryItemRetranscribable } from '../../../services/historyService';
import { useEmbyHistoryStore } from '../../../stores/embyHistoryStore';
import type { EmbyTaskContext } from '../../../types/batchQueue';
import type { HistoryItem } from '../../../types/history';
import type { ContextMenuOpenRequest } from '../../context-menu/trigger';
import type { ContextMenuAction, OpenContextMenuOptions } from '../../context-menu/types';
import { getMediaServerIconId, getMediaServerLabel, renderSystemIcon } from '../../IconPicker';
import type { TranslationFn } from '../types';
export interface UseHistoryItemContextMenuParams {
  getItemById: (id: string) => HistoryItem | undefined;
  isAllSelected: boolean;
  isLockedLiveDraft: (id: string) => boolean;
  isOpenDisabled: (id: string) => boolean;

  isTrashScope: boolean;
  onAssignProject: (ids: string[]) => void;
  onClearSelection: () => void;
  onCopyTitle?: (item: HistoryItem) => void;
  onCopyTranscript?: (item: HistoryItem) => void;
  onCopyTranscripts?: (items: HistoryItem[]) => void;
  onDeleteHistoryItem: (id: string) => void;
  onDeleteHistoryItems: (ids: string[]) => void;
  onMoveToInbox: (ids: string[]) => void;
  onOpenItem: (item: HistoryItem) => void;
  onRenameHistoryItem: (id: string) => void;
  onResyncEmby?: (item: HistoryItem, context: EmbyTaskContext) => Promise<void>;
  onRestoreHistoryItems: (ids: string[]) => void;
  onRetranscribeItems?: (items: HistoryItem[], skippedCount: number, skippedIds?: string[]) => void;
  onSelectAllVisible: () => void;
  onShowInFolder?: (item: HistoryItem) => void;
  openContextMenu: (options: OpenContextMenuOptions) => void;
  selectedIds: string[];
  t: TranslationFn;
  onMenuOpened?: (contextId: string) => void;
}

export interface HistoryItemContextMenuController {
  openHistoryContextMenu: (id: string, request: ContextMenuOpenRequest) => void;
}

export function useHistoryItemContextMenu({
  getItemById,
  isAllSelected,
  isLockedLiveDraft,
  isOpenDisabled,

  isTrashScope,
  onAssignProject,
  onClearSelection,
  onCopyTitle,
  onCopyTranscript,
  onCopyTranscripts,
  onDeleteHistoryItem,
  onDeleteHistoryItems,
  onMoveToInbox,
  onOpenItem,
  onRenameHistoryItem,
  onResyncEmby,
  onRestoreHistoryItems,
  onRetranscribeItems,
  onSelectAllVisible,
  onShowInFolder,
  openContextMenu,
  selectedIds,
  t,
  onMenuOpened,
}: UseHistoryItemContextMenuParams): HistoryItemContextMenuController {
  const openHistoryContextMenu = React.useCallback(
    (id: string, request: ContextMenuOpenRequest) => {
      // Check if this click should trigger a multi-item batch menu
      const isTargetSelected = selectedIds.includes(id);
      const isMultiSelectBatch = selectedIds.length > 1 && isTargetSelected;

      if (isMultiSelectBatch) {
        const selectedItems = selectedIds
          .map((selectedId) => getItemById(selectedId))
          .filter((item): item is HistoryItem => item != null);

        const hasLockedItem = selectedIds.some((selectedId) => isLockedLiveDraft(selectedId));
        const contextId = `workspace:history:batch:${selectedIds.length}`;
        onMenuOpened?.(contextId);

        // Trash multi-selection
        if (isTrashScope) {
          const actions: ContextMenuAction[] = [
            {
              id: 'restore_selected',
              label: t('history.restore_selected', {
                count: selectedIds.length,
                defaultValue: `Restore selected (${selectedIds.length})`,
              }),
              icon: <RotateCcw size={16} />,
              disabled: hasLockedItem,
              onSelect: () => {
                onRestoreHistoryItems(selectedIds);
              },
            },
            {
              id: 'clear_selection',
              label: t('common.clear_selection', { defaultValue: 'Clear Selection' }),
              icon: <X size={16} />,
              dividerBefore: true,
              onSelect: () => {
                onClearSelection();
              },
            },
            {
              id: 'purge_selected',
              label: t('history.purge_selected', {
                count: selectedIds.length,
                defaultValue: `Delete selected (${selectedIds.length})`,
              }),
              icon: <Trash2 size={16} />,
              tone: 'danger',
              dividerBefore: true,
              shortcut: 'Del',
              disabled: hasLockedItem,
              onSelect: () => {
                onDeleteHistoryItems(selectedIds);
              },
            },
          ];

          openContextMenu({
            contextId,
            ariaLabel: t('history.batch_actions', { defaultValue: 'Batch Actions' }),
            actions,
            ...request,
          });
          return;
        }

        // Normal scope multi-selection
        const actions: ContextMenuAction[] = [
          {
            id: 'assign_project_batch',
            label: t('projects.assign_project_count', {
              count: selectedIds.length,
              defaultValue: `Assign Project (${selectedIds.length})`,
            }),
            icon: <Tags size={16} />,
            disabled: hasLockedItem,
            onSelect: () => {
              onAssignProject(selectedIds);
            },
          },
          {
            id: 'move_to_inbox_batch',
            label: t('projects.move_to_inbox_count', {
              count: selectedIds.length,
              defaultValue: `Move to Inbox (${selectedIds.length})`,
            }),
            icon: <Inbox size={16} />,
            disabled: hasLockedItem,
            onSelect: () => {
              onMoveToInbox(selectedIds);
            },
          },
        ];

        if (onRetranscribeItems) {
          const eligibleItems = selectedItems.filter(isHistoryItemRetranscribable);
          if (eligibleItems.length > 0) {
            const skippedIds = selectedItems
              .filter((entry) => !isHistoryItemRetranscribable(entry))
              .map((entry) => entry.id);
            actions.push({
              id: 'retranscribe_batch',
              label: t('retranscribe.batch_action', {
                count: eligibleItems.length,
                defaultValue: `Re-transcribe (${eligibleItems.length})`,
              }),
              icon: <RotateCcw size={16} />,
              dividerBefore: true,
              disabled: hasLockedItem,
              onSelect: () => {
                onRetranscribeItems(eligibleItems, skippedIds.length, skippedIds);
              },
            });
          }
        }

        if (onCopyTranscripts && selectedItems.length > 0) {
          actions.push({
            id: 'copy_transcripts_batch',
            label: t('history.copy_transcripts', {
              count: selectedItems.length,
              defaultValue: `Copy Transcripts (${selectedItems.length})`,
            }),
            icon: <Copy size={16} />,
            dividerBefore: true,
            onSelect: () => {
              onCopyTranscripts(selectedItems);
            },
          });
        }

        actions.push(
          {
            id: 'select_all_visible',
            label: isAllSelected
              ? t('common.clear_selection', { defaultValue: 'Clear Selection' })
              : t('common.select_all', { defaultValue: 'Select All' }),
            icon: isAllSelected ? <X size={16} /> : <ListChecks size={16} />,
            dividerBefore: true,
            onSelect: () => {
              if (isAllSelected) {
                onClearSelection();
              } else {
                onSelectAllVisible();
              }
            },
          },
          {
            id: 'delete_selected',
            label: t('history.delete_selected', {
              count: selectedIds.length,
              defaultValue: `Delete selected (${selectedIds.length})`,
            }),
            icon: <Trash2 size={16} />,
            tone: 'danger',
            dividerBefore: true,
            shortcut: 'Del',
            disabled: hasLockedItem,
            onSelect: () => {
              onDeleteHistoryItems(selectedIds);
            },
          }
        );

        openContextMenu({
          contextId,
          ariaLabel: t('history.batch_actions', { defaultValue: 'Batch Actions' }),
          actions,
          ...request,
        });
        return;
      }

      // If we right-clicked an item that was NOT in the multi-selection,
      // clear the prior multi-selection so context is unambiguous.
      if (selectedIds.length > 0 && !isTargetSelected) {
        onClearSelection();
      }

      // Single item context menu
      const item = getItemById(id);
      if (!item) {
        return;
      }

      const locked = isLockedLiveDraft(id);
      const contextId = `workspace:history:${id}`;
      onMenuOpened?.(contextId);

      // Trash single item
      if (isTrashScope || item.deletedAt != null) {
        const actions: ContextMenuAction[] = [
          {
            id: 'restore',
            label: t('history.restore', { defaultValue: 'Restore' }),
            icon: <RotateCcw size={16} />,
            onSelect: () => {
              onRestoreHistoryItems([id]);
            },
          },
          {
            id: 'purge',
            label: t('history.delete_permanently', { defaultValue: 'Delete Permanently' }),
            icon: <Trash2 size={16} />,
            tone: 'danger',
            dividerBefore: true,
            shortcut: 'Del',
            onSelect: () => {
              onDeleteHistoryItem(id);
            },
          },
        ];

        openContextMenu({
          contextId,
          ariaLabel: t('common.actions_for', {
            item: item.title,
            defaultValue: 'Actions for {{item}}',
          }),
          actions,
          ...request,
        });
        return;
      }

      // Normal single item
      const actions: ContextMenuAction[] = [
        {
          id: 'open',
          label: t('common.open', { defaultValue: 'Open' }),
          icon: <FolderOpen size={16} />,
          shortcut: 'Enter',
          disabled: isOpenDisabled(id),
          onSelect: () => {
            onOpenItem(item);
          },
        },
      ];

      // Copy actions
      if (onRetranscribeItems && isHistoryItemRetranscribable(item)) {
        actions.push({
          id: 'retranscribe',
          label: t('retranscribe.title', { defaultValue: 'Re-transcribe' }),
          icon: <RotateCcw size={16} />,
          dividerBefore: true,
          disabled: locked,
          onSelect: () => {
            onRetranscribeItems([item], 0);
          },
        });
      }

      if (onCopyTranscript) {
        actions.push({
          id: 'copy_transcript',
          label: t('history.copy_transcript', { defaultValue: 'Copy Transcript' }),
          icon: <Copy size={16} />,
          dividerBefore: true,
          onSelect: () => {
            onCopyTranscript(item);
          },
        });
      }

      if (onCopyTitle) {
        actions.push({
          id: 'copy_title',
          label: t('history.copy_title', { defaultValue: 'Copy Title' }),
          icon: <FileText size={16} />,
          onSelect: () => {
            onCopyTitle(item);
          },
        });
      }

      // Assignment & Organization
      actions.push({
        id: 'tags',
        label: t('projects.assign_project', { defaultValue: 'Assign Project' }),
        icon: <Tags size={16} />,
        shortcut: 'P',
        dividerBefore: true,
        disabled: locked,
        onSelect: () => {
          onAssignProject([id]);
        },
      });

      if (item.projectId != null) {
        actions.push({
          id: 'move_to_inbox',
          label: t('projects.move_to_inbox', { defaultValue: 'Move to Inbox' }),
          icon: <Inbox size={16} />,
          disabled: locked,
          onSelect: () => {
            onMoveToInbox([id]);
          },
        });
      }

      actions.push({
        id: 'rename',
        label: t('common.rename', { defaultValue: 'Rename' }),
        icon: <Pencil size={16} />,
        shortcut: 'F2',
        disabled: locked,
        onSelect: () => {
          onRenameHistoryItem(id);
        },
      });
      const embyContext = useEmbyHistoryStore.getState().getContext(id);
      if (onResyncEmby && embyContext) {
        const mediaServerLabel = getMediaServerLabel(embyContext.serverType);
        actions.push({
          id: 'resync_emby',
          label: t('media_server.resync', {
            server: mediaServerLabel,
            defaultValue: `Re-sync to ${mediaServerLabel}`,
          }),
          icon: renderSystemIcon(getMediaServerIconId(embyContext.serverType)),
          dividerBefore: true,
          disabled: locked || isOpenDisabled(id),
          onSelect: () => {
            void onResyncEmby(item, embyContext);
          },
        });
      }
      // File Manager / External Reveal
      if (onShowInFolder) {
        actions.push({
          id: 'reveal_file',
          label: t('history.reveal_in_folder', { defaultValue: 'Show in File Explorer' }),
          icon: <FolderSearch size={16} />,
          dividerBefore: true,
          onSelect: () => {
            onShowInFolder(item);
          },
        });
      }

      // Danger: Delete
      actions.push({
        id: 'delete',
        label: t('common.delete', { defaultValue: 'Delete' }),
        icon: <Trash2 size={16} />,
        tone: 'danger',
        dividerBefore: true,
        shortcut: 'Del',
        disabled: locked,
        onSelect: () => {
          onDeleteHistoryItem(id);
        },
      });

      openContextMenu({
        contextId,
        ariaLabel: t('common.actions_for', {
          item: item.title,
          defaultValue: 'Actions for {{item}}',
        }),
        actions,
        ...request,
      });
    },
    [
      getItemById,
      isAllSelected,
      isLockedLiveDraft,
      isOpenDisabled,

      isTrashScope,
      onAssignProject,
      onClearSelection,
      onCopyTitle,
      onCopyTranscript,
      onCopyTranscripts,
      onDeleteHistoryItem,
      onDeleteHistoryItems,
      onMenuOpened,
      onMoveToInbox,
      onOpenItem,
      onRenameHistoryItem,
      onResyncEmby,
      onRestoreHistoryItems,
      onRetranscribeItems,
      onSelectAllVisible,
      onShowInFolder,
      openContextMenu,
      selectedIds,
      t,
    ]
  );

  return { openHistoryContextMenu };
}
