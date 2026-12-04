package com.sona.android.app.navigation

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.unit.dp
import androidx.window.core.layout.WindowSizeClass
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SonaFloatingDockTest {

    @Test
    fun `floating dock is shown on root tabs`() {
        assertTrue(SonaFloatingDockDefaults.shouldShow("library"))
        assertTrue(SonaFloatingDockDefaults.shouldShow("settings"))
        assertTrue(SonaFloatingDockDefaults.shouldShow("settings?section={section}", sectionArg = null))
        assertTrue(SonaFloatingDockDefaults.shouldShow("settings?section={section}", sectionArg = ""))
    }

    @Test
    fun `floating dock is hidden on sub-pages and detail workspaces`() {
        assertFalse(SonaFloatingDockDefaults.shouldShow("home"))
        assertFalse(SonaFloatingDockDefaults.shouldShow("library/rec-456"))
        assertFalse(SonaFloatingDockDefaults.shouldShow("library/{historyId}"))
        assertFalse(SonaFloatingDockDefaults.shouldShow("settings?section=appearance"))
        assertFalse(SonaFloatingDockDefaults.shouldShow("settings?section=sync"))
        assertFalse(SonaFloatingDockDefaults.shouldShow("settings?section=recognition"))
        assertFalse(SonaFloatingDockDefaults.shouldShow("settings?section=llm"))
        assertFalse(SonaFloatingDockDefaults.shouldShow("settings?section=about"))
        assertFalse(SonaFloatingDockDefaults.shouldShow("settings?section={section}", sectionArg = "appearance"))
        assertFalse(SonaFloatingDockDefaults.shouldShow(null))
    }

    @Test
    fun `floating dock design specs conform to centered M3 Expressive split dock`() {
        assertEquals(RoundedCornerShape(32.dp), SonaFloatingDockDefaults.ContainerShape)
        assertEquals(RoundedCornerShape(28.dp), SonaFloatingDockDefaults.CaptureShape)
        assertEquals(6.dp, SonaFloatingDockDefaults.Elevation)
        assertEquals(16.dp, SonaFloatingDockDefaults.HorizontalMargin)
        assertEquals(12.dp, SonaFloatingDockDefaults.BottomMargin)
        assertEquals(62.dp, SonaFloatingDockDefaults.DockHeight)
        assertEquals(62.dp, SonaFloatingDockDefaults.CreateButtonSize)
        assertEquals(10.dp, SonaFloatingDockDefaults.ItemSpacing)
        assertEquals(72.dp, SonaFloatingDockDefaults.TabMinWidth)
    }

    @Test
    fun `chrome mode switches to navigation rail only at expanded width breakpoint`() {
        assertEquals(
            SonaNavigationChromeMode.FLOATING_DOCK,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(320.dp),
        )
        assertEquals(
            SonaNavigationChromeMode.FLOATING_DOCK,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(600.dp),
        )
        assertEquals(
            SonaNavigationChromeMode.FLOATING_DOCK,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(768.dp),
        )
        assertEquals(
            SonaNavigationChromeMode.FLOATING_DOCK,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(839.dp),
        )
        assertEquals(
            SonaNavigationChromeMode.NAVIGATION_RAIL,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(840.dp),
        )
        assertEquals(
            SonaNavigationChromeMode.NAVIGATION_RAIL,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(1280.dp),
        )
        assertEquals(
            SonaNavigationChromeMode.FLOATING_DOCK,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(WindowSizeClass(412, 915)),
        )
        assertEquals(
            SonaNavigationChromeMode.FLOATING_DOCK,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(WindowSizeClass(720, 1100)),
        )
        assertEquals(
            SonaNavigationChromeMode.NAVIGATION_RAIL,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(WindowSizeClass(840, 600)),
        )
        assertEquals(
            SonaNavigationChromeMode.NAVIGATION_RAIL,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(WindowSizeClass(1024, 768)),
        )
    }

    @Test
    fun `create menu placement aligns above dock or beside rail`() {
        assertEquals(
            SonaCreateMenuPlacement.ABOVE_END,
            SonaAdaptiveNavigationPolicy.resolveCreateMenuPlacement(SonaNavigationChromeMode.FLOATING_DOCK),
        )
        assertEquals(
            SonaCreateMenuPlacement.END_TOP,
            SonaAdaptiveNavigationPolicy.resolveCreateMenuPlacement(SonaNavigationChromeMode.NAVIGATION_RAIL),
        )
    }
}
