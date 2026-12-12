type UpdateBatchTranslation = (
  targetLanguage: string,
  sourceLanguage: string | undefined,
  start: boolean
) => boolean;

const activeTranscriptions = new Map<string, UpdateBatchTranslation>();

export function registerBatchTranslation(sessionId: string, update: UpdateBatchTranslation) {
  activeTranscriptions.set(sessionId, update);
  return () => {
    if (activeTranscriptions.get(sessionId) === update) activeTranscriptions.delete(sessionId);
  };
}

export function updateBatchTranslation(
  sessionId: string,
  targetLanguage: string,
  sourceLanguage: string | undefined,
  start = false
): boolean {
  return activeTranscriptions.get(sessionId)?.(targetLanguage, sourceLanguage, start) ?? false;
}
