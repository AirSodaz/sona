package com.sona.android.app.feature.library

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import androidx.core.content.FileProvider
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.settings.TranscriptDisplayMode
import java.io.File

internal data class TranscriptSearchMatch(
    val segmentIndex: Int,
    val segmentId: String,
    val inTranslation: Boolean,
    val startIndex: Int,
    val endIndex: Int,
)

private const val MAX_INLINE_SHARE_CHARS = 100_000

internal fun hasAnyTranslation(segments: List<TranscriptSegment>): Boolean =
    segments.any { !it.translation.isNullOrBlank() }

internal fun resolveEffectiveDisplayMode(
    segments: List<TranscriptSegment>,
    preferred: TranscriptDisplayMode,
): TranscriptDisplayMode =
    if (hasAnyTranslation(segments)) preferred else TranscriptDisplayMode.ORIGINAL

internal fun findTranscriptSearchMatches(
    segments: List<TranscriptSegment>,
    query: String,
    displayMode: TranscriptDisplayMode,
): List<TranscriptSearchMatch> {
    val needle = query.trim()
    if (needle.isEmpty() || segments.isEmpty()) return emptyList()

    val effectiveMode = resolveEffectiveDisplayMode(segments, displayMode)
    val matches = mutableListOf<TranscriptSearchMatch>()
    segments.forEachIndexed { index, segment ->
        when (effectiveMode) {
            TranscriptDisplayMode.ORIGINAL -> {
                collectMatchesInText(
                    text = segment.text,
                    needle = needle,
                    segmentIndex = index,
                    segmentId = segment.id,
                    inTranslation = false,
                    out = matches,
                )
            }

            TranscriptDisplayMode.TRANSLATION -> {
                val translation = segment.translation?.takeIf(String::isNotBlank)
                if (translation != null) {
                    collectMatchesInText(
                        text = translation,
                        needle = needle,
                        segmentIndex = index,
                        segmentId = segment.id,
                        inTranslation = true,
                        out = matches,
                    )
                } else {
                    collectMatchesInText(
                        text = segment.text,
                        needle = needle,
                        segmentIndex = index,
                        segmentId = segment.id,
                        inTranslation = false,
                        out = matches,
                    )
                }
            }

            TranscriptDisplayMode.BILINGUAL -> {
                collectMatchesInText(
                    text = segment.text,
                    needle = needle,
                    segmentIndex = index,
                    segmentId = segment.id,
                    inTranslation = false,
                    out = matches,
                )
                val translation = segment.translation?.takeIf(String::isNotBlank)
                if (translation != null) {
                    collectMatchesInText(
                        text = translation,
                        needle = needle,
                        segmentIndex = index,
                        segmentId = segment.id,
                        inTranslation = true,
                        out = matches,
                    )
                }
            }
        }
    }
    return matches
}

private fun collectMatchesInText(
    text: String,
    needle: String,
    segmentIndex: Int,
    segmentId: String,
    inTranslation: Boolean,
    out: MutableList<TranscriptSearchMatch>,
) {
    if (text.isEmpty()) return
    var cursor = 0
    while (cursor <= text.length - needle.length) {
        val found = text.indexOf(needle, startIndex = cursor, ignoreCase = true)
        if (found < 0) break
        val end = found + needle.length
        out += TranscriptSearchMatch(
            segmentIndex = segmentIndex,
            segmentId = segmentId,
            inTranslation = inTranslation,
            startIndex = found,
            endIndex = end,
        )
        cursor = end
    }
}

/**
 * Counts reading units (each CJK/Kana/Hangul code point counts as 1; each contiguous Latin/digit
 * token—preserving intra-word apostrophes—counts as 1) for the active transcript language.
 */
internal fun countReadingUnits(
    segments: List<TranscriptSegment>,
    displayMode: TranscriptDisplayMode,
): Int {
    if (segments.isEmpty()) return 0
    val effectiveMode = resolveEffectiveDisplayMode(segments, displayMode)
    var total = 0
    for (segment in segments) {
        when (effectiveMode) {
            TranscriptDisplayMode.ORIGINAL -> total += countUnitsInText(segment.text)
            TranscriptDisplayMode.TRANSLATION -> {
                val visible = segment.translation?.takeIf(String::isNotBlank) ?: segment.text
                total += countUnitsInText(visible)
            }
            TranscriptDisplayMode.BILINGUAL -> {
                val primary = segment.text.takeIf(String::isNotBlank) ?: segment.translation.orEmpty()
                total += countUnitsInText(primary)
            }
        }
    }
    return total
}

internal fun countUnitsInText(text: String): Int {
    if (text.isBlank()) return 0
    var count = 0
    var inWord = false
    var i = 0
    while (i < text.length) {
        val cp = Character.codePointAt(text, i)
        val charCount = Character.charCount(cp)
        when {
            isCjkLikeCodePoint(cp) -> {
                if (inWord) {
                    count += 1
                    inWord = false
                }
                count += 1
            }

            Character.isLetterOrDigit(cp) -> {
                inWord = true
            }

            inWord && (cp == '\''.code || cp == '\u2019'.code) && i + charCount < text.length -> {
                val nextCp = Character.codePointAt(text, i + charCount)
                if (!Character.isLetterOrDigit(nextCp) || isCjkLikeCodePoint(nextCp)) {
                    count += 1
                    inWord = false
                }
            }

            else -> {
                if (inWord) {
                    count += 1
                    inWord = false
                }
            }
        }
        i += charCount
    }
    if (inWord) {
        count += 1
    }
    return count
}

private fun isCjkLikeCodePoint(cp: Int): Boolean {
    val block = Character.UnicodeBlock.of(cp) ?: return false
    return block == Character.UnicodeBlock.CJK_UNIFIED_IDEOGRAPHS ||
        block == Character.UnicodeBlock.CJK_UNIFIED_IDEOGRAPHS_EXTENSION_A ||
        block == Character.UnicodeBlock.CJK_UNIFIED_IDEOGRAPHS_EXTENSION_B ||
        block == Character.UnicodeBlock.CJK_UNIFIED_IDEOGRAPHS_EXTENSION_C ||
        block == Character.UnicodeBlock.CJK_UNIFIED_IDEOGRAPHS_EXTENSION_D ||
        block == Character.UnicodeBlock.CJK_COMPATIBILITY_IDEOGRAPHS ||
        block == Character.UnicodeBlock.CJK_COMPATIBILITY_IDEOGRAPHS_SUPPLEMENT ||
        block == Character.UnicodeBlock.HIRAGANA ||
        block == Character.UnicodeBlock.KATAKANA ||
        block == Character.UnicodeBlock.KATAKANA_PHONETIC_EXTENSIONS ||
        block == Character.UnicodeBlock.HANGUL_SYLLABLES ||
        block == Character.UnicodeBlock.HANGUL_JAMO ||
        block == Character.UnicodeBlock.HANGUL_COMPATIBILITY_JAMO
}

internal fun formatSegmentForCopy(
    segment: TranscriptSegment,
    displayMode: TranscriptDisplayMode,
    includeTimestamp: Boolean,
): String {
    val body = when (displayMode) {
        TranscriptDisplayMode.ORIGINAL -> segment.text.trim()
        TranscriptDisplayMode.TRANSLATION ->
            segment.translation?.trim()?.takeIf(String::isNotEmpty) ?: segment.text.trim()
        TranscriptDisplayMode.BILINGUAL -> buildString {
            val orig = segment.text.trim()
            val trans = segment.translation?.trim()?.takeIf(String::isNotEmpty)
            append(orig)
            if (trans != null) {
                if (orig.isNotEmpty()) append('\n')
                append(trans)
            }
        }
    }
    if (body.isEmpty()) return ""
    val prefixParts = buildList {
        if (includeTimestamp) {
            add("[${formatMediaTime((segment.startSeconds * 1_000).toLong())}]")
        }
        segment.speaker?.label?.trim()?.takeIf(String::isNotEmpty)?.let { add("$it:") }
    }
    return if (prefixParts.isEmpty()) {
        body
    } else {
        "${prefixParts.joinToString(" ")} $body"
    }
}

internal fun formatTranscriptForSharing(
    title: String?,
    segments: List<TranscriptSegment>,
    displayMode: TranscriptDisplayMode,
    includeTimestamps: Boolean,
): String {
    val effectiveMode = resolveEffectiveDisplayMode(segments, displayMode)
    val lines = segments.mapNotNull { segment ->
        formatSegmentForCopy(
            segment = segment,
            displayMode = effectiveMode,
            includeTimestamp = includeTimestamps,
        ).takeIf(String::isNotEmpty)
    }
    if (lines.isEmpty()) return ""
    val cleanTitle = title?.trim()?.takeIf(String::isNotEmpty)
    return buildString {
        if (cleanTitle != null) {
            append(cleanTitle)
            append("\n\n")
        }
        append(lines.joinToString("\n\n"))
    }
}

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext?.findActivity()
    else -> null
}

internal fun sharePlainText(
    context: Context,
    text: String,
    chooserTitle: String,
    subject: String? = null,
): Boolean {
    if (text.isBlank()) return false
    val cleanSubject = subject?.trim()?.takeIf(String::isNotEmpty)
    val sendIntent = if (text.length > MAX_INLINE_SHARE_CHARS) {
        val shareUri = runCatching {
            val exportDir = File(context.cacheDir, "exports").apply { mkdirs() }
            val file = File(exportDir, "sona-transcript-share.txt")
            file.writeText(text, Charsets.UTF_8)
            FileProvider.getUriForFile(
                context,
                "${context.packageName}.fileprovider",
                file,
            )
        }.getOrNull() ?: return false
        Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_STREAM, shareUri)
            cleanSubject?.let {
                putExtra(Intent.EXTRA_SUBJECT, it)
                putExtra(Intent.EXTRA_TITLE, it)
            }
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
    } else {
        Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_TEXT, text)
            cleanSubject?.let {
                putExtra(Intent.EXTRA_SUBJECT, it)
                putExtra(Intent.EXTRA_TITLE, it)
            }
        }
    }
    val activity = context.findActivity()
    val chooser = Intent.createChooser(sendIntent, chooserTitle).apply {
        if (activity == null) {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
    }
    return runCatching {
        (activity ?: context).startActivity(chooser)
        true
    }.getOrDefault(false)
}
