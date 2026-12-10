import type { AppConfig } from '../types/config';
import { stripSecretsFromConfigValue } from './credentialService';
import { getAppSetting, loadAppConfig, saveAppConfig, setAppSetting } from './tauri/app';
import { emit, listen, type UnlistenFn } from './tauri/platform/events';

export const STORE_KEY_CONFIG = 'sona-config';
export const STORE_KEY_ONBOARDING = 'sona-onboarding';
export const STORE_KEY_ACTIVE_PROJECT = 'sona-active-project-id';
export const STORE_KEY_BACKUP_WEBDAV = 'sona-backup-webdav';

export const APP_SETTING_UPDATED_EVENT = 'app-setting-updated';
export const LOCAL_SETTINGS_EMITTER_ID = `desktop-ui-${Math.random().toString(36).slice(2, 10)}`;

interface SettingUpdatePayload<T = unknown> {
  key: string;
  value: T;
  sourceId?: string;
  credentialsUpdated?: boolean;
}

interface NotifyExternalUpdateOptions {
  credentialsUpdated?: boolean;
}

async function emitSettingUpdated(
  key: string,
  value: unknown,
  options?: NotifyExternalUpdateOptions
): Promise<void> {
  const sanitizedValue = key === STORE_KEY_CONFIG ? stripSecretsFromConfigValue(value) : value;
  const payload: SettingUpdatePayload = {
    key,
    value: sanitizedValue,
    sourceId: LOCAL_SETTINGS_EMITTER_ID,
  };
  if (options?.credentialsUpdated) {
    payload.credentialsUpdated = true;
  }
  await emit(APP_SETTING_UPDATED_EVENT, payload);
}

export const settingsStore = {
  async get<T>(key: string): Promise<T | null> {
    if (key === STORE_KEY_CONFIG) {
      const config = await loadAppConfig();
      return config as T | null;
    }

    return getAppSetting<T>(key);
  },

  async set(key: string, value: unknown): Promise<void> {
    if (key === STORE_KEY_CONFIG) {
      await saveAppConfig(value as AppConfig);
    } else {
      await setAppSetting(key, value);
    }

    await emitSettingUpdated(key, value);
  },

  async notifyExternalUpdate(
    key: string,
    value: unknown,
    options?: NotifyExternalUpdateOptions
  ): Promise<void> {
    await emitSettingUpdated(key, value, options);
  },

  async onKeyChange<T>(
    key: string,
    callback: (value: T | null | undefined) => void
  ): Promise<UnlistenFn> {
    return listen(APP_SETTING_UPDATED_EVENT, (event) => {
      const payload = event.payload as Partial<SettingUpdatePayload<T>>;
      if (payload.key === key) {
        callback(payload.value);
      }
    });
  },
};
