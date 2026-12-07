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
    fun `stable routes and legacy aliases resolve to their settings sections`() {
        assertEquals(SettingsSection.APPEARANCE, SettingsSection.fromRoute("appearance"))
        assertEquals(SettingsSection.LOCAL_MODELS, SettingsSection.fromRoute("local-models"))
        assertEquals(SettingsSection.ONLINE_MODELS, SettingsSection.fromRoute("online-models"))
        assertEquals(SettingsSection.LLM, SettingsSection.fromRoute("llm"))
        assertEquals(SettingsSection.SYNC, SettingsSection.fromRoute("sync"))
        assertEquals(SettingsSection.STORAGE, SettingsSection.fromRoute("storage"))
        assertEquals(SettingsSection.NETWORK, SettingsSection.fromRoute("network"))
        assertEquals(SettingsSection.DIAGNOSTICS_LOGS, SettingsSection.fromRoute("diagnostics-logs"))
        assertEquals(SettingsSection.ABOUT, SettingsSection.fromRoute("about"))
        // Legacy route aliases kept for deep-link compatibility
        assertEquals(SettingsSection.ONLINE_MODELS, SettingsSection.fromRoute("recognition"))
        assertEquals(SettingsSection.DIAGNOSTICS_LOGS, SettingsSection.fromRoute("general-diagnostics"))
        assertEquals(SettingsSection.NETWORK, SettingsSection.fromRoute("updates-downloads"))
    }

    @Test
    fun `missing and unknown routes do not select a section`() {
        assertNull(SettingsSection.fromRoute(null))
        assertNull(SettingsSection.fromRoute("unknown"))
    }

    @Test
    @OptIn(ExperimentalMaterial3AdaptiveApi::class)
    fun `online models deep links initialize list and detail navigation history`() {
        val history = settingsDestinationHistory(SettingsSection.ONLINE_MODELS)

        assertEquals(
            listOf(
                ListDetailPaneScaffoldRole.List,
                ListDetailPaneScaffoldRole.Detail,
            ),
            history.map { it.pane },
        )
        assertNull(history.first().contentKey)
        assertEquals(SettingsSection.ONLINE_MODELS, history.last().contentKey)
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

    @Test
    fun `single-pane settings stack policy pushes, deduplicates, resets, and pops cleanly`() {
        val initial = SettingsSinglePaneStackPolicy.push(
            stack = emptyList(),
            target = SettingsSection.LOCAL_MODELS,
            resetStack = true,
        )
        assertEquals(listOf(SettingsSection.LOCAL_MODELS), initial)

        // Deduplicate consecutive identical pushes
        val deduped = SettingsSinglePaneStackPolicy.push(
            stack = initial,
            target = SettingsSection.LOCAL_MODELS,
            resetStack = false,
        )
        assertEquals(listOf(SettingsSection.LOCAL_MODELS), deduped)

        // Push 2-deep (e.g. LocalModels -> OnlineModels)
        val nested = SettingsSinglePaneStackPolicy.push(
            stack = deduped,
            target = SettingsSection.ONLINE_MODELS,
            resetStack = false,
        )
        assertEquals(
            listOf(SettingsSection.LOCAL_MODELS, SettingsSection.ONLINE_MODELS),
            nested,
        )

        // Reset replaces stack
        val reset = SettingsSinglePaneStackPolicy.push(
            stack = nested,
            target = SettingsSection.ABOUT,
            resetStack = true,
        )
        assertEquals(listOf(SettingsSection.ABOUT), reset)

        // Pop steps down cleanly
        assertEquals(
            listOf(SettingsSection.LOCAL_MODELS),
            SettingsSinglePaneStackPolicy.pop(nested),
        )
        assertEquals(emptyList<SettingsSection>(), SettingsSinglePaneStackPolicy.pop(initial))
        assertEquals(emptyList<SettingsSection>(), SettingsSinglePaneStackPolicy.pop(emptyList()))
    }
}
