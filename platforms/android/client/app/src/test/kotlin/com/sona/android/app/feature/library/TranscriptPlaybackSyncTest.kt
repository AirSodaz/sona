package com.sona.android.app.feature.library

import androidx.compose.ui.graphics.Color
import com.sona.android.app.composition.withoutHighFrequencyTicks
import com.sona.android.app.composition.withoutPlaybackTicks
import com.sona.android.application.media.AudioPlaybackState
import com.sona.android.application.media.AudioPlaybackStatus
import com.sona.android.application.recording.AudioEnergyBands
import com.sona.android.application.recording.AudioInputStatus
import com.sona.android.application.recording.LiveRecordingState
import com.sona.android.application.recording.StreamingStatus
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.recording.TranscriptTiming
import com.sona.android.application.recording.TranscriptTimingLevel
import com.sona.android.application.recording.TranscriptTimingSource
import com.sona.android.application.recording.TranscriptTimingUnit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test

class TranscriptPlaybackSyncTest {
    private val sampleSegments = listOf(
        TranscriptSegment(
            id = "seg-1",
            text = "First",
            startSeconds = 1.0,
            endSeconds = 3.0,
            isFinal = true,
        ),
        TranscriptSegment(
            id = "seg-2",
            text = "Second",
            startSeconds = 5.0,
            endSeconds = 8.0,
            isFinal = true,
        ),
    )

    @Test
    fun `findActiveTranscriptSegmentIndex returns null when position is null or segments are empty`() {
        assertNull(findActiveTranscriptSegmentIndex(sampleSegments, null))
        assertNull(findActiveTranscriptSegmentIndex(emptyList(), 2_000L))
    }

    @Test
    fun `findActiveTranscriptSegmentIndex matches inclusive start and exclusive end bounds`() {
        assertNull(findActiveTranscriptSegmentIndex(sampleSegments, 999L))
        assertEquals(0, findActiveTranscriptSegmentIndex(sampleSegments, 1_000L))
        assertEquals(0, findActiveTranscriptSegmentIndex(sampleSegments, 2_999L))
        assertNull(findActiveTranscriptSegmentIndex(sampleSegments, 3_000L))
        assertNull(findActiveTranscriptSegmentIndex(sampleSegments, 4_500L))
        assertEquals(1, findActiveTranscriptSegmentIndex(sampleSegments, 5_000L))
        assertEquals(1, findActiveTranscriptSegmentIndex(sampleSegments, 7_999L))
        assertNull(findActiveTranscriptSegmentIndex(sampleSegments, 8_000L))
    }

    @Test
    fun `withoutPlaybackTicks resets playback state while keeping library state intact`() {
        val llmState = LibraryLlmUiState(targetLanguage = "ja")
        val original = LibraryUiState(
            hasMore = true,
            selectedIds = setOf("hist-1"),
            workspaceCount = 12L,
            llm = llmState,
            playback = AudioPlaybackState(
                historyId = "hist-1",
                status = AudioPlaybackStatus.Playing,
                positionMillis = 12_340L,
                durationMillis = 60_000L,
                bufferedPositionMillis = 30_000L,
                speed = 1.5f,
            ),
        )

        val stripped = original.withoutPlaybackTicks()

        assertEquals(AudioPlaybackState(), stripped.playback)
        assertEquals(true, stripped.hasMore)
        assertEquals(setOf("hist-1"), stripped.selectedIds)
        assertEquals(12L, stripped.workspaceCount)
        assertEquals(llmState, stripped.llm)
        assertEquals(original.query, stripped.query)
    }

    @Test
    fun `withoutHighFrequencyTicks strips elapsedMillis and audioBands while preserving structure`() {
        val bands = AudioEnergyBands(low = 0.8f, mid = 0.5f, high = 0.3f)
        val original = LiveRecordingState.Recording(
            recordingId = "rec-1",
            elapsedMillis = 14_250L,
            segments = sampleSegments,
            streamingStatus = StreamingStatus.Connected,
            inputStatus = AudioInputStatus.Active,
            isPaused = true,
            rmsLevel = 0.42f,
            audioBands = bands,
        )

        val stripped = original.withoutHighFrequencyTicks() as LiveRecordingState.Recording

        assertEquals(0L, stripped.elapsedMillis)
        assertEquals(0f, stripped.rmsLevel)
        assertEquals(AudioEnergyBands(), stripped.audioBands)
        assertEquals("rec-1", stripped.recordingId)
        assertEquals(sampleSegments, stripped.segments)
        assertEquals(true, stripped.isPaused)
        assertEquals(StreamingStatus.Connected, stripped.streamingStatus)
        assertEquals(AudioInputStatus.Active, stripped.inputStatus)

        val preparing = LiveRecordingState.Preparing(recordingId = "rec-2")
        assertSame(LiveRecordingState.Idle, LiveRecordingState.Idle.withoutHighFrequencyTicks())
        assertSame(preparing, preparing.withoutHighFrequencyTicks())
    }

    @Test
    fun `computeScrubPositionMillis clamps coordinates and guards invalid track or duration`() {
        assertEquals(0L, computeScrubPositionMillis(100f, 0f, 10_000L))
        assertEquals(0L, computeScrubPositionMillis(100f, 200f, 0L))
        assertEquals(0L, computeScrubPositionMillis(-50f, 200f, 10_000L))
        assertEquals(5_000L, computeScrubPositionMillis(100f, 200f, 10_000L))
        assertEquals(10_000L, computeScrubPositionMillis(350f, 200f, 10_000L))
    }

    @Test
    fun `highlightedSegmentText tracks cumulative offset for repeated words`() {
        val segment = TranscriptSegment(
            id = "seg-rep",
            text = "the cat and the dog",
            startSeconds = 0.0,
            endSeconds = 5.0,
            isFinal = true,
            timing = TranscriptTiming(
                level = TranscriptTimingLevel.TOKEN,
                source = TranscriptTimingSource.MODEL,
                units = listOf(
                    TranscriptTimingUnit("the", 0.0, 1.0),
                    TranscriptTimingUnit("cat", 1.0, 2.0),
                    TranscriptTimingUnit("and", 2.0, 3.0),
                    TranscriptTimingUnit("the", 3.0, 4.0),
                    TranscriptTimingUnit("dog", 4.0, 5.0),
                ),
            ),
        )

        val annotated = highlightedSegmentText(
            segment = segment,
            playbackPositionMillis = 3_500L,
            highlightColor = Color.Yellow,
        )

        assertEquals(1, annotated.spanStyles.size)
        val span = annotated.spanStyles.single()
        assertEquals(12, span.start)
        assertEquals(15, span.end)
    }

    @Test
    fun `formatMediaTime formats hours only at or above one hour`() {
        assertEquals("0:00", formatMediaTime(0L))
        assertEquals("59:59", formatMediaTime(3_599_000L))
        assertEquals("1:00:00", formatMediaTime(3_600_000L))
        assertEquals("1:01:05", formatMediaTime(3_665_000L))
    }
}
