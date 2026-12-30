export type MediaServerType = 'emby' | 'jellyfin';

export type MediaServerStreamMode = 'auto' | 'audio_stream' | 'direct_stream';

export type MediaServerSubtitleMode = 'pure_translation' | 'bilingual' | 'separate_tracks';

export interface MediaServerAsrSelection {
  engine: 'local' | 'online';
  mode: 'streaming' | 'batch';
  modelId?: string | null;
  modelPath: string;
  providerId?: string | null;
  profileId?: string | null;
}

export interface MediaServerProfile {
  id: string;
  name: string;
  serverType: MediaServerType;
  serverUrl: string;
  apiKey: string;
  username?: string;
  adminUserId?: string;
  allowInvalidCerts: boolean;
  streamMode?: MediaServerStreamMode;
  createdAt: number;
  updatedAt: number;
}

export interface MediaServerLoginPayload {
  serverUrl: string;
  serverType: MediaServerType;
  username: string;
  password?: string;
  allowInvalidCerts: boolean;
}

export interface MediaServerLoginResult {
  accessToken: string;
  userId: string;
  userName: string;
  isAdmin: boolean;
}

export interface MediaServerInfo {
  id: string;
  serverName: string;
  version: string;
  hasSubtitleManagerPlugin: boolean;
  adminUserId?: string;
  username?: string;
  serverType?: MediaServerType;
}

export interface MediaServerLibrary {
  id: string;
  name: string;
  collectionType?: string;
}

export interface MediaServerStreamInfo {
  index: number;
  streamType: string;
  language?: string;
  displayTitle?: string;
  codec?: string;
  isExternal: boolean;
  isForced: boolean;
  isDefault: boolean;
}

export type MediaSortOrder = 'title-asc' | 'title-desc' | 'added-asc' | 'added-desc';

export interface MediaServerMediaItem {
  id: string;
  name: string;
  seriesId?: string;
  seasonId?: string;
  seriesName?: string;
  seasonName?: string;
  seasonIndex?: number;
  episodeIndex?: number;
  runtimeTicks?: number;
  dateCreated?: string;
  mediaStreams: MediaServerStreamInfo[];
  hasChineseSubtitles: boolean;
  hasEmbeddedChinese: boolean;
  itemType?: string;
  mediaSourceId?: string;
  container?: string;
  partCount?: number;
}

export interface MediaServerItemListResult {
  items: MediaServerMediaItem[];
  totalRecordCount: number;
}

export interface MediaServerSubtitleUploadPayload {
  itemId: string;
  language: string;
  format: string;
  isForced: boolean;
  content: string;
}

export type ResolvedMediaServerAudioSource =
  | {
      kind: 'audioFile';
      path: string;
      sourceMode: string;
      fallbackReason?: string;
    }
  | {
      kind: 'directStream';
      url: string;
      audioStreamOrdinal?: number;
      userAgent: string;
      redirected: boolean;
      allowAudioFallback: boolean;
    };

export interface MediaServerToolOverrides {
  asrSelection?: MediaServerAsrSelection | null;
  asrLanguage?: string;
  enableTimeline?: boolean;
  translationModelId?: string | null;
  defaultSubtitleMode?: MediaServerSubtitleMode;
  overwriteExistingExternal?: boolean;
  speakerDiarization?: boolean;
}

export const DEFAULT_MEDIA_SERVER_TOOL_OVERRIDES: MediaServerToolOverrides = {
  asrLanguage: 'auto',
  enableTimeline: true,
  defaultSubtitleMode: 'bilingual',
  overwriteExistingExternal: true,
};
