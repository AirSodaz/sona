package com.sona.android.app.ui.liquid

import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.spring
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MotionScheme
import kotlin.math.abs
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

    private val expressiveScheme: MotionScheme = MotionScheme.expressive()

    fun <T> spatialExpressive(): FiniteAnimationSpec<T> = expressiveScheme.defaultSpatialSpec()

    fun <T> spatialSnappy(): FiniteAnimationSpec<T> = expressiveScheme.fastSpatialSpec()

    fun <T> spatialGentle(): FiniteAnimationSpec<T> = expressiveScheme.slowSpatialSpec()

    fun <T> effectsFast(): FiniteAnimationSpec<T> = expressiveScheme.fastEffectsSpec()

    fun pressSpring(): FiniteAnimationSpec<Float> = spring(
        dampingRatio = 0.72f,
        stiffness = 460f,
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
}
