package com.sona.android.app.feature.settings

import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.material3.adaptive.layout.ListDetailPaneScaffoldRole
import androidx.compose.material3.adaptive.ExperimentalMaterial3AdaptiveApi
import com.sona.android.app.navigation.NavMotionDirection
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SettingsSectionTest {
    @Test
    fun `stable routes resolve to their settings sections`() {
        assertEquals(SettingsSection.APPEARANCE, SettingsSection.fromRoute("appearance"))
        assertEquals(SettingsSection.RECOGNITION, SettingsSection.fromRoute("recognition"))
        assertEquals(SettingsSection.GENERAL_DIAGNOSTICS, SettingsSection.fromRoute("general-diagnostics"))
        assertEquals(SettingsSection.ABOUT, SettingsSection.fromRoute("about"))
    }

    @Test
    fun `missing and unknown routes do not select a section`() {
        assertNull(SettingsSection.fromRoute(null))
        assertNull(SettingsSection.fromRoute("unknown"))
    }

    @Test
    @OptIn(ExperimentalMaterial3AdaptiveApi::class)
    fun `recognition deep links initialize list and detail navigation history`() {
        val history = settingsDestinationHistory(SettingsSection.RECOGNITION)

        assertEquals(
            listOf(
                ListDetailPaneScaffoldRole.List,
                ListDetailPaneScaffoldRole.Detail,
            ),
            history.map { it.pane },
        )
        assertNull(history.first().contentKey)
        assertEquals(SettingsSection.RECOGNITION, history.last().contentKey)
    }

    @Test
    @OptIn(ExperimentalMaterial3AdaptiveApi::class)
    fun `about deep links initialize list and detail navigation history`() {
        val history = settingsDestinationHistory(SettingsSection.ABOUT)

        assertEquals(
            listOf(
                ListDetailPaneScaffoldRole.List,
                ListDetailPaneScaffoldRole.Detail,
            ),
            history.map { it.pane },
        )
        assertEquals(SettingsSection.ABOUT, history.last().contentKey)
    }

    @Test
    fun `single-pane detail section switches animate forward and backward only when detail pane is active`() {
        val activeForwardTransition = resolveSettingsDetailSectionTransition(
            isTwoPane = false,
            allowSinglePaneSectionTransition = true,
            direction = NavMotionDirection.FORWARD,
        )
        assertNotEquals(EnterTransition.None, activeForwardTransition.targetContentEnter)
        assertNotEquals(ExitTransition.None, activeForwardTransition.initialContentExit)
        assertEquals(1f, activeForwardTransition.targetContentZIndex)

        val activeBackwardTransition = resolveSettingsDetailSectionTransition(
            isTwoPane = false,
            allowSinglePaneSectionTransition = true,
            direction = NavMotionDirection.BACKWARD,
        )
        assertNotEquals(EnterTransition.None, activeBackwardTransition.targetContentEnter)
        assertNotEquals(ExitTransition.None, activeBackwardTransition.initialContentExit)
        assertEquals(-1f, activeBackwardTransition.targetContentZIndex)

        val inactiveSinglePaneTransition = resolveSettingsDetailSectionTransition(
            isTwoPane = false,
            allowSinglePaneSectionTransition = false,
        )
        assertEquals(EnterTransition.None, inactiveSinglePaneTransition.targetContentEnter)
        assertEquals(ExitTransition.None, inactiveSinglePaneTransition.initialContentExit)

        val twoPaneTransition = resolveSettingsDetailSectionTransition(
            isTwoPane = true,
            allowSinglePaneSectionTransition = false,
        )
        assertNotEquals(EnterTransition.None, twoPaneTransition.targetContentEnter)
        assertNotEquals(ExitTransition.None, twoPaneTransition.initialContentExit)
    }
}
