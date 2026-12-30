import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type * as ReactI18Next from 'react-i18next';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type * as EmbyServiceModule from '../../../../services/emby/embyService';
import * as embyService from '../../../../services/emby/embyService';
import type * as MediaServerServiceModule from '../../../../services/mediaServer/mediaServerService';
import * as mediaServerService from '../../../../services/mediaServer/mediaServerService';
import { invokeTauri } from '../../../../services/tauri/invoke';
import { useBatchQueueStore } from '../../../../stores/batchQueueStore';
import { useConfigStore } from '../../../../stores/configStore';
import { useMediaServerSubtitleStore } from '../../../../stores/mediaServerSubtitleStore';
import { useToolsStore } from '../../../../stores/toolsStore';
import type {
  MediaServerInfo,
  MediaServerLibrary,
  MediaServerProfile,
} from '../../../../types/mediaServer';
import { ToolMediaServerSyncPanel } from '../ToolMediaServerSyncPanel';

vi.mock('../../../../services/tauri/invoke', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../../../services/tauri/invoke')>()),
  invokeTauri: vi.fn(),
}));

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

vi.mock('../../../../services/mediaServer/mediaServerService', async (importOriginal) => {
  const actual = await importOriginal<typeof MediaServerServiceModule>();
  return {
    ...actual,
    listMediaServerProfiles: vi.fn(),
    setActiveMediaServerProfile: vi.fn(),
    testMediaServerConnection: vi.fn(),
    getMediaServerLibraries: vi.fn(),
    getMediaServerItems: vi.fn(),
    getMediaServerAdditionalParts: vi.fn(),
    downloadMediaServerAudio: vi.fn(),
    uploadMediaServerSubtitle: vi.fn(),
  };
});

vi.mock('../../../../services/emby/embyService', async (importOriginal) => {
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

const mockEmbyProfile: MediaServerProfile = {
  id: 'profile-emby-1',
  name: 'Home Emby',
  serverType: 'emby',
  serverUrl: 'http://192.168.1.100:8096',
  apiKey: 'token-emby',
  allowInvalidCerts: false,
  createdAt: 1000,
  updatedAt: 1000,
};

const mockJellyfinProfile: MediaServerProfile = {
  id: 'profile-jf-2',
  name: 'Remote Jellyfin',
  serverType: 'jellyfin',
  serverUrl: 'https://jellyfin.example.com',
  apiKey: 'token-jf',
  allowInvalidCerts: true,
  createdAt: 2000,
  updatedAt: 2000,
};

const mockEmbyInfo: MediaServerInfo = {
  id: 'server_emby_123',
  serverName: 'Home Emby Server',
  version: '4.8.8.0',
  hasSubtitleManagerPlugin: false, // plugin missing
  serverType: 'emby',
};

const mockJellyfinInfo: MediaServerInfo = {
  id: 'server_jf_456',
  serverName: 'Remote Jellyfin Server',
  version: '10.9.1',
  hasSubtitleManagerPlugin: true, // native support
  serverType: 'jellyfin',
};

const mockEmbyLibraries: MediaServerLibrary[] = [
  { id: 'lib_emby_1', name: 'Emby Movies', collectionType: 'movies' },
];

const mockJellyfinLibraries: MediaServerLibrary[] = [
  { id: 'lib_jf_1', name: 'Jellyfin Series', collectionType: 'tvshows' },
];

describe('ToolMediaServerSyncPanel', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    useConfigStore.getState().setConfig({ activeMediaServerId: undefined });
    useToolsStore.setState({ embyServerName: null });
    vi.mocked(embyService.getEmbyProcessingSettings).mockResolvedValue(null);
  });

  afterEach(() => {
    cleanup();
    useBatchQueueStore.setState({ queueItems: [] });
    useMediaServerSubtitleStore.setState({ uploads: [] });
  });

  it('paginates items while preserving server order and cross-page selections', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([mockJellyfinProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue(mockJellyfinInfo);
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue(mockJellyfinLibraries);
    const base = { hasChineseSubtitles: false, hasEmbeddedChinese: false, mediaStreams: [] };
    vi.mocked(mediaServerService.getMediaServerItems)
      .mockResolvedValueOnce({
        totalRecordCount: 60,
        items: [
          { ...base, id: 'm-z', name: 'Zebra', itemType: 'Movie' },
          { ...base, id: 'm-a', name: 'Alpha', itemType: 'Movie' },
        ],
      })
      .mockResolvedValueOnce({
        totalRecordCount: 60,
        items: [{ ...base, id: 'm-p2', name: 'Page Two Movie', itemType: 'Movie' }],
      });
    const { container } = render(<ToolMediaServerSyncPanel />);
    const names = () =>
      Array.from(container.querySelectorAll('.emby-item-name'), (node) => node.textContent);
    await screen.findByText('Zebra');
    expect(names()).toEqual(['Zebra', 'Alpha']);
    expect(screen.getByText('1-50 / 60')).toBeDefined();
    expect(screen.queryByRole('button', { name: /Load more/ })).toBeNull();

    // Select item on page 1, navigate to page 2, verify selection count persists
    fireEvent.click(screen.getByRole('checkbox', { name: /Select Zebra/i }));
    expect(screen.getByText('1 selected')).toBeDefined();

    fireEvent.click(screen.getByRole('button', { name: 'Next page' }));
    await screen.findByText('Page Two Movie');
    expect(names()).toEqual(['Page Two Movie']);
    expect(screen.getByText('1 selected')).toBeDefined();
    expect(mediaServerService.getMediaServerItems).toHaveBeenLastCalledWith(
      expect.objectContaining({
        startIndex: 50,
        limit: 50,
        sortOrder: 'added-desc',
      })
    );
  });

  it('lazily loads additional movie parts (.part2/.part3) on click and retries on error', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([mockEmbyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue(mockEmbyInfo);
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue(mockEmbyLibraries);
    const base = { hasChineseSubtitles: false, hasEmbeddedChinese: false, mediaStreams: [] };
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 1,
      items: [{ ...base, id: 'm1', name: 'Epic Film', itemType: 'Movie', partCount: 2 }],
    });
    vi.mocked(mediaServerService.getMediaServerAdditionalParts)
      .mockRejectedValueOnce(new Error('Parts unavailable'))
      .mockResolvedValueOnce([
        { ...base, id: 'm1-part2', name: 'Epic Film Part 2', itemType: 'Movie' },
      ]);

    render(<ToolMediaServerSyncPanel />);
    await screen.findByText('Epic Film');
    expect(mediaServerService.getMediaServerAdditionalParts).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Expand 2 parts - Epic Film' }));
    expect(await screen.findByText(/Parts unavailable/)).toBeDefined();

    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    await screen.findByText('Epic Film Part 2');
    expect(screen.getByText('P2')).toBeDefined();

    // Selecting Part 2 submits with Part 2's own itemId
    fireEvent.click(screen.getByRole('checkbox', { name: /Select P2 - Epic Film Part 2/i }));
    fireEvent.click(screen.getByRole('button', { name: 'Transcribe' }));
    const queue = useBatchQueueStore.getState().queueItems;
    expect(queue).toHaveLength(1);
    expect(queue[0].mediaServerContext?.itemId).toBe('m1-part2');
  });

  it('preserves P3 badge numbering when P2 is filtered out by subtitle status', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([mockEmbyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue(mockEmbyInfo);
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue(mockEmbyLibraries);
    const base = { hasChineseSubtitles: false, hasEmbeddedChinese: false, mediaStreams: [] };
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 1,
      items: [{ ...base, id: 'm1', name: 'Trilogy Cut', itemType: 'Movie', partCount: 3 }],
    });
    vi.mocked(mediaServerService.getMediaServerAdditionalParts).mockResolvedValue([
      {
        ...base,
        id: 'm1-p2',
        name: 'Part Two Has Sub',
        itemType: 'Movie',
        hasChineseSubtitles: true,
        mediaStreams: [
          {
            index: 1,
            streamType: 'Subtitle',
            language: 'chi',
            isExternal: true,
            isForced: false,
            isDefault: false,
          },
        ],
      },
      { ...base, id: 'm1-p3', name: 'Part Three Missing Sub', itemType: 'Movie' },
    ]);

    render(<ToolMediaServerSyncPanel />);
    await screen.findByText('Trilogy Cut');

    fireEvent.click(screen.getByRole('button', { name: 'Expand 3 parts - Trilogy Cut' }));
    await screen.findByText('Part Two Has Sub');
    expect(screen.getByText('P2')).toBeDefined();
    expect(screen.getByText('P3')).toBeDefined();

    // Filter to missing subtitles only: P2 is hidden, P3 must stay P3 (not renumbered to P2).
    fireEvent.click(screen.getByRole('button', { name: 'Filter' }));
    fireEvent.click(screen.getByRole('button', { name: 'Subtitle status' }));
    fireEvent.click(screen.getByRole('option', { name: 'Missing Subtitles' }));

    await waitFor(() => {
      expect(screen.queryByText('Part Two Has Sub')).toBeNull();
    });
    expect(screen.getByText('Part Three Missing Sub')).toBeDefined();
    expect(screen.queryByText('P2')).toBeNull();
    expect(screen.getByText('P3')).toBeDefined();
  });

  it('shows only confirmed uploads for the selected server and language after the queue clears', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([mockJellyfinProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue(mockJellyfinInfo);
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue(mockJellyfinLibraries);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 1,
      items: [
        {
          id: 'ep1',
          name: 'Pilot',
          itemType: 'Episode',
          mediaStreams: [],
          hasChineseSubtitles: false,
          hasEmbeddedChinese: false,
        },
      ],
    });
    const context = {
      itemId: 'ep1',
      itemName: 'Pilot',
      serverId: mockJellyfinProfile.id,
      serverUrl: mockJellyfinProfile.serverUrl,
      audioStreamIndex: 0,
      targetLanguage: 'zh-CN',
      sourceLanguage: 'ja',
      subtitleMode: 'separate_tracks' as const,
    };
    const segments = [{ id: '1', text: 'こんにちは', isFinal: true, start: 0, end: 1 }];
    render(<ToolMediaServerSyncPanel />);
    expect(await screen.findByText('Missing Subtitles')).toBeDefined();
    await act(async () => {
      await mediaServerService.syncMediaServerSubtitles(segments, context);
      await mediaServerService.syncMediaServerSubtitles(segments, {
        ...context,
        subtitleMode: 'bilingual',
        serverId: mockEmbyProfile.id,
      });
    });
    expect(screen.getByText('Missing Subtitles')).toBeDefined();

    const task = {
      id: 'job',
      filename: 'Pilot',
      filePath: '',
      projectId: null,
      status: 'processing' as const,
      progress: 95,
      segments,
      mediaServerContext: context,
    };
    act(() => useBatchQueueStore.setState({ queueItems: [task] }));
    expect(screen.getByText('In Queue')).toBeDefined();
    const translated = [{ ...segments[0], translation: '你好' }];
    vi.mocked(invokeTauri).mockRejectedValueOnce(new Error('upload failed'));
    await act(async () => {
      await expect(
        mediaServerService.syncMediaServerSubtitles(translated, context)
      ).rejects.toThrow('upload failed');
      useBatchQueueStore.setState({ queueItems: [{ ...task, status: 'error' }] });
    });
    expect(screen.getByText('Missing Subtitles')).toBeDefined();
    expect(screen.getByText('1 missing')).toBeDefined();
    act(() => useBatchQueueStore.setState({ queueItems: [task] }));
    await act(async () => {
      await mediaServerService.syncMediaServerSubtitles(translated, context);
    });
    expect(screen.getByText('In Queue')).toBeDefined();
    act(() => useBatchQueueStore.setState({ queueItems: [] }));
    expect(screen.getByText('Has Subtitles')).toBeDefined();
    expect(screen.getByText('All have subtitles')).toBeDefined();
    fireEvent.click(screen.getByRole('button', { name: 'Filter' }));
    fireEvent.click(screen.getByRole('button', { name: 'Subtitle status' }));
    fireEvent.click(screen.getByRole('option', { name: 'Missing Subtitles' }));
    expect(screen.queryByText('Pilot')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Subtitle status' }));
    fireEvent.click(screen.getByRole('option', { name: 'Has Subtitles' }));
    expect(screen.getByText('Pilot')).toBeDefined();
    expect(mediaServerService.getMediaServerItems).toHaveBeenCalledTimes(1);
  });

  it('keeps uploads newer than a pending refresh and honors the next server snapshot', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([mockEmbyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue(mockEmbyInfo);
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue(mockEmbyLibraries);
    const page = {
      totalRecordCount: 1,
      items: [
        {
          id: 'movie1',
          name: 'Movie',
          mediaStreams: [],
          hasChineseSubtitles: false,
          hasEmbeddedChinese: false,
        },
      ],
    };
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue(page);
    const panel = render(<ToolMediaServerSyncPanel />);
    expect(await screen.findByText('Missing Subtitles')).toBeDefined();
    const context = {
      itemId: 'movie1',
      itemName: 'Movie',
      serverId: mockEmbyProfile.id,
      serverUrl: mockEmbyProfile.serverUrl,
      audioStreamIndex: 0,
      targetLanguage: 'zh-CN',
      subtitleMode: 'bilingual' as const,
    };
    const upload = () =>
      mediaServerService.syncMediaServerSubtitles(
        [{ id: '1', text: '你好', isFinal: true, start: 0, end: 1 }],
        context
      );
    await act(upload);
    expect(screen.getByText('Has Subtitles')).toBeDefined();
    panel.unmount();
    render(<ToolMediaServerSyncPanel />);
    expect(await screen.findByText('Has Subtitles')).toBeDefined();
    const pending = Promise.withResolvers<typeof page>();
    vi.mocked(mediaServerService.getMediaServerItems).mockReturnValueOnce(pending.promise);
    fireEvent.click(screen.getByLabelText('Refresh'));
    await act(upload);
    await act(async () => pending.resolve(page));
    expect(screen.getByText('Has Subtitles')).toBeDefined();
    fireEvent.click(screen.getByLabelText('Refresh'));
    expect(await screen.findByText('Missing Subtitles')).toBeDefined();
  });

  it('renders plugin missing banner for Emby when plugin is absent', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([mockEmbyProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue(mockEmbyInfo);
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue(mockEmbyLibraries);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 0,
      items: [],
    });

    render(<ToolMediaServerSyncPanel />);

    await waitFor(() => {
      expect(screen.getByText('Home Emby Server (v4.8.8.0)')).toBeDefined();
    });

    // Emby without plugin must display the warning banner
    expect(screen.getByText(/Server plugin Emby.SubtitleManager is not detected/i)).toBeDefined();
    expect(screen.getByText('Plugin Guide')).toBeDefined();
  });

  it('suppresses plugin missing warning and redundant native banner for Jellyfin', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([mockJellyfinProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue(mockJellyfinInfo);
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue(mockJellyfinLibraries);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValue({
      totalRecordCount: 0,
      items: [],
    });

    render(<ToolMediaServerSyncPanel />);

    await waitFor(() => {
      expect(screen.getByText('Remote Jellyfin Server (v10.9.1)')).toBeDefined();
    });

    // Warning banner and redundant native active banner should NOT be rendered for Jellyfin
    expect(screen.queryByText(/Server plugin Emby.SubtitleManager is not detected/i)).toBeNull();
    expect(screen.queryByText('Plugin Guide')).toBeNull();
    expect(screen.queryByText(/Native Jellyfin Subtitle Integration Active/i)).toBeNull();
  });

  it('switching profiles re-triggers connection and library loading for the new server', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([
      mockEmbyProfile,
      mockJellyfinProfile,
    ]);
    vi.mocked(mediaServerService.setActiveMediaServerProfile).mockResolvedValue(undefined);

    // Initial load as Emby
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValueOnce(mockEmbyInfo);
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValueOnce(mockEmbyLibraries);
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValueOnce({
      totalRecordCount: 0,
      items: [],
    });

    render(<ToolMediaServerSyncPanel />);

    await waitFor(() => {
      expect(screen.getByText('Home Emby Server (v4.8.8.0)')).toBeDefined();
    });

    // Setup mock responses for Jellyfin profile switch
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValueOnce(mockJellyfinInfo);
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValueOnce(
      mockJellyfinLibraries
    );
    vi.mocked(mediaServerService.getMediaServerItems).mockResolvedValueOnce({
      totalRecordCount: 0,
      items: [],
    });

    // Select dropdown to switch server
    const dropdownTrigger = screen.getByRole('button', { name: /\[Emby\] Home Emby/i });
    fireEvent.click(dropdownTrigger);

    const jellyfinOption = screen.getByRole('option', {
      name: /\[Jellyfin\] Remote Jellyfin/i,
    });
    fireEvent.click(jellyfinOption);

    await waitFor(() => {
      expect(mediaServerService.setActiveMediaServerProfile).toHaveBeenCalledWith('profile-jf-2');
      expect(screen.getByText('Remote Jellyfin Server (v10.9.1)')).toBeDefined();
    });
  });

  it('clamps out-of-range page jump when clicking Go instead of resetting on blur', async () => {
    vi.mocked(mediaServerService.listMediaServerProfiles).mockResolvedValue([mockJellyfinProfile]);
    vi.mocked(mediaServerService.testMediaServerConnection).mockResolvedValue(mockJellyfinInfo);
    vi.mocked(mediaServerService.getMediaServerLibraries).mockResolvedValue(mockJellyfinLibraries);
    const base = { hasChineseSubtitles: false, hasEmbeddedChinese: false, mediaStreams: [] };
    vi.mocked(mediaServerService.getMediaServerItems)
      .mockResolvedValueOnce({
        totalRecordCount: 150,
        items: [{ ...base, id: 'p1', name: 'Page One', itemType: 'Movie' }],
      })
      .mockResolvedValueOnce({
        totalRecordCount: 150,
        items: [{ ...base, id: 'p3', name: 'Last Page', itemType: 'Movie' }],
      });

    render(<ToolMediaServerSyncPanel />);
    await screen.findByText('Page One');

    const input = screen.getByRole('textbox', { name: 'Jump to page' });
    const goButton = screen.getByRole('button', { name: 'Go' });
    fireEvent.change(input, { target: { value: '99' } });
    // Simulate browser focus moving from input to the Go submit button before submit fires.
    fireEvent.blur(input, { relatedTarget: goButton });
    fireEvent.click(goButton);

    await screen.findByText('Last Page');
    expect(mediaServerService.getMediaServerItems).toHaveBeenLastCalledWith(
      expect.objectContaining({ startIndex: 100, limit: 50 })
    );
  });
});
