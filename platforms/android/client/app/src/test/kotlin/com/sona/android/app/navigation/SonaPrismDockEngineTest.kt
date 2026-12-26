package com.sona.android.app.navigation

import androidx.compose.ui.geometry.Rect
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SonaPrismDockEngineTest {
    @Test
    fun `resolvePointerPosition interpolates LTR, RTL, and clamps overdrag via rubber band`() {
        val ltrCenters = listOf(50f, 150f, 250f)
        assertEquals(0f, SonaPrismDockGeometry.resolvePointerPosition(50f, ltrCenters), 0.001f)
        assertEquals(0.5f, SonaPrismDockGeometry.resolvePointerPosition(100f, ltrCenters), 0.001f)
        assertEquals(1f, SonaPrismDockGeometry.resolvePointerPosition(150f, ltrCenters), 0.001f)
        assertEquals(2f, SonaPrismDockGeometry.resolvePointerPosition(250f, ltrCenters), 0.001f)

        val under = SonaPrismDockGeometry.resolvePointerPosition(-100f, ltrCenters)
        assertTrue(under < 0f && under > -SonaPrismDockMotion.OVERDRAG_LIMIT)

        val over = SonaPrismDockGeometry.resolvePointerPosition(500f, ltrCenters)
        assertTrue(over > 2f && over < 2f + SonaPrismDockMotion.OVERDRAG_LIMIT)

        // RTL: slot 0 on right (250f), slot 1 in middle (150f), slot 2 on left (50f)
        val rtlCenters = listOf(250f, 150f, 50f)
        assertEquals(0f, SonaPrismDockGeometry.resolvePointerPosition(250f, rtlCenters), 0.001f)
        assertEquals(0.5f, SonaPrismDockGeometry.resolvePointerPosition(200f, rtlCenters), 0.001f)
        assertEquals(2f, SonaPrismDockGeometry.resolvePointerPosition(50f, rtlCenters), 0.001f)

        val rtlOver = SonaPrismDockGeometry.resolvePointerPosition(-100f, rtlCenters)
        assertTrue(rtlOver > 2f && rtlOver < 2f + SonaPrismDockMotion.OVERDRAG_LIMIT)
    }

    @Test
    fun `projectFlingIndex projects 100ms ahead and advances at most one destination`() {
        // Resting release stays on current index
        assertEquals(
            0,
            SonaPrismDockGeometry.projectFlingIndex(
                currentPosition = 0.2f,
                velocityAxisPxPerSec = 0f,
                pitchPx = 100f,
                pressedIndex = 0,
                count = 3,
            ),
        )

        // Fast forward flick advances from 0 to 1, capped at +1 even at extreme speed
        assertEquals(
            1,
            SonaPrismDockGeometry.projectFlingIndex(
                currentPosition = 0.25f,
                velocityAxisPxPerSec = 6000f,
                pitchPx = 100f,
                pressedIndex = 0,
                count = 3,
            ),
        )

        // Fast backward flick returns from 1 to 0
        assertEquals(
            0,
            SonaPrismDockGeometry.projectFlingIndex(
                currentPosition = 0.75f,
                velocityAxisPxPerSec = -800f,
                pitchPx = 100f,
                pressedIndex = 1,
                count = 3,
            ),
        )

        // RTL flick left (negative velocity) advances from 0 to 1
        assertEquals(
            1,
            SonaPrismDockGeometry.projectFlingIndex(
                currentPosition = 0.25f,
                velocityAxisPxPerSec = -800f,
                pitchPx = 100f,
                pressedIndex = 0,
                count = 2,
                isRtl = true,
            ),
        )
    }

    @Test
    fun `computeBarOverdragStretch is zero inside bar and bounded outside`() {
        assertEquals(
            0f,
            SonaPrismDockGeometry.computeBarOverdragStretch(
                pointerAxisPx = 80f,
                barLengthPx = 200f,
                barShortSidePx = 62f,
            ),
            0.0001f,
        )

        val limit = 62f * SonaPrismDockMotion.BAR_PULL_LIMIT_RATIO
        val leftPull = SonaPrismDockGeometry.computeBarOverdragStretch(
            pointerAxisPx = -40f,
            barLengthPx = 200f,
            barShortSidePx = 62f,
        )
        val rightPull = SonaPrismDockGeometry.computeBarOverdragStretch(
            pointerAxisPx = 240f,
            barLengthPx = 200f,
            barShortSidePx = 62f,
        )
        assertTrue(leftPull < 0f && leftPull > -limit)
        assertTrue(rightPull > 0f && rightPull < limit)
        assertEquals(-leftPull, rightPull, 0.001f)
    }

    @Test
    fun `computeLensRect expands symmetrically on lift and deforms along axis on jelly stretch`() {
        val slots = mapOf(
            0 to Rect(left = 0f, top = 0f, right = 80f, bottom = 50f),
            1 to Rect(left = 84f, top = 0f, right = 164f, bottom = 50f),
        )

        val rest = SonaPrismDockGeometry.computeLensRect(
            position = 0f,
            slotBounds = slots,
            count = 2,
            lift = 0f,
            stretch = 0f,
            isHorizontal = true,
            lensGrowthPx = 8f,
        )
        assertNotNull(rest)
        assertEquals(slots[0]!!, rest!!)

        val lifted = SonaPrismDockGeometry.computeLensRect(
            position = 0f,
            slotBounds = slots,
            count = 2,
            lift = 1f,
            stretch = 0f,
            isHorizontal = true,
            lensGrowthPx = 8f,
        )!!
        assertEquals(slots[0]!!.width + 16f, lifted.width, 0.01f)
        assertEquals(slots[0]!!.height + 16f, lifted.height, 0.01f)
        assertEquals(slots[0]!!.center, lifted.center)

        val horizontalJelly = SonaPrismDockGeometry.computeLensRect(
            position = 0.5f,
            slotBounds = slots,
            count = 2,
            lift = 1f,
            stretch = 0.12f,
            isHorizontal = true,
            lensGrowthPx = 8f,
        )!!
        assertTrue(horizontalJelly.width > lifted.width)
        assertTrue(horizontalJelly.height < lifted.height)

        val verticalSlots = mapOf(
            0 to Rect(left = 0f, top = 0f, right = 64f, bottom = 52f),
            1 to Rect(left = 0f, top = 56f, right = 64f, bottom = 108f),
        )
        val verticalJelly = SonaPrismDockGeometry.computeLensRect(
            position = 0.5f,
            slotBounds = verticalSlots,
            count = 2,
            lift = 1f,
            stretch = 0.12f,
            isHorizontal = false,
            lensGrowthPx = 8f,
        )!!
        val verticalLifted = SonaPrismDockGeometry.computeLensRect(
            position = 0.5f,
            slotBounds = verticalSlots,
            count = 2,
            lift = 1f,
            stretch = 0f,
            isHorizontal = false,
            lensGrowthPx = 8f,
        )!!
        assertTrue(verticalJelly.height > verticalLifted.height)
        assertTrue(verticalJelly.width < verticalLifted.width)
    }

    @Test
    fun `continuous 120Hz spring retargeting preserves velocity and drives jelly flow`() {
        val lens = SonaSpring1D(0f)
        val jelly = SonaSpring1D(0f)
        val dt = 1f / 120f
        var maxVelocity = 0f
        var maxJelly = 0f

        // Simulate 25 frames (~208ms) of continuous finger drag from slot 0.0 to slot 1.0
        for (frame in 1..25) {
            val fingerPos = frame / 25f
            lens.springTo(fingerPos, SonaPrismDockMotion.FollowSpring)
            lens.step(dt)
            maxVelocity = maxOf(maxVelocity, kotlin.math.abs(lens.velocity))
            val braking = maxOf(0f, -lens.acceleration * kotlin.math.sign(lens.velocity))
            val jellyTarget = com.sona.android.app.ui.liquid.SonaLiquidMotion.computeJellyStretchTarget(
                velocitySlotsPerSec = lens.velocity,
                brakingSlotsPerSec2 = braking,
            )
            jelly.springTo(jellyTarget, SonaPrismDockMotion.JellySpring)
            jelly.step(dt)
            maxJelly = maxOf(maxJelly, jelly.value)
        }

        // Lens must smoothly track the moving finger with natural spring lag (~2*zeta*v/omega)
        // and generate real continuous velocity + jelly stretch (never stalling near 0).
        assertTrue("Expected lens to track smoothly into [0.70, 0.95], got ${lens.value}", lens.value in 0.70f..0.95f)
        assertTrue("Expected non-trivial continuous velocity, got $maxVelocity", maxVelocity > 3.5f)
        assertTrue("Expected visible jelly stretch during drag, got $maxJelly", maxJelly > 0.06f)

        // Let springs settle to rest after finger stops
        for (frame in 1..240) {
            lens.step(dt)
            val braking = maxOf(0f, -lens.acceleration * kotlin.math.sign(lens.velocity))
            val jellyTarget = com.sona.android.app.ui.liquid.SonaLiquidMotion.computeJellyStretchTarget(
                velocitySlotsPerSec = lens.velocity,
                brakingSlotsPerSec2 = braking,
            )
            jelly.springTo(jellyTarget, SonaPrismDockMotion.JellySpring)
            jelly.step(dt)
        }
        assertEquals(1f, lens.value, 0.005f)
        assertEquals(0f, jelly.value, 0.01f)
    }

    @Test
    fun `non-glass dock palette avoids washed-out white container in light mode`() {
        val light = com.sona.android.app.ui.theme.SonaLightColorScheme
        val dark = com.sona.android.app.ui.theme.SonaDarkColorScheme

        assertEquals(light.surfaceContainerHigh, SonaPrismDockPalette.containerColor(light, isDark = false))
        assertEquals(light.surfaceContainerLowest, SonaPrismDockPalette.lensRestColor(light, isDark = false))
        assertEquals(dark.surfaceContainerHigh, SonaPrismDockPalette.containerColor(dark, isDark = true))
        assertEquals(dark.surfaceContainerHighest, SonaPrismDockPalette.lensRestColor(dark, isDark = true))
    }

    @Test
    fun `re-tapping active tab invokes onReselectIndex while tab switch and drag do not`() {
        val noOpHaptic = object : androidx.compose.ui.hapticfeedback.HapticFeedback {
            override fun performHapticFeedback(hapticFeedbackType: androidx.compose.ui.hapticfeedback.HapticFeedbackType) = Unit
        }
        val state = SonaPrismDockState(initialIndex = 0, isHorizontal = true, haptic = noOpHaptic)
        state.slotBounds[0] = Rect(left = 0f, top = 0f, right = 100f, bottom = 52f)
        state.slotBounds[1] = Rect(left = 104f, top = 0f, right = 204f, bottom = 52f)
        state.containerSize = androidx.compose.ui.unit.IntSize(204, 52)

        val selected = mutableListOf<Int>()
        val reselected = mutableListOf<Int>()
        val callbacks = SonaPrismDockCallbacks(
            onSelectIndex = { selected.add(it) },
            onReselectIndex = { reselected.add(it) },
        )

        // Tap active slot 0 -> triggers reselect
        state.onPointerDown(pointerAxisPx = 50f, selectedIndex = 0, count = 2)
        state.onPointerEnd(committed = true, velocityAxisPxPerSec = 0f, count = 2, isRtl = false, callbacks = callbacks)
        assertEquals(emptyList<Int>(), selected)
        assertEquals(listOf(0), reselected)

        // Tap inactive slot 1 -> triggers select, not reselect
        state.onPointerDown(pointerAxisPx = 150f, selectedIndex = 0, count = 2)
        state.onPointerEnd(committed = true, velocityAxisPxPerSec = 0f, count = 2, isRtl = false, callbacks = callbacks)
        assertEquals(listOf(1), selected)
        assertEquals(listOf(0), reselected)

        // Drag and return to slot 0 -> does not trigger reselect
        state.onPointerDown(pointerAxisPx = 50f, selectedIndex = 0, count = 2)
        state.onPointerMove(pointerAxisPx = 90f, touchSlopPx = 12f, count = 2, canScrubHost = false, callbacks = callbacks)
        state.onPointerMove(pointerAxisPx = 50f, touchSlopPx = 12f, count = 2, canScrubHost = false, callbacks = callbacks)
        state.onPointerEnd(committed = true, velocityAxisPxPerSec = 0f, count = 2, isRtl = false, callbacks = callbacks)
        assertEquals(listOf(0), reselected)
    }
}
