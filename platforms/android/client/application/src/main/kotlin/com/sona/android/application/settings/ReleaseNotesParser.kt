package com.sona.android.application.settings

import java.net.URI

private const val REPO_BASE_URL = "https://github.com/AirSodaz/sona"
private const val REPO_PR_BASE_URL = "$REPO_BASE_URL/pull/"
private val SHORT_SHA_REGEX = Regex("^[0-9a-f]{7,40}$", RegexOption.IGNORE_CASE)
private val NIGHTLY_META_COMMENT_REGEX = Regex("""<!--\s*sona-nightly:\s*([^>]+?)\s*-->""", RegexOption.IGNORE_CASE)
private val FULL_CHANGELOG_LINE_REGEX = Regex(
    """^[ \t\r]*\*\*Full Changelog\*\*:[ \t\r]*(https://github\.com/[^\s/]+/[^\s/]+/compare/([0-9a-fA-F]{7,40})\.\.\.([0-9a-fA-F]{7,40}))[ \t\r]*$""",
    RegexOption.MULTILINE,
)
private val REPO_COMPARE_PATH_REGEX =
    Regex("""^/AirSodaz/sona/compare/[0-9a-fA-F]{7,40}\.\.\.[0-9a-fA-F]{7,40}$""")
private val STRICT_SEMVER_TAG_REGEX =
    Regex("""^\d+\.\d+(?:\.\d+)?(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$""")
private val NIGHTLY_BUILD_NUMBER_REGEX = Regex("""-nightly\.(\d+)\b""", RegexOption.IGNORE_CASE)
private val FENCE_REGEX = Regex("""^[ ]{0,3}(`{3,}|~{3,})(.*)$""")
private val HEADING_REGEX = Regex("""^#{1,6}\s+(.+)$""")
private val BULLET_REGEX = Regex("""^[-*+]\s+(.+)$""")
private val HR_REGEX = Regex("""^---+$""")
private val PR_LINK_GROUP_PREFIX_REGEX = Regex("""^\((#\d+(?:\s*[,，]\s*#\d+)*)\)""")
private val PR_LINK_PART_REGEX = Regex("""(\s*[,，]\s*|#\d+)""")
private val LEADING_SCOPE_REGEX =
    Regex("""^\*\*([a-zA-Z0-9][a-zA-Z0-9._/,-]{0,31})(?::\*\*|\*\*:)\s+(.+)$""")
private val CANONICAL_BREAKING_REGEX = Regex("""^breaking(?:\s+changes?)?$""")
private val CANONICAL_FEATURES_REGEX = Regex("""^features?$""")
private val CANONICAL_FIXES_REGEX = Regex("""^(?:bug\s+)?fix(?:es|ed)?$""")
private val CANONICAL_PERFORMANCE_REGEX = Regex("""^perf(?:ormance)?(?:\s+improvements?)?$""")
private val CANONICAL_OTHER_REGEX = Regex("""^other(?:\s+changes)?$""")
private val MULTI_NEWLINE_REGEX = Regex("""\n{3,}""")
private val NIGHTLY_FALLBACK_PLACEHOLDER_REGEX =
    Regex("""^nightly build \d+\.\d+(?:\.\d+)?(?:-[0-9a-z.-]+)?$""")
private val STABLE_FALLBACK_PLACEHOLDER_REGEX =
    Regex("""^sona v\d+\.\d+(?:\.\d+)?(?:-[0-9a-z.-]+)?$""")

private val PLACEHOLDER_NOTES_EXACT = setOf(
    "see release page for details",
    "see release page for details.",
)

data class ReleaseNotesMetadata(
    val fromSha: String? = null,
    val toSha: String? = null,
    val fromBuild: Int? = null,
    val toBuild: Int? = null,
    val compareUrl: String? = null,
)

data class ParsedReleaseNotes(
    val cleanBody: String?,
    val meta: ReleaseNotesMetadata,
)

data class ReleaseCompareInfo(
    val url: String,
    val isCompareUrl: Boolean,
    val isSkipped: Boolean,
    val fromSha: String?,
    val toSha: String?,
)

enum class ReleaseNotesSectionKind {
    BREAKING,
    FEATURES,
    FIXES,
    PERFORMANCE,
    OTHER,
    DEFAULT,
}

sealed interface ReleaseNotesBlock {
    data class ListBlock(val items: List<String>) : ReleaseNotesBlock
    data class ParagraphBlock(val text: String) : ReleaseNotesBlock
    data class CodeBlock(val code: String) : ReleaseNotesBlock
}

data class ReleaseNotesSection(
    val heading: String?,
    val kind: ReleaseNotesSectionKind,
    val itemCount: Int,
    val blocks: List<ReleaseNotesBlock>,
)

sealed interface ReleaseNotesInline {
    data class Text(val text: String) : ReleaseNotesInline
    data class Bold(val text: String) : ReleaseNotesInline
    data class Code(val text: String) : ReleaseNotesInline
    data class Link(val label: String, val url: String) : ReleaseNotesInline
    data class PrLink(
        val number: String,
        val url: String,
        val displayText: String = "(#$number)",
    ) : ReleaseNotesInline
}

object ReleaseNotesParser {
    fun isSafeHttpsUrl(rawUrl: String): Boolean = runCatching {
        val uri = URI(rawUrl)
        uri.scheme.equals("https", ignoreCase = true) && !uri.host.isNullOrBlank()
    }.getOrDefault(false)

    fun isSafeGithubCompareUrl(rawUrl: String): Boolean = runCatching {
        val uri = URI(rawUrl)
        uri.scheme.equals("https", ignoreCase = true) &&
            uri.host.equals("github.com", ignoreCase = true) &&
            uri.rawUserInfo == null &&
            uri.port == -1 &&
            REPO_COMPARE_PATH_REGEX.matches(uri.rawPath.orEmpty()) &&
            uri.rawQuery == null &&
            uri.rawFragment == null
    }.getOrDefault(false)

    fun parseReleaseNotesMetadata(body: String?): ParsedReleaseNotes {
        if (body.isNullOrEmpty()) {
            return ParsedReleaseNotes(cleanBody = null, meta = ReleaseNotesMetadata())
        }

        var fromSha: String? = null
        var toSha: String? = null
        var fromBuild: Int? = null
        var toBuild: Int? = null
        var compareUrl: String? = null

        for (match in NIGHTLY_META_COMMENT_REGEX.findAll(body)) {
            val pairs = match.groupValues[1].trim().split(Regex("\\s+"))
            for (pair in pairs) {
                val eqIdx = pair.indexOf('=')
                if (eqIdx == -1) continue
                val key = pair.substring(0, eqIdx).trim().lowercase()
                val value = pair.substring(eqIdx + 1).trim()
                when (key) {
                    "from" -> if (fromSha == null) fromSha = normalizeHexSha(value)
                    "to" -> if (toSha == null) toSha = normalizeHexSha(value)
                    "from_build" -> if (fromBuild == null) fromBuild = parsePositiveInt(value)
                    "to_build" -> if (toBuild == null) toBuild = parsePositiveInt(value)
                }
            }
        }

        for (match in FULL_CHANGELOG_LINE_REGEX.findAll(body)) {
            val candidateUrl = match.groupValues[1]
            if (isSafeGithubCompareUrl(candidateUrl)) {
                if (compareUrl == null) compareUrl = candidateUrl
                if (fromSha == null) fromSha = normalizeHexSha(match.groupValues[2])
                if (toSha == null) toSha = normalizeHexSha(match.groupValues[3])
            }
        }

        if (compareUrl == null && fromSha != null && toSha != null && !shaMatches(fromSha, toSha)) {
            compareUrl = "$REPO_BASE_URL/compare/${shortSha(fromSha)}...${shortSha(toSha)}"
        }

        val stripped = stripHtmlComments(body)
            .replace(FULL_CHANGELOG_LINE_REGEX, "")
            .replace(MULTI_NEWLINE_REGEX, "\n\n")
            .trim()

        val meta = ReleaseNotesMetadata(
            fromSha = fromSha,
            toSha = toSha,
            fromBuild = fromBuild,
            toBuild = toBuild,
            compareUrl = compareUrl,
        )
        return ParsedReleaseNotes(
            cleanBody = if (isPlaceholderReleaseNotes(stripped)) null else stripped,
            meta = meta,
        )
    }

    fun sanitizeReleaseNotes(body: String?): String? = parseReleaseNotesMetadata(body).cleanBody

    fun prepareReleaseNotesForStorage(body: String?): String? {
        val trimmed = body?.trim().orEmpty()
        if (trimmed.isEmpty()) return null
        return if (sanitizeReleaseNotes(trimmed) != null) trimmed else null
    }

    fun extractNightlyBuildNumber(version: String?): String? {
        if (version.isNullOrBlank()) return null
        return NIGHTLY_BUILD_NUMBER_REGEX.find(version.trim())?.groupValues?.getOrNull(1)
    }

    fun getReleasePageUrlForVersion(
        version: String?,
        channel: AppUpdateChannel = AppUpdateChannel.STABLE,
        meta: ReleaseNotesMetadata? = null,
    ): String {
        if (channel == AppUpdateChannel.NIGHTLY) {
            if (meta?.compareUrl != null && isSafeGithubCompareUrl(meta.compareUrl)) {
                return meta.compareUrl
            }
            if (meta?.fromSha != null && meta.toSha != null && !shaMatches(meta.fromSha, meta.toSha)) {
                return "$REPO_BASE_URL/compare/${shortSha(meta.fromSha)}...${shortSha(meta.toSha)}"
            }
            if (meta?.toSha != null) {
                return "$REPO_BASE_URL/commit/${shortSha(meta.toSha)}"
            }
            return "$REPO_BASE_URL/releases/tag/nightly"
        }
        val clean = version?.trim()?.trimStart('v', 'V').orEmpty()
        if (clean.isNotEmpty() && STRICT_SEMVER_TAG_REGEX.matches(clean)) {
            return "$REPO_BASE_URL/releases/tag/v$clean"
        }
        return "$REPO_BASE_URL/releases/latest"
    }

    fun resolveReleaseCompareInfo(
        channel: AppUpdateChannel,
        targetVersion: String?,
        body: String?,
        baselineCommitSha: String? = null,
        baselineBuildNumber: String? = null,
    ): ReleaseCompareInfo {
        val (_, meta) = parseReleaseNotesMetadata(body)
        val defaultUrl = getReleasePageUrlForVersion(targetVersion, channel, meta)

        if (channel != AppUpdateChannel.NIGHTLY) {
            return ReleaseCompareInfo(
                url = defaultUrl,
                isCompareUrl = false,
                isSkipped = false,
                fromSha = null,
                toSha = null,
            )
        }

        val prevSha = normalizeHexSha(baselineCommitSha)
        val prevBuild = parsePositiveInt(baselineBuildNumber)
        val targetBuild = meta.toBuild ?: parsePositiveInt(extractNightlyBuildNumber(targetVersion))

        var isSkipped = false
        if (prevSha != null && meta.fromSha != null) {
            if (!shaMatches(prevSha, meta.fromSha) && (meta.toSha == null || !shaMatches(prevSha, meta.toSha))) {
                isSkipped = true
            }
        } else if (prevBuild != null && targetBuild != null && targetBuild - prevBuild > 1) {
            isSkipped = true
        }

        if (isSkipped && prevSha != null && meta.toSha != null && !shaMatches(prevSha, meta.toSha)) {
            return ReleaseCompareInfo(
                url = "$REPO_BASE_URL/compare/${shortSha(prevSha)}...${shortSha(meta.toSha)}",
                isCompareUrl = true,
                isSkipped = true,
                fromSha = shortSha(prevSha),
                toSha = shortSha(meta.toSha),
            )
        }

        if (meta.compareUrl != null && isSafeGithubCompareUrl(meta.compareUrl)) {
            return ReleaseCompareInfo(
                url = meta.compareUrl,
                isCompareUrl = true,
                isSkipped = isSkipped,
                fromSha = meta.fromSha?.let(::shortSha),
                toSha = meta.toSha?.let(::shortSha),
            )
        }

        if (meta.fromSha != null && meta.toSha != null && !shaMatches(meta.fromSha, meta.toSha)) {
            return ReleaseCompareInfo(
                url = "$REPO_BASE_URL/compare/${shortSha(meta.fromSha)}...${shortSha(meta.toSha)}",
                isCompareUrl = true,
                isSkipped = isSkipped,
                fromSha = shortSha(meta.fromSha),
                toSha = shortSha(meta.toSha),
            )
        }

        return ReleaseCompareInfo(
            url = defaultUrl,
            isCompareUrl = false,
            isSkipped = isSkipped,
            fromSha = meta.fromSha?.let(::shortSha),
            toSha = meta.toSha?.let(::shortSha),
        )
    }

    fun parseMarkdownSections(markdown: String): List<ReleaseNotesSection> {
        val sections = mutableListOf<ReleaseNotesSection>()
        val lines = markdown.split(Regex("""\r?\n"""))

        var currentHeading: String? = null
        var currentKind = ReleaseNotesSectionKind.DEFAULT
        var currentItemCount = 0
        var currentBlocks = mutableListOf<ReleaseNotesBlock>()
        var listItems = mutableListOf<String>()
        var paragraphLines = mutableListOf<String>()
        var fenceChar: Char? = null
        var fenceLen = 0
        var codeLines = mutableListOf<String>()

        fun flushList() {
            if (listItems.isNotEmpty()) {
                currentBlocks.add(ReleaseNotesBlock.ListBlock(listItems.toList()))
                currentItemCount += listItems.size
                listItems = mutableListOf()
            }
        }

        fun flushParagraph() {
            if (paragraphLines.isNotEmpty()) {
                currentBlocks.add(ReleaseNotesBlock.ParagraphBlock(paragraphLines.joinToString(" ")))
                currentItemCount += 1
                paragraphLines = mutableListOf()
            }
        }

        fun flushCode() {
            if (codeLines.isNotEmpty()) {
                currentBlocks.add(ReleaseNotesBlock.CodeBlock(codeLines.joinToString("\n")))
                currentItemCount += 1
                codeLines = mutableListOf()
            }
        }

        fun commitCurrent() {
            flushList()
            flushParagraph()
            flushCode()
            if (currentHeading != null || currentBlocks.isNotEmpty()) {
                sections.add(
                    ReleaseNotesSection(
                        heading = currentHeading,
                        kind = currentKind,
                        itemCount = currentItemCount,
                        blocks = currentBlocks.toList(),
                    ),
                )
            }
        }

        for (rawLine in lines) {
            val fenceMatch = FENCE_REGEX.matchEntire(rawLine)
            if (fenceChar != null) {
                if (fenceMatch != null &&
                    fenceMatch.groupValues[1].first() == fenceChar &&
                    fenceMatch.groupValues[1].length >= fenceLen &&
                    fenceMatch.groupValues[2].all { it == ' ' || it == '\t' }
                ) {
                    flushCode()
                    fenceChar = null
                    fenceLen = 0
                } else {
                    codeLines.add(rawLine)
                }
                continue
            }

            if (fenceMatch != null &&
                (fenceMatch.groupValues[1].first() != '`' || !fenceMatch.groupValues[2].contains('`'))
            ) {
                flushList()
                flushParagraph()
                fenceChar = fenceMatch.groupValues[1].first()
                fenceLen = fenceMatch.groupValues[1].length
                continue
            }

            val line = rawLine.trim()
            if (line.isEmpty()) {
                flushList()
                flushParagraph()
                continue
            }

            val headingMatch = HEADING_REGEX.matchEntire(line)
            if (headingMatch != null) {
                commitCurrent()
                val text = headingMatch.groupValues[1].trim()
                currentHeading = text
                currentKind = classifyHeading(text)
                currentItemCount = 0
                currentBlocks = mutableListOf()
                continue
            }

            val bulletMatch = BULLET_REGEX.matchEntire(line)
            if (bulletMatch != null) {
                flushParagraph()
                listItems.add(bulletMatch.groupValues[1].trim())
                continue
            }

            if (HR_REGEX.matches(line)) {
                flushList()
                flushParagraph()
                continue
            }

            flushList()
            paragraphLines.add(line)
        }

        commitCurrent()
        return sections
    }

    fun parseInlineTokens(text: String): List<ReleaseNotesInline> {
        val tokens = mutableListOf<ReleaseNotesInline>()
        val plain = StringBuilder()
        var i = 0

        fun flushPlain() {
            if (plain.isNotEmpty()) {
                tokens.add(ReleaseNotesInline.Text(plain.toString()))
                plain.clear()
            }
        }

        while (i < text.length) {
            val ch = text[i]

            if (ch == '[') {
                val link = parseInlineLinkAt(text, i)
                if (link != null) {
                    flushPlain()
                    if (isSafeHttpsUrl(link.href)) {
                        tokens.add(ReleaseNotesInline.Link(label = link.label, url = link.href))
                    } else {
                        tokens.add(ReleaseNotesInline.Text(link.label))
                    }
                    i = link.endIndex
                    continue
                }
            }

            if (ch == '*' && i + 1 < text.length && text[i + 1] == '*') {
                val end = text.indexOf("**", i + 2)
                if (end > i + 2) {
                    flushPlain()
                    tokens.add(ReleaseNotesInline.Bold(text.substring(i + 2, end)))
                    i = end + 2
                    continue
                }
            }

            if (ch == '`') {
                val end = text.indexOf('`', i + 1)
                if (end > i + 1) {
                    flushPlain()
                    tokens.add(ReleaseNotesInline.Code(text.substring(i + 1, end)))
                    i = end + 1
                    continue
                }
            }

            if (ch == '(' && i + 1 < text.length && text[i + 1] == '#') {
                val prGroupMatch = PR_LINK_GROUP_PREFIX_REGEX.find(text.substring(i))
                if (prGroupMatch != null) {
                    flushPlain()
                    val inner = prGroupMatch.groupValues[1]
                    val segments = PR_LINK_PART_REGEX.findAll(inner).map { it.value }.toList()
                    val prCount = segments.count { it.startsWith('#') }
                    if (prCount == 1) {
                        val prNumber = inner.substring(1)
                        tokens.add(
                            ReleaseNotesInline.PrLink(
                                number = prNumber,
                                url = "$REPO_PR_BASE_URL$prNumber",
                            ),
                        )
                    } else {
                        tokens.add(ReleaseNotesInline.Text("("))
                        for (segment in segments) {
                            if (segment.startsWith('#')) {
                                val prNumber = segment.substring(1)
                                tokens.add(
                                    ReleaseNotesInline.PrLink(
                                        number = prNumber,
                                        url = "$REPO_PR_BASE_URL$prNumber",
                                        displayText = "#$prNumber",
                                    ),
                                )
                            } else {
                                tokens.add(ReleaseNotesInline.Text(segment))
                            }
                        }
                        tokens.add(ReleaseNotesInline.Text(")"))
                    }
                    i += prGroupMatch.value.length
                    continue
                }
            }

            plain.append(ch)
            i += 1
        }

        flushPlain()
        return tokens
    }

    fun splitLeadingScope(item: String): Pair<String?, String> {
        val match = LEADING_SCOPE_REGEX.matchEntire(item.trim()) ?: return null to item
        return match.groupValues[1].trim() to match.groupValues[2]
    }

    fun isCanonicalSectionHeading(heading: String, kind: ReleaseNotesSectionKind): Boolean {
        val lower = heading.trim().lowercase()
        return when (kind) {
            ReleaseNotesSectionKind.BREAKING -> CANONICAL_BREAKING_REGEX.matches(lower)
            ReleaseNotesSectionKind.FEATURES -> CANONICAL_FEATURES_REGEX.matches(lower)
            ReleaseNotesSectionKind.FIXES -> CANONICAL_FIXES_REGEX.matches(lower)
            ReleaseNotesSectionKind.PERFORMANCE -> CANONICAL_PERFORMANCE_REGEX.matches(lower)
            ReleaseNotesSectionKind.OTHER -> CANONICAL_OTHER_REGEX.matches(lower)
            ReleaseNotesSectionKind.DEFAULT -> false
        }
    }

    fun classifyHeading(heading: String): ReleaseNotesSectionKind {
        val lower = heading.trim().lowercase()
        return when {
            Regex("""\bbreaking\b""").containsMatchIn(lower) -> ReleaseNotesSectionKind.BREAKING
            Regex("""\bfeatures?\b""").containsMatchIn(lower) -> ReleaseNotesSectionKind.FEATURES
            Regex("""\bfix(?:es|ed)?\b""").containsMatchIn(lower) -> ReleaseNotesSectionKind.FIXES
            Regex("""\bperf(?:ormance)?\b""").containsMatchIn(lower) -> ReleaseNotesSectionKind.PERFORMANCE
            Regex("""^other(?:\s+changes)?$""").matches(lower) -> ReleaseNotesSectionKind.OTHER
            else -> ReleaseNotesSectionKind.DEFAULT
        }
    }

    private data class ParsedInlineLink(
        val label: String,
        val href: String,
        val endIndex: Int,
    )

    private fun parseInlineLinkAt(text: String, startIndex: Int): ParsedInlineLink? {
        if (text[startIndex] != '[') return null
        val labelEnd = text.indexOf(']', startIndex + 1)
        if (labelEnd <= startIndex + 1 || labelEnd + 1 >= text.length || text[labelEnd + 1] != '(') {
            return null
        }
        val label = text.substring(startIndex + 1, labelEnd)
        var i = labelEnd + 2
        while (i < text.length && (text[i] == ' ' || text[i] == '\t')) {
            i += 1
        }
        val urlStart = i
        var parenDepth = 0
        while (i < text.length) {
            val ch = text[i]
            if (ch == '(') {
                parenDepth += 1
                i += 1
                continue
            }
            if (ch == ')') {
                if (parenDepth == 0) break
                parenDepth -= 1
                i += 1
                continue
            }
            if (ch == ' ' || ch == '\t' || ch == '\n' || ch == '\r') {
                break
            }
            i += 1
        }
        val href = text.substring(urlStart, i)
        if (href.isEmpty() || parenDepth != 0) return null

        while (i < text.length && (text[i] == ' ' || text[i] == '\t')) {
            i += 1
        }
        if (i < text.length && (text[i] == '"' || text[i] == '\'')) {
            val quote = text[i]
            i += 1
            while (i < text.length && text[i] != quote) {
                if (text[i] == '\\' && i + 1 < text.length) {
                    i += 2
                    continue
                }
                i += 1
            }
            if (i >= text.length || text[i] != quote) return null
            i += 1
            while (i < text.length && (text[i] == ' ' || text[i] == '\t')) {
                i += 1
            }
        }
        if (i >= text.length || text[i] != ')') return null
        return ParsedInlineLink(label = label, href = href, endIndex = i + 1)
    }

    private fun normalizeHexSha(raw: String?): String? {
        val trimmed = raw?.trim()?.lowercase() ?: return null
        return if (SHORT_SHA_REGEX.matches(trimmed)) trimmed else null
    }

    private fun shortSha(sha: String): String = sha.take(7)

    private fun shaMatches(a: String, b: String): Boolean =
        a == b || a.startsWith(b) || b.startsWith(a)

    private fun parsePositiveInt(raw: String?): Int? {
        val num = raw?.trim()?.toIntOrNull() ?: return null
        return if (num > 0) num else null
    }

    private fun isPlaceholderReleaseNotes(trimmed: String): Boolean {
        if (trimmed.isEmpty()) return true
        val lower = trimmed.lowercase()
        if (lower in PLACEHOLDER_NOTES_EXACT) return true
        if (lower.startsWith("nightly build from commit ")) return true
        if (lower.startsWith("automated nightly build from commit ")) return true
        if (lower.startsWith("(first nightly build,")) return true
        if (NIGHTLY_FALLBACK_PLACEHOLDER_REGEX.matches(lower)) return true
        if (STABLE_FALLBACK_PLACEHOLDER_REGEX.matches(lower)) return true
        return false
    }

    private fun stripHtmlComments(input: String): String {
        var result = input
        while (true) {
            val start = result.indexOf("<!--")
            if (start == -1) break
            val end = result.indexOf("-->", start + 4)
            if (end == -1) break
            result = result.substring(0, start) + result.substring(end + 3)
        }
        return result
    }
}
