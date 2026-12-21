package com.sona.android.app.ui.component

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Test

class SonaCardTest {

    @Test
    fun `card design tokens conform to prism_ui 26dp inset-grouped specification`() {
        assertEquals(RoundedCornerShape(26.dp), SonaCardDefaults.CardShape)
        assertEquals(RoundedCornerShape(16.dp), SonaCardDefaults.SubGroupShape)
        assertEquals(0.dp, SonaCardDefaults.Elevation)
        assertEquals(0.75.dp, SonaCardDefaults.DividerThickness)
        assertEquals(30.dp, SonaCardDefaults.BadgeSize)
        assertEquals(8.dp, SonaCardDefaults.BadgeCornerRadius)
        assertEquals(16.dp, SonaCardDefaults.DividerIndent)
        assertEquals(50.dp, SonaCardDefaults.DividerIndentWithIcon)
        assertEquals(58.dp, SonaCardDefaults.DividerIndentWithBadge)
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
}
