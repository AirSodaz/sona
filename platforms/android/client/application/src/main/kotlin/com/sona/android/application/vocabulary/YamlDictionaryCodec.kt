package com.sona.android.application.vocabulary

/**
 * Pure-Kotlin codec matching Desktop `yamlDictionaryParser.ts` so `dictionaryContent`
 * round-trips cleanly with Desktop across sync (`VocabularySet` / `VocabularyRule` & YAML text).
 */
object YamlDictionaryCodec {
    private val ARROW_REGEX = Regex("\\s*(?:=>|->)\\s*")
    private val PROJECT_HEADER_REGEX =
        Regex("^(\\s{1,4})(?:[\"']?(.*?)[\"']?)(?:\\s*\\((?:id:)?([a-zA-Z0-9_-]+)\\))?\\s*(:?)\\s*$")
    private val HOTWORD_WEIGHT_REGEX = Regex("^(.*?)\\s*:([0-9.]+)$")

    fun isVoiceTypingScopeId(id: String?): Boolean {
        val normalized = id?.trim()?.lowercase().orEmpty()
        return normalized == VOICE_TYPING_SCOPE_ID || normalized == "voice_typing"
    }

    fun isVoiceTypingScopeName(name: String?): Boolean {
        val normalized = name?.trim()?.lowercase().orEmpty()
        return normalized == "voice typing" || normalized == "语音输入" || normalized == "语音输入法"
    }

    fun isVoiceTypingScope(id: String? = null, name: String? = null): Boolean =
        isVoiceTypingScopeId(id) || isVoiceTypingScopeName(name)

    fun extractHotwordWeight(text: String): Pair<String, Double?> {
        val match = HOTWORD_WEIGHT_REGEX.find(text)
        if (match != null) {
            val baseWord = match.groupValues[1].trim()
            val weight = match.groupValues[2].toDoubleOrNull()
            if (baseWord.isNotEmpty() && weight != null && !weight.isNaN()) {
                return baseWord to weight
            }
        }
        return text.trim() to null
    }

    fun formatHotwordWithWeight(word: String, weight: Double?): String {
        val trimmed = word.trim()
        if (trimmed.isEmpty()) return ""
        if (weight != null && !weight.isNaN() && weight > 0.0) {
            return "$trimmed :${"%.1f".format(java.util.Locale.US, weight)}"
        }
        return trimmed
    }

    fun parse(
        content: String,
        knownProjects: List<KnownProjectRef> = emptyList(),
    ): ParsedYamlDictionary {
        if (content.isBlank()) return ParsedYamlDictionary()
        val lines = content.split("\n")
        val globalTerms = mutableListOf<DictionaryTerm>()
        val projects = mutableListOf<DictionaryProjectSection>()
        var inProjectsSection = false
        var currentProject: DictionaryProjectSection? = null

        for (i in lines.indices) {
            val rawLine = lines[i]
            val lineNum = i + 1
            val trimmed = rawLine.trim()
            if (trimmed.isEmpty() || trimmed.startsWith("#")) continue

            if (trimmed == "projects:" || trimmed == "projects") {
                inProjectsSection = true
                currentProject = null
                continue
            }

            if (inProjectsSection) {
                val projectHeaderMatch = PROJECT_HEADER_REGEX.find(rawLine)
                if (projectHeaderMatch != null && !trimmed.startsWith("-")) {
                    val rawName = projectHeaderMatch.groupValues[2].trim()
                    val explicitId = projectHeaderMatch.groupValues[3].trim().takeIf { it.isNotEmpty() }
                    var resolvedProjectId = explicitId
                    var resolvedProjectName = rawName

                    if (isVoiceTypingScope(explicitId, rawName)) {
                        resolvedProjectId = VOICE_TYPING_SCOPE_ID
                        if (resolvedProjectName.isEmpty()) resolvedProjectName = VOICE_TYPING_SCOPE_NAME
                    } else if (resolvedProjectId == null && resolvedProjectName.isNotEmpty()) {
                        knownProjects.firstOrNull {
                            it.name.equals(resolvedProjectName, ignoreCase = true)
                        }?.let { resolvedProjectId = it.id }
                    } else if (resolvedProjectId != null && resolvedProjectName.isEmpty()) {
                        knownProjects.firstOrNull { it.id == resolvedProjectId }?.let {
                            resolvedProjectName = it.name
                        }
                    }

                    val section = DictionaryProjectSection(
                        projectId = resolvedProjectId,
                        projectName = resolvedProjectName.ifEmpty { "Unnamed Project" },
                        line = lineNum,
                    )
                    projects += section
                    currentProject = section
                    continue
                }

                if (trimmed.startsWith("-") && currentProject != null) {
                    val term = parseTermLine(trimmed, lineNum)
                    if (term != null) {
                        val updated = currentProject.copy(terms = currentProject.terms + term)
                        projects[projects.lastIndex] = updated
                        currentProject = updated
                    }
                    continue
                }
            }

            if (trimmed.startsWith("-")) {
                val term = parseTermLine(trimmed, lineNum)
                if (term != null) {
                    globalTerms += term
                }
            }
        }

        return ParsedYamlDictionary(globalTerms = globalTerms, projects = projects)
    }

    private fun parseTermLine(trimmedLine: String, lineNum: Int): DictionaryTerm? {
        val content = trimmedLine.removePrefix("-").trim()
        if (content.isEmpty()) return null
        if (ARROW_REGEX.containsMatchIn(content)) {
            val parts = content.split(ARROW_REGEX, limit = 2)
            val from = parts.getOrNull(0)?.trim().orEmpty()
            val to = parts.getOrNull(1)?.trim().orEmpty()
            return DictionaryTerm(
                raw = trimmedLine,
                text = to,
                from = from,
                to = to,
                isReplacement = true,
                line = lineNum,
            )
        }
        return DictionaryTerm(
            raw = trimmedLine,
            text = content,
            isReplacement = false,
            line = lineNum,
        )
    }

    fun validate(
        content: String,
        knownProjects: List<KnownProjectRef> = emptyList(),
    ): List<DictionaryDiagnostic> {
        if (content.isBlank()) return emptyList()
        val diagnostics = mutableListOf<DictionaryDiagnostic>()
        val lines = content.split("\n")
        var inProjectsSection = false
        var currentProjectKey: String? = null
        val seenGlobalTerms = mutableSetOf<String>()
        val seenProjectTerms = mutableMapOf<String, MutableSet<String>>()
        val seenProjectIds = mutableSetOf<String>()

        for (i in lines.indices) {
            val rawLine = lines[i]
            val lineNum = i + 1
            val trimmed = rawLine.trim()
            if (trimmed.isEmpty() || trimmed.startsWith("#")) continue

            if (trimmed == "projects:" || trimmed == "projects") {
                inProjectsSection = true
                currentProjectKey = null
                continue
            }

            if (inProjectsSection) {
                val match = PROJECT_HEADER_REGEX.find(rawLine)
                if (match != null && !trimmed.startsWith("-")) {
                    val rawName = match.groupValues[2].trim()
                    val explicitId = match.groupValues[3].trim().takeIf { it.isNotEmpty() }
                    val hasColon = match.groupValues[4].isNotEmpty()
                    if (!hasColon) {
                        diagnostics += DictionaryDiagnostic(
                            line = lineNum,
                            message = "Project header \"$rawName\" must end with a colon ':'",
                            severity = DictionaryDiagnosticSeverity.ERROR,
                        )
                    }
                    if (explicitId != null) {
                        if (!seenProjectIds.add(explicitId)) {
                            diagnostics += DictionaryDiagnostic(
                                line = lineNum,
                                message = "Duplicate project ID reference \"(id:$explicitId)\"",
                                severity = DictionaryDiagnosticSeverity.WARNING,
                            )
                        }
                        if (!isVoiceTypingScopeId(explicitId) && knownProjects.isNotEmpty() &&
                            knownProjects.none { it.id == explicitId }
                        ) {
                            diagnostics += DictionaryDiagnostic(
                                line = lineNum,
                                message = "Linked project \"$rawName\" (id:$explicitId) no longer exists.",
                                severity = DictionaryDiagnosticSeverity.WARNING,
                            )
                        }
                    }
                    currentProjectKey = rawName.ifEmpty { explicitId ?: "unknown" }
                    seenProjectTerms.putIfAbsent(currentProjectKey, mutableSetOf())
                    continue
                }

                if (trimmed.startsWith("-")) {
                    val key = currentProjectKey
                    if (key == null) {
                        diagnostics += DictionaryDiagnostic(
                            line = lineNum,
                            message = "List item found inside projects: without a project header.",
                            severity = DictionaryDiagnosticSeverity.ERROR,
                        )
                    } else {
                        validateTermSyntax(trimmed, lineNum, seenProjectTerms.getValue(key), diagnostics)
                    }
                    continue
                }

                diagnostics += DictionaryDiagnostic(
                    line = lineNum,
                    message = "Unexpected syntax inside projects section: \"$trimmed\"",
                    severity = DictionaryDiagnosticSeverity.ERROR,
                )
                continue
            }

            if (trimmed.startsWith("-")) {
                validateTermSyntax(trimmed, lineNum, seenGlobalTerms, diagnostics)
            } else {
                diagnostics += DictionaryDiagnostic(
                    line = lineNum,
                    message = "Unexpected syntax \"$trimmed\". Prefix items with \"-\" or start \"projects:\".",
                    severity = DictionaryDiagnosticSeverity.ERROR,
                )
            }
        }
        return diagnostics
    }

    private fun validateTermSyntax(
        trimmedLine: String,
        lineNum: Int,
        seenSet: MutableSet<String>,
        diagnostics: MutableList<DictionaryDiagnostic>,
    ) {
        val term = parseTermLine(trimmedLine, lineNum)
        if (term == null) {
            diagnostics += DictionaryDiagnostic(
                line = lineNum,
                message = "Empty list item.",
                severity = DictionaryDiagnosticSeverity.WARNING,
            )
            return
        }
        if (term.isReplacement) {
            val from = term.from.orEmpty()
            val to = term.to.orEmpty()
            if (from.isEmpty() || to.isEmpty()) {
                diagnostics += DictionaryDiagnostic(
                    line = lineNum,
                    message = "Invalid replacement syntax. Expected \"- From -> To\".",
                    severity = DictionaryDiagnosticSeverity.ERROR,
                )
                return
            }
            val key = "rep:${from.lowercase()}"
            if (!seenSet.add(key)) {
                diagnostics += DictionaryDiagnostic(
                    line = lineNum,
                    message = "Duplicate replacement rule for \"$from\"",
                    severity = DictionaryDiagnosticSeverity.WARNING,
                )
            }
        } else {
            val key = "hw:${term.text.lowercase()}"
            if (!seenSet.add(key)) {
                diagnostics += DictionaryDiagnostic(
                    line = lineNum,
                    message = "Duplicate hotword \"${term.text}\"",
                    severity = DictionaryDiagnosticSeverity.WARNING,
                )
            }
        }
    }

    fun serialize(
        hotwordSets: List<HotwordRuleSet> = emptyList(),
        textReplacementSets: List<TextReplacementSet> = emptyList(),
        knownProjects: List<KnownProjectRef> = emptyList(),
    ): String {
        val lines = mutableListOf<String>()
        lines += "# Global Vocabulary & Replacements"

        val globalWords = linkedSetOf<String>()
        hotwordSets.forEach { set ->
            set.rules.forEach { rule ->
                rule.text.trim().takeIf { it.isNotEmpty() }?.let(globalWords::add)
            }
        }
        val globalReplacements = mutableListOf<Pair<String, String>>()
        textReplacementSets.forEach { set ->
            set.rules.forEach { rule ->
                val from = rule.from.trim()
                val to = rule.to.trim()
                if (from.isNotEmpty() && to.isNotEmpty()) {
                    globalReplacements += from to to
                }
            }
        }

        globalWords.forEach { lines += "- $it" }
        globalReplacements.forEach { (from, to) -> lines += "- $from -> $to" }

        if (globalWords.isEmpty() && globalReplacements.isEmpty()) {
            lines += "# - Sona"
            lines += "# - DeepSeek"
            lines += "# - 苦伯内提斯 -> Kubernetes"
        }

        val projectsWithTerms = knownProjects.filter { it.customTerms.isNotEmpty() }
        if (projectsWithTerms.isNotEmpty()) {
            lines += ""
            lines += "# Project Specific Terms & Replacements"
            lines += "projects:"
            projectsWithTerms.forEach { project ->
                lines += "  ${project.name} (id:${project.id}):"
                project.customTerms.forEach { rawTerm ->
                    val trimmed = rawTerm.trim()
                    if (trimmed.isNotEmpty()) {
                        if (ARROW_REGEX.containsMatchIn(trimmed)) {
                            val parts = trimmed.split(ARROW_REGEX, limit = 2)
                            val from = parts.getOrNull(0)?.trim().orEmpty()
                            val to = parts.getOrNull(1)?.trim().orEmpty()
                            if (from.isNotEmpty() && to.isNotEmpty()) {
                                lines += "    - $from -> $to"
                            }
                        } else {
                            lines += "    - $trimmed"
                        }
                    }
                }
            }
        }
        return lines.joinToString("\n")
    }

    fun format(
        content: String,
        knownProjects: List<KnownProjectRef> = emptyList(),
    ): String {
        val parsed = parse(content, knownProjects)
        val lines = mutableListOf<String>()
        lines += "# Global Vocabulary & Replacements"

        if (parsed.globalTerms.isEmpty()) {
            lines += "# - Sona"
            lines += "# - DeepSeek"
            lines += "# - 苦伯内提斯 -> Kubernetes"
        } else {
            parsed.globalTerms.forEach { term ->
                lines += formatTermLine(term, indent = "")
            }
        }

        if (parsed.projects.isNotEmpty()) {
            lines += ""
            lines += "# Project Specific Terms & Replacements"
            lines += "projects:"
            parsed.projects.forEach { section ->
                val isVoiceTyping = isVoiceTypingScope(section.projectId, section.projectName)
                val header = when {
                    isVoiceTyping -> "  $VOICE_TYPING_SCOPE_NAME (id:$VOICE_TYPING_SCOPE_ID):"
                    !section.projectId.isNullOrBlank() -> "  ${section.projectName} (id:${section.projectId}):"
                    else -> "  ${section.projectName}:"
                }
                lines += header
                section.terms.forEach { term ->
                    lines += formatTermLine(term, indent = "    ")
                }
            }
        }

        return lines.joinToString("\n")
    }

    private fun formatTermLine(term: DictionaryTerm, indent: String): String =
        if (term.isReplacement && !term.from.isNullOrBlank() && !term.to.isNullOrBlank()) {
            "$indent- ${term.from} -> ${term.to}"
        } else {
            "$indent- ${term.text}"
        }

    fun addTerm(
        content: String,
        input: DictionaryTermInput,
        scope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef> = emptyList(),
    ): String {
        val parsed = parse(content, knownProjects)
        val newTerm = buildTerm(input) ?: return content
        val updated = when (scope) {
            DictionaryScopeTarget.Global -> {
                val filtered = parsed.globalTerms.filterNot { isSameTerm(it, newTerm) }
                parsed.copy(globalTerms = filtered + newTerm)
            }
            DictionaryScopeTarget.VoiceTyping -> upsertProjectTerm(
                parsed = parsed,
                projectId = VOICE_TYPING_SCOPE_ID,
                projectName = VOICE_TYPING_SCOPE_NAME,
                term = newTerm,
            )
            is DictionaryScopeTarget.Project -> upsertProjectTerm(
                parsed = parsed,
                projectId = scope.id,
                projectName = scope.name,
                term = newTerm,
            )
        }
        return formatParsed(updated)
    }

    fun updateTerm(
        content: String,
        oldTarget: DictionaryTermTarget,
        newInput: DictionaryTermInput,
        scope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef> = emptyList(),
    ): String {
        val removed = removeTerm(content, oldTarget, scope, knownProjects)
        return addTerm(removed, newInput, scope, knownProjects)
    }

    fun removeTerm(
        content: String,
        target: DictionaryTermTarget,
        scope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef> = emptyList(),
    ): String {
        val parsed = parse(content, knownProjects)
        val updated = when (scope) {
            DictionaryScopeTarget.Global -> parsed.copy(
                globalTerms = parsed.globalTerms.filterNot { matchesTarget(it, target) },
            )
            DictionaryScopeTarget.VoiceTyping -> removeProjectTerm(
                parsed = parsed,
                projectId = VOICE_TYPING_SCOPE_ID,
                projectName = VOICE_TYPING_SCOPE_NAME,
                target = target,
            )
            is DictionaryScopeTarget.Project -> removeProjectTerm(
                parsed = parsed,
                projectId = scope.id,
                projectName = scope.name,
                target = target,
            )
        }
        return formatParsed(updated)
    }

    fun toHotwordSets(parsed: ParsedYamlDictionary): List<HotwordRuleSet> {
        val rules = parsed.globalTerms
            .filter { !it.isReplacement && it.text.isNotBlank() }
            .mapIndexed { index, term -> HotwordRule(id = "hw_$index", text = term.text) }
        return listOf(
            HotwordRuleSet(
                id = "unified-hotwords",
                name = "Unified Hotwords",
                enabled = true,
                rules = rules,
            ),
        )
    }

    fun toTextReplacementSets(parsed: ParsedYamlDictionary): List<TextReplacementSet> {
        val rules = parsed.globalTerms.mapIndexedNotNull { index, term ->
            val from = term.from?.trim().orEmpty()
            val to = term.to?.trim().orEmpty()
            if (term.isReplacement && from.isNotEmpty() && to.isNotEmpty()) {
                TextReplacementRule(id = "rep_$index", from = from, to = to)
            } else {
                null
            }
        }
        return listOf(
            TextReplacementSet(
                id = "unified-replacements",
                name = "Unified Replacements",
                enabled = true,
                ignoreCase = false,
                rules = rules,
            ),
        )
    }

    fun getTermsForProject(
        parsed: ParsedYamlDictionary,
        projectId: String? = null,
        projectName: String? = null,
    ): ResolvedVocabularyTerms {
        val hotwords = linkedSetOf<String>()
        val replacements = mutableListOf<TextReplacementRule>()

        fun collect(term: DictionaryTerm, index: Int) {
            val from = term.from?.trim().orEmpty()
            val to = term.to?.trim().orEmpty()
            if (term.isReplacement && from.isNotEmpty() && to.isNotEmpty()) {
                replacements += TextReplacementRule(id = "rep_$index", from = from, to = to)
                hotwords += to
            } else if (term.text.isNotBlank()) {
                hotwords += term.text.trim()
            }
        }

        parsed.globalTerms.forEachIndexed { idx, term -> collect(term, idx) }

        if (!projectId.isNullOrBlank() || !projectName.isNullOrBlank()) {
            val isTargetVoiceTyping = isVoiceTypingScope(projectId, projectName)
            val section = parsed.projects.firstOrNull { candidate ->
                if (isTargetVoiceTyping) {
                    isVoiceTypingScope(candidate.projectId, candidate.projectName)
                } else {
                    (!projectId.isNullOrBlank() && candidate.projectId == projectId) ||
                        (!projectName.isNullOrBlank() &&
                            candidate.projectName.equals(projectName, ignoreCase = true))
                }
            }
            section?.terms?.forEachIndexed { idx, term -> collect(term, parsed.globalTerms.size + idx) }
        }

        val ruleSets = if (replacements.isEmpty()) {
            emptyList()
        } else {
            listOf(
                TextReplacementSet(
                    id = "resolved-replacements",
                    name = "Resolved Replacements",
                    enabled = true,
                    ignoreCase = false,
                    rules = replacements,
                ),
            )
        }
        val list = hotwords.toList()
        return ResolvedVocabularyTerms(
            hotwords = list,
            hotwordsText = list.joinToString("\n").takeIf { it.isNotBlank() },
            replacementRuleSets = ruleSets,
        )
    }

    private fun buildTerm(input: DictionaryTermInput): DictionaryTerm? =
        if (input.isReplacement) {
            val from = input.from.trim()
            val to = input.to.trim()
            if (from.isEmpty() || to.isEmpty()) null
            else DictionaryTerm(raw = "- $from -> $to", text = to, from = from, to = to, isReplacement = true)
        } else {
            val formatted = formatHotwordWithWeight(input.text, input.weight)
            if (formatted.isEmpty()) null
            else DictionaryTerm(raw = "- $formatted", text = formatted, isReplacement = false)
        }

    private fun isSameTerm(a: DictionaryTerm, b: DictionaryTerm): Boolean {
        if (a.isReplacement != b.isReplacement) return false
        return if (a.isReplacement) {
            a.from.orEmpty().equals(b.from.orEmpty(), ignoreCase = true)
        } else {
            extractHotwordWeight(a.text).first.equals(extractHotwordWeight(b.text).first, ignoreCase = true)
        }
    }

    private fun matchesTarget(term: DictionaryTerm, target: DictionaryTermTarget): Boolean {
        if (target.line != null && target.line > 0 && term.line == target.line) return true
        if (!target.raw.isNullOrBlank() && term.raw.trim() == target.raw.trim()) return true
        if (term.isReplacement != target.isReplacement) return false
        return if (term.isReplacement) {
            term.from.orEmpty().trim() == target.from.orEmpty().trim() &&
                term.to.orEmpty().trim() == target.to.orEmpty().trim()
        } else {
            term.text.trim() == target.text.trim()
        }
    }

    private fun upsertProjectTerm(
        parsed: ParsedYamlDictionary,
        projectId: String,
        projectName: String,
        term: DictionaryTerm,
    ): ParsedYamlDictionary {
        val isVoice = isVoiceTypingScope(projectId, projectName)
        val index = parsed.projects.indexOfFirst { section ->
            if (isVoice) isVoiceTypingScope(section.projectId, section.projectName)
            else section.projectId == projectId || section.projectName.equals(projectName, ignoreCase = true)
        }
        val nextProjects = parsed.projects.toMutableList()
        if (index >= 0) {
            val existing = nextProjects[index]
            val filtered = existing.terms.filterNot { isSameTerm(it, term) }
            nextProjects[index] = existing.copy(
                projectId = projectId,
                projectName = projectName,
                terms = filtered + term,
            )
        } else {
            nextProjects += DictionaryProjectSection(
                projectId = projectId,
                projectName = projectName,
                terms = listOf(term),
            )
        }
        return parsed.copy(projects = nextProjects)
    }

    private fun removeProjectTerm(
        parsed: ParsedYamlDictionary,
        projectId: String,
        projectName: String,
        target: DictionaryTermTarget,
    ): ParsedYamlDictionary {
        val isVoice = isVoiceTypingScope(projectId, projectName)
        val nextProjects = parsed.projects.mapNotNull { section ->
            val matchesSection = if (isVoice) {
                isVoiceTypingScope(section.projectId, section.projectName)
            } else {
                section.projectId == projectId || section.projectName.equals(projectName, ignoreCase = true)
            }
            if (!matchesSection) {
                section
            } else {
                val remaining = section.terms.filterNot { matchesTarget(it, target) }
                if (remaining.isEmpty()) null else section.copy(terms = remaining)
            }
        }
        return parsed.copy(projects = nextProjects)
    }

    private fun formatParsed(parsed: ParsedYamlDictionary): String {
        val lines = mutableListOf<String>()
        lines += "# Global Vocabulary & Replacements"
        if (parsed.globalTerms.isEmpty() && parsed.projects.isEmpty()) {
            lines += "# - Sona"
            lines += "# - DeepSeek"
            lines += "# - 苦伯内提斯 -> Kubernetes"
            return lines.joinToString("\n")
        }
        parsed.globalTerms.forEach { lines += formatTermLine(it, indent = "") }
        if (parsed.projects.isNotEmpty()) {
            lines += ""
            lines += "# Project Specific Terms & Replacements"
            lines += "projects:"
            parsed.projects.forEach { section ->
                val isVoice = isVoiceTypingScope(section.projectId, section.projectName)
                lines += when {
                    isVoice -> "  $VOICE_TYPING_SCOPE_NAME (id:$VOICE_TYPING_SCOPE_ID):"
                    !section.projectId.isNullOrBlank() -> "  ${section.projectName} (id:${section.projectId}):"
                    else -> "  ${section.projectName}:"
                }
                section.terms.forEach { lines += formatTermLine(it, indent = "    ") }
            }
        }
        return lines.joinToString("\n")
    }
}
