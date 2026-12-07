package com.sona.android.app.ui.liquid

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import kotlinx.coroutines.launch

/**
 * Draw-phase sliding capsule segmented control supporting both spring tap transitions and
 * interactive horizontal finger-scrubbing with subtle liquid velocity stretch.
 */
@Composable
fun <T> LiquidSegmentedControl(
    items: List<T>,
    selectedItem: T,
    onItemSelected: (T) -> Unit,
    labelProvider: @Composable (T) -> String,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    if (items.isEmpty()) return

    val selectedIndex = items.indexOf(selectedItem).coerceAtLeast(0)
    val slotBounds = remember { mutableStateMapOf<Int, Rect>() }
    var rowCoords by remember { mutableStateOf<LayoutCoordinates?>(null) }
    val progressAnim = remember { Animatable(selectedIndex.toFloat()) }
    var isDragging by remember { mutableStateOf(false) }
    var dragVelocityPx by remember { mutableFloatStateOf(0f) }
    var lastHapticSegment by remember { mutableIntStateOf(selectedIndex) }
    val scope = rememberCoroutineScope()
    val haptic = LocalHapticFeedback.current
    val density = LocalDensity.current
    val layoutDirection = LocalLayoutDirection.current
    val indicatorColor = MaterialTheme.colorScheme.inverseSurface
    val currentItems by rememberUpdatedState(items)
    val currentOnItemSelected by rememberUpdatedState(onItemSelected)
    val currentSelectedIndex by rememberUpdatedState(selectedIndex)

    LaunchedEffect(selectedIndex, isDragging) {
        if (!isDragging) {
            lastHapticSegment = selectedIndex
            progressAnim.animateTo(
                targetValue = selectedIndex.toFloat(),
                animationSpec = SonaLiquidMotion.spatialSnappy(),
            )
        }
    }

    val velocityThresholdPx = with(density) {
        SonaLiquidMotion.DOCK_SNAP_VELOCITY_THRESHOLD_DP.dp.toPx()
    }

    Surface(
        modifier = modifier
            .fillMaxWidth()
            .graphicsLayer { alpha = if (enabled) 1f else 0.55f },
        shape = CircleShape,
        color = MaterialTheme.colorScheme.surfaceContainerLow,
        border = BorderStroke(
            width = 0.8.dp,
            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.28f),
        ),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(4.dp)
                .onGloballyPositioned { rowCoords = it }
                .pointerInput(enabled, items.size, layoutDirection) {
                    if (!enabled || currentItems.size <= 1) return@pointerInput
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        var started = false
                        val velocityTracker = VelocityTracker()
                        velocityTracker.addPosition(down.uptimeMillis, down.position)
                        var dragStartProgress = progressAnim.value
                        val dragStart = awaitHorizontalTouchSlopOrCancellation(down.id) { change, overSlop ->
                            change.consume()
                            started = true
                            isDragging = true
                            dragStartProgress = progressAnim.value
                            lastHapticSegment = currentSelectedIndex
                            velocityTracker.addPosition(change.uptimeMillis, change.position)
                            val maxIdx = (currentItems.size - 1).toFloat()
                            val firstRect = slotBounds[0]
                            val lastRect = slotBounds[currentItems.size - 1]
                            if (firstRect != null && lastRect != null) {
                                val span = (lastRect.center.x - firstRect.center.x)
                                    .let { if (it == 0f) 1f else it }
                                val dirSign = if (layoutDirection == LayoutDirection.Rtl) -1f else 1f
                                val deltaProgress = (overSlop * dirSign) / span
                                val raw = dragStartProgress + deltaProgress
                                val clamped = when {
                                    raw < 0f -> SonaLiquidMotion.liquidRubberBand(raw, 0.25f)
                                    raw > maxIdx -> maxIdx + SonaLiquidMotion.liquidRubberBand(raw - maxIdx, 0.25f)
                                    else -> raw
                                }
                                dragStartProgress = clamped
                                scope.launch { progressAnim.snapTo(clamped) }
                            }
                        }
                        if (!started || dragStart == null) return@awaitEachGesture

                        var currentProgress = dragStartProgress
                        val completed = horizontalDrag(dragStart.id) { dragChange ->
                            val deltaX = dragChange.positionChange().x
                            dragChange.consume()
                            velocityTracker.addPosition(dragChange.uptimeMillis, dragChange.position)
                            val firstRect = slotBounds[0]
                            val lastRect = slotBounds[currentItems.size - 1]
                            if (firstRect != null && lastRect != null) {
                                val span = (lastRect.center.x - firstRect.center.x)
                                    .let { if (it == 0f) 1f else it }
                                val dirSign = if (layoutDirection == LayoutDirection.Rtl) -1f else 1f
                                val maxIdx = (currentItems.size - 1).toFloat()
                                val deltaProgress = (deltaX * dirSign) / span
                                val raw = (currentProgress + deltaProgress)
                                val next = when {
                                    raw < 0f -> SonaLiquidMotion.liquidRubberBand(raw, 0.25f)
                                    raw > maxIdx -> maxIdx + SonaLiquidMotion.liquidRubberBand(raw - maxIdx, 0.25f)
                                    else -> raw
                                }
                                currentProgress = next
                                dragVelocityPx = velocityTracker.calculateVelocity().x * dirSign
                                val nearest = next.coerceIn(0f, maxIdx).let { kotlin.math.round(it).toInt() }
                                if (nearest != lastHapticSegment) {
                                    lastHapticSegment = nearest
                                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                }
                                scope.launch { progressAnim.snapTo(next) }
                            }
                        }

                        val rawVel = if (completed) velocityTracker.calculateVelocity().x else 0f
                        val dirVel = if (layoutDirection == LayoutDirection.Rtl) -rawVel else rawVel
                        val targetIdx = SonaLiquidMotion.resolveDockSnapTarget(
                            currentProgress = currentProgress,
                            velocityPxPerSec = dirVel,
                            velocityThresholdPxPerSec = velocityThresholdPx,
                            startTabIndex = currentSelectedIndex,
                            tabCount = currentItems.size,
                        )
                        isDragging = false
                        dragVelocityPx = 0f
                        currentItems.getOrNull(targetIdx)?.let(currentOnItemSelected)
                        scope.launch {
                            progressAnim.animateTo(
                                targetValue = targetIdx.toFloat(),
                                animationSpec = SonaLiquidMotion.spatialSnappy(),
                            )
                        }
                    }
                }
                .drawBehind {
                    val count = items.size
                    if (count == 0) return@drawBehind
                    val p = progressAnim.value
                    val maxIdx = count - 1
                    val clampedIdx = p.coerceIn(0f, maxIdx.toFloat())
                    val lower = kotlin.math.floor(clampedIdx).toInt().coerceIn(0, maxIdx)
                    val upper = kotlin.math.ceil(clampedIdx).toInt().coerceIn(0, maxIdx)
                    val lowerRect = slotBounds[lower] ?: return@drawBehind
                    val upperRect = slotBounds[upper] ?: lowerRect
                    val frac = clampedIdx - lower
                    var left = lerp(lowerRect.left, upperRect.left, frac)
                    var top = lerp(lowerRect.top, upperRect.top, frac)
                    var right = lerp(lowerRect.right, upperRect.right, frac)
                    var bottom = lerp(lowerRect.bottom, upperRect.bottom, frac)

                    // Apply rubber-band shift when dragging past ends
                    if (p < 0f) {
                        val shift = p * lowerRect.width * 0.45f
                        left += shift
                        right += shift
                    } else if (p > maxIdx.toFloat()) {
                        val shift = (p - maxIdx) * upperRect.width * 0.45f
                        left += shift
                        right += shift
                    }

                    val velocity = if (isDragging) dragVelocityPx else progressAnim.velocity * 900f
                    val (stretchX, squashY) = SonaLiquidMotion.liquidStretchScale(velocity)
                    val baseW = (right - left).coerceAtLeast(0f)
                    val baseH = (bottom - top).coerceAtLeast(0f)
                    if (baseW > 0.5f && baseH > 0.5f) {
                        val centerX = (left + right) * 0.5f
                        val centerY = (top + bottom) * 0.5f
                        val w = baseW * stretchX
                        val h = baseH * squashY
                        val radiusPx = h * 0.5f
                        drawRoundRect(
                            color = indicatorColor,
                            topLeft = Offset(centerX - w * 0.5f, centerY - h * 0.5f),
                            size = Size(w, h),
                            cornerRadius = CornerRadius(radiusPx, radiusPx),
                        )
                    }
                },
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            items.forEachIndexed { index, item ->
                val isSelected = index == selectedIndex
                val label = labelProvider(item)
                val textColor by animateColorAsState(
                    targetValue = if (isSelected) {
                        MaterialTheme.colorScheme.inverseOnSurface
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    },
                    animationSpec = SonaLiquidMotion.effectsFast(),
                    label = "segmentedLabelColor",
                )
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .defaultMinSize(minHeight = 38.dp)
                        .onGloballyPositioned { coords ->
                            val container = rowCoords
                            if (container != null && container.isAttached && coords.isAttached) {
                                slotBounds[index] = container.localBoundingBoxOf(coords, clipBounds = false)
                            }
                        }
                        .clip(CircleShape)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = ripple(bounded = true),
                            enabled = enabled,
                            role = Role.Tab,
                            onClick = { onItemSelected(item) },
                        )
                        .semantics { selected = isSelected }
                        .padding(horizontal = 10.dp, vertical = 8.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = label,
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Medium,
                        color = textColor,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}
