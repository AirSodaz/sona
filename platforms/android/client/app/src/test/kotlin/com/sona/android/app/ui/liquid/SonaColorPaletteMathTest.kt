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
        assertNull(SonaColorPaletteMath.parseHexRgb("-12345"))
        assertNull(SonaColorPaletteMath.parseHexRgb("+12345"))
        assertNull(SonaColorPaletteMath.parseHexRgb("#-00001"))
        assertNull(SonaColorPaletteMath.parseHexRgb(""))

        assertEquals("5B82E8", SonaColorPaletteMath.formatHexRgb(0x125B82E8))
        assertEquals("#5B82E8", SonaColorPaletteMath.formatHexRgb(0xFF5B82E8.toInt(), includeHash = true))
    }

    @Test
    fun `hsvToArgb normalizes wrapped and negative hue angles`() {
        assertEquals(
            SonaColorPaletteMath.hsvToArgb(SonaHsvColor(0f, 1f, 1f)),
            SonaColorPaletteMath.hsvToArgb(SonaHsvColor(360f, 1f, 1f)),
        )
        assertEquals(
            SonaColorPaletteMath.hsvToArgb(SonaHsvColor(300f, 1f, 1f)),
            SonaColorPaletteMath.hsvToArgb(SonaHsvColor(-60f, 1f, 1f)),
        )
        assertEquals(
            SonaColorPaletteMath.hsvToArgb(SonaHsvColor(60f, 1f, 1f)),
            SonaColorPaletteMath.hsvToArgb(SonaHsvColor(420f, 1f, 1f)),
        )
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

        // With thumb inset, inset..width-inset maps directly to 0..360
        assertEquals(0f, SonaColorPaletteMath.hueBarPositionToHue(20f, 400f, horizontalInset = 20f), 0.001f)
        assertEquals(180f, SonaColorPaletteMath.hueBarPositionToHue(200f, 400f, horizontalInset = 20f), 0.001f)
        assertEquals(360f, SonaColorPaletteMath.hueBarPositionToHue(380f, 400f, horizontalInset = 20f), 0.001f)
        assertEquals(0f, SonaColorPaletteMath.hueBarPositionToHue(0f, 400f, horizontalInset = 20f), 0.001f)
        assertEquals(360f, SonaColorPaletteMath.hueBarPositionToHue(400f, 400f, horizontalInset = 20f), 0.001f)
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

        val fromMidGray = SonaColorPaletteMath.applyHueInteraction(
            current = SonaHsvColor(hue = 0f, saturation = 0f, value = 0.5f),
            nextHue = 90f,
        )
        assertEquals(90f, fromMidGray.hue, 0.001f)
        assertEquals(1f, fromMidGray.saturation, 0.001f)
        assertEquals(0.5f, fromMidGray.value, 0.001f)

        val fromDarkChromatic = SonaColorPaletteMath.applyHueInteraction(
            current = SonaHsvColor(hue = 15f, saturation = 0.5f, value = 0f),
            nextHue = 270f,
        )
        assertEquals(270f, fromDarkChromatic.hue, 0.001f)
        assertEquals(0.5f, fromDarkChromatic.saturation, 0.001f)
        assertEquals(1f, fromDarkChromatic.value, 0.001f)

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

    @Test
    fun `wcag contrast backing protects pure black on dark surfaces and ivory on light surfaces`() {
        val darkCard = 0xFF242329.toInt()
        val darkBlock = 0xFF36343B.toInt()
        val lightCard = 0xFFFFFFFF.toInt()
        val lightBlock = 0xFFF3EDF7.toInt()

        // Pure black and deep graphite must trigger contrast backing in dark mode
        assertTrue(SonaColorPaletteMath.needsContrastBacking(0xFF000000.toInt(), darkCard))
        assertTrue(SonaColorPaletteMath.needsContrastBacking(0xFF000000.toInt(), darkBlock))
        assertTrue(SonaColorPaletteMath.needsContrastBacking(0xFF1E1E21.toInt(), darkCard))
        assertTrue(SonaColorPaletteMath.needsContrastBacking(0xFF1E1E21.toInt(), darkBlock))

        // Warm ivory and pure white must trigger contrast backing in light mode
        assertTrue(SonaColorPaletteMath.needsContrastBacking(0xFFF4F3EF.toInt(), lightCard))
        assertTrue(SonaColorPaletteMath.needsContrastBacking(0xFFF4F3EF.toInt(), lightBlock))
        assertTrue(SonaColorPaletteMath.needsContrastBacking(0xFFFFFFFF.toInt(), lightCard))

        // Chromatic presets keep tinted surfaces without forced backing
        val chromaticPresets = listOf(
            0xFF78716C.toInt(),
            0xFF5B82E8.toInt(),
            0xFF4EC39D.toInt(),
            0xFFE2A03F.toInt(),
            0xFFC96F6B.toInt(),
        )
        chromaticPresets.forEach { preset ->
            assertFalse("Expected no forced backing on dark card for $preset", SonaColorPaletteMath.needsContrastBacking(preset, darkCard))
            assertFalse("Expected no forced backing on light card for $preset", SonaColorPaletteMath.needsContrastBacking(preset, lightCard))
        }
    }
}
