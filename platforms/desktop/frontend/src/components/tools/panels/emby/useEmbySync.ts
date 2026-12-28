import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  getEmbyConfig,
  getEmbyItems,
  getEmbyLibraries,
  loginEmby,
  saveEmbyConfig,
  testEmbyConnection,
} from '../../../../services/emby/embyService';
import {
  loadEmbyToolOverrides,
  loadEmbyToolOverridesAsync,
} from '../../../../services/emby/embySettingsService';
import {
  getMediaServerItems,
  getMediaServerLibraries,
  listMediaServerProfiles,
  saveMediaServerProfile,
  setActiveMediaServerProfile,
  testMediaServerConnection,
} from '../../../../services/mediaServer/mediaServerService';
import { type AddEmbyItemEntry, useBatchQueueStore } from '../../../../stores/batchQueueStore';
import { useConfigStore } from '../../../../stores/configStore';
import {
  reconcileSubtitleUploads,
  uploadsBeforeAutoFetch,
  useMediaServerSubtitleStore,
} from '../../../../stores/mediaServerSubtitleStore';
import { useProjectStore } from '../../../../stores/projectStore';
import { useToolsStore } from '../../../../stores/toolsStore';
import { useTranscriptStore } from '../../../../stores/transcriptStore';
import type { EmbySubtitleMode } from '../../../../types/batchQueue';
import type {
  EmbyConnectionConfig,
  EmbyItemListResult,
  EmbyLibrary,
  EmbyLoginPayload,
  EmbyMediaItem,
  EmbyServerInfo,
} from '../../../../types/emby';
import type { MediaServerProfile } from '../../../../types/mediaServer';
import { extractErrorMessage } from '../../../../utils/errorUtils';
import { logger } from '../../../../utils/logger';
import {
  findBestAudioStream,
  itemHasTargetSubtitle,
  matchSubtitleLanguage,
  normalizeLanguageCode,
} from './embyLanguageUtils';

function normalizeServerUrl(url: string): string {
  return url.trim().replace(/\/+$/, '').toLowerCase();
}

function toConnectionConfig(profile: MediaServerProfile): EmbyConnectionConfig {
  return {
    serverUrl: profile.serverUrl,
    apiKey: profile.apiKey,
    username: profile.username,
    allowInvalidCerts: profile.allowInvalidCerts,
    adminUserId: profile.adminUserId,
  };
}

export function getSeasonGroupKey(item: EmbyMediaItem): string {
  const series = item.seriesName || 'Series';
  const season =
    item.seasonName ||
    (item.seasonIndex !== undefined && item.seasonIndex !== null
      ? `Season ${item.seasonIndex}`
      : 'Season 1');
  return `${series} - ${season}`;
}

function resolveInitialTargetLanguage(lang?: string): string {
  if (!lang) return 'zh-CN';
  const norm = normalizeLanguageCode(lang);
  if (['zh-CN', 'zh-TW', 'en', 'ja', 'ko'].includes(norm)) {
    return norm;
  }
  const primary = lang.toLowerCase().split(/[-_]/)[0];
  const primaryNorm = normalizeLanguageCode(primary);
  if (['zh-CN', 'zh-TW', 'en', 'ja', 'ko'].includes(primaryNorm)) {
    return primaryNorm;
  }
  return 'zh-CN';
}

export type SubtitleFilter = 'all' | 'missing' | 'present';
export type MediaSortOrder = 'title-asc' | 'title-desc' | 'added-asc' | 'added-desc';

export interface UseEmbySyncReturn {
  // Connection
  // Multi-profile Management
  profiles: MediaServerProfile[];
  activeProfileId: string | null;
  activeProfile: MediaServerProfile | null;
  selectProfile: (profileId: string) => Promise<void>;
  reloadProfiles: () => Promise<void>;
  isManageModalOpen: boolean;
  setIsManageModalOpen: (open: boolean) => void;

  config: EmbyConnectionConfig;
  setConfig: React.Dispatch<React.SetStateAction<EmbyConnectionConfig>>;
  serverInfo: EmbyServerInfo | null;
  isConnecting: boolean;
  connectionError: string | null;
  isConnected: boolean;
  handleConnect: (cfgToTest?: EmbyConnectionConfig) => Promise<void>;
  handleLogin: (payload: EmbyLoginPayload) => Promise<void>;

  // Modals
  isConfigModalOpen: boolean;
  setIsConfigModalOpen: (open: boolean) => void;
  isPluginModalOpen: boolean;
  setIsPluginModalOpen: (open: boolean) => void;

  // Libraries & Items
  libraries: EmbyLibrary[];
  selectedLibraryId: string | null;
  setSelectedLibraryId: (id: string | null) => void;
  items: EmbyMediaItem[];
  filteredItems: EmbyMediaItem[];
  isLoadingItems: boolean;
  fetchItems: () => Promise<void>;

  // Search & Language Filtering
  searchTerm: string;
  setSearchTerm: (term: string) => void;
  subtitleFilter: SubtitleFilter;
  setSubtitleFilter: (filter: SubtitleFilter) => void;
  sortOrder: MediaSortOrder;
  setSortOrder: (order: MediaSortOrder) => void;
  targetLanguage: string;
  setTargetLanguage: (lang: string) => void;

  // Grouping & Expansion
  groupedEpisodes: {
    groups: [string, EmbyMediaItem[]][];
    standalone: EmbyMediaItem[];
  };
  expandedSeasons: Set<string>;
  toggleSeasonExpansion: (key: string) => void;

  // Selection & Queue Deduplication
  selectedItemIds: Set<string>;
  queuedItemIds: Set<string>;
  toggleItemSelection: (id: string) => void;
  selectAllMissingInSeason: (seasonItems: EmbyMediaItem[]) => void;
  selectAllFiltered: (items: EmbyMediaItem[]) => void;
  clearSelection: () => void;

  // Audio Tracks & Options
  audioTrackMap: Record<string, number>;
  handleAudioTrackChange: (itemId: string, streamIndex: number) => void;
  subtitleMode: EmbySubtitleMode;
  setSubtitleMode: (mode: EmbySubtitleMode) => void;
  overwriteExistingExternal: boolean;
  setOverwriteExistingExternal: (overwrite: boolean) => void;

  // Batch Submission
  handleSubmitBatch: () => void;
  submittedNotice: string | null;
}

export function useEmbySync(): UseEmbySyncReturn {
  const { t, i18n } = useTranslation();

  // Connection State
  const [serverInfo, setServerInfo] = useState<EmbyServerInfo | null>(null);
  const [config, setConfig] = useState<EmbyConnectionConfig>({
    serverUrl: '',
    apiKey: '',
    allowInvalidCerts: false,
  });
  const [isConnecting, setIsConnecting] = useState(false);
  const [connectionError, setConnectionError] = useState<string | null>(null);
  const [isConfigModalOpen, setIsConfigModalOpen] = useState(false);
  const [isPluginModalOpen, setIsPluginModalOpen] = useState(false);
  // Multi-profile state
  const [profiles, setProfiles] = useState<MediaServerProfile[]>([]);
  const [activeProfileId, setActiveProfileId] = useState<string | null>(null);
  const [activeProfile, setActiveProfile] = useState<MediaServerProfile | null>(null);
  const [isManageModalOpen, setIsManageModalOpen] = useState(false);

  // Library & Browse State
  const [libraries, setLibraries] = useState<EmbyLibrary[]>([]);
  const [selectedLibraryId, setSelectedLibraryId] = useState<string | null>(null);
  const [serverItems, setItems] = useState<EmbyMediaItem[]>([]);
  const [isLoadingItems, setIsLoadingItems] = useState(false);

  // Filter & Search State
  const [searchTerm, setSearchTerm] = useState('');
  const [subtitleFilter, setSubtitleFilter] = useState<SubtitleFilter>('all');
  const [sortOrder, setSortOrder] = useState<MediaSortOrder>('added-desc');
  const [targetLanguage, setTargetLanguage] = useState<string>(() =>
    resolveInitialTargetLanguage(i18n.language)
  );

  // Selection & Track Map
  const [selectedItemIds, setSelectedItemIds] = useState<Set<string>>(new Set());
  const [audioTrackMap, setAudioTrackMap] = useState<Record<string, number>>({});
  const [expandedSeasons, setExpandedSeasons] = useState<Set<string>>(new Set());

  // Strategy Options
  const [subtitleMode, setSubtitleMode] = useState<EmbySubtitleMode>(
    () => loadEmbyToolOverrides().defaultSubtitleMode ?? 'bilingual'
  );
  const [overwriteExistingExternal, setOverwriteExistingExternal] = useState<boolean>(
    () => loadEmbyToolOverrides().overwriteExistingExternal ?? true
  );
  const [submittedNotice, setSubmittedNotice] = useState<string | null>(null);

  const serverIds = useMemo(() => {
    const ids = new Set([activeProfile?.id ?? 'default-emby']);
    if (serverInfo?.id) ids.add(serverInfo.id);
    return ids;
  }, [activeProfile?.id, serverInfo?.id]);
  const uploads = useMediaServerSubtitleStore((state) => state.uploads);
  const items = useMemo(() => {
    const languages = new Map<string, string[]>();
    for (const upload of uploads) {
      if (!serverIds.has(upload.serverId)) continue;
      const list = languages.get(upload.itemId) ?? [];
      list.push(upload.language);
      languages.set(upload.itemId, list);
    }
    return serverItems.map((item) => {
      const uploadedSubtitleLanguages = languages.get(item.id);
      return uploadedSubtitleLanguages ? { ...item, uploadedSubtitleLanguages } : item;
    });
  }, [serverItems, serverIds, uploads]);

  // Queue deduplication: find items currently pending or processing in batch queue
  const queueItems = useBatchQueueStore((state) => state.queueItems);
  const queuedItemIds = useMemo(() => {
    const set = new Set<string>();
    for (const item of queueItems) {
      const ctx = item.mediaServerContext ?? item.embyContext;
      if (
        ctx?.itemId &&
        serverIds.has(ctx.serverId) &&
        (item.status === 'pending' || item.status === 'processing')
      ) {
        set.add(ctx.itemId);
      }
    }
    return set;
  }, [queueItems, serverIds]);

  const configRef = useRef(config);
  configRef.current = config;
  const activeProfileRef = useRef(activeProfile);
  activeProfileRef.current = activeProfile;
  const serverInfoRef = useRef(serverInfo);
  serverInfoRef.current = serverInfo;
  const noticeTimeoutRef = useRef<number | null>(null);
  const hasLoadedRef = useRef(false);
  const fetchSeqRef = useRef(0);
  const connectSeqRef = useRef(0);
  const debounceTimerRef = useRef<number | null>(null);
  useEffect(() => {
    return () => {
      clearTimeout(noticeTimeoutRef.current ?? undefined);
    };
  }, []);

  // Clear selected items and expanded seasons on library or search change
  useEffect(() => {
    void selectedLibraryId;
    void searchTerm;
    setSelectedItemIds(new Set());
    setExpandedSeasons(new Set());
  }, [selectedLibraryId, searchTerm]);

  // Clear stale selection on filter changes
  useEffect(() => {
    void targetLanguage;
    void subtitleFilter;
    setSelectedItemIds(new Set());
  }, [targetLanguage, subtitleFilter]);

  const syncProfilesFromBackend = useCallback(
    async (options?: {
      preferredId?: string;
      preferredServerUrl?: string;
      preferredServerType?: MediaServerProfile['serverType'];
    }): Promise<MediaServerProfile | null> => {
      try {
        const loadedProfiles = await listMediaServerProfiles();
        if (Array.isArray(loadedProfiles) && loadedProfiles.length > 0) {
          setProfiles(loadedProfiles);
          const storedActiveId = useConfigStore.getState().config?.activeMediaServerId;
          const preferredNormUrl = options?.preferredServerUrl
            ? normalizeServerUrl(options.preferredServerUrl)
            : undefined;
          const active =
            (options?.preferredId && loadedProfiles.find((p) => p.id === options.preferredId)) ||
            (preferredNormUrl &&
              loadedProfiles.find(
                (p) =>
                  normalizeServerUrl(p.serverUrl) === preferredNormUrl &&
                  (!options?.preferredServerType || p.serverType === options.preferredServerType)
              )) ||
            (options?.preferredServerType === 'emby' &&
              loadedProfiles.find((p) => p.id === 'default-emby')) ||
            (storedActiveId && loadedProfiles.find((p) => p.id === storedActiveId)) ||
            loadedProfiles.find((p) => p.id === activeProfileRef.current?.id) ||
            loadedProfiles[0];
          activeProfileRef.current = active;
          setActiveProfileId(active.id);
          setActiveProfile(active);
          if (
            (options?.preferredId || options?.preferredServerUrl) &&
            storedActiveId !== active.id
          ) {
            useConfigStore.getState().setConfig({ activeMediaServerId: active.id });
          }
          return active;
        }
      } catch {
        // ignore in environments where mediaServerService is not mocked
      }
      return null;
    },
    []
  );

  const fetchLibrariesForProfile = useCallback(
    async (profileId?: string, allowLegacyEmbyFallback = false): Promise<EmbyLibrary[]> => {
      let libs: EmbyLibrary[] = [];
      let primaryError: unknown = null;
      let primarySucceeded = false;
      try {
        const mediaServerId = profileId ?? (allowLegacyEmbyFallback ? 'default-emby' : undefined);
        const msLibs = await getMediaServerLibraries(mediaServerId);
        if (Array.isArray(msLibs)) {
          libs = msLibs;
          primarySucceeded = true;
        }
      } catch (error) {
        if (!allowLegacyEmbyFallback) {
          throw error;
        }
        primaryError = error;
      }
      if (libs.length === 0 && allowLegacyEmbyFallback) {
        try {
          const embyLibs = await getEmbyLibraries();
          if (Array.isArray(embyLibs)) {
            return embyLibs;
          }
        } catch (fallbackError) {
          if (!primarySucceeded) {
            throw primaryError ?? fallbackError;
          }
        }
      }
      if (!primarySucceeded && primaryError) {
        throw primaryError;
      }
      return libs;
    },
    []
  );

  const connectWithTarget = useCallback(
    async (params: {
      targetConfig: EmbyConnectionConfig;
      profile?: MediaServerProfile | null;
      persistLegacyEmby: boolean;
    }) => {
      const { targetConfig, profile: explicitProfile, persistLegacyEmby } = params;
      if (!targetConfig.serverUrl.trim() || !targetConfig.apiKey.trim()) {
        setIsConfigModalOpen(true);
        return;
      }

      const seq = ++connectSeqRef.current;
      fetchSeqRef.current++;
      setIsLoadingItems(false);
      clearTimeout(debounceTimerRef.current ?? undefined);
      debounceTimerRef.current = null;
      setIsConnecting(true);
      setConnectionError(null);
      try {
        const curProfile = explicitProfile ?? activeProfileRef.current;

        const effectiveProfile: MediaServerProfile = explicitProfile
          ? explicitProfile
          : curProfile?.serverType === 'emby' &&
              normalizeServerUrl(curProfile.serverUrl) ===
                normalizeServerUrl(targetConfig.serverUrl)
            ? {
                ...curProfile,
                serverUrl: targetConfig.serverUrl,
                apiKey: targetConfig.apiKey,
                username: targetConfig.username ?? curProfile.username,
                adminUserId: targetConfig.adminUserId ?? curProfile.adminUserId,
                allowInvalidCerts: targetConfig.allowInvalidCerts ?? curProfile.allowInvalidCerts,
                updatedAt: Date.now(),
              }
            : {
                id: 'default-emby',
                name: 'Emby Server',
                serverType: 'emby',
                serverUrl: targetConfig.serverUrl,
                apiKey: targetConfig.apiKey,
                username: targetConfig.username,
                adminUserId: targetConfig.adminUserId,
                allowInvalidCerts: targetConfig.allowInvalidCerts,
                createdAt: Date.now(),
                updatedAt: Date.now(),
              };

        const isUpdatingNamedEmbyProfile =
          Boolean(persistLegacyEmby) &&
          effectiveProfile.serverType === 'emby' &&
          effectiveProfile.id !== 'default-emby';

        const allowLegacyEmbyFallback =
          effectiveProfile.serverType === 'emby' && effectiveProfile.id === 'default-emby';
        let info: EmbyServerInfo | null = null;
        if (allowLegacyEmbyFallback) {
          let primaryError: unknown = null;
          try {
            info = (await testMediaServerConnection(effectiveProfile)) ?? null;
          } catch (err) {
            primaryError = err;
          }
          if (!info) {
            try {
              info = (await testEmbyConnection(targetConfig)) ?? null;
            } catch (fallbackErr) {
              throw primaryError ?? fallbackErr;
            }
          }
          if (!info) {
            throw primaryError ?? new Error('Failed to connect to media server.');
          }
        } else {
          info = await testMediaServerConnection(effectiveProfile);
        }
        if (seq !== connectSeqRef.current) return;

        let resolvedProfileId: string | undefined = explicitProfile?.id;
        if (persistLegacyEmby) {
          if (isUpdatingNamedEmbyProfile) {
            await saveMediaServerProfile(effectiveProfile);
            if (seq !== connectSeqRef.current) return;
            const synced = await syncProfilesFromBackend({ preferredId: effectiveProfile.id });
            resolvedProfileId = synced?.id ?? effectiveProfile.id;
          } else {
            await saveEmbyConfig(targetConfig);
            if (seq !== connectSeqRef.current) return;
            const synced = await syncProfilesFromBackend({
              preferredServerUrl: targetConfig.serverUrl,
              preferredServerType: 'emby',
            });
            resolvedProfileId = synced?.id ?? effectiveProfile.id;
          }
        }
        if (seq !== connectSeqRef.current) return;
        setConfig(targetConfig);
        setIsConfigModalOpen(false);

        // Clear stale items, selection, and audio tracks on server switch
        setItems([]);
        setSelectedItemIds(new Set());
        setAudioTrackMap({});
        setExpandedSeasons(new Set());

        const libs = await fetchLibrariesForProfile(resolvedProfileId, allowLegacyEmbyFallback);
        if (seq !== connectSeqRef.current) return;
        setLibraries(libs);
        if (libs.length > 0) {
          setSelectedLibraryId((prev) => {
            if (prev && libs.some((lib) => lib.id === prev)) {
              return prev;
            }
            return libs[0].id;
          });
        } else {
          setSelectedLibraryId(null);
        }
        setServerInfo(info);
        useToolsStore.getState().setEmbyServerName(info.serverName);
      } catch (err: unknown) {
        if (seq !== connectSeqRef.current) return;
        setConnectionError(extractErrorMessage(err) || String(err));
        setServerInfo(null);
        useToolsStore.getState().setEmbyServerName(null);
        setLibraries([]);
        setSelectedLibraryId(null);
        setItems([]);
        setSelectedItemIds(new Set());
        setAudioTrackMap({});
        setIsLoadingItems(false);
      } finally {
        if (seq === connectSeqRef.current) {
          setIsConnecting(false);
        }
      }
    },
    [fetchLibrariesForProfile, syncProfilesFromBackend]
  );

  // Connect to Emby server from Config Modal
  const handleConnect = useCallback(
    async (cfgToTest?: EmbyConnectionConfig) => {
      const targetConfig = cfgToTest || configRef.current;
      await connectWithTarget({
        targetConfig,
        persistLegacyEmby: true,
      });
    },
    [connectWithTarget]
  );

  // Login to Emby server with username and password
  const handleLogin = useCallback(
    async (payload: EmbyLoginPayload) => {
      if (!payload.serverUrl.trim() || !payload.username.trim()) {
        setIsConfigModalOpen(true);
        return;
      }

      const seq = ++connectSeqRef.current;
      fetchSeqRef.current++;
      setIsLoadingItems(false);
      clearTimeout(debounceTimerRef.current ?? undefined);
      debounceTimerRef.current = null;
      setIsConnecting(true);
      setConnectionError(null);
      try {
        const info = await loginEmby(payload);
        if (seq !== connectSeqRef.current) return;
        const saved = await getEmbyConfig();
        if (saved) {
          setConfig(saved);
        }
        const synced = await syncProfilesFromBackend({
          preferredServerUrl: payload.serverUrl,
          preferredServerType: 'emby',
        });
        if (seq !== connectSeqRef.current) return;
        setIsConfigModalOpen(false);

        // Clear stale items, selection, and audio tracks on server switch
        setItems([]);
        setSelectedItemIds(new Set());
        setAudioTrackMap({});
        setExpandedSeasons(new Set());

        const libs = await fetchLibrariesForProfile(synced?.id ?? 'default-emby', true);
        if (seq !== connectSeqRef.current) return;
        setLibraries(libs);
        if (libs.length > 0) {
          setSelectedLibraryId((prev) => {
            if (prev && libs.some((lib) => lib.id === prev)) {
              return prev;
            }
            return libs[0].id;
          });
        } else {
          setSelectedLibraryId(null);
        }
        setServerInfo(info);
        useToolsStore.getState().setEmbyServerName(info.serverName);
      } catch (err: unknown) {
        if (seq !== connectSeqRef.current) return;
        setConnectionError(extractErrorMessage(err) || String(err));
        setServerInfo(null);
        useToolsStore.getState().setEmbyServerName(null);
        setLibraries([]);
        setSelectedLibraryId(null);
        setItems([]);
        setSelectedItemIds(new Set());
        setAudioTrackMap({});
        setIsLoadingItems(false);
      } finally {
        if (seq === connectSeqRef.current) {
          setIsConnecting(false);
        }
      }
    },
    [fetchLibrariesForProfile, syncProfilesFromBackend]
  );

  // Load initial saved config on mount
  useEffect(() => {
    if (hasLoadedRef.current) return;
    hasLoadedRef.current = true;

    async function loadConfig() {
      try {
        let loadedProfiles: MediaServerProfile[] = [];
        try {
          loadedProfiles = await listMediaServerProfiles();
        } catch {
          // ignore if mediaServerService not available in older test environment
        }

        if (loadedProfiles.length > 0) {
          setProfiles(loadedProfiles);
          const storedActiveId = useConfigStore.getState().config?.activeMediaServerId;
          const active =
            (storedActiveId && loadedProfiles.find((p) => p.id === storedActiveId)) ||
            loadedProfiles[0];
          activeProfileRef.current = active;
          setActiveProfileId(active.id);
          setActiveProfile(active);
          const embyCfg = toConnectionConfig(active);
          setConfig(embyCfg);
          void connectWithTarget({
            targetConfig: embyCfg,
            profile: active,
            persistLegacyEmby: false,
          });
        } else {
          const saved = await getEmbyConfig();
          if (saved?.serverUrl && saved.apiKey) {
            setConfig(saved);
            void connectWithTarget({
              targetConfig: saved,
              persistLegacyEmby: false,
            });
          }
        }
      } catch (err) {
        logger.error('[EmbySync] Failed to load Emby config:', err);
      }
    }
    void loadConfig();
    async function loadOverrides() {
      try {
        const overrides = await loadEmbyToolOverridesAsync();
        if (overrides.defaultSubtitleMode) {
          setSubtitleMode(overrides.defaultSubtitleMode);
        }
        if (overrides.overwriteExistingExternal !== undefined) {
          setOverwriteExistingExternal(overrides.overwriteExistingExternal);
        }
      } catch (err) {
        logger.error('[EmbySync] Failed to load Emby processing settings:', err);
      }
    }
    loadOverrides();
  }, [connectWithTarget]);

  // Fetch items for selected library and search term with debounce and race cancellation
  useEffect(() => {
    if (!serverInfo) {
      setIsLoadingItems(false);
      return;
    }

    let cancelled = false;
    if (debounceTimerRef.current) {
      clearTimeout(debounceTimerRef.current);
    }
    debounceTimerRef.current = window.setTimeout(async () => {
      debounceTimerRef.current = null;
      const seq = ++fetchSeqRef.current;
      const beforeFetch = uploadsBeforeAutoFetch();
      setIsLoadingItems(true);
      try {
        const allowLegacyEmbyFallback =
          activeProfileRef.current === null ||
          (activeProfileRef.current.serverType === 'emby' &&
            activeProfileRef.current.id === 'default-emby');
        const profileId =
          activeProfileRef.current?.id ?? (allowLegacyEmbyFallback ? 'default-emby' : undefined);
        let res: EmbyItemListResult | null = null;
        try {
          const msRes = await getMediaServerItems({
            serverId: profileId,
            parentId: selectedLibraryId || undefined,
            searchTerm: searchTerm.trim() || undefined,
            startIndex: 0,
            limit: 300,
          });
          if (msRes && Array.isArray(msRes.items)) {
            res = msRes;
          }
        } catch (error) {
          if (!allowLegacyEmbyFallback) {
            throw error;
          }
        }
        if (!res) {
          if (!allowLegacyEmbyFallback) {
            throw new Error('The selected media server did not return an item list.');
          }
          res = await getEmbyItems({
            parentId: selectedLibraryId || undefined,
            searchTerm: searchTerm.trim() || undefined,
            startIndex: 0,
            limit: 300,
          });
        }
        if (cancelled || seq !== fetchSeqRef.current) return;
        reconcileSubtitleUploads(beforeFetch, serverIds, new Set(res.items.map((item) => item.id)));
        setItems(res.items);

        setAudioTrackMap((prev) => {
          const next = { ...prev };
          for (const item of res.items) {
            if (next[item.id] === undefined) {
              const bestAudio = findBestAudioStream(item.mediaStreams);
              next[item.id] = bestAudio ? bestAudio.index : 0;
            }
          }
          return next;
        });

        setExpandedSeasons((prev) => {
          if (prev.size > 0) return prev;
          const seasons = new Set<string>();
          for (const item of res.items) {
            if (item.seriesName || item.itemType?.toLowerCase() === 'episode') {
              seasons.add(getSeasonGroupKey(item));
            }
          }
          return seasons;
        });
      } catch (err) {
        if (!cancelled && seq === fetchSeqRef.current) {
          logger.error('[EmbySync] Failed to fetch items:', err);
          setItems([]);
          setConnectionError(extractErrorMessage(err) || String(err));
        }
      } finally {
        if (seq === fetchSeqRef.current && !cancelled) {
          setIsLoadingItems(false);
        }
      }
    }, 300);

    return () => {
      cancelled = true;
      fetchSeqRef.current++;
      clearTimeout(debounceTimerRef.current ?? undefined);
      debounceTimerRef.current = null;
    };
  }, [serverInfo, serverIds, selectedLibraryId, searchTerm]);

  const fetchItems = useCallback(async () => {
    if (!serverInfo) return;
    clearTimeout(debounceTimerRef.current ?? undefined);
    debounceTimerRef.current = null;
    const seq = ++fetchSeqRef.current;
    const beforeFetch = useMediaServerSubtitleStore.getState().uploads;
    setIsLoadingItems(true);
    setConnectionError(null);
    try {
      const allowLegacyEmbyFallback =
        activeProfileRef.current === null ||
        (activeProfileRef.current.serverType === 'emby' &&
          activeProfileRef.current.id === 'default-emby');
      const profileId =
        activeProfileRef.current?.id ?? (allowLegacyEmbyFallback ? 'default-emby' : undefined);
      let res: EmbyItemListResult | null = null;
      try {
        const msRes = await getMediaServerItems({
          serverId: profileId,
          parentId: selectedLibraryId || undefined,
          searchTerm: searchTerm.trim() || undefined,
          startIndex: 0,
          limit: 300,
        });
        if (msRes && Array.isArray(msRes.items)) {
          res = msRes;
        }
      } catch (error) {
        if (!allowLegacyEmbyFallback) {
          throw error;
        }
      }
      if (!res) {
        if (!allowLegacyEmbyFallback) {
          throw new Error('The selected media server did not return an item list.');
        }
        res = await getEmbyItems({
          parentId: selectedLibraryId || undefined,
          searchTerm: searchTerm.trim() || undefined,
          startIndex: 0,
          limit: 300,
        });
      }
      if (seq !== fetchSeqRef.current) return;
      reconcileSubtitleUploads(beforeFetch, serverIds, new Set(res.items.map((item) => item.id)));
      setItems(res.items);
      setConnectionError(null);
      setAudioTrackMap((prev) => {
        const next = { ...prev };
        for (const item of res.items) {
          if (next[item.id] === undefined) {
            const bestAudio = findBestAudioStream(item.mediaStreams);
            next[item.id] = bestAudio ? bestAudio.index : 0;
          }
        }
        return next;
      });

      setExpandedSeasons((prev) => {
        if (prev.size > 0) return prev;
        const seasons = new Set<string>();
        for (const item of res.items) {
          if (item.seriesName || item.itemType?.toLowerCase() === 'episode') {
            seasons.add(getSeasonGroupKey(item));
          }
        }
        return seasons;
      });
    } catch (err) {
      if (seq === fetchSeqRef.current) {
        logger.error('[EmbySync] Failed to fetch items:', err);
        setItems([]);
        setConnectionError(extractErrorMessage(err) || String(err));
      }
    } finally {
      if (seq === fetchSeqRef.current) {
        setIsLoadingItems(false);
      }
    }
  }, [serverInfo, serverIds, selectedLibraryId, searchTerm]);

  const filteredItems = useMemo(() => {
    if (subtitleFilter === 'all') return items;
    return items.filter(
      (item) => itemHasTargetSubtitle(item, targetLanguage) === (subtitleFilter === 'present')
    );
  }, [items, subtitleFilter, targetLanguage]);

  const groupedEpisodes = useMemo(() => {
    const seasons = new Map<string, EmbyMediaItem[]>();
    const standalone: EmbyMediaItem[] = [];
    for (const item of filteredItems) {
      if (item.seriesName || item.itemType?.toLowerCase() === 'episode') {
        const key = getSeasonGroupKey(item);
        const episodes = seasons.get(key);
        if (episodes) episodes.push(item);
        else seasons.set(key, [item]);
      } else {
        standalone.push(item);
      }
    }

    const groups = Array.from(seasons);
    const byEpisode = (a: EmbyMediaItem, b: EmbyMediaItem) =>
      (a.episodeIndex ?? 0) - (b.episodeIndex ?? 0);
    const direction = sortOrder === 'title-asc' || sortOrder === 'added-asc' ? 1 : -1;
    if (sortOrder === 'title-asc' || sortOrder === 'title-desc') {
      const collator = new Intl.Collator(i18n.language, { numeric: true, sensitivity: 'base' });
      const compareTitle = (a: EmbyMediaItem, b: EmbyMediaItem) =>
        direction * collator.compare(a.name, b.name);
      standalone.sort(compareTitle);
      groups.sort(([a], [b]) => direction * collator.compare(a, b));
      for (const [, episodes] of groups) {
        episodes.sort((a, b) => compareTitle(a, b) || byEpisode(a, b));
      }
    } else {
      const added = new Map<string, number>();
      for (const item of filteredItems) {
        if (!item.dateCreated) continue;
        const time = Date.parse(item.dateCreated);
        if (Number.isFinite(time)) added.set(item.id, time);
      }
      const compareAdded = (a: EmbyMediaItem, b: EmbyMediaItem) => {
        const left = added.get(a.id);
        const right = added.get(b.id);
        if (left === undefined) return right === undefined ? 0 : 1;
        if (right === undefined) return -1;
        return direction * (left - right);
      };
      standalone.sort(compareAdded);
      for (const [, episodes] of groups) {
        episodes.sort((a, b) => compareAdded(a, b) || byEpisode(a, b));
      }
      // Each season follows its first visible episode in the requested order.
      groups.sort(([, a], [, b]) => compareAdded(a[0], b[0]));
    }
    return { groups, standalone };
  }, [filteredItems, sortOrder, i18n.language]);

  // Selection actions with queue lockout protection
  const toggleItemSelection = useCallback(
    (id: string) => {
      setSelectedItemIds((prev) => {
        const next = new Set(prev);
        if (next.has(id)) {
          next.delete(id);
        } else if (!queuedItemIds.has(id)) {
          next.add(id);
        }
        return next;
      });
    },
    [queuedItemIds]
  );

  const selectAllMissingInSeason = useCallback(
    (seasonItems: EmbyMediaItem[]) => {
      setSelectedItemIds((prev) => {
        const next = new Set(prev);
        for (const item of seasonItems) {
          if (!itemHasTargetSubtitle(item, targetLanguage) && !queuedItemIds.has(item.id)) {
            next.add(item.id);
          }
        }
        return next;
      });
    },
    [targetLanguage, queuedItemIds]
  );

  const selectAllFiltered = useCallback(
    (itemsToSelect: EmbyMediaItem[]) => {
      setSelectedItemIds((prev) => {
        const next = new Set(prev);
        for (const item of itemsToSelect) {
          if (!queuedItemIds.has(item.id)) {
            next.add(item.id);
          }
        }
        return next;
      });
    },
    [queuedItemIds]
  );

  const clearSelection = useCallback(() => {
    setSelectedItemIds(new Set());
  }, []);

  const toggleSeasonExpansion = useCallback((key: string) => {
    setExpandedSeasons((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  }, []);

  const handleAudioTrackChange = useCallback((itemId: string, streamIndex: number) => {
    setAudioTrackMap((prev) => ({ ...prev, [itemId]: streamIndex }));
  }, []);

  // Batch submission
  const handleSubmitBatch = useCallback(() => {
    if (selectedItemIds.size === 0 || !serverInfo) return;

    const overrides = loadEmbyToolOverrides();
    const effectiveSubtitleMode = subtitleMode ?? overrides.defaultSubtitleMode ?? 'bilingual';
    const effectiveOverwrite =
      overwriteExistingExternal ?? overrides.overwriteExistingExternal ?? true;

    const entries: AddEmbyItemEntry[] = [];
    for (const id of selectedItemIds) {
      if (queuedItemIds.has(id)) continue;
      const item = filteredItems.find((it) => it.id === id);
      if (!item) continue;

      const bestAudio = findBestAudioStream(item.mediaStreams);
      const audioStreamIndex = audioTrackMap[item.id] ?? bestAudio?.index ?? 0;
      const selectedAudio =
        (item.mediaStreams ?? []).find((s) => s.index === audioStreamIndex) ?? bestAudio;
      const rawLang = selectedAudio?.language?.trim().toLowerCase();
      const audioTrackLanguage =
        rawLang && rawLang !== 'und' ? normalizeLanguageCode(rawLang) || undefined : undefined;
      const sourceLanguage = overrides.asrLanguage || audioTrackLanguage;

      let existingExternalSubtitleIndex: number | undefined;
      if (effectiveOverwrite && !item.uploadedSubtitleLanguages?.length) {
        const matchingExtSubs = (item.mediaStreams ?? []).filter(
          (s) =>
            s.streamType?.toLowerCase() === 'subtitle' &&
            s.isExternal &&
            !s.isForced &&
            matchSubtitleLanguage(s.language, s.displayTitle, targetLanguage)
        );
        if (matchingExtSubs.length === 1) {
          existingExternalSubtitleIndex = matchingExtSubs[0].index;
        }
      }

      const seasonPart =
        item.seasonName ||
        (item.seasonIndex !== undefined && item.seasonIndex !== null
          ? `Season ${item.seasonIndex}`
          : '');
      const episodePart =
        item.episodeIndex !== undefined && item.episodeIndex !== null
          ? `E${item.episodeIndex} - `
          : '';
      const displayName = item.seriesName
        ? `${item.seriesName} ${seasonPart} ${episodePart}${item.name}`.replace(/\s+/g, ' ').trim()
        : item.name;
      entries.push({
        itemId: item.id,
        itemName: displayName,
        audioStreamIndex,
        subtitleMode: effectiveSubtitleMode,
        targetLanguage,
        sourceLanguage,
        audioTrackLanguage,
        overwriteExistingExternal: effectiveOverwrite,
        existingExternalSubtitleIndex,
        serverId: activeProfile?.id || serverInfo.id,
        serverUrl: activeProfile?.serverUrl || config.serverUrl,
        serverType: activeProfile?.serverType ?? serverInfo.serverType ?? 'emby',
        apiKey: activeProfile?.apiKey || config.apiKey,
        mediaSourceId: item.mediaSourceId,
        container: item.container,
        expectedDurationSeconds:
          item.runtimeTicks && item.runtimeTicks > 0 ? item.runtimeTicks / 10_000_000 : undefined,
      });
    }

    if (entries.length === 0) return;

    useBatchQueueStore.getState().addEmbyItems({
      items: entries,
      projectId: useProjectStore.getState().activeProjectId,
    });
    setSelectedItemIds(new Set());
    setSubmittedNotice(
      t('emby.submitted_success', {
        count: entries.length,
        defaultValue: `Successfully added ${entries.length} tasks to the transcription queue`,
      })
    );
    clearTimeout(noticeTimeoutRef.current ?? undefined);
    noticeTimeoutRef.current = window.setTimeout(() => {
      setSubmittedNotice(null);
      noticeTimeoutRef.current = null;
    }, 4000);

    // Redirect to batch queue view
    useTranscriptStore.getState().setMode('create', 'batch');
  }, [
    selectedItemIds,
    queuedItemIds,
    serverInfo,
    filteredItems,
    audioTrackMap,
    overwriteExistingExternal,
    subtitleMode,
    targetLanguage,
    config.serverUrl,
    config.apiKey,
    activeProfile,
    t,
  ]);

  const selectProfile = useCallback(
    async (profileId: string) => {
      try {
        await setActiveMediaServerProfile(profileId);
        useConfigStore.getState().setConfig({ activeMediaServerId: profileId });
        setActiveProfileId(profileId);
        let target = profiles.find((p) => p.id === profileId);
        if (!target) {
          const freshProfiles = await listMediaServerProfiles();
          setProfiles(freshProfiles);
          target = freshProfiles.find((p) => p.id === profileId);
        }
        if (target) {
          setActiveProfile(target);
          activeProfileRef.current = target;
          const embyCfg = toConnectionConfig(target);
          setConfig(embyCfg);
          await connectWithTarget({
            targetConfig: embyCfg,
            profile: target,
            persistLegacyEmby: false,
          });
        }
      } catch (err) {
        logger.error('[EmbySync] Failed to select media server profile:', err);
      }
    },
    [profiles, connectWithTarget]
  );

  const reloadProfiles = useCallback(async () => {
    try {
      const list = await listMediaServerProfiles();
      setProfiles(list);
      if (list.length > 0) {
        const prevActive = activeProfileRef.current;
        const storedActiveId = useConfigStore.getState().config?.activeMediaServerId;
        const stillActive =
          (prevActive?.id && list.find((p) => p.id === prevActive.id)) ||
          (storedActiveId && list.find((p) => p.id === storedActiveId)) ||
          list[0];
        activeProfileRef.current = stillActive;
        setActiveProfileId(stillActive.id);
        setActiveProfile(stillActive);
        if (storedActiveId !== stillActive.id) {
          useConfigStore.getState().setConfig({ activeMediaServerId: stillActive.id });
        }
        const nextCfg = toConnectionConfig(stillActive);
        setConfig(nextCfg);
        const needsReconnect =
          !prevActive ||
          !serverInfoRef.current ||
          prevActive.id !== stillActive.id ||
          prevActive.serverType !== stillActive.serverType ||
          normalizeServerUrl(prevActive.serverUrl) !== normalizeServerUrl(stillActive.serverUrl) ||
          prevActive.apiKey !== stillActive.apiKey ||
          Boolean(prevActive.allowInvalidCerts) !== Boolean(stillActive.allowInvalidCerts);
        if (needsReconnect) {
          await connectWithTarget({
            targetConfig: nextCfg,
            profile: stillActive,
            persistLegacyEmby: false,
          });
        }
      } else {
        connectSeqRef.current++;
        fetchSeqRef.current++;
        clearTimeout(debounceTimerRef.current ?? undefined);
        debounceTimerRef.current = null;
        activeProfileRef.current = null;
        setActiveProfileId(null);
        setActiveProfile(null);
        setServerInfo(null);
        setConnectionError(null);
        setIsConnecting(false);
        setIsLoadingItems(false);
        setConfig({ serverUrl: '', apiKey: '', allowInvalidCerts: false });
        useConfigStore.getState().setConfig({ activeMediaServerId: undefined });
        useToolsStore.getState().setEmbyServerName(null);
        setLibraries([]);
        setSelectedLibraryId(null);
        setItems([]);
        setSelectedItemIds(new Set());
        setAudioTrackMap({});
        setExpandedSeasons(new Set());
      }
    } catch (err) {
      logger.error('[EmbySync] Failed to reload profiles:', err);
    }
  }, [connectWithTarget]);

  return {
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
    isConnected: Boolean(serverInfo),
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
    isLoadingItems,
    fetchItems,

    searchTerm,
    setSearchTerm,
    subtitleFilter,
    setSubtitleFilter,
    sortOrder,
    setSortOrder,
    targetLanguage,
    setTargetLanguage,

    groupedEpisodes,
    expandedSeasons,
    toggleSeasonExpansion,

    selectedItemIds,
    queuedItemIds,
    toggleItemSelection,
    selectAllMissingInSeason,
    selectAllFiltered,
    clearSelection,

    audioTrackMap,
    handleAudioTrackChange,
    subtitleMode,
    setSubtitleMode,
    overwriteExistingExternal,
    setOverwriteExistingExternal,

    handleSubmitBatch,
    submittedNotice,
  };
}
