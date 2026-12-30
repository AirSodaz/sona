import { ArrowRight, ChevronLeft, ChevronRight } from 'lucide-react';
import type React from 'react';
import { useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Dropdown, type DropdownOption } from '../../../Dropdown';
import { type MediaPageSize, PAGE_SIZE_OPTIONS } from './useEmbySync';

export interface EmbyPaginationBarProps {
  currentPage: number;
  totalPages: number;
  totalCount: number;
  pageSize: MediaPageSize;
  isLoading?: boolean;
  isFilteredOnCurrentPage?: boolean;
  onPageChange: (page: number) => void;
  onPageSizeChange: (size: MediaPageSize) => void;
}

function buildPageNumbers(
  current: number,
  total: number
): (number | 'ellipsis-left' | 'ellipsis-right')[] {
  if (total <= 7) {
    return Array.from({ length: total }, (_, idx) => idx + 1);
  }
  const pages: (number | 'ellipsis-left' | 'ellipsis-right')[] = [1];
  const start = Math.max(2, current - 1);
  const end = Math.min(total - 1, current + 1);

  if (start > 2) pages.push('ellipsis-left');
  for (let p = start; p <= end; p++) {
    pages.push(p);
  }
  if (end < total - 1) pages.push('ellipsis-right');
  pages.push(total);
  return pages;
}

export function EmbyPaginationBar({
  currentPage,
  totalPages,
  totalCount,
  pageSize,
  isLoading = false,
  isFilteredOnCurrentPage = false,
  onPageChange,
  onPageSizeChange,
}: EmbyPaginationBarProps): React.JSX.Element | null {
  const { t } = useTranslation();
  const [jumpValue, setJumpValue] = useState(String(currentPage));

  useEffect(() => {
    setJumpValue(String(currentPage));
  }, [currentPage]);

  const handleJumpSubmit = (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (isLoading) return;
    const trimmed = jumpValue.trim();
    if (!/^\d+$/.test(trimmed)) {
      setJumpValue(String(currentPage));
      return;
    }
    const parsed = Number.parseInt(trimmed, 10);
    const clamped = Math.max(1, Math.min(parsed, totalPages));
    setJumpValue(String(clamped));
    if (clamped !== currentPage) {
      onPageChange(clamped);
    }
  };

  const pageSizeOptions: DropdownOption[] = useMemo(
    () =>
      PAGE_SIZE_OPTIONS.map((size) => ({
        value: String(size),
        label: t('emby.pagination_page_size', {
          size,
          defaultValue: `${size} / page`,
        }),
      })),
    [t]
  );

  const pageNumbers = useMemo(
    () => buildPageNumbers(currentPage, totalPages),
    [currentPage, totalPages]
  );

  if (totalCount <= 0) return null;

  const rangeStart = (currentPage - 1) * pageSize + 1;
  const rangeEnd = Math.min(currentPage * pageSize, totalCount);
  const hasPendingJump = jumpValue.trim() !== '' && jumpValue.trim() !== String(currentPage);

  return (
    <nav
      className="emby-pagination-bar"
      aria-label={t('emby.pagination_label', { defaultValue: 'Pagination' })}
    >
      <div className="emby-pagination-info">
        <span className="emby-pagination-summary">
          {t('emby.pagination_summary', {
            start: rangeStart,
            end: rangeEnd,
            total: totalCount,
            defaultValue: `${rangeStart}-${rangeEnd} / ${totalCount}`,
          })}
        </span>
        {isFilteredOnCurrentPage && (
          <span className="emby-pagination-filter-hint">
            {t('emby.filter_current_page_only', { defaultValue: 'Current page only' })}
          </span>
        )}
      </div>

      {totalPages > 1 ? (
        <div className="emby-pagination-pages">
          <button
            type="button"
            className="emby-page-btn emby-page-nav-btn"
            disabled={isLoading || currentPage <= 1}
            onClick={() => onPageChange(currentPage - 1)}
            aria-label={t('emby.pagination_prev', { defaultValue: 'Previous page' })}
          >
            <ChevronLeft size={14} aria-hidden="true" />
          </button>
          {pageNumbers.map((entry) =>
            typeof entry === 'number' ? (
              <button
                key={entry}
                type="button"
                className={`emby-page-btn ${entry === currentPage ? 'active' : ''}`}
                disabled={isLoading}
                aria-current={entry === currentPage ? 'page' : undefined}
                onClick={() => onPageChange(entry)}
              >
                {entry}
              </button>
            ) : (
              <span key={entry} className="emby-page-ellipsis" aria-hidden="true">
                …
              </span>
            )
          )}
          <button
            type="button"
            className="emby-page-btn emby-page-nav-btn"
            disabled={isLoading || currentPage >= totalPages}
            onClick={() => onPageChange(currentPage + 1)}
            aria-label={t('emby.pagination_next', { defaultValue: 'Next page' })}
          >
            <ChevronRight size={14} aria-hidden="true" />
          </button>
        </div>
      ) : (
        <div className="emby-pagination-spacer" aria-hidden="true" />
      )}

      <div className="emby-pagination-controls">
        {totalPages > 1 && (
          <form
            className={`emby-page-jump ${hasPendingJump ? 'is-dirty' : ''}`}
            onSubmit={handleJumpSubmit}
          >
            <input
              type="text"
              inputMode="numeric"
              className="emby-page-jump-input"
              value={jumpValue}
              disabled={isLoading}
              aria-label={t('emby.pagination_jump_input', { defaultValue: 'Jump to page' })}
              onFocus={(event) => event.currentTarget.select()}
              onChange={(event) => {
                const digits = event.target.value.replace(/\D/g, '');
                setJumpValue(digits);
              }}
              onBlur={(event) => {
                // Keep the raw value when focus moves to the form's submit ("Go") button so
                // handleJumpSubmit can clamp and navigate instead of silently resetting.
                if (
                  event.relatedTarget instanceof Node &&
                  event.currentTarget.form?.contains(event.relatedTarget)
                ) {
                  return;
                }
                const trimmed = jumpValue.trim();
                const parsed = Number.parseInt(trimmed, 10);
                if (!/^\d+$/.test(trimmed) || parsed < 1 || parsed > totalPages) {
                  setJumpValue(String(currentPage));
                }
              }}
            />
            <span className="emby-page-jump-total" aria-hidden="true">
              / {totalPages}
            </span>
            <button
              type="submit"
              className="emby-page-jump-btn"
              disabled={isLoading}
              aria-label={t('emby.pagination_jump_go', { defaultValue: 'Go' })}
            >
              <ArrowRight size={13} aria-hidden="true" />
            </button>
          </form>
        )}

        <div className="emby-pagination-size">
          <Dropdown
            className="emby-page-size-dropdown"
            options={pageSizeOptions}
            value={String(pageSize)}
            onChange={(val) => {
              const parsed = Number(val);
              if (PAGE_SIZE_OPTIONS.includes(parsed as MediaPageSize)) {
                onPageSizeChange(parsed as MediaPageSize);
              }
            }}
            disabled={isLoading}
            aria-label={t('emby.pagination_page_size_label', { defaultValue: 'Items per page' })}
          />
        </div>
      </div>
    </nav>
  );
}
