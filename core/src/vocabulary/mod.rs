use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::config::{
    AppConfigLibrary, HotwordRuleRecord, HotwordSetRecord, TextReplacementRuleRecord,
    TextReplacementSetRecord,
};

pub const UNIFIED_HOTWORDS_SET_ID: &str = "unified-hotwords";
pub const UNIFIED_HOTWORDS_SET_NAME: &str = "Unified Hotwords";
pub const UNIFIED_REPLACEMENTS_SET_ID: &str = "unified-replacements";
pub const UNIFIED_REPLACEMENTS_SET_NAME: &str = "Unified Replacements";
pub const VOICE_TYPING_SCOPE_ID: &str = "voice-typing";
pub const VOICE_TYPING_SCOPE_NAME: &str = "Voice Typing";

static ARROW_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*(?:=>|->)\s*").expect("valid arrow regex"));

static PROJECT_HEADER_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^(\s{1,4})(?:["']?(.*?)["']?)(?:\s*\((?:id:)?([a-zA-Z0-9_-]+)\))?\s*:\s*$"#)
        .expect("valid project header regex")
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DictionaryTerm {
    pub raw: String,
    pub text: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub is_replacement: bool,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DictionaryProjectSection {
    pub project_id: Option<String>,
    pub project_name: String,
    pub line: usize,
    pub terms: Vec<DictionaryTerm>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedYamlDictionary {
    pub global_terms: Vec<DictionaryTerm>,
    pub projects: Vec<DictionaryProjectSection>,
}

pub fn is_voice_typing_scope_id(id: Option<&str>) -> bool {
    let Some(id) = id else {
        return false;
    };
    let normalized = id.trim().to_ascii_lowercase();
    normalized == VOICE_TYPING_SCOPE_ID || normalized == "voice_typing"
}

pub fn is_voice_typing_scope_name(name: Option<&str>) -> bool {
    let Some(name) = name else {
        return false;
    };
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "voice typing" | "voice-typing" | "voice_typing"
    ) || matches!(
        trimmed,
        "语音输入" | "语音输入法" | "語音輸入" | "音声入力" | "음성 입력" | "음성입력"
    )
}

pub fn parse_yaml_dictionary(content: &str) -> ParsedYamlDictionary {
    let normalized = normalize_newlines(content);
    if normalized.trim().is_empty() {
        return ParsedYamlDictionary::default();
    }

    let mut global_terms = Vec::new();
    let mut projects: Vec<DictionaryProjectSection> = Vec::new();
    let mut in_projects_section = false;
    let mut current_project: Option<usize> = None;

    for (idx, raw_line) in normalized.split('\n').enumerate() {
        let line_num = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        if trimmed == "projects:" || trimmed == "projects" {
            in_projects_section = true;
            current_project = None;
            continue;
        }

        if in_projects_section {
            if !trimmed.starts_with('-')
                && let Some(captures) = PROJECT_HEADER_REGEX.captures(raw_line)
            {
                let raw_name = captures
                    .get(2)
                    .map(|m| m.as_str().trim().to_string())
                    .unwrap_or_default();
                let explicit_id = captures
                    .get(3)
                    .map(|m| m.as_str().trim().to_string())
                    .filter(|s| !s.is_empty());

                let (project_id, project_name) = if is_voice_typing_scope_id(explicit_id.as_deref())
                    || (explicit_id.is_none() && is_voice_typing_scope_name(Some(&raw_name)))
                {
                    (
                        Some(VOICE_TYPING_SCOPE_ID.to_string()),
                        if raw_name.is_empty() {
                            VOICE_TYPING_SCOPE_NAME.to_string()
                        } else {
                            raw_name
                        },
                    )
                } else {
                    (explicit_id, raw_name)
                };

                projects.push(DictionaryProjectSection {
                    project_id,
                    project_name,
                    line: line_num,
                    terms: Vec::new(),
                });
                current_project = Some(projects.len() - 1);
                continue;
            }

            if trimmed.starts_with('-')
                && let Some(project_idx) = current_project
            {
                if let Some(term) = parse_term_line(trimmed, line_num) {
                    projects[project_idx].terms.push(term);
                }
                continue;
            }

            if !trimmed.starts_with('-') {
                current_project = None;
            }
            continue;
        }

        if trimmed.starts_with('-')
            && let Some(term) = parse_term_line(trimmed, line_num)
        {
            global_terms.push(term);
        }
    }

    ParsedYamlDictionary {
        global_terms,
        projects,
    }
}

pub fn derive_unified_hotword_set(parsed: &ParsedYamlDictionary) -> HotwordSetRecord {
    let mut seen = HashSet::new();
    let mut rules = Vec::new();
    for term in &parsed.global_terms {
        if term.is_replacement {
            continue;
        }
        let trimmed = term.text.trim();
        if trimmed.is_empty() || !seen.insert(trimmed.to_string()) {
            continue;
        }
        rules.push(HotwordRuleRecord {
            id: format!("hw_{}", rules.len()),
            text: trimmed.to_string(),
        });
    }
    HotwordSetRecord {
        id: UNIFIED_HOTWORDS_SET_ID.to_string(),
        name: UNIFIED_HOTWORDS_SET_NAME.to_string(),
        enabled: true,
        rules,
    }
}

pub fn derive_unified_replacement_set(parsed: &ParsedYamlDictionary) -> TextReplacementSetRecord {
    let mut seen = HashSet::new();
    let mut rules = Vec::new();
    for term in &parsed.global_terms {
        if !term.is_replacement {
            continue;
        }
        let Some(from) = term.from.as_deref().map(str::trim) else {
            continue;
        };
        let Some(to) = term.to.as_deref().map(str::trim) else {
            continue;
        };
        if from.is_empty() || to.is_empty() {
            continue;
        }
        let pair = (from.to_string(), to.to_string());
        if !seen.insert(pair.clone()) {
            continue;
        }
        rules.push(TextReplacementRuleRecord {
            id: format!("rep_{}", rules.len()),
            from: pair.0,
            to: pair.1,
        });
    }
    TextReplacementSetRecord {
        id: UNIFIED_REPLACEMENTS_SET_ID.to_string(),
        name: UNIFIED_REPLACEMENTS_SET_NAME.to_string(),
        enabled: true,
        ignore_case: false,
        rules,
    }
}

/// Derives `unified-hotwords` and `unified-replacements` sets from `dictionary_content` and
/// updates `library` in place while preserving all user-created custom sets.
/// Returns `true` if either set changed.
pub fn reconcile_library_from_dictionary(
    library: &mut AppConfigLibrary,
    dictionary_content: &str,
) -> bool {
    let parsed = parse_yaml_dictionary(dictionary_content);
    let unified_hotwords = derive_unified_hotword_set(&parsed);
    let unified_replacements = derive_unified_replacement_set(&parsed);

    let mut changed = false;

    if let Some(pos) = library
        .hotword_sets
        .iter()
        .position(|set| set.id == UNIFIED_HOTWORDS_SET_ID)
    {
        if library.hotword_sets[pos].rules != unified_hotwords.rules {
            library.hotword_sets[pos].rules = unified_hotwords.rules;
            changed = true;
        }
    } else if !unified_hotwords.rules.is_empty() {
        library.hotword_sets.insert(0, unified_hotwords);
        changed = true;
    }

    if let Some(pos) = library
        .text_replacement_sets
        .iter()
        .position(|set| set.id == UNIFIED_REPLACEMENTS_SET_ID)
    {
        if library.text_replacement_sets[pos].rules != unified_replacements.rules {
            library.text_replacement_sets[pos].rules = unified_replacements.rules;
            changed = true;
        }
    } else if !unified_replacements.rules.is_empty() {
        library
            .text_replacement_sets
            .insert(0, unified_replacements);
        changed = true;
    }

    changed
}

/// Merges global terms from `Library`'s `unified-hotwords` / `unified-replacements` sets into
/// `existing_content`'s global section, preserving YAML comments, `voice-typing`, and all
/// project-scoped sections.
///
/// Returns `Some(updated_yaml)` if `dictionaryContent` changed, or `None` if no update is needed.
pub fn reconcile_dictionary_from_library(
    existing_content: &str,
    library: &AppConfigLibrary,
) -> Option<String> {
    reconcile_dictionary_from_library_with_deletes(existing_content, library, false, false)
}

pub fn reconcile_dictionary_from_library_with_deletes(
    existing_content: &str,
    library: &AppConfigLibrary,
    unified_hotwords_deleted: bool,
    unified_replacements_deleted: bool,
) -> Option<String> {
    let unified_hotwords = library
        .hotword_sets
        .iter()
        .find(|set| set.id == UNIFIED_HOTWORDS_SET_ID);
    let unified_replacements = library
        .text_replacement_sets
        .iter()
        .find(|set| set.id == UNIFIED_REPLACEMENTS_SET_ID);

    if unified_hotwords.is_none()
        && unified_replacements.is_none()
        && !unified_hotwords_deleted
        && !unified_replacements_deleted
    {
        return None;
    }

    let normalized_existing = normalize_newlines(existing_content);
    let parsed = parse_yaml_dictionary(&normalized_existing);

    let current_words: Vec<String> = parsed
        .global_terms
        .iter()
        .filter(|term| !term.is_replacement && !term.text.trim().is_empty())
        .map(|term| term.text.trim().to_string())
        .collect();
    let current_replacements: Vec<(String, String)> = parsed
        .global_terms
        .iter()
        .filter_map(|term| {
            if !term.is_replacement {
                return None;
            }
            let from = term.from.as_deref()?.trim();
            let to = term.to.as_deref()?.trim();
            if from.is_empty() || to.is_empty() {
                return None;
            }
            Some((from.to_string(), to.to_string()))
        })
        .collect();

    let target_words = if let Some(set) = unified_hotwords {
        if set.enabled {
            collect_unique_words(&set.rules)
        } else {
            current_words.clone()
        }
    } else if unified_hotwords_deleted {
        Vec::new()
    } else {
        current_words.clone()
    };

    let target_replacements = if let Some(set) = unified_replacements {
        if set.enabled {
            collect_unique_replacements(&set.rules)
        } else {
            current_replacements.clone()
        }
    } else if unified_replacements_deleted {
        Vec::new()
    } else {
        current_replacements.clone()
    };

    if current_words == target_words && current_replacements == target_replacements {
        return None;
    }

    let updated = rewrite_global_section(&normalized_existing, &target_words, &target_replacements);
    if updated == normalized_existing {
        None
    } else {
        Some(updated)
    }
}

fn parse_term_line(trimmed_line: &str, line_num: usize) -> Option<DictionaryTerm> {
    if matches!(trimmed_line, "---" | "...") {
        return None;
    }
    let content = trimmed_line
        .strip_prefix('-')
        .unwrap_or(trimmed_line)
        .trim();
    if content.is_empty() {
        return None;
    }

    if content.starts_with('"')
        && content.ends_with('"')
        && content.len() >= 2
        && let Ok(unquoted) = serde_json::from_str::<String>(content)
    {
        let trimmed_unquoted = unquoted.trim();
        if trimmed_unquoted.is_empty() {
            return None;
        }
        return Some(DictionaryTerm {
            raw: trimmed_line.to_string(),
            text: trimmed_unquoted.to_string(),
            from: None,
            to: None,
            is_replacement: false,
            line: line_num,
        });
    }

    let arrow_count = ARROW_REGEX.find_iter(content).count();
    if arrow_count > 1 {
        return None;
    }

    if arrow_count == 1
        && let Some(arrow) = ARROW_REGEX.find(content)
    {
        let from = content[..arrow.start()].trim();
        let to = content[arrow.end()..].trim();
        if from.is_empty() || to.is_empty() {
            return None;
        }
        return Some(DictionaryTerm {
            raw: trimmed_line.to_string(),
            text: to.to_string(),
            from: Some(from.to_string()),
            to: Some(to.to_string()),
            is_replacement: true,
            line: line_num,
        });
    }

    Some(DictionaryTerm {
        raw: trimmed_line.to_string(),
        text: content.to_string(),
        from: None,
        to: None,
        is_replacement: false,
        line: line_num,
    })
}

fn collect_unique_words(rules: &[HotwordRuleRecord]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut words = Vec::new();
    for rule in rules {
        let trimmed = rule.text.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
            words.push(trimmed.to_string());
        }
    }
    words
}

fn collect_unique_replacements(rules: &[TextReplacementRuleRecord]) -> Vec<(String, String)> {
    let mut seen = HashSet::new();
    let mut replacements = Vec::new();
    for rule in rules {
        let from = rule.from.trim();
        let to = rule.to.trim();
        if !from.is_empty() && !to.is_empty() {
            let pair = (from.to_string(), to.to_string());
            if seen.insert(pair.clone()) {
                replacements.push(pair);
            }
        }
    }
    replacements
}

fn is_placeholder_comment(trimmed: &str) -> bool {
    matches!(
        trimmed,
        "# - Sona"
            | "# - DeepSeek"
            | "# - 苦伯内提斯 -> Kubernetes"
            | "# - ExampleTerm"
            | "# - MisrecognizedWord -> CorrectWord"
    )
}

fn sanitize_single_line_yaml_field(raw: &str) -> String {
    raw.replace(['\r', '\n'], " ").trim().to_string()
}

fn rewrite_global_section(
    normalized_existing: &str,
    target_words: &[String],
    target_replacements: &[(String, String)],
) -> String {
    let mut new_term_lines = Vec::with_capacity(target_words.len() + target_replacements.len());
    for word in target_words {
        let clean = sanitize_single_line_yaml_field(word);
        if !clean.is_empty() {
            if ARROW_REGEX.is_match(&clean) || clean.starts_with('"') {
                if let Ok(quoted) = serde_json::to_string(&clean) {
                    new_term_lines.push(format!("- {quoted}"));
                }
            } else {
                new_term_lines.push(format!("- {clean}"));
            }
        }
    }
    for (from, to) in target_replacements {
        let clean_from = sanitize_single_line_yaml_field(from);
        let clean_to = sanitize_single_line_yaml_field(to);
        if !clean_from.is_empty()
            && !clean_to.is_empty()
            && !ARROW_REGEX.is_match(&clean_from)
            && !ARROW_REGEX.is_match(&clean_to)
        {
            new_term_lines.push(format!("- {clean_from} -> {clean_to}"));
        }
    }

    if normalized_existing.trim().is_empty() {
        let mut lines = vec!["# Global Vocabulary & Replacements".to_string()];
        if new_term_lines.is_empty() {
            lines.push("# - Sona".to_string());
            lines.push("# - DeepSeek".to_string());
            lines.push("# - 苦伯内提斯 -> Kubernetes".to_string());
        } else {
            lines.extend(new_term_lines);
        }
        return lines.join("\n");
    }

    let lines: Vec<&str> = normalized_existing.split('\n').collect();
    let projects_idx = lines.iter().position(|line| {
        let trimmed = line.trim();
        trimmed == "projects:" || trimmed == "projects"
    });

    let projects_block_start = projects_idx.map(|idx| {
        let mut start = idx;
        while start > 0 {
            let prev = lines[start - 1].trim();
            if prev.to_ascii_lowercase().starts_with("# project") {
                start -= 1;
            } else {
                break;
            }
        }
        start
    });

    let global_slice = match projects_block_start {
        Some(start) => &lines[..start],
        None => &lines[..],
    };

    let mut kept_global: Vec<String> = Vec::new();
    let mut insert_at: Option<usize> = None;

    for raw_line in global_slice {
        let trimmed = raw_line.trim();
        if trimmed.starts_with('-') {
            if insert_at.is_none() {
                insert_at = Some(kept_global.len());
            }
            continue;
        }
        if is_placeholder_comment(trimmed) {
            if insert_at.is_none() {
                insert_at = Some(kept_global.len());
            }
            continue;
        }
        kept_global.push((*raw_line).to_string());
    }

    while kept_global
        .last()
        .is_some_and(|line| line.trim().is_empty())
    {
        kept_global.pop();
    }

    let mut insertion_idx = insert_at
        .unwrap_or(kept_global.len())
        .min(kept_global.len());
    if !new_term_lines.is_empty() {
        kept_global.splice(insertion_idx..insertion_idx, new_term_lines);
    } else if !kept_global.is_empty() || projects_block_start.is_none() {
        if kept_global.is_empty() {
            kept_global.push("# Global Vocabulary & Replacements".to_string());
            insertion_idx = 1;
        }
        let placeholder_insert = insertion_idx.min(kept_global.len());
        let placeholders = [
            "# - Sona".to_string(),
            "# - DeepSeek".to_string(),
            "# - 苦伯内提斯 -> Kubernetes".to_string(),
        ];
        kept_global.splice(placeholder_insert..placeholder_insert, placeholders);
    }

    let mut output = kept_global;
    if let Some(start) = projects_block_start {
        if !output.is_empty() {
            output.push(String::new());
        }
        output.extend(lines[start..].iter().map(|line| (*line).to_string()));
    }

    output.join("\n")
}

fn normalize_newlines(content: &str) -> String {
    content.replace("\r\n", "\n").replace('\r', "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_global_weights_replacements_and_project_scopes() {
        let yaml = "# Header comment\n- Sona\n- DeepSeek :2.0\n- 苦伯内提斯 => Kubernetes\n\nprojects:\n  Voice Typing (id:voice-typing):\n    - DictationTerm\n  \"Client Alpha\" (id:proj-1):\n    - Sprint -> Iteration\n";
        let parsed = parse_yaml_dictionary(yaml);

        assert_eq!(parsed.global_terms.len(), 3);
        assert_eq!(parsed.global_terms[0].text, "Sona");
        assert!(!parsed.global_terms[0].is_replacement);
        assert_eq!(parsed.global_terms[1].text, "DeepSeek :2.0");
        assert!(parsed.global_terms[2].is_replacement);
        assert_eq!(parsed.global_terms[2].from.as_deref(), Some("苦伯内提斯"));
        assert_eq!(parsed.global_terms[2].to.as_deref(), Some("Kubernetes"));

        assert_eq!(parsed.projects.len(), 2);
        assert_eq!(
            parsed.projects[0].project_id.as_deref(),
            Some("voice-typing")
        );
        assert_eq!(parsed.projects[0].terms[0].text, "DictationTerm");
        assert_eq!(parsed.projects[1].project_id.as_deref(), Some("proj-1"));
        assert_eq!(parsed.projects[1].project_name, "Client Alpha");
        assert_eq!(parsed.projects[1].terms[0].from.as_deref(), Some("Sprint"));
        assert_eq!(parsed.projects[1].terms[0].to.as_deref(), Some("Iteration"));
    }

    #[test]
    fn reconcile_library_from_dictionary_preserves_custom_sets_and_ignores_projects() {
        let mut library = AppConfigLibrary {
            hotword_sets: vec![HotwordSetRecord {
                id: "custom-hw".to_string(),
                name: "Custom HW".to_string(),
                enabled: true,
                rules: vec![HotwordRuleRecord {
                    id: "c1".to_string(),
                    text: "ExtraWord".to_string(),
                }],
            }],
            text_replacement_sets: vec![TextReplacementSetRecord {
                id: "custom-rep".to_string(),
                name: "Custom Rep".to_string(),
                enabled: true,
                ignore_case: true,
                rules: vec![TextReplacementRuleRecord {
                    id: "r1".to_string(),
                    from: "sona".to_string(),
                    to: "Sona".to_string(),
                }],
            }],
            ..Default::default()
        };

        let yaml =
            "- DeepSeek :1.5\n- k8s -> Kubernetes\n\nprojects:\n  Mobile (id:p1):\n    - Compose\n";
        assert!(reconcile_library_from_dictionary(&mut library, yaml));
        assert!(!reconcile_library_from_dictionary(&mut library, yaml));

        assert_eq!(library.hotword_sets.len(), 2);
        assert_eq!(library.hotword_sets[0].id, UNIFIED_HOTWORDS_SET_ID);
        assert_eq!(library.hotword_sets[0].rules.len(), 1);
        assert_eq!(library.hotword_sets[0].rules[0].text, "DeepSeek :1.5");
        assert_eq!(library.hotword_sets[1].id, "custom-hw");

        assert_eq!(library.text_replacement_sets.len(), 2);
        assert_eq!(
            library.text_replacement_sets[0].id,
            UNIFIED_REPLACEMENTS_SET_ID
        );
        assert_eq!(library.text_replacement_sets[0].rules.len(), 1);
        assert_eq!(library.text_replacement_sets[0].rules[0].id, "rep_0");
        assert_eq!(library.text_replacement_sets[0].rules[0].from, "k8s");
        assert_eq!(library.text_replacement_sets[0].rules[0].to, "Kubernetes");
        assert_eq!(library.text_replacement_sets[1].id, "custom-rep");
        assert!(library.text_replacement_sets[1].ignore_case);
    }

    #[test]
    fn reconcile_dictionary_from_library_preserves_comments_and_project_sections() {
        let existing = "\
# Custom Team Glossary
# Keep order notes
- OldWord
- old -> new

# Project Specific Terms & Replacements
projects:
  Voice Typing (id:voice-typing):
    - DictationOnly
  Mobile (id:p1):
    # Android module terms
    - Compose
";
        let library = AppConfigLibrary {
            hotword_sets: vec![HotwordSetRecord {
                id: UNIFIED_HOTWORDS_SET_ID.to_string(),
                name: UNIFIED_HOTWORDS_SET_NAME.to_string(),
                enabled: true,
                rules: vec![HotwordRuleRecord {
                    id: "hw_0".to_string(),
                    text: "SyncedWord".to_string(),
                }],
            }],
            text_replacement_sets: vec![TextReplacementSetRecord {
                id: UNIFIED_REPLACEMENTS_SET_ID.to_string(),
                name: UNIFIED_REPLACEMENTS_SET_NAME.to_string(),
                enabled: true,
                ignore_case: false,
                rules: vec![],
            }],
            ..Default::default()
        };

        let updated = reconcile_dictionary_from_library(existing, &library)
            .expect("dictionary should update");
        assert!(updated.contains("# Custom Team Glossary"));
        assert!(updated.contains("# Keep order notes"));
        assert!(updated.contains("- SyncedWord"));
        assert!(!updated.contains("- OldWord"));
        assert!(!updated.contains("- old -> new"));
        assert!(updated.contains("Voice Typing (id:voice-typing):"));
        assert!(updated.contains("    - DictationOnly"));
        assert!(updated.contains("  Mobile (id:p1):\n    # Android module terms\n    - Compose"));

        assert!(reconcile_dictionary_from_library(&updated, &library).is_none());
    }

    #[test]
    fn reconcile_dictionary_handles_absent_and_partial_unified_sets() {
        let existing = "- LocalWord\n- old -> new";
        let empty_custom_lib = AppConfigLibrary {
            hotword_sets: vec![HotwordSetRecord {
                id: "custom-hw".to_string(),
                name: "Custom".to_string(),
                enabled: true,
                rules: vec![HotwordRuleRecord {
                    id: "c1".to_string(),
                    text: "CustomWord".to_string(),
                }],
            }],
            ..Default::default()
        };
        assert!(reconcile_dictionary_from_library(existing, &empty_custom_lib).is_none());

        let partial_lib = AppConfigLibrary {
            hotword_sets: vec![HotwordSetRecord {
                id: UNIFIED_HOTWORDS_SET_ID.to_string(),
                name: UNIFIED_HOTWORDS_SET_NAME.to_string(),
                enabled: true,
                rules: vec![HotwordRuleRecord {
                    id: "hw_0".to_string(),
                    text: "SyncedOnly".to_string(),
                }],
            }],
            ..Default::default()
        };
        let updated = reconcile_dictionary_from_library(existing, &partial_lib)
            .expect("partial update should modify global hotwords");
        assert!(updated.contains("- SyncedOnly"));
        assert!(!updated.contains("- LocalWord"));
        assert!(updated.contains("- old -> new"));
    }

    #[test]
    fn reconcile_dictionary_disabled_unified_sets_preserve_global_terms_until_deleted() {
        let existing = "- LocalWord\n- old -> new\n\nprojects:\n  Mobile (id:p1):\n    - Compose";
        let disabled_lib = AppConfigLibrary {
            hotword_sets: vec![HotwordSetRecord {
                id: UNIFIED_HOTWORDS_SET_ID.to_string(),
                name: UNIFIED_HOTWORDS_SET_NAME.to_string(),
                enabled: false,
                rules: vec![],
            }],
            text_replacement_sets: vec![TextReplacementSetRecord {
                id: UNIFIED_REPLACEMENTS_SET_ID.to_string(),
                name: UNIFIED_REPLACEMENTS_SET_NAME.to_string(),
                enabled: false,
                ignore_case: false,
                rules: vec![],
            }],
            ..Default::default()
        };

        assert!(reconcile_dictionary_from_library(existing, &disabled_lib).is_none());

        let deleted_updated = reconcile_dictionary_from_library_with_deletes(
            existing,
            &AppConfigLibrary::default(),
            true,
            true,
        )
        .expect("explicit deletes must clear global section");
        assert!(!deleted_updated.contains("- LocalWord"));
        assert!(!deleted_updated.contains("- old -> new"));
        assert!(deleted_updated.contains("- Compose"));
    }

    #[test]
    fn preserves_single_dash_marker_sanitizes_newlines_and_orders_header_before_placeholders() {
        let parsed = parse_yaml_dictionary("- --flag\n- -nested");
        assert_eq!(parsed.global_terms.len(), 2);
        assert_eq!(parsed.global_terms[0].text, "--flag");
        assert_eq!(parsed.global_terms[1].text, "-nested");

        let cleared_headerless = reconcile_dictionary_from_library_with_deletes(
            "- OnlyTerm",
            &AppConfigLibrary::default(),
            true,
            true,
        )
        .expect("clearing headerless dictionary should emit placeholders");
        assert!(cleared_headerless.starts_with("# Global Vocabulary & Replacements\n# - Sona"));

        let newline_lib = AppConfigLibrary {
            hotword_sets: vec![HotwordSetRecord {
                id: UNIFIED_HOTWORDS_SET_ID.to_string(),
                name: UNIFIED_HOTWORDS_SET_NAME.to_string(),
                enabled: true,
                rules: vec![HotwordRuleRecord {
                    id: "hw_0".to_string(),
                    text: "Line1\nprojects:\n  Hijack:".to_string(),
                }],
            }],
            ..Default::default()
        };
        let sanitized = reconcile_dictionary_from_library("", &newline_lib).unwrap();
        let reparsed = parse_yaml_dictionary(&sanitized);
        assert!(reparsed.projects.is_empty());
        assert_eq!(reparsed.global_terms.len(), 1);
        assert_eq!(reparsed.global_terms[0].text, "Line1 projects:   Hijack:");
    }

    #[test]
    fn preserves_disabled_unified_flags_ignores_yaml_separator_and_quotes_arrow_hotwords() {
        let mut library = AppConfigLibrary {
            hotword_sets: vec![HotwordSetRecord {
                id: UNIFIED_HOTWORDS_SET_ID.to_string(),
                name: "My Unified Hotwords".to_string(),
                enabled: false,
                rules: vec![HotwordRuleRecord {
                    id: "hw_0".to_string(),
                    text: "Old".to_string(),
                }],
            }],
            text_replacement_sets: vec![TextReplacementSetRecord {
                id: UNIFIED_REPLACEMENTS_SET_ID.to_string(),
                name: "My Unified Replacements".to_string(),
                enabled: false,
                ignore_case: true,
                rules: vec![],
            }],
            ..Default::default()
        };

        let yaml = "---\n- Alpha\n- Alpha\n- \"C++ -> Rust\"\n- foo -> bar";
        assert!(reconcile_library_from_dictionary(&mut library, yaml));
        assert!(!library.hotword_sets[0].enabled);
        assert_eq!(library.hotword_sets[0].name, "My Unified Hotwords");
        assert_eq!(library.hotword_sets[0].rules.len(), 2);
        assert_eq!(library.hotword_sets[0].rules[0].id, "hw_0");
        assert_eq!(library.hotword_sets[0].rules[0].text, "Alpha");
        assert_eq!(library.hotword_sets[0].rules[1].id, "hw_1");
        assert_eq!(library.hotword_sets[0].rules[1].text, "C++ -> Rust");

        assert!(!library.text_replacement_sets[0].enabled);
        assert!(library.text_replacement_sets[0].ignore_case);
        assert_eq!(library.text_replacement_sets[0].rules.len(), 1);
        assert_eq!(library.text_replacement_sets[0].rules[0].id, "rep_0");
        assert_eq!(library.text_replacement_sets[0].rules[0].from, "foo");
        assert_eq!(library.text_replacement_sets[0].rules[0].to, "bar");

        let arrow_hotword_lib = AppConfigLibrary {
            hotword_sets: vec![HotwordSetRecord {
                id: UNIFIED_HOTWORDS_SET_ID.to_string(),
                name: UNIFIED_HOTWORDS_SET_NAME.to_string(),
                enabled: true,
                rules: vec![HotwordRuleRecord {
                    id: "hw_0".to_string(),
                    text: "C++ -> Rust".to_string(),
                }],
            }],
            ..Default::default()
        };
        let written = reconcile_dictionary_from_library("", &arrow_hotword_lib).unwrap();
        let reparsed = parse_yaml_dictionary(&written);
        assert_eq!(reparsed.global_terms.len(), 1);
        assert!(!reparsed.global_terms[0].is_replacement);
        assert_eq!(reparsed.global_terms[0].text, "C++ -> Rust");
    }
}
