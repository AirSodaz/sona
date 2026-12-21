package com.sona.android.app.ui.liquid

import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.Easing
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MotionScheme
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.sign

/**
 * Shared MD3 + Liquid spring physics, rubber-band overscroll damping, and velocity stretch tokens.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
internal object SonaLiquidMotion {
    const val MAX_STRETCH_SCALE_ALONG = 1.08f
    const val MIN_SQUASH_SCALE_PERPENDICULAR = 0.95f
    const val DOCK_SNAP_DISTANCE_THRESHOLD = 0.45f
    const val DOCK_SNAP_VELOCITY_THRESHOLD_DP = 600f
    const val CONNECTED_MORPH_DURATION_MS = 240
    /** prism_ui `midDuration` (200 ms) for non-overshooting visibility & layout transitions. */
    const val CONTENT_TRANSITION_DURATION_MS = 200
    const val CONTENT_FADE_DURATION_MS = 180
    /** prism_ui `PressSurface.lookMotion` duration (200 ms). */
    const val PRESS_HIGHLIGHT_DURATION_MS = 200
    const val JELLY_MAX_STRETCH = 0.20f
    const val JELLY_MAX_SQUASH = 0.15f
    const val JELLY_ASPECT = 1.4f
    val ConnectedMorphEasing: Easing = CubicBezierEasing(0.33f, 1f, 0.68f, 1f)

    private val expressiveScheme: MotionScheme = MotionScheme.expressive()

    fun <T> spatialExpressive(): FiniteAnimationSpec<T> = expressiveScheme.defaultSpatialSpec()

    fun <T> spatialSnappy(): FiniteAnimationSpec<T> = expressiveScheme.fastSpatialSpec()

    fun <T> spatialGentle(): FiniteAnimationSpec<T> = expressiveScheme.slowSpatialSpec()

    fun <T> effectsFast(): FiniteAnimationSpec<T> = expressiveScheme.fastEffectsSpec()

    /** Non-overshooting smooth transition for dynamic height / visibility changes (prism_ui aligned). */
    fun <T> smoothContentSizeSpec(): FiniteAnimationSpec<T> = tween(
        durationMillis = CONTENT_TRANSITION_DURATION_MS,
        easing = FastOutSlowInEasing,
    )

    /** Non-overshooting fade transition paired with [smoothContentSizeSpec]. */
    fun smoothFadeSpec(): FiniteAnimationSpec<Float> = tween(
        durationMillis = CONTENT_FADE_DURATION_MS,
        easing = FastOutSlowInEasing,
    )

    fun <T> connectedMorphSpec(): FiniteAnimationSpec<T> = tween(
        durationMillis = CONNECTED_MORPH_DURATION_MS,
        easing = ConnectedMorphEasing,
    )

    fun pressSpring(): FiniteAnimationSpec<Float> = spring(
        dampingRatio = 0.72f,
        stiffness = 460f,
    )

    /** FlClash prism_ui ElasticPress spring (ratio = 0.593, stiffness = 311). */
    fun elasticPressSpring(): FiniteAnimationSpec<Float> = spring(
        dampingRatio = 0.593f,
        stiffness = 311f,
    )

    /** FlClash prism_ui tight finger-follow pull spring. */
    fun elasticTrackSpring(): FiniteAnimationSpec<Float> = spring(
        dampingRatio = 1f,
        stiffness = 1800f,
    )

    /** FlClash prism_ui under-damped liquid jelly wobble spring (ratio = 0.4, stiffness = 100). */
    fun jellyWobbleSpring(): FiniteAnimationSpec<Float> = spring(
        dampingRatio = 0.40f,
        stiffness = 100f,
    )

    /**
     * Hyperbolic asymptotic rubber-band damping for overscroll/edge drag.
     * Monotonic in [offset] and strictly bounded within `(-limit, limit)`.
     */
    fun liquidRubberBand(
        offset: Float,
        limit: Float,
        resistance: Float = 0.55f,
    ): Float {
        if (limit <= 0f || offset == 0f) return 0f
        val safeResistance = resistance.coerceAtLeast(0.01f)
        val absOffset = abs(offset)
        val damped = limit * (1f - 1f / (1f + (absOffset * safeResistance / limit)))
        return offset.sign * damped
    }

    /**
     * Computes volume-preserving squash & stretch scales `(alongAxis, perpendicularAxis)` from a
     * drag or indicator velocity in pixels/sec.
     */
    fun liquidStretchScale(
        velocityPxPerSec: Float,
        referenceVelocityPxPerSec: Float = 1800f,
    ): Pair<Float, Float> {
        val t = (abs(velocityPxPerSec) / referenceVelocityPxPerSec.coerceAtLeast(1f)).coerceIn(0f, 1f)
        val eased = 1f - (1f - t) * (1f - t)
        val along = (1f + (MAX_STRETCH_SCALE_ALONG - 1f) * eased)
            .coerceIn(1f, MAX_STRETCH_SCALE_ALONG)
        val perpendicular = (1f - (1f - MIN_SQUASH_SCALE_PERPENDICULAR) * eased)
            .coerceIn(MIN_SQUASH_SCALE_PERPENDICULAR, 1f)
        return along to perpendicular
    }

    /**
     * Resolves the target tab index upon releasing a horizontal drag gesture on the pill dock.
     */
    fun resolveDockSnapTarget(
        currentProgress: Float,
        velocityPxPerSec: Float,
        velocityThresholdPxPerSec: Float,
        startTabIndex: Int,
        tabCount: Int,
        distanceThreshold: Float = DOCK_SNAP_DISTANCE_THRESHOLD,
    ): Int {
        if (tabCount <= 1) return 0
        val maxIdx = tabCount - 1
        val safeStart = startTabIndex.coerceIn(0, maxIdx)
        if (abs(velocityPxPerSec) >= velocityThresholdPxPerSec) {
            val step = if (velocityPxPerSec > 0f) 1 else -1
            return (safeStart + step).coerceIn(0, maxIdx)
        }
        val delta = currentProgress - safeStart
        return when {
            delta >= distanceThreshold -> (safeStart + 1).coerceIn(0, maxIdx)
            delta <= -distanceThreshold -> (safeStart - 1).coerceIn(0, maxIdx)
            else -> safeStart
        }
    }

    /**
     * Computes the positive pixel span between the first and last dock slot centers regardless of
     * layout direction (in RTL the last slot has a smaller X coordinate than the first).
     */
    fun computeDockScrubSpanPx(
        firstSlotCenterX: Float,
        lastSlotCenterX: Float,
    ): Float = abs(lastSlotCenterX - firstSlotCenterX).coerceAtLeast(1f)

    /**
     * Converts a raw pointer X delta or velocity into tab-progression units along the dock axis.
     * In RTL, dragging left (`deltaX < 0`) advances from slot `0` (right) toward slot `N - 1` (left).
     */
    fun computeDockScrubDeltaProgress(
        deltaX: Float,
        spanPx: Float,
        isRtl: Boolean,
    ): Float {
        val dirSign = if (isRtl) -1f else 1f
        return (deltaX * dirSign) / spanPx.coerceAtLeast(1f)
    }

    internal data class ElasticPressTransform(
        val scaleX: Float,
        val scaleY: Float,
        val translationX: Float,
        val translationY: Float,
    )

    internal data class ConnectedSegmentCorners(
        val startDp: Float,
        val endDp: Float,
    )

    fun computeElasticPressGrowth(
        longestSidePx: Float,
        maxGrowthPx: Float,
    ): Float {
        if (longestSidePx <= 0f || maxGrowthPx <= 0f) return 0f
        return minOf(0.25f, maxGrowthPx / longestSidePx)
    }

    fun computeElasticPressTransform(
        lift: Float,
        pullX: Float,
        pullY: Float,
        widthPx: Float,
        heightPx: Float,
        maxGrowthPx: Float,
    ): ElasticPressTransform {
        if (widthPx <= 0f || heightPx <= 0f) {
            return ElasticPressTransform(1f, 1f, 0f, 0f)
        }
        val growth = computeElasticPressGrowth(maxOf(widthPx, heightPx), maxGrowthPx)
        val swell = 1f + lift.coerceAtLeast(0f) * growth
        val scaleX = swell * (1f + abs(pullX) / widthPx * 0.5f)
        val scaleY = swell * (1f + abs(pullY) / heightPx * 0.5f)
        return ElasticPressTransform(
            scaleX = scaleX,
            scaleY = scaleY,
            translationX = pullX,
            translationY = pullY,
        )
    }

    fun computeConnectedSegmentCorners(
        index: Int,
        count: Int,
        selectedProgress: Float,
        outerRadiusDp: Float = 22f,
        innerRadiusDp: Float = 10f,
    ): ConnectedSegmentCorners {
        val p = selectedProgress.coerceIn(0f, 1f)
        val startRest = if (index <= 0) outerRadiusDp else innerRadiusDp
        val endRest = if (index >= count - 1) outerRadiusDp else innerRadiusDp
        return ConnectedSegmentCorners(
            startDp = startRest + (outerRadiusDp - startRest) * p,
            endDp = endRest + (outerRadiusDp - endRest) * p,
        )
    }

    fun computeJellyStretchTarget(
        velocitySlotsPerSec: Float,
        brakingSlotsPerSec2: Float = 0f,
    ): Float {
        fun saturate(v: Float): Float {
            val clamped = v.coerceIn(0f, 12f)
            return 1f - 2f / (exp(2f * clamped) + 1f)
        }
        val raw = JELLY_MAX_STRETCH * saturate(abs(velocitySlotsPerSec) / 3f) -
            JELLY_MAX_SQUASH * saturate(brakingSlotsPerSec2.coerceAtLeast(0f) / 25f)
        return raw.coerceIn(-JELLY_MAX_SQUASH, JELLY_MAX_STRETCH)
    }

    fun jellyStretchScales(stretch: Float): Pair<Float, Float> {
        val s = stretch.coerceIn(-JELLY_MAX_SQUASH, JELLY_MAX_STRETCH)
        return (1f + s) to (1f - s * JELLY_ASPECT)
    }
}
