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

    @Test
    fun `computeConnectedSegmentCorners morphs inner corners to outer pill on selection`() {
        val leftUnselected = SonaLiquidMotion.computeConnectedSegmentCorners(
            index = 0,
            count = 3,
            selectedProgress = 0f,
        )
        assertEquals(22f, leftUnselected.startDp, 0.001f)
        assertEquals(10f, leftUnselected.endDp, 0.001f)

        val midUnselected = SonaLiquidMotion.computeConnectedSegmentCorners(
            index = 1,
            count = 3,
            selectedProgress = 0f,
        )
        assertEquals(10f, midUnselected.startDp, 0.001f)
        assertEquals(10f, midUnselected.endDp, 0.001f)

        val midHalfSelected = SonaLiquidMotion.computeConnectedSegmentCorners(
            index = 1,
            count = 3,
            selectedProgress = 0.5f,
        )
        assertEquals(16f, midHalfSelected.startDp, 0.001f)
        assertEquals(16f, midHalfSelected.endDp, 0.001f)

        val midSelected = SonaLiquidMotion.computeConnectedSegmentCorners(
            index = 1,
            count = 3,
            selectedProgress = 1f,
        )
        assertEquals(22f, midSelected.startDp, 0.001f)
        assertEquals(22f, midSelected.endDp, 0.001f)
    }

    @Test
    fun `computeElasticPressTransform swells symmetrically on lift and stretches along pull`() {
        assertEquals(0f, SonaLiquidMotion.computeElasticPressGrowth(0f, 10f), 0.0001f)
        val identity = SonaLiquidMotion.computeElasticPressTransform(
            lift = 1f,
            pullX = 4f,
            pullY = -2f,
            widthPx = 0f,
            heightPx = 40f,
            maxGrowthPx = 10f,
        )
        assertEquals(1f, identity.scaleX, 0.0001f)
        assertEquals(1f, identity.scaleY, 0.0001f)

        val pressed = SonaLiquidMotion.computeElasticPressTransform(
            lift = 1f,
            pullX = 8f,
            pullY = 0f,
            widthPx = 100f,
            heightPx = 40f,
            maxGrowthPx = 10f,
        )
        assertEquals(1.1f * 1.04f, pressed.scaleX, 0.0001f)
        assertEquals(1.1f, pressed.scaleY, 0.0001f)
        assertEquals(8f, pressed.translationX, 0.0001f)
        assertEquals(0f, pressed.translationY, 0.0001f)
    }

    @Test
    fun `computeJellyStretchTarget and jellyStretchScales preserve liquid squash and stretch`() {
        val travel = SonaLiquidMotion.computeJellyStretchTarget(velocitySlotsPerSec = 4f)
        assertTrue(travel > 0f && travel <= SonaLiquidMotion.JELLY_MAX_STRETCH)
        val (travelScaleX, travelScaleY) = SonaLiquidMotion.jellyStretchScales(travel)
        assertTrue(travelScaleX > 1f && travelScaleY < 1f)

        val brake = SonaLiquidMotion.computeJellyStretchTarget(
            velocitySlotsPerSec = 0f,
            brakingSlotsPerSec2 = 30f,
        )
        assertTrue(brake < 0f && brake >= -SonaLiquidMotion.JELLY_MAX_SQUASH)
        val (brakeScaleX, brakeScaleY) = SonaLiquidMotion.jellyStretchScales(brake)
        assertTrue(brakeScaleX < 1f && brakeScaleY > 1f)
    }

    @Test
    fun `computeDockScrubSpanPx and delta progress work symmetrically in LTR and RTL`() {
        // LTR: slot 0 at x=100, slot 1 at x=300
        val ltrSpan = SonaLiquidMotion.computeDockScrubSpanPx(100f, 300f)
        assertEquals(200f, ltrSpan, 0.001f)
        assertEquals(
            0.25f,
            SonaLiquidMotion.computeDockScrubDeltaProgress(deltaX = 50f, spanPx = ltrSpan, isRtl = false),
            0.001f,
        )

        // RTL: slot 0 on right at x=300, slot 1 on left at x=100
        val rtlSpan = SonaLiquidMotion.computeDockScrubSpanPx(300f, 100f)
        assertEquals(200f, rtlSpan, 0.001f)
        // Dragging left (deltaX = -50) advances from slot 0 toward slot 1 (+0.25)
        assertEquals(
            0.25f,
            SonaLiquidMotion.computeDockScrubDeltaProgress(deltaX = -50f, spanPx = rtlSpan, isRtl = true),
            0.001f,
        )

        // Zero-width degenerate guard
        assertEquals(1f, SonaLiquidMotion.computeDockScrubSpanPx(150f, 150f), 0.001f)
    }

    @Test
    fun `smooth content transitions use prism_ui 200ms non-overshooting specs`() {
        assertEquals(200, SonaLiquidMotion.CONTENT_TRANSITION_DURATION_MS)
        assertEquals(180, SonaLiquidMotion.CONTENT_FADE_DURATION_MS)
        assertEquals(200, SonaLiquidMotion.PRESS_HIGHLIGHT_DURATION_MS)
        assertTrue(SonaLiquidMotion.smoothContentSizeSpec<Float>() is androidx.compose.animation.core.TweenSpec)
        assertTrue(SonaLiquidMotion.smoothFadeSpec() is androidx.compose.animation.core.TweenSpec)
    }
}
