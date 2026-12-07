package com.sona.android.app.navigation

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LiquidDockGestureTest {
    @Test
    fun `resolveDragQuickSelectOption hits live recording in top half and batch in bottom half`() {
        val menuRect = Rect(left = 100f, top = 400f, right = 320f, bottom = 540f)

        assertEquals(
            0,
            SonaCreateMenuGeometry.resolveDragQuickSelectOption(
                pointerInRoot = Offset(200f, 430f),
                targetRect = menuRect,
            ),
        )
        assertEquals(
            1,
            SonaCreateMenuGeometry.resolveDragQuickSelectOption(
                pointerInRoot = Offset(200f, 510f),
                targetRect = menuRect,
            ),
        )
        assertNull(
            SonaCreateMenuGeometry.resolveDragQuickSelectOption(
                pointerInRoot = Offset(200f, 380f),
                targetRect = menuRect,
            ),
        )
        assertNull(
            SonaCreateMenuGeometry.resolveDragQuickSelectOption(
                pointerInRoot = Offset(80f, 450f),
                targetRect = menuRect,
            ),
        )
    }

    @Test
    fun `canDragDockTabs is enabled only at settled root shell without active subpage or create menu`() {
        assertTrue(
            SonaAdaptiveNavigationPolicy.canDragDockTabs(
                isAtRootShell = true,
                settingsSinglePaneDetailActive = false,
                isCreateOverlayActive = false,
            ),
        )
        assertFalse(
            SonaAdaptiveNavigationPolicy.canDragDockTabs(
                isAtRootShell = false,
                settingsSinglePaneDetailActive = false,
                isCreateOverlayActive = false,
            ),
        )
        assertFalse(
            SonaAdaptiveNavigationPolicy.canDragDockTabs(
                isAtRootShell = true,
                settingsSinglePaneDetailActive = true,
                isCreateOverlayActive = false,
            ),
        )
        assertFalse(
            SonaAdaptiveNavigationPolicy.canDragDockTabs(
                isAtRootShell = true,
                settingsSinglePaneDetailActive = false,
                isCreateOverlayActive = true,
            ),
        )
    }
}
