import type { TextReplacementRule, TextReplacementRuleSet } from '../types/config';

/** Compile once per job. Expand time-dependent macros when applying a rule. */
export function compileTextReplacements(sets: TextReplacementRuleSet[] = []) {
  const rules = sets
    .filter((set) => set.enabled)
    .flatMap((set) =>
      set.rules.filter((rule) => rule.from).map((rule) => ({ ...rule, ignoreCase: set.ignoreCase }))
    )
    .sort((a, b) => b.from.length - a.from.length)
    .map((rule) => {
      const escapedFrom = rule.from.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
      const flags = rule.ignoreCase ? 'gi' : 'g';
      const regex = new RegExp(escapedFrom, flags);
      const target = rule.to || '';
      return { regex, target, dynamic: target.includes('{') };
    });

  return (text: string): string => {
    if (!text) return text;
    let result = text;
    for (const { regex, target, dynamic } of rules) {
      result = result.replace(regex, dynamic ? expandTextMacros(target) : target);
    }
    return result;
  };
}

export function applyTextReplacements(
  text: string,
  sets: TextReplacementRuleSet[] | undefined
): string {
  return compileTextReplacements(sets)(text);
}

/**
 * Expands dynamic macro placeholders like {date}, {today}, {time}, {datetime}, {year}.
 */
export function expandTextMacros(text: string, now: Date = new Date()): string {
  if (!text?.includes('{')) {
    return text;
  }

  const pad = (n: number) => n.toString().padStart(2, '0');
  const year = now.getFullYear().toString();
  const month = pad(now.getMonth() + 1);
  const day = pad(now.getDate());
  const hours = pad(now.getHours());
  const minutes = pad(now.getMinutes());
  const seconds = pad(now.getSeconds());

  const dateStr = `${year}-${month}-${day}`;
  const timeStr = `${hours}:${minutes}:${seconds}`;
  const dateTimeStr = `${dateStr} ${timeStr}`;

  return text
    .replace(/\{(?:date|today)\}/gi, dateStr)
    .replace(/\{time\}/gi, timeStr)
    .replace(/\{datetime\}/gi, dateTimeStr)
    .replace(/\{year\}/gi, year)
    .replace(/\{month\}/gi, month)
    .replace(/\{day\}/gi, day);
}

/**
 * Extracts replacement rules from custom terms formatted as "from => to" or "from -> to".
 */
export function extractReplacementsFromTerms(terms: string[] = []): TextReplacementRule[] {
  const rules: TextReplacementRule[] = [];
  for (const term of terms) {
    const trimmed = term.trim();
    if (!trimmed) continue;
    let from = '';
    let to = '';
    if (trimmed.includes('=>')) {
      const parts = trimmed.split('=>');
      from = parts[0]?.trim() || '';
      to = parts[1]?.trim() || '';
    } else if (trimmed.includes('->')) {
      const parts = trimmed.split('->');
      from = parts[0]?.trim() || '';
      to = parts[1]?.trim() || '';
    }
    if (from && to) {
      rules.push({ id: `term_${from}_${to}`, from, to });
    }
  }
  return rules;
}
