import {
  defaultSyncCredentialScopes,
  defaultSyncScopeConfig,
  type SyncCredentialScopes,
  type SyncPresetV1,
  type SyncScopeConfig,
  type SyncStatusSnapshot,
} from '../../../types/sync';

export type SyncScopeTemplateId = 'content' | 'standard' | 'full' | 'privacy';

export type SyncModuleKey = Exclude<keyof SyncScopeConfig, 'credentials'>;
export type SyncCredentialKey = keyof SyncCredentialScopes;

export interface SyncModuleDescriptor {
  key: SyncModuleKey;
  labelKey: string;
  defaultLabel: string;
  descKey: string;
  defaultDesc: string;
}

export interface SyncCredentialDescriptor {
  key: SyncCredentialKey;
  labelKey: string;
  defaultLabel: string;
  descKey: string;
  defaultDesc: string;
  recommendedDefault: boolean;
}

export const SYNC_MODULES: readonly SyncModuleDescriptor[] = [
  {
    key: 'projectsAndHistory',
    labelKey: 'settings.sync.scope_module_projects_history',
    defaultLabel: 'Projects, history & transcripts',
    descKey: 'settings.sync.scope_module_projects_history_desc',
    defaultDesc: 'Project metadata, light transcripts, summaries, and edits (audio excluded).',
  },
  {
    key: 'vocabularies',
    labelKey: 'settings.sync.scope_module_vocabularies',
    defaultLabel: 'Vocabularies & text replacements',
    descKey: 'settings.sync.scope_module_vocabularies_desc',
    defaultDesc: 'Hotword sets, polish keyword sets, and replacement rules.',
  },
  {
    key: 'templatesAndPrompts',
    labelKey: 'settings.sync.scope_module_templates',
    defaultLabel: 'Summary & polish templates',
    descKey: 'settings.sync.scope_module_templates_desc',
    defaultDesc: 'Custom AI summary templates and polish preset prompts.',
  },
  {
    key: 'speakerProfiles',
    labelKey: 'settings.sync.scope_module_speakers',
    defaultLabel: 'Speaker profiles',
    descKey: 'settings.sync.scope_module_speakers_desc',
    defaultDesc: 'Speaker profile names, notes, and metadata (voice audio samples excluded).',
  },
  {
    key: 'generalSettings',
    labelKey: 'settings.sync.scope_module_general',
    defaultLabel: 'App preferences',
    descKey: 'settings.sync.scope_module_general_desc',
    defaultDesc: 'Theme, language, fonts, and cross-device preferences.',
  },
  {
    key: 'aiAndAsrConfigs',
    labelKey: 'settings.sync.scope_module_ai_asr',
    defaultLabel: 'AI & transcription model configs',
    descKey: 'settings.sync.scope_module_ai_asr_desc',
    defaultDesc: 'LLM providers, model endpoints, and ASR selections (API keys controlled below).',
  },
  {
    key: 'automationRules',
    labelKey: 'settings.sync.scope_module_automation',
    defaultLabel: 'Automation rules',
    descKey: 'settings.sync.scope_module_automation_desc',
    defaultDesc: 'Automation rules & workflows (local watched folder paths stay device-local).',
  },
  {
    key: 'mediaServers',
    labelKey: 'settings.sync.scope_module_media_servers',
    defaultLabel: 'Emby / Jellyfin servers',
    descKey: 'settings.sync.scope_module_media_servers_desc',
    defaultDesc: 'Connected media server hosts and active server selection.',
  },
];

export const SYNC_CREDENTIAL_SCOPES: readonly SyncCredentialDescriptor[] = [
  {
    key: 'llmProviders',
    labelKey: 'settings.sync.cred_llm_providers',
    defaultLabel: 'AI / LLM API keys',
    descKey: 'settings.sync.cred_llm_providers_desc',
    defaultDesc: 'OpenAI, Anthropic, DeepSeek, Gemini, and custom model API keys.',
    recommendedDefault: true,
  },
  {
    key: 'asrProviders',
    labelKey: 'settings.sync.cred_asr_providers',
    defaultLabel: 'Cloud ASR API keys',
    descKey: 'settings.sync.cred_asr_providers_desc',
    defaultDesc: 'Online/batch/streaming transcription credentials (Groq, Volcengine, etc.).',
    recommendedDefault: true,
  },
  {
    key: 'mediaServers',
    labelKey: 'settings.sync.cred_media_servers',
    defaultLabel: 'Emby / Jellyfin tokens',
    descKey: 'settings.sync.cred_media_servers_desc',
    defaultDesc: 'Media server access tokens and API keys (optional).',
    recommendedDefault: false,
  },
  {
    key: 'httpApiServer',
    labelKey: 'settings.sync.cred_http_api_server',
    defaultLabel: 'HTTP API server key',
    descKey: 'settings.sync.cred_http_api_server_desc',
    defaultDesc: 'Local REST API bearer key if you share automation clients.',
    recommendedDefault: false,
  },
];

export function scopeFromTemplate(template: SyncScopeTemplateId): SyncScopeConfig {
  if (template === 'privacy') {
    return {
      ...defaultSyncScopeConfig('standard'),
      credentials: defaultSyncCredentialScopes('content'),
    };
  }
  return defaultSyncScopeConfig(template);
}

export type PartialSyncScopeInput = Partial<Omit<SyncScopeConfig, 'credentials'>> & {
  credentials?: Partial<SyncCredentialScopes>;
};

export function normalizeSyncScope(scope?: PartialSyncScopeInput | null): SyncScopeConfig {
  const base = defaultSyncScopeConfig('standard');
  if (!scope) {
    return base;
  }
  return {
    projectsAndHistory: scope.projectsAndHistory ?? base.projectsAndHistory,
    vocabularies: scope.vocabularies ?? base.vocabularies,
    templatesAndPrompts: scope.templatesAndPrompts ?? base.templatesAndPrompts,
    speakerProfiles: scope.speakerProfiles ?? base.speakerProfiles,
    generalSettings: scope.generalSettings ?? base.generalSettings,
    aiAndAsrConfigs: scope.aiAndAsrConfigs ?? base.aiAndAsrConfigs,
    syncActiveEngineSelections:
      scope.syncActiveEngineSelections ?? base.syncActiveEngineSelections ?? false,
    automationRules: scope.automationRules ?? base.automationRules,
    mediaServers: scope.mediaServers ?? base.mediaServers,
    credentials: {
      llmProviders: scope.credentials?.llmProviders ?? base.credentials.llmProviders,
      asrProviders: scope.credentials?.asrProviders ?? base.credentials.asrProviders,
      mediaServers: scope.credentials?.mediaServers ?? base.credentials.mediaServers,
      httpApiServer: scope.credentials?.httpApiServer ?? base.credentials.httpApiServer,
    },
  };
}

export function resolveScopeFromStatus(status: SyncStatusSnapshot): SyncScopeConfig {
  if (status.scope) {
    return normalizeSyncScope(status.scope);
  }
  return defaultSyncScopeConfig((status.preset as SyncPresetV1 | null) ?? 'standard');
}

export function isSyncScopeEqual(a: SyncScopeConfig, b: SyncScopeConfig): boolean {
  return (
    a.projectsAndHistory === b.projectsAndHistory &&
    a.vocabularies === b.vocabularies &&
    a.templatesAndPrompts === b.templatesAndPrompts &&
    a.speakerProfiles === b.speakerProfiles &&
    a.generalSettings === b.generalSettings &&
    a.aiAndAsrConfigs === b.aiAndAsrConfigs &&
    Boolean(a.syncActiveEngineSelections) === Boolean(b.syncActiveEngineSelections) &&
    a.automationRules === b.automationRules &&
    a.mediaServers === b.mediaServers &&
    a.credentials.llmProviders === b.credentials.llmProviders &&
    a.credentials.asrProviders === b.credentials.asrProviders &&
    a.credentials.mediaServers === b.credentials.mediaServers &&
    a.credentials.httpApiServer === b.credentials.httpApiServer
  );
}

export function matchedScopeTemplate(scope: SyncScopeConfig): SyncScopeTemplateId | 'custom' {
  for (const id of ['content', 'standard', 'full', 'privacy'] as const) {
    if (isSyncScopeEqual(scope, scopeFromTemplate(id))) {
      return id;
    }
  }
  return 'custom';
}
