/**
 * @file transcriptSessionStore.ts
 * Active-session selector projection facade for standard UI components.
 *
 * Store boundary architecture:
 * - Projects the active session slice from `useTranscriptStore` with stable selectors.
 * - Exposes active session actions (`sessionActions`) bound to the active session.
 * - UI components should prefer this store over subscribing to multi-session state directly.
 */
import { useBoundSessionId } from '../contexts/TranscriptSessionContext';
import {
  DEFAULT_SESSION_DATA,
  type SessionData,
  type TranscriptStore,
  useTranscriptStore,
} from './transcriptStore';

export type SessionStoreActions = Pick<
  TranscriptStore,
  | 'setSourceHistoryId'
  | 'setTitle'
  | 'setIcon'
  | 'setSegments'
  | 'addSegment'
  | 'upsertSegment'
  | 'updateSegment'
  | 'patchSegmentTranslation'
  | 'patchSegmentTranslations'
  | 'deleteSegment'
  | 'mergeSegments'
  | 'splitTranscriptSegment'
  | 'finalizeLastSegment'
  | 'applyTranscriptUpdate'
  | 'upsertTranscriptSegmentAndSetActive'
  | 'setEditingSegmentId'
  | 'addAligningSegmentId'
  | 'removeAligningSegmentId'
  | 'openSession'
  | 'loadTranscriptSession'
  | 'clearActiveTranscriptSession'
  | 'clearTranscriptSegments'
  | 'syncSavedRecordingMeta'
  | 'clearSegments'
>;

export type SessionStoreState = SessionData & SessionStoreActions;

function createSessionActionsForSession(sessionId: string): SessionStoreActions {
  return {
    setSourceHistoryId: (id) =>
      useTranscriptStore.getState().setSourceHistoryIdForSession(sessionId, id),
    setTitle: (title) => useTranscriptStore.getState().setTitleForSession(sessionId, title),
    setIcon: (icon) => useTranscriptStore.getState().setIconForSession(sessionId, icon),
    setSegments: (segments) =>
      useTranscriptStore.getState().setSegmentsForSession(sessionId, segments),
    addSegment: (segment) => useTranscriptStore.getState().addSegmentForSession(sessionId, segment),
    upsertSegment: (segment) =>
      useTranscriptStore.getState().upsertSegmentForSession(sessionId, segment),
    updateSegment: (id, updates) =>
      useTranscriptStore.getState().updateSegmentForSession(sessionId, id, updates),
    patchSegmentTranslation: (id, translation) =>
      useTranscriptStore.getState().patchSegmentTranslationForSession(sessionId, id, translation),
    patchSegmentTranslations: (updates) =>
      useTranscriptStore.getState().patchSegmentTranslationsForSession(sessionId, updates),
    deleteSegment: (id) => useTranscriptStore.getState().deleteSegmentForSession(sessionId, id),
    mergeSegments: (id1, id2, textOverrides) =>
      useTranscriptStore.getState().mergeSegmentsForSession(sessionId, id1, id2, textOverrides),
    splitTranscriptSegment: (id, leftText, rightText, leftTranslation, rightTranslation) =>
      useTranscriptStore
        .getState()
        .splitTranscriptSegmentForSession(
          sessionId,
          id,
          leftText,
          rightText,
          leftTranslation,
          rightTranslation
        ),
    finalizeLastSegment: () =>
      useTranscriptStore.getState().finalizeLastSegmentForSession(sessionId),
    applyTranscriptUpdate: (update, activeSegmentId) =>
      useTranscriptStore
        .getState()
        .applyTranscriptUpdateToSession(sessionId, update, activeSegmentId),
    upsertTranscriptSegmentAndSetActive: (segment) =>
      useTranscriptStore
        .getState()
        .upsertTranscriptSegmentAndSetActiveForSession(sessionId, segment),
    setEditingSegmentId: (id) =>
      useTranscriptStore.getState().setEditingSegmentIdForSession(sessionId, id),
    addAligningSegmentId: (id) =>
      useTranscriptStore.getState().addAligningSegmentIdForSession(sessionId, id),
    removeAligningSegmentId: (id) =>
      useTranscriptStore.getState().removeAligningSegmentIdForSession(sessionId, id),
    openSession: (args) => useTranscriptStore.getState().openSession(args),
    loadTranscriptSession: (segments, sourceHistoryId, title, icon) =>
      useTranscriptStore.getState().loadTranscriptSession(segments, sourceHistoryId, title, icon),
    clearActiveTranscriptSession: (options) =>
      useTranscriptStore.getState().clearTranscriptSession(sessionId, options),
    clearTranscriptSegments: () => useTranscriptStore.getState().clearTranscriptSession(sessionId),
    syncSavedRecordingMeta: (title, historyId, icon, audioUrl) =>
      useTranscriptStore
        .getState()
        .syncSavedRecordingMeta(title, historyId, icon, audioUrl, sessionId),
    clearSegments: () => useTranscriptStore.getState().clearTranscriptSession(sessionId),
  };
}

const sessionActionsById = new Map<string, SessionStoreActions>();

export function getSessionActionsFor(sessionId: string): SessionStoreActions {
  let cached = sessionActionsById.get(sessionId);
  if (!cached) {
    cached = createSessionActionsForSession(sessionId);
    sessionActionsById.set(sessionId, cached);
  }
  return cached;
}

export const sessionActions: SessionStoreActions = {
  setSourceHistoryId: (id) => useTranscriptStore.getState().setSourceHistoryId(id),
  setTitle: (title) => useTranscriptStore.getState().setTitle(title),
  setIcon: (icon) => useTranscriptStore.getState().setIcon(icon),
  setSegments: (segments) => useTranscriptStore.getState().setSegments(segments),
  addSegment: (segment) => useTranscriptStore.getState().addSegment(segment),
  upsertSegment: (segment) => useTranscriptStore.getState().upsertSegment(segment),
  updateSegment: (id, updates) => useTranscriptStore.getState().updateSegment(id, updates),
  patchSegmentTranslation: (id, translation) =>
    useTranscriptStore.getState().patchSegmentTranslation(id, translation),
  patchSegmentTranslations: (updates) =>
    useTranscriptStore.getState().patchSegmentTranslations(updates),
  deleteSegment: (id) => useTranscriptStore.getState().deleteSegment(id),
  mergeSegments: (id1, id2, textOverrides) =>
    useTranscriptStore.getState().mergeSegments(id1, id2, textOverrides),
  splitTranscriptSegment: (id, leftText, rightText, leftTranslation, rightTranslation) =>
    useTranscriptStore
      .getState()
      .splitTranscriptSegment(id, leftText, rightText, leftTranslation, rightTranslation),
  finalizeLastSegment: () => useTranscriptStore.getState().finalizeLastSegment(),
  applyTranscriptUpdate: (update, activeSegmentId) =>
    useTranscriptStore.getState().applyTranscriptUpdate(update, activeSegmentId),
  upsertTranscriptSegmentAndSetActive: (segment) =>
    useTranscriptStore.getState().upsertTranscriptSegmentAndSetActive(segment),
  setEditingSegmentId: (id) => useTranscriptStore.getState().setEditingSegmentId(id),
  addAligningSegmentId: (id) => useTranscriptStore.getState().addAligningSegmentId(id),
  removeAligningSegmentId: (id) => useTranscriptStore.getState().removeAligningSegmentId(id),
  openSession: (args) => useTranscriptStore.getState().openSession(args),
  loadTranscriptSession: (segments, sourceHistoryId, title, icon) =>
    useTranscriptStore.getState().loadTranscriptSession(segments, sourceHistoryId, title, icon),
  clearActiveTranscriptSession: (options) =>
    useTranscriptStore.getState().clearActiveTranscriptSession(options),
  clearTranscriptSegments: () => useTranscriptStore.getState().clearTranscriptSegments(),
  syncSavedRecordingMeta: (title, historyId, icon, audioUrl, originSessionId) =>
    useTranscriptStore
      .getState()
      .syncSavedRecordingMeta(title, historyId, icon, audioUrl, originSessionId),
  clearSegments: () => useTranscriptStore.getState().clearSegments(),
};

export const {
  setSourceHistoryId,
  setTitle,
  setIcon,
  setSegments,
  addSegment,
  upsertSegment,
  updateSegment,
  patchSegmentTranslation,
  patchSegmentTranslations,
  deleteSegment,
  mergeSegments,
  splitTranscriptSegment,
  finalizeLastSegment,
  applyTranscriptUpdate,
  upsertTranscriptSegmentAndSetActive,
  setEditingSegmentId,
  addAligningSegmentId,
  removeAligningSegmentId,
  openSession,
  loadTranscriptSession,
  clearActiveTranscriptSession,
  clearTranscriptSegments,
  syncSavedRecordingMeta,
  clearSegments,
} = sessionActions;

export {
  clearSegments as clearTranscriptSegmentsLegacy,
  deleteSegment as deleteTranscriptSegment,
  finalizeLastSegment as finalizeLastTranscriptSegment,
  mergeSegments as mergeTranscriptSegments,
  openSession as openTranscriptSession,
  setSegments as setTranscriptSegments,
  updateSegment as updateTranscriptSegment,
};

const SESSION_CONTENT_KEYS: (keyof SessionData)[] = [
  'segments',
  'sourceHistoryId',
  'title',
  'icon',
  'projectId',
  'pipelineSnapshot',
  'editingSegmentId',
  'aligningSegmentIds',
];

export function hasSessionContentChanged(a: SessionData, b: SessionData): boolean {
  if (a === b) return false;
  for (let i = 0; i < SESSION_CONTENT_KEYS.length; i++) {
    const key = SESSION_CONTENT_KEYS[i];
    if (a[key] !== b[key]) {
      return true;
    }
  }
  return false;
}

const sessionCacheBySessionId = new Map<
  string,
  {
    session: SessionData;
    state: SessionStoreState;
  }
>();

export function evictSessionStoreCache(sessionId: string): void {
  sessionCacheBySessionId.delete(sessionId);
  if (sessionId !== 'default') {
    sessionActionsById.delete(sessionId);
  }
}

export function resetSessionStoreCache(): void {
  sessionCacheBySessionId.clear();
  sessionActionsById.clear();
}

useTranscriptStore.subscribe((state, prevState) => {
  if (state.sessions === prevState.sessions) return;
  for (const cachedId of sessionCacheBySessionId.keys()) {
    if (cachedId !== 'default' && !(cachedId in state.sessions)) {
      evictSessionStoreCache(cachedId);
    }
  }
  for (const cachedId of sessionActionsById.keys()) {
    if (cachedId !== 'default' && !(cachedId in state.sessions)) {
      sessionActionsById.delete(cachedId);
    }
  }
});

export function getBoundSessionState(sessionId: string): SessionData {
  return useTranscriptStore.getState().sessions[sessionId] || DEFAULT_SESSION_DATA;
}

export function getBoundSessionSegments(sessionId: string): SessionData['segments'] {
  return getBoundSessionState(sessionId).segments;
}

export function getSessionStoreState(
  state: TranscriptStore,
  sessionId = state.activeSessionId
): SessionStoreState {
  const targetSession = state.sessions[sessionId] || DEFAULT_SESSION_DATA;
  const cached = sessionCacheBySessionId.get(sessionId);
  if (cached && !hasSessionContentChanged(cached.session, targetSession)) {
    return cached.state;
  }
  const actions =
    sessionId === state.activeSessionId && sessionCacheBySessionId.size === 0
      ? getSessionActionsFor(sessionId)
      : getSessionActionsFor(sessionId);
  const nextState: SessionStoreState = Object.assign(Object.create(actions), targetSession);
  sessionCacheBySessionId.set(sessionId, {
    session: targetSession,
    state: nextState,
  });
  return nextState;
}

export const transcriptSessionStore = {
  getState: (): SessionStoreState => getSessionStoreState(useTranscriptStore.getState()),
  setState: (
    updater: Partial<SessionStoreState> | ((state: SessionStoreState) => Partial<SessionStoreState>)
  ) => {
    const currentState = transcriptSessionStore.getState();
    const updates = typeof updater === 'function' ? updater(currentState) : updater;

    useTranscriptStore.setState((s) => ({
      sessions: {
        ...s.sessions,
        [s.activeSessionId]: {
          ...(s.sessions[s.activeSessionId] || DEFAULT_SESSION_DATA),
          ...updates,
        },
      },
    }));
  },
  subscribe: (listener: (state: SessionStoreState, prevState: SessionStoreState) => void) => {
    let lastSessionId = useTranscriptStore.getState().activeSessionId;
    let lastActiveSession =
      useTranscriptStore.getState().sessions[lastSessionId] || DEFAULT_SESSION_DATA;
    let lastFullState = transcriptSessionStore.getState();

    return useTranscriptStore.subscribe((state) => {
      const nextSessionId = state.activeSessionId;
      const nextActiveSession = state.sessions[nextSessionId] || DEFAULT_SESSION_DATA;

      if (
        nextSessionId !== lastSessionId ||
        hasSessionContentChanged(lastActiveSession, nextActiveSession)
      ) {
        const nextFullState = getSessionStoreState(state, nextSessionId);
        const prevFullState = lastFullState;
        lastActiveSession = nextActiveSession;
        lastSessionId = nextSessionId;
        lastFullState = nextFullState;
        listener(nextFullState, prevFullState);
      }
    });
  },
};

export const useTranscriptSessionStore = Object.assign(
  <T>(selector: (state: SessionStoreState) => T) => {
    const boundSessionId = useBoundSessionId();
    return useTranscriptStore((state) => selector(getSessionStoreState(state, boundSessionId)));
  },
  transcriptSessionStore
);
