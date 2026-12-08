package com.sona.android.app.feature.library

import androidx.compose.ui.graphics.Color
import com.sona.android.application.recording.SpeakerTag
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.recording.TranscriptTiming
import com.sona.android.application.recording.TranscriptTimingLevel
import com.sona.android.application.recording.TranscriptTimingSource
import com.sona.android.application.recording.TranscriptTimingUnit
import com.sona.android.application.settings.TranscriptDisplayMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TranscriptReadingSupportTest {
    private val bilingualSegments = listOf(
        TranscriptSegment(
            id = "s1",
            text = "Hello Sona world",
            startSeconds = 1.0,
            endSeconds = 3.0,
            isFinal = true,
            translation = "你好 Sona 世界",
            speaker = SpeakerTag(id = "spk-1", label = "Alice", kind = "local"),
        ),
        TranscriptSegment(
            id = "s2",
            text = "Second line without translation",
            startSeconds = 65.0,
            endSeconds = 68.0,
            isFinal = true,
            translation = null,
        ),
    )

    @Test
    fun `resolveEffectiveDisplayMode falls back to original when no translation exists`() {
        val noTranslations = listOf(bilingualSegments[1])
        assertEquals(
            TranscriptDisplayMode.ORIGINAL,
            resolveEffectiveDisplayMode(noTranslations, TranscriptDisplayMode.TRANSLATION),
        )
        assertEquals(
            TranscriptDisplayMode.TRANSLATION,
            resolveEffectiveDisplayMode(bilingualSegments, TranscriptDisplayMode.TRANSLATION),
        )
    }

    @Test
    fun `findTranscriptSearchMatches respects display mode, empty queries, and multiple matches per segment`() {
        assertTrue(
            findTranscriptSearchMatches(bilingualSegments, "   ", TranscriptDisplayMode.BILINGUAL).isEmpty(),
        )

        val multiSegments = listOf(
            TranscriptSegment(
                id = "m1",
                text = "Sona meets sona",
                startSeconds = 0.0,
                endSeconds = 2.0,
                isFinal = true,
            ),
        )
        val multiMatches = findTranscriptSearchMatches(multiSegments, "sona", TranscriptDisplayMode.ORIGINAL)
        assertEquals(2, multiMatches.size)
        assertEquals(0, multiMatches[0].startIndex)
        assertEquals(11, multiMatches[1].startIndex)

        val originalMatches = findTranscriptSearchMatches(
            segments = bilingualSegments,
            query = "sona",
            displayMode = TranscriptDisplayMode.ORIGINAL,
        )
        assertEquals(1, originalMatches.size)
        assertEquals(false, originalMatches.single().inTranslation)
        assertEquals(6, originalMatches.single().startIndex)

        val bilingualMatches = findTranscriptSearchMatches(
            segments = bilingualSegments,
            query = "SONA",
            displayMode = TranscriptDisplayMode.BILINGUAL,
        )
        assertEquals(2, bilingualMatches.size)
        assertEquals(false, bilingualMatches[0].inTranslation)
        assertEquals(true, bilingualMatches[1].inTranslation)

        val translationFallbackMatches = findTranscriptSearchMatches(
            segments = bilingualSegments,
            query = "without",
            displayMode = TranscriptDisplayMode.TRANSLATION,
        )
        assertEquals(1, translationFallbackMatches.size)
        assertEquals("s2", translationFallbackMatches.single().segmentId)
        assertEquals(false, translationFallbackMatches.single().inTranslation)
    }

    @Test
    fun `countReadingUnits counts CJK, supplementary CJK, contractions, and keeps bilingual consistent`() {
        assertEquals(
            3 + 4,
            countReadingUnits(bilingualSegments, TranscriptDisplayMode.ORIGINAL),
        )
        assertEquals(
            3 + 4,
            countReadingUnits(bilingualSegments, TranscriptDisplayMode.BILINGUAL),
        )
        assertEquals(
            5 + 4,
            countReadingUnits(bilingualSegments, TranscriptDisplayMode.TRANSLATION),
        )

        // Supplementary CJK Extension B (U+20000 𠀀, U+20BB7 𠮷) + English contractions
        assertEquals(2, countUnitsInText("𠀀𠮷"))
        assertEquals(2, countUnitsInText("I'm don’t"))
        assertEquals(3, countUnitsInText("Hello𠮷world"))
    }

    @Test
    fun `formatSegmentForCopy and formatTranscriptForSharing respect timestamps, display mode, and blank segments`() {
        assertEquals(
            "[0:01] Alice: Hello Sona world\n你好 Sona 世界",
            formatSegmentForCopy(
                segment = bilingualSegments[0],
                displayMode = TranscriptDisplayMode.BILINGUAL,
                includeTimestamp = true,
            ),
        )
        assertEquals(
            "Alice: 你好 Sona 世界",
            formatSegmentForCopy(
                segment = bilingualSegments[0],
                displayMode = TranscriptDisplayMode.TRANSLATION,
                includeTimestamp = false,
            ),
        )
        assertEquals(
            "Second line without translation",
            formatSegmentForCopy(
                segment = bilingualSegments[1],
                displayMode = TranscriptDisplayMode.TRANSLATION,
                includeTimestamp = false,
            ),
        )

        val full = formatTranscriptForSharing(
            title = "Weekly Sync",
            segments = bilingualSegments,
            displayMode = TranscriptDisplayMode.ORIGINAL,
            includeTimestamps = false,
        )
        assertTrue(full.startsWith("Weekly Sync\n\nAlice: Hello Sona world"))
        assertTrue(full.endsWith("Second line without translation"))

        val blankOnly = listOf(
            TranscriptSegment(id = "b1", text = "   ", startSeconds = 0.0, endSeconds = 1.0, isFinal = true),
        )
        assertEquals(
            "",
            formatTranscriptForSharing(
                title = "Empty Recording",
                segments = blankOnly,
                displayMode = TranscriptDisplayMode.ORIGINAL,
                includeTimestamps = true,
            ),
        )
    }

    @Test
    fun `highlightedSegmentText combines playback timing highlight and active search highlight`() {
        val segment = TranscriptSegment(
            id = "s-hl",
            text = "Hello Sona world",
            startSeconds = 0.0,
            endSeconds = 3.0,
            isFinal = true,
            timing = TranscriptTiming(
                level = TranscriptTimingLevel.TOKEN,
                source = TranscriptTimingSource.MODEL,
                units = listOf(
                    TranscriptTimingUnit("Hello", 0.0, 1.0),
                    TranscriptTimingUnit("Sona", 1.0, 2.0),
                    TranscriptTimingUnit("world", 2.0, 3.0),
                ),
            ),
        )

        val annotated = highlightedSegmentText(
            segment = segment,
            playbackPositionMillis = 500L,
            highlightColor = Color.Yellow,
            searchQuery = "Sona",
            searchHighlightColor = Color.Cyan,
            activeMatchStart = 6,
            activeMatchEnd = 10,
            activeMatchColor = Color.Magenta,
            activeMatchTextColor = Color.White,
        )

        assertEquals(2, annotated.spanStyles.size)
        assertEquals(Color.Yellow, annotated.spanStyles[0].item.background)
        assertEquals(0, annotated.spanStyles[0].start)
        assertEquals(5, annotated.spanStyles[0].end)
        assertEquals(Color.Magenta, annotated.spanStyles[1].item.background)
        assertEquals(Color.White, annotated.spanStyles[1].item.color)
        assertEquals(6, annotated.spanStyles[1].start)
        assertEquals(10, annotated.spanStyles[1].end)
    }
}
