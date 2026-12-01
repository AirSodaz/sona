package com.sona.android.app.ui.component

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Test

class SonaCardTest {

    @Test
    fun `card design tokens conform to 24dp inset-grouped specification`() {
        assertEquals(RoundedCornerShape(24.dp), SonaCardDefaults.CardShape)
        assertEquals(RoundedCornerShape(18.dp), SonaCardDefaults.SubGroupShape)
        assertEquals(2.dp, SonaCardDefaults.Elevation)
        assertEquals(56.dp, SonaCardDefaults.DividerIndent)
    }
}
