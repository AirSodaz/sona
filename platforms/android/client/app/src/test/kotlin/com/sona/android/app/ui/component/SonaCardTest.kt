package com.sona.android.app.ui.component

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SonaCardTest {

    @Test
    fun `card design tokens conform to prism_ui 26dp inset-grouped specification`() {
        assertEquals(RoundedCornerShape(26.dp), SonaCardDefaults.CardShape)
        assertEquals(RoundedCornerShape(16.dp), SonaCardDefaults.SubGroupShape)
        assertEquals(0.dp, SonaCardDefaults.Elevation)
        assertEquals(0.75.dp, SonaCardDefaults.DividerThickness)
        assertEquals(22.dp, SonaCardDefaults.LeadingIconSize)
        assertEquals(14.dp, SonaCardDefaults.LeadingIconGap)
        assertEquals(16.dp, SonaCardDefaults.DividerIndent)
        assertEquals(52.dp, SonaCardDefaults.DividerIndentWithIcon)
        assertEquals(52.dp, SonaCardDefaults.DividerIndentWithBadge)
    }

    @Test
    fun `empty state defaults follow prism_ui null status proportions`() {
        assertEquals(148.dp, SonaEmptyStateDefaults.RegularIllustrationSize)
        assertEquals(112.dp, SonaEmptyStateDefaults.CompactIllustrationSize)
        assertEquals(560, SonaEmptyStateDefaults.COMPACT_HEIGHT_BREAKPOINT_DP)
        assertEquals(0.72f, SonaEmptyStateDefaults.BACKDROP_EXTENT_FRACTION)
    }

    @Test
    fun `adaptive horizontal insets match prism_ui ListInsets breakpoints`() {
        assertEquals(16.dp, SonaCardDefaults.horizontalInsetForWidthDp(360))
        assertEquals(16.dp, SonaCardDefaults.horizontalInsetForWidthDp(399))
        assertEquals(20.dp, SonaCardDefaults.horizontalInsetForWidthDp(400))
        assertEquals(20.dp, SonaCardDefaults.horizontalInsetForWidthDp(412))
    }

    @Test
    fun `switch defaults match prism_ui borderless pill dimensions`() {
        assertEquals(52.dp, SonaSwitchDefaults.TrackWidth)
        assertEquals(32.dp, SonaSwitchDefaults.TrackHeight)
        assertEquals(24.dp, SonaSwitchDefaults.ThumbDiameter)
    }

    @Test
    fun `directional SonaIcons wrap Lucide vectors with RTL autoMirror enabled`() {
        val directional = listOf(
            SonaIcons.ArrowBack,
            SonaIcons.ChevronRight,
            SonaIcons.OpenInNew,
            SonaIcons.Undo,
            SonaIcons.Redo,
            SonaIcons.FactCheck,
            SonaIcons.CallMerge,
            SonaIcons.CallSplit,
        )
        directional.forEach { icon ->
            assertTrue("${icon.name} should enable autoMirror", icon.autoMirror)
            assertTrue("${icon.name} should preserve vector children", icon.root.size > 0)
        }
    }
}
