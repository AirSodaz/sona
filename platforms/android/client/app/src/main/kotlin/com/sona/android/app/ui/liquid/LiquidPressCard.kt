package com.sona.android.app.ui.liquid

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationVector1D
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.consumeAsFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.X

/**
 * Draw-phase tactile press micro-scaling driven by [SonaLiquidMotion.pressSpring].
 */
@Composable
fun Modifier.liquidPressFeedback(
    interactionSource: MutableInteractionSource,
    enabled: Boolean = true,
    pressedScale: Float = 0.98f,
): Modifier {
    val isPressed by interactionSource.collectIsPressedAsState()
    val scaleState = animateFloatAsState(
        targetValue = if (isPressed && enabled) pressedScale else 1f,
        animationSpec = SonaLiquidMotion.pressSpring(),
        label = "liquidPressScale",
    )
    return graphicsLayer {
        val s = scaleState.value
        scaleX = s
        scaleY = s
    }
}

/**
 * Draw-phase FlClash-style elastic jelly press: swells outward on press, follows slight finger
 * drag with hyperbolic rubber-band stretch, and always completes a soft droplet pop on quick tap
 * without consuming pointer events or interfering with parent scrolling.
 */
@Composable
fun Modifier.liquidElasticPress(
    enabled: Boolean = true,
    maxGrowth: Dp = 10.dp,
    onPressStart: (() -> Unit)? = null,
): Modifier {
    val lift = remember { Animatable(0f) }
    val pullX = remember { Animatable(0f) }
    val pullY = remember { Animatable(0f) }
    var measuredSize by remember { mutableStateOf(IntSize.Zero) }
    var gestureSeq by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()
    val touchSlop = LocalViewConfiguration.current.touchSlop
    val currentOnPressStart by rememberUpdatedState(onPressStart)

    LaunchedEffect(enabled) {
        if (!enabled) {
            gestureSeq += 1
            lift.snapTo(0f)
            pullX.snapTo(0f)
            pullY.snapTo(0f)
        }
    }

    return this
        .onSizeChanged { measuredSize = it }
        .pointerInput(enabled) {
            if (!enabled) return@pointerInput
            awaitEachGesture {
                val down = awaitFirstDown(
                    requireUnconsumed = false,
                    pass = PointerEventPass.Initial,
                )
                val mySeq = ++gestureSeq
                currentOnPressStart?.invoke()
                val swellJob = scope.launch {
                    lift.animateTo(1f, SonaLiquidMotion.elasticPressSpring())
                }
                val pullChannel = Channel<Pair<Float, Float>>(Channel.CONFLATED)
                val pullJob = scope.launch {
                    pullChannel.consumeAsFlow().collectLatest { (rx, ry) ->
                        coroutineScope {
                            launch { pullX.animateTo(rx, SonaLiquidMotion.elasticTrackSpring()) }
                            launch { pullY.animateTo(ry, SonaLiquidMotion.elasticTrackSpring()) }
                        }
                    }
                }
                var cancelledByParent = false
                try {
                    while (true) {
                        val event = awaitPointerEvent(PointerEventPass.Main)
                        val change = event.changes.firstOrNull { it.id == down.id } ?: break
                        if (!change.pressed) {
                            break
                        }
                        val delta = change.position - down.position
                        if (change.isConsumed && delta.getDistance() > touchSlop) {
                            cancelledByParent = true
                            break
                        }
                        val minSide = minOf(measuredSize.width, measuredSize.height).toFloat()
                        if (minSide > 0f) {
                            val limit = minSide * (7f / 32f)
                            val rx = SonaLiquidMotion.liquidRubberBand(delta.x, limit)
                            val ry = SonaLiquidMotion.liquidRubberBand(delta.y, limit)
                            pullChannel.trySend(rx to ry)
                        }
                    }
                } finally {
                    pullChannel.close()
                    pullJob.cancel()
                    scope.launch {
                        if (gestureSeq == mySeq) {
                            pullX.animateTo(0f, SonaLiquidMotion.elasticPressSpring())
                        }
                    }
                    scope.launch {
                        if (gestureSeq == mySeq) {
                            pullY.animateTo(0f, SonaLiquidMotion.elasticPressSpring())
                        }
                    }
                    scope.launch {
                        releaseElasticPress(
                            swellJob = swellJob,
                            lift = lift,
                            cancelledByParent = cancelledByParent,
                            shouldContinue = { gestureSeq == mySeq },
                        )
                    }
                }
            }
        }
        .graphicsLayer {
            val t = SonaLiquidMotion.computeElasticPressTransform(
                lift = lift.value,
                pullX = pullX.value,
                pullY = pullY.value,
                widthPx = size.width,
                heightPx = size.height,
                maxGrowthPx = maxGrowth.toPx(),
            )
            scaleX = t.scaleX
            scaleY = t.scaleY
            translationX = t.translationX
            translationY = t.translationY
        }
}

private suspend fun releaseElasticPress(
    swellJob: Job,
    lift: Animatable<Float, AnimationVector1D>,
    cancelledByParent: Boolean,
    shouldContinue: () -> Boolean,
) {
    if (!shouldContinue()) return
    if (!cancelledByParent && lift.value < 0.88f) {
        withTimeoutOrNull(140L) {
            snapshotFlow { lift.value }.first { it >= 0.88f || !shouldContinue() }
        }
    }
    swellJob.cancel()
    if (shouldContinue()) {
        lift.animateTo(0f, SonaLiquidMotion.elasticPressSpring())
    }
}

/**
 * MD3 tonal card container with tactile spring press feedback and zero-blur surface contrast.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun LiquidPressCard(
    modifier: Modifier = Modifier,
    onClick: (() -> Unit)? = null,
    onLongClick: (() -> Unit)? = null,
    enabled: Boolean = true,
    shape: Shape = RoundedCornerShape(22.dp),
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainer,
    contentColor: Color = MaterialTheme.colorScheme.onSurface,
    tonalElevation: Dp = 0.dp,
    border: BorderStroke? = null,
    pressedScale: Float = 0.98f,
    interactionSource: MutableInteractionSource = remember { MutableInteractionSource() },
    content: @Composable ColumnScope.() -> Unit,
) {
    val nextLevel = if (LocalInSonaSheet.current) {
        LocalSonaSurfaceLevel.current.next
    } else {
        LocalSonaSurfaceLevel.current
    }
    Surface(
        modifier = modifier
            .liquidPressFeedback(
                interactionSource = interactionSource,
                enabled = enabled && (onClick != null || onLongClick != null),
                pressedScale = pressedScale,
            )
            .then(
                if (onClick != null || onLongClick != null) {
                    Modifier
                        .clip(shape)
                        .combinedClickable(
                            interactionSource = interactionSource,
                            indication = ripple(bounded = true),
                            enabled = enabled,
                            role = Role.Button,
                            onClick = { onClick?.invoke() },
                            onLongClick = onLongClick,
                        )
                } else {
                    Modifier
                },
            ),
        shape = shape,
        color = containerColor,
        contentColor = contentColor,
        tonalElevation = tonalElevation,
        shadowElevation = 0.dp,
        border = border,
    ) {
        ProvideSonaSurfaceLevel(level = nextLevel) {
            Column(content = content)
        }
    }
}

/**
 * Fluid tonal pill chip modeled after `prism_ui`'s `Chip`: `CircleShape`, `36.dp` height,
 * `primary` / `onPrimary` contrast when selected, surface-level-aware raised container when
 * unselected (never blending into sheet backgrounds), elastic jelly press deformation, optional
 * leading/trailing icons, optional count badge, and optional deletable `onDeleted` close icon.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun LiquidChip(
    label: String,
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    count: Long? = null,
    onLongClick: (() -> Unit)? = null,
    onDeleted: (() -> Unit)? = null,
    leadingIcon: (@Composable () -> Unit)? = null,
    trailingIcon: (@Composable () -> Unit)? = null,
    role: Role = Role.Tab,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val haptic = LocalHapticFeedback.current
    val deletable = onDeleted != null
    val filled = selected && !deletable
    val unselectedContainer = raisedSonaSurfaceColor()
    val containerColor by animateColorAsState(
        targetValue = if (filled) {
            MaterialTheme.colorScheme.primary
        } else {
            unselectedContainer
        },
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "liquidChipBg",
    )
    val contentColor by animateColorAsState(
        targetValue = if (filled) {
            MaterialTheme.colorScheme.onPrimary
        } else {
            MaterialTheme.colorScheme.onSurface
        },
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "liquidChipFg",
    )

    val effectiveTrailingIcon: (@Composable () -> Unit)? = trailingIcon ?: if (deletable) {
        {
            Icon(
                imageVector = Lucide.X,
                contentDescription = null,
                tint = if (filled) {
                    MaterialTheme.colorScheme.onPrimary
                } else {
                    MaterialTheme.colorScheme.onSurfaceVariant
                },
                modifier = Modifier
                    .size(16.dp)
                    .clip(CircleShape)
                    .combinedClickable(
                        enabled = enabled,
                        role = Role.Button,
                        onClick = { onDeleted?.invoke() },
                    ),
            )
        }
    } else {
        null
    }

    Surface(
        shape = CircleShape,
        color = containerColor,
        contentColor = contentColor,
        border = if (filled) {
            null
        } else {
            BorderStroke(
                width = 0.6.dp,
                color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.28f),
            )
        },
        modifier = modifier
            .defaultMinSize(minHeight = 36.dp)
            .semantics { this.selected = selected }
            .graphicsLayer { alpha = if (enabled) 1f else 0.45f }
            .liquidElasticPress(
                enabled = enabled,
                maxGrowth = 10.dp,
            )
            .clip(CircleShape)
            .combinedClickable(
                interactionSource = interactionSource,
                indication = ripple(bounded = true),
                enabled = enabled,
                role = role,
                onClick = {
                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    onClick()
                },
                onLongClick = onLongClick,
            ),
    ) {
        val showCount = count != null && count > 0
        Row(
            modifier = Modifier.padding(
                start = if (leadingIcon != null) 12.dp else 16.dp,
                end = if (effectiveTrailingIcon != null || showCount) 12.dp else 16.dp,
                top = 7.dp,
                bottom = 7.dp,
            ),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            if (leadingIcon != null) {
                Box(contentAlignment = Alignment.Center) {
                    leadingIcon()
                }
            }
            Text(
                text = label,
                style = MaterialTheme.typography.labelLarge,
                fontWeight = if (filled || selected) FontWeight.SemiBold else FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (showCount) {
                Surface(
                    shape = RoundedCornerShape(10.dp),
                    color = if (filled) {
                        contentColor.copy(alpha = 0.18f)
                    } else {
                        MaterialTheme.colorScheme.surfaceContainerHighest
                    },
                    contentColor = if (filled) {
                        contentColor
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    },
                ) {
                    Text(
                        text = "$count",
                        style = MaterialTheme.typography.labelSmall,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                    )
                }
            }
            if (effectiveTrailingIcon != null) {
                Box(contentAlignment = Alignment.Center) {
                    effectiveTrailingIcon()
                }
            }
        }
    }
}
