export const REQUEST_BATCH_IMPORT_PICKER_EVENT = 'sona:request-batch-import-picker';

/**
 * Asks the mounted BatchImport panel to open the native media file picker.
 */
export function requestBatchImportPicker(): void {
  if (typeof window === 'undefined') {
    return;
  }
  window.dispatchEvent(new CustomEvent(REQUEST_BATCH_IMPORT_PICKER_EVENT));
}
