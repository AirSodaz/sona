package com.sona.android.app.feature.library

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ProjectAppearanceTest {

    @Test
    fun `preset palette matches desktop COLOR_PRESETS exactly`() {
        assertEquals(
            listOf(
                "#F4F3EF",
                "#1E1E21",
                "#78716C",
                "#5B82E8",
                "#4EC39D",
                "#E2A03F",
                "#C96F6B",
            ),
            PROJECT_COLOR_PRESETS,
        )
    }

    @Test
    fun `custom color detection distinguishes presets from arbitrary valid hex colors`() {
        PROJECT_COLOR_PRESETS.forEach { preset ->
            assertFalse("Preset $preset should not be marked custom", isCustomProjectColor(preset))
            assertFalse("Lowercase preset $preset should not be marked custom", isCustomProjectColor(preset.lowercase()))
        }

        assertTrue(isCustomProjectColor("#AC1298"))
        assertTrue(isCustomProjectColor("#ac1298"))
        assertTrue(isCustomProjectColor("2B638B"))
        assertFalse(isCustomProjectColor(""))
        assertFalse(isCustomProjectColor("invalid"))
        assertFalse(isCustomProjectColor("-12345"))
        assertFalse(isCustomProjectColor("+12345"))
        assertFalse(isCustomProjectColor("#-00001"))
    }

    @Test
    fun `parse and normalize project color fall back to default stone gray`() {
        assertEquals(0xFF78716C.toInt(), parseProjectColorArgb(""))
        assertEquals(0xFF78716C.toInt(), parseProjectColorArgb("not-a-color"))
        assertEquals(0xFF78716C.toInt(), parseProjectColorArgb("-12345"))
        assertEquals(0xFF78716C.toInt(), parseProjectColorArgb("#-00001"))
        assertEquals(0xFFAC1298.toInt(), parseProjectColorArgb("#ac1298"))

        assertEquals(DEFAULT_PROJECT_COLOR, normalizeProjectColorHex(""))
        assertEquals("#AC1298", normalizeProjectColorHex("#ac1298"))
    }

    @Test
    fun `system icon detection preserves desktop synced emojis as non-system icons`() {
        assertTrue(isKnownSystemProjectIcon(""))
        assertTrue(isKnownSystemProjectIcon("system:folder"))
        assertTrue(isKnownSystemProjectIcon("system:mic"))
        assertTrue(isKnownSystemProjectIcon("system:file"))
        assertTrue(isKnownSystemProjectIcon("system:code"))

        assertFalse(isKnownSystemProjectIcon("📌"))
        assertFalse(isKnownSystemProjectIcon("system:emby"))
    }
}
