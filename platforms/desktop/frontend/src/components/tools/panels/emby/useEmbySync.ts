import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  getEmbyAdditionalParts,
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
  getMediaServerAdditionalParts,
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
import type { MediaServerProfile, MediaSortOrder } from '../../../../types/mediaServer';
import { extractErrorMessage } from '../../../../utils/errorUtils';
import { logger } from '../../../../utils/logger';
import {
  findBestAudioStream,
  itemHasTargetSubtitle,
  matchSubtitleLanguage,
  normalizeLanguageCode,
} from './embyLanguageUtils';
import { buildMediaSections, type MediaSection } from './mediaSections';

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

export const PAGE_SIZE_OPTIONS = [50, 100, 200] as const;
export type MediaPageSize = (typeof PAGE_SIZE_OPTIONS)[number];
export type SubtitleFilter = 'all' | 'missing' | 'present';
export type { MediaSortOrder } from '../../../../types/mediaServer';

interface AdditionalPartMeta {
  parentMovieName: string;
  partNumber: number;
}

export interface UseEmbySyncReturn {
  // Multi-profile Management
  profiles: MediaServerProfile[];
  activeProfileId: string | null;
  activeProfile: MediaServerProfile | null;
  selectProfile: (profileId: string) => Promise<void>;
  reloadProfiles: () => Promise<void>;
  isManageModalOpen: boolean;
  setIsManageModalOpen: (open: boolean) => void;

  // Connection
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

  // Libraries & Items (Paged)
  libraries: EmbyLibrary[];
  selectedLibraryId: string | null;
  setSelectedLibraryId: (id: string | null) => void;
  items: EmbyMediaItem[];
  filteredItems: EmbyMediaItem[];
  selectableFilteredItems: EmbyMediaItem[];
  isLoadingItems: boolean;
  fetchItems: () => Promise<void>;
  currentPage: number;
  pageSize: MediaPageSize;
  totalCount: number;
  totalPages: number;
  goToPage: (page: number) => void;
  setPageSize: (size: MediaPageSize) => void;

  // Additional movie parts (.part2 / .part3) — lazy loaded on demand
  additionalPartsMap: Record<string, EmbyMediaItem[]>;
  expandedPartsIds: Set<string>;
  loadingPartsIds: Set<string>;
  partsErrorMap: Record<string, string>;
  toggleMovieParts: (item: EmbyMediaItem, options?: { retry?: boolean }) => Promise<void>;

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
  sections: MediaSection[];
  collapsedSeasons: Set<string>;
  toggleSeasonExpansion: (key: string) => void;

  // Selection & Queue Deduplication (persists across pages)
  selectedItemIds: Set<string>;
  queuedItemIds: Set<string>;
  toggleItemSelection: (id: string) => void;
  selectAllMissingInSeason: (seasonItems: EmbyMediaItem[]) => void;
  toggleSelectMissing: (items: EmbyMediaItem[]) => void;
  selectAllFiltered: (items: EmbyMediaItem[]) => void;
  deselectFiltered: (items: EmbyMediaItem[]) => void;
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

  // Library & Paged Browse State
  const [libraries, setLibraries] = useState<EmbyLibrary[]>([]);
  const [selectedLibraryId, setSelectedLibraryIdState] = useState<string | null>(null);
  const [serverItems, setItems] = useState<EmbyMediaItem[]>([]);
  const [totalCount, setTotalCount] = useState(0);
  const [currentPage, setCurrentPage] = useState(1);
  const [pageSize, setPageSizeState] = useState<MediaPageSize>(50);
  const [isLoadingItems, setIsLoadingItems] = useState(false);

  // Additional parts (.part2, .part3) lazy-load state (keyed by itemId for current server)
  const [rawPartsMap, setRawPartsMap] = useState<Record<string, EmbyMediaItem[]>>({});
  const [expandedPartsIds, setExpandedPartsIds] = useState<Set<string>>(new Set());
  const [loadingPartsIds, setLoadingPartsIds] = useState<Set<string>>(new Set());
  const [partsErrorMap, setPartsErrorMap] = useState<Record<string, string>>({});
  const partMetaRef = useRef<Map<string, AdditionalPartMeta>>(new Map());
  const partsCacheRef = useRef<Map<string, EmbyMediaItem[]>>(new Map());
  const partsEpochRef = useRef(0);

  // Filter & Search State
  const [searchTerm, setSearchTermState] = useState('');
  const [debouncedSearchTerm, setDebouncedSearchTerm] = useState('');
  const [subtitleFilter, setSubtitleFilter] = useState<SubtitleFilter>('all');
  const [sortOrder, updateSortOrder] = useState<MediaSortOrder>('added-desc');
  const [targetLanguage, setTargetLanguage] = useState<string>(() =>
    resolveInitialTargetLanguage(i18n.language)
  );

  // Selection snapshots across pages & Track Map
  const [selectedItemIds, setSelectedItemIds] = useState<Set<string>>(new Set());
  const selectedItemsMapRef = useRef<Map<string, EmbyMediaItem>>(new Map());
  const [audioTrackMap, setAudioTrackMap] = useState<Record<string, number>>({});
  const [collapsedSeasons, setCollapsedSeasons] = useState<Set<string>>(new Set());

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
  const activeServerKey = activeProfile?.id ?? serverInfo?.id ?? 'default-emby';

  const uploads = useMediaServerSubtitleStore((state) => state.uploads);
  const uploadsByItem = useMemo(() => {
    const languages = new Map<string, string[]>();
    for (const upload of uploads) {
      if (!serverIds.has(upload.serverId)) continue;
      const list = languages.get(upload.itemId) ?? [];
      list.push(upload.language);
      languages.set(upload.itemId, list);
    }
    return languages;
  }, [uploads, serverIds]);

  const items = useMemo(() => {
    if (uploadsByItem.size === 0) return serverItems;
    return serverItems.map((item) => {
      const uploadedSubtitleLanguages = uploadsByItem.get(item.id);
      return uploadedSubtitleLanguages ? { ...item, uploadedSubtitleLanguages } : item;
    });
  }, [serverItems, uploadsByItem]);
  const itemsRef = useRef<EmbyMediaItem[]>(items);
  itemsRef.current = items;

  const additionalPartsMap = useMemo(() => {
    if (uploadsByItem.size === 0) return rawPartsMap;
    const mapped: Record<string, EmbyMediaItem[]> = {};
    for (const [movieId, parts] of Object.entries(rawPartsMap)) {
      mapped[movieId] = parts.map((part) => {
        const uploadedSubtitleLanguages = uploadsByItem.get(part.id);
        return uploadedSubtitleLanguages ? { ...part, uploadedSubtitleLanguages } : part;
      });
    }
    return mapped;
  }, [rawPartsMap, uploadsByItem]);
  const additionalPartsMapRef = useRef<Record<string, EmbyMediaItem[]>>(additionalPartsMap);
  additionalPartsMapRef.current = additionalPartsMap;
  const expandedPartsIdsRef = useRef<Set<string>>(expandedPartsIds);
  expandedPartsIdsRef.current = expandedPartsIds;
  const inFlightPartsRef = useRef<Set<string>>(new Set());

  // Queue deduplication: find items currently pending or processing in batch queue
  const queueItems = useBatchQueueStore((state) => state.queueItems);
  const prevQueuedIdsRef = useRef<Set<string>>(new Set());
  const queuedItemIds = useMemo(() => {
    const next = new Set<string>();
    for (const item of queueItems) {
      const ctx = item.mediaServerContext ?? item.embyContext;
      if (
        ctx?.itemId &&
        serverIds.has(ctx.serverId) &&
        (item.status === 'pending' || item.status === 'processing')
      ) {
        next.add(ctx.itemId);
      }
    }
    const prev = prevQueuedIdsRef.current;
    if (prev.size === next.size) {
      let identical = true;
      for (const id of next) {
        if (!prev.has(id)) {
          identical = false;
          break;
        }
      }
      if (identical) return prev;
    }
    prevQueuedIdsRef.current = next;
    return next;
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
  const currentPageRef = useRef(currentPage);
  currentPageRef.current = currentPage;
  const pageSizeRef = useRef(pageSize);
  pageSizeRef.current = pageSize;
  const sortOrderRef = useRef(sortOrder);
  sortOrderRef.current = sortOrder;

  const searchTermRef = useRef(searchTerm);
  searchTermRef.current = searchTerm;
  const debouncedSearchTermRef = useRef(debouncedSearchTerm);
  debouncedSearchTermRef.current = debouncedSearchTerm;
  const skipAutoFetchKeyRef = useRef<string | null>(null);

  useEffect(() => {
    return () => {
      clearTimeout(noticeTimeoutRef.current ?? undefined);
    };
  }, []);

  // StrictMode-safe 300ms debounce for search input
  useEffect(() => {
    if (searchTerm === debouncedSearchTerm) return;
    if (serverInfoRef.current) {
      setIsLoadingItems(true);
    }
    const timer = window.setTimeout(() => {
      setDebouncedSearchTerm(searchTerm);
      setCurrentPage(1);
    }, 300);
    return () => clearTimeout(timer);
  }, [searchTerm, debouncedSearchTerm]);

  const clearSelection = useCallback(() => {
    selectedItemsMapRef.current.clear();
    setSelectedItemIds(new Set());
  }, []);

  const resetPartsState = useCallback(() => {
    partsEpochRef.current++;
    inFlightPartsRef.current.clear();
    partsCacheRef.current.clear();
    partMetaRef.current.clear();
    setRawPartsMap({});
    setExpandedPartsIds(new Set());
    setLoadingPartsIds(new Set());
    setPartsErrorMap({});
  }, []);

  const setSelectedLibraryId = useCallback(
    (id: string | null) => {
      setSelectedLibraryIdState(id);
      setCurrentPage(1);
      setCollapsedSeasons(new Set());
      resetPartsState();
      clearSelection();
    },
    [clearSelection, resetPartsState]
  );

  const setSearchTerm = useCallback(
    (term: string) => {
      setSearchTermState(term);
      setCollapsedSeasons(new Set());
      clearSelection();
    },
    [clearSelection]
  );

  // Clear stale selection on target language or subtitle filter change
  const prevFilterDepsRef = useRef({ targetLanguage, subtitleFilter });
  useEffect(() => {
    if (
      prevFilterDepsRef.current.targetLanguage !== targetLanguage ||
      prevFilterDepsRef.current.subtitleFilter !== subtitleFilter
    ) {
      prevFilterDepsRef.current = { targetLanguage, subtitleFilter };
      clearSelection();
    }
  }, [targetLanguage, subtitleFilter, clearSelection]);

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
      setSearchTermState('');
      setDebouncedSearchTerm('');
      setSubtitleFilter('all');
      setIsLoadingItems(false);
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

        // Clear stale items, filters, parts, selection, pagination, and audio tracks on server switch
        setItems([]);
        setTotalCount(0);
        setCurrentPage(1);
        setSearchTermState('');
        setDebouncedSearchTerm('');
        setSubtitleFilter('all');
        clearSelection();
        setAudioTrackMap({});
        setCollapsedSeasons(new Set());
        resetPartsState();

        const libs = await fetchLibrariesForProfile(resolvedProfileId, allowLegacyEmbyFallback);
        if (seq !== connectSeqRef.current) return;
        setLibraries(libs);
        if (libs.length > 0) {
          setSelectedLibraryIdState((prev) => {
            if (prev && libs.some((lib) => lib.id === prev)) {
              return prev;
            }
            return libs[0].id;
          });
        } else {
          setSelectedLibraryIdState(null);
        }
        setServerInfo(info);
        useToolsStore.getState().setEmbyServerName(info.serverName);
      } catch (err: unknown) {
        if (seq !== connectSeqRef.current) return;
        setConnectionError(extractErrorMessage(err) || String(err));
        setServerInfo(null);
        useToolsStore.getState().setEmbyServerName(null);
        setLibraries([]);
        setSelectedLibraryIdState(null);
        setItems([]);
        setTotalCount(0);
        setCurrentPage(1);
        setSearchTermState('');
        setDebouncedSearchTerm('');
        setSubtitleFilter('all');
        clearSelection();
        setAudioTrackMap({});
        resetPartsState();
        setIsLoadingItems(false);
      } finally {
        if (seq === connectSeqRef.current) {
          setIsConnecting(false);
        }
      }
    },
    [fetchLibrariesForProfile, syncProfilesFromBackend, clearSelection, resetPartsState]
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
      setSearchTermState('');
      setDebouncedSearchTerm('');
      setSubtitleFilter('all');
      setIsLoadingItems(false);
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

        setItems([]);
        setTotalCount(0);
        setCurrentPage(1);
        setSearchTermState('');
        setDebouncedSearchTerm('');
        setSubtitleFilter('all');
        clearSelection();
        setAudioTrackMap({});
        setCollapsedSeasons(new Set());
        resetPartsState();

        const libs = await fetchLibrariesForProfile(synced?.id ?? 'default-emby', true);
        if (seq !== connectSeqRef.current) return;
        setLibraries(libs);
        if (libs.length > 0) {
          setSelectedLibraryIdState((prev) => {
            if (prev && libs.some((lib) => lib.id === prev)) {
              return prev;
            }
            return libs[0].id;
          });
        } else {
          setSelectedLibraryIdState(null);
        }
        setServerInfo(info);
        useToolsStore.getState().setEmbyServerName(info.serverName);
      } catch (err: unknown) {
        if (seq !== connectSeqRef.current) return;
        setConnectionError(extractErrorMessage(err) || String(err));
        setServerInfo(null);
        useToolsStore.getState().setEmbyServerName(null);
        setLibraries([]);
        setSelectedLibraryIdState(null);
        setItems([]);
        setTotalCount(0);
        setCurrentPage(1);
        setSearchTermState('');
        setDebouncedSearchTerm('');
        setSubtitleFilter('all');
        clearSelection();
        setAudioTrackMap({});
        resetPartsState();
        setIsLoadingItems(false);
      } finally {
        if (seq === connectSeqRef.current) {
          setIsConnecting(false);
        }
      }
    },
    [fetchLibrariesForProfile, syncProfilesFromBackend, clearSelection, resetPartsState]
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

  const requestItems = useCallback(
    async (
      mode: 'auto' | 'refresh',
      override?: {
        page?: number;
        size?: MediaPageSize;
        order?: MediaSortOrder;
        searchTerm?: string;
      }
    ) => {
      if (!serverInfo) return;
      const seq = ++fetchSeqRef.current;
      const beforeFetch =
        mode === 'refresh'
          ? useMediaServerSubtitleStore.getState().uploads
          : uploadsBeforeAutoFetch();

      const targetPage = Math.max(1, override?.page ?? currentPageRef.current);
      const targetSize = override?.size ?? pageSizeRef.current;
      const targetOrder = override?.order ?? sortOrderRef.current;
      const targetSearch = override?.searchTerm ?? debouncedSearchTerm;
      const startIndex = (targetPage - 1) * targetSize;
      let didClamp = false;

      setIsLoadingItems(true);
      setConnectionError(null);
      try {
        const profile = activeProfileRef.current;
        const allowLegacyEmbyFallback =
          !profile || (profile.serverType === 'emby' && profile.id === 'default-emby');
        const params = {
          parentId: selectedLibraryId || undefined,
          searchTerm: targetSearch.trim() || undefined,
          startIndex,
          limit: targetSize,
          sortOrder: targetOrder,
        };
        let res: EmbyItemListResult | null = null;
        try {
          const msRes = await getMediaServerItems({
            ...params,
            serverId: profile?.id ?? 'default-emby',
          });
          if (Array.isArray(msRes?.items)) res = msRes;
        } catch (error) {
          if (!allowLegacyEmbyFallback) throw error;
        }
        if (seq !== fetchSeqRef.current) return;
        if (!res) {
          if (!allowLegacyEmbyFallback) {
            throw new Error('The selected media server did not return an item list.');
          }
          res = await getEmbyItems(params);
        }
        if (seq !== fetchSeqRef.current) return;

        const pageItems = res.items;
        const total = res.totalRecordCount;
        const maxPage = total > 0 ? Math.max(1, Math.ceil(total / targetSize)) : 1;
        if (targetPage > maxPage) {
          didClamp = true;
          setTotalCount(total);
          setCurrentPage(maxPage);
          return;
        }

        setTotalCount(total);
        // Only reconcile items present in the freshly fetched snapshot; additional parts are
        // cleared on refresh and will be reconciled when the user re-expands them.
        reconcileSubtitleUploads(beforeFetch, serverIds, new Set(pageItems.map((item) => item.id)));
        setItems(pageItems);

        // Keep snapshots in sync if an already-selected item is on the freshly fetched page
        for (const item of pageItems) {
          if (selectedItemsMapRef.current.has(item.id)) {
            selectedItemsMapRef.current.set(item.id, item);
          }
        }

        setAudioTrackMap((prev) => {
          const tracks = { ...prev };
          for (const item of pageItems) {
            tracks[item.id] ??= findBestAudioStream(item.mediaStreams)?.index ?? 0;
          }
          return tracks;
        });

        // On manual refresh, clear additional parts cache so re-expanding fetches fresh streams
        if (mode === 'refresh') {
          partsEpochRef.current++;
          inFlightPartsRef.current.clear();
          partsCacheRef.current.clear();
          setRawPartsMap({});
          setExpandedPartsIds(new Set());
          setLoadingPartsIds(new Set());
          setPartsErrorMap({});
        }
      } catch (err) {
        if (seq === fetchSeqRef.current) {
          logger.error('[EmbySync] Failed to fetch items:', err);
          setItems([]);
          setTotalCount(0);
          setConnectionError(extractErrorMessage(err) || String(err));
        }
      } finally {
        if (seq === fetchSeqRef.current && !didClamp) {
          setIsLoadingItems(false);
        }
      }
    },
    [serverInfo, serverIds, selectedLibraryId, debouncedSearchTerm]
  );

  useEffect(() => {
    if (!serverInfo) {
      setIsLoadingItems(false);
      return;
    }
    const fetchKey = `${selectedLibraryId ?? ''}\0${debouncedSearchTerm}\0${currentPage}\0${pageSize}\0${sortOrder}`;
    if (skipAutoFetchKeyRef.current === fetchKey) {
      return;
    }
    skipAutoFetchKeyRef.current = null;
    const override = { page: currentPage, size: pageSize, order: sortOrder };
    void requestItems('auto', override);
    return () => {
      fetchSeqRef.current++;
    };
  }, [
    serverInfo,
    selectedLibraryId,
    debouncedSearchTerm,
    currentPage,
    pageSize,
    sortOrder,
    requestItems,
  ]);

  const totalPages = useMemo(
    () => Math.max(1, Math.ceil(totalCount / pageSize)),
    [totalCount, pageSize]
  );

  const fetchItems = useCallback(() => {
    const latestSearch = searchTermRef.current;
    const searchChanged = latestSearch !== debouncedSearchTermRef.current;
    const targetPage = searchChanged ? 1 : currentPageRef.current;
    if (searchChanged) {
      skipAutoFetchKeyRef.current = `${selectedLibraryId ?? ''}\0${latestSearch}\0${targetPage}\0${pageSizeRef.current}\0${sortOrderRef.current}`;
      setDebouncedSearchTerm(latestSearch);
      setCurrentPage(1);
    }
    return requestItems('refresh', {
      searchTerm: latestSearch,
      page: searchChanged ? 1 : undefined,
    });
  }, [requestItems, selectedLibraryId]);

  const goToPage = useCallback(
    (page: number) => {
      const clamped = Math.max(1, Math.min(page, Math.max(1, Math.ceil(totalCount / pageSize))));
      if (clamped === currentPageRef.current) return;
      setCurrentPage(clamped);
    },
    [totalCount, pageSize]
  );

  const setPageSize = useCallback((size: MediaPageSize) => {
    if (size === pageSizeRef.current) return;
    setPageSizeState(size);
    setCurrentPage(1);
  }, []);

  const setSortOrder = useCallback((order: MediaSortOrder) => {
    if (order === sortOrderRef.current) return;
    sortOrderRef.current = order;
    updateSortOrder(order);
    setCurrentPage(1);
  }, []);

  // Lazy load movie additional parts (.part2, .part3) on explicit user click
  const toggleMovieParts = useCallback(
    async (item: EmbyMediaItem, options?: { retry?: boolean }) => {
      const movieId = item.id;
      const isExpanded = expandedPartsIdsRef.current.has(movieId);
      if (isExpanded && !options?.retry) {
        setExpandedPartsIds((prev) => {
          const next = new Set(prev);
          next.delete(movieId);
          return next;
        });
        return;
      }

      if (inFlightPartsRef.current.has(movieId)) {
        return;
      }

      setExpandedPartsIds((prev) => {
        const next = new Set(prev);
        next.add(movieId);
        return next;
      });

      const cacheKey = `${activeServerKey}:${movieId}`;
      const cached = !options?.retry ? partsCacheRef.current.get(cacheKey) : undefined;
      if (cached) {
        setRawPartsMap((prev) => (prev[movieId] ? prev : { ...prev, [movieId]: cached }));
        setPartsErrorMap((prev) => {
          if (!(movieId in prev)) return prev;
          const next = { ...prev };
          delete next[movieId];
          return next;
        });
        return;
      }

      const epoch = partsEpochRef.current;
      inFlightPartsRef.current.add(movieId);
      setLoadingPartsIds((prev) => {
        const next = new Set(prev);
        next.add(movieId);
        return next;
      });
      setPartsErrorMap((prev) => {
        if (!(movieId in prev)) return prev;
        const next = { ...prev };
        delete next[movieId];
        return next;
      });

      try {
        const profile = activeProfileRef.current;
        const allowLegacyEmbyFallback =
          !profile || (profile.serverType === 'emby' && profile.id === 'default-emby');
        let parts: EmbyMediaItem[] | null = null;
        try {
          const msParts = await getMediaServerAdditionalParts(
            movieId,
            profile?.id ?? 'default-emby'
          );
          if (Array.isArray(msParts)) parts = msParts;
        } catch (err) {
          if (!allowLegacyEmbyFallback) throw err;
        }
        if (epoch !== partsEpochRef.current) return;
        if (!parts) {
          if (!allowLegacyEmbyFallback) {
            throw new Error('Failed to load additional parts.');
          }
          parts = await getEmbyAdditionalParts(movieId);
        }
        if (epoch !== partsEpochRef.current) return;
        partsCacheRef.current.set(cacheKey, parts);
        parts.forEach((part, idx) => {
          partMetaRef.current.set(part.id, {
            parentMovieName: item.name,
            partNumber: idx + 2,
          });
          if (selectedItemsMapRef.current.has(part.id)) {
            selectedItemsMapRef.current.set(part.id, part);
          }
        });
        setRawPartsMap((prev) => ({ ...prev, [movieId]: parts ?? [] }));
        setAudioTrackMap((prev) => {
          const tracks = { ...prev };
          for (const part of parts ?? []) {
            tracks[part.id] ??= findBestAudioStream(part.mediaStreams)?.index ?? 0;
          }
          return tracks;
        });
      } catch (err) {
        if (epoch !== partsEpochRef.current) return;
        logger.error('[EmbySync] Failed to fetch additional parts:', err);
        setPartsErrorMap((prev) => ({
          ...prev,
          [movieId]: extractErrorMessage(err) || String(err),
        }));
      } finally {
        if (epoch === partsEpochRef.current) {
          inFlightPartsRef.current.delete(movieId);
          setLoadingPartsIds((prev) => {
            const next = new Set(prev);
            next.delete(movieId);
            return next;
          });
        }
      }
    },
    [activeServerKey]
  );

  const filteredItems = useMemo(() => {
    if (subtitleFilter === 'all') return items;
    return items.filter(
      (item) => itemHasTargetSubtitle(item, targetLanguage) === (subtitleFilter === 'present')
    );
  }, [items, subtitleFilter, targetLanguage]);

  // Visible selectable items on the current page, including already-expanded additional parts
  const selectableFilteredItems = useMemo(() => {
    const result: EmbyMediaItem[] = [];
    for (const item of filteredItems) {
      if (!queuedItemIds.has(item.id)) {
        result.push(item);
      }
      if (expandedPartsIds.has(item.id)) {
        const parts = additionalPartsMap[item.id] ?? [];
        for (const part of parts) {
          if (queuedItemIds.has(part.id)) continue;
          if (
            subtitleFilter !== 'all' &&
            itemHasTargetSubtitle(part, targetLanguage) !== (subtitleFilter === 'present')
          ) {
            continue;
          }
          result.push(part);
        }
      }
    }
    return result;
  }, [
    filteredItems,
    queuedItemIds,
    expandedPartsIds,
    additionalPartsMap,
    subtitleFilter,
    targetLanguage,
  ]);

  const sections = useMemo(() => buildMediaSections(filteredItems), [filteredItems]);

  const lookupVisibleItem = useCallback((id: string): EmbyMediaItem | undefined => {
    const main = itemsRef.current.find((item) => item.id === id);
    if (main) return main;
    for (const parts of Object.values(additionalPartsMapRef.current)) {
      const found = parts.find((part) => part.id === id);
      if (found) return found;
    }
    return selectedItemsMapRef.current.get(id);
  }, []);

  // Selection actions with cross-page snapshot persistence & queue lockout protection
  const toggleItemSelection = useCallback(
    (id: string) => {
      setSelectedItemIds((prev) => {
        const next = new Set(prev);
        if (next.has(id)) {
          next.delete(id);
          selectedItemsMapRef.current.delete(id);
        } else if (!queuedItemIds.has(id)) {
          const item = lookupVisibleItem(id);
          if (item) {
            selectedItemsMapRef.current.set(id, item);
          }
          next.add(id);
        }
        return next;
      });
    },
    [queuedItemIds, lookupVisibleItem]
  );

  const selectAllMissingInSeason = useCallback(
    (seasonItems: EmbyMediaItem[]) => {
      setSelectedItemIds((prev) => {
        const next = new Set(prev);
        for (const item of seasonItems) {
          if (!itemHasTargetSubtitle(item, targetLanguage) && !queuedItemIds.has(item.id)) {
            selectedItemsMapRef.current.set(item.id, item);
            next.add(item.id);
          }
        }
        return next;
      });
    },
    [targetLanguage, queuedItemIds]
  );

  const toggleSelectMissing = useCallback(
    (itemsToToggle: EmbyMediaItem[]) => {
      const eligible = itemsToToggle.filter(
        (item) => !itemHasTargetSubtitle(item, targetLanguage) && !queuedItemIds.has(item.id)
      );
      if (eligible.length === 0) return;
      setSelectedItemIds((prev) => {
        const allSelected = eligible.every((item) => prev.has(item.id));
        const next = new Set(prev);
        if (allSelected) {
          for (const item of eligible) {
            next.delete(item.id);
            selectedItemsMapRef.current.delete(item.id);
          }
        } else {
          for (const item of eligible) {
            selectedItemsMapRef.current.set(item.id, item);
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
            selectedItemsMapRef.current.set(item.id, item);
            next.add(item.id);
          }
        }
        return next;
      });
    },
    [queuedItemIds]
  );

  const deselectFiltered = useCallback((itemsToDeselect: EmbyMediaItem[]) => {
    if (itemsToDeselect.length === 0) return;
    setSelectedItemIds((prev) => {
      let changed = false;
      const next = new Set(prev);
      for (const item of itemsToDeselect) {
        if (next.delete(item.id)) {
          selectedItemsMapRef.current.delete(item.id);
          changed = true;
        }
      }
      return changed ? next : prev;
    });
  }, []);

  const toggleSeasonExpansion = useCallback((key: string) => {
    setCollapsedSeasons((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  }, []);

  const handleAudioTrackChange = useCallback((itemId: string, streamIndex: number) => {
    setAudioTrackMap((prev) => ({ ...prev, [itemId]: streamIndex }));
  }, []);

  // Batch submission reads from cross-page selectedItemsMapRef snapshots
  const handleSubmitBatch = useCallback(() => {
    if (selectedItemIds.size === 0 || !serverInfo) return;

    const overrides = loadEmbyToolOverrides();
    const effectiveSubtitleMode = subtitleMode ?? overrides.defaultSubtitleMode ?? 'bilingual';
    const effectiveOverwrite =
      overwriteExistingExternal ?? overrides.overwriteExistingExternal ?? true;

    const liveItemsById = new Map<string, EmbyMediaItem>();
    for (const entry of items) {
      liveItemsById.set(entry.id, entry);
    }
    for (const parts of Object.values(additionalPartsMap)) {
      for (const part of parts) {
        liveItemsById.set(part.id, part);
      }
    }

    const entries: AddEmbyItemEntry[] = [];
    for (const id of selectedItemIds) {
      if (queuedItemIds.has(id)) continue;
      const item = liveItemsById.get(id) ?? selectedItemsMapRef.current.get(id);
      if (!item) continue;

      const bestAudio = findBestAudioStream(item.mediaStreams);
      const audioStreamIndex = audioTrackMap[item.id] ?? bestAudio?.index ?? 0;
      const selectedAudio =
        (item.mediaStreams ?? []).find((s) => s.index === audioStreamIndex) ?? bestAudio;
      const rawLang = selectedAudio?.language?.trim().toLowerCase();
      const audioTrackLanguage =
        rawLang && rawLang !== 'und' ? normalizeLanguageCode(rawLang) || undefined : undefined;
      const sourceLanguage = overrides.asrLanguage || audioTrackLanguage;

      const uploadedLangs = uploadsByItem.get(item.id) ?? item.uploadedSubtitleLanguages;
      let existingExternalSubtitleIndex: number | undefined;
      if (effectiveOverwrite && !uploadedLangs?.length) {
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

      const partMeta = partMetaRef.current.get(item.id);
      const seasonPart =
        item.seasonName ||
        (item.seasonIndex !== undefined && item.seasonIndex !== null
          ? `Season ${item.seasonIndex}`
          : '');
      const episodePart =
        item.episodeIndex !== undefined && item.episodeIndex !== null
          ? `E${item.episodeIndex} - `
          : '';
      let displayName = item.name;
      if (item.seriesName) {
        displayName = `${item.seriesName} ${seasonPart} ${episodePart}${item.name}`
          .replace(/\s+/g, ' ')
          .trim();
      } else if (partMeta) {
        const rawName = item.name.trim();
        const rawParent = partMeta.parentMovieName.trim();
        const lowerName = rawName.toLowerCase();
        const lowerParent = rawParent.toLowerCase();
        const hasParentPrefix =
          Boolean(lowerParent) &&
          (lowerName === lowerParent ||
            (lowerName.startsWith(lowerParent) &&
              !/^[\p{L}\p{N}]/u.test(lowerName.slice(lowerParent.length))));
        displayName = !rawName
          ? `${rawParent} - Part ${partMeta.partNumber}`
          : hasParentPrefix
            ? rawName
            : `${rawParent} - ${rawName}`;
      }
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
    clearSelection();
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
    items,
    additionalPartsMap,
    uploadsByItem,
    audioTrackMap,
    overwriteExistingExternal,
    subtitleMode,
    targetLanguage,
    config.serverUrl,
    config.apiKey,
    activeProfile,
    clearSelection,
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
        setSelectedLibraryIdState(null);
        setItems([]);
        setTotalCount(0);
        setCurrentPage(1);
        setSearchTermState('');
        setDebouncedSearchTerm('');
        setSubtitleFilter('all');
        clearSelection();
        setAudioTrackMap({});
        setCollapsedSeasons(new Set());
        resetPartsState();
      }
    } catch (err) {
      logger.error('[EmbySync] Failed to reload profiles:', err);
    }
  }, [connectWithTarget, clearSelection, resetPartsState]);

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
