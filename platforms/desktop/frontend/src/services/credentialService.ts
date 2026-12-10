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

function stripSecretsRecursively(value: unknown): unknown {
  if (Array.isArray(value)) {
    return value.map(stripSecretsRecursively);
  }
  if (
    value !== null &&
    typeof value === 'object' &&
    Object.getPrototypeOf(value) === Object.prototype
  ) {
    const clean: Record<string, unknown> = {};
    for (const [key, val] of Object.entries(value as Record<string, unknown>)) {
      if (isCredentialFieldKey(key) || val === undefined) {
        continue;
      }
      clean[key] = stripSecretsRecursively(val);
    }
    return clean;
  }
  return value;
}

export function stripSecretsFromConfigValue(value: unknown): unknown {
  if (value === null || typeof value !== 'object' || Array.isArray(value)) {
    return stripSecretsRecursively(value);
  }
  const obj = value as Record<string, unknown>;
  const clean = stripSecretsRecursively(obj) as Record<string, unknown>;
  if ('networkProxy' in obj && obj.networkProxy !== undefined) {
    clean.networkProxy = obj.networkProxy;
  }
  return clean;
}

/**
 * Mirrors `CredentialCategory::entity_id` in Rust Core (`<category>::<targetId>`).
 */
export function buildCredentialEntityId(category: CredentialCategory, targetId: string): string {
  return `${category}::${targetId}`;
}
