import { ChevronDown, ChevronRight } from 'lucide-react';
import React, { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import type { EmbyMediaItem } from '../../../../types/emby';
import { Button } from '../../../ui/Button';
import { EmbyMediaRow } from './EmbyMediaRow';
import { itemHasTargetSubtitle } from './embyLanguageUtils';

export interface EmbySeasonGroupProps {
  seasonKey: string;
  seasonLabel: string;
  seasonItems: EmbyMediaItem[];
  isExpanded: boolean;
  onToggleExpand: (key: string) => void;
  targetLanguage: string;
  selectedItemIds: Set<string>;
  queuedItemIds: Set<string>;
  audioTrackMap: Record<string, number>;
  onToggleSelect: (id: string) => void;
  onAudioTrackChange: (itemId: string, streamIndex: number) => void;
  onSelectAllMissingInSeason: (items: EmbyMediaItem[]) => void;
}

export const EmbySeasonGroup = React.memo(function EmbySeasonGroup({
  seasonKey,
  seasonLabel,
  seasonItems,
  isExpanded,
  onToggleExpand,
  targetLanguage,
  selectedItemIds,
  queuedItemIds,
  audioTrackMap,
  onToggleSelect,
  onAudioTrackChange,
  onSelectAllMissingInSeason,
}: EmbySeasonGroupProps): React.JSX.Element {
  const { t } = useTranslation();

  const missingCount = useMemo(
    () => seasonItems.filter((item) => !itemHasTargetSubtitle(item, targetLanguage)).length,
    [seasonItems, targetLanguage]
  );

  const selectableMissingCount = useMemo(
    () =>
      seasonItems.filter(
        (item) => !itemHasTargetSubtitle(item, targetLanguage) && !queuedItemIds.has(item.id)
      ).length,
    [seasonItems, targetLanguage, queuedItemIds]
  );

  return (
    <div className="emby-season-group">
      <div className="emby-season-header">
        <div
          className="emby-season-title"
          onClick={() => onToggleExpand(seasonKey)}
          role="button"
          tabIndex={0}
          onKeyDown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              onToggleExpand(seasonKey);
            }
          }}
          aria-expanded={isExpanded}
        >
          {isExpanded ? <ChevronDown size={16} /> : <ChevronRight size={16} />}
          <span className="emby-season-name">{seasonLabel}</span>
          <span className="emby-season-count">
            {t('emby.episodes_count', {
              count: seasonItems.length,
              defaultValue: `(${seasonItems.length} episodes)`,
            })}
          </span>
          {missingCount > 0 ? (
            <span className="emby-badge emby-badge-missing">
              {t('emby.missing_target_count', {
                count: missingCount,
                defaultValue: `${missingCount} missing`,
              })}
            </span>
          ) : (
            <span className="emby-badge emby-badge-complete">
              {t('emby.all_have_target', { defaultValue: 'All have subtitles' })}
            </span>
          )}
        </div>

        <div className="emby-season-actions">
          <Button
            tier="secondary"
            size="xs"
            onClick={() => onSelectAllMissingInSeason(seasonItems)}
            disabled={selectableMissingCount === 0}
          >
            {t('emby.select_season_missing', {
              defaultValue: 'Select Missing Episodes in Season',
            })}
          </Button>
        </div>
      </div>

      {isExpanded && (
        <div className="emby-season-episodes">
          {seasonItems.map((item) => (
            <EmbyMediaRow
              key={item.id}
              item={item}
              targetLanguage={targetLanguage}
              isSelected={selectedItemIds.has(item.id)}
              isQueued={queuedItemIds.has(item.id)}
              selectedAudioIndex={audioTrackMap[item.id]}
              onToggleSelect={onToggleSelect}
              onAudioTrackChange={onAudioTrackChange}
            />
          ))}
        </div>
      )}
    </div>
  );
});
