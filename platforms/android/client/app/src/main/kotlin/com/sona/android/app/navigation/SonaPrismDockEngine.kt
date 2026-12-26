package com.sona.android.app.navigation

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.ClipOp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.theme.LocalSonaDarkTheme
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sign
import kotlin.math.sin
import kotlin.math.sqrt
import kotlinx.coroutines.flow.first

@Immutable
internal data class SonaSpringSpec(
    val stiffness: Float,
    val dampingRatio: Float,
)

/**
 * Spring and geometry tokens modeled after `prism_ui`'s non-glass `FloatingNavigationBar`
 * (`lib/navigation_dock.dart`, `glass = false`).
 */
internal object SonaPrismDockMotion {
    /** Extra expansion added to each edge of the active lens pill when pressed (`lift = 1`). */
    const val LENS_GROWTH_DP = 5f

    /** Content magnification inside the lifted lens (`1.0 -> 1.15`). */
    const val LENS_MAGNIFY = 0.15f

    /** Rubber-band overdrag limit in slot units past the first/last destination (`_overdrag`). */
    const val OVERDRAG_LIMIT = 0.35f

    /** Velocity projection horizon on release (`_flingProjection = 100ms`). */
    const val FLING_PROJECTION_SECONDS = 0.100f

    /** Whole-bar press swell ceiling in dp (`ElasticPress` on bar). */
    const val BAR_MAX_GROWTH_DP = 14f

    /** Pull limit fraction of shortest bar side when dragging past either end (`_pullLimit`). */
    const val BAR_PULL_LIMIT_RATIO = 7f / 32f

    /** Minimum lift height reached before dropping on a quick tap (`_liftSnap`). */
    const val LIFT_DROP_THRESHOLD = 0.90f

    /** Distance from target position below which a settling lens may begin dropping (`_liftRelease`). */
    const val LIFT_SETTLE_TOLERANCE = 0.08f

    /** Subtle overlay opacity blended onto the solid lens when lifted. */
    const val LENS_LIFT_OVERLAY_ALPHA_DARK = 0.08f
    const val LENS_LIFT_OVERLAY_ALPHA_LIGHT = 0.05f

    /** Exact `prism_ui` spring parameters (`lib/navigation_dock.dart` lines 72–96). */
    val PressSpring = SonaSpringSpec(stiffness = 311f, dampingRatio = 0.593f)
    val TrackSpring = SonaSpringSpec(stiffness = 1800f, dampingRatio = 1.0f)
    val FollowSpring = SonaSpringSpec(stiffness = 1024f, dampingRatio = 0.90f)
    val TravelSpring = SonaSpringSpec(stiffness = 320f, dampingRatio = 0.85f)
    val LiftSpring = SonaSpringSpec(stiffness = 520f, dampingRatio = 1.0f)
    val JellySpring = SonaSpringSpec(stiffness = 100f, dampingRatio = 0.40f)
}

/**
 * Exact analytical 1D damped harmonic oscillator modeled after `prism_ui`'s `_Spring`.
 *
 * Unlike coroutine `collectLatest { Animatable.animateTo(...) }`, retargeting via [springTo]
 * preserves instantaneous [velocity] continuously at 60–120Hz without ever resetting momentum
 * or cancelling frame progress, and exposes exact analytical [acceleration] for real-time jelly
 * stretch and braking squash.
 */
@Stable
internal class SonaSpring1D(
    initialValue: Float,
    private val restThreshold: Float = 0.001f,
    private val velocityThreshold: Float = 0.005f,
) {
    var value by mutableFloatStateOf(initialValue)
        private set

    var velocity: Float = 0f
        private set

    var acceleration: Float = 0f
        private set

    var target: Float = initialValue
        private set

    var isRunning: Boolean = false
        private set

    private var stiffness: Float = SonaPrismDockMotion.TravelSpring.stiffness
    private var dampingRatio: Float = SonaPrismDockMotion.TravelSpring.dampingRatio

    fun springTo(newTarget: Float, spec: SonaSpringSpec) {
        target = newTarget
        stiffness = spec.stiffness.coerceAtLeast(1f)
        dampingRatio = spec.dampingRatio.coerceIn(0.05f, 1.0f)
        if (abs(value - target) > restThreshold || abs(velocity) > velocityThreshold) {
            isRunning = true
        } else {
            value = target
            velocity = 0f
            acceleration = 0f
            isRunning = false
        }
    }

    fun snapTo(newValue: Float) {
        value = newValue
        target = newValue
        velocity = 0f
        acceleration = 0f
        isRunning = false
    }

    /**
     * Advances the oscillator analytically by [dtSeconds] and returns true if still active.
     */
    fun step(dtSeconds: Float): Boolean {
        if (!isRunning) {
            acceleration = 0f
            return false
        }
        val dt = dtSeconds.coerceIn(0.0005f, 0.05f)
        val x0 = value - target
        val v0 = velocity
        val omega = sqrt(stiffness)
        val zeta = dampingRatio

        val nextX: Float
        val nextV: Float
        if (zeta >= 0.9995f) {
            val decay = exp(-omega * dt)
            val c2 = v0 + omega * x0
            nextX = (x0 + c2 * dt) * decay
            nextV = (v0 - omega * c2 * dt) * decay
        } else {
            val omegaD = omega * sqrt(1f - zeta * zeta)
            val decay = exp(-zeta * omega * dt)
            val b = (v0 + zeta * omega * x0) / omegaD
            val cosTerm = cos(omegaD * dt)
            val sinTerm = sin(omegaD * dt)
            nextX = decay * (x0 * cosTerm + b * sinTerm)
            nextV = decay * (
                (b * omegaD - zeta * omega * x0) * cosTerm -
                    (x0 * omegaD + zeta * omega * b) * sinTerm
                )
        }

        if (abs(nextX) <= restThreshold && abs(nextV) <= velocityThreshold) {
            value = target
            velocity = 0f
            acceleration = 0f
            isRunning = false
            return false
        }

        value = target + nextX
        velocity = nextV
        acceleration = -stiffness * nextX - 2f * zeta * omega * nextV
        return true
    }
}

/**
 * Pure non-glass color palette tailored to Sona's tonal surface scale:
 * - Both light and dark themes anchor the floating dock on `surfaceContainerHigh` (warm neutral
 *   in light mode so it never washes out against Sona's `SonaPaper` background, elevated charcoal
 *   in dark mode) with a hairline outline.
 * - The solid lens pill steps cleanly off the dock surface (`surfaceContainerLowest` crisp lifted
 *   platter in light mode; `surfaceContainerHighest` in dark mode) with a gentle pressed tint.
 */
internal object SonaPrismDockPalette {
    fun containerColor(colorScheme: ColorScheme, @Suppress("UNUSED_PARAMETER") isDark: Boolean): Color =
        colorScheme.surfaceContainerHigh

    fun containerBorder(colorScheme: ColorScheme, isDark: Boolean): BorderStroke =
        BorderStroke(
            width = 0.5.dp,
            color = colorScheme.outlineVariant.copy(alpha = if (isDark) 0.26f else 0.34f),
        )

    fun lensRestColor(colorScheme: ColorScheme, isDark: Boolean): Color =
        if (isDark) colorScheme.surfaceContainerHighest else colorScheme.surfaceContainerLowest

    fun lensColor(colorScheme: ColorScheme, isDark: Boolean, lift: Float): Color {
        val rest = lensRestColor(colorScheme, isDark)
        val clampedLift = lift.coerceIn(0f, 1f)
        if (clampedLift <= 0.001f) return rest
        val alpha = if (isDark) {
            SonaPrismDockMotion.LENS_LIFT_OVERLAY_ALPHA_DARK
        } else {
            SonaPrismDockMotion.LENS_LIFT_OVERLAY_ALPHA_LIGHT
        }
        val tint = colorScheme.onSurface.copy(alpha = alpha * clampedLift)
        return tint.compositeOver(rest)
    }

    fun activeContentColor(colorScheme: ColorScheme): Color = colorScheme.primary

    fun inactiveContentColor(colorScheme: ColorScheme): Color = colorScheme.onSurfaceVariant
}

/**
 * Pure geometry and release-projection calculations shared by both horizontal [SonaFloatingDock]
 * and vertical [SonaNavigationRail].
 */
internal object SonaPrismDockGeometry {
    /**
     * Maps a pointer coordinate along the dock's primary axis into continuous slot position units,
     * applying hyperbolic rubber-band damping past either end.
     */
    fun resolvePointerPosition(
        pointerAxisPx: Float,
        slotCenters: List<Float>,
        overdragLimit: Float = SonaPrismDockMotion.OVERDRAG_LIMIT,
    ): Float {
        if (slotCenters.size <= 1) return 0f
        val lastIdx = slotCenters.lastIndex
        val ascending = slotCenters.last() >= slotCenters.first()
        val firstCenter = slotCenters.first()
        val lastCenter = slotCenters.last()

        val rawPosition = if (ascending) {
            when {
                pointerAxisPx <= firstCenter -> {
                    val pitch = max(abs(slotCenters[1] - firstCenter), 1f)
                    (pointerAxisPx - firstCenter) / pitch
                }
                pointerAxisPx >= lastCenter -> {
                    val pitch = max(abs(lastCenter - slotCenters[lastIdx - 1]), 1f)
                    lastIdx + (pointerAxisPx - lastCenter) / pitch
                }
                else -> {
                    var seg = 0
                    while (seg < lastIdx - 1 && pointerAxisPx > slotCenters[seg + 1]) {
                        seg++
                    }
                    val span = max(slotCenters[seg + 1] - slotCenters[seg], 1f)
                    seg + (pointerAxisPx - slotCenters[seg]) / span
                }
            }
        } else {
            // RTL horizontal layout where index 0 is on the right (larger X) and lastIdx on the left.
            when {
                pointerAxisPx >= firstCenter -> {
                    val pitch = max(abs(firstCenter - slotCenters[1]), 1f)
                    (firstCenter - pointerAxisPx) / pitch
                }
                pointerAxisPx <= lastCenter -> {
                    val pitch = max(abs(slotCenters[lastIdx - 1] - lastCenter), 1f)
                    lastIdx + (lastCenter - pointerAxisPx) / pitch
                }
                else -> {
                    var seg = 0
                    while (seg < lastIdx - 1 && pointerAxisPx < slotCenters[seg + 1]) {
                        seg++
                    }
                    val span = max(slotCenters[seg] - slotCenters[seg + 1], 1f)
                    seg + (slotCenters[seg] - pointerAxisPx) / span
                }
            }
        }

        return when {
            rawPosition < 0f -> SonaLiquidMotion.liquidRubberBand(rawPosition, overdragLimit)
            rawPosition > lastIdx -> lastIdx + SonaLiquidMotion.liquidRubberBand(
                rawPosition - lastIdx,
                overdragLimit,
            )
            else -> rawPosition
        }
    }

    fun resolveNearestIndex(position: Float, count: Int): Int {
        if (count <= 1) return 0
        return position.roundToInt().coerceIn(0, count - 1)
    }

    /**
     * Carries a release mid-flick forward by [projectionSeconds] (100ms), advancing at most one
     * destination past [pressedIndex], matching `prism_ui`'s `_fling`.
     */
    fun projectFlingIndex(
        currentPosition: Float,
        velocityAxisPxPerSec: Float,
        pitchPx: Float,
        pressedIndex: Int,
        count: Int,
        isRtl: Boolean = false,
        projectionSeconds: Float = SonaPrismDockMotion.FLING_PROJECTION_SECONDS,
    ): Int {
        if (count <= 1) return 0
        val lastIdx = count - 1
        val safePressed = pressedIndex.coerceIn(0, lastIdx)
        val safePitch = max(pitchPx, 1f)
        val dirSign = if (isRtl) -1f else 1f
        val leadSlots = (velocityAxisPxPerSec * dirSign / safePitch) * projectionSeconds
        val projected = (currentPosition + leadSlots).roundToInt()
        return projected
            .coerceIn(safePressed - 1, safePressed + 1)
            .coerceIn(0, lastIdx)
    }

    /**
     * Computes rubber-band stretch offset for the entire dock container when the pointer drags past
     * either edge of `[0, barLengthPx]`.
     */
    fun computeBarOverdragStretch(
        pointerAxisPx: Float,
        barLengthPx: Float,
        barShortSidePx: Float,
    ): Float {
        if (barLengthPx <= 0f || barShortSidePx <= 0f) return 0f
        val overshoot = pointerAxisPx - pointerAxisPx.coerceIn(0f, barLengthPx)
        if (overshoot == 0f) return 0f
        val limit = barShortSidePx * SonaPrismDockMotion.BAR_PULL_LIMIT_RATIO
        return SonaLiquidMotion.liquidRubberBand(overshoot, limit)
    }

    /**
     * Resolves the visual lens rect at continuous [position] with pressed expansion ([lift]) and
     * volume-preserving jelly deformation ([stretch]).
     */
    fun computeLensRect(
        position: Float,
        slotBounds: Map<Int, Rect>,
        count: Int,
        lift: Float,
        stretch: Float,
        isHorizontal: Boolean,
        lensGrowthPx: Float,
    ): Rect? {
        if (count <= 0) return null
        val maxIdx = count - 1
        val clamped = position.coerceIn(0f, maxIdx.toFloat())
        val lower = floor(clamped).toInt().coerceIn(0, maxIdx)
        val upper = ceil(clamped).toInt().coerceIn(0, maxIdx)
        val lowerRect = slotBounds[lower] ?: return null
        val upperRect = slotBounds[upper] ?: lowerRect

        val frac = clamped - lower
        var left = lerp(lowerRect.left, upperRect.left, frac)
        var top = lerp(lowerRect.top, upperRect.top, frac)
        var right = lerp(lowerRect.right, upperRect.right, frac)
        var bottom = lerp(lowerRect.bottom, upperRect.bottom, frac)

        if (position < 0f) {
            if (isHorizontal) {
                val shiftDir = if (upperRect.center.x < lowerRect.center.x && count > 1) -1f else 1f
                val shift = position * lowerRect.width * 0.42f * shiftDir
                left += shift
                right += shift
            } else {
                val shift = position * lowerRect.height * 0.42f
                top += shift
                bottom += shift
            }
        } else if (position > maxIdx.toFloat()) {
            val extra = position - maxIdx.toFloat()
            if (isHorizontal) {
                val firstCenter = slotBounds[0]?.center?.x ?: lowerRect.center.x
                val lastCenter = slotBounds[maxIdx]?.center?.x ?: upperRect.center.x
                val shiftDir = if (lastCenter < firstCenter && count > 1) -1f else 1f
                val shift = extra * upperRect.width * 0.42f * shiftDir
                left += shift
                right += shift
            } else {
                val shift = extra * upperRect.height * 0.42f
                top += shift
                bottom += shift
            }
        }

        val growth = lensGrowthPx * lift.coerceIn(0f, 1f)
        val expandedW = (right - left) + growth * 2f
        val expandedH = (bottom - top) + growth * 2f
        val (alongScale, perpScale) = SonaLiquidMotion.jellyStretchScales(stretch)
        val finalW = expandedW * (if (isHorizontal) alongScale else perpScale)
        val finalH = expandedH * (if (isHorizontal) perpScale else alongScale)
        val cx = (left + right) * 0.5f
        val cy = (top + bottom) * 0.5f
        return Rect(
            left = cx - finalW * 0.5f,
            top = cy - finalH * 0.5f,
            right = cx + finalW * 0.5f,
            bottom = cy + finalH * 0.5f,
        )
    }
}

@Immutable
internal data class SonaPrismDockCallbacks(
    val onSelectIndex: (Int) -> Unit,
    val onReselectIndex: (Int) -> Unit = {},
    val onScrubStart: () -> Unit = {},
    val onScrubProgress: (Float) -> Unit = {},
    val onScrubEnd: (targetIndex: Int, velocityAxisPxPerSec: Float, startIndex: Int) -> Unit = { _, _, _ -> },
)

@Stable
internal class SonaPrismDockState(
    initialIndex: Int,
    val isHorizontal: Boolean,
    private val haptic: HapticFeedback,
) {
    val slotBounds = mutableStateMapOf<Int, Rect>()
    var containerCoordinates by mutableStateOf<LayoutCoordinates?>(null)
    var containerSize by mutableStateOf(IntSize.Zero)

    val lensSpring = SonaSpring1D(initialIndex.toFloat(), restThreshold = 0.0008f, velocityThreshold = 0.004f)
    val liftSpring = SonaSpring1D(0f, restThreshold = 0.002f, velocityThreshold = 0.008f)
    val swellSpring = SonaSpring1D(0f, restThreshold = 0.002f, velocityThreshold = 0.008f)
    val barStretchSpring = SonaSpring1D(0f, restThreshold = 0.05f, velocityThreshold = 0.25f)
    val jellySpring = SonaSpring1D(0f, restThreshold = 0.002f, velocityThreshold = 0.008f)

    var isPointerActive by mutableStateOf(false)
        private set
    var isDragging by mutableStateOf(false)
        private set

    /** Signals the frame ticker loop to wake up whenever any spring or deferred drop is active. */
    var tickerActive by mutableStateOf(false)
        private set

    private var droppingLift: Boolean = false
    private var pressedIndex: Int? = null
    private var startSelectedIndex: Int = initialIndex
    private var startPointerAxisPx: Float = 0f
    private var scrubbingHost: Boolean = false

    private fun wakeTicker() {
        tickerActive = true
    }

    /**
     * Advances all coupled physics springs by one frame (`dtSeconds`) and updates jelly wobble
     * plus deferred lift drop. Returns false once every spring has come to rest.
     */
    fun stepFrame(dtSeconds: Float): Boolean {
        val lensMoved = lensSpring.step(dtSeconds)
        val liftMoved = liftSpring.step(dtSeconds)
        val swellMoved = swellSpring.step(dtSeconds)
        val barStretchMoved = barStretchSpring.step(dtSeconds)

        // Drive jelly squash & stretch directly from exact analytical velocity & braking (`_wobble`).
        val vel = lensSpring.velocity
        val braking = max(0f, -lensSpring.acceleration * vel.sign)
        val jellyTarget = SonaLiquidMotion.computeJellyStretchTarget(
            velocitySlotsPerSec = vel,
            brakingSlotsPerSec2 = braking,
        )
        if (abs(jellyTarget - jellySpring.target) > 0.001f) {
            jellySpring.springTo(jellyTarget, SonaPrismDockMotion.JellySpring)
        }
        val jellyMoved = jellySpring.step(dtSeconds)

        // Drop the lifted lens once it has risen fully and arrived at its destination (`_dropLift`).
        if (droppingLift && !isPointerActive) {
            val liftReady = liftSpring.value >= SonaPrismDockMotion.LIFT_DROP_THRESHOLD ||
                (!liftSpring.isRunning && liftSpring.target >= 0.99f)
            val lensArrived = abs(lensSpring.target - lensSpring.value) <= SonaPrismDockMotion.LIFT_SETTLE_TOLERANCE
            if (liftReady && lensArrived) {
                droppingLift = false
                liftSpring.springTo(0f, SonaPrismDockMotion.LiftSpring)
            }
        }

        val stillActive = lensMoved || liftMoved || swellMoved || barStretchMoved || jellyMoved ||
            droppingLift || lensSpring.isRunning || liftSpring.isRunning || swellSpring.isRunning ||
            barStretchSpring.isRunning || jellySpring.isRunning
        if (!stillActive) {
            tickerActive = false
        }
        return stillActive
    }

    fun syncExternalSelection(selectedIndex: Int) {
        if (isPointerActive || isDragging) return
        val target = selectedIndex.toFloat()
        if (abs(lensSpring.target - target) > 0.001f) {
            lensSpring.springTo(target, SonaPrismDockMotion.TravelSpring)
            wakeTicker()
        }
    }

    fun onPointerDown(
        pointerAxisPx: Float,
        selectedIndex: Int,
        count: Int,
    ) {
        if (count <= 0) return
        isPointerActive = true
        isDragging = false
        droppingLift = false
        scrubbingHost = false
        startSelectedIndex = selectedIndex.coerceIn(0, count - 1)
        startPointerAxisPx = pointerAxisPx

        val centers = orderedSlotCenters(count)
        val pos = SonaPrismDockGeometry.resolvePointerPosition(pointerAxisPx, centers)
        val hitIndex = SonaPrismDockGeometry.resolveNearestIndex(pos, count)
        pressedIndex = hitIndex

        swellSpring.springTo(1f, SonaPrismDockMotion.PressSpring)
        liftSpring.springTo(1f, SonaPrismDockMotion.LiftSpring)
        lensSpring.springTo(hitIndex.toFloat(), SonaPrismDockMotion.TravelSpring)
        wakeTicker()
    }

    fun onPointerMove(
        pointerAxisPx: Float,
        touchSlopPx: Float,
        count: Int,
        canScrubHost: Boolean,
        callbacks: SonaPrismDockCallbacks,
    ) {
        val currentPressed = pressedIndex ?: return
        if (count <= 1) return

        if (!isDragging) {
            if (abs(pointerAxisPx - startPointerAxisPx) < touchSlopPx) {
                return
            }
            isDragging = true
            if (canScrubHost) {
                scrubbingHost = true
                callbacks.onScrubStart()
            }
        }

        val barLengthPx = if (isHorizontal) containerSize.width.toFloat() else containerSize.height.toFloat()
        val barShortSidePx = min(containerSize.width, containerSize.height).toFloat()
        val stretchPx = SonaPrismDockGeometry.computeBarOverdragStretch(
            pointerAxisPx = pointerAxisPx,
            barLengthPx = barLengthPx,
            barShortSidePx = barShortSidePx,
        )
        barStretchSpring.springTo(stretchPx, SonaPrismDockMotion.TrackSpring)

        val centers = orderedSlotCenters(count)
        val position = SonaPrismDockGeometry.resolvePointerPosition(pointerAxisPx, centers)
        lensSpring.springTo(position, SonaPrismDockMotion.FollowSpring)
        wakeTicker()

        val nearest = SonaPrismDockGeometry.resolveNearestIndex(position, count)
        if (nearest != currentPressed) {
            pressedIndex = nearest
            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
        }

        if (scrubbingHost) {
            callbacks.onScrubProgress(position.coerceIn(0f, (count - 1).toFloat()))
        }
    }

    fun onPointerEnd(
        committed: Boolean,
        velocityAxisPxPerSec: Float,
        count: Int,
        isRtl: Boolean,
        callbacks: SonaPrismDockCallbacks,
    ) {
        val currentPressed = pressedIndex ?: return
        val wasDragging = isDragging
        val wasScrubbingHost = scrubbingHost

        pressedIndex = null
        isPointerActive = false
        isDragging = false
        scrubbingHost = false

        val centers = orderedSlotCenters(count)
        val pitchPx = if (centers.size >= 2) {
            max(abs(centers.last() - centers.first()) / (centers.size - 1), 1f)
        } else {
            1f
        }

        val targetIndex = when {
            !committed -> startSelectedIndex
            wasDragging -> {
                val projected = SonaPrismDockGeometry.projectFlingIndex(
                    currentPosition = lensSpring.target,
                    velocityAxisPxPerSec = velocityAxisPxPerSec,
                    pitchPx = pitchPx,
                    pressedIndex = currentPressed,
                    count = count,
                    isRtl = isHorizontal && isRtl,
                )
                if (projected != currentPressed) {
                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                }
                projected
            }
            else -> currentPressed
        }

        swellSpring.springTo(0f, SonaPrismDockMotion.PressSpring)
        barStretchSpring.springTo(0f, SonaPrismDockMotion.PressSpring)
        lensSpring.springTo(targetIndex.toFloat(), SonaPrismDockMotion.TravelSpring)
        droppingLift = true
        wakeTicker()

        if (wasScrubbingHost) {
            callbacks.onScrubEnd(
                targetIndex,
                if (committed) velocityAxisPxPerSec else 0f,
                startSelectedIndex,
            )
        } else if (committed && targetIndex != startSelectedIndex) {
            callbacks.onSelectIndex(targetIndex)
        } else if (committed && !wasDragging && targetIndex == startSelectedIndex) {
            callbacks.onReselectIndex(targetIndex)
        }
    }

    fun orderedSlotCenters(count: Int): List<Float> = List(count) { idx ->
        val rect = slotBounds[idx]
        when {
            rect == null -> idx.toFloat()
            isHorizontal -> rect.center.x
            else -> rect.center.y
        }
    }

    fun currentLensRect(count: Int, lensGrowthPx: Float): Rect? =
        SonaPrismDockGeometry.computeLensRect(
            position = lensSpring.value,
            slotBounds = slotBounds,
            count = count,
            lift = liftSpring.value,
            stretch = jellySpring.value,
            isHorizontal = isHorizontal,
            lensGrowthPx = lensGrowthPx,
        )
}

@Composable
internal fun rememberSonaPrismDockState(
    selectedIndex: Int,
    isHorizontal: Boolean,
): SonaPrismDockState {
    val haptic = LocalHapticFeedback.current
    val state = remember(isHorizontal, haptic) {
        SonaPrismDockState(
            initialIndex = selectedIndex,
            isHorizontal = isHorizontal,
            haptic = haptic,
        )
    }

    LaunchedEffect(state) {
        while (true) {
            snapshotFlow { state.tickerActive }.first { it }
            var lastFrameNanos = withFrameNanos { it }
            while (state.tickerActive) {
                val frameNanos = withFrameNanos { it }
                val dtSeconds = ((frameNanos - lastFrameNanos) / 1_000_000_000f)
                    .coerceIn(0.001f, 0.05f)
                lastFrameNanos = frameNanos
                state.stepFrame(dtSeconds)
            }
        }
    }

    LaunchedEffect(state, selectedIndex) {
        state.syncExternalSelection(selectedIndex)
    }

    return state
}

/**
 * Unified non-glass `prism_ui` dock container:
 * - Applies whole-bar press swell & edge overdrag rubber-band stretch via `graphicsLayer`.
 * - Draws the solid layered surface (no blur/glass shader) and floating elevation shadow.
 * - Draws the lifted, jelly-deforming solid lens pill behind the items.
 * - Renders items in two synchronized draw layers:
 *   1. Outside layer (`onSurfaceVariant`, 1.0x) clipped outside the lens pill.
 *   2. Inside layer (`primary`, `1.0x -> 1.15x` per item) clipped strictly inside the lens pill
 *      for crisp per-pixel flow tinting (`_LensTint`).
 */
@Composable
internal fun SonaPrismDockSurface(
    state: SonaPrismDockState,
    selectedIndex: Int,
    itemCount: Int,
    canScrubHost: Boolean,
    callbacks: SonaPrismDockCallbacks,
    containerShape: Shape,
    elevation: Dp,
    modifier: Modifier = Modifier,
    innerPadding: Dp = SonaNavChromeTokens.PillContainerPadding,
    content: @Composable BoxScope.(
        isLensOverlay: Boolean,
        contentColor: Color,
        contentScaleProvider: () -> Float,
    ) -> Unit,
) {
    val colorScheme = MaterialTheme.colorScheme
    val isDark = LocalSonaDarkTheme.current
    val density = LocalDensity.current
    val viewConfig = LocalViewConfiguration.current
    val layoutDirection = LocalLayoutDirection.current
    val isRtl = layoutDirection == LayoutDirection.Rtl

    val currentSelectedIndex by rememberUpdatedState(selectedIndex)
    val currentItemCount by rememberUpdatedState(itemCount)
    val currentCanScrubHost by rememberUpdatedState(canScrubHost)
    val currentCallbacks by rememberUpdatedState(callbacks)

    val lensGrowthPx = with(density) { SonaPrismDockMotion.LENS_GROWTH_DP.dp.toPx() }
    val barMaxGrowthPx = with(density) { SonaPrismDockMotion.BAR_MAX_GROWTH_DP.dp.toPx() }
    val innerPaddingPx = with(density) { innerPadding.toPx() }

    val lensPath = remember { Path() }
    val restScaleProvider: () -> Float = remember { { 1f } }
    val lensScaleProvider: () -> Float = remember(state) {
        { 1f + SonaPrismDockMotion.LENS_MAGNIFY * state.liftSpring.value.coerceIn(0f, 1f) }
    }

    val containerColor = SonaPrismDockPalette.containerColor(colorScheme, isDark)
    val containerBorder = SonaPrismDockPalette.containerBorder(colorScheme, isDark)
    val inactiveColor = SonaPrismDockPalette.inactiveContentColor(colorScheme)
    val activeColor = SonaPrismDockPalette.activeContentColor(colorScheme)

    Surface(
        modifier = modifier
            .graphicsLayer {
                val pull = state.barStretchSpring.value
                val transform = SonaLiquidMotion.computeElasticPressTransform(
                    lift = state.swellSpring.value,
                    pullX = if (state.isHorizontal) pull else 0f,
                    pullY = if (state.isHorizontal) 0f else pull,
                    widthPx = size.width,
                    heightPx = size.height,
                    maxGrowthPx = barMaxGrowthPx,
                )
                scaleX = transform.scaleX
                scaleY = transform.scaleY
                translationX = transform.translationX
                translationY = transform.translationY
            }
            .shadow(
                elevation = elevation,
                shape = containerShape,
                clip = false,
            ),
        shape = containerShape,
        color = containerColor,
        tonalElevation = 0.dp,
        shadowElevation = 0.dp,
        border = containerBorder,
    ) {
        Box(
            modifier = Modifier
                .pointerInput(state, isRtl, viewConfig, innerPaddingPx) {
                    awaitEachGesture {
                        val down = awaitFirstDown(
                            requireUnconsumed = false,
                            pass = PointerEventPass.Main,
                        )
                        val count = currentItemCount
                        if (count <= 0) return@awaitEachGesture

                        val tracker = VelocityTracker()
                        tracker.addPosition(down.uptimeMillis, down.position)
                        val downAxis = (if (state.isHorizontal) down.position.x else down.position.y) - innerPaddingPx
                        state.onPointerDown(
                            pointerAxisPx = downAxis,
                            selectedIndex = currentSelectedIndex,
                            count = count,
                        )

                        var committed = false
                        try {
                            while (true) {
                                val event = awaitPointerEvent(PointerEventPass.Main)
                                val change = event.changes.firstOrNull { it.id == down.id }
                                    ?: event.changes.firstOrNull()
                                if (change == null) {
                                    break
                                }
                                if (!change.pressed) {
                                    committed = !change.isConsumed
                                    change.consume()
                                    break
                                }
                                tracker.addPosition(change.uptimeMillis, change.position)
                                val axisPx = (if (state.isHorizontal) change.position.x else change.position.y) - innerPaddingPx
                                state.onPointerMove(
                                    pointerAxisPx = axisPx,
                                    touchSlopPx = viewConfig.touchSlop,
                                    count = currentItemCount,
                                    canScrubHost = currentCanScrubHost,
                                    callbacks = currentCallbacks,
                                )
                                if (state.isDragging) {
                                    change.consume()
                                }
                            }
                        } finally {
                            val vel = tracker.calculateVelocity()
                            val axisVel = if (state.isHorizontal) vel.x else vel.y
                            state.onPointerEnd(
                                committed = committed,
                                velocityAxisPxPerSec = axisVel,
                                count = currentItemCount,
                                isRtl = isRtl,
                                callbacks = currentCallbacks,
                            )
                        }
                    }
                }
                .padding(innerPadding)
                .onGloballyPositioned { state.containerCoordinates = it }
                .onSizeChanged { state.containerSize = it }
                .drawBehind {
                    val rect = state.currentLensRect(
                        count = currentItemCount,
                        lensGrowthPx = lensGrowthPx,
                    ) ?: return@drawBehind
                    if (rect.width > 0.5f && rect.height > 0.5f) {
                        val radiusPx = min(rect.width, rect.height) * 0.5f
                        drawRoundRect(
                            color = SonaPrismDockPalette.lensColor(
                                colorScheme = colorScheme,
                                isDark = isDark,
                                lift = state.liftSpring.value,
                            ),
                            topLeft = Offset(rect.left, rect.top),
                            size = Size(rect.width, rect.height),
                            cornerRadius = CornerRadius(radiusPx, radiusPx),
                        )
                    }
                },
        ) {
            // Layer 1: Inactive content clipped strictly outside the lens pill.
            Box(
                modifier = Modifier.drawWithContent {
                    val rect = state.currentLensRect(
                        count = currentItemCount,
                        lensGrowthPx = lensGrowthPx,
                    )
                    if (rect != null && rect.width > 0.5f && rect.height > 0.5f) {
                        val radius = min(rect.width, rect.height) * 0.5f
                        lensPath.reset()
                        lensPath.addRoundRect(RoundRect(rect, CornerRadius(radius, radius)))
                        clipPath(lensPath, clipOp = ClipOp.Difference) {
                            this@drawWithContent.drawContent()
                        }
                    } else {
                        drawContent()
                    }
                },
            ) {
                content(false, inactiveColor, restScaleProvider)
            }

            // Layer 2: Active magnified content clipped strictly inside the lens pill.
            Box(
                modifier = Modifier
                    .matchParentSize()
                    .clearAndSetSemantics {}
                    .drawWithContent {
                        val rect = state.currentLensRect(
                            count = currentItemCount,
                            lensGrowthPx = lensGrowthPx,
                        )
                        if (rect != null && rect.width > 0.5f && rect.height > 0.5f) {
                            val radius = min(rect.width, rect.height) * 0.5f
                            lensPath.reset()
                            lensPath.addRoundRect(RoundRect(rect, CornerRadius(radius, radius)))
                            clipPath(lensPath, clipOp = ClipOp.Intersect) {
                                this@drawWithContent.drawContent()
                            }
                        }
                    },
            ) {
                content(true, activeColor, lensScaleProvider)
            }
        }
    }
}
