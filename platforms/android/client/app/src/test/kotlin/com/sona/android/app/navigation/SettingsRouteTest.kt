package com.sona.android.app.navigation

import com.sona.android.app.feature.settings.SettingsSection
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SettingsRouteTest {
    @Test
    fun `split speech and support configuration uses the new settings section routes`() {
        assertEquals("settings?section=local-models", settingsRoute(SettingsSection.LOCAL_MODELS))
        assertEquals("settings?section=online-models", settingsRoute(SettingsSection.ONLINE_MODELS))
        assertEquals("settings?section=storage", settingsRoute(SettingsSection.STORAGE))
        assertEquals("settings?section=updates-downloads", settingsRoute(SettingsSection.UPDATES_DOWNLOADS))
        assertEquals("settings?section=diagnostics-logs", settingsRoute(SettingsSection.DIAGNOSTICS_LOGS))
    }

    @Test
    fun `about uses the settings section route`() {
        assertEquals("settings?section=about", settingsRoute(SettingsSection.ABOUT))
    }

    @Test
    fun `settings destination matches its base and argument route`() {
        assertTrue(SonaDestination.SETTINGS.matches("settings"))
        assertTrue(SonaDestination.SETTINGS.matches("settings?section={section}"))
        assertFalse(SonaDestination.SETTINGS.matches("record"))
    }
}
