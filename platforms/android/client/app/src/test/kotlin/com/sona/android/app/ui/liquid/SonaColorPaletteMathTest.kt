package com.sona.android.app.ui.liquid

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SonaColorPaletteMathTest {

    @Test
    fun `rgb to hsv and back round-trips primary, grayscale, and desktop preset colors`() {
        val samples = listOf(
            0xFFFF0000.toInt(),
            0xFF00FF00.toInt(),
            0xFF0000FF.toInt(),
            0xFFFFFF00.toInt(),
            0xFF00FFFF.toInt(),
            0xFFFF00FF.toInt(),
            0xFFFFFFFF.toInt(),
            0xFF000000.toInt(),
            0xFF808080.toInt(),
            0xFFF4F3EF.toInt(),
            0xFF1E1E21.toInt(),
            0xFF78716C.toInt(),
            0xFF5B82E8.toInt(),
            0xFF4EC39D.toInt(),
            0xFFE2A03F.toInt(),
            0xFFC96F6B.toInt(),
        )

        samples.forEach { argb ->
            val hsv = SonaColorPaletteMath.rgbToHsv(argb)
            val reconstructed = SonaColorPaletteMath.hsvToArgb(hsv)
            assertEquals(
                "Round-trip mismatch for ${SonaColorPaletteMath.formatHexRgb(argb, true)}",
                argb,
                reconstructed,
            )
        }
    }

    @Test
    fun `hex sanitization, parsing, and formatting handle prefixes, case, and invalid inputs`() {
        assertEquals("5B82E8", SonaColorPaletteMath.sanitizeHexInput("  #5b82e8xyz "))
        assertEquals("ABCDEF", SonaColorPaletteMath.sanitizeHexInput("abcdef123"))

        assertEquals(0xFF5B82E8.toInt(), SonaColorPaletteMath.parseHexRgb("#5b82e8"))
        assertEquals(0xFF5B82E8.toInt(), SonaColorPaletteMath.parseHexRgb("5B82E8"))
        assertNull(SonaColorPaletteMath.parseHexRgb("#5B82E"))
        assertNull(SonaColorPaletteMath.parseHexRgb("ZZZZZZ"))
        assertNull(SonaColorPaletteMath.parseHexRgb(""))

        assertEquals("5B82E8", SonaColorPaletteMath.formatHexRgb(0x125B82E8))
        assertEquals("#5B82E8", SonaColorPaletteMath.formatHexRgb(0xFF5B82E8.toInt(), includeHash = true))
    }

    @Test
    fun `board and hue bar coordinate conversions clamp bounds safely`() {
        assertEquals(0f to 1f, SonaColorPaletteMath.boardPositionToSv(0f, 0f, 200f, 100f))
        assertEquals(1f to 0f, SonaColorPaletteMath.boardPositionToSv(200f, 100f, 200f, 100f))
        assertEquals(0.5f to 0.5f, SonaColorPaletteMath.boardPositionToSv(100f, 50f, 200f, 100f))
        assertEquals(0f to 1f, SonaColorPaletteMath.boardPositionToSv(-20f, -10f, 200f, 100f))
        assertEquals(1f to 0f, SonaColorPaletteMath.boardPositionToSv(999f, 999f, 200f, 100f))
        assertEquals(0f to 1f, SonaColorPaletteMath.boardPositionToSv(50f, 50f, 0f, 0f))

        assertEquals(0f, SonaColorPaletteMath.hueBarPositionToHue(-10f, 360f), 0.001f)
        assertEquals(180f, SonaColorPaletteMath.hueBarPositionToHue(180f, 360f), 0.001f)
        assertEquals(360f, SonaColorPaletteMath.hueBarPositionToHue(500f, 360f), 0.001f)
        assertEquals(0f, SonaColorPaletteMath.hueBarPositionToHue(50f, 0f), 0.001f)
    }

    @Test
    fun `hue interaction wakes zero saturation or value so hue changes are immediately visible`() {
        val fromWhite = SonaColorPaletteMath.applyHueInteraction(
            current = SonaHsvColor(hue = 0f, saturation = 0f, value = 1f),
            nextHue = 210f,
        )
        assertEquals(210f, fromWhite.hue, 0.001f)
        assertEquals(1f, fromWhite.saturation, 0.001f)
        assertEquals(1f, fromWhite.value, 0.001f)

        val fromBlack = SonaColorPaletteMath.applyHueInteraction(
            current = SonaHsvColor(hue = 0f, saturation = 0f, value = 0f),
            nextHue = 120f,
        )
        assertEquals(120f, fromBlack.hue, 0.001f)
        assertEquals(1f, fromBlack.saturation, 0.001f)
        assertEquals(1f, fromBlack.value, 0.001f)

        val fromChromatic = SonaColorPaletteMath.applyHueInteraction(
            current = SonaHsvColor(hue = 30f, saturation = 0.6f, value = 0.8f),
            nextHue = 240f,
        )
        assertEquals(240f, fromChromatic.hue, 0.001f)
        assertEquals(0.6f, fromChromatic.saturation, 0.001f)
        assertEquals(0.8f, fromChromatic.value, 0.001f)
    }

    @Test
    fun `lightness contrast detection matches desktop YIQ threshold`() {
        assertTrue(SonaColorPaletteMath.isLightColor(0xFFF4F3EF.toInt()))
        assertTrue(SonaColorPaletteMath.isLightColor(0xFFE2A03F.toInt()))
        assertTrue(SonaColorPaletteMath.isLightColor(0xFF4EC39D.toInt()))
        assertFalse(SonaColorPaletteMath.isLightColor(0xFF1E1E21.toInt()))
        assertFalse(SonaColorPaletteMath.isLightColor(0xFF5B82E8.toInt()))
        assertFalse(SonaColorPaletteMath.isLightColor(0xFF78716C.toInt()))
    }
}
