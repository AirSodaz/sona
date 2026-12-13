import type { TranslationSelection } from '../types/llmTask';

// The recording, not the active tab, owns the native translation policy and language pair.
interface RecordingTranslationControl {
  readonly translation: TranslationSelection;
  updateTranslation: (change: Partial<TranslationSelection>) => void;
}
const controls = new Map<string, RecordingTranslationControl>();

export function registerRecordingTranslation(id: string, control: RecordingTranslationControl) {
  controls.set(id, control);
  return () => {
    if (controls.get(id) === control) controls.delete(id);
  };
}

export function recordingTranslation(id?: string | null) {
  return id ? controls.get(id) : undefined;
}
