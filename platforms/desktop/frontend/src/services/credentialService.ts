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

/**
 * Mirrors `core::config::credentials::is_credential_field_key` so frontend secret extraction
 * classifies the exact same keys as Rust Core.
 */
export function isCredentialFieldKey(key: string): boolean {
  const normalized = key.replace(/[^a-zA-Z0-9]/g, '').toLowerCase();
  return (
    normalized.includes('apikey') ||
    normalized.includes('token') ||
    normalized.includes('secret') ||
    normalized.includes('password') ||
    normalized.includes('credential')
  );
}

/**
 * Mirrors `CredentialCategory::entity_id` in Rust Core (`credential:<category>:<targetId>`).
 */
export function buildCredentialEntityId(category: CredentialCategory, targetId: string): string {
  return `credential:${category}:${targetId}`;
}
