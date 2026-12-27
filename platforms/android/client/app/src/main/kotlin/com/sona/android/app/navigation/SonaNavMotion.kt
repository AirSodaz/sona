package com.sona.android.app.navigation

import androidx.compose.animation.AnimatedContentTransitionScope
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.DurationBasedAnimationSpec
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.animateDp
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.shape.CornerSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MotionScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.GraphicsLayerScope
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import androidx.navigation.NavBackStackEntry
import kotlin.math.exp

internal enum class NavMotionDirection {
    FORWARD,
    BACKWARD,
    NONE,
}

internal enum class PeerTabTransitionStyle {
    NONE,
    HORIZONTAL_SLIDE,
    VERTICAL_FADE_THROUGH,
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
internal object SonaNavMotion {
    const val ENTER_OFFSET_FRACTION = 0.30f
    const val EXIT_OFFSET_FRACTION = 0.08f
    const val PREDICTIVE_BACK_SHIFT_FRACTION = 0.05f
    const val PREDICTIVE_BACK_EDGE_GAP_DP = 8f
    const val PEER_TAB_OFFSET_FRACTION = 0.28f
    const val PEER_TAB_VERTICAL_ENTER_FRACTION = 0.03f
    const val PEER_TAB_VERTICAL_EXIT_FRACTION = 0.02f
    const val DETAIL_TAB_OFFSET_FRACTION = 0.14f
    const val PREDICTIVE_BACK_EXIT_SCALE = 0.90f
    const val PREDICTIVE_BACK_UNDERLYING_SCALE = 0.96f
    const val PREDICTIVE_BACK_CORNER_RADIUS_DP = 24f
    const val PREDICTIVE_BACK_ELEVATION_DP = 10f
    const val PARENT_SCRIM_ALPHA = 0.14f
    const val PREDICTIVE_FADE_DURATION_MS = 320
    const val PREDICTIVE_FADE_DELAY_MS = 200
    const val PREDICTIVE_FADE_START_PROGRESS = 0.70f
    const val SUB_PAGE_ENTER_OPAQUE_PROGRESS = 0.35f
    const val RECORDING_PULSE_DURATION_MS = 680
    const val DIRTY_BACK_MAX_SCALE_LOSS = 0.025f
    const val DIRTY_BACK_MAX_SHIFT_DP = 14f
    const val DIRTY_BACK_MAX_DROP_DP = 8f

    /** Matches `androidx.activity.BackEventCompat.EDGE_RIGHT`. */
    const val SWIPE_EDGE_RIGHT = 1

    private val ROOT_TAB_ORDER = listOf(
        SonaDestination.LIBRARY.route,
        SonaDestination.SETTINGS.route,
    )

    private val PredictiveFadeEasing = CubicBezierEasing(0.90f, 0.0f, 1.0f, 1.0f)

    /**
     * Static expressive motion scheme matching [com.sona.android.app.ui.theme.SonaTheme] for
     * non-composable navigation transition lambdas where `MaterialTheme.motionScheme` is unavailable.
     */
    val expressiveMotionScheme: MotionScheme = MotionScheme.expressive()

    fun <T> spatialSpringSpec(): FiniteAnimationSpec<T> =
        expressiveMotionScheme.defaultSpatialSpec()

    fun <T> fastSpatialSpringSpec(): FiniteAnimationSpec<T> =
        expressiveMotionScheme.fastSpatialSpec()

    fun <T> slowSpatialSpringSpec(): FiniteAnimationSpec<T> =
        expressiveMotionScheme.slowSpatialSpec()

    fun <T> effectsSpringSpec(): FiniteAnimationSpec<T> =
        expressiveMotionScheme.defaultEffectsSpec()

    fun <T> fastEffectsSpringSpec(): FiniteAnimationSpec<T> =
        expressiveMotionScheme.fastEffectsSpec()

    fun boundsSpringSpec(): FiniteAnimationSpec<IntRect> =
        expressiveMotionScheme.defaultSpatialSpec()

    /**
     * Keeps the foreground card opaque through the initial predictive back drag so its rounded
     * corners and elevation remain legible, fading out smoothly during the second half.
     */
    fun predictivePopFadeOutSpec(): FiniteAnimationSpec<Float> = tween(
        durationMillis = PREDICTIVE_FADE_DURATION_MS - PREDICTIVE_FADE_DELAY_MS,
        delayMillis = PREDICTIVE_FADE_DELAY_MS,
        easing = PredictiveFadeEasing,
    )

    fun evaluatePredictiveFadeOutAlpha(progress: Float): Float {
        val clamped = progress.coerceIn(0f, 1f)
        if (clamped <= PREDICTIVE_FADE_START_PROGRESS) return 1f
        val tail = (clamped - PREDICTIVE_FADE_START_PROGRESS) / (1f - PREDICTIVE_FADE_START_PROGRESS)
        return (1f - tail * tail).coerceIn(0f, 1f)
    }

    fun evaluateSubPageEnterAlpha(progress: Float): Float =
        (progress.coerceIn(0f, 1f) / SUB_PAGE_ENTER_OPAQUE_PROGRESS).coerceIn(0f, 1f)

    fun predictiveBackScrubProgress(rawProgress: Float): Float =
        rawProgress.coerceIn(0f, 1f)

    fun predictiveBackCancelSpringSpec(): FiniteAnimationSpec<Float> = spring(
        dampingRatio = 0.85f,
        stiffness = 400f,
    )

    fun createMenuExpandSpringSpec(): FiniteAnimationSpec<Float> = spring(
        dampingRatio = 0.84f,
        stiffness = 420f,
        visibilityThreshold = 0.001f,
    )

    fun createMenuCollapseSpringSpec(): FiniteAnimationSpec<Float> = spring(
        dampingRatio = 0.92f,
        stiffness = 580f,
        visibilityThreshold = 0.001f,
    )

    fun recordSheetDragCancelSpringSpec(): FiniteAnimationSpec<Float> = spring(
        dampingRatio = 0.8f,
        stiffness = 380f,
    )

    fun recordSheetExitSpringSpec(): FiniteAnimationSpec<Float> = spring(
        dampingRatio = 0.95f,
        stiffness = 520f,
        visibilityThreshold = 0.001f,
    )

    fun pulseBreathTweenSpec(): DurationBasedAnimationSpec<Float> = tween(
        durationMillis = RECORDING_PULSE_DURATION_MS,
    )

    fun tactilePressSpringSpec(): FiniteAnimationSpec<Float> = spring(
        dampingRatio = 0.75f,
        stiffness = 400f,
    )

    fun <T> switchThumbSpringSpec(): FiniteAnimationSpec<T> =
        expressiveMotionScheme.fastSpatialSpec()

    fun dampedRubberBandProgress(rawProgress: Float, factor: Float = 2.2f): Float {
        val clamped = rawProgress.coerceIn(0f, 1f)
        if (clamped <= 0f) return 0f
        if (clamped >= 1f) return 1f
        val denom = 1f - exp(-factor)
        return if (denom > 0f) ((1f - exp(-clamped * factor)) / denom).coerceIn(0f, 1f) else clamped
    }

    fun isSettingsSubSection(route: String?, sectionArg: String? = null): Boolean {
        if (sectionArg != null && sectionArg.isNotBlank() && sectionArg != "{section}") {
            return true
        }
        if (route == null) return false
        if (!route.startsWith("settings?")) return false
        val sectionValue = route.substringAfter("section=", "").substringBefore('&')
        return sectionValue.isNotBlank() && sectionValue != "{section}"
    }

    fun isSubPage(route: String?, sectionArg: String? = null): Boolean {
        if (route == null) return false
        if (isSettingsSubSection(route, sectionArg)) return true
        return route == LIBRARY_DETAIL_ROUTE ||
                route.startsWith("library/")
    }

    fun isRootTab(route: String?, sectionArg: String? = null): Boolean {
        if (route == null) return false
        if (isSubPage(route, sectionArg)) return false
        val baseRoute = route.substringBefore('?').substringBefore('/')
        return ROOT_TAB_ORDER.contains(baseRoute)
    }

    fun isPeerTabTransition(
        initialRoute: String?,
        targetRoute: String?,
        initialSectionArg: String? = null,
        targetSectionArg: String? = null,
    ): Boolean {
        if (initialRoute == targetRoute && initialSectionArg == targetSectionArg) {
            return false
        }
        return isRootTab(initialRoute, initialSectionArg) &&
                isRootTab(targetRoute, targetSectionArg)
    }

    fun rootTabIndex(route: String?, sectionArg: String? = null): Int {
        if (!isRootTab(route, sectionArg)) return -1
        val baseRoute = route?.substringBefore('?')?.substringBefore('/')
        return ROOT_TAB_ORDER.indexOf(baseRoute)
    }

    fun resolvePredictiveBackSign(swipeEdge: Int): Float =
        if (swipeEdge == SWIPE_EDGE_RIGHT) -1f else 1f

    fun resolvePredictiveBackTransformOrigin(swipeEdge: Int): TransformOrigin =
        if (swipeEdge == SWIPE_EDGE_RIGHT) {
            TransformOrigin(0.45f, 0.5f)
        } else {
            TransformOrigin(0.55f, 0.5f)
        }

    /**
     * Computes the official Android predictive back horizontal shift: `(width / 20) - 8dp`,
     * leaving an 8dp gap on the edge opposite the swipe while scaling to 90%.
     */
    fun computePredictiveBackShiftPx(widthPx: Float, edgeGapPx: Float): Float =
        (widthPx * PREDICTIVE_BACK_SHIFT_FRACTION - edgeGapPx).coerceAtLeast(0f)

    fun resolveEffectiveSettingsSectionArg(
        route: String?,
        rawSectionArg: String?,
        singlePaneListActive: Boolean,
    ): String? =
        if (SonaDestination.SETTINGS.matches(route) && singlePaneListActive) {
            null
        } else {
            rawSectionArg
        }

    fun resolveMotionDirection(
        initialRoute: String?,
        targetRoute: String?,
        initialSectionArg: String? = null,
        targetSectionArg: String? = null,
        isPop: Boolean = false,
    ): NavMotionDirection {
        if (initialRoute == targetRoute && initialSectionArg == targetSectionArg) {
            return NavMotionDirection.NONE
        }

        // Syncing NavHost route when SettingsScreen internal scaffold returns to settings list
        if (
            !isPop &&
            isSettingsSubSection(initialRoute, initialSectionArg) &&
            isRootTab(targetRoute, targetSectionArg) &&
            targetRoute?.substringBefore('?') == SonaDestination.SETTINGS.route
        ) {
            return NavMotionDirection.NONE
        }

        // On any pop (back navigation), content moves BACKWARD (screen exits toward edge)
        if (isPop) {
            val initialIsRoot = isRootTab(initialRoute, initialSectionArg)
            val targetIsRoot = isRootTab(targetRoute, targetSectionArg)
            return if (initialIsRoot && targetIsRoot) {
                val fromIdx = rootTabIndex(initialRoute, initialSectionArg)
                val toIdx = rootTabIndex(targetRoute, targetSectionArg)
                if (fromIdx >= 0 && toIdx >= 0) {
                    if (toIdx > fromIdx) NavMotionDirection.FORWARD else NavMotionDirection.BACKWARD
                } else {
                    NavMotionDirection.BACKWARD
                }
            } else {
                NavMotionDirection.BACKWARD
            }
        }

        val initialIsSub = isSubPage(initialRoute, initialSectionArg)
        val targetIsSub = isSubPage(targetRoute, targetSectionArg)
        val initialIsRoot = isRootTab(initialRoute, initialSectionArg)
        val targetIsRoot = isRootTab(targetRoute, targetSectionArg)

        return when {
            targetIsSub -> NavMotionDirection.FORWARD
            initialIsRoot && targetIsRoot -> {
                val fromIdx = rootTabIndex(initialRoute, initialSectionArg)
                val toIdx = rootTabIndex(targetRoute, targetSectionArg)
                if (fromIdx >= 0 && toIdx >= 0) {
                    if (toIdx > fromIdx) NavMotionDirection.FORWARD else NavMotionDirection.BACKWARD
                } else {
                    NavMotionDirection.FORWARD
                }
            }

            initialIsSub && targetIsRoot -> NavMotionDirection.BACKWARD
            else -> NavMotionDirection.FORWARD
        }
    }
}

internal fun AnimatedContentTransitionScope<NavBackStackEntry>.resolveMotionDirection(
    isPop: Boolean,
    sectionArgResolver: (NavBackStackEntry) -> String? = {
        it.arguments?.getString(SETTINGS_SECTION_ARGUMENT)
    },
): NavMotionDirection {
    val initialRoute = initialState.destination.route
    val targetRoute = targetState.destination.route
    val initialSection = sectionArgResolver(initialState)
    val targetSection = sectionArgResolver(targetState)
    return SonaNavMotion.resolveMotionDirection(
        initialRoute = initialRoute,
        targetRoute = targetRoute,
        initialSectionArg = initialSection,
        targetSectionArg = targetSection,
        isPop = isPop,
    )
}

internal fun AnimatedContentTransitionScope<NavBackStackEntry>.isPeerTabTransition(
    sectionArgResolver: (NavBackStackEntry) -> String? = {
        it.arguments?.getString(SETTINGS_SECTION_ARGUMENT)
    },
): Boolean {
    val initialRoute = initialState.destination.route
    val targetRoute = targetState.destination.route
    val initialSection = sectionArgResolver(initialState)
    val targetSection = sectionArgResolver(targetState)
    return SonaNavMotion.isPeerTabTransition(
        initialRoute = initialRoute,
        targetRoute = targetRoute,
        initialSectionArg = initialSection,
        targetSectionArg = targetSection,
    )
}

/**
 * MD3 Expressive forward enter for sub-pages: crisp lateral card slide with fast opaque ramp.
 */
internal fun sonaSubPageEnterFromRight(isRtl: Boolean = false): EnterTransition =
    slideInHorizontally(
        initialOffsetX = { fullWidth ->
            val rtlSign = if (isRtl) -1 else 1
            (fullWidth * SonaNavMotion.ENTER_OFFSET_FRACTION * rtlSign).toInt()
        },
        animationSpec = SonaNavMotion.spatialSpringSpec(),
    ) + fadeIn(
        animationSpec = SonaNavMotion.fastEffectsSpringSpec(),
    )

/**
 * MD3 Expressive pop enter for underlying parent pages: opaque parallax & subtle scale recovery.
 */
internal fun sonaSubPageEnterFromLeft(
    offsetFraction: Float = -SonaNavMotion.EXIT_OFFSET_FRACTION,
): EnterTransition =
    slideInHorizontally(
        initialOffsetX = { fullWidth -> (fullWidth * offsetFraction).toInt() },
        animationSpec = SonaNavMotion.spatialSpringSpec(),
    ) + scaleIn(
        initialScale = SonaNavMotion.PREDICTIVE_BACK_UNDERLYING_SCALE,
        animationSpec = SonaNavMotion.spatialSpringSpec(),
    )

/**
 * MD3 Expressive forward exit for underlying parent pages: opaque recession with subtle scale.
 */
internal fun sonaSubPageExitToLeft(isRtl: Boolean = false): ExitTransition =
    slideOutHorizontally(
        targetOffsetX = { fullWidth ->
            val rtlSign = if (isRtl) -1 else 1
            -(fullWidth * SonaNavMotion.EXIT_OFFSET_FRACTION * rtlSign).toInt()
        },
        animationSpec = SonaNavMotion.spatialSpringSpec(),
    ) + scaleOut(
        targetScale = SonaNavMotion.PREDICTIVE_BACK_UNDERLYING_SCALE,
        animationSpec = SonaNavMotion.spatialSpringSpec(),
    )

/**
 * MD3 Expressive scaling rounded-card exit for sub-pages & predictive back gestures.
 */
internal fun sonaSubPageExitToRight(
    directionSign: Float = 1f,
    offsetFraction: Float = SonaNavMotion.ENTER_OFFSET_FRACTION,
    transformOrigin: TransformOrigin = TransformOrigin(0.55f, 0.5f),
    fadeSpec: FiniteAnimationSpec<Float> = SonaNavMotion.predictivePopFadeOutSpec(),
): ExitTransition =
    slideOutHorizontally(
        targetOffsetX = { fullWidth ->
            (fullWidth * offsetFraction * directionSign).toInt()
        },
        animationSpec = SonaNavMotion.spatialSpringSpec(),
    ) + scaleOut(
        targetScale = SonaNavMotion.PREDICTIVE_BACK_EXIT_SCALE,
        transformOrigin = transformOrigin,
        animationSpec = SonaNavMotion.spatialSpringSpec(),
    ) + fadeOut(
        animationSpec = fadeSpec,
    )

/**
 * Lightweight M3 Expressive FadeThrough for Two-Pane detail section switching.
 */
internal fun sonaTwoPaneSectionTransition(): ContentTransform =
    (
            fadeIn(animationSpec = SonaNavMotion.effectsSpringSpec()) +
                    slideInVertically(
                        initialOffsetY = { fullHeight ->
                            (fullHeight * SonaNavMotion.PEER_TAB_VERTICAL_ENTER_FRACTION).toInt()
                        },
                        animationSpec = SonaNavMotion.spatialSpringSpec(),
                    )
            ) togetherWith fadeOut(animationSpec = SonaNavMotion.fastEffectsSpringSpec())

/**
 * Directional Shared Axis X for intra-screen workspace tabs (e.g. Transcript <-> AI Summary).
 */
internal fun sonaDirectionalPaneTransition(
    direction: NavMotionDirection,
    isRtl: Boolean = false,
): ContentTransform {
    val rtlSign = if (isRtl) -1 else 1
    return when (direction) {
        NavMotionDirection.FORWARD -> (
                slideInHorizontally(
                    initialOffsetX = { fullWidth ->
                        (fullWidth * SonaNavMotion.DETAIL_TAB_OFFSET_FRACTION * rtlSign).toInt()
                    },
                    animationSpec = SonaNavMotion.fastSpatialSpringSpec(),
                ) + fadeIn(animationSpec = SonaNavMotion.effectsSpringSpec())
                ) togetherWith (
                slideOutHorizontally(
                    targetOffsetX = { fullWidth ->
                        -(fullWidth * SonaNavMotion.DETAIL_TAB_OFFSET_FRACTION * rtlSign).toInt()
                    },
                    animationSpec = SonaNavMotion.fastSpatialSpringSpec(),
                ) + fadeOut(animationSpec = SonaNavMotion.fastEffectsSpringSpec())
                )

        NavMotionDirection.BACKWARD -> (
                slideInHorizontally(
                    initialOffsetX = { fullWidth ->
                        -(fullWidth * SonaNavMotion.DETAIL_TAB_OFFSET_FRACTION * rtlSign).toInt()
                    },
                    animationSpec = SonaNavMotion.fastSpatialSpringSpec(),
                ) + fadeIn(animationSpec = SonaNavMotion.effectsSpringSpec())
                ) togetherWith (
                slideOutHorizontally(
                    targetOffsetX = { fullWidth ->
                        (fullWidth * SonaNavMotion.DETAIL_TAB_OFFSET_FRACTION * rtlSign).toInt()
                    },
                    animationSpec = SonaNavMotion.fastSpatialSpringSpec(),
                ) + fadeOut(animationSpec = SonaNavMotion.fastEffectsSpringSpec())
                )

        NavMotionDirection.NONE -> EnterTransition.None togetherWith ExitTransition.None
    }
}

/**
 * M3 Expressive FadeThrough for intra-pane lifecycle state transitions (e.g. Sync setup <-> locked <-> connected).
 */
internal fun sonaFadeThroughTransition(): ContentTransform =
    (
            fadeIn(animationSpec = SonaNavMotion.effectsSpringSpec()) +
                    scaleIn(
                        initialScale = 0.96f,
                        animationSpec = SonaNavMotion.fastSpatialSpringSpec(),
                    )
            ) togetherWith fadeOut(animationSpec = SonaNavMotion.fastEffectsSpringSpec())

internal fun resolvePeerTabTransitionStyle(
    direction: NavMotionDirection,
    useRailNavigation: Boolean = false,
): PeerTabTransitionStyle = when (direction) {
    NavMotionDirection.NONE -> PeerTabTransitionStyle.NONE
    NavMotionDirection.FORWARD,
    NavMotionDirection.BACKWARD,
        -> if (useRailNavigation) {
        PeerTabTransitionStyle.VERTICAL_FADE_THROUGH
    } else {
        PeerTabTransitionStyle.HORIZONTAL_SLIDE
    }
}

internal fun peerTabEnterTransition(
    direction: NavMotionDirection,
    useRailNavigation: Boolean = false,
    isRtl: Boolean = false,
): EnterTransition = when (resolvePeerTabTransitionStyle(direction, useRailNavigation)) {
    PeerTabTransitionStyle.NONE -> EnterTransition.None
    PeerTabTransitionStyle.VERTICAL_FADE_THROUGH -> fadeIn(
        animationSpec = SonaNavMotion.effectsSpringSpec(),
    ) + slideInVertically(
        initialOffsetY = { fullHeight ->
            (fullHeight * SonaNavMotion.PEER_TAB_VERTICAL_ENTER_FRACTION).toInt()
        },
        animationSpec = SonaNavMotion.fastSpatialSpringSpec(),
    )

    PeerTabTransitionStyle.HORIZONTAL_SLIDE -> {
        val rtlSign = if (isRtl) -1 else 1
        val sign = (if (direction == NavMotionDirection.FORWARD) 1 else -1) * rtlSign
        slideInHorizontally(
            initialOffsetX = { fullWidth ->
                (fullWidth * SonaNavMotion.PEER_TAB_OFFSET_FRACTION * sign).toInt()
            },
            animationSpec = SonaNavMotion.fastSpatialSpringSpec(),
        ) + fadeIn(
            animationSpec = SonaNavMotion.effectsSpringSpec(),
        )
    }
}

internal fun peerTabExitTransition(
    direction: NavMotionDirection,
    useRailNavigation: Boolean = false,
    isRtl: Boolean = false,
): ExitTransition = when (resolvePeerTabTransitionStyle(direction, useRailNavigation)) {
    PeerTabTransitionStyle.NONE -> ExitTransition.None
    PeerTabTransitionStyle.VERTICAL_FADE_THROUGH -> fadeOut(
        animationSpec = SonaNavMotion.effectsSpringSpec(),
    ) + slideOutVertically(
        targetOffsetY = { fullHeight ->
            -(fullHeight * SonaNavMotion.PEER_TAB_VERTICAL_EXIT_FRACTION).toInt()
        },
        animationSpec = SonaNavMotion.fastSpatialSpringSpec(),
    )

    PeerTabTransitionStyle.HORIZONTAL_SLIDE -> {
        val rtlSign = if (isRtl) -1 else 1
        val sign = (if (direction == NavMotionDirection.FORWARD) -1 else 1) * rtlSign
        slideOutHorizontally(
            targetOffsetX = { fullWidth ->
                (fullWidth * SonaNavMotion.PEER_TAB_OFFSET_FRACTION * sign).toInt()
            },
            animationSpec = SonaNavMotion.fastSpatialSpringSpec(),
        ) + fadeOut(
            animationSpec = SonaNavMotion.effectsSpringSpec(),
        )
    }
}

internal fun AnimatedContentTransitionScope<NavBackStackEntry>.sonaEnterTransition(
    useRailNavigation: Boolean = false,
    forcePeerTab: Boolean = false,
    isRtl: Boolean = false,
    sectionArgResolver: (NavBackStackEntry) -> String? = {
        it.arguments?.getString(SETTINGS_SECTION_ARGUMENT)
    },
): EnterTransition {
    if (forcePeerTab || isPeerTabTransition(sectionArgResolver = sectionArgResolver)) {
        val peerDirection = resolveForcedPeerTabDirection(
            targetRoute = targetState.destination.route,
            fallbackDirection = resolveMotionDirection(isPop = false, sectionArgResolver = sectionArgResolver),
            isPop = false,
        )
        return peerTabEnterTransition(peerDirection, useRailNavigation = useRailNavigation, isRtl = isRtl)
    }
    val enterLeftOffset = if (isRtl) SonaNavMotion.EXIT_OFFSET_FRACTION else -SonaNavMotion.EXIT_OFFSET_FRACTION
    return when (resolveMotionDirection(isPop = false, sectionArgResolver = sectionArgResolver)) {
        NavMotionDirection.FORWARD -> sonaSubPageEnterFromRight(isRtl = isRtl)
        NavMotionDirection.BACKWARD -> sonaSubPageEnterFromLeft(offsetFraction = enterLeftOffset)
        NavMotionDirection.NONE -> EnterTransition.None
    }
}

internal fun AnimatedContentTransitionScope<NavBackStackEntry>.sonaExitTransition(
    useRailNavigation: Boolean = false,
    forcePeerTab: Boolean = false,
    isRtl: Boolean = false,
    sectionArgResolver: (NavBackStackEntry) -> String? = {
        it.arguments?.getString(SETTINGS_SECTION_ARGUMENT)
    },
): ExitTransition {
    if (forcePeerTab || isPeerTabTransition(sectionArgResolver = sectionArgResolver)) {
        val peerDirection = resolveForcedPeerTabDirection(
            targetRoute = targetState.destination.route,
            fallbackDirection = resolveMotionDirection(isPop = false, sectionArgResolver = sectionArgResolver),
            isPop = false,
        )
        return peerTabExitTransition(peerDirection, useRailNavigation = useRailNavigation, isRtl = isRtl)
    }
    val exitRightSign = if (isRtl) -1f else 1f
    val exitOrigin = TransformOrigin(if (isRtl) 0.45f else 0.55f, 0.5f)
    return when (resolveMotionDirection(isPop = false, sectionArgResolver = sectionArgResolver)) {
        NavMotionDirection.FORWARD -> sonaSubPageExitToLeft(isRtl = isRtl)
        NavMotionDirection.BACKWARD -> sonaSubPageExitToRight(
            directionSign = exitRightSign,
            transformOrigin = exitOrigin,
        )
        NavMotionDirection.NONE -> ExitTransition.None
    }
}

internal fun AnimatedContentTransitionScope<NavBackStackEntry>.sonaPopEnterTransition(
    useRailNavigation: Boolean = false,
    forcePeerTab: Boolean = false,
    isRtl: Boolean = false,
    sectionArgResolver: (NavBackStackEntry) -> String? = {
        it.arguments?.getString(SETTINGS_SECTION_ARGUMENT)
    },
): EnterTransition {
    if (forcePeerTab || isPeerTabTransition(sectionArgResolver = sectionArgResolver)) {
        val peerDirection = resolveForcedPeerTabDirection(
            targetRoute = targetState.destination.route,
            fallbackDirection = resolveMotionDirection(isPop = true, sectionArgResolver = sectionArgResolver),
            isPop = true,
        )
        return peerTabEnterTransition(peerDirection, useRailNavigation = useRailNavigation, isRtl = isRtl)
    }
    val enterLeftOffset = if (isRtl) SonaNavMotion.EXIT_OFFSET_FRACTION else -SonaNavMotion.EXIT_OFFSET_FRACTION
    return when (resolveMotionDirection(isPop = true, sectionArgResolver = sectionArgResolver)) {
        NavMotionDirection.BACKWARD,
        NavMotionDirection.FORWARD,
            -> sonaSubPageEnterFromLeft(offsetFraction = enterLeftOffset)

        NavMotionDirection.NONE -> EnterTransition.None
    }
}

internal fun AnimatedContentTransitionScope<NavBackStackEntry>.sonaPopExitTransition(
    useRailNavigation: Boolean = false,
    forcePeerTab: Boolean = false,
    isRtl: Boolean = false,
    sectionArgResolver: (NavBackStackEntry) -> String? = {
        it.arguments?.getString(SETTINGS_SECTION_ARGUMENT)
    },
): ExitTransition {
    if (forcePeerTab || isPeerTabTransition(sectionArgResolver = sectionArgResolver)) {
        val peerDirection = resolveForcedPeerTabDirection(
            targetRoute = targetState.destination.route,
            fallbackDirection = resolveMotionDirection(isPop = true, sectionArgResolver = sectionArgResolver),
            isPop = true,
        )
        return peerTabExitTransition(peerDirection, useRailNavigation = useRailNavigation, isRtl = isRtl)
    }
    val exitRightSign = if (isRtl) -1f else 1f
    val exitOrigin = TransformOrigin(if (isRtl) 0.45f else 0.55f, 0.5f)
    return when (resolveMotionDirection(isPop = true, sectionArgResolver = sectionArgResolver)) {
        NavMotionDirection.BACKWARD,
        NavMotionDirection.FORWARD,
            -> sonaSubPageExitToRight(
            directionSign = exitRightSign,
            transformOrigin = exitOrigin,
        )

        NavMotionDirection.NONE -> ExitTransition.None
    }
}

internal fun resolveForcedPeerTabDirection(
    targetRoute: String?,
    fallbackDirection: NavMotionDirection,
    isPop: Boolean,
): NavMotionDirection = when {
    SonaDestination.SETTINGS.matches(targetRoute) -> NavMotionDirection.FORWARD
    SonaDestination.LIBRARY.matches(targetRoute) -> NavMotionDirection.BACKWARD
    fallbackDirection != NavMotionDirection.NONE -> fallbackDirection
    isPop -> NavMotionDirection.BACKWARD
    else -> NavMotionDirection.FORWARD
}

internal fun AnimatedContentTransitionScope<NavBackStackEntry>.sonaPredictivePopEnterTransition(
    swipeEdge: Int,
    useRailNavigation: Boolean = false,
    sectionArgResolver: (NavBackStackEntry) -> String? = {
        it.arguments?.getString(SETTINGS_SECTION_ARGUMENT)
    },
): EnterTransition {
    val direction = resolveMotionDirection(isPop = true, sectionArgResolver = sectionArgResolver)
    if (isPeerTabTransition(sectionArgResolver = sectionArgResolver)) {
        return peerTabEnterTransition(direction, useRailNavigation = useRailNavigation)
    }
    val sign = SonaNavMotion.resolvePredictiveBackSign(swipeEdge)
    return when (direction) {
        NavMotionDirection.BACKWARD,
        NavMotionDirection.FORWARD,
            -> sonaSubPageEnterFromLeft(
            offsetFraction = -SonaNavMotion.EXIT_OFFSET_FRACTION * sign,
        )

        NavMotionDirection.NONE -> EnterTransition.None
    }
}

internal fun AnimatedContentTransitionScope<NavBackStackEntry>.sonaPredictivePopExitTransition(
    swipeEdge: Int,
    useRailNavigation: Boolean = false,
    sectionArgResolver: (NavBackStackEntry) -> String? = {
        it.arguments?.getString(SETTINGS_SECTION_ARGUMENT)
    },
): ExitTransition {
    val direction = resolveMotionDirection(isPop = true, sectionArgResolver = sectionArgResolver)
    if (isPeerTabTransition(sectionArgResolver = sectionArgResolver)) {
        return peerTabExitTransition(direction, useRailNavigation = useRailNavigation)
    }
    val sign = SonaNavMotion.resolvePredictiveBackSign(swipeEdge)
    val origin = SonaNavMotion.resolvePredictiveBackTransformOrigin(swipeEdge)
    return when (direction) {
        NavMotionDirection.BACKWARD,
        NavMotionDirection.FORWARD,
            -> sonaSubPageExitToRight(
            directionSign = sign,
            offsetFraction = SonaNavMotion.PREDICTIVE_BACK_SHIFT_FRACTION,
            transformOrigin = origin,
            fadeSpec = SonaNavMotion.predictivePopFadeOutSpec(),
        )

        NavMotionDirection.NONE -> ExitTransition.None
    }
}

@Composable
internal fun rememberDynamicRoundedCornerShape(
    key: Any? = Unit,
    cornerPx: Density.() -> Float,
): RoundedCornerShape {
    val currentCornerPx by rememberUpdatedState(cornerPx)
    return remember(key) {
        RoundedCornerShape(
            object : CornerSize {
                override fun toPx(shapeSize: Size, density: Density): Float =
                    density.currentCornerPx().coerceAtLeast(0f)
            },
        )
    }
}

@Composable
internal fun Modifier.predictiveBackCardLayer(
    progressProvider: () -> Float,
    swipeEdgeProvider: () -> Int,
    maxScaleLoss: Float = 0.08f,
    maxShiftX: Dp = 32.dp,
    maxDropY: Dp = 20.dp,
    maxCornerRadius: Dp = SonaNavMotion.PREDICTIVE_BACK_CORNER_RADIUS_DP.dp,
    maxElevation: Dp = SonaNavMotion.PREDICTIVE_BACK_ELEVATION_DP.dp,
): Modifier {
    val density = LocalDensity.current
    val maxCornerPx = with(density) { maxCornerRadius.toPx() }
    val maxShiftPx = with(density) { maxShiftX.toPx() }
    val maxDropPx = with(density) { maxDropY.toPx() }
    val maxElevationPx = with(density) { maxElevation.toPx() }
    val currentProgressProvider by rememberUpdatedState(progressProvider)
    val currentSwipeEdgeProvider by rememberUpdatedState(swipeEdgeProvider)
    val cornerShape = rememberDynamicRoundedCornerShape(maxCornerRadius) {
        currentProgressProvider().coerceIn(0f, 1f) * maxCornerRadius.toPx()
    }
    return graphicsLayer {
        val p = currentProgressProvider().coerceIn(0f, 1f)
        if (p > 0.005f) {
            val scale = 1f - (p * maxScaleLoss)
            val edgeSign = SonaNavMotion.resolvePredictiveBackSign(currentSwipeEdgeProvider())
            scaleX = scale
            scaleY = scale
            translationX = p * maxShiftPx * edgeSign
            translationY = p * maxDropPx
            if (maxCornerPx > 0f) {
                shape = cornerShape
                clip = true
                shadowElevation = maxElevationPx * p
            }
        }
    }
}

/**
 * Applies rounded-corner clipping and smoothly interpolated elevation shadow to foreground sub-pages
 * during enter, exit, and predictive back gestures while keeping a stable composition tree and
 * reading animated state solely inside `graphicsLayer` (draw phase, zero per-frame recomposition).
 */
@Composable
internal fun SonaSubPageTransitionContainer(
    scope: AnimatedVisibilityScope,
    enabled: Boolean = true,
    enableOnEnter: Boolean = true,
    content: @Composable () -> Unit,
) {
    val cornerRadiusState = scope.transition.animateDp(
        transitionSpec = { SonaNavMotion.spatialSpringSpec() },
        label = "subPageCornerRadius",
    ) { state ->
        val shouldRound = when (state) {
            EnterExitState.PreEnter -> enabled && enableOnEnter
            EnterExitState.Visible -> false
            EnterExitState.PostExit -> enabled
        }
        if (shouldRound) {
            SonaNavMotion.PREDICTIVE_BACK_CORNER_RADIUS_DP.dp
        } else {
            0.dp
        }
    }
    val density = LocalDensity.current
    val maxCornerPx = with(density) { SonaNavMotion.PREDICTIVE_BACK_CORNER_RADIUS_DP.dp.toPx() }
    val elevationPx = with(density) { SonaNavMotion.PREDICTIVE_BACK_ELEVATION_DP.dp.toPx() }
    val cornerShape = rememberDynamicRoundedCornerShape(cornerRadiusState) {
        cornerRadiusState.value.toPx()
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .graphicsLayer {
                if (enabled) {
                    val cornerPx = cornerRadiusState.value.toPx().coerceAtLeast(0f)
                    if (cornerPx > 0.5f) {
                        val progress = if (maxCornerPx > 0f) {
                            (cornerPx / maxCornerPx).coerceIn(0f, 1f)
                        } else {
                            0f
                        }
                        shape = cornerShape
                        clip = true
                        shadowElevation = elevationPx * progress
                    }
                }
            },
    ) {
        content()
    }
}

/**
 * Applies interactive Shared Axis X + rounded card + elevation scrubbing for foreground sub-pages
 * driven directly by a `0f..1f` predictive back progress (matching `sonaPredictivePopExitTransition`).
 */
@Composable
internal fun Modifier.sonaSubPageInteractiveExitLayer(
    progressProvider: () -> Float,
    swipeEdgeProvider: () -> Int,
): Modifier {
    val density = LocalDensity.current
    val maxCornerRadius = SonaNavMotion.PREDICTIVE_BACK_CORNER_RADIUS_DP.dp
    val maxCornerPx = with(density) { maxCornerRadius.toPx() }
    val maxElevationPx = with(density) { SonaNavMotion.PREDICTIVE_BACK_ELEVATION_DP.dp.toPx() }
    val currentProgressProvider by rememberUpdatedState(progressProvider)
    val currentSwipeEdgeProvider by rememberUpdatedState(swipeEdgeProvider)
    val cornerShape = rememberDynamicRoundedCornerShape(maxCornerRadius) {
        currentProgressProvider().coerceIn(0f, 1f) * maxCornerRadius.toPx()
    }
    return graphicsLayer {
        val p = currentProgressProvider().coerceIn(0f, 1f)
        if (p > 0.002f) {
            val swipeEdge = currentSwipeEdgeProvider()
            val sign = SonaNavMotion.resolvePredictiveBackSign(swipeEdge)
            val scale = lerp(1f, SonaNavMotion.PREDICTIVE_BACK_EXIT_SCALE, p)
            scaleX = scale
            scaleY = scale
            transformOrigin = SonaNavMotion.resolvePredictiveBackTransformOrigin(swipeEdge)
            translationX = size.width * SonaNavMotion.ENTER_OFFSET_FRACTION * sign * p
            alpha = SonaNavMotion.evaluatePredictiveFadeOutAlpha(p)
            if (maxCornerPx > 0f) {
                shape = cornerShape
                clip = true
                shadowElevation = maxElevationPx * p
            }
        }
    }
}

/**
 * Applies underlying depth parallax, scale recovery, and scrim dimming for parent pages revealed
 * underneath an interactively scrubbed sub-page (`progress = 0f` when hidden, `1f` when fully revealed).
 */
@Composable
internal fun Modifier.sonaParentInteractiveDepthLayer(
    revealProgressProvider: () -> Float,
    swipeEdgeProvider: () -> Int,
): Modifier {
    val currentRevealProvider by rememberUpdatedState(revealProgressProvider)
    val currentSwipeEdgeProvider by rememberUpdatedState(swipeEdgeProvider)
    return graphicsLayer {
        val reveal = currentRevealProvider().coerceIn(0f, 1f)
        val sign = SonaNavMotion.resolvePredictiveBackSign(currentSwipeEdgeProvider())
        val scale = lerp(SonaNavMotion.PREDICTIVE_BACK_UNDERLYING_SCALE, 1f, reveal)
        scaleX = scale
        scaleY = scale
        translationX = -size.width * SonaNavMotion.EXIT_OFFSET_FRACTION * sign * (1f - reveal)
    }.drawWithContent {
        drawContent()
        val reveal = currentRevealProvider().coerceIn(0f, 1f)
        val scrimAlpha = SonaNavMotion.PARENT_SCRIM_ALPHA * (1f - reveal)
        if (scrimAlpha > 0.001f) {
            drawRect(color = Color.Black.copy(alpha = scrimAlpha))
        }
    }
}

/**
 * Applies a subtle darkening scrim over underlying parent pages when a sub-page is pushed
 * or scrubbed back via predictive back.
 */
@Composable
internal fun SonaParentPageTransitionContainer(
    scope: AnimatedVisibilityScope,
    enableScrim: Boolean = true,
    content: @Composable () -> Unit,
) {
    val scrimAlphaState = scope.transition.animateFloat(
        transitionSpec = { SonaNavMotion.effectsSpringSpec() },
        label = "parentPageScrimAlpha",
    ) { state ->
        if (enableScrim && state != EnterExitState.Visible) {
            SonaNavMotion.PARENT_SCRIM_ALPHA
        } else {
            0f
        }
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .drawWithContent {
                drawContent()
                val scrimAlpha = scrimAlphaState.value
                if (scrimAlpha > 0.001f) {
                    drawRect(color = Color.Black.copy(alpha = scrimAlpha))
                }
            },
    ) {
        content()
    }
}

/**
 * Consumes pointer events in the initial pass while [blockedProvider] returns `true` so
 * dismissing overlays and sub-pages cannot accidentally trigger child click targets mid-exit.
 */
@Composable
internal fun Modifier.blockPointerEventsWhen(
    blockedProvider: () -> Boolean,
): Modifier {
    val currentBlockedProvider by rememberUpdatedState(blockedProvider)
    return pointerInput(Unit) {
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            if (!currentBlockedProvider()) {
                return@awaitEachGesture
            }
            down.consume()
            while (true) {
                val event = awaitPointerEvent(PointerEventPass.Initial)
                event.changes.forEach { it.consume() }
                if (event.changes.none { it.pressed }) {
                    break
                }
            }
        }
    }
}

internal data class PeerTabLayerState(
    val placed: Boolean,
    val zIndex: Float,
    val pointerBlocked: Boolean,
    val hideFromAccessibility: Boolean,
)

internal data class PeerTabLayerStates(
    val library: PeerTabLayerState,
    val settings: PeerTabLayerState,
)

/**
 * Resolves placement, z-order, pointer blocking, and accessibility visibility for the peer root
 * tabs (`Library` at progress `0f`, `Settings` at progress `1f`).
 */
internal fun resolvePeerTabLayerStates(
    activeTab: SonaDestination,
    progress: Float,
    isScrubbing: Boolean = false,
): PeerTabLayerStates {
    val p = progress.coerceIn(0f, 1f)
    val settingsOnTop = activeTab == SonaDestination.SETTINGS || isScrubbing
    return PeerTabLayerStates(
        library = PeerTabLayerState(
            placed = activeTab == SonaDestination.LIBRARY || p < 0.999f,
            zIndex = if (settingsOnTop) 0f else 1f,
            pointerBlocked = p > 0.05f,
            hideFromAccessibility = p > 0.5f,
        ),
        settings = PeerTabLayerState(
            placed = activeTab == SonaDestination.SETTINGS || p > 0.001f,
            zIndex = if (settingsOnTop) 1f else 0f,
            pointerBlocked = p < 0.95f,
            hideFromAccessibility = p < 0.5f,
        ),
    )
}

/**
 * Hosts a peer root tab layer whose composition stays alive while keeping hidden layers unplaced
 * (`isPlaced == false`) so they neither draw nor intercept sibling pointer hit-testing.
 * Reads [layerStateProvider] strictly in layout, pointer, and derived visibility phases to avoid
 * per-frame recompositions during animated or scrubbed transitions.
 */
@Composable
internal fun PeerTabLayerContainer(
    layerStateProvider: () -> PeerTabLayerState,
    graphicsLayerBlock: GraphicsLayerScope.() -> Unit,
    content: @Composable () -> Unit,
) {
    val currentProvider by rememberUpdatedState(layerStateProvider)
    val hideFromAccessibility by remember {
        derivedStateOf { currentProvider().hideFromAccessibility }
    }
    Box(
        modifier = Modifier
            .fillMaxSize()
            .layout { measurable, constraints ->
                val placeable = measurable.measure(constraints)
                val state = currentProvider()
                layout(placeable.width, placeable.height) {
                    if (state.placed) {
                        placeable.place(0, 0, zIndex = state.zIndex)
                    }
                }
            },
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .graphicsLayer(block = graphicsLayerBlock)
                .blockPointerEventsWhen { currentProvider().pointerBlocked }
                .then(
                    if (hideFromAccessibility) {
                        Modifier.semantics { hideFromAccessibility() }
                    } else {
                        Modifier
                    },
                ),
        ) {
            content()
        }
    }
}

@Composable
internal fun PeerTabLayerContainer(
    layerState: PeerTabLayerState,
    graphicsLayerBlock: GraphicsLayerScope.() -> Unit,
    content: @Composable () -> Unit,
) {
    val currentState by rememberUpdatedState(layerState)
    PeerTabLayerContainer(
        layerStateProvider = { currentState },
        graphicsLayerBlock = graphicsLayerBlock,
        content = content,
    )
}

internal enum class RootDestinationAction {
    NO_OP,
    GUARD_DIRTY_DETAIL,
    SWITCH_ROOT_TAB,
    POP_SETTINGS_SUBPAGE_TO_SETTINGS_ROOT,
    POP_TO_ROOT_TAB_WITH_TRANSITION,
}

internal fun resolveRootDestinationAction(
    destination: SonaDestination,
    currentRoute: String?,
    isAtRootShell: Boolean,
    isLibraryDetail: Boolean,
    isEditorDirty: Boolean,
    useRailNavigation: Boolean,
    settingsSinglePaneListActive: Boolean,
): RootDestinationAction = when {
    isLibraryDetail && isEditorDirty -> RootDestinationAction.GUARD_DIRTY_DETAIL
    !isAtRootShell &&
        destination == SonaDestination.SETTINGS &&
        SonaDestination.SETTINGS.matches(currentRoute) -> {
        if (!useRailNavigation && !settingsSinglePaneListActive) {
            RootDestinationAction.POP_SETTINGS_SUBPAGE_TO_SETTINGS_ROOT
        } else {
            RootDestinationAction.NO_OP
        }
    }

    isAtRootShell -> RootDestinationAction.SWITCH_ROOT_TAB
    else -> RootDestinationAction.POP_TO_ROOT_TAB_WITH_TRANSITION
}

internal fun shouldEnableSettingsRootPredictiveBack(
    isAtRootShell: Boolean,
    activeRootTab: SonaDestination,
    settingsSinglePaneDetailActive: Boolean,
): Boolean = isAtRootShell &&
    activeRootTab == SonaDestination.SETTINGS &&
    !settingsSinglePaneDetailActive
