import { AlertTriangle, RefreshCw, Settings, SlidersHorizontal, Tv } from 'lucide-react';
import type React from 'react';
import { useCallback, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Dropdown, type DropdownOption } from '../../Dropdown';
import { SettingsTabContainer } from '../../settings/SettingsLayout';
import { Button, IconButton } from '../../ui/Button';
import { ToolHeroHeader, type ToolHeroStatusTone } from '../ToolHeroHeader';
import { EmbyLibraryToolbar } from './emby/EmbyLibraryToolbar';
import { EmbyMediaRow } from './emby/EmbyMediaRow';
import { EmbyPaginationBar } from './emby/EmbyPaginationBar';
import { EmbyPluginGuideModal } from './emby/EmbyPluginGuideModal';
import { EmbyProcessingSettingsModal } from './emby/EmbyProcessingSettingsModal';
import { EmbySeasonGroup } from './emby/EmbySeasonGroup';
import { EmbyServerConfigModal } from './emby/EmbyServerConfigModal';
import { EmbySubmitBar } from './emby/EmbySubmitBar';
import { itemHasTargetSubtitle } from './emby/embyLanguageUtils';
import { useEmbySync } from './emby/useEmbySync';
import { MediaServerManageModal } from './mediaServer/MediaServerManageModal';
import './ToolEmbySyncPanel.css';

export function ToolMediaServerSyncPanel(): React.JSX.Element {
  const { t } = useTranslation();
  const {
    profiles,
    activeProfileId,
    activeProfile,
    selectProfile,
    reloadProfiles,
    isManageModalOpen,
    setIsManageModalOpen,

    config,
    setConfig,
    serverInfo,
    isConnecting,
    connectionError,
    isConnected,
    handleConnect,
    handleLogin,
    isConfigModalOpen,
    setIsConfigModalOpen,
    isPluginModalOpen,
    setIsPluginModalOpen,

    libraries,
    selectedLibraryId,
    setSelectedLibraryId,
    items,
    filteredItems,
    selectableFilteredItems,
    isLoadingItems,
    fetchItems,
    currentPage,
    pageSize,
    totalCount,
    totalPages,
    goToPage,
    setPageSize,

    additionalPartsMap,
    expandedPartsIds,
    loadingPartsIds,
    partsErrorMap,
    toggleMovieParts,

    searchTerm,
    setSearchTerm,
    subtitleFilter,
    setSubtitleFilter,
    sortOrder,
    setSortOrder,
    targetLanguage,
    setTargetLanguage,

    sections,
    collapsedSeasons,
    toggleSeasonExpansion,

    selectedItemIds,
    queuedItemIds,
    toggleItemSelection,
    selectAllMissingInSeason,
    toggleSelectMissing,
    selectAllFiltered,
    deselectFiltered,
    audioTrackMap,
    handleAudioTrackChange,
    setSubtitleMode,
    setOverwriteExistingExternal,

    handleSubmitBatch,
    submittedNotice,
  } = useEmbySync();

  const [isProcessingSettingsModalOpen, setIsProcessingSettingsModalOpen] = useState(false);

  const totalSelectableCount = selectableFilteredItems.length;
  const selectedInFilteredCount = useMemo(() => {
    return selectableFilteredItems.filter((item) => selectedItemIds.has(item.id)).length;
  }, [selectableFilteredItems, selectedItemIds]);
  const totalSelectedCount = selectedItemIds.size;

  const missingSelectableItems = useMemo(() => {
    return selectableFilteredItems.filter((item) => !itemHasTargetSubtitle(item, targetLanguage));
  }, [selectableFilteredItems, targetLanguage]);

  const missingSelectableCount = missingSelectableItems.length;
  const isAllMissingSelected = useMemo(() => {
    return (
      missingSelectableCount > 0 &&
      missingSelectableItems.every((item) => selectedItemIds.has(item.id))
    );
  }, [missingSelectableCount, missingSelectableItems, selectedItemIds]);

  const handleToggleSelectAll = useCallback(
    (checked: boolean) => {
      if (checked) selectAllFiltered(selectableFilteredItems);
      else deselectFiltered(selectableFilteredItems);
    },
    [deselectFiltered, selectAllFiltered, selectableFilteredItems]
  );

  const handleToggleSelectMissing = useCallback(() => {
    toggleSelectMissing(selectableFilteredItems);
  }, [selectableFilteredItems, toggleSelectMissing]);

  const isJellyfin =
    serverInfo?.serverType === 'jellyfin' || activeProfile?.serverType === 'jellyfin';

  const statusTone: ToolHeroStatusTone = isConnecting
    ? 'active'
    : connectionError
      ? 'error'
      : !isConnected
        ? 'inactive'
        : serverInfo && !isJellyfin && !serverInfo.hasSubtitleManagerPlugin
          ? 'warning'
          : 'active';

  const statusText = isConnecting
    ? t('emby.connecting', { defaultValue: 'Connecting...' })
    : !isConnected || !serverInfo
      ? t('emby.not_connected', { defaultValue: 'Not Connected' })
      : `${serverInfo.serverName} (v${serverInfo.version})`;

  const serverDropdownOptions: DropdownOption[] = useMemo(() => {
    return profiles.map((p) => ({
      value: p.id,
      label: `[${p.serverType === 'jellyfin' ? 'Jellyfin' : 'Emby'}] ${p.name}`,
    }));
  }, [profiles]);

  return (
    <SettingsTabContainer id="tools-panel-emby_sync" ariaLabelledby="tools-tab-emby_sync">
      <div className="emby-sync-panel">
        <ToolHeroHeader
          id="emby-hero-header"
          icon={<Tv size={20} />}
          title={t('tools.media_server.title', { defaultValue: 'Media Server Subtitle Assistant' })}
          description={t('tools.media_server.desc', {
            defaultValue: 'Detect missing subtitles in Emby and Jellyfin with local transcription',
          })}
          statusText={statusText}
          statusTone={statusTone}
          hideSwitch={true}
          actions={
            <div className="emby-header-actions">
              {profiles.length > 1 && activeProfileId && (
                <div className="emby-server-switcher">
                  <Dropdown
                    options={serverDropdownOptions}
                    value={activeProfileId}
                    onChange={(val) => {
                      if (val) void selectProfile(val);
                    }}
                    disabled={isConnecting}
                  />
                </div>
              )}
              {isConnected && (
                <IconButton
                  tier="secondary"
                  size="sm"
                  icon={<RefreshCw size={14} className={isLoadingItems ? 'spin' : ''} />}
                  onClick={fetchItems}
                  disabled={isLoadingItems || isConnecting}
                  aria-label={t('common.refresh', { defaultValue: 'Refresh' })}
                  tooltipPos="bottom"
                />
              )}
              <Button
                tier="secondary"
                size="sm"
                leftIcon={<SlidersHorizontal size={14} />}
                onClick={() => setIsProcessingSettingsModalOpen(true)}
              >
                <span>
                  {t('emby.processing_settings', { defaultValue: 'Media Processing Settings' })}
                </span>
              </Button>
              <Button
                tier="secondary"
                size="sm"
                leftIcon={<Settings size={14} />}
                onClick={() => {
                  if (profiles.length > 0) {
                    setIsManageModalOpen(true);
                  } else {
                    setIsConfigModalOpen(true);
                  }
                }}
              >
                <span>
                  {isConnected
                    ? t('emby.server_settings', { defaultValue: 'Server Settings' })
                    : t('emby.connect_server', { defaultValue: 'Connect Server' })}
                </span>
              </Button>
            </div>
          }
        />

        {/* Plugin Missing Alert Banner - ONLY for Emby when plugin is missing */}
        {serverInfo && !isJellyfin && !serverInfo.hasSubtitleManagerPlugin && (
          <div className="emby-plugin-warning-bar" role="alert">
            <div className="emby-warning-content">
              <AlertTriangle size={15} />
              <span>
                {t('emby.plugin_missing_warning', {
                  defaultValue:
                    'Server plugin Emby.SubtitleManager is not detected. Automatic subtitle upload will be limited.',
                })}
              </span>
            </div>
            <Button tier="secondary" size="xs" onClick={() => setIsPluginModalOpen(true)}>
              {t('emby.get_plugin', { defaultValue: 'Plugin Guide' })}
            </Button>
          </div>
        )}

        {/* Main Content Area */}
        <div className="emby-sync-main-content">
          {isConnecting ? (
            <div className="emby-loading-state emby-state-card" role="status" aria-live="polite">
              <RefreshCw size={24} className="spin" aria-hidden="true" />
              <p>{t('emby.connecting', { defaultValue: 'Connecting to Emby Server...' })}</p>
            </div>
          ) : !isConnected ? (
            <div className="emby-disconnected-card">
              <div className="emby-empty-icon-wrap" aria-hidden="true">
                <Tv size={28} />
              </div>
              <div className="emby-platform-pills" aria-hidden="true">
                <span className="emby-platform-pill">Emby</span>
                <span className="emby-platform-pill">Jellyfin</span>
              </div>
              <div className="emby-disconnected-copy">
                <h3>{t('emby.welcome_title', { defaultValue: 'Connect to your Emby Server' })}</h3>
                <p>
                  {t('emby.welcome_desc', {
                    defaultValue:
                      'Connect to your Emby media server with an administrator account to browse libraries, select movies or TV series, transcribe audio offline with Sona, and sync subtitles directly back.',
                  })}
                </p>
              </div>
              {connectionError && (
                <div
                  className="emby-alert-box emby-alert-error emby-disconnected-error"
                  role="alert"
                >
                  <AlertTriangle size={15} className="emby-alert-icon" aria-hidden="true" />
                  <span>{connectionError}</span>
                </div>
              )}
              <Button
                tier="primary"
                leftIcon={<Settings size={15} />}
                onClick={() => setIsConfigModalOpen(true)}
              >
                <span>{t('emby.configure_now', { defaultValue: 'Configure Server' })}</span>
              </Button>
            </div>
          ) : (
            <>
              <EmbyLibraryToolbar
                libraries={libraries}
                selectedLibraryId={selectedLibraryId}
                onSelectLibrary={setSelectedLibraryId}
                searchTerm={searchTerm}
                onSearchChange={setSearchTerm}
                targetLanguage={targetLanguage}
                onTargetLanguageChange={setTargetLanguage}
                filteredCount={filteredItems.length}
                totalCount={items.length}
                subtitleFilter={subtitleFilter}
                onSubtitleFilterChange={setSubtitleFilter}
                sortOrder={sortOrder}
                onSortOrderChange={setSortOrder}
              />

              <div className="emby-media-list-container">
                {isLoadingItems ? (
                  <div
                    className="emby-loading-state emby-state-card"
                    role="status"
                    aria-live="polite"
                  >
                    <RefreshCw size={22} className="spin" aria-hidden="true" />
                    <p>
                      {t('emby.loading_items', { defaultValue: 'Loading media library items...' })}
                    </p>
                  </div>
                ) : connectionError && filteredItems.length === 0 ? (
                  <div
                    className="emby-empty-media-card emby-state-card emby-state-error"
                    role="alert"
                  >
                    <AlertTriangle size={22} className="emby-state-error-icon" aria-hidden="true" />
                    <p className="emby-state-error-text">{connectionError}</p>
                    <Button
                      tier="secondary"
                      size="sm"
                      leftIcon={<RefreshCw size={14} className={isLoadingItems ? 'spin' : ''} />}
                      onClick={fetchItems}
                      disabled={isLoadingItems || isConnecting}
                    >
                      <span>{t('common.retry', { defaultValue: 'Retry' })}</span>
                    </Button>
                  </div>
                ) : filteredItems.length === 0 ? (
                  <div className="emby-empty-media-card emby-state-card">
                    <p>
                      {subtitleFilter !== 'all' && totalCount > 0
                        ? t('emby.no_items_current_page_filter', {
                            defaultValue:
                              'No media items match the subtitle filter on this page. Try another page.',
                          })
                        : t('emby.no_items_found', {
                            defaultValue: 'No media items found matching the current filter.',
                          })}
                    </p>
                  </div>
                ) : (
                  <div className="emby-media-groups-list">
                    {sections.map(({ key, seasonLabel, items: group }) =>
                      seasonLabel ? (
                        <EmbySeasonGroup
                          key={key}
                          seasonKey={key}
                          seasonLabel={seasonLabel}
                          seasonItems={group}
                          isExpanded={!collapsedSeasons.has(key)}
                          onToggleExpand={toggleSeasonExpansion}
                          targetLanguage={targetLanguage}
                          selectedItemIds={selectedItemIds}
                          queuedItemIds={queuedItemIds}
                          audioTrackMap={audioTrackMap}
                          onToggleSelect={toggleItemSelection}
                          onAudioTrackChange={handleAudioTrackChange}
                          onSelectAllMissingInSeason={selectAllMissingInSeason}
                        />
                      ) : (
                        <div key={key} className="emby-standalone-list">
                          {group.flatMap((item) => {
                            const hasParts = (item.partCount ?? 0) > 1;
                            const isPartsExpanded = hasParts && expandedPartsIds.has(item.id);
                            const isPartsLoading = hasParts && loadingPartsIds.has(item.id);
                            const partsError = hasParts ? partsErrorMap[item.id] : undefined;
                            const parts = isPartsExpanded
                              ? (additionalPartsMap[item.id] ?? [])
                                  .map((part, originalIdx) => ({
                                    part,
                                    partNumber: originalIdx + 2,
                                  }))
                                  .filter(({ part }) =>
                                    subtitleFilter === 'all'
                                      ? true
                                      : itemHasTargetSubtitle(part, targetLanguage) ===
                                        (subtitleFilter === 'present')
                                  )
                              : [];
                            const rows: React.JSX.Element[] = [
                              <EmbyMediaRow
                                key={item.id}
                                item={item}
                                targetLanguage={targetLanguage}
                                isSelected={selectedItemIds.has(item.id)}
                                isQueued={queuedItemIds.has(item.id)}
                                selectedAudioIndex={audioTrackMap[item.id]}
                                onToggleSelect={toggleItemSelection}
                                onAudioTrackChange={handleAudioTrackChange}
                                partCount={item.partCount}
                                isPartsExpanded={isPartsExpanded}
                                isPartsLoading={isPartsLoading}
                                onToggleParts={toggleMovieParts}
                              />,
                            ];
                            if (isPartsExpanded && isPartsLoading) {
                              rows.push(
                                <div
                                  key={`${item.id}-parts-loading`}
                                  className="emby-parts-status-row"
                                  role="status"
                                >
                                  <RefreshCw size={12} className="spin" aria-hidden="true" />
                                  <span>
                                    {t('emby.parts_loading', {
                                      defaultValue: 'Loading additional parts...',
                                    })}
                                  </span>
                                </div>
                              );
                            } else if (isPartsExpanded && partsError) {
                              rows.push(
                                <div
                                  key={`${item.id}-parts-error`}
                                  className="emby-parts-status-row emby-parts-error-row"
                                  role="alert"
                                >
                                  <span>
                                    {t('emby.parts_load_error', {
                                      error: partsError,
                                      defaultValue: `Failed to load additional parts: ${partsError}`,
                                    })}
                                  </span>
                                  <Button
                                    tier="secondary"
                                    size="xs"
                                    disabled={isPartsLoading}
                                    onClick={() => void toggleMovieParts(item, { retry: true })}
                                  >
                                    {t('common.retry', { defaultValue: 'Retry' })}
                                  </Button>
                                </div>
                              );
                            } else if (isPartsExpanded) {
                              for (const { part, partNumber } of parts) {
                                rows.push(
                                  <EmbyMediaRow
                                    key={part.id}
                                    item={part}
                                    targetLanguage={targetLanguage}
                                    isSelected={selectedItemIds.has(part.id)}
                                    isQueued={queuedItemIds.has(part.id)}
                                    selectedAudioIndex={audioTrackMap[part.id]}
                                    onToggleSelect={toggleItemSelection}
                                    onAudioTrackChange={handleAudioTrackChange}
                                    isPartRow
                                    partBadge={t('emby.part_label', {
                                      part: partNumber,
                                      defaultValue: `P${partNumber}`,
                                    })}
                                  />
                                );
                              }
                            }
                            return rows;
                          })}
                        </div>
                      )
                    )}
                  </div>
                )}

                <EmbyPaginationBar
                  currentPage={currentPage}
                  totalPages={totalPages}
                  totalCount={totalCount}
                  pageSize={pageSize}
                  isLoading={isLoadingItems}
                  isFilteredOnCurrentPage={subtitleFilter !== 'all'}
                  onPageChange={goToPage}
                  onPageSizeChange={setPageSize}
                />
              </div>

              <EmbySubmitBar
                selectedCount={totalSelectedCount}
                selectedInCurrentPageCount={selectedInFilteredCount}
                totalSelectableCount={totalSelectableCount}
                missingSelectableCount={missingSelectableCount}
                isAllMissingSelected={isAllMissingSelected}
                onToggleSelectAll={handleToggleSelectAll}
                onToggleSelectMissing={handleToggleSelectMissing}
                disabled={isLoadingItems}
                onSubmitBatch={handleSubmitBatch}
                submittedNotice={submittedNotice}
              />
            </>
          )}
        </div>

        {/* Modals */}
        <EmbyServerConfigModal
          isOpen={isConfigModalOpen}
          onClose={() => setIsConfigModalOpen(false)}
          config={config}
          onChangeConfig={setConfig}
          isConnecting={isConnecting}
          connectionError={connectionError}
          onConnect={handleConnect}
          onLogin={handleLogin}
        />

        <MediaServerManageModal
          isOpen={isManageModalOpen}
          onClose={() => setIsManageModalOpen(false)}
          profiles={profiles}
          activeProfileId={activeProfileId}
          onProfilesUpdated={reloadProfiles}
          onSelectActiveProfile={selectProfile}
        />

        <EmbyPluginGuideModal
          isOpen={isPluginModalOpen}
          onClose={() => setIsPluginModalOpen(false)}
        />

        <EmbyProcessingSettingsModal
          isOpen={isProcessingSettingsModalOpen}
          onClose={() => setIsProcessingSettingsModalOpen(false)}
          onSaved={(overrides) => {
            if (overrides.defaultSubtitleMode) {
              setSubtitleMode(overrides.defaultSubtitleMode);
            }
            if (overrides.overwriteExistingExternal !== undefined) {
              setOverwriteExistingExternal(overrides.overwriteExistingExternal);
            }
          }}
        />
      </div>
    </SettingsTabContainer>
  );
}

export const ToolEmbySyncPanel = ToolMediaServerSyncPanel;
