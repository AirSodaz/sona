package com.sona.android.app.ui.liquid

import com.sona.android.app.ui.theme.SonaDarkColorScheme
import com.sona.android.app.ui.theme.SonaLightColorScheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SonaSheetPhysicsTest {
    @Test
    fun `resolveSheetStops collapses short content, fits medium content, and caps long content at 50 and 90 percent`() {
        val available = 1000f

        // Short sheet (<= 50%): single stop at natural content height
        val shortStops = SonaSheetPhysics.resolveSheetStops(
            availableHeightPx = available,
            naturalContentHeightPx = 320f,
            fitsContent = true,
        )
        assertEquals(1, shortStops.size)
        assertEquals(320f, shortStops[0], 0.5f)

        // Medium sheet (between 50% and 90%): opens at 50%, expands to natural height without blank space
        val mediumStops = SonaSheetPhysics.resolveSheetStops(
            availableHeightPx = available,
            naturalContentHeightPx = 680f,
            fitsContent = true,
        )
        assertEquals(2, mediumStops.size)
        assertEquals(500f, mediumStops[0], 0.5f)
        assertEquals(680f, mediumStops[1], 0.5f)

        // Long sheet (>= 90%): opens at 50%, expands to 90%
        val longStops = SonaSheetPhysics.resolveSheetStops(
            availableHeightPx = available,
            naturalContentHeightPx = 1400f,
            fitsContent = true,
        )
        assertEquals(2, longStops.size)
        assertEquals(500f, longStops[0], 0.5f)
        assertEquals(900f, longStops[1], 0.5f)

        // Near-50% content (within minExpandDeltaPx above 50%) stays non-expandable single-stop
        val nearHalfStops = SonaSheetPhysics.resolveSheetStops(
            availableHeightPx = available,
            naturalContentHeightPx = 510f,
            fitsContent = true,
            minExpandDeltaPx = 24f,
        )
        assertEquals(1, nearHalfStops.size)
        assertEquals(500f, nearHalfStops[0], 0.5f)

        // Unmeasured/infinite long sheet keeps [50%, 90%]
        val infiniteStops = SonaSheetPhysics.resolveSheetStops(
            availableHeightPx = available,
            naturalContentHeightPx = Float.POSITIVE_INFINITY,
            fitsContent = true,
        )
        assertEquals(2, infiniteStops.size)
        assertEquals(500f, infiniteStops[0], 0.5f)
        assertEquals(900f, infiniteStops[1], 0.5f)
    }

    @Test
    fun `resolveSheetStops respects keyboard height and peak safety margin`() {
        val stops = SonaSheetPhysics.resolveSheetStops(
            availableHeightPx = 1000f,
            naturalContentHeightPx = 1200f,
            keyboardHeightPx = 350f,
            fitsContent = true,
            stackedPeekPx = 20f,
            peakEasePx = 100f,
        )
        assertTrue(stops.isNotEmpty())
        // Above-keyboard stop + keyboard must never exceed peak (1000 - 20 = 980)
        stops.forEach { stop ->
            assertTrue(stop + 350f <= 980.5f)
        }
    }

    @Test
    fun `computeLaunchSpring is critically damped for presentation and under-damped down to 0_80 for strong throws`() {
        // Opposing velocity is dropped
        val opposing = SonaSheetPhysics.computeLaunchSpring(
            distancePx = 400f,
            velocityPxPerSec = -1200f,
            overshoots = true,
        )
        assertEquals(0f, opposing.velocityPxPerSec, 0.001f)
        assertEquals(1f, opposing.dampingRatio, 0.001f)

        // Presentation never overshoots regardless of speed
        val presentation = SonaSheetPhysics.computeLaunchSpring(
            distancePx = 1f,
            velocityPxPerSec = 50f,
            overshoots = false,
        )
        assertEquals(1f, presentation.dampingRatio, 0.001f)
        assertTrue(presentation.velocityPxPerSec > 0f)

        // Strong throw toward detent lowers damping ratio to 0.80
        val strongThrow = SonaSheetPhysics.computeLaunchSpring(
            distancePx = 400f,
            velocityPxPerSec = 6000f,
            overshoots = true,
        )
        assertEquals(SonaSheetSpec.THROWN_DAMPING_RATIO, strongThrow.dampingRatio, 0.001f)
        assertTrue(strongThrow.velocityPxPerSec > 0f)
    }

    @Test
    fun `projectReleaseTarget distinguishes settle to 50 percent vs fast flick dismiss and respects dismissible`() {
        val stops = listOf(500f, 900f)

        // Gentle downward drag from 90% settles at 50%
        val gentleDown = SonaSheetPhysics.projectReleaseTarget(
            currentHeightPx = 680f,
            presentation = 1f,
            velocityPxPerSec = -300f,
            stops = stops,
            dismissible = true,
        )
        assertEquals(SheetReleaseTarget.SettleTo(0), gentleDown)

        // Fast upward flick from 50% expands to 90%
        val fastUp = SonaSheetPhysics.projectReleaseTarget(
            currentHeightPx = 560f,
            presentation = 1f,
            velocityPxPerSec = 2500f,
            stops = stops,
            dismissible = true,
        )
        assertEquals(SheetReleaseTarget.SettleTo(1), fastUp)

        // Fast downward flick past 50% dismisses directly
        val fastDown = SonaSheetPhysics.projectReleaseTarget(
            currentHeightPx = 520f,
            presentation = 1f,
            velocityPxPerSec = -3500f,
            stops = stops,
            dismissible = true,
        )
        assertEquals(SheetReleaseTarget.Dismiss, fastDown)

        // Non-dismissible sheet never dismisses even on extreme downward flick
        val blockedDismiss = SonaSheetPhysics.projectReleaseTarget(
            currentHeightPx = 500f,
            presentation = 0.2f,
            velocityPxPerSec = -5000f,
            stops = stops,
            dismissible = false,
        )
        assertEquals(SheetReleaseTarget.Restore, blockedDismiss)
    }

    @Test
    fun `computeSheetPlacement morphs floating card at 50 percent to edge-to-edge docked at 90 percent and on IME`() {
        val stops = listOf(500f, 900f)

        // Resting at 50%: full floating card (8dp inset, 28dp bottom corners)
        val atHalf = SonaSheetPhysics.computeSheetPlacement(
            shownHeightPx = 500f,
            stops = stops,
            presentation = 1f,
            keyboardHeightPx = 0f,
            keyboardUnfloatPx = 240f,
            availableHeightPx = 1000f,
        )
        assertEquals(0f, atHalf.reach, 0.001f)
        assertEquals(1f, atHalf.floatFactor, 0.001f)
        assertEquals(SonaSheetSpec.FLOAT_INSET_DP, atHalf.horizontalInsetDp, 0.001f)
        assertEquals(SonaSheetSpec.SHEET_CORNER_DP, atHalf.bottomCornerDp, 0.001f)

        // Expanded at 90%: docked edge-to-edge (0dp inset, flat bottom corners)
        val atFull = SonaSheetPhysics.computeSheetPlacement(
            shownHeightPx = 900f,
            stops = stops,
            presentation = 1f,
            keyboardHeightPx = 0f,
            keyboardUnfloatPx = 240f,
            availableHeightPx = 1000f,
        )
        assertEquals(1f, atFull.reach, 0.001f)
        assertEquals(0f, atFull.floatFactor, 0.001f)
        assertEquals(0f, atFull.horizontalInsetDp, 0.001f)
        assertEquals(0f, atFull.bottomCornerDp, 0.001f)

        // Keyboard open at 50%: smoothly unfloats to docked frame
        val withIme = SonaSheetPhysics.computeSheetPlacement(
            shownHeightPx = 500f,
            stops = stops,
            presentation = 1f,
            keyboardHeightPx = 300f,
            keyboardUnfloatPx = 240f,
            availableHeightPx = 1000f,
        )
        assertEquals(0f, withIme.floatFactor, 0.001f)
        assertEquals(0f, withIme.horizontalInsetDp, 0.001f)
        assertEquals(0f, withIme.bottomCornerDp, 0.001f)

        // Dragging below shortest stop fades scrim proportionally to presentation
        val dismissing = SonaSheetPhysics.computeSheetPlacement(
            shownHeightPx = 500f,
            stops = stops,
            presentation = 0.5f,
            keyboardHeightPx = 0f,
            keyboardUnfloatPx = 240f,
            availableHeightPx = 1000f,
        )
        assertEquals(SonaSheetSpec.SCRIM_MAX_ALPHA * 0.5f, dismissing.scrimAlpha, 0.001f)
    }

    @Test
    fun `resolveNextNaturalContentHeight captures medium content height during drag and avoids jitter on collapse`() {
        // Medium sheet (~680px) resting at 500px hits ceiling -> stays infinity while idle
        assertEquals(
            Float.POSITIVE_INFINITY,
            SonaSheetPhysics.resolveNextNaturalContentHeight(
                currentNaturalHeightPx = Float.POSITIVE_INFINITY,
                fitsContent = true,
                bodyMaxH = 400,
                bodyMeasuredHeight = 400,
                measuredTotalPx = 500f,
                isDraggingOrSettling = false,
            ),
        )

        // While dragging/settling past 680px, body no longer fills room -> immediately captures 680px
        assertEquals(
            680f,
            SonaSheetPhysics.resolveNextNaturalContentHeight(
                currentNaturalHeightPx = Float.POSITIVE_INFINITY,
                fitsContent = true,
                bodyMaxH = 600,
                bodyMeasuredHeight = 580,
                measuredTotalPx = 680f,
                isDraggingOrSettling = true,
            ),
            0.001f,
        )

        // While dragging back down below 680px, body fills room again -> preserves 680px without stop jitter
        assertEquals(
            680f,
            SonaSheetPhysics.resolveNextNaturalContentHeight(
                currentNaturalHeightPx = 680f,
                fitsContent = true,
                bodyMaxH = 450,
                bodyMeasuredHeight = 450,
                measuredTotalPx = 550f,
                isDraggingOrSettling = true,
            ),
            0.001f,
        )

        // Zero bodyMaxH (e.g., compressed by IME) never collapses natural height to chromeHeight
        assertEquals(
            680f,
            SonaSheetPhysics.resolveNextNaturalContentHeight(
                currentNaturalHeightPx = 680f,
                fitsContent = true,
                bodyMaxH = 0,
                bodyMeasuredHeight = 0,
                measuredTotalPx = 100f,
                isDraggingOrSettling = true,
            ),
            0.001f,
        )
    }

    @Test
    fun `computeRubberBandStretch is zero at rest, monotonic, and strictly bounded`() {
        assertEquals(0f, SonaSheetPhysics.computeRubberBandStretch(0f, 100f), 0.001f)
        assertEquals(0f, SonaSheetPhysics.computeRubberBandStretch(-20f, 100f), 0.001f)
        val s1 = SonaSheetPhysics.computeRubberBandStretch(20f, 100f)
        val s2 = SonaSheetPhysics.computeRubberBandStretch(200f, 100f)
        assertTrue(s1 > 0f && s1 < s2 && s2 < 100f)
    }

    @Test
    fun `computeCompactUpwardFeedback stays identity at rest and yields tight bounded micro-bounce`() {
        val rest = SonaSheetPhysics.computeCompactUpwardFeedback(0f, 42f)
        assertEquals(0f, rest.translationYPx, 0.001f)
        assertEquals(1f, rest.scaleY, 0.001f)

        val negative = SonaSheetPhysics.computeCompactUpwardFeedback(-50f, 42f)
        assertEquals(0f, negative.translationYPx, 0.001f)
        assertEquals(1f, negative.scaleY, 0.001f)

        val tug = SonaSheetPhysics.computeCompactUpwardFeedback(80f, 42f)
        val hardTug = SonaSheetPhysics.computeCompactUpwardFeedback(1000f, 42f)
        assertTrue(tug.translationYPx < 0f && tug.translationYPx > -42f)
        assertTrue(hardTug.translationYPx < tug.translationYPx && hardTug.translationYPx > -42f)
        assertEquals(1f, tug.scaleY, 0.001f)
        assertEquals(1f, hardTug.scaleY, 0.001f)
    }

    @Test
    fun `SonaSurfaceLevel guarantees distinct container tones between sheet Page, Card, and Inset`() {
        // Light mode
        val lightPage = SonaSurfaceLevel.Page.colorOf(SonaLightColorScheme, isDark = false)
        val lightCard = SonaSurfaceLevel.Card.colorOf(SonaLightColorScheme, isDark = false)
        val lightBlock = SonaSurfaceLevel.Block.colorOf(SonaLightColorScheme, isDark = false)
        val lightInset = SonaSurfaceLevel.Inset.colorOf(SonaLightColorScheme, isDark = false)
        assertNotEquals(lightPage, lightCard)
        assertNotEquals(lightCard, lightBlock)
        assertNotEquals(lightPage, lightInset)

        // Dark mode
        val darkPage = SonaSurfaceLevel.Page.colorOf(SonaDarkColorScheme, isDark = true)
        val darkCard = SonaSurfaceLevel.Card.colorOf(SonaDarkColorScheme, isDark = true)
        val darkBlock = SonaSurfaceLevel.Block.colorOf(SonaDarkColorScheme, isDark = true)
        val darkInset = SonaSurfaceLevel.Inset.colorOf(SonaDarkColorScheme, isDark = true)
        assertNotEquals(darkPage, darkCard)
        assertNotEquals(darkCard, darkBlock)
        assertNotEquals(darkPage, darkInset)
    }
}
