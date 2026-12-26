import {
  BookmarkPlus,
  Check,
  Clock3,
  FileDiff,
  Loader2,
  Pencil,
  Pin,
  PinOff,
  RotateCcw,
  Trash2,
  Undo2,
  X,
} from 'lucide-react';
import type React from 'react';
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useBoundSessionId } from '../../contexts/TranscriptSessionContext';
import { useVersionPanel } from '../../hooks/useVersionPanel';
import {
  selectIsDocumentEditorLocked,
  useDocumentMutationLockStore,
} from '../../services/task/documentMutationCoordinator';
import type { TranscriptSnapshotReason } from '../../types/transcriptSnapshot';
import { PanelModal } from '../PanelModal';
import { Button, IconButton } from '../ui/Button';
import { Tooltip } from '../ui/Tooltip';
import { TranscriptDiffView } from './TranscriptDiffView';
import './TranscriptVersionPanel.css';

interface TranscriptVersionPanelProps {
  isOpen: boolean;
  historyId: string | null;
  onClose: () => void;
}

function getReasonLabel(
  reason: TranscriptSnapshotReason,
  t: (key: string, options?: Record<string, unknown>) => string
): string {
  return t(`versions.reason.${reason}`);
}

export function TranscriptVersionPanel({
  isOpen,
  historyId,
  onClose,
}: TranscriptVersionPanelProps): React.JSX.Element | null {
  const { t } = useTranslation();
  const boundSessionId = useBoundSessionId();
  const isDocumentLocked = useDocumentMutationLockStore((state) =>
    selectIsDocumentEditorLocked(state.locks, boundSessionId, historyId)
  );

  const [isCreatingCheckpoint, setIsCreatingCheckpoint] = useState(false);
  const [checkpointLabel, setCheckpointLabel] = useState('');
  const [editingLabelId, setEditingLabelId] = useState<string | null>(null);
  const [editingLabelValue, setEditingLabelValue] = useState('');

  useEffect(() => {
    if (!isOpen || !historyId) {
      setIsCreatingCheckpoint(false);
      setCheckpointLabel('');
      setEditingLabelId(null);
      setEditingLabelValue('');
    }
  }, [historyId, isOpen]);

  const {
    snapshots,
    selectedSnapshotId,
    setSelectedSnapshotId,
    selectedRecord,
    diffRows,
    changedCount,
    addedCount,
    removedCount,
    modifiedCount,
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
  } = useVersionPanel({ isOpen, historyId, sessionId: boundSessionId });

  if (!isOpen) {
    return null;
  }

  const pinnedCount = snapshots.filter((snapshot) => snapshot.pinned).length;

  const submitCheckpoint = async () => {
    const ok = await handleCreateCheckpoint(checkpointLabel);
    if (ok) {
      setCheckpointLabel('');
      setIsCreatingCheckpoint(false);
    }
  };

  const submitLabelEdit = async (snapshotId: string) => {
    const ok = await handleUpdateLabel(snapshotId, editingLabelValue);
    if (ok) {
      setEditingLabelId(null);
      setEditingLabelValue('');
    }
  };

  return (
    <PanelModal
      isOpen={isOpen}
      onClose={onClose}
      ariaLabelledby="transcript-version-title"
      size="settings"
      className="transcript-version-modal"
      overlayClassName="transcript-version-overlay"
      headerClassName="transcript-version-header"
      badgeClassName="transcript-version-badge"
      toolbarClassName="transcript-version-actions"
      metaClassName="transcript-version-meta-row"
      contentClassName="transcript-version-content"
      badge={
        <>
          <FileDiff size={16} />
          <span>{t('versions.badge')}</span>
        </>
      }
      title={<h2 id="transcript-version-title">{t('versions.title')}</h2>}
      description={t('versions.description')}
      headerActions={
        <>
          <Button
            tier="primary"
            size="md"
            loading={isBusy}
            leftIcon={<Undo2 size={16} />}
            onClick={() => void handleRestoreSelected().then((success) => success && onClose())}
            disabled={isDocumentLocked || isDiffLoading || selectedRowIds.size === 0}
          >
            {t('versions.restore_selected')}
          </Button>
          <Button
            tier="secondary"
            size="md"
            leftIcon={<RotateCcw size={16} />}
            onClick={() => void handleRestoreAll().then((success) => success && onClose())}
            disabled={
              isBusy || isDocumentLocked || isDiffLoading || !selectedRecord || changedCount === 0
            }
          >
            {t('versions.restore_all')}
          </Button>
        </>
      }
      meta={
        <>
          <span className="panel-modal-meta-label">{t('versions.snapshot_count')}</span>
          <span>{snapshots.length}</span>
          {pinnedCount > 0 ? (
            <>
              <span className="panel-modal-meta-label">{t('versions.pinned_count')}</span>
              <span>{pinnedCount}</span>
            </>
          ) : null}
          {selectedRecord ? (
            <>
              <span className="panel-modal-meta-label">{t('versions.changed_count')}</span>
              <span>{changedCount}</span>
            </>
          ) : null}
        </>
      }
      errorBanner={
        error ? (
          <div className="transcript-version-error" role="alert">
            {error}
          </div>
        ) : null
      }
    >
      <aside className="transcript-version-sidebar" aria-label={t('versions.list_label')}>
        <div className="transcript-version-sidebar-head">
          {isCreatingCheckpoint ? (
            <form
              className="transcript-version-checkpoint-form"
              onSubmit={(event) => {
                event.preventDefault();
                void submitCheckpoint();
              }}
            >
              <input
                type="text"
                className="transcript-version-label-input"
                value={checkpointLabel}
                onChange={(event) => setCheckpointLabel(event.target.value)}
                placeholder={t('versions.checkpoint_placeholder')}
                maxLength={120}
                disabled={isBusy}
                autoFocus
                onKeyDown={(event) => {
                  if (event.key === 'Escape') {
                    event.preventDefault();
                    event.stopPropagation();
                    setIsCreatingCheckpoint(false);
                    setCheckpointLabel('');
                  }
                }}
              />
              <div className="transcript-version-checkpoint-actions">
                <Button
                  tier="primary"
                  size="sm"
                  type="submit"
                  disabled={isBusy || isDocumentLocked}
                >
                  {t('versions.save_checkpoint')}
                </Button>
                <Button
                  tier="ghost"
                  size="sm"
                  type="button"
                  onClick={() => {
                    setIsCreatingCheckpoint(false);
                    setCheckpointLabel('');
                  }}
                >
                  {t('common.cancel')}
                </Button>
              </div>
            </form>
          ) : (
            <Button
              tier="secondary"
              size="sm"
              className="transcript-version-create-btn"
              leftIcon={<BookmarkPlus size={14} />}
              onClick={() => setIsCreatingCheckpoint(true)}
              disabled={isBusy || isDocumentLocked || !historyId}
            >
              {t('versions.create_checkpoint')}
            </Button>
          )}
        </div>

        <div className="transcript-version-list">
          {isLoading ? (
            <div className="transcript-version-empty">
              <Loader2 size={16} className="queue-icon-spin" />
              {t('versions.loading')}
            </div>
          ) : snapshots.length === 0 ? (
            <div className="transcript-version-empty">{t('versions.empty')}</div>
          ) : (
            snapshots.map((snapshot) => {
              const isActive = snapshot.id === selectedSnapshotId;
              const isEditingLabel = editingLabelId === snapshot.id;
              const isInitial = snapshot.reason === 'initial';
              const reasonText = getReasonLabel(snapshot.reason, t);

              return (
                <div
                  key={snapshot.id}
                  className={`transcript-version-item ${isActive ? 'active' : ''} ${snapshot.pinned ? 'is-pinned' : ''} ${snapshot.matchesCurrent ? 'is-current' : ''}`}
                >
                  <button
                    type="button"
                    className="transcript-version-item-select"
                    onClick={() => {
                      setSelectedSnapshotId(snapshot.id);
                      setSelectedRowIds(new Set());
                    }}
                    disabled={isBusy}
                  >
                    <div className="transcript-version-item-top">
                      <span className="transcript-version-item-title">
                        {snapshot.label?.trim() || reasonText}
                      </span>
                      {snapshot.matchesCurrent ? (
                        <span className="transcript-version-badge-pill is-current">
                          {t('versions.current_badge')}
                        </span>
                      ) : null}
                      {snapshot.pinned ? (
                        <Tooltip content={t('versions.pinned_hint')} placement="top">
                          <span
                            className="transcript-version-badge-pill is-pinned"
                            aria-label={t('versions.pinned_hint')}
                          >
                            <Pin size={11} aria-hidden="true" />
                          </span>
                        </Tooltip>
                      ) : null}
                    </div>

                    {snapshot.label?.trim() ? (
                      <span className="transcript-version-item-reason">{reasonText}</span>
                    ) : null}

                    <span className="transcript-version-item-meta">
                      <Clock3 size={12} aria-hidden="true" />
                      {new Date(snapshot.createdAt).toLocaleString()}
                    </span>
                    <span className="transcript-version-item-meta">
                      {t('versions.segment_count', { count: snapshot.segmentCount })}
                    </span>
                  </button>

                  {isEditingLabel ? (
                    <form
                      className="transcript-version-inline-edit"
                      onSubmit={(event) => {
                        event.preventDefault();
                        void submitLabelEdit(snapshot.id);
                      }}
                    >
                      <input
                        type="text"
                        className="transcript-version-label-input"
                        value={editingLabelValue}
                        onChange={(event) => setEditingLabelValue(event.target.value)}
                        placeholder={t('versions.checkpoint_placeholder')}
                        maxLength={120}
                        disabled={isBusy}
                        autoFocus
                        onKeyDown={(event) => {
                          if (event.key === 'Escape') {
                            event.preventDefault();
                            event.stopPropagation();
                            setEditingLabelId(null);
                            setEditingLabelValue('');
                          }
                        }}
                      />
                      <IconButton
                        tier="ghost"
                        size="sm"
                        type="submit"
                        icon={<Check size={13} />}
                        disabled={isBusy}
                        aria-label={t('versions.save_label')}
                      />
                      <IconButton
                        tier="ghost"
                        size="sm"
                        type="button"
                        icon={<X size={13} />}
                        onClick={() => {
                          setEditingLabelId(null);
                          setEditingLabelValue('');
                        }}
                        aria-label={t('common.cancel')}
                      />
                    </form>
                  ) : (
                    <div className="transcript-version-item-actions">
                      {!isInitial ? (
                        <IconButton
                          tier="ghost"
                          size="sm"
                          icon={snapshot.pinned ? <PinOff size={13} /> : <Pin size={13} />}
                          onClick={() => void handleTogglePin(snapshot)}
                          disabled={isBusy}
                          aria-label={
                            snapshot.pinned
                              ? t('versions.unpin_snapshot')
                              : t('versions.pin_snapshot')
                          }
                          tooltip={
                            snapshot.pinned
                              ? t('versions.unpin_snapshot')
                              : t('versions.pin_snapshot')
                          }
                        />
                      ) : null}
                      <IconButton
                        tier="ghost"
                        size="sm"
                        icon={<Pencil size={13} />}
                        onClick={() => {
                          setEditingLabelId(snapshot.id);
                          setEditingLabelValue(snapshot.label ?? '');
                        }}
                        disabled={isBusy}
                        aria-label={t('versions.edit_label')}
                        tooltip={t('versions.edit_label')}
                      />
                      {!isInitial ? (
                        <IconButton
                          tier="ghost"
                          tone="danger"
                          size="sm"
                          icon={<Trash2 size={13} />}
                          onClick={() => void handleDeleteSnapshot(snapshot)}
                          disabled={isBusy}
                          aria-label={t('versions.delete_snapshot')}
                          tooltip={t('versions.delete_snapshot')}
                        />
                      ) : null}
                    </div>
                  )}
                </div>
              );
            })
          )}
        </div>
      </aside>

      <section className="transcript-version-diff" aria-label={t('versions.diff_label')}>
        {selectedRecord ? (
          isDiffLoading ? (
            <div className="transcript-version-empty">
              <Loader2 size={16} className="queue-icon-spin" />
              {t('versions.loading')}
            </div>
          ) : (
            <TranscriptDiffView
              rows={diffRows}
              addedCount={addedCount}
              removedCount={removedCount}
              modifiedCount={modifiedCount}
              beforeLabel={t('versions.before')}
              afterLabel={t('versions.after')}
              defaultViewMode="unified"
              selectable
              selectedRowIds={selectedRowIds}
              onToggleRow={toggleRow}
              onToggleAll={handleToggleAll}
              onRestoreRow={
                isDocumentLocked
                  ? undefined
                  : (rowId) => {
                      void handleRestoreSingleRow(rowId);
                    }
              }
              isBusy={isBusy || isDocumentLocked}
              statusMessage={statusMessage}
            />
          )
        ) : (
          <div className="transcript-version-empty">{t('versions.choose_snapshot')}</div>
        )}
      </section>
    </PanelModal>
  );
}
