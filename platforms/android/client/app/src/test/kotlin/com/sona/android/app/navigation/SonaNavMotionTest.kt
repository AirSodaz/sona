package com.sona.android.app.navigation

import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.ui.graphics.TransformOrigin
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SonaNavMotionTest {

    @Test
    fun `root tab identification recognizes library and settings root`() {
        assertTrue(SonaNavMotion.isRootTab("library"))
        assertTrue(SonaNavMotion.isRootTab("settings"))
        assertTrue(SonaNavMotion.isRootTab("settings?section={section}", sectionArg = null))
        assertTrue(SonaNavMotion.isRootTab("settings?section={section}", sectionArg = ""))

        assertFalse(SonaNavMotion.isRootTab("home"))
        assertFalse(SonaNavMotion.isRootTab("settings?section=recognition"))
        assertFalse(SonaNavMotion.isRootTab("settings?section=data_recovery"))
        assertFalse(
            SonaNavMotion.isRootTab(
                "settings?section={section}",
                sectionArg = "recognition"
            )
        )
        assertFalse(SonaNavMotion.isRootTab("library/item-1"))
        assertFalse(SonaNavMotion.isRootTab(LIBRARY_DETAIL_ROUTE))
        assertFalse(SonaNavMotion.isRootTab(null))
    }

    @Test
    fun `root tab index returns correct sequential indices`() {
        assertEquals(0, SonaNavMotion.rootTabIndex("library"))
        assertEquals(1, SonaNavMotion.rootTabIndex("settings"))
        assertEquals(1, SonaNavMotion.rootTabIndex("settings?section={section}", sectionArg = null))

        assertEquals(-1, SonaNavMotion.rootTabIndex("home"))
        assertEquals(-1, SonaNavMotion.rootTabIndex("settings?section=recognition"))
        assertEquals(
            -1,
            SonaNavMotion.rootTabIndex("settings?section={section}", sectionArg = "recognition")
        )
        assertEquals(-1, SonaNavMotion.rootTabIndex("other"))
        assertEquals(-1, SonaNavMotion.rootTabIndex(null))
    }

    @Test
    fun `sub-page identification recognizes concrete library detail and settings sections`() {
        assertTrue(SonaNavMotion.isSubPage(LIBRARY_DETAIL_ROUTE))
        assertTrue(SonaNavMotion.isSubPage("library/history-abc"))
        assertTrue(SonaNavMotion.isSubPage("settings?section=recognition"))
        assertTrue(SonaNavMotion.isSubPage("settings?section=data_recovery"))
        assertTrue(
            SonaNavMotion.isSubPage(
                "settings?section={section}",
                sectionArg = "recognition"
            )
        )

        assertFalse(SonaNavMotion.isSubPage("library"))
        assertFalse(SonaNavMotion.isSubPage("settings"))
        assertFalse(SonaNavMotion.isSubPage("settings?section={section}", sectionArg = null))
        assertFalse(SonaNavMotion.isSubPage(null))
    }

    @Test
    fun `peer tab switches resolve directional horizontal sliding without jumping`() {
        assertEquals(
            NavMotionDirection.FORWARD,
            SonaNavMotion.resolveMotionDirection("library", "settings", isPop = false),
        )
        assertEquals(
            NavMotionDirection.BACKWARD,
            SonaNavMotion.resolveMotionDirection("settings", "library", isPop = false),
        )
        assertEquals(
            NavMotionDirection.BACKWARD,
            SonaNavMotion.resolveMotionDirection(
                "settings?section={section}",
                "library",
                initialSectionArg = null,
                isPop = true,
            ),
        )
    }

    @Test
    fun `drill-down to subpages and settings sections resolves forward slide`() {
        assertEquals(
            NavMotionDirection.FORWARD,
            SonaNavMotion.resolveMotionDirection("library", "library/history-1", isPop = false),
        )
        assertEquals(
            NavMotionDirection.FORWARD,
            SonaNavMotion.resolveMotionDirection("library", LIBRARY_DETAIL_ROUTE, isPop = false),
        )
        assertEquals(
            NavMotionDirection.FORWARD,
            SonaNavMotion.resolveMotionDirection(
                "library",
                "settings?section=recognition",
                isPop = false
            ),
        )
        assertEquals(
            NavMotionDirection.FORWARD,
            SonaNavMotion.resolveMotionDirection(
                "library",
                "settings?section={section}",
                targetSectionArg = "recognition",
                isPop = false,
            ),
        )
    }

    @Test
    fun `returning from subpages and between subpages resolves backward slide`() {
        assertEquals(
            NavMotionDirection.BACKWARD,
            SonaNavMotion.resolveMotionDirection("library/history-1", "library", isPop = true),
        )
        assertEquals(
            NavMotionDirection.BACKWARD,
            SonaNavMotion.resolveMotionDirection(LIBRARY_DETAIL_ROUTE, "library", isPop = true),
        )
        assertEquals(
            NavMotionDirection.BACKWARD,
            SonaNavMotion.resolveMotionDirection(
                "settings?section=recognition",
                "library",
                isPop = true
            ),
        )
        assertEquals(
            NavMotionDirection.BACKWARD,
            SonaNavMotion.resolveMotionDirection(
                "settings?section={section}",
                "library",
                initialSectionArg = "recognition",
                isPop = true,
            ),
        )
        // Subpage-to-subpage POP: must always be BACKWARD
        assertEquals(
            NavMotionDirection.BACKWARD,
            SonaNavMotion.resolveMotionDirection(
                "library/history-1",
                "settings?section={section}",
                targetSectionArg = "data_recovery",
                isPop = true,
            ),
        )
    }

    @Test
    fun `identical route resolves none`() {
        assertEquals(
            NavMotionDirection.NONE,
            SonaNavMotion.resolveMotionDirection("library", "library"),
        )
        assertEquals(
            NavMotionDirection.NONE,
            SonaNavMotion.resolveMotionDirection(
                "settings?section={section}",
                "settings?section={section}",
                initialSectionArg = "recognition",
                targetSectionArg = "recognition",
            ),
        )
    }

    @Test
    fun `peer tab transition detection matches root library and settings switches only`() {
        assertTrue(SonaNavMotion.isPeerTabTransition("library", "settings"))
        assertTrue(
            SonaNavMotion.isPeerTabTransition(
                "settings?section={section}",
                "library",
                initialSectionArg = null,
            ),
        )
        assertTrue(
            SonaNavMotion.isPeerTabTransition(
                "library",
                "settings?section={section}",
                targetSectionArg = "",
            ),
        )

        assertFalse(SonaNavMotion.isPeerTabTransition("library", "library"))
        assertFalse(SonaNavMotion.isPeerTabTransition("library", LIBRARY_DETAIL_ROUTE))
        assertFalse(
            SonaNavMotion.isPeerTabTransition(
                "settings?section={section}",
                "settings?section={section}",
                initialSectionArg = null,
                targetSectionArg = "recognition",
            ),
        )
        assertFalse(
            SonaNavMotion.isPeerTabTransition(
                "library",
                "settings?section={section}",
                targetSectionArg = "recognition",
            ),
        )
    }

    @Test
    fun `returning from settings subsection to settings root resolves none to avoid double transition`() {
        assertEquals(
            NavMotionDirection.NONE,
            SonaNavMotion.resolveMotionDirection(
                initialRoute = "settings?section={section}",
                targetRoute = "settings?section={section}",
                initialSectionArg = "recognition",
                targetSectionArg = null,
                isPop = false,
            ),
        )
        assertEquals(
            NavMotionDirection.NONE,
            SonaNavMotion.resolveMotionDirection(
                initialRoute = "settings?section={section}",
                targetRoute = "settings",
                initialSectionArg = "recognition",
                targetSectionArg = null,
                isPop = false,
            ),
        )
    }

    @Test
    fun `predictive back edge helpers align exit direction and transform origin`() {
        assertEquals(1f, SonaNavMotion.resolvePredictiveBackSign(0), 0.0001f)
        assertEquals(
            -1f,
            SonaNavMotion.resolvePredictiveBackSign(SonaNavMotion.SWIPE_EDGE_RIGHT),
            0.0001f
        )
        assertEquals(1f, SonaNavMotion.resolvePredictiveBackSign(2), 0.0001f)
        assertEquals(
            TransformOrigin(0.55f, 0.5f),
            SonaNavMotion.resolvePredictiveBackTransformOrigin(0),
        )
        assertEquals(
            TransformOrigin(0.45f, 0.5f),
            SonaNavMotion.resolvePredictiveBackTransformOrigin(SonaNavMotion.SWIPE_EDGE_RIGHT),
        )
        assertEquals(
            TransformOrigin(0.55f, 0.5f),
            SonaNavMotion.resolvePredictiveBackTransformOrigin(2),
        )
        assertEquals(56f, SonaNavMotion.computePredictiveBackShiftPx(1280f, 8f), 0.0001f)
        assertEquals(0f, SonaNavMotion.computePredictiveBackShiftPx(100f, 8f), 0.0001f)
    }

    @Test
    fun `effective settings section arg clears when single-pane list is active`() {
        assertEquals(
            null,
            SonaNavMotion.resolveEffectiveSettingsSectionArg(
                route = "settings?section={section}",
                rawSectionArg = "recognition",
                singlePaneListActive = true,
            ),
        )
        assertEquals(
            "recognition",
            SonaNavMotion.resolveEffectiveSettingsSectionArg(
                route = "settings?section={section}",
                rawSectionArg = "recognition",
                singlePaneListActive = false,
            ),
        )
        assertEquals(
            "recognition",
            SonaNavMotion.resolveEffectiveSettingsSectionArg(
                route = "library/{historyId}",
                rawSectionArg = "recognition",
                singlePaneListActive = true,
            ),
        )
    }

    @Test
    fun `peer tab transitions select vertical fade-through in rail mode, horizontal slide in dock mode, and none for idle`() {
        assertEquals(
            PeerTabTransitionStyle.NONE,
            resolvePeerTabTransitionStyle(NavMotionDirection.NONE, useRailNavigation = true),
        )
        assertEquals(
            PeerTabTransitionStyle.NONE,
            resolvePeerTabTransitionStyle(NavMotionDirection.NONE, useRailNavigation = false),
        )
        assertEquals(
            PeerTabTransitionStyle.VERTICAL_FADE_THROUGH,
            resolvePeerTabTransitionStyle(NavMotionDirection.FORWARD, useRailNavigation = true),
        )
        assertEquals(
            PeerTabTransitionStyle.VERTICAL_FADE_THROUGH,
            resolvePeerTabTransitionStyle(NavMotionDirection.BACKWARD, useRailNavigation = true),
        )
        assertEquals(
            PeerTabTransitionStyle.HORIZONTAL_SLIDE,
            resolvePeerTabTransitionStyle(NavMotionDirection.FORWARD, useRailNavigation = false),
        )
        assertEquals(
            PeerTabTransitionStyle.HORIZONTAL_SLIDE,
            resolvePeerTabTransitionStyle(NavMotionDirection.BACKWARD, useRailNavigation = false),
        )

        assertEquals(
            EnterTransition.None,
            peerTabEnterTransition(NavMotionDirection.NONE, useRailNavigation = true),
        )
        assertEquals(
            ExitTransition.None,
            peerTabExitTransition(NavMotionDirection.NONE, useRailNavigation = true),
        )
        assertTrue(
            peerTabEnterTransition(NavMotionDirection.FORWARD, useRailNavigation = true) !=
                    EnterTransition.None,
        )
        assertTrue(
            peerTabExitTransition(NavMotionDirection.BACKWARD, useRailNavigation = true) !=
                    ExitTransition.None,
        )
        assertTrue(
            peerTabEnterTransition(NavMotionDirection.FORWARD, useRailNavigation = false) !=
                    EnterTransition.None,
        )
        assertTrue(
            peerTabExitTransition(NavMotionDirection.BACKWARD, useRailNavigation = false) !=
                    ExitTransition.None,
        )
    }

    @Test
    fun `damped rubber band progress stays bounded and concave for dirty back feedback`() {
        assertEquals(0f, SonaNavMotion.dampedRubberBandProgress(0f), 0.0001f)
        assertEquals(0f, SonaNavMotion.dampedRubberBandProgress(-0.5f), 0.0001f)
        assertEquals(1f, SonaNavMotion.dampedRubberBandProgress(1f), 0.0001f)
        assertEquals(1f, SonaNavMotion.dampedRubberBandProgress(1.5f), 0.0001f)
        val mid = SonaNavMotion.dampedRubberBandProgress(0.5f)
        assertTrue(mid > 0.5f && mid < 1f)
    }

    @Test
    fun `predictive fade out alpha stays opaque early and fades to zero`() {
        assertEquals(1f, SonaNavMotion.evaluatePredictiveFadeOutAlpha(0f), 0.0001f)
        assertEquals(0f, SonaNavMotion.evaluatePredictiveFadeOutAlpha(1f), 0.0001f)
        val quarter = SonaNavMotion.evaluatePredictiveFadeOutAlpha(0.25f)
        val half = SonaNavMotion.evaluatePredictiveFadeOutAlpha(0.5f)
        val tail = SonaNavMotion.evaluatePredictiveFadeOutAlpha(0.9f)
        assertTrue(quarter > 0.98f)
        assertTrue(half > 0.95f)
        assertTrue(tail in 0.0f..0.85f)
    }

    @Test
    fun `sub-page enter alpha reaches opaque rapidly and scrub progress stays linear`() {
        assertEquals(0f, SonaNavMotion.evaluateSubPageEnterAlpha(0f), 0.0001f)
        assertEquals(1f, SonaNavMotion.evaluateSubPageEnterAlpha(0.35f), 0.0001f)
        assertEquals(1f, SonaNavMotion.evaluateSubPageEnterAlpha(1f), 0.0001f)
        assertEquals(0f, SonaNavMotion.predictiveBackScrubProgress(-0.2f), 0.0001f)
        assertEquals(0.45f, SonaNavMotion.predictiveBackScrubProgress(0.45f), 0.0001f)
        assertEquals(1f, SonaNavMotion.predictiveBackScrubProgress(1.4f), 0.0001f)
    }

    @Test
    fun `directional workspace pane and fade through transitions resolve non-empty transforms`() {
        val forward = sonaDirectionalPaneTransition(NavMotionDirection.FORWARD)
        val backward = sonaDirectionalPaneTransition(NavMotionDirection.BACKWARD)
        val none = sonaDirectionalPaneTransition(NavMotionDirection.NONE)
        val fadeThrough = sonaFadeThroughTransition()

        assertTrue(forward.targetContentEnter != EnterTransition.None)
        assertTrue(forward.initialContentExit != ExitTransition.None)
        assertTrue(backward.targetContentEnter != EnterTransition.None)
        assertTrue(backward.initialContentExit != ExitTransition.None)
        assertEquals(EnterTransition.None, none.targetContentEnter)
        assertEquals(ExitTransition.None, none.initialContentExit)
        assertTrue(fadeThrough.targetContentEnter != EnterTransition.None)
        assertTrue(fadeThrough.initialContentExit != ExitTransition.None)
    }

    @Test
    fun `settings detail section transitions resolve directional z-index for forward and backward`() {
        val forward = com.sona.android.app.feature.settings.resolveSettingsDetailSectionTransition(
            isTwoPane = false,
            allowSinglePaneSectionTransition = true,
            direction = NavMotionDirection.FORWARD,
        )
        val backward = com.sona.android.app.feature.settings.resolveSettingsDetailSectionTransition(
            isTwoPane = false,
            allowSinglePaneSectionTransition = true,
            direction = NavMotionDirection.BACKWARD,
        )
        assertEquals(1f, forward.targetContentZIndex, 0.0001f)
        assertEquals(-1f, backward.targetContentZIndex, 0.0001f)
    }

    @Test
    fun `forced peer tab direction resolves target root regardless of sub-route or pop flag`() {
        assertEquals(
            NavMotionDirection.FORWARD,
            resolveForcedPeerTabDirection(
                targetRoute = "settings",
                fallbackDirection = NavMotionDirection.NONE,
                isPop = false,
            ),
        )
        assertEquals(
            NavMotionDirection.FORWARD,
            resolveForcedPeerTabDirection(
                targetRoute = "settings?section=recognition",
                fallbackDirection = NavMotionDirection.BACKWARD,
                isPop = true,
            ),
        )
        assertEquals(
            NavMotionDirection.BACKWARD,
            resolveForcedPeerTabDirection(
                targetRoute = "library",
                fallbackDirection = NavMotionDirection.FORWARD,
                isPop = false,
            ),
        )
        assertEquals(
            NavMotionDirection.BACKWARD,
            resolveForcedPeerTabDirection(
                targetRoute = LIBRARY_DETAIL_ROUTE,
                fallbackDirection = NavMotionDirection.FORWARD,
                isPop = false,
            ),
        )
        assertEquals(
            NavMotionDirection.BACKWARD,
            resolveForcedPeerTabDirection(
                targetRoute = "unknown",
                fallbackDirection = NavMotionDirection.NONE,
                isPop = true,
            ),
        )
        assertEquals(
            NavMotionDirection.FORWARD,
            resolveForcedPeerTabDirection(
                targetRoute = "unknown",
                fallbackDirection = NavMotionDirection.NONE,
                isPop = false,
            ),
        )
    }

    @Test
    fun `peer tab layer states unplace hidden tab and prioritize active tab z-order`() {
        val librarySettled = resolvePeerTabLayerStates(
            activeTab = SonaDestination.LIBRARY,
            progress = 0f,
            isScrubbing = false,
        )
        assertTrue(librarySettled.library.placed)
        assertEquals(1f, librarySettled.library.zIndex, 0.0001f)
        assertFalse(librarySettled.library.pointerBlocked)
        assertFalse(librarySettled.library.hideFromAccessibility)
        assertFalse(librarySettled.settings.placed)
        assertEquals(0f, librarySettled.settings.zIndex, 0.0001f)
        assertTrue(librarySettled.settings.hideFromAccessibility)

        val settingsSettled = resolvePeerTabLayerStates(
            activeTab = SonaDestination.SETTINGS,
            progress = 1f,
            isScrubbing = false,
        )
        assertFalse(settingsSettled.library.placed)
        assertEquals(0f, settingsSettled.library.zIndex, 0.0001f)
        assertTrue(settingsSettled.library.hideFromAccessibility)
        assertTrue(settingsSettled.settings.placed)
        assertEquals(1f, settingsSettled.settings.zIndex, 0.0001f)
        assertFalse(settingsSettled.settings.pointerBlocked)
        assertFalse(settingsSettled.settings.hideFromAccessibility)

        val returningToLibraryMid = resolvePeerTabLayerStates(
            activeTab = SonaDestination.LIBRARY,
            progress = 0.5f,
            isScrubbing = false,
        )
        assertTrue(returningToLibraryMid.library.placed)
        assertTrue(returningToLibraryMid.settings.placed)
        assertEquals(1f, returningToLibraryMid.library.zIndex, 0.0001f)
        assertEquals(0f, returningToLibraryMid.settings.zIndex, 0.0001f)
        assertTrue(returningToLibraryMid.library.pointerBlocked)
        assertTrue(returningToLibraryMid.settings.pointerBlocked)

        val returningToLibraryTail = resolvePeerTabLayerStates(
            activeTab = SonaDestination.LIBRARY,
            progress = 0.03f,
            isScrubbing = false,
        )
        assertFalse(returningToLibraryTail.library.pointerBlocked)
        assertEquals(1f, returningToLibraryTail.library.zIndex, 0.0001f)

        val predictiveScrubFromSettings = resolvePeerTabLayerStates(
            activeTab = SonaDestination.SETTINGS,
            progress = 0.4f,
            isScrubbing = true,
        )
        assertTrue(predictiveScrubFromSettings.library.placed)
        assertTrue(predictiveScrubFromSettings.settings.placed)
        assertEquals(0f, predictiveScrubFromSettings.library.zIndex, 0.0001f)
        assertEquals(1f, predictiveScrubFromSettings.settings.zIndex, 0.0001f)
    }

    @Test
    fun `root destination action avoids peer-tab reversal when tapping settings from settings sub-route`() {
        assertEquals(
            RootDestinationAction.POP_SETTINGS_SUBPAGE_TO_SETTINGS_ROOT,
            resolveRootDestinationAction(
                destination = SonaDestination.SETTINGS,
                currentRoute = "settings?section={section}",
                isAtRootShell = false,
                isLibraryDetail = false,
                isEditorDirty = false,
                useRailNavigation = false,
                settingsSinglePaneListActive = false,
            ),
        )
        assertEquals(
            RootDestinationAction.NO_OP,
            resolveRootDestinationAction(
                destination = SonaDestination.SETTINGS,
                currentRoute = "settings?section={section}",
                isAtRootShell = false,
                isLibraryDetail = false,
                isEditorDirty = false,
                useRailNavigation = true,
                settingsSinglePaneListActive = false,
            ),
        )
        assertEquals(
            RootDestinationAction.NO_OP,
            resolveRootDestinationAction(
                destination = SonaDestination.SETTINGS,
                currentRoute = "settings?section={section}",
                isAtRootShell = false,
                isLibraryDetail = false,
                isEditorDirty = false,
                useRailNavigation = false,
                settingsSinglePaneListActive = true,
            ),
        )
        assertEquals(
            RootDestinationAction.POP_TO_ROOT_TAB_WITH_TRANSITION,
            resolveRootDestinationAction(
                destination = SonaDestination.LIBRARY,
                currentRoute = "settings?section={section}",
                isAtRootShell = false,
                isLibraryDetail = false,
                isEditorDirty = false,
                useRailNavigation = false,
                settingsSinglePaneListActive = false,
            ),
        )
        assertEquals(
            RootDestinationAction.GUARD_DIRTY_DETAIL,
            resolveRootDestinationAction(
                destination = SonaDestination.SETTINGS,
                currentRoute = LIBRARY_DETAIL_ROUTE,
                isAtRootShell = false,
                isLibraryDetail = true,
                isEditorDirty = true,
                useRailNavigation = true,
                settingsSinglePaneListActive = false,
            ),
        )
    }

    @Test
    fun `settings root predictive back stays enabled even when library has active selection`() {
        assertTrue(
            shouldEnableSettingsRootPredictiveBack(
                isAtRootShell = true,
                activeRootTab = SonaDestination.SETTINGS,
                settingsSinglePaneDetailActive = false,
            ),
        )
        assertFalse(
            shouldEnableSettingsRootPredictiveBack(
                isAtRootShell = true,
                activeRootTab = SonaDestination.SETTINGS,
                settingsSinglePaneDetailActive = true,
            ),
        )
        assertFalse(
            shouldEnableSettingsRootPredictiveBack(
                isAtRootShell = true,
                activeRootTab = SonaDestination.LIBRARY,
                settingsSinglePaneDetailActive = false,
            ),
        )
        assertFalse(
            shouldEnableSettingsRootPredictiveBack(
                isAtRootShell = false,
                activeRootTab = SonaDestination.SETTINGS,
                settingsSinglePaneDetailActive = false,
            ),
        )
    }

    @Test
    fun `rtl mode resolves directional pane, peer tab, and settings detail transitions`() {
        val rtlPane = sonaDirectionalPaneTransition(NavMotionDirection.FORWARD, isRtl = true)
        val ltrPane = sonaDirectionalPaneTransition(NavMotionDirection.FORWARD, isRtl = false)
        assertTrue(rtlPane.targetContentEnter != EnterTransition.None)
        assertTrue(rtlPane.targetContentEnter != ltrPane.targetContentEnter)
        assertTrue(rtlPane.initialContentExit != ltrPane.initialContentExit)

        val rtlPeerEnter = peerTabEnterTransition(NavMotionDirection.FORWARD, isRtl = true)
        val ltrPeerEnter = peerTabEnterTransition(NavMotionDirection.FORWARD, isRtl = false)
        val rtlPeerExit = peerTabExitTransition(NavMotionDirection.FORWARD, isRtl = true)
        val ltrPeerExit = peerTabExitTransition(NavMotionDirection.FORWARD, isRtl = false)
        assertTrue(rtlPeerEnter != ltrPeerEnter)
        assertTrue(rtlPeerExit != ltrPeerExit)

        val rtlSettingsForward = com.sona.android.app.feature.settings.resolveSettingsDetailSectionTransition(
            isTwoPane = false,
            allowSinglePaneSectionTransition = true,
            direction = NavMotionDirection.FORWARD,
            isRtl = true,
        )
        val ltrSettingsForward = com.sona.android.app.feature.settings.resolveSettingsDetailSectionTransition(
            isTwoPane = false,
            allowSinglePaneSectionTransition = true,
            direction = NavMotionDirection.FORWARD,
            isRtl = false,
        )
        assertEquals(1f, rtlSettingsForward.targetContentZIndex, 0.0001f)
        assertTrue(rtlSettingsForward.targetContentEnter != ltrSettingsForward.targetContentEnter)
        assertTrue(rtlSettingsForward.initialContentExit != ltrSettingsForward.initialContentExit)
    }
}
