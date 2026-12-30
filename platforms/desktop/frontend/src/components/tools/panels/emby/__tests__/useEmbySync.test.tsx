import { act, cleanup, renderHook, waitFor } from '@testing-library/react';
import type * as ReactI18Next from 'react-i18next';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type * as EmbyServiceModule from '../../../../../services/emby/embyService';
import * as embyService from '../../../../../services/emby/embyService';
import { saveEmbyToolOverrides } from '../../../../../services/emby/embySettingsService';
import type * as MediaServerServiceModule from '../../../../../services/mediaServer/mediaServerService';
import * as mediaServerService from '../../../../../services/mediaServer/mediaServerService';
import { useBatchQueueStore } from '../../../../../stores/batchQueueStore';
import { useConfigStore } from '../../../../../stores/configStore';
import { useToolsStore } from '../../../../../stores/toolsStore';
import { useTranscriptStore } from '../../../../../stores/transcriptStore';
import type { MediaServerProfile } from '../../../../../types/mediaServer';
import { useEmbySync } from '../useEmbySync';

vi.mock('react-i18next', async (importOriginal) => {
  const actual = await importOriginal<typeof ReactI18Next>();
  return {
    ...actual,
    useTranslation: () => ({
      t: (key: string, opts?: { defaultValue?: string }) => opts?.defaultValue ?? key,
      i18n: { language: 'zh-CN' },
    }),
  };
});

vi.mock('../../../../../services/mediaServer/mediaServerService', async (importOriginal) => {
  const actual = await importOriginal<typeof MediaServerServiceModule>();
  return {
    ...actual,
    listMediaServerProfiles: vi.fn(),
    saveMediaServerProfile: vi.fn(),
    setActiveMediaServerProfile: vi.fn(),
    testMediaServerConnection: vi.fn(),
    getMediaServerLibraries: vi.fn(),
    getMediaServerItems: vi.fn(),
    getMediaServerAdditionalParts: vi.fn(),
  };
});

vi.mock('../../../../../services/emby/embyService', async (importOriginal) => {
  const actual = await importOriginal<typeof EmbyServiceModule>();
  return {
    ...actual,
    getEmbyConfig: vi.fn(),
    saveEmbyConfig: vi.fn(),
    testEmbyConnection: vi.fn(),
    loginEmby: vi.fn(),
    getEmbyLibraries: vi.fn(),
    getEmbyItems: vi.fn(),
    getEmbyAdditionalParts: vi.fn(),
    getEmbyProcessingSettings: vi.fn(),
  };
});

vi.mock('../../../../../services/recoveryService', () => ({
  persistQueueRecoverySnapshot: vi.fn(),
  toBatchQueueItem: vi.fn((x) => x),
}));

const embyProfile: MediaServerProfile = {
  id: 'default-emby',
  name: 'Home Emby',
  serverType: 'emby',
  serverUrl: 'http://emby.local:8096',
  apiKey: 'emby-key',
  allowInvalidCerts: false,
  createdAt: 1000,
  updatedAt: 1000,
};

const jellyfinProfile: MediaServerProfile = {
  id: 'jf-1',
  name: 'Remote Jellyfin',
  serverType: 'jellyfin',
  serverUrl: 'https://jellyfin.local:8920',
  apiKey: 'jf-key',
  allowInvalidCerts: true,
  createdAt: 2000,
  updatedAt: 2000,
};

describe('useEmbySync', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    useConfigStore.getState().setConfig({ activeMediaServerId: undefined });
    useToolsStore.setState({ embyServerName: null });
    useBatchQueueStore.setState({ queueItems: [], activeItemId: null, isQueuePaused: true });
    useTranscriptStore.setState({ mode: 'tools', ingestionFocus: 'batch' });
    vi.mocked(embyService.getEmbyProcessingSettings).mockResolvedValue(null);
  });

  afterEach(() => {
    useBatchQueueStore.setState({ queueItems: [], activeItemId: null, isQueuePaused: false });
    cleanup();
  });

  it('restores persisted activeMediaServerId on mount without calling saveEmbyConfig', async () => {
    useConfigStore.getState().setConfig({ activeMediaServerId: 'jf-1' });
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([
      embyProfile,
      jellyfinProfile,
    ]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-jf-guid',
      serverName: 'Remote Jellyfin',
      version: '10.9.1',
      hasSubtitleManagerPlugin: true,
      serverType: 'jellyfin',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-jf', name: 'Movies', collectionType: 'movies' },
    ]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 0,
      items: [],
    });

    const { result } = renderHook(() => useEmbySync());

    await waitFor(() => {
      expect(result.current.isConnected).toBe(true);
    });

    expect(result.current.activeProfileId).toBe('jf-1');
    expect(result.current.activeProfile?.serverType).toBe('jellyfin');
    expect(mediaServerService.getMediaServerLibraries).toHaveBeenCalledWith('jf-1');
    expect(embyService.saveEmbyConfig).not.toHaveBeenCalled();
  });

  it('does not fall back to legacy Emby libraries when Jellyfin returns no libraries', async () => {
    useConfigStore.getState().setConfig({ activeMediaServerId: 'jf-1' });
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([jellyfinProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-jf-guid',
      serverName: 'Remote Jellyfin',
      version: '10.9.1',
      hasSubtitleManagerPlugin: true,
      serverType: 'jellyfin',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 0,
      items: [],
    });
    vi.mocked(embyService.getEmbyLibraries).mockResolvedValue([
      { id: 'legacy-emby-library', name: 'Legacy Emby Library' },
    ]);

    const { result } = renderHook(() => useEmbySync());

    await waitFor(() => {
      expect(result.current.isConnected).toBe(true);
    });

    expect(result.current.libraries).toEqual([]);
    expect(embyService.getEmbyLibraries).not.toHaveBeenCalled();
  });

  it('keeps the legacy library fallback for the default Emby profile', async () => {
    useConfigStore.getState().setConfig({ activeMediaServerId: 'default-emby' });
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([embyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 0,
      items: [],
    });
    vi.mocked(embyService.getEmbyLibraries).mockResolvedValue([
      { id: 'legacy-library', name: 'Legacy Library' },
    ]);

    const { result } = renderHook(() => useEmbySync());

    await waitFor(() => {
      expect(result.current.isConnected).toBe(true);
    });

    expect(result.current.libraries).toEqual([{ id: 'legacy-library', name: 'Legacy Library' }]);
    expect(mediaServerService.getMediaServerLibraries).toHaveBeenCalledWith('default-emby');
    expect(embyService.getEmbyLibraries).toHaveBeenCalledTimes(1);
  });

  it('does not use legacy Emby connection checks for a Jellyfin profile', async () => {
    useConfigStore.getState().setConfig({ activeMediaServerId: 'jf-1' });
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([jellyfinProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockRejectedValue(
      new Error('Jellyfin connection failed')
    );
    vi.mocked(embyService.testEmbyConnection).mockResolvedValue({
      id: 'wrong-server',
      serverName: 'Legacy Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });

    const { result } = renderHook(() => useEmbySync());

    await waitFor(() => {
      expect(result.current.connectionError).toBe('Jellyfin connection failed');
    });

    expect(embyService.testEmbyConnection).not.toHaveBeenCalled();
  });

  it('selectProfile switches to Jellyfin without overwriting legacy Emby config', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([
      embyProfile,
      jellyfinProfile,
    ]);
    vi.mocked(mediaServerService.setActiveMediaServerProfile).mockResolvedValue(undefined);
    vi.mocked(mediaServerService.testMediaServerConnection)
      .mockResolvedValueOnce({
        id: 'srv-emby-guid',
        serverName: 'Home Emby',
        version: '4.8.8.0',
        hasSubtitleManagerPlugin: true,
        serverType: 'emby',
      })
      .mockResolvedValueOnce({
        id: 'srv-jf-guid',
        serverName: 'Remote Jellyfin',
        version: '10.9.1',
        hasSubtitleManagerPlugin: true,
        serverType: 'jellyfin',
      });
    vi.mocked(mediaServerService.getMediaServerLibraries)
      .mockResolvedValueOnce([{ id: 'lib-emby', name: 'Emby Movies' }])
      .mockResolvedValueOnce([{ id: 'lib-jf', name: 'JF Movies' }]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 0,
      items: [],
    });

    const { result } = renderHook(() => useEmbySync());

    await waitFor(() => {
      expect(result.current.activeProfileId).toBe('default-emby');
      expect(result.current.isConnected).toBe(true);
    });

    await act(async () => {
      await result.current.selectProfile('jf-1');
    });

    expect(mediaServerService.setActiveMediaServerProfile).toHaveBeenCalledWith('jf-1');
    expect(result.current.activeProfileId).toBe('jf-1');
    expect(result.current.serverInfo?.serverName).toBe('Remote Jellyfin');
    expect(mediaServerService.getMediaServerLibraries).toHaveBeenLastCalledWith('jf-1');
    expect(embyService.saveEmbyConfig).not.toHaveBeenCalled();
  });

  it('does not fall back to legacy Emby items when a Jellyfin item request fails', async () => {
    useConfigStore.getState().setConfig({ activeMediaServerId: 'jf-1' });
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([jellyfinProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-jf-guid',
      serverName: 'Remote Jellyfin',
      version: '10.9.1',
      hasSubtitleManagerPlugin: true,
      serverType: 'jellyfin',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-jf', name: 'Movies' },
    ]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 0,
      items: [],
    });
    vi.mocked(embyService.getEmbyItems).mockResolvedValue({
      totalRecordCount: 1,
      items: [
        {
          id: 'legacy-emby-item',
          name: 'Legacy Item',
          hasChineseSubtitles: false,
          hasEmbeddedChinese: false,
          mediaStreams: [],
        },
      ],
    });

    const { result } = renderHook(() => useEmbySync());

    await waitFor(() => {
      expect(result.current.isConnected).toBe(true);
      expect(mediaServerService.getMediaServerItems).toHaveBeenCalled();
    });
    vi.mocked(embyService.getEmbyItems).mockClear();
    vi.mocked(mediaServerService.getMediaServerItems).mockRejectedValueOnce(
      new Error('Jellyfin item request failed')
    );

    await act(async () => {
      await result.current.fetchItems();
    });

    expect(embyService.getEmbyItems).not.toHaveBeenCalled();
    expect(result.current.connectionError).toBe('Jellyfin item request failed');
  });

  it('handleLogin syncs new Emby profile before fetching libraries even when Jellyfin was active', async () => {
    useConfigStore.getState().setConfig({ activeMediaServerId: 'jf-1' });
    vi.mocked(mediaServerService.listMediaServerProfiles)
      .mockResolvedValueOnce([jellyfinProfile])
      .mockResolvedValueOnce([jellyfinProfile, embyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-jf-guid',
      serverName: 'Remote Jellyfin',
      version: '10.9.1',
      hasSubtitleManagerPlugin: true,
      serverType: 'jellyfin',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Movies' },
    ]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 0,
      items: [],
    });
    vi.mocked(embyService.loginEmby).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(embyService.getEmbyConfig).mockResolvedValue({
      serverUrl: embyProfile.serverUrl,
      apiKey: embyProfile.apiKey,
      allowInvalidCerts: false,
    });

    const { result } = renderHook(() => useEmbySync());

    await waitFor(() => {
      expect(result.current.activeProfileId).toBe('jf-1');
    });

    await act(async () => {
      await result.current.handleLogin({
        serverUrl: 'http://emby.local:8096',
        username: 'admin',
        password: 'pw',
        allowInvalidCerts: false,
      });
    });

    expect(result.current.activeProfileId).toBe('default-emby');
    expect(mediaServerService.getMediaServerLibraries).toHaveBeenLastCalledWith('default-emby');
  });

  it('handleSubmitBatch preserves audioTrackLanguage when asrLanguage override is auto', async () => {
    saveEmbyToolOverrides({ asrLanguage: 'auto' });
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([embyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Anime' },
    ]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 1,
      items: [
        {
          id: 'anime-1',
          name: 'Episode 1',
          itemType: 'Episode',
          hasChineseSubtitles: false,
          hasEmbeddedChinese: false,
          mediaStreams: [
            {
              index: 1,
              streamType: 'Audio',
              language: 'jpn',
              isExternal: false,
              isForced: false,
              isDefault: true,
            },
          ],
        },
      ],
    });

    const { result } = renderHook(() => useEmbySync());

    await waitFor(() => {
      expect(result.current.items).toHaveLength(1);
    });

    act(() => {
      result.current.toggleItemSelection('anime-1');
    });
    act(() => {
      result.current.handleSubmitBatch();
    });

    const queue = useBatchQueueStore.getState().queueItems;
    expect(queue).toHaveLength(1);
    expect(queue[0].mediaServerContext?.serverId).toBe('default-emby');
    expect(queue[0].mediaServerContext?.sourceLanguage).toBe('auto');
    expect(queue[0].mediaServerContext?.audioTrackLanguage).toBe('ja');
    expect(result.current.queuedItemIds.has('anime-1')).toBe(true);
  });

  it('persists selectProfile selection in useConfigStore across unmount and remount', async () => {
    useConfigStore.getState().setConfig({ activeMediaServerId: 'default-emby' });
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([
      embyProfile,
      jellyfinProfile,
    ]);
    vi.mocked(mediaServerService.setActiveMediaServerProfile).mockResolvedValue(undefined);
    vi.mocked(mediaServerService.testMediaServerConnection)
      .mockResolvedValueOnce({
        id: 'srv-emby-guid',
        serverName: 'Home Emby',
        version: '4.8.8.0',
        hasSubtitleManagerPlugin: true,
        serverType: 'emby',
      })
      .mockResolvedValue({
        id: 'srv-jf-guid',
        serverName: 'Remote Jellyfin',
        version: '10.9.1',
        hasSubtitleManagerPlugin: true,
        serverType: 'jellyfin',
      });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Movies' },
    ]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 0,
      items: [],
    });

    const first = renderHook(() => useEmbySync());
    await waitFor(() => {
      expect(first.result.current.activeProfileId).toBe('default-emby');
    });

    await act(async () => {
      await first.result.current.selectProfile('jf-1');
    });
    expect(useConfigStore.getState().config.activeMediaServerId).toBe('jf-1');
    first.unmount();

    const remounted = renderHook(() => useEmbySync());
    await waitFor(() => {
      expect(remounted.result.current.isConnected).toBe(true);
    });
    expect(remounted.result.current.activeProfileId).toBe('jf-1');
  });

  it('calls saveEmbyConfig instead of overwriting named profile when handleConnect uses a different URL', async () => {
    const namedEmby: MediaServerProfile = {
      id: 'emby-work',
      name: 'Work Emby',
      serverType: 'emby',
      serverUrl: 'http://work.local:8096',
      apiKey: 'work-key',
      allowInvalidCerts: false,
      createdAt: 1000,
      updatedAt: 1000,
    };
    useConfigStore.getState().setConfig({ activeMediaServerId: 'emby-work' });
    vi.mocked(mediaServerService.listMediaServerProfiles)
      .mockResolvedValueOnce([namedEmby])
      .mockResolvedValueOnce([
        namedEmby,
        {
          ...embyProfile,
          serverUrl: 'http://home.local:8096',
          apiKey: 'home-key',
        },
      ]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Movies' },
    ]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 0,
      items: [],
    });
    vi.mocked(embyService.saveEmbyConfig).mockResolvedValue(undefined);

    const { result } = renderHook(() => useEmbySync());
    await waitFor(() => {
      expect(result.current.activeProfileId).toBe('emby-work');
    });

    await act(async () => {
      await result.current.handleConnect({
        serverUrl: 'http://home.local:8096',
        apiKey: 'home-key',
        allowInvalidCerts: false,
      });
    });

    expect(embyService.saveEmbyConfig).toHaveBeenCalledWith({
      serverUrl: 'http://home.local:8096',
      apiKey: 'home-key',
      allowInvalidCerts: false,
    });
    expect(mediaServerService.saveMediaServerProfile).not.toHaveBeenCalled();
  });

  it('uses default added-desc pagination, replaces pages cleanly on sort, and retains cross-page selections', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([jellyfinProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-jf-guid',
      serverName: 'Jellyfin',
      version: '10.9.1',
      hasSubtitleManagerPlugin: true,
      serverType: 'jellyfin',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib', name: 'Library' },
    ]);
    const base = { hasChineseSubtitles: false, hasEmbeddedChinese: false, mediaStreams: [] };
    const item1 = { ...base, id: 'p1', name: 'Page 1 Item', itemType: 'Movie' };
    const item2 = { ...base, id: 'p2', name: 'Page 2 Item', itemType: 'Movie' };
    const sorted = { ...base, id: 'sorted-1', name: 'Sorted Item', itemType: 'Movie' };
    const request = vi.mocked(mediaServerService.getMediaServerItems);
    let resolveLate: () => void = () => {};
    request
      .mockResolvedValueOnce({ totalRecordCount: 120, items: [item1] })
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            resolveLate = () =>
              resolve({ totalRecordCount: 120, items: [{ ...item2, name: 'Stale' }] });
          })
      )
      .mockResolvedValueOnce({ totalRecordCount: 120, items: [sorted] })
      .mockResolvedValueOnce({ totalRecordCount: 120, items: [item2] });

    const { result } = renderHook(() => useEmbySync());
    await waitFor(() => expect(result.current.items).toHaveLength(1));
    expect(result.current.sortOrder).toBe('added-desc');
    expect(result.current.pageSize).toBe(50);
    expect(result.current.currentPage).toBe(1);
    expect(result.current.totalPages).toBe(3);
    expect(request).toHaveBeenCalledWith(
      expect.objectContaining({
        parentId: 'lib',
        sortOrder: 'added-desc',
        startIndex: 0,
        limit: 50,
      })
    );

    act(() => {
      result.current.toggleItemSelection('p1');
      result.current.goToPage(2);
    });
    expect(request).toHaveBeenLastCalledWith(
      expect.objectContaining({ startIndex: 50, limit: 50, sortOrder: 'added-desc' })
    );

    // Changing sort resets to page 1, discards stale page 2 response, and keeps selection snapshot
    act(() => result.current.setSortOrder('added-asc'));
    await waitFor(() => expect(result.current.items.map((i) => i.id)).toEqual(['sorted-1']));
    expect(result.current.currentPage).toBe(1);
    expect(request).toHaveBeenLastCalledWith(
      expect.objectContaining({ startIndex: 0, limit: 50, sortOrder: 'added-asc' })
    );
    await act(async () => resolveLate());
    expect(result.current.items.map((i) => i.id)).toEqual(['sorted-1']);
    expect(result.current.selectedItemIds).toEqual(new Set(['p1']));

    // Navigating to page 2 and selecting item2 submits BOTH p1 (from page 1) and p2
    act(() => result.current.goToPage(2));
    await waitFor(() => expect(result.current.items.map((i) => i.id)).toEqual(['p2']));
    act(() => result.current.toggleItemSelection('p2'));
    act(() => result.current.handleSubmitBatch());
    expect(
      useBatchQueueStore.getState().queueItems.map((q) => q.mediaServerContext?.itemId)
    ).toEqual(['p1', 'p2']);
  });

  it('caches lazy-loaded additional movie parts per server and clears cache on manual refresh', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([embyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Movies' },
    ]);
    const mainMovie = {
      id: 'movie-multi',
      name: 'Multi Part Film',
      itemType: 'Movie',
      partCount: 2,
      hasChineseSubtitles: false,
      hasEmbeddedChinese: false,
      mediaStreams: [],
    };
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 1,
      items: [mainMovie],
    });
    vi.mocked(mediaServerService.getMediaServerAdditionalParts).mockResolvedValue([
      {
        id: 'movie-multi-p2',
        name: 'Multi Part Film - Part 2',
        itemType: 'Movie',
        hasChineseSubtitles: false,
        hasEmbeddedChinese: false,
        mediaStreams: [],
      },
    ]);

    const { result } = renderHook(() => useEmbySync());
    await waitFor(() => expect(result.current.items).toHaveLength(1));
    expect(mediaServerService.getMediaServerAdditionalParts).not.toHaveBeenCalled();

    // First expand fetches
    await act(async () => {
      await result.current.toggleMovieParts(mainMovie);
    });
    expect(mediaServerService.getMediaServerAdditionalParts).toHaveBeenCalledTimes(1);
    expect(result.current.expandedPartsIds.has('movie-multi')).toBe(true);
    expect(result.current.additionalPartsMap['movie-multi']?.[0].id).toBe('movie-multi-p2');

    // Collapse & re-expand uses cache (no extra API call)
    await act(async () => {
      await result.current.toggleMovieParts(mainMovie);
    });
    expect(result.current.expandedPartsIds.has('movie-multi')).toBe(false);
    await act(async () => {
      await result.current.toggleMovieParts(mainMovie);
    });
    expect(mediaServerService.getMediaServerAdditionalParts).toHaveBeenCalledTimes(1);

    // Manual refresh invalidates cache
    await act(async () => {
      await result.current.fetchItems();
    });
    expect(result.current.expandedPartsIds.has('movie-multi')).toBe(false);
    await act(async () => {
      await result.current.toggleMovieParts(mainMovie);
    });
    expect(mediaServerService.getMediaServerAdditionalParts).toHaveBeenCalledTimes(2);
  });

  it('preserves server order in sections without client-side re-sorting', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([embyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Library' },
    ]);
    const base = { hasChineseSubtitles: false, hasEmbeddedChinese: false, mediaStreams: [] };
    const items = [
      { ...base, id: 'x', name: 'Unknown' },
      { ...base, id: '10', name: 'Film 10' },
      { ...base, id: '2', name: 'Film 2' },
      { ...base, id: 'b', seriesName: 'B', name: 'Pilot' },
      { ...base, id: 'a2', seriesName: 'A', episodeIndex: 2, name: 'Alpha' },
      { ...base, id: 'a1', seriesName: 'A', episodeIndex: 1, name: 'Beta' },
    ];
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: items.length,
      items,
    });
    const { result } = renderHook(() => useEmbySync());
    await waitFor(() => expect(result.current.items).toHaveLength(items.length));
    expect(result.current.sortOrder).toBe('added-desc');
    expect(result.current.sections.map((section) => section.items.map((item) => item.id))).toEqual([
      ['x', '10', '2'],
      ['b'],
      ['a1', 'a2'],
    ]);
  });

  it('stores overwriteExistingExternal=false on mediaServerContext when overwrite is disabled', async () => {
    saveEmbyToolOverrides({ overwriteExistingExternal: false });
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([embyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Movies' },
    ]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 1,
      items: [
        {
          id: 'movie-1',
          name: 'Movie 1',
          itemType: 'Movie',
          hasChineseSubtitles: true,
          hasEmbeddedChinese: false,
          mediaStreams: [
            {
              index: 2,
              streamType: 'Subtitle',
              language: 'chi',
              isExternal: true,
              isForced: false,
              isDefault: false,
            },
          ],
        },
      ],
    });

    const { result } = renderHook(() => useEmbySync());
    await waitFor(() => {
      expect(result.current.items).toHaveLength(1);
    });

    act(() => {
      result.current.toggleItemSelection('movie-1');
    });
    act(() => {
      result.current.handleSubmitBatch();
    });

    const queue = useBatchQueueStore.getState().queueItems;
    expect(queue).toHaveLength(1);
    expect(queue[0].mediaServerContext?.overwriteExistingExternal).toBe(false);
    expect(queue[0].mediaServerContext?.existingExternalSubtitleIndex).toBeUndefined();
  });

  it('reloadProfiles reconnects when active profile is deleted or its credentials change', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles)
      .mockResolvedValueOnce([embyProfile, jellyfinProfile])
      .mockResolvedValueOnce([jellyfinProfile])
      .mockResolvedValueOnce([{ ...jellyfinProfile, apiKey: 'jf-key-rotated' }]);
    vi.mocked(mediaServerService.testMediaServerConnection)
      .mockResolvedValueOnce({
        id: 'srv-emby-guid',
        serverName: 'Home Emby',
        version: '4.8.8.0',
        hasSubtitleManagerPlugin: true,
        serverType: 'emby',
      })
      .mockResolvedValueOnce({
        id: 'srv-jf-guid',
        serverName: 'Remote Jellyfin',
        version: '10.9.1',
        hasSubtitleManagerPlugin: true,
        serverType: 'jellyfin',
      })
      .mockResolvedValueOnce({
        id: 'srv-jf-guid',
        serverName: 'Remote Jellyfin Rotated',
        version: '10.9.1',
        hasSubtitleManagerPlugin: true,
        serverType: 'jellyfin',
      });
    vi.mocked(mediaServerService.getMediaServerLibraries)
      .mockResolvedValueOnce([{ id: 'lib-emby', name: 'Emby Movies' }])
      .mockResolvedValueOnce([{ id: 'lib-jf', name: 'JF Movies' }])
      .mockResolvedValueOnce([{ id: 'lib-jf-2', name: 'JF Series' }]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 1,
      items: [
        {
          id: 'jf-item-1',
          name: 'JF Episode',
          itemType: 'Movie',
          hasChineseSubtitles: false,
          hasEmbeddedChinese: false,
          mediaStreams: [],
        },
      ],
    });

    const { result } = renderHook(() => useEmbySync());
    await waitFor(() => {
      expect(result.current.isConnected).toBe(true);
      expect(result.current.activeProfileId).toBe('default-emby');
    });

    // Active profile deleted -> falls back to remaining Jellyfin profile and reconnects
    await act(async () => {
      await result.current.reloadProfiles();
    });
    expect(result.current.activeProfileId).toBe('jf-1');
    expect(result.current.serverInfo?.serverName).toBe('Remote Jellyfin');
    expect(result.current.libraries).toEqual([{ id: 'lib-jf', name: 'JF Movies' }]);
    expect(mediaServerService.testMediaServerConnection).toHaveBeenLastCalledWith(jellyfinProfile);

    // Active profile API key edited -> reconnects with updated credentials
    await act(async () => {
      await result.current.reloadProfiles();
    });
    expect(result.current.serverInfo?.serverName).toBe('Remote Jellyfin Rotated');
    expect(result.current.libraries).toEqual([{ id: 'lib-jf-2', name: 'JF Series' }]);
    expect(mediaServerService.testMediaServerConnection).toHaveBeenLastCalledWith({
      ...jellyfinProfile,
      apiKey: 'jf-key-rotated',
    });
  });

  it('reloadProfiles clears connection and browse state when all profiles are deleted', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles)
      .mockResolvedValueOnce([embyProfile])
      .mockResolvedValueOnce([]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValueOnce({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValueOnce([
      { id: 'lib-emby', name: 'Emby Movies' },
    ]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValueOnce({
      totalRecordCount: 1,
      items: [
        {
          id: 'movie-1',
          name: 'Movie 1',
          itemType: 'Movie',
          hasChineseSubtitles: false,
          hasEmbeddedChinese: false,
          mediaStreams: [],
        },
      ],
    });

    const { result } = renderHook(() => useEmbySync());
    await waitFor(() => {
      expect(result.current.items).toHaveLength(1);
    });
    expect(useToolsStore.getState().embyServerName).toBe('Home Emby');

    await act(async () => {
      await result.current.reloadProfiles();
    });

    expect(result.current.activeProfileId).toBeNull();
    expect(result.current.activeProfile).toBeNull();
    expect(result.current.serverInfo).toBeNull();
    expect(result.current.isConnected).toBe(false);
    expect(result.current.libraries).toEqual([]);
    expect(result.current.selectedLibraryId).toBeNull();
    expect(result.current.items).toEqual([]);
    expect(useToolsStore.getState().embyServerName).toBeNull();
  });

  it('handleSubmitBatch leaves existingExternalSubtitleIndex undefined when multiple external Chinese tracks exist', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([embyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Movies' },
    ]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 1,
      items: [
        {
          id: 'movie-ambiguous',
          name: 'Movie Ambiguous',
          itemType: 'Movie',
          hasChineseSubtitles: true,
          hasEmbeddedChinese: false,
          mediaStreams: [
            {
              index: 5,
              streamType: 'Subtitle',
              language: 'chs',
              displayTitle: '简体中文',
              isExternal: true,
              isForced: false,
              isDefault: false,
            },
            {
              index: 6,
              streamType: 'Subtitle',
              language: 'cht',
              displayTitle: '繁體中文',
              isExternal: true,
              isForced: false,
              isDefault: false,
            },
          ],
        },
      ],
    });

    const { result } = renderHook(() => useEmbySync());
    await waitFor(() => {
      expect(result.current.items).toHaveLength(1);
    });

    act(() => {
      result.current.toggleItemSelection('movie-ambiguous');
    });
    act(() => {
      result.current.handleSubmitBatch();
    });

    const queue = useBatchQueueStore.getState().queueItems;
    expect(queue).toHaveLength(1);
    expect(queue[0].mediaServerContext?.existingExternalSubtitleIndex).toBeUndefined();
  });

  it('surfaces library fetch errors for default-emby when both primary and legacy fallback fail', async () => {
    useConfigStore.getState().setConfig({ activeMediaServerId: 'default-emby' });
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([embyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockRejectedValue(
      new Error('Unauthorized library access')
    );
    vi.mocked(embyService.getEmbyLibraries).mockRejectedValue(new Error('Legacy failed'));

    const { result } = renderHook(() => useEmbySync());

    await waitFor(() => {
      expect(result.current.connectionError).toBe('Unauthorized library access');
    });

    expect(result.current.isConnected).toBe(false);
    expect(result.current.libraries).toEqual([]);
  });

  it('does not fall back to legacy testEmbyConnection for a named Emby profile', async () => {
    const workEmbyProfile: MediaServerProfile = {
      ...embyProfile,
      id: 'emby-work',
      name: 'Work Emby',
    };
    useConfigStore.getState().setConfig({ activeMediaServerId: 'emby-work' });
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([workEmbyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockRejectedValue(
      new Error('Named Emby auth error')
    );
    vi.mocked(embyService.testEmbyConnection).mockResolvedValue({
      id: 'wrong-server',
      serverName: 'Wrong Legacy Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });

    const { result } = renderHook(() => useEmbySync());

    await waitFor(() => {
      expect(result.current.connectionError).toBe('Named Emby auth error');
    });

    expect(result.current.isConnected).toBe(false);
    expect(embyService.testEmbyConnection).not.toHaveBeenCalled();
  });

  it('resets isLoadingItems when reloadProfiles clears all profiles during an in-flight fetch', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles)
      .mockResolvedValueOnce([embyProfile])
      .mockResolvedValueOnce([]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Movies' },
    ]);

    let resolvePendingItems: ((val: { totalRecordCount: number; items: [] }) => void) | undefined;
    vi.mocked(mediaServerService.getMediaServerItems).mockImplementation(
      () =>
        new Promise((resolve) => {
          resolvePendingItems = resolve;
        })
    );

    const { result } = renderHook(() => useEmbySync());

    await waitFor(() => {
      expect(result.current.isConnected).toBe(true);
    });
    await waitFor(() => {
      expect(result.current.isLoadingItems).toBe(true);
    });

    await act(async () => {
      await result.current.reloadProfiles();
    });

    expect(result.current.isConnected).toBe(false);
    expect(result.current.isLoadingItems).toBe(false);

    resolvePendingItems?.({ totalRecordCount: 0, items: [] });
  });

  it('toggles missing subtitle items without affecting unrelated selections or queued items', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([embyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Movies' },
    ]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 0,
      items: [],
    });

    useBatchQueueStore.setState({
      queueItems: [
        {
          id: 'q-1',
          filename: 'queued.mkv',
          filePath: '/queued.mkv',
          status: 'pending',
          progress: 0,
          segments: [],
          projectId: null,
          mediaServerContext: {
            serverId: 'srv-emby-guid',
            serverType: 'emby',
            itemId: 'item-queued',
            itemName: 'Queued Missing',
            serverUrl: embyProfile.serverUrl,
            audioStreamIndex: 0,
            subtitleMode: 'bilingual',
            overwriteExistingExternal: false,
            targetLanguage: 'zh-CN',
          },
        },
      ],
    });

    const { result } = renderHook(() => useEmbySync());
    await waitFor(() => {
      expect(result.current.isConnected).toBe(true);
    });
    await waitFor(() => {
      expect(result.current.queuedItemIds.has('item-queued')).toBe(true);
    });

    const missingA = {
      id: 'missing-a',
      name: 'Missing A',
      itemType: 'Movie',
      hasChineseSubtitles: false,
      hasEmbeddedChinese: false,
      mediaStreams: [],
    };
    const missingB = {
      id: 'missing-b',
      name: 'Missing B',
      itemType: 'Movie',
      hasChineseSubtitles: false,
      hasEmbeddedChinese: false,
      mediaStreams: [],
    };
    const hasSub = {
      id: 'has-sub',
      name: 'Has Sub',
      itemType: 'Movie',
      hasChineseSubtitles: true,
      hasEmbeddedChinese: false,
      mediaStreams: [
        {
          index: 1,
          streamType: 'Subtitle',
          language: result.current.targetLanguage,
          isExternal: false,
          isForced: false,
          isDefault: false,
        },
      ],
    };
    const queuedMissing = {
      id: 'item-queued',
      name: 'Queued Missing',
      itemType: 'Movie',
      hasChineseSubtitles: false,
      hasEmbeddedChinese: false,
      mediaStreams: [],
    };

    // Empty list and no-missing lists are no-ops
    act(() => {
      result.current.toggleSelectMissing([]);
      result.current.toggleSelectMissing([hasSub, queuedMissing]);
    });
    expect(result.current.selectedItemIds.size).toBe(0);

    // Pre-select an item with existing subtitle + one missing item
    act(() => {
      result.current.toggleItemSelection('has-sub');
      result.current.toggleItemSelection('missing-a');
    });
    expect(Array.from(result.current.selectedItemIds).sort()).toEqual(['has-sub', 'missing-a']);

    // Partial missing selected -> selects remaining missing items, keeps has-sub, skips queued
    act(() => {
      result.current.toggleSelectMissing([missingA, missingB, hasSub, queuedMissing]);
    });
    expect(Array.from(result.current.selectedItemIds).sort()).toEqual([
      'has-sub',
      'missing-a',
      'missing-b',
    ]);

    // All eligible missing selected -> deselects only missing items in passed list
    act(() => {
      result.current.toggleSelectMissing([missingA, missingB, hasSub, queuedMissing]);
    });
    expect(Array.from(result.current.selectedItemIds)).toEqual(['has-sub']);
  });

  it('deselects only items within the provided filtered slice', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([embyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Movies' },
    ]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 0,
      items: [],
    });
    const { result } = renderHook(() => useEmbySync());
    await waitFor(() => {
      expect(result.current.isConnected).toBe(true);
    });
    const itemA = {
      id: 'a',
      name: 'A',
      itemType: 'Movie',
      hasChineseSubtitles: false,
      hasEmbeddedChinese: false,
      mediaStreams: [],
    };
    const itemB = {
      id: 'b',
      name: 'B',
      itemType: 'Movie',
      hasChineseSubtitles: false,
      hasEmbeddedChinese: false,
      mediaStreams: [],
    };
    const itemC = {
      id: 'c',
      name: 'C',
      itemType: 'Movie',
      hasChineseSubtitles: false,
      hasEmbeddedChinese: false,
      mediaStreams: [],
    };

    act(() => {
      result.current.selectAllFiltered([itemA, itemB, itemC]);
    });
    expect(Array.from(result.current.selectedItemIds).sort()).toEqual(['a', 'b', 'c']);

    act(() => {
      result.current.deselectFiltered([itemA, itemC]);
    });
    expect(Array.from(result.current.selectedItemIds)).toEqual(['b']);

    const prevSelectedSet = result.current.selectedItemIds;
    act(() => {
      result.current.deselectFiltered([]);
      result.current.deselectFiltered([itemA]);
    });
    expect(result.current.selectedItemIds).toBe(prevSelectedSet);
  });

  it('clamps currentPage and refetches when totalCount shrinks below the active page', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([embyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Movies' },
    ]);
    const base = { hasChineseSubtitles: false, hasEmbeddedChinese: false, mediaStreams: [] };
    vi.mocked(mediaServerService.getMediaServerItems)
      .mockResolvedValueOnce({
        totalRecordCount: 120,
        items: [{ ...base, id: 'p1', name: 'Page 1' }],
      })
      .mockResolvedValueOnce({
        totalRecordCount: 120,
        items: [{ ...base, id: 'p3', name: 'Page 3' }],
      })
      .mockResolvedValueOnce({
        totalRecordCount: 60,
        items: [],
      })
      .mockResolvedValueOnce({
        totalRecordCount: 60,
        items: [{ ...base, id: 'p2-final', name: 'Page 2 Final' }],
      });

    const { result } = renderHook(() => useEmbySync());
    await waitFor(() => expect(result.current.totalPages).toBe(3));

    act(() => result.current.goToPage(3));
    await waitFor(() => expect(result.current.items.map((i) => i.id)).toEqual(['p3']));

    await act(async () => {
      await result.current.fetchItems();
    });
    await waitFor(() => {
      expect(result.current.currentPage).toBe(2);
      expect(result.current.items.map((i) => i.id)).toEqual(['p2-final']);
    });
  });

  it('clamps currentPage to 1 when totalCount becomes 0 on a later page', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([embyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Movies' },
    ]);
    const base = { hasChineseSubtitles: false, hasEmbeddedChinese: false, mediaStreams: [] };
    vi.mocked(mediaServerService.getMediaServerItems)
      .mockResolvedValueOnce({
        totalRecordCount: 120,
        items: [{ ...base, id: 'p1', name: 'Page 1' }],
      })
      .mockResolvedValueOnce({
        totalRecordCount: 120,
        items: [{ ...base, id: 'p2', name: 'Page 2' }],
      })
      .mockResolvedValueOnce({
        totalRecordCount: 0,
        items: [],
      })
      .mockResolvedValueOnce({
        totalRecordCount: 0,
        items: [],
      });

    const { result } = renderHook(() => useEmbySync());
    await waitFor(() => expect(result.current.totalPages).toBe(3));
    act(() => result.current.goToPage(2));
    await waitFor(() => expect(result.current.currentPage).toBe(2));

    await act(async () => {
      await result.current.fetchItems();
    });
    await waitFor(() => {
      expect(result.current.currentPage).toBe(1);
      expect(result.current.totalCount).toBe(0);
    });
  });

  it('debounces searchTerm requests by 300ms without stale page-1 flash and flushes immediately on manual refresh', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([embyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Movies' },
    ]);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 120,
      items: [],
    });

    const { result } = renderHook(() => useEmbySync());
    await waitFor(() => {
      expect(mediaServerService.getMediaServerItems).toHaveBeenCalledTimes(1);
    });
    act(() => result.current.goToPage(2));
    await waitFor(() => {
      expect(mediaServerService.getMediaServerItems).toHaveBeenCalledTimes(2);
    });

    vi.useFakeTimers();
    try {
      act(() => {
        result.current.setSearchTerm('d');
      });
      expect(result.current.isLoadingItems).toBe(true);
      act(() => {
        vi.advanceTimersByTime(150);
        result.current.setSearchTerm('du');
      });
      act(() => {
        vi.advanceTimersByTime(299);
      });
      // Still on page 2 with NO stale unfiltered page-1 request during the debounce window.
      expect(mediaServerService.getMediaServerItems).toHaveBeenCalledTimes(2);

      await act(async () => {
        vi.advanceTimersByTime(1);
        await Promise.resolve();
        await Promise.resolve();
      });
      expect(mediaServerService.getMediaServerItems).toHaveBeenCalledTimes(3);
      expect(mediaServerService.getMediaServerItems).toHaveBeenLastCalledWith(
        expect.objectContaining({ searchTerm: 'du', startIndex: 0 })
      );

      // Typing a new query and immediately calling fetchItems sends the latest term once.
      act(() => {
        result.current.setSearchTerm('dune');
      });
      await act(async () => {
        await result.current.fetchItems();
      });
      expect(mediaServerService.getMediaServerItems).toHaveBeenCalledTimes(4);
      expect(mediaServerService.getMediaServerItems).toHaveBeenLastCalledWith(
        expect.objectContaining({ searchTerm: 'dune', startIndex: 0 })
      );
      await act(async () => {
        vi.advanceTimersByTime(400);
        await Promise.resolve();
      });
      expect(mediaServerService.getMediaServerItems).toHaveBeenCalledTimes(4);
    } finally {
      vi.useRealTimers();
    }
  });

  it('guards concurrent toggleMovieParts requests for the same movie', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([embyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Movies' },
    ]);
    const mainMovie = {
      id: 'movie-race',
      name: 'Race Film',
      itemType: 'Movie',
      partCount: 2,
      hasChineseSubtitles: false,
      hasEmbeddedChinese: false,
      mediaStreams: [],
    };
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 1,
      items: [mainMovie],
    });
    let resolveParts: (parts: (typeof mainMovie)[]) => void = () => {};
    vi.mocked(mediaServerService.getMediaServerAdditionalParts).mockImplementation(
      () =>
        new Promise((resolve) => {
          resolveParts = resolve;
        })
    );

    const { result } = renderHook(() => useEmbySync());
    await waitFor(() => expect(result.current.items).toHaveLength(1));

    await act(async () => {
      const p1 = result.current.toggleMovieParts(mainMovie, { retry: true });
      const p2 = result.current.toggleMovieParts(mainMovie, { retry: true });
      resolveParts([{ ...mainMovie, id: 'movie-race-p2', name: 'Part 2' }]);
      await Promise.all([p1, p2]);
    });

    expect(mediaServerService.getMediaServerAdditionalParts).toHaveBeenCalledTimes(1);
    expect(result.current.additionalPartsMap['movie-race']?.[0].id).toBe('movie-race-p2');
  });

  it('handleSubmitBatch uses prefix match for short parentMovieName and respects live uploadedSubtitleLanguages', async () => {
    const { useMediaServerSubtitleStore } = await import(
      '../../../../../stores/mediaServerSubtitleStore'
    );
    useMediaServerSubtitleStore.setState({ uploads: [] });
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([embyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue({
      id: 'srv-emby-guid',
      serverName: 'Home Emby',
      version: '4.8.8.0',
      hasSubtitleManagerPlugin: true,
      serverType: 'emby',
    });
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue([
      { id: 'lib-1', name: 'Movies' },
    ]);
    const mainMovie = {
      id: 'movie-her',
      name: 'Her',
      itemType: 'Movie',
      partCount: 2,
      hasChineseSubtitles: true,
      hasEmbeddedChinese: false,
      mediaStreams: [
        {
          index: 4,
          streamType: 'Subtitle',
          language: 'chi',
          isExternal: true,
          isForced: false,
          isDefault: false,
        },
      ],
    };
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 1,
      items: [mainMovie],
    });
    vi.mocked(mediaServerService.getMediaServerAdditionalParts).mockResolvedValue([
      {
        id: 'movie-her-p2',
        name: 'Hero',
        itemType: 'Movie',
        hasChineseSubtitles: false,
        hasEmbeddedChinese: false,
        mediaStreams: [],
      },
    ]);

    const { result } = renderHook(() => useEmbySync());
    await waitFor(() => expect(result.current.items).toHaveLength(1));

    await act(async () => {
      await result.current.toggleMovieParts(mainMovie);
    });
    act(() => {
      result.current.toggleItemSelection('movie-her');
      result.current.toggleItemSelection('movie-her-p2');
    });
    // Simulate a live upload completing after selection snapshot was captured.
    act(() => {
      useMediaServerSubtitleStore.setState({
        uploads: [
          {
            serverId: 'default-emby',
            itemId: 'movie-her',
            language: 'zh-CN',
            uploadedAt: Date.now(),
          },
        ],
      });
    });
    act(() => {
      result.current.handleSubmitBatch();
    });

    const queue = useBatchQueueStore.getState().queueItems;
    const mainEntry = queue.find((q) => q.mediaServerContext?.itemId === 'movie-her');
    const partEntry = queue.find((q) => q.mediaServerContext?.itemId === 'movie-her-p2');
    // Live upload suppresses existingExternalSubtitleIndex overwrite hint.
    expect(mainEntry?.mediaServerContext?.existingExternalSubtitleIndex).toBeUndefined();
    // "Hero" starts with "Her" without a word boundary — still prepends "Her - ".
    expect(partEntry?.mediaServerContext?.itemName).toBe('Her - Hero');
    useMediaServerSubtitleStore.setState({ uploads: [] });
  });
});
