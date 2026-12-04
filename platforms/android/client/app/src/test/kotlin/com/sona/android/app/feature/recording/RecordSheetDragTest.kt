package com.sona.android.app.feature.recording

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RecordSheetDragTest {
    @Test
    fun `record sheet transform preserves drag offset on exit handoff without snapping back`() {
        val atDragRelease = computeRecordSheetTransform(
            openProgress = 1f,
            predictiveProgress = 0f,
            dragOffsetPx = 220f,
            dragDismissThresholdPx = 240f,
            containerHeightPx = 1000f,
            predictiveShiftPx = 72f,
            predictiveDropPx = 96f,
            swipeEdge = 0,
        )
        assertEquals(220f, atDragRelease.translationY, 0.01f)
        assertEquals(1f, atDragRelease.alpha, 0.01f)
        assertTrue(atDragRelease.cornerRatio > 0.9f)

        val midExit = computeRecordSheetTransform(
            openProgress = 0.5f,
            predictiveProgress = 0f,
            dragOffsetPx = 220f,
            dragDismissThresholdPx = 240f,
            containerHeightPx = 1000f,
            predictiveShiftPx = 72f,
            predictiveDropPx = 96f,
            swipeEdge = 0,
        )
        assertTrue(midExit.translationY > atDragRelease.translationY)
        assertEquals(0.5f, midExit.alpha, 0.01f)
        assertTrue(midExit.scale < atDragRelease.scale)

        val fullyClosed = computeRecordSheetTransform(
            openProgress = 0f,
            predictiveProgress = 0.5f,
            dragOffsetPx = 0f,
            dragDismissThresholdPx = 240f,
            containerHeightPx = 1000f,
            predictiveShiftPx = 72f,
            predictiveDropPx = 96f,
            swipeEdge = 1,
        )
        assertEquals(0f, fullyClosed.alpha, 0.01f)
        assertTrue(fullyClosed.translationX < 0f)
    }

    @Test
    fun `record sheet drag dismisses on threshold or downward fling unless flicked upward`() {
        val distanceThreshold = 240f
        val dismissVelocity = 800f
        val cancelVelocity = 500f

        assertTrue(
            shouldDismissRecordSheetDrag(
                dragOffsetPx = 260f,
                velocityY = 0f,
                distanceThresholdPx = distanceThreshold,
                dismissVelocityThresholdPx = dismissVelocity,
                cancelVelocityThresholdPx = cancelVelocity,
            ),
        )
        assertTrue(
            shouldDismissRecordSheetDrag(
                dragOffsetPx = 40f,
                velocityY = 900f,
                distanceThresholdPx = distanceThreshold,
                dismissVelocityThresholdPx = dismissVelocity,
                cancelVelocityThresholdPx = cancelVelocity,
            ),
        )
        assertFalse(
            shouldDismissRecordSheetDrag(
                dragOffsetPx = 300f,
                velocityY = -600f,
                distanceThresholdPx = distanceThreshold,
                dismissVelocityThresholdPx = dismissVelocity,
                cancelVelocityThresholdPx = cancelVelocity,
            ),
        )
        assertFalse(
            shouldDismissRecordSheetDrag(
                dragOffsetPx = 100f,
                velocityY = 200f,
                distanceThresholdPx = distanceThreshold,
                dismissVelocityThresholdPx = dismissVelocity,
                cancelVelocityThresholdPx = cancelVelocity,
            ),
        )
    }
}
