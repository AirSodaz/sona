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
    fun `floating dock design specs conform to M3 Expressive guidelines`() {
        assertEquals(RoundedCornerShape(32.dp), SonaFloatingDockDefaults.ContainerShape)
        assertEquals(RoundedCornerShape(28.dp), SonaFloatingDockDefaults.CaptureShape)
        assertEquals(6.dp, SonaFloatingDockDefaults.Elevation)
        assertEquals(16.dp, SonaFloatingDockDefaults.HorizontalMargin)
        assertEquals(12.dp, SonaFloatingDockDefaults.BottomMargin)
        assertEquals(480.dp, SonaFloatingDockDefaults.MaxWidth)
        assertEquals(62.dp, SonaFloatingDockDefaults.DockHeight)
    }

    @Test
    fun `chrome mode switches to navigation rail at medium breakpoint`() {
        assertEquals(
            SonaNavigationChromeMode.FLOATING_DOCK,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(320.dp),
        )
        assertEquals(
            SonaNavigationChromeMode.FLOATING_DOCK,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(599.dp),
        )
        assertEquals(
            SonaNavigationChromeMode.NAVIGATION_RAIL,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(600.dp),
        )
        assertEquals(
            SonaNavigationChromeMode.NAVIGATION_RAIL,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(840.dp),
        )
        assertEquals(
            SonaNavigationChromeMode.FLOATING_DOCK,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(WindowSizeClass(412, 915)),
        )
        assertEquals(
            SonaNavigationChromeMode.NAVIGATION_RAIL,
            SonaAdaptiveNavigationPolicy.resolveChromeMode(WindowSizeClass(600, 960)),
        )
    }

    @Test
    fun `floating dock switches to compact narrow layout on small widths or large font scales`() {
        assertEquals(
            SonaDockLayoutMode.COMPACT_NARROW,
            SonaFloatingDockDefaults.resolveDockLayoutMode(availableWidthDp = 320.dp),
        )
        assertEquals(
            SonaDockLayoutMode.COMPACT_NARROW,
            SonaFloatingDockDefaults.resolveDockLayoutMode(availableWidthDp = 360.dp),
        )
        assertEquals(
            SonaDockLayoutMode.COMPACT_NARROW,
            SonaFloatingDockDefaults.resolveDockLayoutMode(
                availableWidthDp = 420.dp,
                fontScale = 1.3f,
            ),
        )
        assertEquals(
            SonaDockLayoutMode.STANDARD,
            SonaFloatingDockDefaults.resolveDockLayoutMode(availableWidthDp = 412.dp),
        )
        assertEquals(
            SonaDockLayoutMode.STANDARD,
            SonaFloatingDockDefaults.resolveDockLayoutMode(
                availableWidthDp = 400.dp,
                isActiveRecording = true,
            ),
        )
        assertEquals(
            SonaDockLayoutMode.COMPACT_NARROW,
            SonaFloatingDockDefaults.resolveDockLayoutMode(
                availableWidthDp = 360.dp,
                isActiveRecording = true,
            ),
        )
    }
}
