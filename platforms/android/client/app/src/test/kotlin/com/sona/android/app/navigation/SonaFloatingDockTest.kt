package com.sona.android.app.navigation

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.window.core.layout.WindowSizeClass
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SonaFloatingDockTest {

    @Test
    fun `floating dock stays visible across library, detail, and settings routes`() {
        assertTrue(SonaFloatingDockDefaults.shouldShow("library"))
        assertTrue(SonaFloatingDockDefaults.shouldShow("library/rec-456"))
        assertTrue(SonaFloatingDockDefaults.shouldShow("library/{historyId}"))
        assertTrue(SonaFloatingDockDefaults.shouldShow("settings"))
        assertTrue(
            SonaFloatingDockDefaults.shouldShow(
                "settings?section={section}",
                sectionArg = null
            )
        )
        assertTrue(
            SonaFloatingDockDefaults.shouldShow(
                "settings?section={section}",
                sectionArg = ""
            )
        )
        assertTrue(SonaFloatingDockDefaults.shouldShow("settings?section=appearance"))
        assertTrue(SonaFloatingDockDefaults.shouldShow("settings?section=sync"))
        assertTrue(SonaFloatingDockDefaults.shouldShow("settings?section=recognition"))
        assertTrue(SonaFloatingDockDefaults.shouldShow("settings?section=llm"))
        assertTrue(SonaFloatingDockDefaults.shouldShow("settings?section=about"))
        assertTrue(
            SonaFloatingDockDefaults.shouldShow(
                "settings?section={section}",
                sectionArg = "appearance"
            )
        )
        assertFalse(SonaFloatingDockDefaults.shouldShow("home"))
        assertFalse(SonaFloatingDockDefaults.shouldShow(null))
    }

    @Test
    fun `create action shows only on non-selecting library root when idle and everywhere when recording`() {
        assertTrue(
            SonaAdaptiveNavigationPolicy.shouldShowCreateAction(
                route = "library",
                isSelectionActive = false,
                isRecordingActive = false,
            ),
        )
        assertFalse(
            SonaAdaptiveNavigationPolicy.shouldShowCreateAction(
                route = "library",
                isSelectionActive = true,
                isRecordingActive = false,
            ),
        )
        assertFalse(
            SonaAdaptiveNavigationPolicy.shouldShowCreateAction(
                route = "library/rec-456",
                isSelectionActive = false,
                isRecordingActive = false,
            ),
        )
        assertFalse(
            SonaAdaptiveNavigationPolicy.shouldShowCreateAction(
                route = "settings",
                isSelectionActive = false,
                isRecordingActive = false,
            ),
        )
        assertFalse(
            SonaAdaptiveNavigationPolicy.shouldShowCreateAction(
                route = "settings?section=appearance",
                isSelectionActive = false,
                isRecordingActive = false,
            ),
        )

        for (route in listOf("library", "library/rec-456", "settings", "settings?section=sync")) {
            assertTrue(
                SonaAdaptiveNavigationPolicy.shouldShowCreateAction(
                    route = route,
                    isSelectionActive = false,
                    isRecordingActive = true,
                ),
            )
            assertTrue(
                SonaAdaptiveNavigationPolicy.shouldShowCreateAction(
                    route = route,
                    isSelectionActive = true,
                    isRecordingActive = true,
                ),
            )
        }
    }

    @Test
    fun `floating dock and navigation rail design specs conform to shared M3 Expressive split tokens`() {
        assertEquals(RoundedCornerShape(32.dp), SonaFloatingDockDefaults.ContainerShape)
        assertEquals(RoundedCornerShape(28.dp), SonaFloatingDockDefaults.CaptureShape)
        assertEquals(6.dp, SonaFloatingDockDefaults.Elevation)
        assertEquals(16.dp, SonaFloatingDockDefaults.HorizontalMargin)
        assertEquals(12.dp, SonaFloatingDockDefaults.BottomMargin)
        assertEquals(62.dp, SonaFloatingDockDefaults.DockHeight)
        assertEquals(62.dp, SonaFloatingDockDefaults.CreateButtonSize)
        assertEquals(10.dp, SonaFloatingDockDefaults.ItemSpacing)
        assertEquals(72.dp, SonaFloatingDockDefaults.TabMinWidth)

        assertEquals(
            SonaFloatingDockDefaults.ContainerShape,
            SonaNavigationRailDefaults.ContainerShape
        )
        assertEquals(SonaFloatingDockDefaults.PillShape, SonaNavigationRailDefaults.PillShape)
        assertEquals(SonaFloatingDockDefaults.CaptureShape, SonaNavigationRailDefaults.CaptureShape)
        assertEquals(SonaFloatingDockDefaults.Elevation, SonaNavigationRailDefaults.Elevation)
        assertEquals(
            SonaFloatingDockDefaults.CreateButtonSize,
            SonaNavigationRailDefaults.CreateButtonSize
        )
        assertEquals(SonaFloatingDockDefaults.ItemSpacing, SonaNavigationRailDefaults.ItemSpacing)
        assertEquals(12.dp, SonaNavigationRailDefaults.OuterStartMargin)
        assertEquals(12.dp, SonaNavigationRailDefaults.OuterEndMargin)
        assertEquals(12.dp, SonaNavigationRailDefaults.OuterVerticalMargin)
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

    @Test
    fun `dock layout spec progressively compacts and falls back to icon-only on extreme squeeze`() {
        val standard = SonaFloatingDockDefaults.resolveLayoutSpec(
            availableWidthDp = 412.dp,
            fontScale = 1.0f,
            isActiveRecording = false,
        )
        assertEquals(SonaFloatingDockDefaults.TabMinWidth, standard.tabMinWidth)
        assertEquals(SonaFloatingDockDefaults.ItemSpacing, standard.itemSpacing)
        assertTrue(standard.showTabLabels)

        val compact = SonaFloatingDockDefaults.resolveLayoutSpec(
            availableWidthDp = 320.dp,
            fontScale = 1.0f,
            isActiveRecording = false,
        )
        assertEquals(SonaFloatingDockDefaults.CompactTabMinWidth, compact.tabMinWidth)
        assertEquals(SonaFloatingDockDefaults.CompactItemSpacing, compact.itemSpacing)
        assertTrue(compact.showTabLabels)

        val activeRecordingLargeFont = SonaFloatingDockDefaults.resolveLayoutSpec(
            availableWidthDp = 360.dp,
            fontScale = 1.5f,
            isActiveRecording = true,
        )
        assertEquals(
            SonaFloatingDockDefaults.IconOnlyTabMinWidth,
            activeRecordingLargeFont.tabMinWidth
        )
        assertFalse(activeRecordingLargeFont.showTabLabels)
    }

    @Test
    fun `create menu geometry resolves LTR and RTL target rects and interpolates from anchor`() {
        val dockAnchorLtr = Rect(left = 260f, top = 700f, right = 322f, bottom = 762f)
        val ltrAbove = SonaCreateMenuGeometry.resolveTargetRect(
            anchorRect = dockAnchorLtr,
            cardWidthPx = 220f,
            cardHeightPx = 120f,
            placement = SonaCreateMenuPlacement.ABOVE_END,
            layoutDirection = LayoutDirection.Ltr,
            viewportWidthPx = 400f,
            viewportHeightPx = 800f,
            menuGapPx = 12f,
            screenEdgePaddingPx = 16f,
        )
        assertEquals(102f, ltrAbove.left, 0.01f)
        assertEquals(322f, ltrAbove.right, 0.01f)
        assertEquals(568f, ltrAbove.top, 0.01f)
        assertEquals(688f, ltrAbove.bottom, 0.01f)

        val dockAnchorRtl = Rect(left = 40f, top = 700f, right = 102f, bottom = 762f)
        val rtlAbove = SonaCreateMenuGeometry.resolveTargetRect(
            anchorRect = dockAnchorRtl,
            cardWidthPx = 220f,
            cardHeightPx = 120f,
            placement = SonaCreateMenuPlacement.ABOVE_END,
            layoutDirection = LayoutDirection.Rtl,
            viewportWidthPx = 400f,
            viewportHeightPx = 800f,
            menuGapPx = 12f,
            screenEdgePaddingPx = 16f,
        )
        assertEquals(40f, rtlAbove.left, 0.01f)
        assertEquals(260f, rtlAbove.right, 0.01f)

        val railAnchorRtl = Rect(left = 920f, top = 32f, right = 984f, bottom = 88f)
        val rtlRail = SonaCreateMenuGeometry.resolveTargetRect(
            anchorRect = railAnchorRtl,
            cardWidthPx = 220f,
            cardHeightPx = 120f,
            placement = SonaCreateMenuPlacement.END_TOP,
            layoutDirection = LayoutDirection.Rtl,
            viewportWidthPx = 1000f,
            viewportHeightPx = 800f,
            menuGapPx = 12f,
            screenEdgePaddingPx = 16f,
        )
        assertEquals(688f, rtlRail.left, 0.01f)
        assertEquals(908f, rtlRail.right, 0.01f)
        assertEquals(32f, rtlRail.top, 0.01f)

        val startMorph = SonaCreateMenuGeometry.interpolateMorphRect(
            anchorRect = dockAnchorLtr,
            targetRect = ltrAbove,
            progress = 0f,
            placement = SonaCreateMenuPlacement.ABOVE_END,
            layoutDirection = LayoutDirection.Ltr,
        )
        assertEquals(dockAnchorLtr, startMorph)

        val midMorph = SonaCreateMenuGeometry.interpolateMorphRect(
            anchorRect = dockAnchorLtr,
            targetRect = ltrAbove,
            progress = 0.25f,
            placement = SonaCreateMenuPlacement.ABOVE_END,
            layoutDirection = LayoutDirection.Ltr,
        )
        assertTrue(midMorph.top < dockAnchorLtr.top)
        assertTrue(midMorph.bottom > ltrAbove.bottom)
        assertEquals(dockAnchorLtr.right, midMorph.right, 0.01f)

        val endMorph = SonaCreateMenuGeometry.interpolateMorphRect(
            anchorRect = dockAnchorLtr,
            targetRect = ltrAbove,
            progress = 1f,
            placement = SonaCreateMenuPlacement.ABOVE_END,
            layoutDirection = LayoutDirection.Ltr,
        )
        assertEquals(ltrAbove, endMorph)
    }

    @Test
    fun `sliding indicator geometry stretches leading edge ahead of trailing edge across tabs`() {
        val leftSlot = Rect(left = 0f, top = 4f, right = 80f, bottom = 56f)
        val rightSlot = Rect(left = 84f, top = 4f, right = 164f, bottom = 56f)

        val forwardMid = SonaSlidingIndicatorGeometry.resolveRect(
            previous = leftSlot,
            target = rightSlot,
            leadingProgress = 0.8f,
            trailingProgress = 0.3f,
            isHorizontal = true,
        )
        assertTrue(forwardMid.width > leftSlot.width)
        assertEquals(84f * 0.3f, forwardMid.left, 0.01f)
        assertEquals(80f + 84f * 0.8f, forwardMid.right, 0.01f)

        val backwardMid = SonaSlidingIndicatorGeometry.resolveRect(
            previous = rightSlot,
            target = leftSlot,
            leadingProgress = 0.8f,
            trailingProgress = 0.3f,
            isHorizontal = true,
        )
        assertTrue(backwardMid.width > rightSlot.width)
        assertEquals(84f * (1f - 0.8f), backwardMid.left, 0.01f)
        assertEquals(80f + 84f * (1f - 0.3f), backwardMid.right, 0.01f)

        val verticalTop = Rect(left = 4f, top = 0f, right = 68f, bottom = 52f)
        val verticalBottom = Rect(left = 4f, top = 56f, right = 68f, bottom = 108f)
        val verticalEnd = SonaSlidingIndicatorGeometry.resolveRect(
            previous = verticalTop,
            target = verticalBottom,
            leadingProgress = 1f,
            trailingProgress = 1f,
            isHorizontal = false,
        )
        assertEquals(verticalBottom, verticalEnd)
    }
}
