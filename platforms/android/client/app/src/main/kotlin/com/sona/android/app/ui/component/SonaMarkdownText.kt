package com.sona.android.app.ui.component

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.DisableSelection
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.LinkInteractionListener
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import com.sona.android.application.settings.ReadingPreferences
import java.net.URI

internal enum class MarkdownTableAlign { LEFT, CENTER, RIGHT }

internal sealed interface MarkdownBlock {
    data class Heading(val level: Int, val text: String) : MarkdownBlock
    data class BulletItem(val text: String, val indentLevel: Int = 0) : MarkdownBlock
    data class OrderedItem(val marker: String, val text: String, val indentLevel: Int = 0) : MarkdownBlock
    data class Blockquote(val text: String) : MarkdownBlock
    data class CodeBlock(val code: String, val language: String? = null) : MarkdownBlock
    data class Table(
        val headers: List<String>,
        val alignments: List<MarkdownTableAlign?>,
        val rows: List<List<String>>,
    ) : MarkdownBlock
    data object HorizontalRule : MarkdownBlock
    data class Paragraph(val text: String) : MarkdownBlock
}

private val ORDERED_LIST_REGEX = Regex("^(\\d{1,3}[.)])\\s+(.*)$")
private val ATX_HEADING_PREFIX_REGEX = Regex("^(#{1,6})(?:[ \\t]+(.*))?$")
private val TRAILING_HASH_REGEX = Regex("[ \\t]+#+$")
private val HR_REGEX = Regex("^\\s*([-*_])(?:\\s*\\1){2,}\\s*$")
private val TABLE_SEPARATOR_CELL_REGEX = Regex("^:?-{1,}:?$")
private const val MAX_INLINE_DEPTH = 8

private fun parseAtxHeading(trimmedStart: String): Pair<Int, String>? {
    val match = ATX_HEADING_PREFIX_REGEX.matchEntire(trimmedStart) ?: return null
    val rawRest = match.groupValues[2].trim()
    if (rawRest.isEmpty()) return null
    val text = rawRest.replace(TRAILING_HASH_REGEX, "").trim()
    if (text.isEmpty()) return null
    return match.groupValues[1].length.coerceIn(1, 3) to text
}

private fun splitTableCells(line: String): List<String>? {
    val trimmed = line.trim()
    if (!trimmed.contains('|')) return null
    val cells = mutableListOf<String>()
    val current = StringBuilder()
    var inCode = false
    var i = 0
    while (i < trimmed.length) {
        val ch = trimmed[i]
        if (ch == '\\' && !inCode && i + 1 < trimmed.length) {
            if (trimmed[i + 1] == '|') {
                current.append('|')
                i += 2
                continue
            }
            if (trimmed[i + 1] == '`') {
                current.append("\\`")
                i += 2
                continue
            }
        }
        if (ch == '`') {
            inCode = !inCode
            current.append(ch)
            i += 1
            continue
        }
        if (ch == '|' && !inCode) {
            cells += current.toString().trim()
            current.clear()
            i += 1
            continue
        }
        current.append(ch)
        i += 1
    }
    cells += current.toString().trim()
    if (trimmed.startsWith('|') && cells.isNotEmpty() && cells.first().isEmpty()) {
        cells.removeAt(0)
    }
    if (trimmed.endsWith('|') && !trimmed.endsWith("\\|") && cells.isNotEmpty() && cells.last().isEmpty()) {
        cells.removeAt(cells.lastIndex)
    }
    return cells.takeIf { it.size >= 2 }
}

private fun parseTableAlignments(line: String, expectedCols: Int): List<MarkdownTableAlign?>? {
    val cells = splitTableCells(line) ?: return null
    if (cells.size != expectedCols) return null
    return cells.map { cell ->
        if (!TABLE_SEPARATOR_CELL_REGEX.matches(cell)) return null
        val startsColon = cell.startsWith(':')
        val endsColon = cell.endsWith(':')
        when {
            startsColon && endsColon -> MarkdownTableAlign.CENTER
            endsColon -> MarkdownTableAlign.RIGHT
            startsColon -> MarkdownTableAlign.LEFT
            else -> null
        }
    }
}

private fun isTableInterruptingLine(rawLine: String): Boolean {
    val trimmedStart = rawLine.trimStart()
    if (trimmedStart.takeWhile { it == '`' }.length >= 3) return true
    if (trimmedStart.startsWith(">")) return true
    if (HR_REGEX.matches(rawLine)) return true
    if (parseAtxHeading(trimmedStart) != null) return true
    if (
        trimmedStart.startsWith("- ") ||
        trimmedStart.startsWith("* ") ||
        trimmedStart.startsWith("+ ") ||
        trimmedStart.startsWith("• ") ||
        ORDERED_LIST_REGEX.matches(trimmedStart)
    ) return true
    return false
}

internal fun parseMarkdownBlocks(markdown: String): List<MarkdownBlock> {
    if (markdown.isBlank()) return emptyList()
    val lines = markdown.replace("\r\n", "\n").replace('\r', '\n').split('\n')
    val blocks = mutableListOf<MarkdownBlock>()
    val paragraphLines = mutableListOf<String>()
    val quoteLines = mutableListOf<String>()
    var inCodeBlock = false
    var openingFenceLen = 0
    var codeLang: String? = null
    val codeLines = mutableListOf<String>()

    fun flushParagraph() {
        if (paragraphLines.isNotEmpty()) {
            blocks += MarkdownBlock.Paragraph(paragraphLines.joinToString("\n"))
            paragraphLines.clear()
        }
    }

    fun flushQuote() {
        if (quoteLines.isNotEmpty()) {
            blocks += MarkdownBlock.Blockquote(quoteLines.joinToString("\n"))
            quoteLines.clear()
        }
    }

    var idx = 0
    while (idx < lines.size) {
        val rawLine = lines[idx]
        val trimmedStart = rawLine.trimStart()
        val backtickCount = trimmedStart.takeWhile { it == '`' }.length
        if (inCodeBlock) {
            val isClosingFence = backtickCount >= openingFenceLen &&
                trimmedStart.drop(backtickCount).isBlank()
            if (isClosingFence) {
                blocks += MarkdownBlock.CodeBlock(
                    code = codeLines.joinToString("\n"),
                    language = codeLang,
                )
                codeLines.clear()
                codeLang = null
                openingFenceLen = 0
                inCodeBlock = false
            } else {
                codeLines += rawLine
            }
            idx += 1
            continue
        }

        if (backtickCount >= 3) {
            flushParagraph()
            flushQuote()
            inCodeBlock = true
            openingFenceLen = backtickCount
            codeLang = trimmedStart.drop(backtickCount).trim().takeIf(String::isNotEmpty)
            idx += 1
            continue
        }

        if (rawLine.isBlank()) {
            flushParagraph()
            flushQuote()
            idx += 1
            continue
        }

        if (trimmedStart.startsWith(">")) {
            flushParagraph()
            val quoteText = trimmedStart.removePrefix(">").removePrefix(" ")
            quoteLines += quoteText
            idx += 1
            continue
        } else {
            flushQuote()
        }

        if (HR_REGEX.matches(rawLine)) {
            flushParagraph()
            blocks += MarkdownBlock.HorizontalRule
            idx += 1
            continue
        }

        parseAtxHeading(trimmedStart)?.let { (level, text) ->
            flushParagraph()
            blocks += MarkdownBlock.Heading(level = level, text = text)
            idx += 1
            continue
        }

        if (idx + 1 < lines.size) {
            val headerCells = splitTableCells(rawLine)
            if (headerCells != null) {
                val alignments = parseTableAlignments(lines[idx + 1], headerCells.size)
                if (alignments != null) {
                    flushParagraph()
                    val rows = mutableListOf<List<String>>()
                    idx += 2
                    while (idx < lines.size && lines[idx].isNotBlank()) {
                        if (isTableInterruptingLine(lines[idx])) {
                            break
                        }
                        val rowCells = splitTableCells(lines[idx]) ?: break
                        rows += headerCells.indices.map { colIdx -> rowCells.getOrElse(colIdx) { "" } }
                        idx += 1
                    }
                    blocks += MarkdownBlock.Table(headers = headerCells, alignments = alignments, rows = rows)
                    continue
                }
            }
        }

        val indentWidth = computeLeadingIndentColumns(rawLine, trimmedStart.length)
        val indentLevel = (indentWidth / 2).coerceIn(0, 3)

        val bulletBody = when {
            trimmedStart.startsWith("- ") -> trimmedStart.drop(2)
            trimmedStart.startsWith("* ") -> trimmedStart.drop(2)
            trimmedStart.startsWith("+ ") -> trimmedStart.drop(2)
            trimmedStart.startsWith("• ") -> trimmedStart.drop(2)
            else -> null
        }
        if (bulletBody != null) {
            flushParagraph()
            blocks += MarkdownBlock.BulletItem(text = bulletBody.trimStart(), indentLevel = indentLevel)
            idx += 1
            continue
        }

        ORDERED_LIST_REGEX.matchEntire(trimmedStart)?.let { match ->
            flushParagraph()
            blocks += MarkdownBlock.OrderedItem(
                marker = match.groupValues[1],
                text = match.groupValues[2].trimStart(),
                indentLevel = indentLevel,
            )
            idx += 1
            continue
        }

        paragraphLines += rawLine.trimEnd()
        idx += 1
    }

    if (inCodeBlock && (codeLines.isNotEmpty() || codeLang != null)) {
        blocks += MarkdownBlock.CodeBlock(
            code = codeLines.joinToString("\n"),
            language = codeLang,
        )
    }
    flushParagraph()
    flushQuote()
    return blocks
}

private fun computeLeadingIndentColumns(rawLine: String, trimmedLength: Int): Int {
    val leadingCount = rawLine.length - trimmedLength
    var cols = 0
    for (idx in 0 until leadingCount) {
        cols += if (rawLine[idx] == '\t') 2 else 1
    }
    return cols
}

internal fun parseInlineMarkdown(
    text: String,
    codeBg: Color,
    linkColor: Color,
    linkInteractionListener: LinkInteractionListener? = null,
    depth: Int = 0,
): AnnotatedString = buildAnnotatedString {
    if (depth > MAX_INLINE_DEPTH) {
        append(text)
        return@buildAnnotatedString
    }
    val missedDelimiters = HashSet<String>()
    var i = 0
    while (i < text.length) {
        val ch = text[i]

        // Escaped character
        if (ch == '\\' && i + 1 < text.length && isEscapableMarkdownChar(text[i + 1])) {
            append(text[i + 1])
            i += 2
            continue
        }

        // Inline code span: `code`
        if (ch == '`') {
            val closeIdx = text.indexOf('`', startIndex = i + 1)
            if (closeIdx > i + 1) {
                val startOffset = length
                append(text.substring(i + 1, closeIdx))
                addStyle(
                    SpanStyle(
                        fontFamily = FontFamily.Monospace,
                        background = codeBg,
                        fontSize = 0.88.em,
                    ),
                    startOffset,
                    length,
                )
                i = closeIdx + 1
                continue
            }
        }

        // Emphasis / Strong: *, **, ***, _, __, ___
        if (ch == '*' || ch == '_') {
            var runLen = 1
            while (i + runLen < text.length && text[i + runLen] == ch) {
                runLen += 1
            }
            val isUnderscore = ch == '_'
            val canOpen = !isUnderscore || i == 0 || !text[i - 1].isLetterOrDigit()
            if (canOpen && i + runLen < text.length && !text[i + runLen].isWhitespace()) {
                val tryLengths = when {
                    runLen >= 3 -> intArrayOf(3, 2, 1)
                    runLen == 2 -> intArrayOf(2)
                    else -> intArrayOf(1)
                }
                var matched = false
                for (len in tryLengths) {
                    val delim = ch.toString().repeat(len)
                    if (delim in missedDelimiters) continue
                    val closeIdx = findClosingDelimiter(
                        text = text,
                        delimiter = delim,
                        startIndex = i + len,
                        requireNonAlnumAfter = isUnderscore,
                    )
                    if (closeIdx > i + len) {
                        val startOffset = length
                        append(
                            parseInlineMarkdown(
                                text = text.substring(i + len, closeIdx),
                                codeBg = codeBg,
                                linkColor = linkColor,
                                linkInteractionListener = linkInteractionListener,
                                depth = depth + 1,
                            ),
                        )
                        val style = when (len) {
                            3 -> SpanStyle(
                                fontWeight = FontWeight.Bold,
                                fontStyle = FontStyle.Italic,
                            )
                            2 -> SpanStyle(fontWeight = FontWeight.Bold)
                            else -> SpanStyle(fontStyle = FontStyle.Italic)
                        }
                        addStyle(style, startOffset, length)
                        i = closeIdx + len
                        matched = true
                        break
                    }
                    missedDelimiters.add(delim)
                }
                if (matched) continue
            }
            append(text.substring(i, i + runLen))
            i += runLen
            continue
        }

        // Strikethrough: ~~text~~
        if (
            text.startsWith("~~", i) &&
            "~~" !in missedDelimiters &&
            i + 2 < text.length &&
            !text[i + 2].isWhitespace()
        ) {
            val closeIdx = findClosingDelimiter(
                text = text,
                delimiter = "~~",
                startIndex = i + 2,
                requireNonAlnumAfter = false,
            )
            if (closeIdx > i + 2) {
                val startOffset = length
                append(
                    parseInlineMarkdown(
                        text = text.substring(i + 2, closeIdx),
                        codeBg = codeBg,
                        linkColor = linkColor,
                        linkInteractionListener = linkInteractionListener,
                        depth = depth + 1,
                    ),
                )
                addStyle(SpanStyle(textDecoration = TextDecoration.LineThrough), startOffset, length)
                i = closeIdx + 2
                continue
            }
            missedDelimiters.add("~~")
        }

        // Link: [label](url)
        if (ch == '[') {
            val parsedLink = tryParseLink(text, startIndex = i)
            if (parsedLink != null && isAllowedLinkScheme(parsedLink.url)) {
                val linkAnnotation = LinkAnnotation.Url(
                    url = parsedLink.url,
                    styles = TextLinkStyles(
                        style = SpanStyle(
                            color = linkColor,
                            textDecoration = TextDecoration.Underline,
                        ),
                    ),
                    linkInteractionListener = linkInteractionListener,
                )
                val startOffset = length
                append(
                    parseInlineMarkdown(
                        text = parsedLink.label,
                        codeBg = codeBg,
                        linkColor = linkColor,
                        linkInteractionListener = linkInteractionListener,
                        depth = depth + 1,
                    ),
                )
                addLink(linkAnnotation, startOffset, length)
                i = parsedLink.nextIndex
                continue
            }
        }

        append(ch)
        i += 1
    }
}

private data class ParsedLink(
    val label: String,
    val url: String,
    val nextIndex: Int,
)

private fun tryParseLink(text: String, startIndex: Int): ParsedLink? {
    var cursor = startIndex + 1
    while (cursor < text.length) {
        val c = text[cursor]
        when {
            c == '\\' && cursor + 1 < text.length && isEscapableMarkdownChar(text[cursor + 1]) -> {
                cursor += 2
            }
            c == '`' -> {
                val codeEnd = text.indexOf('`', startIndex = cursor + 1)
                cursor = if (codeEnd > cursor) codeEnd + 1 else cursor + 1
            }
            c == '[' -> {
                // Reject nested unclosed '[' inside label to avoid swallowing outer text.
                return null
            }
            c == ']' -> {
                if (cursor == startIndex + 1 || cursor + 1 >= text.length || text[cursor + 1] != '(') {
                    return null
                }
                val urlStart = cursor + 2
                var urlCursor = urlStart
                var depth = 1
                while (urlCursor < text.length && depth > 0) {
                    val uc = text[urlCursor]
                    when {
                        uc == '\\' && urlCursor + 1 < text.length && isEscapableMarkdownChar(text[urlCursor + 1]) -> {
                            urlCursor += 2
                        }
                        uc == '(' -> {
                            depth += 1
                            urlCursor += 1
                        }
                        uc == ')' -> {
                            depth -= 1
                            if (depth == 0) {
                                val label = text.substring(startIndex + 1, cursor)
                                val url = text.substring(urlStart, urlCursor).trim()
                                return if (url.isNotEmpty()) {
                                    ParsedLink(label = label, url = url, nextIndex = urlCursor + 1)
                                } else {
                                    null
                                }
                            }
                            urlCursor += 1
                        }
                        uc.isWhitespace() -> return null
                        else -> urlCursor += 1
                    }
                }
                return null
            }
            else -> cursor += 1
        }
    }
    return null
}

private fun isAllowedLinkScheme(url: String): Boolean {
    val trimmed = url.trim()
    if (trimmed.isEmpty() || trimmed.any { it.code <= 0x1F || it.code == 0x7F }) return false
    val lower = trimmed.lowercase()
    if (lower.startsWith("mailto:")) {
        val recipient = trimmed.substring("mailto:".length).trim()
        return recipient.isNotEmpty() && recipient.none { it.isWhitespace() || it == '<' || it == '>' }
    }
    val parsed = runCatching { URI(trimmed) }.getOrNull() ?: return false
    val scheme = parsed.scheme?.lowercase() ?: return false
    return (scheme == "https" || scheme == "http") && !parsed.host.isNullOrBlank()
}

private fun findClosingDelimiter(
    text: String,
    delimiter: String,
    startIndex: Int,
    requireNonAlnumAfter: Boolean,
): Int {
    var cursor = startIndex
    while (cursor <= text.length - delimiter.length) {
        val c = text[cursor]
        if (c == '\\' && cursor + 1 < text.length && isEscapableMarkdownChar(text[cursor + 1])) {
            cursor += 2
            continue
        }
        if (c == '`' && delimiter != "`") {
            val codeEnd = text.indexOf('`', startIndex = cursor + 1)
            if (codeEnd > cursor) {
                cursor = codeEnd + 1
                continue
            }
        }
        val delimChar = delimiter[0]
        if (c == delimChar && (delimChar == '*' || delimChar == '_')) {
            var runLen = 1
            while (cursor + runLen < text.length && text[cursor + runLen] == delimChar) {
                runLen += 1
            }
            val hasContent = cursor > startIndex
            val notPrecededBySpace = hasContent && !text[cursor - 1].isWhitespace()
            val afterRun = cursor + runLen
            val validBoundary = !requireNonAlnumAfter ||
                afterRun >= text.length ||
                !text[afterRun].isLetterOrDigit()
            if (notPrecededBySpace && validBoundary) {
                if (runLen == delimiter.length) {
                    return cursor
                }
                if (runLen == 3 && delimiter.length in 1..2) {
                    return cursor + (runLen - delimiter.length)
                }
            }
            cursor += runLen
            continue
        }
        if (text.startsWith(delimiter, cursor)) {
            val hasContent = cursor > startIndex
            val notPrecededBySpace = hasContent && !text[cursor - 1].isWhitespace()
            val afterIdx = cursor + delimiter.length
            val validBoundary = !requireNonAlnumAfter ||
                afterIdx >= text.length ||
                !text[afterIdx].isLetterOrDigit()
            if (notPrecededBySpace && validBoundary) {
                return cursor
            }
        }
        cursor += 1
    }
    return -1
}

private fun isEscapableMarkdownChar(ch: Char): Boolean = when (ch) {
    '\\', '`', '*', '_', '{', '}', '[', ']', '(', ')', '#', '+', '-', '.', '!', '~', '|' -> true
    else -> false
}

@Composable
internal fun SonaMarkdownText(
    markdown: String,
    readingPreferences: ReadingPreferences,
    modifier: Modifier = Modifier,
    textColor: Color = MaterialTheme.colorScheme.onSurface,
    selectable: Boolean = true,
) {
    val uriHandler = LocalUriHandler.current
    val linkInteractionListener = remember(uriHandler) {
        LinkInteractionListener { link ->
            val url = (link as? LinkAnnotation.Url)?.url ?: return@LinkInteractionListener
            if (isAllowedLinkScheme(url)) {
                runCatching { uriHandler.openUri(url) }
            }
        }
    }
    val blocks = remember(markdown) { parseMarkdownBlocks(markdown) }
    val scale = readingPreferences.textSize.scale
    val lineMult = readingPreferences.lineSpacing.multiplier
    val baseFontSize = 15.5.sp * scale
    val bodyStyle = MaterialTheme.typography.bodyLarge.copy(
        fontSize = baseFontSize,
        lineHeight = baseFontSize * lineMult,
        color = textColor,
    )
    val codeBg = MaterialTheme.colorScheme.surfaceContainerHighest
    val linkColor = MaterialTheme.colorScheme.primary
    val inlineByIndex = remember(blocks, codeBg, linkColor, linkInteractionListener) {
        blocks.map { block ->
            when (block) {
                is MarkdownBlock.Heading -> parseInlineMarkdown(block.text, codeBg, linkColor, linkInteractionListener)
                is MarkdownBlock.Paragraph -> parseInlineMarkdown(block.text, codeBg, linkColor, linkInteractionListener)
                is MarkdownBlock.BulletItem -> parseInlineMarkdown(block.text, codeBg, linkColor, linkInteractionListener)
                is MarkdownBlock.OrderedItem -> parseInlineMarkdown(block.text, codeBg, linkColor, linkInteractionListener)
                is MarkdownBlock.Blockquote -> parseInlineMarkdown(block.text, codeBg, linkColor, linkInteractionListener)
                is MarkdownBlock.CodeBlock, is MarkdownBlock.Table, MarkdownBlock.HorizontalRule -> null
            }
        }
    }

    val renderBlocks: @Composable (Modifier) -> Unit = { columnModifier ->
        Column(
            modifier = columnModifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            blocks.forEachIndexed { index, block ->
                val styled = inlineByIndex.getOrNull(index)
                when (block) {
                    is MarkdownBlock.Heading -> {
                        val headingFontSize = when (block.level) {
                            1 -> 20.sp * scale
                            2 -> 18.sp * scale
                            else -> 16.5.sp * scale
                        }
                        Text(
                            text = styled ?: AnnotatedString(block.text),
                            style = MaterialTheme.typography.titleMedium.copy(
                                fontSize = headingFontSize,
                                lineHeight = headingFontSize * 1.35f,
                                fontWeight = FontWeight.Bold,
                                color = textColor,
                            ),
                            modifier = Modifier.padding(top = 4.dp),
                        )
                    }

                    is MarkdownBlock.Paragraph -> {
                        Text(
                            text = styled ?: AnnotatedString(block.text),
                            style = bodyStyle,
                        )
                    }

                    is MarkdownBlock.BulletItem -> {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(start = (block.indentLevel * 14).dp),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            DisableSelection {
                                Text(
                                    text = "•",
                                    style = bodyStyle.copy(
                                        fontWeight = FontWeight.Bold,
                                        color = MaterialTheme.colorScheme.primary,
                                    ),
                                )
                            }
                            Text(
                                text = styled ?: AnnotatedString(block.text),
                                style = bodyStyle,
                                modifier = Modifier.weight(1f),
                            )
                        }
                    }

                    is MarkdownBlock.OrderedItem -> {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(start = (block.indentLevel * 14).dp),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            DisableSelection {
                                Text(
                                    text = block.marker,
                                    style = bodyStyle.copy(
                                        fontWeight = FontWeight.SemiBold,
                                        fontFeatureSettings = "tnum",
                                        color = MaterialTheme.colorScheme.primary,
                                    ),
                                )
                            }
                            Text(
                                text = styled ?: AnnotatedString(block.text),
                                style = bodyStyle,
                                modifier = Modifier.weight(1f),
                            )
                        }
                    }

                    is MarkdownBlock.Blockquote -> {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(IntrinsicSize.Min),
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Box(
                                modifier = Modifier
                                    .width(3.dp)
                                    .fillMaxHeight()
                                    .background(
                                        color = MaterialTheme.colorScheme.primary.copy(alpha = 0.55f),
                                        shape = RoundedCornerShape(2.dp),
                                    ),
                            )
                            Text(
                                text = styled ?: AnnotatedString(block.text),
                                style = bodyStyle.copy(
                                    color = textColor.copy(alpha = 0.78f),
                                ),
                                modifier = Modifier.weight(1f),
                            )
                        }
                    }

                    is MarkdownBlock.CodeBlock -> {
                        key(index) {
                            Surface(
                                shape = RoundedCornerShape(12.dp),
                                color = codeBg,
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                Text(
                                    text = block.code,
                                    style = MaterialTheme.typography.bodyMedium.copy(
                                        fontFamily = FontFamily.Monospace,
                                        fontSize = 13.sp * scale,
                                        lineHeight = (13.sp * scale) * 1.45f,
                                        color = MaterialTheme.colorScheme.onSurface,
                                    ),
                                    modifier = Modifier
                                        .horizontalScroll(rememberScrollState())
                                        .padding(12.dp),
                                )
                            }
                        }
                    }

                    is MarkdownBlock.Table -> {
                        key(index) {
                            Surface(
                                shape = RoundedCornerShape(12.dp),
                                color = MaterialTheme.colorScheme.surfaceContainerLow,
                                border = BorderStroke(
                                    0.8.dp,
                                    MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.65f),
                                ),
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                Column(
                                    modifier = Modifier
                                        .horizontalScroll(rememberScrollState()),
                                ) {
                                    Row(
                                        modifier = Modifier
                                            .background(MaterialTheme.colorScheme.surfaceContainerHighest.copy(alpha = 0.65f))
                                            .padding(vertical = 8.dp, horizontal = 4.dp),
                                    ) {
                                        block.headers.forEachIndexed { colIdx, header ->
                                            val align = when (block.alignments.getOrNull(colIdx)) {
                                                MarkdownTableAlign.CENTER -> TextAlign.Center
                                                MarkdownTableAlign.RIGHT -> TextAlign.End
                                                else -> TextAlign.Start
                                            }
                                            Text(
                                                text = parseInlineMarkdown(header, codeBg, linkColor, linkInteractionListener),
                                                style = bodyStyle.copy(
                                                    fontSize = 14.sp * scale,
                                                    fontWeight = FontWeight.SemiBold,
                                                    textAlign = align,
                                                ),
                                                modifier = Modifier
                                                    .widthIn(min = 96.dp, max = 220.dp)
                                                    .padding(horizontal = 10.dp),
                                            )
                                        }
                                    }
                                    block.rows.forEach { row ->
                                        HorizontalDivider(
                                            thickness = 0.6.dp,
                                            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f),
                                        )
                                        Row(
                                            modifier = Modifier.padding(vertical = 8.dp, horizontal = 4.dp),
                                        ) {
                                            row.forEachIndexed { colIdx, cell ->
                                                val align = when (block.alignments.getOrNull(colIdx)) {
                                                    MarkdownTableAlign.CENTER -> TextAlign.Center
                                                    MarkdownTableAlign.RIGHT -> TextAlign.End
                                                    else -> TextAlign.Start
                                                }
                                                Text(
                                                    text = parseInlineMarkdown(cell, codeBg, linkColor, linkInteractionListener),
                                                    style = bodyStyle.copy(
                                                        fontSize = 14.sp * scale,
                                                        textAlign = align,
                                                    ),
                                                    modifier = Modifier
                                                        .widthIn(min = 96.dp, max = 220.dp)
                                                        .padding(horizontal = 10.dp),
                                                )
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    MarkdownBlock.HorizontalRule -> {
                        HorizontalDivider(
                            thickness = 0.8.dp,
                            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.55f),
                            modifier = Modifier.padding(vertical = 4.dp),
                        )
                    }
                }
            }
        }
    }

    if (selectable) {
        SelectionContainer(modifier = modifier) {
            renderBlocks(Modifier)
        }
    } else {
        renderBlocks(modifier)
    }
}
