import type { CredentialCategory, CredentialStatus } from '../bindings';
import { TauriCommand } from './tauri/commands';
import { invokeTauri } from './tauri/invoke';

export async function listCredentialStatuses(): Promise<CredentialStatus[]> {
  return invokeTauri(TauriCommand.credentials.listStatuses);
}

export async function getCredentialFields(
  category: CredentialCategory,
  targetId: string
): Promise<Partial<Record<string, string>> | null> {
  return invokeTauri(TauriCommand.credentials.getFields, { category, targetId });
}

export async function setCredentialFields(
  category: CredentialCategory,
  targetId: string,
  fields: Partial<Record<string, string>>
): Promise<CredentialStatus> {
  return invokeTauri(TauriCommand.credentials.setFields, { category, targetId, fields });
}

export async function deleteCredential(entityId: string): Promise<void> {
  await invokeTauri(TauriCommand.credentials.delete, { entityId });
}

export async function resetLocalCredentials(): Promise<number> {
  return invokeTauri(TauriCommand.credentials.reset);
}

/**
 * Mirrors `core::config::credentials::is_credential_field_key` so frontend secret extraction
 * classifies the exact same keys as Rust Core.
 */
export function isCredentialFieldKey(key: string): boolean {
  const normalized = key.replace(/[^a-zA-Z0-9]/g, '').toLowerCase();
  if (
    normalized === 'tokenlimitkey' ||
    normalized === 'tokenlimit' ||
    normalized.endsWith('tokens')
  ) {
    return false;
  }
  return (
    normalized.includes('apikey') ||
    normalized.includes('accesskey') ||
    normalized.includes('appkey') ||
    normalized.includes('privatekey') ||
    normalized.includes('token') ||
    normalized.includes('secret') ||
    normalized.includes('password') ||
    normalized.includes('credential')
  );
}

const CREDENTIAL_ID_MAP_KEYS = new Set(['providers', 'customProviders', 'models', 'online']);

function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return (
    value !== null &&
    typeof value === 'object' &&
    !Array.isArray(value) &&
    Object.getPrototypeOf(value) === Object.prototype
  );
}

function stripSecretsRecursively(value: unknown, rootIsIdMap = false): unknown {
  if (Array.isArray(value)) {
    return value.map((item) => stripSecretsRecursively(item, false));
  }
  if (isPlainRecord(value)) {
    const clean: Record<string, unknown> = {};
    for (const [key, val] of Object.entries(value)) {
      if (val === undefined) {
        continue;
      }
      if (!rootIsIdMap && (key === 'networkProxy' || key === 'network_proxy')) {
        clean[key] = val;
        continue;
      }
      if (!rootIsIdMap && key === 'asr' && isPlainRecord(val)) {
        const cleanAsr: Record<string, unknown> = {};
        for (const [asrKey, asrVal] of Object.entries(val)) {
          if (asrVal === undefined) {
            continue;
          }
          if (asrKey === 'providers' && isPlainRecord(asrVal)) {
            const cleanProviders: Record<string, unknown> = {};
            for (const [provKey, provVal] of Object.entries(asrVal)) {
              if (provVal === undefined) {
                continue;
              }
              cleanProviders[provKey] = stripSecretsRecursively(provVal, provKey === 'online');
            }
            cleanAsr.providers = cleanProviders;
          } else {
            cleanAsr[asrKey] = stripSecretsRecursively(asrVal, false);
          }
        }
        clean[key] = cleanAsr;
        continue;
      }
      if (!rootIsIdMap && CREDENTIAL_ID_MAP_KEYS.has(key) && isPlainRecord(val)) {
        clean[key] = stripSecretsRecursively(val, true);
        continue;
      }
      if (!rootIsIdMap && isCredentialFieldKey(key)) {
        continue;
      }
      clean[key] = stripSecretsRecursively(val, false);
    }
    return clean;
  }
  return value;
}

export function stripSecretsFromConfigValue<T>(value: T, rootIsIdMap = false): T {
  return stripSecretsRecursively(value, rootIsIdMap) as T;
}

/**
 * Mirrors `CredentialCategory::entity_id` in Rust Core (`<category>::<targetId>`).
 */
export function buildCredentialEntityId(category: CredentialCategory, targetId: string): string {
  return `${category}::${targetId}`;
}
