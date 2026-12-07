package com.sona.android.application.vocabulary

/**
 * Pure-Kotlin codec matching Desktop `yamlDictionaryParser.ts` so `dictionaryContent`
 * round-trips cleanly with Desktop across sync (`VocabularySet` / `VocabularyRule` & YAML text).
 */
object YamlDictionaryCodec {
    private val ARROW_REGEX = Regex("\\s*(?:=>|->)\\s*")
    private val PROJECT_HEADER_PARSE_REGEX =
        Regex("^(\\s{1,4})(?:[\"']?(.*?)[\"']?)(?:\\s*\\((?:id:)?([a-zA-Z0-9_-]+)\\))?\\s*:\\s*$")
    private val PROJECT_HEADER_VALIDATE_REGEX =
        Regex("^(\\s{1,4})(?:[\"']?(.*?)[\"']?)(?:\\s*\\((?:id:)?([a-zA-Z0-9_-]+)\\))?\\s*(:?)\\s*$")
    private val HOTWORD_WEIGHT_REGEX = Regex("^(.*?)\\s+:([0-9]+(?:\\.[0-9]+)?)$")

    fun isVoiceTypingScopeId(id: String?): Boolean {
        val normalized = id?.trim()?.lowercase().orEmpty()
        return normalized == VOICE_TYPING_SCOPE_ID || normalized == "voice_typing"
    }

    fun isVoiceTypingScopeName(name: String?): Boolean {
        val trimmed = name?.trim().orEmpty()
        if (trimmed.isEmpty()) return false
        val normalized = trimmed.lowercase()
        return normalized == "voice typing" ||
            normalized == "voice-typing" ||
            normalized == "voice_typing" ||
            trimmed == "语音输入" ||
            trimmed == "语音输入法" ||
            trimmed == "語音輸入" ||
            trimmed == "音声入力" ||
            trimmed == "음성 입력" ||
            trimmed == "음성입력"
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

    fun stripHotwordWeights(hotwords: List<String>): List<String> =
        hotwords
            .flatMap { it.replace("\r\n", "\n").replace("\r", "\n").split("\n") }
            .mapNotNull { line ->
                val trimmed = line.trim()
                if (trimmed.isEmpty()) null else extractHotwordWeight(trimmed).first.takeIf { it.isNotEmpty() }
            }
            .distinct()

    fun formatHotwordWithWeight(word: String, weight: Double?): String {
        val trimmed = word.replace("\r", " ").replace("\n", " ").trim()
        if (trimmed.isEmpty()) return ""
        if (weight != null && weight.isFinite() && weight > 0.0) {
            val oneDecimal = "%.1f".format(java.util.Locale.US, weight)
            val formatted = if (oneDecimal == "0.0") {
                "%.2f".format(java.util.Locale.US, weight)
            } else {
                oneDecimal
            }
            return "$trimmed :$formatted"
        }
        return trimmed
    }

    fun parse(
        content: String,
        knownProjects: List<KnownProjectRef> = emptyList(),
    ): ParsedYamlDictionary {
        val normalizedContent = normalizeNewlines(content)
        if (normalizedContent.isBlank()) return ParsedYamlDictionary()
        val lines = normalizedContent.split("\n")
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
                val projectHeaderMatch = PROJECT_HEADER_PARSE_REGEX.find(rawLine)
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
                if (!trimmed.startsWith("-")) {
                    currentProject = null
                }
                continue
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
        val arrowCount = ARROW_REGEX.findAll(content).count()
        if (arrowCount > 1) return null
        if (arrowCount == 1) {
            val parts = content.split(ARROW_REGEX, limit = 2)
            val from = parts.getOrNull(0)?.trim().orEmpty()
            val to = parts.getOrNull(1)?.trim().orEmpty()
            if (from.isEmpty() || to.isEmpty()) return null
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
        val normalizedContent = normalizeNewlines(content)
        if (normalizedContent.isBlank()) return emptyList()
        val diagnostics = mutableListOf<DictionaryDiagnostic>()
        val lines = normalizedContent.split("\n")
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
                val match = PROJECT_HEADER_VALIDATE_REGEX.find(rawLine)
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
                    currentProjectKey = if (hasColon) {
                        rawName.ifEmpty { explicitId ?: "unknown" }
                    } else {
                        "__invalid_header_$lineNum"
                    }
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
        val content = trimmedLine.removePrefix("-").trim()
        if (content.isEmpty()) {
            diagnostics += DictionaryDiagnostic(
                line = lineNum,
                message = "Empty list item.",
                severity = DictionaryDiagnosticSeverity.WARNING,
            )
            return
        }
        val arrowCount = ARROW_REGEX.findAll(content).count()
        if (arrowCount > 1) {
            diagnostics += DictionaryDiagnostic(
                line = lineNum,
                message = "Multiple replacement arrows found. Only one \"->\" or \"=>\" is allowed per line.",
                severity = DictionaryDiagnosticSeverity.ERROR,
            )
            return
        }
        if (arrowCount == 1) {
            val parts = content.split(ARROW_REGEX, limit = 2)
            val from = parts.getOrNull(0)?.trim().orEmpty()
            val to = parts.getOrNull(1)?.trim().orEmpty()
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
            return
        }
        val key = "hw:${content.lowercase()}"
        if (!seenSet.add(key)) {
            diagnostics += DictionaryDiagnostic(
                line = lineNum,
                message = "Duplicate hotword \"$content\"",
                severity = DictionaryDiagnosticSeverity.WARNING,
            )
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
        val globalReplacements = linkedSetOf<Pair<String, String>>()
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

    fun syncGlobalTerms(
        existingContent: String,
        hotwordSets: List<HotwordRuleSet>,
        textReplacementSets: List<TextReplacementSet>,
    ): String {
        val parsed = parse(existingContent)
        val lines = mutableListOf<String>()
        lines += "# Global Vocabulary & Replacements"

        val globalWords = linkedSetOf<String>()
        hotwordSets.forEach { set ->
            set.rules.forEach { rule ->
                rule.text.trim().takeIf { it.isNotEmpty() }?.let(globalWords::add)
            }
        }
        val globalReplacements = linkedSetOf<Pair<String, String>>()
        textReplacementSets.forEach { set ->
            set.rules.forEach { rule ->
                val from = rule.from.trim()
                val to = rule.to.trim()
                if (from.isNotEmpty() && to.isNotEmpty()) {
                    globalReplacements += from to to
                }
            }
        }

        if (globalWords.isEmpty() && globalReplacements.isEmpty()) {
            lines += "# - Sona"
            lines += "# - DeepSeek"
            lines += "# - 苦伯内提斯 -> Kubernetes"
        } else {
            globalWords.forEach { lines += "- $it" }
            globalReplacements.forEach { (from, to) -> lines += "- $from -> $to" }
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

    fun format(
        content: String,
        knownProjects: List<KnownProjectRef> = emptyList(),
    ): String {
        val normalizedContent = normalizeNewlines(content)
        val parsed = parse(normalizedContent, knownProjects)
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
                val resolvedName = if (!section.projectId.isNullOrBlank() && !isVoiceTyping) {
                    knownProjects.firstOrNull { it.id == section.projectId }?.name ?: section.projectName
                } else {
                    section.projectName
                }
                val header = when {
                    isVoiceTyping -> "  $VOICE_TYPING_SCOPE_NAME (id:$VOICE_TYPING_SCOPE_ID):"
                    !section.projectId.isNullOrBlank() -> "  $resolvedName (id:${section.projectId}):"
                    else -> "  $resolvedName:"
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
        val normalizedContent = normalizeNewlines(content)
        val newTerm = buildTerm(input) ?: return normalizedContent
        val entry = formatTermContent(newTerm)
        val parsed = parse(normalizedContent, knownProjects)
        val isEssentiallyEmpty = normalizedContent.isBlank() ||
            normalizedContent.lines().all { line ->
                val t = line.trim()
                t.isEmpty() || t.startsWith("#")
            }

        if (scope is DictionaryScopeTarget.Global) {
            if (parsed.globalTerms.any { isSameTerm(it, newTerm) }) {
                return normalizedContent
            }
            if (isEssentiallyEmpty) {
                return "# Global Vocabulary & Replacements\n$entry"
            }
            val lines = normalizedContent.split("\n").toMutableList()
            val projectsIdx = lines.indexOfFirst { it.trim() == "projects:" || it.trim() == "projects" }
            if (projectsIdx >= 0) {
                val insertAt = if (projectsIdx > 0 && lines[projectsIdx - 1].trim().startsWith("#")) {
                    val beforeComment = projectsIdx - 1
                    if (beforeComment > 0 && lines[beforeComment - 1].isBlank()) beforeComment - 1 else beforeComment
                } else {
                    projectsIdx
                }
                lines.add(insertAt, entry)
                return lines.joinToString("\n")
            }
            return "${normalizedContent.trimEnd()}\n$entry"
        }

        val (targetId, targetName) = when (scope) {
            DictionaryScopeTarget.VoiceTyping -> VOICE_TYPING_SCOPE_ID to VOICE_TYPING_SCOPE_NAME
            is DictionaryScopeTarget.Project -> scope.id.trim() to scope.name.trim()
            DictionaryScopeTarget.Global -> return normalizedContent
        }
        val headerLine = formatProjectHeader(targetId, targetName)

        if (isEssentiallyEmpty) {
            return "# Global Vocabulary & Replacements\n\n# Project Specific Terms & Replacements\nprojects:\n$headerLine\n    $entry"
        }

        val existingProj = findProjectSection(parsed, targetId, targetName)
        val lines = normalizedContent.split("\n").toMutableList()
        if (existingProj != null) {
            if (existingProj.terms.any { isSameTerm(it, newTerm) }) {
                return normalizedContent
            }
            val insertAfterIdx = existingProj.terms.lastOrNull()?.line ?: existingProj.line
            lines.add(insertAfterIdx.coerceIn(0, lines.size), "    $entry")
            return lines.joinToString("\n")
        }

        val projectsIdx = lines.indexOfFirst { it.trim() == "projects:" || it.trim() == "projects" }
        if (projectsIdx < 0) {
            if (lines.lastOrNull()?.isNotBlank() == true) {
                lines += ""
            }
            lines += "# Project Specific Terms & Replacements"
            lines += "projects:"
        }
        lines += headerLine
        lines += "    $entry"
        return lines.joinToString("\n")
    }

    fun updateTerm(
        content: String,
        oldTarget: DictionaryTermTarget,
        newInput: DictionaryTermInput,
        scope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef> = emptyList(),
    ): String {
        val normalizedContent = normalizeNewlines(content)
        val newTerm = buildTerm(newInput) ?: return normalizedContent
        val parsed = parse(normalizedContent, knownProjects)
        val lines = normalizedContent.split("\n").toMutableList()
        val matched = when (scope) {
            DictionaryScopeTarget.Global -> parsed.globalTerms.firstOrNull { matchesTarget(it, oldTarget) }
            DictionaryScopeTarget.VoiceTyping -> findProjectSection(
                parsed,
                VOICE_TYPING_SCOPE_ID,
                VOICE_TYPING_SCOPE_NAME,
            )?.terms?.firstOrNull { matchesTarget(it, oldTarget) }
            is DictionaryScopeTarget.Project -> findProjectSection(
                parsed,
                scope.id.trim(),
                scope.name.trim(),
            )?.terms?.firstOrNull { matchesTarget(it, oldTarget) }
        }
        val lineNum = matched?.line ?: 0
        if (lineNum in 1..lines.size) {
            val indent = if (scope is DictionaryScopeTarget.Global) "" else "    "
            lines[lineNum - 1] = "$indent${formatTermContent(newTerm)}"
            return lines.joinToString("\n")
        }
        val removed = removeTerm(normalizedContent, oldTarget, scope, knownProjects)
        return addTerm(removed, newInput, scope, knownProjects)
    }

    fun removeTerm(
        content: String,
        target: DictionaryTermTarget,
        scope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef> = emptyList(),
    ): String {
        val normalizedContent = normalizeNewlines(content)
        val parsed = parse(normalizedContent, knownProjects)
        val lines = normalizedContent.split("\n").toMutableList()
        if (scope is DictionaryScopeTarget.Global) {
            val matched = parsed.globalTerms.firstOrNull { matchesTarget(it, target) } ?: return normalizedContent
            if (matched.line in 1..lines.size) {
                lines.removeAt(matched.line - 1)
            }
            return lines.joinToString("\n")
        }

        val (targetId, targetName) = when (scope) {
            DictionaryScopeTarget.VoiceTyping -> VOICE_TYPING_SCOPE_ID to VOICE_TYPING_SCOPE_NAME
            is DictionaryScopeTarget.Project -> scope.id.trim() to scope.name.trim()
            DictionaryScopeTarget.Global -> return normalizedContent
        }
        val section = findProjectSection(parsed, targetId, targetName) ?: return normalizedContent
        val matched = section.terms.firstOrNull { matchesTarget(it, target) } ?: return normalizedContent
        if (matched.line !in 1..lines.size) return normalizedContent

        lines.removeAt(matched.line - 1)
        if (section.terms.size == 1 && section.line in 1..lines.size) {
            lines.removeAt(section.line - 1)
            if (parsed.projects.size == 1) {
                val projectsIdx = lines.indexOfFirst { it.trim() == "projects:" || it.trim() == "projects" }
                if (projectsIdx >= 0) {
                    lines.removeAt(projectsIdx)
                    if (projectsIdx > 0 && lines[projectsIdx - 1].trim().startsWith("# Project")) {
                        lines.removeAt(projectsIdx - 1)
                        val blankIdx = projectsIdx - 2
                        if (blankIdx >= 0 && lines[blankIdx].isBlank()) {
                            lines.removeAt(blankIdx)
                        }
                    }
                }
            }
        }
        return lines.joinToString("\n")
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

    private fun formatTermContent(term: DictionaryTerm): String =
        formatTermLine(term, indent = "")

    private fun formatProjectHeader(projectId: String, projectName: String): String {
        val isVoice = isVoiceTypingScope(projectId, projectName)
        return when {
            isVoice -> "  $VOICE_TYPING_SCOPE_NAME (id:$VOICE_TYPING_SCOPE_ID):"
            projectId.isNotBlank() -> "  ${projectName.ifBlank { projectId }} (id:$projectId):"
            else -> "  ${projectName.ifBlank { "Unnamed Project" }}:"
        }
    }

    private fun findProjectSection(
        parsed: ParsedYamlDictionary,
        projectId: String,
        projectName: String,
    ): DictionaryProjectSection? {
        val isVoice = isVoiceTypingScope(projectId, projectName)
        return parsed.projects.firstOrNull { section ->
            if (isVoice) {
                isVoiceTypingScope(section.projectId, section.projectName)
            } else {
                (projectId.isNotBlank() && section.projectId == projectId) ||
                    (projectName.isNotBlank() && section.projectName.equals(projectName, ignoreCase = true))
            }
        }
    }

    private fun normalizeNewlines(content: String): String =
        content.replace("\r\n", "\n").replace("\r", "\n")

    private fun buildTerm(input: DictionaryTermInput): DictionaryTerm? =
        if (input.isReplacement) {
            val from = input.from.replace("\r", " ").replace("\n", " ").trim()
            val to = input.to.replace("\r", " ").replace("\n", " ").trim()
            if (from.isEmpty() || to.isEmpty()) null
            else DictionaryTerm(raw = "- $from -> $to", text = to, from = from, to = to, isReplacement = true)
        } else {
            val cleanedInput = input.text.replace("\r", " ").replace("\n", " ").trim()
            val (baseWord, embeddedWeight) = extractHotwordWeight(cleanedInput)
            val effectiveWeight = input.weight ?: embeddedWeight
            val formatted = formatHotwordWithWeight(baseWord, effectiveWeight)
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
}
