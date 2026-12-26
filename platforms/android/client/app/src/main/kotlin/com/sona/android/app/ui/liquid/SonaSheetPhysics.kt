package com.sona.android.app.ui.liquid

import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.spring
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sign
import kotlin.math.sqrt

/**
 * Shared physics and geometry tokens for [SonaSnapSheet], modeled after `prism_ui`'s
 * `SnapSheet` (`snap_sheet.dart`, `sheet.dart`, `keyboard_departure.dart`) with a 50%
 * default initial detent and 90% expanded detent.
 */
object SonaSheetSpec {
    /** Default detents as fractions of available vertical space: 50% initial, 90% expanded. */
    val DEFAULT_DETENTS: List<Float> = listOf(0.50f, 0.90f)

    /** UIKit / prism_ui presentation spring stiffness (`1000 / 3`). */
    const val SPRING_STIFFNESS: Float = 1000f / 3f

    /** Angular natural frequency `sqrt(stiffness)` in rad/s. */
    val SPRING_OMEGA: Float = sqrt(SPRING_STIFFNESS)

    /** Slight overshoot ratio when a sheet is flung forcefully toward a detent. */
    const val THROWN_DAMPING_RATIO: Float = 0.80f
    const val FULL_THROW: Float = 0.30f
    const val HARDEST_THROW: Float = 0.75f

    /** UIScrollView.DecelerationRate.fast velocity projection horizon (`0.99 / (1 - 0.99) / 1000`). */
    const val RELEASE_PROJECTION_SECONDS: Float = 0.099f

    /** Past-max rubber-band stretch tokens for expandable sheets. */
    const val RUBBER_BAND_EXTENT_DP: Float = 56f
    const val RUBBER_BAND_RESISTANCE: Float = 0.55f

    /** Minimum meaningful expansion delta above 50% before unlocking a second detent. */
    const val MIN_EXPAND_DELTA_DP: Float = 8f
    /** Tight tactile micro-bounce tokens for non-expandable (< 50%) sheets. */
    const val COMPACT_BOUNCE_EXTENT_DP: Float = 14f
    const val COMPACT_BOUNCE_RESISTANCE: Float = 0.28f

    /** Floating-to-docked visual geometry tokens. */
    const val FLOAT_INSET_DP: Float = 8f
    const val SHEET_CORNER_DP: Float = 28f
    const val KEYBOARD_UNFLOAT_DP: Float = 120f
    const val STACKED_PEEK_DP: Float = 10f
    const val PEAK_EASE_DP: Float = 120f

    /** Drag handle geometry tokens. */
    const val HANDLE_WIDTH_REST_DP: Float = 32f
    const val HANDLE_WIDTH_DRAG_DP: Float = 38f
    const val HANDLE_HEIGHT_DP: Float = 4f

    /** Maximum scrim darkness at `presentation = 1f`. */
    const val SCRIM_MAX_ALPHA: Float = 0.36f
}

internal data class SheetLaunchParams(
    val velocityPxPerSec: Float,
    val dampingRatio: Float,
) {
    fun toSpringSpec(visibilityThreshold: Float = 0.5f): FiniteAnimationSpec<Float> = spring(
        dampingRatio = dampingRatio,
        stiffness = SonaSheetSpec.SPRING_STIFFNESS,
        visibilityThreshold = visibilityThreshold,
    )
}

internal sealed interface SheetReleaseTarget {
    data object Dismiss : SheetReleaseTarget
    data object Restore : SheetReleaseTarget
    data class SettleTo(val stopIndex: Int) : SheetReleaseTarget
}

internal data class CompactUpwardFeedback(
    val translationYPx: Float,
    val scaleY: Float,
)

internal data class SheetPlacement(
    val reach: Float,
    val floatFactor: Float,
    val horizontalInsetDp: Float,
    val bottomFloatGapDp: Float,
    val topCornerDp: Float,
    val bottomCornerDp: Float,
    val scrimAlpha: Float,
)

internal object SonaSheetPhysics {
    private const val EPSILON = 0.5f

    /**
     * Smooth `max(x, 0)` with its corner rounded over `[-width, width]`, matching prism_ui `_rounded`.
     */
    fun roundedPositive(x: Float, width: Float): Float {
        if (width <= 0f) return max(x, 0f)
        if (x >= width) return x
        if (x <= -width) return 0f
        val reach = x + width
        return (reach * reach) / (4f * width)
    }

    /**
     * Computes the effective peak height available below the status bar peek margin.
     */
    fun computePeakHeightPx(
        availableHeightPx: Float,
        stackedPeekPx: Float,
    ): Float = max(availableHeightPx - stackedPeekPx, 0f)

    /**
     * Resolves concrete resting stop heights (in px, measured above [keyboardHeightPx]) for the
     * sheet given [availableHeightPx], [naturalContentHeightPx], and [detents].
     *
     * When [fitsContent] is true:
     * - Content shorter than or equal to the first detent (50%) produces a single stop at the
     *   content's natural height so short sheets never stretch into blank space.
     * - Content between 50% and 90% produces two stops: `[50%, naturalContentHeight]`.
     * - Content taller than or equal to 90% produces two stops: `[50%, 90%]`.
     */
    fun resolveSheetStops(
        availableHeightPx: Float,
        naturalContentHeightPx: Float,
        detents: List<Float> = SonaSheetSpec.DEFAULT_DETENTS,
        keyboardHeightPx: Float = 0f,
        fitsContent: Boolean = true,
        stackedPeekPx: Float = 0f,
        peakEasePx: Float = 0f,
        minExpandDeltaPx: Float = EPSILON,
    ): List<Float> {
        if (availableHeightPx <= 0f) return listOf(0f)
        val sortedDetents = detents
            .map { it.coerceIn(0.1f, 1f) }
            .sorted()
            .ifEmpty { SonaSheetSpec.DEFAULT_DETENTS }

        val safeKeyboard = keyboardHeightPx.coerceIn(0f, availableHeightPx)
        val peak = computePeakHeightPx(availableHeightPx, stackedPeekPx)
        val tallestFractionPx = sortedDetents.last() * availableHeightPx
        val room = (peak - tallestFractionPx).coerceIn(0f, peakEasePx)
        val topWithKeyboard = peak - roundedPositive(peak - tallestFractionPx - safeKeyboard, room)
        val maxAboveKeyboard = max(topWithKeyboard - safeKeyboard, 0f)

        val fit = if (fitsContent && naturalContentHeightPx.isFinite() && naturalContentHeightPx > 0f) {
            naturalContentHeightPx
        } else {
            Float.POSITIVE_INFINITY
        }

        val shortestFractionPx = sortedDetents.first() * availableHeightPx
        val rawStops = sortedDetents.map { fraction ->
            val detentPx = fraction * availableHeightPx
            val candidate = if (fit.isFinite()) {
                min(fit, detentPx)
            } else {
                detentPx
            }
            val blank = max(candidate - min(fit, candidate), 0f)
            val withKeyboard = min(
                topWithKeyboard,
                candidate + roundedPositive(safeKeyboard - blank, blank / 2f),
            )
            val aboveKeyboard = max(withKeyboard - safeKeyboard, 0f)
            min(aboveKeyboard, maxAboveKeyboard)
        }

        // Collapse stops that are effectively indistinguishable so near-50% compact sheets
        // never unlock a spurious tiny second detent.
        val collapseThreshold = max(minExpandDeltaPx, EPSILON)
        val collapsed = mutableListOf<Float>()
        for (stop in rawStops) {
            if (collapsed.isEmpty() || abs(stop - collapsed.last()) > collapseThreshold) {
                collapsed.add(stop)
            }
        }
        // Guard against degenerate zero stop when content is measurable.
        if (collapsed.isEmpty()) {
            return listOf(min(shortestFractionPx, maxAboveKeyboard))
        }
        return collapsed
    }

    /**
     * Computes velocity-aware spring launch parameters matching prism_ui `_launch`:
     * - Velocity directed away from the target is dropped (`0f`, critically damped).
     * - Presentation transitions (`overshoots = false`) stay critically damped (`ratio = 1f`).
     * - Detent snaps (`overshoots = true`) ease damping ratio smoothly down to `0.80f` on a strong throw.
     */
    fun computeLaunchSpring(
        distancePx: Float,
        velocityPxPerSec: Float,
        overshoots: Boolean,
    ): SheetLaunchParams {
        if (distancePx == 0f || velocityPxPerSec == 0f || velocityPxPerSec.sign != distancePx.sign) {
            return SheetLaunchParams(velocityPxPerSec = 0f, dampingRatio = 1f)
        }
        val reach = SonaSheetSpec.SPRING_OMEGA * abs(distancePx)
        if (reach <= 0f) {
            return SheetLaunchParams(velocityPxPerSec = 0f, dampingRatio = 1f)
        }
        val strength = abs(velocityPxPerSec) / reach
        if (!overshoots) {
            return SheetLaunchParams(
                velocityPxPerSec = velocityPxPerSec.sign * min(strength, 1f) * reach,
                dampingRatio = 1f,
            )
        }
        val clampedVelocity = velocityPxPerSec.sign * min(strength, SonaSheetSpec.HARDEST_THROW) * reach
        val ratio = 1f - (1f - SonaSheetSpec.THROWN_DAMPING_RATIO) *
            min(strength / SonaSheetSpec.FULL_THROW, 1f)
        return SheetLaunchParams(
            velocityPxPerSec = clampedVelocity,
            dampingRatio = ratio.coerceIn(SonaSheetSpec.THROWN_DAMPING_RATIO, 1f),
        )
    }

    /**
     * Projects the release position using `0.099s` deceleration horizon and chooses the closest
     * target among `0` (dismiss, if [dismissible]) and each resting stop in [stops].
     *
     * Positive [velocityPxPerSec] moves upward (growing sheet); negative moves downward (shrinking/dismissing).
     */
    fun projectReleaseTarget(
        currentHeightPx: Float,
        presentation: Float,
        velocityPxPerSec: Float,
        stops: List<Float>,
        keyboardHeightPx: Float = 0f,
        dismissible: Boolean = true,
    ): SheetReleaseTarget {
        if (stops.isEmpty()) {
            return if (dismissible) SheetReleaseTarget.Dismiss else SheetReleaseTarget.Restore
        }
        val safePresentation = presentation.coerceIn(0f, 1f)
        val safeKeyboard = keyboardHeightPx.coerceAtLeast(0f)
        val extent = stops.first() + safeKeyboard
        val position = if (safePresentation < 1f) {
            extent * safePresentation
        } else {
            safeKeyboard + currentHeightPx
        }
        val projected = position + velocityPxPerSec * SonaSheetSpec.RELEASE_PROJECTION_SECONDS

        var bestIndex = if (dismissible) -1 else 0
        var bestDistance = if (dismissible) abs(projected) else Float.POSITIVE_INFINITY
        stops.forEachIndexed { index, stop ->
            val away = abs(stop + safeKeyboard - projected)
            if (away < bestDistance) {
                bestDistance = away
                bestIndex = index
            }
        }

        return when {
            bestIndex < 0 -> SheetReleaseTarget.Dismiss
            safePresentation < 1f -> SheetReleaseTarget.Restore
            else -> SheetReleaseTarget.SettleTo(bestIndex)
        }
    }

    /**
     * Hyperbolic rubber-band stretch past the tallest detent for expandable sheets.
     */
    fun computeRubberBandStretch(
        overshootPx: Float,
        stretchExtentPx: Float,
    ): Float {
        if (overshootPx <= 0f || stretchExtentPx <= 0f) return 0f
        return SonaLiquidMotion.liquidRubberBand(
            offset = overshootPx,
            limit = stretchExtentPx,
            resistance = SonaSheetSpec.RUBBER_BAND_RESISTANCE,
        )
    }

    /**
     * Resolves the next natural content height estimate from a sheet layout pass.
     *
     * - Returns [Float.POSITIVE_INFINITY] when [fitsContent] is false.
     * - When [bodyMaxH] > 0 and [bodyMeasuredHeight] < [bodyMaxH], content did not hit the
     *   measurement ceiling so [measuredTotalPx] is the exact natural height (captured even while
     *   dragging or settling so medium 50%–90% sheets converge immediately to their natural height
     *   without overshooting to 90%).
     * - When content hits the ceiling ([bodyMaxH] <= 0 or [bodyMeasuredHeight] >= [bodyMaxH]),
     *   preserves [currentNaturalHeightPx] during drag/settle to prevent mid-gesture stop jitter,
     *   and resets to [Float.POSITIVE_INFINITY] once idle.
     */
    fun resolveNextNaturalContentHeight(
        currentNaturalHeightPx: Float,
        fitsContent: Boolean,
        bodyMaxH: Int,
        bodyMeasuredHeight: Int,
        measuredTotalPx: Float,
        isDraggingOrSettling: Boolean,
    ): Float {
        if (!fitsContent) return Float.POSITIVE_INFINITY
        val fillsRoom = bodyMaxH <= 0 || bodyMeasuredHeight >= bodyMaxH
        return when {
            !fillsRoom -> measuredTotalPx
            isDraggingOrSettling -> currentNaturalHeightPx
            else -> Float.POSITIVE_INFINITY
        }
    }

    /**
     * Tactile upward micro-bounce feedback for non-expandable (< 50%) sheets: keeps the sheet's
     * layout height and vertical scale strictly locked (`scaleY = 1f`) while providing a bounded
     * elastic lift that springs back cleanly on release.
     */
    fun computeCompactUpwardFeedback(
        overshootPx: Float,
        bounceExtentPx: Float,
    ): CompactUpwardFeedback {
        if (overshootPx <= 0f || bounceExtentPx <= 0f) {
            return CompactUpwardFeedback(translationYPx = 0f, scaleY = 1f)
        }
        val pullPx = SonaLiquidMotion.liquidRubberBand(
            offset = overshootPx,
            limit = bounceExtentPx,
            resistance = SonaSheetSpec.COMPACT_BOUNCE_RESISTANCE,
        )
        return CompactUpwardFeedback(
            translationYPx = -pullPx,
            scaleY = 1f,
        )
    }

    /**
     * Computes visual placement tokens for the floating-to-docked morph as the sheet transitions
     * between its lowest detent (`floatFactor = 1f`) and tallest detent or IME (`floatFactor = 0f`).
     */
    fun computeSheetPlacement(
        shownHeightPx: Float,
        stops: List<Float>,
        presentation: Float,
        keyboardHeightPx: Float,
        keyboardUnfloatPx: Float,
        availableHeightPx: Float,
        detents: List<Float> = SonaSheetSpec.DEFAULT_DETENTS,
        maxCornerDp: Float = SonaSheetSpec.SHEET_CORNER_DP,
        floatInsetDp: Float = SonaSheetSpec.FLOAT_INSET_DP,
        hasRisen: Boolean = true,
    ): SheetPlacement {
        val safePresentation = presentation.coerceIn(0f, 1f)
        val shortest = if (stops.isNotEmpty()) stops.first() else 0f
        val tallest = if (stops.isNotEmpty()) stops.last() else 0f
        val shortestDetentPx = (detents.minOrNull() ?: 0.50f) * availableHeightPx
        val tallestDetentPx = (detents.maxOrNull() ?: 0.90f) * availableHeightPx
        // Match prism_ui `reach`: single-stop compact sheets always stay floating (`reach = 0f`);
        // expandable sheets map progress across the full detent span (`50% -> 90%`) so a
        // medium sheet slightly above 50% never snaps abruptly to docked full-width.
        val reach = if (stops.size <= 1 || tallest - shortest <= EPSILON) {
            0f
        } else if (tallestDetentPx - shortestDetentPx > EPSILON) {
            ((shownHeightPx - shortestDetentPx) / (tallestDetentPx - shortestDetentPx)).coerceIn(0f, 1f)
        } else {
            ((shownHeightPx - shortest) / (tallest - shortest)).coerceIn(0f, 1f)
        }

        val keyboardProgress = if (keyboardUnfloatPx > 0f) {
            (keyboardHeightPx / keyboardUnfloatPx).coerceIn(0f, 1f)
        } else {
            0f
        }
        val rawFloat = (1f - reach) * (1f - keyboardProgress)
        val floatFactor = if (hasRisen) rawFloat else rawFloat * safePresentation

        return SheetPlacement(
            reach = reach,
            floatFactor = floatFactor,
            horizontalInsetDp = floatInsetDp * floatFactor,
            bottomFloatGapDp = floatInsetDp * floatFactor,
            topCornerDp = maxCornerDp,
            bottomCornerDp = maxCornerDp * floatFactor,
            scrimAlpha = SonaSheetSpec.SCRIM_MAX_ALPHA * safePresentation,
        )
    }
}
