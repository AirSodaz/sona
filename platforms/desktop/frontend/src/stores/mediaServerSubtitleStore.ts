import { create } from 'zustand';
import type { MediaServerSubtitleUploadPayload } from '../types/mediaServer';

interface UploadedSubtitle {
  serverId: string;
  itemId: string;
  language: string;
  uploadedAt: number;
}

const MAX_RECENT_UPLOADS = 1000;
const INDEXING_GRACE_MS = 60_000;

// Keep acknowledgements separate from media streams. Only the server can
// supply an external track index suitable for a subsequent overwrite.
export const useMediaServerSubtitleStore = create(() => ({
  uploads: [] as UploadedSubtitle[],
}));

export function recordSubtitleUpload(
  serverId: string,
  { itemId, language }: MediaServerSubtitleUploadPayload
) {
  useMediaServerSubtitleStore.setState(({ uploads }) => ({
    uploads: [
      ...uploads.filter(
        (u) => u.serverId !== serverId || u.itemId !== itemId || u.language !== language
      ),
      { serverId, itemId, language, uploadedAt: Date.now() },
    ].slice(-MAX_RECENT_UPLOADS),
  }));
}

// Returning from the queue can reload the list before the server indexes a
// new track. An explicit refresh always asks for the server's current view.
export function uploadsBeforeAutoFetch() {
  const cutoff = Date.now() - INDEXING_GRACE_MS;
  return useMediaServerSubtitleStore.getState().uploads.filter((u) => u.uploadedAt <= cutoff);
}

// Match by object identity to preserve uploads made during the request.
export function reconcileSubtitleUploads(
  beforeFetch: UploadedSubtitle[],
  serverIds: Set<string>,
  itemIds: Set<string>
) {
  const stale = new Set(
    beforeFetch.filter((u) => serverIds.has(u.serverId) && itemIds.has(u.itemId))
  );
  if (stale.size) {
    useMediaServerSubtitleStore.setState(({ uploads }) => ({
      uploads: uploads.filter((u) => !stale.has(u)),
    }));
  }
}
