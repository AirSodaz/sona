package com.sona.android.app.feature.settings

import com.sona.android.app.R
import com.sona.android.app.ui.theme.SonaColorEngine
import com.sona.android.app.ui.theme.SonaDarkColorScheme
import com.sona.android.app.ui.theme.SonaDarkSemanticColors
import com.sona.android.app.ui.theme.SonaLightColorScheme
import com.sona.android.app.ui.theme.SonaLightSemanticColors
import com.sona.android.application.settings.AppUpdateChannel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AboutSettingsPresentationTest {
    @Test
    fun `version channel badge colors maintain accessible contrast in light and dark themes`() {
        val lightBg = SonaLightColorScheme.surfaceContainerHighest
        val darkBg = SonaDarkColorScheme.surfaceContainerHighest

        for (channel in AppUpdateChannel.entries) {
            val lightColors = resolveVersionChannelBadgeColors(
                channel = channel,
                surfaceColor = lightBg,
                semanticColors = SonaLightSemanticColors,
                stableBorderColor = SonaLightColorScheme.outlineVariant,
            )
            val lightRatio = SonaColorEngine.contrastRatio(lightColors.labelColor, lightBg)
            assertTrue(
                "Expected >= 4.5 contrast for $channel on light badge surface, got $lightRatio",
                lightRatio >= 4.5,
            )

            val darkColors = resolveVersionChannelBadgeColors(
                channel = channel,
                surfaceColor = darkBg,
                semanticColors = SonaDarkSemanticColors,
                stableBorderColor = SonaDarkColorScheme.outlineVariant,
            )
            val darkRatio = SonaColorEngine.contrastRatio(darkColors.labelColor, darkBg)
            assertTrue(
                "Expected >= 4.5 contrast for $channel on dark badge surface, got $darkRatio",
                darkRatio >= 4.5,
            )

            if (channel == AppUpdateChannel.STABLE) {
                assertEquals(SonaLightColorScheme.outlineVariant, lightColors.borderColor)
                assertEquals(SonaDarkColorScheme.outlineVariant, darkColors.borderColor)
            } else {
                assertEquals(lightColors.labelColor.copy(alpha = 0.35f), lightColors.borderColor)
                assertEquals(darkColors.labelColor.copy(alpha = 0.35f), darkColors.borderColor)
            }
        }
    }

    @Test
    fun `dispose resets up-to-date status only outside configuration changes`() {
        assertTrue(shouldResetAboutStatusOnDispose(isChangingConfigurations = false))
        assertFalse(shouldResetAboutStatusOnDispose(isChangingConfigurations = true))
    }

    @Test
    fun `channel label resources map every build channel`() {
        assertEquals(R.string.about_channel_stable, AppUpdateChannel.STABLE.labelRes)
        assertEquals(R.string.about_channel_nightly, AppUpdateChannel.NIGHTLY.labelRes)
        assertEquals(R.string.about_channel_ci, AppUpdateChannel.CI.labelRes)
        assertEquals(R.string.about_channel_dev, AppUpdateChannel.DEV.labelRes)
    }

    @Test
    fun `brand icon palette maintains high contrast in both light and dark themes`() {
        val lightPalette = resolveBrandIconPalette(isDark = false)
        val darkPalette = resolveBrandIconPalette(isDark = true)

        assertTrue(
            SonaColorEngine.contrastRatio(lightPalette.foreground, lightPalette.background) >= 4.5,
        )
        assertTrue(
            SonaColorEngine.contrastRatio(darkPalette.foreground, darkPalette.background) >= 4.5,
        )
    }
}
