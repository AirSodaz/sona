import type { HotwordRuleSet, TextReplacementRuleSet } from '../types/config';
import { extractReplacementsFromTerms } from './textProcessing';

export interface DictionaryTerm {
  raw: string;
  text: string; // Hotword or target word for ASR
  from?: string; // Original text to replace
  to?: string; // Replacement text
  isReplacement: boolean;
  line: number;
}

export interface DictionaryProjectSection {
  projectId?: string;
  projectName: string;
  line: number;
  terms: DictionaryTerm[];
  isDeleted?: boolean;
}

export interface ParsedDictionary {
  globalTerms: DictionaryTerm[];
  projects: DictionaryProjectSection[];
}

export interface DictionaryDiagnostic {
  line: number;
  column?: number;
  message: string;
  severity: 'error' | 'warning' | 'info';
}

export interface KnownProjectRef {
  id: string;
  name: string;
  pipeline?: {
    customTerms?: string[];
  };
}

export const VOICE_TYPING_SCOPE_ID = 'voice-typing';
export const VOICE_TYPING_SCOPE_NAME = 'Voice Typing';
export const UNIFIED_HOTWORDS_SET_ID = 'unified-hotwords';
export const UNIFIED_HOTWORDS_SET_NAME = 'Unified Hotwords';
export const UNIFIED_REPLACEMENTS_SET_ID = 'unified-replacements';
export const UNIFIED_REPLACEMENTS_SET_NAME = 'Unified Replacements';

export function isUnifiedDictionarySetId(id: string): boolean {
  return id === UNIFIED_HOTWORDS_SET_ID || id === UNIFIED_REPLACEMENTS_SET_ID;
}

export function isVoiceTypingScopeId(id?: string | null): boolean {
  if (!id) return false;
  const normalized = id.trim().toLowerCase();
  return normalized === 'voice-typing' || normalized === 'voice_typing';
}

export function isVoiceTypingScopeName(name?: string | null): boolean {
  if (!name) return false;
  const trimmed = name.trim();
  const lower = trimmed.toLowerCase();
  return (
    lower === 'voice typing' ||
    lower === 'voice-typing' ||
    lower === 'voice_typing' ||
    trimmed === '语音输入' ||
    trimmed === '语音输入法' ||
    trimmed === '語音輸入' ||
    trimmed === '音声入力' ||
    trimmed === '음성 입력' ||
    trimmed === '음성입력'
  );
}

export function isVoiceTypingScope(id?: string | null, name?: string | null): boolean {
  return isVoiceTypingScopeId(id) || isVoiceTypingScopeName(name);
}

const ARROW_REGEX = /\s*(?:=>|->)\s*/;
/**
 * Parses a YAML-like dictionary text into structured global terms and project sections.
 */
export function parseYamlDictionary(
  content: string,
  knownProjects: KnownProjectRef[] = []
): ParsedDictionary {
  const lines = content.split('\n');
  const globalTerms: DictionaryTerm[] = [];
  const projects: DictionaryProjectSection[] = [];

  let inProjectsSection = false;
  let currentProject: DictionaryProjectSection | null = null;

  for (let i = 0; i < lines.length; i++) {
    const rawLine = lines[i];
    const lineNum = i + 1;
    const trimmed = rawLine.trim();

    // Skip empty lines, comment lines, and YAML document markers
    if (!trimmed || trimmed.startsWith('#') || trimmed === '---' || trimmed === '...') {
      continue;
    }

    // Check for "projects:" root section header
    if (trimmed === 'projects:' || trimmed === 'projects') {
      inProjectsSection = true;
      currentProject = null;
      continue;
    }

    // Leaving projects block if an unindented line appears at column 0
    if (inProjectsSection && !/^\s/.test(rawLine)) {
      inProjectsSection = false;
      currentProject = null;
    }

    // Inside projects section
    if (inProjectsSection) {
      // Check if line is a project declaration: "  Project Name (id:123):" or "  Project Name:"
      // Exclude list items starting with '-' so bullet entries ending in ':' are not parsed as projects
      const projectHeaderMatch = !trimmed.startsWith('-')
        ? rawLine.match(/^(\s{1,4})(?:["']?(.*?)["']?)(?:\s*\((?:id:)?([a-zA-Z0-9_-]+)\))?\s*:\s*$/)
        : null;
      if (projectHeaderMatch) {
        const rawName = projectHeaderMatch[2]?.trim() || '';
        const explicitId = projectHeaderMatch[3]?.trim();

        let resolvedId = explicitId;
        let isDeleted = false;

        if (isVoiceTypingScopeId(explicitId)) {
          resolvedId = VOICE_TYPING_SCOPE_ID;
          isDeleted = false;
        } else if (!explicitId && isVoiceTypingScopeName(rawName)) {
          resolvedId = VOICE_TYPING_SCOPE_ID;
          isDeleted = false;
        } else if (explicitId) {
          const matched = knownProjects.find((p) => p.id === explicitId);
          if (!matched) {
            isDeleted = true;
          }
        } else if (rawName) {
          // If no explicit ID, attempt matching by name
          const matched = knownProjects.find((p) => p.name.toLowerCase() === rawName.toLowerCase());
          if (matched) {
            resolvedId = matched.id;
          }
        }

        currentProject = {
          projectId: resolvedId,
          projectName: rawName,
          line: lineNum,
          terms: [],
          isDeleted,
        };
        projects.push(currentProject);
        continue;
      }

      // Check if line is a term under current project: "    - Term"
      if (trimmed.startsWith('-')) {
        if (currentProject) {
          const term = parseTermLine(trimmed, lineNum);
          if (term) {
            currentProject.terms.push(term);
          }
        }
        continue;
      }

      currentProject = null;
      continue;
    }

    // Root / Global section item
    if (trimmed.startsWith('-')) {
      const term = parseTermLine(trimmed, lineNum);
      if (term) {
        globalTerms.push(term);
      }
    }
  }

  return { globalTerms, projects };
}

/**
 * Parses an individual list item line like "- Sona" or "- 苦伯内提斯 -> Kubernetes".
 */
function parseTermLine(trimmedLine: string, lineNum: number): DictionaryTerm | null {
  const content = trimmedLine.replace(/^-\s*/, '').trim();
  if (!content) return null;

  if (content.startsWith('"') && content.endsWith('"') && content.length >= 2) {
    try {
      const unquoted = JSON.parse(content);
      if (typeof unquoted === 'string') {
        const trimmedUnquoted = unquoted.trim();
        if (!trimmedUnquoted) return null;
        return {
          raw: trimmedLine,
          text: trimmedUnquoted,
          isReplacement: false,
          line: lineNum,
        };
      }
    } catch {
      // Fall through to arrow / plain term parsing
    }
  }

  if (ARROW_REGEX.test(content)) {
    const parts = content.split(ARROW_REGEX);
    if (parts.length !== 2) return null;
    const from = parts[0]?.trim() || '';
    const to = parts[1]?.trim() || '';
    if (!from || !to) return null;
    return {
      raw: trimmedLine,
      text: to,
      from,
      to,
      isReplacement: true,
      line: lineNum,
    };
  }

  return {
    raw: trimmedLine,
    text: content,
    isReplacement: false,
    line: lineNum,
  };
}

/**
 * Validates the dictionary YAML syntax and checks project linking integrity.
 */
export function validateYamlDictionary(
  content: string,
  knownProjects: KnownProjectRef[] = []
): DictionaryDiagnostic[] {
  const diagnostics: DictionaryDiagnostic[] = [];
  const lines = content.split('\n');

  let inProjectsSection = false;
  let currentProjectName: string | null = null;
  const seenGlobalTerms = new Set<string>();
  const seenProjectTerms = new Map<string, Set<string>>();
  const seenProjectIds = new Set<string>();

  for (let i = 0; i < lines.length; i++) {
    const rawLine = lines[i];
    const lineNum = i + 1;
    const trimmed = rawLine.trim();

    if (!trimmed || trimmed.startsWith('#')) {
      continue;
    }

    if (trimmed === 'projects:' || trimmed === 'projects') {
      inProjectsSection = true;
      currentProjectName = null;
      continue;
    }

    if (inProjectsSection) {
      // Check for project header
      const projectHeaderMatch = rawLine.match(
        /^(\s{1,4})(?:["']?(.*?)["']?)(?:\s*\((?:id:)?([a-zA-Z0-9_-]+)\))?\s*(:?)\s*$/
      );
      if (projectHeaderMatch && !trimmed.startsWith('-')) {
        const rawName = projectHeaderMatch[2]?.trim() || '';
        const explicitId = projectHeaderMatch[3]?.trim();
        const hasColon = Boolean(projectHeaderMatch[4]);

        if (!hasColon) {
          diagnostics.push({
            line: lineNum,
            message: `Project header "${rawName}" must end with a colon ':'`,
            severity: 'error',
          });
        }

        if (explicitId) {
          if (seenProjectIds.has(explicitId)) {
            diagnostics.push({
              line: lineNum,
              message: `Duplicate project ID reference "(id:${explicitId})"`,
              severity: 'warning',
            });
          }
          seenProjectIds.add(explicitId);

          if (!isVoiceTypingScopeId(explicitId)) {
            const matched = knownProjects.find((p) => p.id === explicitId);
            if (!matched) {
              // Check if there is a newly created project with the same name
              const sameNameProject = knownProjects.find(
                (p) => p.name.toLowerCase() === rawName.toLowerCase()
              );
              if (sameNameProject) {
                diagnostics.push({
                  line: lineNum,
                  message: `Project "${rawName}" (id:${explicitId}) was deleted. A new project with the same name exists (id:${sameNameProject.id}). Format or relink to update.`,
                  severity: 'warning',
                });
              } else {
                diagnostics.push({
                  line: lineNum,
                  message: `Linked project "${rawName}" (id:${explicitId}) no longer exists.`,
                  severity: 'warning',
                });
              }
            }
          }
        } else if (rawName) {
          // No explicit ID
          if (!isVoiceTypingScopeName(rawName)) {
            const matched = knownProjects.find(
              (p) => p.name.toLowerCase() === rawName.toLowerCase()
            );
            if (!matched) {
              diagnostics.push({
                line: lineNum,
                message: `Project "${rawName}" not found in projects. Link to a project by adding "(id:project_id)".`,
                severity: 'info',
              });
            }
          }
        }

        currentProjectName = rawName || explicitId || 'unknown';
        if (!seenProjectTerms.has(currentProjectName)) {
          seenProjectTerms.set(currentProjectName, new Set());
        }
        continue;
      }

      // Check item under project
      if (trimmed.startsWith('-')) {
        if (!currentProjectName) {
          diagnostics.push({
            line: lineNum,
            message: 'List item inside "projects:" must be placed under a project header.',
            severity: 'error',
          });
        }
        validateTermContent(
          trimmed,
          lineNum,
          diagnostics,
          seenProjectTerms.get(currentProjectName || '')
        );
        continue;
      }

      // Neither project header nor term
      diagnostics.push({
        line: lineNum,
        message: `Unexpected text "${trimmed}". Expected a project header or an item starting with "- ".`,
        severity: 'error',
      });
      continue;
    }

    // Global section
    if (trimmed.startsWith('-')) {
      validateTermContent(trimmed, lineNum, diagnostics, seenGlobalTerms);
      continue;
    }

    // Unexpected root line
    diagnostics.push({
      line: lineNum,
      message: `Invalid line "${trimmed}". Global terms must start with "- ", or start a "projects:" section.`,
      severity: 'error',
    });
  }

  return diagnostics;
}

function validateTermContent(
  trimmedLine: string,
  lineNum: number,
  diagnostics: DictionaryDiagnostic[],
  seenSet?: Set<string>
) {
  const content = trimmedLine.replace(/^-\s*/, '').trim();
  if (!content) {
    diagnostics.push({
      line: lineNum,
      message: 'Empty list item.',
      severity: 'warning',
    });
    return;
  }

  // Count arrows
  const arrowMatches = content.match(/=>|->/g);
  if (arrowMatches && arrowMatches.length > 1) {
    diagnostics.push({
      line: lineNum,
      message: 'Multiple replacement arrows found. Only one "->" or "=>" is allowed per line.',
      severity: 'error',
    });
    return;
  }

  if (arrowMatches && arrowMatches.length === 1) {
    const sep = arrowMatches[0];
    const parts = content.split(sep);
    const from = parts[0]?.trim();
    const to = parts[1]?.trim();
    if (!from || !to) {
      diagnostics.push({
        line: lineNum,
        message: 'Replacement rule must have both source and target (e.g. "- From -> To").',
        severity: 'error',
      });
      return;
    }
  }

  if (seenSet) {
    if (seenSet.has(content.toLowerCase())) {
      diagnostics.push({
        line: lineNum,
        message: `Duplicate entry "${content}".`,
        severity: 'info',
      });
    } else {
      seenSet.add(content.toLowerCase());
    }
  }
}

/**
 * Formats the YAML dictionary text cleanly:
 * - Normalizes indentation (2 spaces for projects, 4 spaces for items).
 * - Synchronizes project display names with known active projects.
 * - Auto-links unlinked project names to their IDs if a matching project exists.
 * - Canonicalizes arrows to "->".
 */
export function formatYamlDictionary(
  content: string,
  knownProjects: KnownProjectRef[] = []
): string {
  const parsed = parseYamlDictionary(content, knownProjects);
  const lines: string[] = [];

  // 1. Global section
  lines.push('# Global Vocabulary & Replacements');
  if (parsed.globalTerms.length === 0) {
    lines.push('# - ExampleTerm');
    lines.push('# - MisrecognizedWord -> CorrectWord');
  } else {
    for (const term of parsed.globalTerms) {
      if (term.isReplacement && term.from && term.to) {
        lines.push(`- ${term.from} -> ${term.to}`);
      } else {
        lines.push(`- ${term.text}`);
      }
    }
  }

  // 2. Projects section
  if (parsed.projects.length > 0 || knownProjects.length > 0) {
    lines.push('');
    lines.push('# Project Specific Terms & Replacements');
    lines.push('projects:');

    for (const proj of parsed.projects) {
      // Find if project is in knownProjects or is voice typing
      let displayName = proj.projectName;
      let resolvedId = proj.projectId;

      if (isVoiceTypingScopeId(resolvedId) || isVoiceTypingScopeName(displayName)) {
        resolvedId = VOICE_TYPING_SCOPE_ID;
        displayName = proj.projectName || VOICE_TYPING_SCOPE_NAME;
      } else if (resolvedId) {
        const matched = knownProjects.find((p) => p.id === resolvedId);
        if (matched) {
          displayName = matched.name; // Synchronize name in case it was renamed!
        }
      } else {
        // Try linking by name
        const matched = knownProjects.find(
          (p) => p.name.toLowerCase() === displayName.toLowerCase()
        );
        if (matched) {
          resolvedId = matched.id;
          displayName = matched.name;
        }
      }

      const idAnnotation = resolvedId ? ` (id:${resolvedId})` : '';
      lines.push(`  ${displayName}${idAnnotation}:`);

      if (proj.terms.length === 0) {
        lines.push(`    # - Term`);
      } else {
        for (const term of proj.terms) {
          if (term.isReplacement && term.from && term.to) {
            lines.push(`    - ${term.from} -> ${term.to}`);
          } else {
            lines.push(`    - ${term.text}`);
          }
        }
      }
    }
  }

  return lines.join('\n');
}

/**
 * Serializes legacy rule sets and project pipeline terms into unified YAML dictionary.
 */
export function serializeToYamlDictionary(
  hotwordSets: HotwordRuleSet[] = [],
  textReplacementSets: TextReplacementRuleSet[] = [],
  knownProjects: KnownProjectRef[] = []
): string {
  const lines: string[] = [];

  lines.push('# Global Vocabulary & Replacements');

  // Collect global hotwords
  const globalWords = new Set<string>();
  for (const set of hotwordSets) {
    for (const rule of set.rules) {
      const trimmed = rule.text.trim();
      if (trimmed) globalWords.add(trimmed);
    }
  }

  // Collect global replacements
  const globalReplacements: Array<{ from: string; to: string }> = [];
  for (const set of textReplacementSets) {
    for (const rule of set.rules) {
      const from = rule.from.trim();
      const to = rule.to.trim();
      if (from && to) {
        globalReplacements.push({ from, to });
      }
    }
  }

  for (const word of globalWords) {
    lines.push(`- ${word}`);
  }
  for (const rep of globalReplacements) {
    lines.push(`- ${rep.from} -> ${rep.to}`);
  }

  if (globalWords.size === 0 && globalReplacements.length === 0) {
    lines.push('# - Sona');
    lines.push('# - DeepSeek');
    lines.push('# - 苦伯内提斯 -> Kubernetes');
  }

  // Projects with terms
  const projectsWithTerms = knownProjects.filter(
    (p) => p.pipeline?.customTerms && p.pipeline.customTerms.length > 0
  );

  if (projectsWithTerms.length > 0) {
    lines.push('');
    lines.push('# Project Specific Terms & Replacements');
    lines.push('projects:');

    for (const p of projectsWithTerms) {
      lines.push(`  ${p.name} (id:${p.id}):`);
      for (const rawTerm of p.pipeline?.customTerms || []) {
        const trimmed = rawTerm.trim();
        if (!trimmed) continue;
        if (trimmed.includes('=>') || trimmed.includes('->')) {
          const sep = trimmed.includes('=>') ? '=>' : '->';
          const parts = trimmed.split(sep);
          const from = parts[0]?.trim();
          const to = parts[1]?.trim();
          if (from && to) {
            lines.push(`    - ${from} -> ${to}`);
          }
        } else {
          lines.push(`    - ${trimmed}`);
        }
      }
    }
  }

  return lines.join('\n');
}

/**
 * Extracts terms and replacements for a specific project from the parsed dictionary.
 */
export function getTermsForProject(
  parsed: ParsedDictionary,
  projectId: string | null | undefined,
  projectName?: string
): {
  hotwords: string[];
  replacements: Array<{ from: string; to: string }>;
} {
  const hotwords: string[] = [];
  const replacements: Array<{ from: string; to: string }> = [];

  // Add global terms
  for (const term of parsed.globalTerms) {
    if (term.isReplacement && term.from && term.to) {
      replacements.push({ from: term.from, to: term.to });
      hotwords.push(term.to); // Target word is also a hotword
    } else if (term.text) {
      hotwords.push(term.text);
    }
  }

  // Find matching project section
  if (projectId || projectName) {
    const isTargetVoiceTyping = isVoiceTypingScope(projectId, projectName);
    const projectSection = parsed.projects.find((p) => {
      if (isTargetVoiceTyping) {
        return isVoiceTypingScope(p.projectId, p.projectName);
      }
      if (projectId && p.projectId === projectId) return true;
      if (projectName && p.projectName.toLowerCase() === projectName.toLowerCase()) return true;
      return false;
    });
    if (projectSection) {
      for (const term of projectSection.terms) {
        if (term.isReplacement && term.from && term.to) {
          replacements.push({ from: term.from, to: term.to });
          hotwords.push(term.to);
        } else if (term.text) {
          hotwords.push(term.text);
        }
      }
    }
  }

  return {
    hotwords: Array.from(new Set(hotwords)),
    replacements,
  };
}

/**
 * Rebuilds the `unified-hotwords` and `unified-replacements` rule sets from `dictionaryContent`
 * while preserving custom user-defined rule sets.
 */
export function syncUnifiedSetsFromDictionary(
  dictionaryContent: string,
  hotwordSets: HotwordRuleSet[] = [],
  textReplacementSets: TextReplacementRuleSet[] = []
): {
  hotwordSets: HotwordRuleSet[];
  textReplacementSets: TextReplacementRuleSet[];
} {
  const parsed = parseYamlDictionary(dictionaryContent);
  const globalHotwords: HotwordRuleSet['rules'] = [];
  const globalReplacements: TextReplacementRuleSet['rules'] = [];
  const seenWords = new Set<string>();
  const seenReplacements = new Set<string>();

  for (const term of parsed.globalTerms) {
    if (term.isReplacement && term.from && term.to) {
      const key = `${term.from}\0${term.to}`;
      if (!seenReplacements.has(key)) {
        seenReplacements.add(key);
        globalReplacements.push({
          id: `rep_${globalReplacements.length}`,
          from: term.from,
          to: term.to,
        });
      }
    } else if (!term.isReplacement && term.text && !seenWords.has(term.text)) {
      seenWords.add(term.text);
      globalHotwords.push({
        id: `hw_${globalHotwords.length}`,
        text: term.text,
      });
    }
  }

  const existingHotwordSet = hotwordSets.find((s) => s.id === UNIFIED_HOTWORDS_SET_ID);
  const existingReplacementSet = textReplacementSets.find(
    (s) => s.id === UNIFIED_REPLACEMENTS_SET_ID
  );
  const customHotwordSets = hotwordSets.filter((s) => s.id !== UNIFIED_HOTWORDS_SET_ID);
  const customReplacementSets = textReplacementSets.filter(
    (s) => s.id !== UNIFIED_REPLACEMENTS_SET_ID
  );

  return {
    hotwordSets:
      globalHotwords.length > 0 || existingHotwordSet
        ? [
            {
              id: UNIFIED_HOTWORDS_SET_ID,
              name: existingHotwordSet?.name || UNIFIED_HOTWORDS_SET_NAME,
              enabled: existingHotwordSet?.enabled ?? true,
              rules: globalHotwords,
            },
            ...customHotwordSets,
          ]
        : customHotwordSets,
    textReplacementSets:
      globalReplacements.length > 0 || existingReplacementSet
        ? [
            {
              id: UNIFIED_REPLACEMENTS_SET_ID,
              name: existingReplacementSet?.name || UNIFIED_REPLACEMENTS_SET_NAME,
              enabled: existingReplacementSet?.enabled ?? true,
              ignoreCase: existingReplacementSet?.ignoreCase ?? false,
              rules: globalReplacements,
            },
            ...customReplacementSets,
          ]
        : customReplacementSets,
  };
}

/**
 * Resolves effective text replacement rule sets, treating `dictionaryContent` as the
 * authoritative source for unified dictionary terms (even when empty) and stacking custom sets.
 */
export function resolveEffectiveTextReplacementSets(
  dictionaryContent: string | undefined,
  legacySets: TextReplacementRuleSet[] = [],
  projectId?: string | null,
  projectName?: string
): TextReplacementRuleSet[] {
  const effective: TextReplacementRuleSet[] = [];
  const hasDictionarySource = dictionaryContent !== undefined;
  if (dictionaryContent?.trim()) {
    const parsed = parseYamlDictionary(dictionaryContent);
    const terms = getTermsForProject(parsed, projectId ?? undefined, projectName);
    if (terms.replacements.length > 0) {
      effective.push({
        id: 'unified-dictionary-replacements',
        name: 'Unified Dictionary',
        enabled: true,
        ignoreCase: false,
        rules: terms.replacements.map((r, i) => ({
          id: `rep_${i}`,
          from: r.from,
          to: r.to,
        })),
      });
    }
  }
  for (const set of legacySets) {
    if (hasDictionarySource && set.id === UNIFIED_REPLACEMENTS_SET_ID) {
      continue;
    }
    effective.push(set);
  }
  return effective;
}

/**
 * Resolves effective hotwords for ASR requests, treating `dictionaryContent` as the
 * authoritative source for unified dictionary terms (even when empty) and stacking custom sets.
 */
export function resolveEffectiveHotwordsList(
  dictionaryContent: string | undefined,
  legacySets: HotwordRuleSet[] = [],
  projectId?: string | null,
  projectName?: string
): string[] {
  const words = new Set<string>();
  const hasDictionarySource = dictionaryContent !== undefined;
  if (dictionaryContent?.trim()) {
    const parsed = parseYamlDictionary(dictionaryContent);
    const terms = getTermsForProject(parsed, projectId ?? undefined, projectName);
    for (const hw of terms.hotwords) {
      const trimmed = hw.trim();
      if (trimmed) words.add(trimmed);
    }
  }
  for (const set of legacySets) {
    if (!set.enabled) continue;
    if (hasDictionarySource && set.id === UNIFIED_HOTWORDS_SET_ID) continue;
    for (const rule of set.rules) {
      const trimmed = rule.text.trim();
      if (trimmed) words.add(trimmed);
    }
  }
  return Array.from(words);
}

export function hasDictionaryTerms(content: string | undefined): boolean {
  if (!content?.trim()) {
    return false;
  }
  const parsed = parseYamlDictionary(content);
  return parsed.globalTerms.length > 0 || parsed.projects.some((p) => p.terms.length > 0);
}

/**
 * Resolves effective text replacement rule sets for project pipelines, ignoring stale
 * `unified-replacements` snapshots whenever `dictionaryContent` is defined.
 */
export function resolveEffectivePipelineReplacementSets(
  dictionaryContent: string | undefined,
  legacySets: TextReplacementRuleSet[] = [],
  pipeline: { replacementSetIds?: string[]; customTerms?: string[] } = {},
  projectId?: string | null,
  source: 'document' | 'asr' = 'document'
): TextReplacementRuleSet[] {
  // Native ASR has already applied the project dictionary and enabled global sets.
  const effective =
    source === 'asr' ? [] : resolveEffectiveTextReplacementSets(dictionaryContent, [], projectId);
  if (hasDictionaryTerms(dictionaryContent)) {
    return effective;
  }

  const hasDictionarySource = dictionaryContent !== undefined;
  if (source === 'document' && pipeline.replacementSetIds?.length) {
    for (const setId of new Set(pipeline.replacementSetIds)) {
      if (hasDictionarySource && setId === UNIFIED_REPLACEMENTS_SET_ID) {
        continue;
      }
      const found = legacySets.find((s) => s.id === setId);
      if (found?.enabled) {
        effective.push(found);
      }
    }
  }

  const customRules = extractReplacementsFromTerms(pipeline.customTerms);
  if (!customRules.length) return effective;

  // Custom terms are case-sensitive. Exclude exact matches already run by ASR
  // or selected for this document, preserving the order of distinct rules.
  const existing = source === 'asr' ? legacySets : effective;
  const seen = new Set<string>();
  for (const set of existing) {
    if (!set.enabled || set.ignoreCase) continue;
    if (hasDictionarySource && set.id === UNIFIED_REPLACEMENTS_SET_ID) continue;
    for (const { from, to } of set.rules) seen.add(JSON.stringify([from, to]));
  }
  const customReplacements = customRules.filter(({ from, to }) => {
    const key = JSON.stringify([from, to]);
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
  if (customReplacements.length > 0) {
    effective.push({
      id: 'pipeline-custom-terms',
      name: 'Project Terms',
      enabled: true,
      ignoreCase: false,
      rules: customReplacements,
    });
  }

  return effective;
}

/**
 * Appends or inserts a new term into the YAML dictionary under the specified scope.
 * Prevents duplicates within the target scope and formats clean YAML.
 */
export function addTermToYamlDictionary(
  content: string,
  term: string,
  targetScope: 'global' | { id: string; name: string } = 'global',
  knownProjects: KnownProjectRef[] = []
): string {
  const trimmed = term.trim();
  if (!trimmed) return content;

  let entry = trimmed;
  if (entry.includes('=>')) {
    entry = entry.replace('=>', '->');
  }
  if (!entry.startsWith('-')) {
    entry = `- ${entry}`;
  }

  const isEssentiallyEmpty =
    !content.trim() ||
    content
      .trim()
      .split('\n')
      .every((l) => !l.trim() || l.trim().startsWith('#'));

  if (targetScope === 'global') {
    if (isEssentiallyEmpty) {
      return `# Global Vocabulary & Replacements\n${entry}\n`;
    }

    const parsed = parseYamlDictionary(content, knownProjects);
    const normalizedText = entry.replace(/^-\s*/, '').trim().toLowerCase();
    const alreadyExists = parsed.globalTerms.some((t) => {
      const termNormalized =
        t.isReplacement && t.from && t.to
          ? `${t.from} -> ${t.to}`.toLowerCase()
          : t.text.toLowerCase();
      return termNormalized === normalizedText;
    });
    if (alreadyExists) {
      return content;
    }

    const lines = content.split('\n');
    const projectsIdx = lines.findIndex((l) => l.trim() === 'projects:' || l.trim() === 'projects');
    if (projectsIdx >= 0) {
      lines.splice(projectsIdx, 0, entry);
      return lines.join('\n');
    } else {
      return `${content.trimEnd()}\n${entry}\n`;
    }
  }

  // targetScope is { id, name }
  const targetId = targetScope.id;
  const isTargetVoiceTyping = isVoiceTypingScopeId(targetId);
  const targetName = targetScope.name || (isTargetVoiceTyping ? VOICE_TYPING_SCOPE_NAME : targetId);

  if (isEssentiallyEmpty) {
    return `# Global Vocabulary & Replacements\n\n# Project Specific Terms & Replacements\nprojects:\n  ${targetName} (id:${targetId}):\n    ${entry}\n`;
  }

  const parsed = parseYamlDictionary(content, knownProjects);
  const lines = content.split('\n');

  const existingProj = parsed.projects.find((p) => {
    if (isTargetVoiceTyping) {
      return isVoiceTypingScope(p.projectId, p.projectName);
    }
    return p.projectId === targetId || p.projectName.toLowerCase() === targetName.toLowerCase();
  });

  if (existingProj) {
    const normalizedText = entry.replace(/^-\s*/, '').trim().toLowerCase();
    const alreadyExists = existingProj.terms.some((t) => {
      const termNormalized =
        t.isReplacement && t.from && t.to
          ? `${t.from} -> ${t.to}`.toLowerCase()
          : t.text.toLowerCase();
      return termNormalized === normalizedText;
    });
    if (alreadyExists) {
      return content;
    }

    const headerLineIdx = existingProj.line - 1;
    lines.splice(headerLineIdx + 1, 0, `    ${entry}`);
    return lines.join('\n');
  }

  let projectsIdx = lines.findIndex((l) => l.trim() === 'projects:' || l.trim() === 'projects');
  if (projectsIdx === -1) {
    lines.push('', '# Project Specific Terms & Replacements', 'projects:');
    projectsIdx = lines.length - 1;
  }

  lines.push(`  ${targetName} (id:${targetId}):`, `    ${entry}`);
  return lines.join('\n');
}

/**
 * Extracts hotword text and optional weight (e.g. "sherpa-onnx :2.0" -> { word: "sherpa-onnx", weight: 2.0 }).
 */
export function extractHotwordWeight(text: string): { word: string; weight?: number } {
  const match = text.match(/^(.*?)\s*:([0-9.]+)$/);
  if (match?.[1].trim()) {
    const w = parseFloat(match[2]);
    if (!Number.isNaN(w)) {
      return { word: match[1].trim(), weight: w };
    }
  }
  return { word: text.trim() };
}

/**
 * Formats a hotword with an optional weight suffix.
 */
export function formatHotwordWithWeight(word: string, weight?: number | string): string {
  const trimmed = word.trim();
  if (!trimmed) return '';
  if (weight !== undefined && weight !== null && String(weight).trim() !== '') {
    const num = parseFloat(String(weight));
    if (!Number.isNaN(num) && num > 0) {
      return `${trimmed} :${num.toFixed(1)}`;
    }
  }
  return trimmed;
}

/**
 * Removes a specific term (hotword or replacement rule) from the YAML dictionary under the specified scope.
 */
export function removeTermFromYamlDictionary(
  content: string,
  term: {
    text?: string;
    from?: string;
    to?: string;
    isReplacement?: boolean;
    line?: number;
    raw?: string;
  },
  targetScope: 'global' | string | { id: string; name?: string } = 'global',
  knownProjects: KnownProjectRef[] = []
): string {
  const parsed = parseYamlDictionary(content, knownProjects);
  const lines = content.split('\n');

  let targetId: string | null = null;
  if (typeof targetScope === 'object') {
    targetId = targetScope.id;
  } else if (targetScope !== 'global') {
    targetId = targetScope;
  }

  const isGlobal = targetScope === 'global';
  const isVT = targetId ? isVoiceTypingScopeId(targetId) : false;

  let targetLineNum: number | null = null;

  const matchesTerm = (t: DictionaryTerm) => {
    if (term.line && t.line === term.line) return true;
    if (term.isReplacement) {
      return (
        t.isReplacement &&
        t.from?.trim().toLowerCase() === term.from?.trim().toLowerCase() &&
        t.to?.trim().toLowerCase() === term.to?.trim().toLowerCase()
      );
    }
    const targetWord = term.text ? extractHotwordWeight(term.text).word.toLowerCase() : '';
    const currentWord = extractHotwordWeight(t.text).word.toLowerCase();
    return !t.isReplacement && (currentWord === targetWord || (term.raw && t.raw === term.raw));
  };

  if (isGlobal) {
    const matched = parsed.globalTerms.find(matchesTerm);
    if (matched) {
      targetLineNum = matched.line;
    }
  } else {
    const proj = parsed.projects.find((p) => {
      if (isVT) return isVoiceTypingScope(p.projectId, p.projectName);
      return (
        p.projectId === targetId ||
        (p.projectName && p.projectName.toLowerCase() === targetId?.toLowerCase())
      );
    });
    if (proj) {
      const matched = proj.terms.find(matchesTerm);
      if (matched) {
        targetLineNum = matched.line;
      }
    }
  }

  if (targetLineNum === null || targetLineNum < 1 || targetLineNum > lines.length) {
    return content;
  }

  lines.splice(targetLineNum - 1, 1);
  return lines.join('\n');
}

/**
 * Updates an existing term in the YAML dictionary under the specified scope.
 */
export function updateTermInYamlDictionary(
  content: string,
  oldTerm: {
    text?: string;
    from?: string;
    to?: string;
    isReplacement?: boolean;
    line?: number;
    raw?: string;
  },
  newTermText: string,
  targetScope: 'global' | string | { id: string; name?: string } = 'global',
  knownProjects: KnownProjectRef[] = []
): string {
  const parsed = parseYamlDictionary(content, knownProjects);
  const lines = content.split('\n');

  let targetId: string | null = null;
  if (typeof targetScope === 'object') {
    targetId = targetScope.id;
  } else if (targetScope !== 'global') {
    targetId = targetScope;
  }

  const isGlobal = targetScope === 'global';
  const isVT = targetId ? isVoiceTypingScopeId(targetId) : false;

  let targetLineNum: number | null = null;

  const matchesTerm = (t: DictionaryTerm) => {
    if (oldTerm.line && t.line === oldTerm.line) return true;
    if (oldTerm.isReplacement) {
      return (
        t.isReplacement &&
        t.from?.trim().toLowerCase() === oldTerm.from?.trim().toLowerCase() &&
        t.to?.trim().toLowerCase() === oldTerm.to?.trim().toLowerCase()
      );
    }
    const targetWord = oldTerm.text ? extractHotwordWeight(oldTerm.text).word.toLowerCase() : '';
    const currentWord = extractHotwordWeight(t.text).word.toLowerCase();
    return (
      !t.isReplacement && (currentWord === targetWord || (oldTerm.raw && t.raw === oldTerm.raw))
    );
  };

  if (isGlobal) {
    const matched = parsed.globalTerms.find(matchesTerm);
    if (matched) {
      targetLineNum = matched.line;
    }
  } else {
    const proj = parsed.projects.find((p) => {
      if (isVT) return isVoiceTypingScope(p.projectId, p.projectName);
      return (
        p.projectId === targetId ||
        (p.projectName && p.projectName.toLowerCase() === targetId?.toLowerCase())
      );
    });
    if (proj) {
      const matched = proj.terms.find(matchesTerm);
      if (matched) {
        targetLineNum = matched.line;
      }
    }
  }

  if (targetLineNum === null || targetLineNum < 1 || targetLineNum > lines.length) {
    return content;
  }

  let formatted = newTermText.trim();
  if (formatted.includes('=>')) {
    formatted = formatted.replace('=>', '->');
  }
  if (!formatted.startsWith('-')) {
    formatted = `- ${formatted}`;
  }

  const indent = isGlobal ? '' : '    ';
  lines[targetLineNum - 1] = `${indent}${formatted}`;
  return lines.join('\n');
}
