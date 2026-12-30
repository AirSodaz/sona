export type DashboardTranslation = (key: string, options?: Record<string, unknown>) => string;

export type DashboardGranularity = 'day' | 'week' | 'month';

export function formatDashboardNumber(value: number, locale?: string): string {
  const safe = Number.isFinite(value) ? Math.round(value) : 0;
  return new Intl.NumberFormat(locale).format(safe);
}

export function formatDashboardCompactNumber(value: number, locale?: string): string {
  const safe = Number.isFinite(value) ? Math.max(0, value) : 0;
  if (safe < 1000) {
    return formatDashboardNumber(safe, locale);
  }
  return new Intl.NumberFormat(locale, {
    notation: 'compact',
    maximumFractionDigits: safe < 10_000 ? 1 : 0,
  }).format(safe);
}

export function formatDashboardDuration(
  seconds: number,
  t: DashboardTranslation,
  options?: { compact?: boolean }
): string {
  const safeSeconds = Number.isFinite(seconds) ? Math.max(0, seconds) : 0;
  const roundedSeconds = Math.round(safeSeconds);
  if (roundedSeconds > 0 && roundedSeconds < 60) {
    return t('settings.dashboard.duration_seconds', {
      seconds: roundedSeconds,
      defaultValue: `${roundedSeconds}s`,
    });
  }

  const totalMinutes = Math.round(safeSeconds / 60);
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;

  if (options?.compact) {
    if (hours > 0 && minutes === 0) {
      return t('settings.dashboard.duration_hours_only', {
        hours,
        defaultValue: `${hours}h`,
      });
    }
    if (hours > 0) {
      return t('settings.dashboard.duration_hours', {
        hours,
        minutes,
        defaultValue: `${hours}h ${minutes}m`,
      });
    }
    return t('settings.dashboard.duration_minutes', {
      minutes: totalMinutes,
      defaultValue: `${totalMinutes}m`,
    });
  }

  if (hours > 0) {
    return t('settings.dashboard.duration_hours', {
      hours,
      minutes,
      defaultValue: `${hours}h ${minutes}m`,
    });
  }

  return t('settings.dashboard.duration_minutes', {
    minutes: totalMinutes,
    defaultValue: `${totalMinutes}m`,
  });
}

export function formatDashboardPercent(ratio: number, digits = 0): string {
  const clamped = Number.isFinite(ratio) ? Math.min(1, Math.max(0, ratio)) : 0;
  const pct = clamped * 100;
  if (digits > 0 && pct > 0 && pct < 1) {
    return `<1%`;
  }
  return `${pct.toFixed(digits)}%`;
}

export function formatDashboardDate(
  dateKey: string,
  granularity: DashboardGranularity,
  locale?: string
): string {
  if (!dateKey) {
    return '';
  }

  if (granularity === 'month') {
    const match = /^(\d{4})-(\d{2})$/.exec(dateKey);
    if (match) {
      const date = new Date(Number(match[1]), Number(match[2]) - 1, 1);
      return new Intl.DateTimeFormat(locale, {
        year: '2-digit',
        month: 'short',
      }).format(date);
    }
    return dateKey;
  }

  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(dateKey);
  if (!match) {
    return dateKey;
  }
  const date = new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]));
  return new Intl.DateTimeFormat(locale, {
    month: 'short',
    day: 'numeric',
  }).format(date);
}

export function formatDashboardFullDate(
  dateKey: string | null | undefined,
  locale?: string
): string {
  if (!dateKey) {
    return '';
  }
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(dateKey);
  if (!match) {
    return dateKey;
  }
  const date = new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]));
  return new Intl.DateTimeFormat(locale, {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
  }).format(date);
}

export function formatDashboardUpdatedTime(isoString: string, locale?: string): string {
  const date = new Date(isoString);
  if (Number.isNaN(date.getTime())) {
    return '';
  }
  return new Intl.DateTimeFormat(locale, {
    hour: '2-digit',
    minute: '2-digit',
  }).format(date);
}

function titleizeKey(raw: string): string {
  return raw
    .split(/[_-]+/)
    .filter(Boolean)
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(' ');
}

const PROVIDER_FALLBACK_LABELS: Record<string, string> = {
  open_ai: 'OpenAI',
  open_ai_responses: 'OpenAI Responses',
  azure_openai: 'Azure OpenAI',
  anthropic: 'Anthropic',
  gemini: 'Gemini',
  ollama: 'Ollama',
  deep_seek: 'DeepSeek',
  moonshot_ai: 'Moonshot AI',
  moonshot_cn: 'Moonshot CN',
  kimi: 'Kimi',
  silicon_flow: 'SiliconFlow',
  qwen: 'Qwen',
  qwen_portal: 'Qwen Portal',
  minimax_global: 'MiniMax',
  minimax_cn: 'MiniMax CN',
  openrouter: 'OpenRouter',
  lm_studio: 'LM Studio',
  groq: 'Groq',
  x_ai: 'xAI',
  mistral_ai: 'Mistral AI',
  perplexity: 'Perplexity',
  volcengine: 'Volcengine',
};

export function resolveProviderDisplayLabel(key: string, t: DashboardTranslation): string {
  const i18nKey = `settings.llm_providers.${key}`;
  const translated = t(i18nKey, { defaultValue: '' });
  if (translated && translated !== i18nKey) {
    return translated;
  }
  return PROVIDER_FALLBACK_LABELS[key] ?? titleizeKey(key);
}

const CATEGORY_DEFAULT_LABELS: Record<string, string> = {
  summary: 'Summary',
  translation: 'Translation',
  polish: 'Polish',
  title_generation: 'Title Generation',
  connection_test: 'Connection Test',
  generic: 'General',
};

export function resolveCategoryDisplayLabel(key: string, t: DashboardTranslation): string {
  const i18nKey = `settings.dashboard.category_${key}`;
  const defaultValue = CATEGORY_DEFAULT_LABELS[key] ?? titleizeKey(key);
  const translated = t(i18nKey, { defaultValue });
  if (translated && translated !== i18nKey) {
    return translated;
  }
  return defaultValue;
}
