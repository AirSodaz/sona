package com.sona.android.app.feature.recording

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RecordSheetDragTest {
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
