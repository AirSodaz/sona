package com.sona.android.app.ui.liquid

import androidx.compose.ui.unit.dp
import com.sona.android.app.ui.component.SonaOptionItem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SonaSheetComponentsTest {
    @Test
    fun sheetOptionDefaultsMatchPrismAndLiquidChipTokens() {
        assertEquals(18.dp, SonaSheetOptionDefaults.CornerRadius)
        assertEquals(54.dp, SonaSheetOptionDefaults.MinHeight)
        assertEquals(16.dp, SonaSheetOptionDefaults.HorizontalPadding)
        assertEquals(12.dp, SonaSheetOptionDefaults.VerticalPadding)
        assertEquals(8.dp, SonaSheetOptionDefaults.ItemSpacing)
        assertEquals(10.dp, SonaSheetOptionDefaults.PressMaxGrowth)
    }

    @Test
    fun searchFieldDefaultsMatchPrismFloatingFootBarTokens() {
        assertEquals(48.dp, SonaSearchFieldDefaults.Height)
        assertEquals(16.dp, SonaSearchFieldDefaults.FloatingMargin)
        assertEquals(10, SonaSearchFieldDefaults.SheetSearchMinItemCount)
        assertTrue(
            SonaSearchFieldDefaults.FloatingBottomContentInset >=
                SonaSearchFieldDefaults.Height + SonaSearchFieldDefaults.FloatingMargin,
        )
    }

    @Test
    fun filterSonaOptionsMatchesLabelAndSupportingTextCaseInsensitively() {
        val options = listOf(
            SonaOptionItem(value = "en", label = "English", supportingText = "en-US"),
            SonaOptionItem(value = "zh", label = "Chinese", supportingText = "zh-Hans"),
            SonaOptionItem(value = "ja", label = "Japanese", supportingText = null),
        )

        assertEquals(options, filterSonaOptions(options, ""))
        assertEquals(options, filterSonaOptions(options, "   "))
        assertEquals(listOf(options[0]), filterSonaOptions(options, "eng"))
        assertEquals(listOf(options[1]), filterSonaOptions(options, " HANS "))
        assertEquals(emptyList<SonaOptionItem<String>>(), filterSonaOptions(options, "french"))
    }
}
