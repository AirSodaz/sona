export type SettingsTab =
  | 'general'
  | 'dashboard'
  | 'microphone'
  | 'subtitle'
  | 'models'
  | 'shortcuts'
  | 'about'
  | 'llm_service'
  | 'vocabulary'
  | 'automation'
  | 'storage'
  | 'sync'
  | 'network'
  | 'api_server'
  | 'mcp';

export type SettingsTabInput = SettingsTab | 'context' | 'voice_typing';
