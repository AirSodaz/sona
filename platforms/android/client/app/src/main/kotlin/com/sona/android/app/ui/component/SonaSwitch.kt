package com.sona.android.app.ui.component

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import kotlin.math.PI
import kotlin.math.sin

/**
 * Geometry and motion constants modeled after `prism_ui/lib/switch.dart`:
 * solid borderless pill track (`52 x 32 dp`) with a clean circular thumb (`24 dp`) that
 * stretches smoothly mid-travel without inner icons or bounce overshoot.
 */
object SonaSwitchDefaults {
    val TrackWidth = 52.dp
    val TrackHeight = 32.dp
    val EdgeInset = 4.dp
    val ThumbDiameter = 24.dp
    val MidThumbWidth = 32.dp
    val MidThumbHeight = 22.dp
    const val TOGGLE_DURATION_MS = 220
    const val PRESS_DURATION_MS = 140
}

/**
 * `prism_ui`-modeled solid pill switch:
 * - Solid filled track (`surfaceContainerHighest` off -> `primary` on) with zero outline border.
 * - Clean circular thumb (`outline` off -> `onPrimary` on) with smooth mid-travel stretch and
 *   subtle lift while pressed or dragged.
 * - Supports tap & horizontal drag when [onCheckedChange] is provided; when `null`, renders purely
 *   as a visual indicator for parent [SingleLineSwitchRow] toggleables.
 */
@Composable
fun SonaSwitch(
    checked: Boolean,
    onCheckedChange: ((Boolean) -> Unit)?,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val colorScheme = MaterialTheme.colorScheme
    val isRtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val density = LocalDensity.current
    val haptic = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val interactionSource = remember { MutableInteractionSource() }
    val isPressed by interactionSource.collectIsPressedAsState()
    var isDragging by remember { mutableStateOf(false) }

    val currentChecked by rememberUpdatedState(checked)
    val currentOnCheckedChange by rememberUpdatedState(onCheckedChange)

    val progress = remember { Animatable(if (checked) 1f else 0f) }

    LaunchedEffect(checked) {
        if (!isDragging) {
            progress.animateTo(
                targetValue = if (checked) 1f else 0f,
                animationSpec = tween(
                    durationMillis = SonaSwitchDefaults.TOGGLE_DURATION_MS,
                    easing = FastOutSlowInEasing,
                ),
            )
        }
    }

    val pressLift by animateFloatAsState(
        targetValue = if ((isPressed || isDragging) && enabled && onCheckedChange != null) 1f else 0f,
        animationSpec = tween(
            durationMillis = SonaSwitchDefaults.PRESS_DURATION_MS,
            easing = FastOutSlowInEasing,
        ),
        label = "sonaSwitchPressLift",
    )

    val travelPx = with(density) { (SonaSwitchDefaults.TrackWidth - SonaSwitchDefaults.TrackHeight).toPx() }
    val interactive = enabled && onCheckedChange != null

    val draggableModifier = if (interactive) {
        Modifier.draggable(
            orientation = Orientation.Horizontal,
            state = rememberDraggableState { deltaPx ->
                val signedDelta = if (isRtl) -deltaPx else deltaPx
                val next = (progress.value + signedDelta / travelPx.coerceAtLeast(1f)).coerceIn(0f, 1f)
                scope.launch { progress.snapTo(next) }
            },
            onDragStarted = { isDragging = true },
            onDragStopped = {
                isDragging = false
                val shouldCheck = progress.value >= 0.5f
                if (shouldCheck != currentChecked) {
                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    currentOnCheckedChange?.invoke(shouldCheck)
                }
                scope.launch {
                    progress.animateTo(
                        targetValue = if (shouldCheck) 1f else 0f,
                        animationSpec = tween(
                            durationMillis = SonaSwitchDefaults.TOGGLE_DURATION_MS,
                            easing = FastOutSlowInEasing,
                        ),
                    )
                }
            },
        )
    } else {
        Modifier
    }

    val toggleModifier = if (onCheckedChange != null) {
        Modifier.toggleable(
            value = checked,
            enabled = enabled,
            role = Role.Switch,
            interactionSource = interactionSource,
            indication = null,
            onValueChange = { next ->
                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                currentOnCheckedChange?.invoke(next)
            },
        )
    } else {
        Modifier
    }

    Box(
        modifier = modifier
            .then(toggleModifier)
            .then(draggableModifier)
            .padding(SonaSwitchDefaults.EdgeInset),
        contentAlignment = Alignment.Center,
    ) {
        Canvas(
            modifier = Modifier.size(
                width = SonaSwitchDefaults.TrackWidth,
                height = SonaSwitchDefaults.TrackHeight,
            ),
        ) {
            val t = progress.value.coerceIn(0f, 1f)
            val trackColor = if (enabled) {
                lerp(colorScheme.surfaceContainerHighest, colorScheme.primary, t)
            } else {
                lerp(
                    colorScheme.surfaceContainerHighest.copy(alpha = 0.24f),
                    colorScheme.onSurface.copy(alpha = 0.14f),
                    t,
                )
            }
            val baseThumbColor = if (enabled) {
                lerp(colorScheme.outline, colorScheme.onPrimary, t)
            } else {
                lerp(
                    colorScheme.onSurface.copy(alpha = 0.38f),
                    colorScheme.surface,
                    t,
                )
            }
            val thumbColor = if (enabled && pressLift > 0f) {
                lerp(baseThumbColor, Color.White, pressLift * 0.28f)
            } else {
                baseThumbColor
            }

            val trackRadius = size.height / 2f
            drawRoundRect(
                color = trackColor,
                topLeft = Offset.Zero,
                size = size,
                cornerRadius = CornerRadius(trackRadius, trackRadius),
            )

            val stretch = sin(PI * t).toFloat()
            val restThumbPx = SonaSwitchDefaults.ThumbDiameter.toPx()
            val midThumbWidthPx = SonaSwitchDefaults.MidThumbWidth.toPx()
            val midThumbHeightPx = SonaSwitchDefaults.MidThumbHeight.toPx()
            val liftGrowPx = 2.dp.toPx() * pressLift

            val thumbWidth = restThumbPx + (midThumbWidthPx - restThumbPx) * stretch + liftGrowPx * 1.4f
            val thumbHeight = restThumbPx + (midThumbHeightPx - restThumbPx) * stretch + liftGrowPx * 0.6f

            val centerTravel = size.width - size.height
            val along = size.height / 2f + centerTravel * t
            val centerX = if (isRtl) size.width - along else along
            val centerY = size.height / 2f

            // Subtle ambient shadow under thumb when lifted or active
            val shadowAlpha = (0.10f * t + 0.10f * pressLift).coerceIn(0f, 0.22f)
            if (enabled && shadowAlpha > 0.01f) {
                drawRoundRect(
                    color = Color.Black.copy(alpha = shadowAlpha),
                    topLeft = Offset(
                        x = centerX - thumbWidth / 2f,
                        y = centerY - thumbHeight / 2f + 1.dp.toPx(),
                    ),
                    size = Size(thumbWidth, thumbHeight),
                    cornerRadius = CornerRadius(thumbHeight / 2f, thumbHeight / 2f),
                )
            }

            drawRoundRect(
                color = thumbColor,
                topLeft = Offset(
                    x = centerX - thumbWidth / 2f,
                    y = centerY - thumbHeight / 2f,
                ),
                size = Size(thumbWidth, thumbHeight),
                cornerRadius = CornerRadius(thumbHeight / 2f, thumbHeight / 2f),
            )
        }
    }
}
