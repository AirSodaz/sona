package com.sona.android.app.ui.liquid

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SonaLiquidMotionTest {
    @Test
    fun `liquidRubberBand is zero at origin, monotonic, sign-preserving, and bounded`() {
        assertEquals(0f, SonaLiquidMotion.liquidRubberBand(0f, limit = 10f), 0.0001f)
        assertEquals(0f, SonaLiquidMotion.liquidRubberBand(5f, limit = 0f), 0.0001f)

        val p1 = SonaLiquidMotion.liquidRubberBand(1f, limit = 10f)
        val p2 = SonaLiquidMotion.liquidRubberBand(5f, limit = 10f)
        val p3 = SonaLiquidMotion.liquidRubberBand(100f, limit = 10f)
        assertTrue(p1 > 0f && p1 < p2 && p2 < p3 && p3 < 10f)

        val n1 = SonaLiquidMotion.liquidRubberBand(-1f, limit = 10f)
        val n2 = SonaLiquidMotion.liquidRubberBand(-100f, limit = 10f)
        assertTrue(n1 < 0f && n2 < n1 && n2 > -10f)
        assertEquals(p1, -n1, 0.0001f)
    }

    @Test
    fun `liquidStretchScale starts at identity and clamps within liquid limits`() {
        val (restAlong, restPerp) = SonaLiquidMotion.liquidStretchScale(0f)
        assertEquals(1f, restAlong, 0.0001f)
        assertEquals(1f, restPerp, 0.0001f)

        val (midAlong, midPerp) = SonaLiquidMotion.liquidStretchScale(900f)
        assertTrue(midAlong > 1f && midAlong <= SonaLiquidMotion.MAX_STRETCH_SCALE_ALONG)
        assertTrue(midPerp < 1f && midPerp >= SonaLiquidMotion.MIN_SQUASH_SCALE_PERPENDICULAR)

        val (maxAlong, maxPerp) = SonaLiquidMotion.liquidStretchScale(-10_000f)
        assertEquals(SonaLiquidMotion.MAX_STRETCH_SCALE_ALONG, maxAlong, 0.0001f)
        assertEquals(SonaLiquidMotion.MIN_SQUASH_SCALE_PERPENDICULAR, maxPerp, 0.0001f)
    }

    @Test
    fun `resolveDockSnapTarget respects distance threshold and fling velocity override`() {
        // Below 0.45f threshold without fling -> stays on start tab (0)
        assertEquals(
            0,
            SonaLiquidMotion.resolveDockSnapTarget(
                currentProgress = 0.44f,
                velocityPxPerSec = 100f,
                velocityThresholdPxPerSec = 1200f,
                startTabIndex = 0,
                tabCount = 2,
            ),
        )

        // Past 0.45f threshold -> advances to tab 1
        assertEquals(
            1,
            SonaLiquidMotion.resolveDockSnapTarget(
                currentProgress = 0.46f,
                velocityPxPerSec = 0f,
                velocityThresholdPxPerSec = 1200f,
                startTabIndex = 0,
                tabCount = 2,
            ),
        )

        // Reverse drag from tab 1 past 0.45f -> returns to tab 0
        assertEquals(
            0,
            SonaLiquidMotion.resolveDockSnapTarget(
                currentProgress = 0.54f,
                velocityPxPerSec = 0f,
                velocityThresholdPxPerSec = 1200f,
                startTabIndex = 1,
                tabCount = 2,
            ),
        )

        // Fast positive fling overrides small distance -> advances to tab 1
        assertEquals(
            1,
            SonaLiquidMotion.resolveDockSnapTarget(
                currentProgress = 0.15f,
                velocityPxPerSec = 1400f,
                velocityThresholdPxPerSec = 1200f,
                startTabIndex = 0,
                tabCount = 2,
            ),
        )

        // Fast negative fling overrides small distance -> returns to tab 0
        assertEquals(
            0,
            SonaLiquidMotion.resolveDockSnapTarget(
                currentProgress = 0.85f,
                velocityPxPerSec = -1400f,
                velocityThresholdPxPerSec = 1200f,
                startTabIndex = 1,
                tabCount = 2,
            ),
        )

        // Clamped within bounds on overscroll fling
        assertEquals(
            1,
            SonaLiquidMotion.resolveDockSnapTarget(
                currentProgress = 1f,
                velocityPxPerSec = 2000f,
                velocityThresholdPxPerSec = 1200f,
                startTabIndex = 1,
                tabCount = 2,
            ),
        )
    }
}
