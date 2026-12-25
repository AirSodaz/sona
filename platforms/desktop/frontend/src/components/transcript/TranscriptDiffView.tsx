import {
  ArrowDown,
  ArrowUp,
  CheckSquare,
  ChevronsUpDown,
  Columns2,
  Rows3,
  Square,
  Undo2,
  User,
} from 'lucide-react';
import type React from 'react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { TranscriptSegment } from '../../types/transcript';
import type {
  TranscriptDiffChangedField,
  TranscriptDiffRow,
  TranscriptInlineDiffSpan,
} from '../../types/transcriptSnapshot';
import { Button, IconButton } from '../ui/Button';
import { Tooltip } from '../ui/Tooltip';
import './TranscriptDiffView.css';

export type DiffViewMode = 'unified' | 'split';

export interface TranscriptDiffViewProps {
  rows: TranscriptDiffRow[];
  addedCount?: number;
  removedCount?: number;
  modifiedCount?: number;
  beforeLabel?: string;
  afterLabel?: string;
  defaultViewMode?: DiffViewMode;
  selectable?: boolean;
  selectedRowIds?: ReadonlySet<string>;
  onToggleRow?: (rowId: string) => void;
  onToggleAll?: () => void;
  onRestoreRow?: (rowId: string) => void;
  isBusy?: boolean;
  emptyMessage?: string;
  noChangesMessage?: string;
  statusMessage?: string | null;
  className?: string;
}

type RenderListItem =
  | { kind: 'row'; row: TranscriptDiffRow; originalIndex: number }
  | { kind: 'gap'; id: string; rows: TranscriptDiffRow[]; startIndex: number };

const DEFERRED_ROW_INDEX_THRESHOLD = 12;

function formatTimestamp(seconds: number | undefined): string {
  if (typeof seconds !== 'number' || !Number.isFinite(seconds)) {
    return '0:00';
  }
  const safe = Math.max(seconds, 0);
  const minutes = Math.floor(safe / 60);
  const secs = Math.floor(safe % 60);
  return `${minutes}:${secs.toString().padStart(2, '0')}`;
}

function formatSegmentRange(segment: TranscriptSegment | undefined): string {
  if (!segment) {
    return '';
  }
  const start = formatTimestamp(segment.start);
  const end = formatTimestamp(segment.end);
  return start === end ? start : `${start} – ${end}`;
}

function resolveChangedFields(row: TranscriptDiffRow): TranscriptDiffChangedField[] {
  if (row.changedFields && row.changedFields.length > 0) {
    return row.changedFields;
  }
  if (row.status !== 'modified' || !row.snapshotSegment || !row.currentSegment) {
    return [];
  }
  const fields: TranscriptDiffChangedField[] = [];
  if (row.snapshotSegment.text !== row.currentSegment.text) {
    fields.push('text');
  }
  if (
    (row.snapshotSegment.translation ?? '').trim() !== (row.currentSegment.translation ?? '').trim()
  ) {
    fields.push('translation');
  }
  if (
    row.snapshotSegment.speaker?.id !== row.currentSegment.speaker?.id ||
    row.snapshotSegment.speaker?.label !== row.currentSegment.speaker?.label
  ) {
    fields.push('speaker');
  }
  if (
    row.snapshotSegment.start !== row.currentSegment.start ||
    row.snapshotSegment.end !== row.currentSegment.end
  ) {
    fields.push('timing');
  }
  return fields;
}

function resolveInlineSpans(
  provided: TranscriptInlineDiffSpan[] | undefined,
  before: string,
  after: string
): TranscriptInlineDiffSpan[] {
  if (provided && provided.length > 0) {
    return provided;
  }
  if (before === after) {
    return before ? [{ kind: 'equal', text: before }] : [];
  }
  const fallback: TranscriptInlineDiffSpan[] = [];
  if (before) {
    fallback.push({ kind: 'removed', text: before });
  }
  if (after) {
    fallback.push({ kind: 'added', text: after });
  }
  return fallback;
}

function renderUnifiedSpans(spans: TranscriptInlineDiffSpan[]): React.ReactNode {
  return spans.map((span, idx) => {
    const key = `${span.kind}-${idx}`;
    if (span.kind === 'removed') {
      return (
        <del key={key} className="transcript-diff-span is-removed">
          {span.text}
        </del>
      );
    }
    if (span.kind === 'added') {
      return (
        <ins key={key} className="transcript-diff-span is-added">
          {span.text}
        </ins>
      );
    }
    return <span key={key}>{span.text}</span>;
  });
}

function renderSplitSideSpans(
  spans: TranscriptInlineDiffSpan[],
  side: 'before' | 'after'
): React.ReactNode {
  const hiddenKind = side === 'before' ? 'added' : 'removed';
  const highlightedKind = side === 'before' ? 'removed' : 'added';
  return spans
    .filter((span) => span.kind !== hiddenKind)
    .map((span, idx) => {
      const key = `${side}-${span.kind}-${idx}`;
      if (span.kind === highlightedKind) {
        return side === 'before' ? (
          <del key={key} className="transcript-diff-span is-removed">
            {span.text}
          </del>
        ) : (
          <ins key={key} className="transcript-diff-span is-added">
            {span.text}
          </ins>
        );
      }
      return <span key={key}>{span.text}</span>;
    });
}

export function TranscriptDiffView({
  rows,
  addedCount,
  removedCount,
  modifiedCount,
  beforeLabel,
  afterLabel,
  defaultViewMode = 'unified',
  selectable = false,
  selectedRowIds,
  onToggleRow,
  onToggleAll,
  onRestoreRow,
  isBusy = false,
  emptyMessage,
  noChangesMessage,
  statusMessage,
  className,
}: TranscriptDiffViewProps): React.JSX.Element {
  const { t } = useTranslation();
  const [viewMode, setViewMode] = useState<DiffViewMode>(defaultViewMode);
  const [changesOnly, setChangesOnly] = useState(true);
  const [expandedGapIds, setExpandedGapIds] = useState<Set<string>>(new Set());
  const [activeChangeIndex, setActiveChangeIndex] = useState<number>(-1);
  const [liveAnnouncement, setLiveAnnouncement] = useState<string>('');
  const rowElementsRef = useRef<Map<string, HTMLElement>>(new Map());

  const resolvedBeforeLabel = beforeLabel ?? t('versions.before');
  const resolvedAfterLabel = afterLabel ?? t('versions.after');

  const changedRows = useMemo(() => rows.filter((row) => row.status !== 'unchanged'), [rows]);

  const counts = useMemo(() => {
    let added = 0;
    let removed = 0;
    let modified = 0;
    for (const row of rows) {
      if (row.status === 'added') added += 1;
      else if (row.status === 'removed') removed += 1;
      else if (row.status === 'modified') modified += 1;
    }
    return {
      added: addedCount ?? added,
      removed: removedCount ?? removed,
      modified: modifiedCount ?? modified,
    };
  }, [addedCount, modifiedCount, removedCount, rows]);

  useEffect(() => {
    setExpandedGapIds(new Set());
    setActiveChangeIndex(rows.some((row) => row.status !== 'unchanged') ? 0 : -1);
  }, [rows]);

  const renderItems = useMemo<RenderListItem[]>(() => {
    if (!changesOnly) {
      return rows.map((row, originalIndex) => ({ kind: 'row', row, originalIndex }));
    }

    const items: RenderListItem[] = [];
    let idx = 0;
    while (idx < rows.length) {
      const row = rows[idx];
      if (row.status !== 'unchanged') {
        items.push({ kind: 'row', row, originalIndex: idx });
        idx += 1;
        continue;
      }

      const start = idx;
      while (idx < rows.length && rows[idx].status === 'unchanged') {
        idx += 1;
      }
      const gapId = `gap-${start}-${idx - 1}`;
      if (expandedGapIds.has(gapId)) {
        for (let cursor = start; cursor < idx; cursor += 1) {
          items.push({ kind: 'row', row: rows[cursor], originalIndex: cursor });
        }
      } else {
        items.push({
          kind: 'gap',
          id: gapId,
          rows: rows.slice(start, idx),
          startIndex: start,
        });
      }
    }
    return items;
  }, [changesOnly, expandedGapIds, rows]);

  const activeChangeRowId =
    activeChangeIndex >= 0 && activeChangeIndex < changedRows.length
      ? changedRows[activeChangeIndex].id
      : null;

  const jumpToChange = useCallback(
    (delta: 1 | -1) => {
      if (changedRows.length === 0) {
        return;
      }
      const nextIndex =
        activeChangeIndex < 0
          ? 0
          : (activeChangeIndex + delta + changedRows.length) % changedRows.length;
      setActiveChangeIndex(nextIndex);
      const targetRow = changedRows[nextIndex];
      const element = rowElementsRef.current.get(targetRow.id);
      if (element && typeof element.scrollIntoView === 'function') {
        const reducedMotion =
          typeof window !== 'undefined' &&
          typeof window.matchMedia === 'function' &&
          window.matchMedia('(prefers-reduced-motion: reduce)').matches;
        element.scrollIntoView({
          block: 'nearest',
          behavior: reducedMotion ? 'auto' : 'smooth',
        });
      }
      setLiveAnnouncement(
        t('versions.nav_position', {
          current: nextIndex + 1,
          total: changedRows.length,
        })
      );
    },
    [activeChangeIndex, changedRows, t]
  );

  const handleExpandGap = useCallback((gapId: string) => {
    setExpandedGapIds((prev) => {
      const next = new Set(prev);
      next.add(gapId);
      return next;
    });
  }, []);

  const selectedCount = selectedRowIds?.size ?? 0;
  const allChangedSelected = changedRows.length > 0 && selectedCount === changedRows.length;

  if (rows.length === 0) {
    return (
      <div className={`transcript-diff-view ${className ?? ''}`}>
        <div className="transcript-diff-empty">{emptyMessage ?? t('versions.empty_segment')}</div>
      </div>
    );
  }

  return (
    <div className={`transcript-diff-view ${className ?? ''}`}>
      <div
        className="transcript-diff-toolbar"
        role="toolbar"
        aria-label={t('versions.diff_toolbar_label')}
      >
        <div className="transcript-diff-toolbar-left">
          {selectable && onToggleAll ? (
            <Button
              tier="secondary"
              size="sm"
              leftIcon={allChangedSelected ? <CheckSquare size={14} /> : <Square size={14} />}
              onClick={onToggleAll}
              disabled={isBusy || changedRows.length === 0}
            >
              {allChangedSelected
                ? t('versions.clear_selection')
                : t('versions.select_all_changes')}
            </Button>
          ) : null}

          <div className="transcript-diff-summary" aria-label={t('versions.changed_count')}>
            {counts.modified > 0 ? (
              <span className="transcript-diff-stat is-modified">
                ~{counts.modified} {t('versions.diff.modified')}
              </span>
            ) : null}
            {counts.added > 0 ? (
              <span className="transcript-diff-stat is-added">
                +{counts.added} {t('versions.diff.added')}
              </span>
            ) : null}
            {counts.removed > 0 ? (
              <span className="transcript-diff-stat is-removed">
                −{counts.removed} {t('versions.diff.removed')}
              </span>
            ) : null}
            {changedRows.length === 0 ? (
              <span className="transcript-diff-stat is-unchanged">
                {t('versions.no_changes_badge')}
              </span>
            ) : null}
          </div>

          {selectable && selectedCount > 0 ? (
            <span className="transcript-diff-selected-label">
              {t('versions.selected_count', { count: selectedCount })}
            </span>
          ) : null}
        </div>

        <div className="transcript-diff-toolbar-right">
          {changedRows.length > 0 ? (
            <div
              className="transcript-diff-nav-group"
              role="group"
              aria-label={t('versions.change_navigation')}
            >
              <Tooltip content={t('versions.prev_change')} placement="top">
                <button
                  type="button"
                  className="transcript-diff-tool-btn"
                  onClick={() => jumpToChange(-1)}
                  aria-label={t('versions.prev_change')}
                >
                  <ArrowUp size={13} aria-hidden="true" />
                </button>
              </Tooltip>
              <span className="transcript-diff-nav-counter">
                {activeChangeIndex >= 0 ? activeChangeIndex + 1 : 1}/{changedRows.length}
              </span>
              <Tooltip content={t('versions.next_change')} placement="top">
                <button
                  type="button"
                  className="transcript-diff-tool-btn"
                  onClick={() => jumpToChange(1)}
                  aria-label={t('versions.next_change')}
                >
                  <ArrowDown size={13} aria-hidden="true" />
                </button>
              </Tooltip>
            </div>
          ) : null}

          <span
            className="transcript-diff-toolbar-sep"
            role="separator"
            aria-orientation="vertical"
          />

          <div
            className="transcript-diff-segmented"
            role="group"
            aria-label={t('versions.filter_mode_label')}
          >
            <button
              type="button"
              className="transcript-diff-seg-btn"
              aria-pressed={changesOnly}
              onClick={() => setChangesOnly(true)}
            >
              {t('versions.filter_changes_only')}
            </button>
            <button
              type="button"
              className="transcript-diff-seg-btn"
              aria-pressed={!changesOnly}
              onClick={() => setChangesOnly(false)}
            >
              {t('versions.filter_all_segments')}
            </button>
          </div>

          <div
            className="transcript-diff-segmented"
            role="group"
            aria-label={t('versions.view_mode_label')}
          >
            <button
              type="button"
              className="transcript-diff-seg-btn"
              aria-pressed={viewMode === 'unified'}
              onClick={() => setViewMode('unified')}
            >
              <Rows3 size={13} aria-hidden="true" />
              <span>{t('versions.view_unified')}</span>
            </button>
            <button
              type="button"
              className="transcript-diff-seg-btn"
              aria-pressed={viewMode === 'split'}
              onClick={() => setViewMode('split')}
            >
              <Columns2 size={13} aria-hidden="true" />
              <span>{t('versions.view_split')}</span>
            </button>
          </div>
        </div>
      </div>

      <div className="transcript-diff-legend" aria-hidden="true">
        <span className="transcript-diff-legend-item is-removed">− {resolvedBeforeLabel}</span>
        <span className="transcript-diff-legend-arrow">→</span>
        <span className="transcript-diff-legend-item is-added">+ {resolvedAfterLabel}</span>
      </div>

      <p className="transcript-diff-sr-only" role="status" aria-live="polite">
        {liveAnnouncement}
      </p>
      {statusMessage ? (
        <p className="transcript-diff-sr-only" role="status" aria-live="polite">
          {statusMessage}
        </p>
      ) : null}

      {changesOnly && changedRows.length === 0 ? (
        <div className="transcript-diff-empty">
          <span>{noChangesMessage ?? t('versions.no_differences')}</span>
          <Button tier="secondary" size="sm" onClick={() => setChangesOnly(false)}>
            {t('versions.show_all_segments', { count: rows.length })}
          </Button>
        </div>
      ) : (
        <div className="transcript-diff-list">
          {renderItems.map((item, renderIndex) => {
            if (item.kind === 'gap') {
              return (
                <button
                  key={item.id}
                  type="button"
                  className="transcript-diff-gap-btn"
                  onClick={() => handleExpandGap(item.id)}
                >
                  <ChevronsUpDown size={13} aria-hidden="true" />
                  <span>{t('versions.expand_unchanged', { count: item.rows.length })}</span>
                </button>
              );
            }

            const { row } = item;
            const isChanged = row.status !== 'unchanged';
            const checked = Boolean(selectedRowIds?.has(row.id));
            const isFocused = activeChangeRowId === row.id;
            const changedFields = resolveChangedFields(row);
            const isDeferred = renderIndex >= DEFERRED_ROW_INDEX_THRESHOLD;

            const beforeSeg = row.snapshotSegment;
            const afterSeg = row.currentSegment;
            const beforeText = beforeSeg?.text ?? '';
            const afterText = afterSeg?.text ?? '';
            const beforeTranslation = beforeSeg?.translation?.trim() ?? '';
            const afterTranslation = afterSeg?.translation?.trim() ?? '';
            const hasTranslation = Boolean(beforeTranslation || afterTranslation);

            const beforeSpeaker = beforeSeg?.speaker?.label?.trim() ?? '';
            const afterSpeaker = afterSeg?.speaker?.label?.trim() ?? '';
            const speakerChanged = changedFields.includes('speaker');
            const showSpeaker = Boolean(beforeSpeaker || afterSpeaker || speakerChanged);

            const timingChanged = changedFields.includes('timing');
            const beforeRange = formatSegmentRange(beforeSeg);
            const afterRange = formatSegmentRange(afterSeg);

            const textSpans = resolveInlineSpans(row.textDiff, beforeText, afterText);
            const translationSpans = resolveInlineSpans(
              row.translationDiff,
              beforeTranslation,
              afterTranslation
            );

            return (
              <article
                key={row.id}
                ref={(node) => {
                  if (node) {
                    rowElementsRef.current.set(row.id, node);
                  } else {
                    rowElementsRef.current.delete(row.id);
                  }
                }}
                className={[
                  'transcript-diff-row',
                  `is-${row.status}`,
                  isFocused ? 'is-focused' : '',
                  isDeferred ? 'is-deferred' : '',
                ]
                  .filter(Boolean)
                  .join(' ')}
              >
                <div className="transcript-diff-row-head">
                  {selectable && onToggleRow ? (
                    <IconButton
                      tier="ghost"
                      size="sm"
                      className="transcript-diff-check"
                      icon={checked ? <CheckSquare size={15} /> : <Square size={15} />}
                      onClick={() => onToggleRow(row.id)}
                      disabled={!isChanged || isBusy}
                      aria-pressed={checked}
                      aria-label={t(`versions.diff.${row.status}`)}
                    />
                  ) : null}

                  <span className={`transcript-diff-status-pill is-${row.status}`}>
                    {t(`versions.diff.${row.status}`)}
                  </span>

                  {changedFields.map((field) => (
                    <span key={field} className="transcript-diff-field-chip">
                      {t(`versions.field.${field}`)}
                    </span>
                  ))}

                  <span className="transcript-diff-time">
                    {timingChanged && beforeRange && afterRange ? (
                      <>
                        <del className="transcript-diff-time-old">{beforeRange}</del>
                        <span className="transcript-diff-time-arrow">→</span>
                        <ins className="transcript-diff-time-new">{afterRange}</ins>
                      </>
                    ) : (
                      afterRange || beforeRange
                    )}
                  </span>

                  {onRestoreRow && isChanged ? (
                    <Tooltip content={t('versions.restore_single')} placement="top">
                      <button
                        type="button"
                        className="transcript-diff-row-restore"
                        onClick={() => onRestoreRow(row.id)}
                        disabled={isBusy}
                        aria-label={t('versions.restore_single')}
                      >
                        <Undo2 size={12} aria-hidden="true" />
                        <span>{t('versions.restore_single_short')}</span>
                      </button>
                    </Tooltip>
                  ) : null}
                </div>

                {showSpeaker ? (
                  <div className="transcript-diff-speaker-row">
                    <User size={12} aria-hidden="true" />
                    {speakerChanged ? (
                      <span className="transcript-diff-speaker-change">
                        <del className="transcript-diff-span is-removed">
                          {beforeSpeaker || t('versions.no_speaker')}
                        </del>
                        <span className="transcript-diff-time-arrow">→</span>
                        <ins className="transcript-diff-span is-added">
                          {afterSpeaker || t('versions.no_speaker')}
                        </ins>
                      </span>
                    ) : (
                      <span className="transcript-diff-speaker-name">
                        {afterSpeaker || beforeSpeaker}
                      </span>
                    )}
                  </div>
                ) : null}

                {viewMode === 'unified' ? (
                  <div className="transcript-diff-unified-body">
                    <div className={`transcript-diff-block is-${row.status}`}>
                      <p className="transcript-diff-text">
                        {row.status === 'modified' ? (
                          renderUnifiedSpans(textSpans)
                        ) : row.status === 'removed' ? (
                          <del className="transcript-diff-span is-removed">
                            {beforeText || t('versions.empty_segment')}
                          </del>
                        ) : row.status === 'added' ? (
                          <ins className="transcript-diff-span is-added">
                            {afterText || t('versions.empty_segment')}
                          </ins>
                        ) : (
                          afterText || beforeText || t('versions.empty_segment')
                        )}
                      </p>

                      {hasTranslation ? (
                        <div className="transcript-diff-translation">
                          <span className="transcript-diff-sub-label">
                            {t('versions.field.translation')}
                          </span>
                          <p className="transcript-diff-translation-text">
                            {row.status === 'modified' ? (
                              renderUnifiedSpans(translationSpans)
                            ) : row.status === 'removed' ? (
                              <del className="transcript-diff-span is-removed">
                                {beforeTranslation}
                              </del>
                            ) : row.status === 'added' ? (
                              <ins className="transcript-diff-span is-added">
                                {afterTranslation}
                              </ins>
                            ) : (
                              afterTranslation || beforeTranslation
                            )}
                          </p>
                        </div>
                      ) : null}
                    </div>
                  </div>
                ) : (
                  <div className="transcript-diff-split-columns">
                    <div
                      className={`transcript-diff-cell is-before ${row.status === 'removed' ? 'is-removed-cell' : ''}`}
                    >
                      <span className="transcript-diff-cell-label">{resolvedBeforeLabel}</span>
                      <p className="transcript-diff-text">
                        {row.status === 'modified' ? (
                          renderSplitSideSpans(textSpans, 'before')
                        ) : beforeText ? (
                          row.status === 'removed' ? (
                            <del className="transcript-diff-span is-removed">{beforeText}</del>
                          ) : (
                            beforeText
                          )
                        ) : (
                          <span className="transcript-diff-placeholder">
                            {t('versions.empty_segment')}
                          </span>
                        )}
                      </p>
                      {hasTranslation ? (
                        <div className="transcript-diff-translation">
                          <span className="transcript-diff-sub-label">
                            {t('versions.field.translation')}
                          </span>
                          <p className="transcript-diff-translation-text">
                            {beforeTranslation ? (
                              row.status === 'modified' ? (
                                renderSplitSideSpans(translationSpans, 'before')
                              ) : row.status === 'removed' ? (
                                <del className="transcript-diff-span is-removed">
                                  {beforeTranslation}
                                </del>
                              ) : (
                                beforeTranslation
                              )
                            ) : (
                              <span className="transcript-diff-placeholder">
                                {t('versions.empty_segment')}
                              </span>
                            )}
                          </p>
                        </div>
                      ) : null}
                    </div>

                    <div
                      className={`transcript-diff-cell is-after ${row.status === 'added' ? 'is-added-cell' : ''}`}
                    >
                      <span className="transcript-diff-cell-label">{resolvedAfterLabel}</span>
                      <p className="transcript-diff-text">
                        {row.status === 'modified' ? (
                          renderSplitSideSpans(textSpans, 'after')
                        ) : afterText ? (
                          row.status === 'added' ? (
                            <ins className="transcript-diff-span is-added">{afterText}</ins>
                          ) : (
                            afterText
                          )
                        ) : (
                          <span className="transcript-diff-placeholder">
                            {t('versions.empty_segment')}
                          </span>
                        )}
                      </p>
                      {hasTranslation ? (
                        <div className="transcript-diff-translation">
                          <span className="transcript-diff-sub-label">
                            {t('versions.field.translation')}
                          </span>
                          <p className="transcript-diff-translation-text">
                            {afterTranslation ? (
                              row.status === 'modified' ? (
                                renderSplitSideSpans(translationSpans, 'after')
                              ) : row.status === 'added' ? (
                                <ins className="transcript-diff-span is-added">
                                  {afterTranslation}
                                </ins>
                              ) : (
                                afterTranslation
                              )
                            ) : (
                              <span className="transcript-diff-placeholder">
                                {t('versions.empty_segment')}
                              </span>
                            )}
                          </p>
                        </div>
                      ) : null}
                    </div>
                  </div>
                )}
              </article>
            );
          })}
        </div>
      )}
    </div>
  );
}
