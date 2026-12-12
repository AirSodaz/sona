import { modelService } from './services/modelService';
import { transcriptionService } from './services/transcriptionService';
import { voiceTypingService } from './services/voiceTypingService';
import { useBatchQueueStore } from './stores/batchQueueStore';
import { useDialogStore } from './stores/dialogStore';
import { useOnboardingStore } from './stores/onboardingStore';
import { useTranscriptPlaybackStore } from './stores/transcriptPlaybackStore';
import { useTranscriptRuntimeStore } from './stores/transcriptRuntimeStore';
import { useTranscriptSessionStore } from './stores/transcriptSessionStore';
import { useTranscriptSidecarStore } from './stores/transcriptSidecarStore';

declare global {
  interface Window {
    useTranscriptSessionStore?: typeof useTranscriptSessionStore;
    useTranscriptPlaybackStore?: typeof useTranscriptPlaybackStore;
    useTranscriptRuntimeStore?: typeof useTranscriptRuntimeStore;
    useTranscriptSidecarStore?: typeof useTranscriptSidecarStore;
    useBatchQueueStore?: typeof useBatchQueueStore;
    useDialogStore?: typeof useDialogStore;
    useOnboardingStore?: typeof useOnboardingStore;
    transcriptionService?: typeof transcriptionService;
    modelService?: typeof modelService;
    voiceTypingService?: typeof voiceTypingService;
  }
}

// Expose stores and services for E2E testing
if (import.meta.env.DEV) {
  window.useTranscriptSessionStore = useTranscriptSessionStore;
  window.useTranscriptPlaybackStore = useTranscriptPlaybackStore;
  window.useTranscriptRuntimeStore = useTranscriptRuntimeStore;
  window.useTranscriptSidecarStore = useTranscriptSidecarStore;
  window.useBatchQueueStore = useBatchQueueStore;
  window.useDialogStore = useDialogStore;
  window.useOnboardingStore = useOnboardingStore;
  window.transcriptionService = transcriptionService;
  window.modelService = modelService;
  window.voiceTypingService = voiceTypingService;
}
