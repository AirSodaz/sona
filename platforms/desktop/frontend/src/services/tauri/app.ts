import type {
  DeviceConfig_Deserialize,
  DeviceConfig_Serialize,
  DeviceConfigPatch_Deserialize,
  PortableConfig_Deserialize,
  PortableConfig_Serialize,
  PortableConfigPatch_Deserialize,
} from '../../bindings';
import type { AppConfig, AppLogLevel, ResolvedAppTheme } from '../../types/config';
import type { DiagnosticsCoreFactsSnapshot, DiagnosticsCoreInput } from '../../types/diagnostics';
import { flattenAppConfig } from '../../types/llm';
import type {
  ActiveDownloadSnapshot,
  ModelCatalogSelectedIds as UiModelCatalogSelectedIds,
  ModelCatalogSnapshot as UiModelCatalogSnapshot,
} from '../../types/modelCatalog';
import type { ProjectRecord } from '../../types/project';
import type {
  AsrRuntimeMetricsSnapshot,
  ModelMemorySnapshot,
  RuntimeEnvironmentStatus,
  RuntimePathStatus,
} from '../../types/runtime';
import { TauriCommand } from './commands';
import type { TauriCommandArgs, TauriCommandResult } from './contracts';
import {
  buildDiagnosticsTransportInput,
  normalizeDiagnosticsSnapshot,
} from './diagnosticsOperations';
import { invokeTauri } from './invoke';
import {
  normalizeModelCatalogSelectedIds,
  normalizeModelCatalogSnapshot,
} from './modelCatalogNormalizers';

export type DownloadFileRequest = TauriCommandArgs<typeof TauriCommand.app.downloadFile>;

export type DownloadPresetModelRequest = TauriCommandArgs<
  typeof TauriCommand.app.downloadPresetModel
>;

export type ExtractTarBz2Request = TauriCommandArgs<typeof TauriCommand.app.extractTarBz2>;

export type UpdateTrayMenuRequest = TauriCommandArgs<typeof TauriCommand.app.updateTrayMenu>;

export type ModelSelectionPaths = TauriCommandArgs<
  typeof TauriCommand.app.resolveModelCatalogSelectedIds
>['paths'];

export type ModelCatalogSelectedIds = UiModelCatalogSelectedIds;

export type AppConfigMigrationResult = TauriCommandResult<typeof TauriCommand.app.migrateAppConfig>;

export { normalizeModelCatalogSelectedIds, normalizeModelCatalogSnapshot };

export async function extractTarBz2(request: ExtractTarBz2Request): Promise<void> {
  await invokeTauri(TauriCommand.app.extractTarBz2, request);
}

export async function downloadFile(request: DownloadFileRequest): Promise<void> {
  await invokeTauri(TauriCommand.app.downloadFile, request);
}

export async function downloadPresetModel(request: DownloadPresetModelRequest): Promise<string> {
  return await invokeTauri(TauriCommand.app.downloadPresetModel, request);
}

export async function deletePresetModel(modelId: string): Promise<void> {
  await invokeTauri(TauriCommand.app.deletePresetModel, { modelId });
}

export async function checkInterruptedDownload(
  modelId: string
): Promise<import('../../bindings').InterruptedDownloadInfo | null> {
  return await invokeTauri(TauriCommand.app.checkInterruptedDownload, { modelId });
}

export async function cleanInterruptedDownload(modelId: string): Promise<boolean> {
  return await invokeTauri(TauriCommand.app.cleanInterruptedDownload, { modelId });
}

export async function cancelDownload(id: string): Promise<boolean> {
  try {
    return await invokeTauri(TauriCommand.app.cancelDownload, { id });
  } catch {
    return false;
  }
}

export async function listActiveDownloads(): Promise<ActiveDownloadSnapshot[]> {
  try {
    const result = await invokeTauri(TauriCommand.app.listActiveDownloads);
    return Array.isArray(result) ? result : [];
  } catch {
    return [];
  }
}

export async function openLogFolder(): Promise<void> {
  await invokeTauri(TauriCommand.app.openLogFolder);
}

export async function openThirdPartyNotices(): Promise<void> {
  await invokeTauri(TauriCommand.app.openThirdPartyNotices);
}

export async function getModelCatalogSnapshot(): Promise<UiModelCatalogSnapshot> {
  const snapshot = await invokeTauri(TauriCommand.app.getModelCatalogSnapshot);
  return normalizeModelCatalogSnapshot(snapshot);
}

export async function resolveModelCatalogSelectedIds(
  paths: ModelSelectionPaths
): Promise<ModelCatalogSelectedIds> {
  const selectedIds = await invokeTauri(TauriCommand.app.resolveModelCatalogSelectedIds, { paths });
  return normalizeModelCatalogSelectedIds(selectedIds);
}

export async function getDiagnosticsCoreSnapshot(
  input: DiagnosticsCoreInput
): Promise<DiagnosticsCoreFactsSnapshot> {
  const snapshot = await invokeTauri(TauriCommand.app.getDiagnosticsCoreSnapshot, {
    input: buildDiagnosticsTransportInput(input),
  });
  return normalizeDiagnosticsSnapshot(snapshot);
}

export async function loadAppConfig(): Promise<AppConfig | null> {
  const config = await invokeTauri(TauriCommand.app.loadAppConfig);
  return config ? flattenAppConfig(config) : null;
}

export async function saveAppConfig(config: AppConfig): Promise<void> {
  await invokeTauri(TauriCommand.app.saveAppConfig, { config });
}

export async function loadPortableConfig(): Promise<PortableConfig_Serialize> {
  return invokeTauri(TauriCommand.app.loadPortableConfig);
}

export async function savePortableConfig(
  config: PortableConfig_Deserialize
): Promise<PortableConfig_Serialize> {
  return invokeTauri(TauriCommand.app.savePortableConfig, { config });
}

export async function patchPortableConfig(
  patch: PortableConfigPatch_Deserialize
): Promise<PortableConfig_Serialize> {
  return invokeTauri(TauriCommand.app.patchPortableConfig, { patch });
}

export async function loadDeviceConfig(): Promise<DeviceConfig_Serialize> {
  return invokeTauri(TauriCommand.app.loadDeviceConfig);
}

export async function saveDeviceConfig(
  config: DeviceConfig_Deserialize
): Promise<DeviceConfig_Serialize> {
  return invokeTauri(TauriCommand.app.saveDeviceConfig, { config });
}

export async function patchDeviceConfig(
  patch: DeviceConfigPatch_Deserialize
): Promise<DeviceConfig_Serialize> {
  return invokeTauri(TauriCommand.app.patchDeviceConfig, { patch });
}

export async function getAppSetting<T = unknown>(key: string): Promise<T | null> {
  return invokeTauri(TauriCommand.app.getAppSetting, { key }) as Promise<T | null>;
}

export async function setAppSetting(key: string, value: unknown): Promise<void> {
  await invokeTauri(TauriCommand.app.setAppSetting, { key, value });
}

export async function migrateAppConfig(
  savedConfig: AppConfig | null | undefined,
  defaultRuleSetName: string
): Promise<AppConfigMigrationResult> {
  const res = await invokeTauri(TauriCommand.app.migrateAppConfig, {
    savedConfig: savedConfig ?? null,
    defaultRuleSetName,
  });
  return {
    ...res,
    config: flattenAppConfig(res.config),
  };
}

export async function resolveEffectiveConfig(
  globalConfig: AppConfig,
  project: ProjectRecord | null
): Promise<AppConfig> {
  const res = await invokeTauri(TauriCommand.app.resolveEffectiveConfig, {
    globalConfig,
    project,
  });
  return flattenAppConfig(res);
}

export async function getRuntimeEnvironmentStatus(): Promise<RuntimeEnvironmentStatus> {
  return invokeTauri(TauriCommand.app.getRuntimeEnvironmentStatus);
}

export async function getAsrRuntimeMetrics(): Promise<AsrRuntimeMetricsSnapshot> {
  return invokeTauri(TauriCommand.app.getAsrRuntimeMetrics);
}

export async function getModelMemorySnapshot(): Promise<ModelMemorySnapshot> {
  return invokeTauri(TauriCommand.app.getModelMemorySnapshot);
}

export async function getPathStatuses(paths: string[]): Promise<RuntimePathStatus[]> {
  return invokeTauri(TauriCommand.app.getPathStatuses, { paths });
}

export async function hasActiveDownloads(): Promise<boolean> {
  return invokeTauri(TauriCommand.app.hasActiveDownloads);
}
export async function hasActiveApiServerJobs(): Promise<boolean> {
  try {
    const res = await invokeTauri(TauriCommand.apiServer.hasActiveJobs);
    return res?.hasActive ?? false;
  } catch {
    return false;
  }
}

export async function forceExit(): Promise<void> {
  await invokeTauri(TauriCommand.app.forceExit);
}

export async function updateTrayMenu(request: UpdateTrayMenuRequest): Promise<void> {
  await invokeTauri(TauriCommand.app.updateTrayMenu, request);
}

export async function setMinimizeToTray(enabled: boolean): Promise<void> {
  await invokeTauri(TauriCommand.app.setMinimizeToTray, { enabled });
}

export async function setAutoStart(enabled: boolean): Promise<void> {
  await invokeTauri(TauriCommand.app.setAutoStart, { enabled });
}

export async function isAutoStartEnabled(): Promise<boolean> {
  return await invokeTauri(TauriCommand.app.isAutoStartEnabled);
}

export async function setLogLevel(level: AppLogLevel): Promise<void> {
  await invokeTauri(TauriCommand.app.setLogLevel, { level });
}

/**
 * Recolors the native window frame to match the resolved application theme.
 *
 * The frame is drawn by the OS, so it cannot read our CSS custom properties;
 * this keeps it in sync with `--color-bg-secondary` as the theme changes.
 */
export async function setWindowTheme(theme: ResolvedAppTheme): Promise<void> {
  await invokeTauri(TauriCommand.app.setWindowTheme, { theme });
}

export interface TitlebarHitRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface TitlebarHitRegions {
  minimizeButton: TitlebarHitRect | null;
  maximizeButton: TitlebarHitRect | null;
  closeButton: TitlebarHitRect | null;
  captionRects: TitlebarHitRect[];
  headerHeightPx: number | null;
}

export interface SystemMenuLabels {
  restore?: string;
  maximize?: string;
  minimize?: string;
  alwaysOnTop?: string;
  close?: string;
}

/**
 * Reports the main window's physical-pixel caption and window-control button
 * rects so Windows can serve native `HTCAPTION`, `HTMINBUTTON`, `HTMAXBUTTON`,
 * and `HTCLOSE` hit-testing (including Windows 11 Snap Layouts).
 */
export async function setTitlebarHitRegions(regions: TitlebarHitRegions): Promise<void> {
  await invokeTauri(TauriCommand.app.setTitlebarHitRegions, { regions });
}

/**
 * Opens the native OS system menu for the main window at the current pointer
 * position (`x`/`y` serve as fallback coordinates on Windows; Linux pops up a
 * GTK menu at the pointer).
 */
export async function showWindowSystemMenu(
  x: number,
  y: number,
  labels?: SystemMenuLabels
): Promise<void> {
  await invokeTauri(TauriCommand.app.showWindowSystemMenu, { x, y, labels });
}
