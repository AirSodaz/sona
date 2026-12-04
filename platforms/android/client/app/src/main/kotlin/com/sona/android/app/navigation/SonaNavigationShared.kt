package com.sona.android.app.navigation

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationVector1D
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.AudioFile
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.SubcomposeLayout
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.lerp
import androidx.compose.ui.util.lerp
import androidx.window.core.layout.WindowSizeClass
import com.sona.android.app.R
import com.sona.android.app.ui.theme.LocalSonaSemanticColors
import com.sona.android.application.recording.LiveRecordingState
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.roundToInt
import kotlinx.coroutines.launch

enum class SonaNavigationChromeMode {
    FLOATING_DOCK,
    NAVIGATION_RAIL,
}

enum class SonaCreateMenuPlacement {
    ABOVE_END,
    END_TOP,
}

internal object SonaAdaptiveNavigationPolicy {
    val RailBreakpointWidth = WindowSizeClass.WIDTH_DP_EXPANDED_LOWER_BOUND.dp

    fun resolveChromeMode(windowSizeClass: WindowSizeClass): SonaNavigationChromeMode =
        if (windowSizeClass.isWidthAtLeastBreakpoint(WindowSizeClass.WIDTH_DP_EXPANDED_LOWER_BOUND)) {
            SonaNavigationChromeMode.NAVIGATION_RAIL
        } else {
            SonaNavigationChromeMode.FLOATING_DOCK
        }

    fun resolveChromeMode(windowWidthDp: Dp): SonaNavigationChromeMode =
        if (windowWidthDp >= RailBreakpointWidth) {
            SonaNavigationChromeMode.NAVIGATION_RAIL
        } else {
            SonaNavigationChromeMode.FLOATING_DOCK
        }

    fun resolveCreateMenuPlacement(chromeMode: SonaNavigationChromeMode): SonaCreateMenuPlacement =
        when (chromeMode) {
            SonaNavigationChromeMode.FLOATING_DOCK -> SonaCreateMenuPlacement.ABOVE_END
            SonaNavigationChromeMode.NAVIGATION_RAIL -> SonaCreateMenuPlacement.END_TOP
        }
}

internal fun LiveRecordingState.isCaptureActive(): Boolean =
    this is LiveRecordingState.Preparing ||
        this is LiveRecordingState.Recording ||
        this is LiveRecordingState.Stopping

@Immutable
internal data class NavItemAppearance(
    val containerColor: Color,
    val contentColor: Color,
    val scale: Float,
)

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun rememberNavItemAppearance(isSelected: Boolean): NavItemAppearance {
    val motionScheme = MaterialTheme.motionScheme
    val containerColor by animateColorAsState(
        targetValue = if (isSelected) {
            MaterialTheme.colorScheme.primaryContainer
        } else {
            Color.Transparent
        },
        animationSpec = motionScheme.fastEffectsSpec(),
        label = "navItemContainerColor",
    )
    val contentColor by animateColorAsState(
        targetValue = if (isSelected) {
            MaterialTheme.colorScheme.onPrimaryContainer
        } else {
            MaterialTheme.colorScheme.onSurfaceVariant
        },
        animationSpec = motionScheme.fastEffectsSpec(),
        label = "navItemContentColor",
    )
    val scale by animateFloatAsState(
        targetValue = if (isSelected) 1f else 0.94f,
        animationSpec = motionScheme.fastSpatialSpec(),
        label = "navItemPillScale",
    )
    return NavItemAppearance(
        containerColor = containerColor,
        contentColor = contentColor,
        scale = scale,
    )
}

@Immutable
internal data class CaptureCapsuleColors(
    val containerColor: Color,
    val contentColor: Color,
)

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun rememberCaptureCapsuleColors(
    isActive: Boolean,
    isPaused: Boolean,
): CaptureCapsuleColors {
    val semanticColors = LocalSonaSemanticColors.current
    val motionScheme = MaterialTheme.motionScheme
    val containerColor by animateColorAsState(
        targetValue = when {
            isActive && !isPaused -> semanticColors.recording
            isActive && isPaused -> MaterialTheme.colorScheme.tertiaryContainer
            else -> MaterialTheme.colorScheme.primary
        },
        animationSpec = motionScheme.fastEffectsSpec(),
        label = "captureCapsuleBg",
    )
    val contentColor by animateColorAsState(
        targetValue = when {
            isActive && !isPaused -> semanticColors.onRecording
            isActive && isPaused -> MaterialTheme.colorScheme.onTertiaryContainer
            else -> MaterialTheme.colorScheme.onPrimary
        },
        animationSpec = motionScheme.fastEffectsSpec(),
        label = "captureCapsuleFg",
    )
    return CaptureCapsuleColors(
        containerColor = containerColor,
        contentColor = contentColor,
    )
}

@Composable
internal fun RecordingPulseDot(
    isPaused: Boolean,
    color: Color,
    modifier: Modifier = Modifier,
) {
    val pulseAlphaState = if (!isPaused) {
        val transition = rememberInfiniteTransition(label = "capturePulse")
        transition.animateFloat(
            initialValue = 1f,
            targetValue = 0.3f,
            animationSpec = infiniteRepeatable(
                animation = tween(700),
                repeatMode = RepeatMode.Reverse,
            ),
            label = "capturePulseAlpha",
        )
    } else {
        null
    }
    Box(
        modifier = modifier
            .size(10.dp)
            .graphicsLayer { alpha = pulseAlphaState?.value ?: 0.6f }
            .background(color, CircleShape),
    )
}

internal object SonaCreateMenuGeometry {
    fun resolveTargetRect(
        anchorRect: Rect,
        cardWidthPx: Float,
        cardHeightPx: Float,
        placement: SonaCreateMenuPlacement,
        layoutDirection: LayoutDirection,
        viewportWidthPx: Float,
        viewportHeightPx: Float,
        menuGapPx: Float,
        screenEdgePaddingPx: Float,
    ): Rect {
        val maxX = (viewportWidthPx - cardWidthPx - screenEdgePaddingPx)
            .coerceAtLeast(screenEdgePaddingPx)
        val maxY = (viewportHeightPx - cardHeightPx - screenEdgePaddingPx)
            .coerceAtLeast(screenEdgePaddingPx)
        val rawLeft = when (placement) {
            SonaCreateMenuPlacement.ABOVE_END -> if (layoutDirection == LayoutDirection.Rtl) {
                anchorRect.left
            } else {
                anchorRect.right - cardWidthPx
            }
            SonaCreateMenuPlacement.END_TOP -> if (layoutDirection == LayoutDirection.Rtl) {
                anchorRect.left - menuGapPx - cardWidthPx
            } else {
                anchorRect.right + menuGapPx
            }
        }
        val rawTop = when (placement) {
            SonaCreateMenuPlacement.ABOVE_END -> anchorRect.top - menuGapPx - cardHeightPx
            SonaCreateMenuPlacement.END_TOP -> anchorRect.top
        }
        val left = rawLeft.coerceIn(screenEdgePaddingPx, maxX)
        val top = rawTop.coerceIn(screenEdgePaddingPx, maxY)
        return Rect(
            left = left,
            top = top,
            right = left + cardWidthPx,
            bottom = top + cardHeightPx,
        )
    }

    fun interpolateMorphRect(
        anchorRect: Rect,
        targetRect: Rect,
        progress: Float,
        placement: SonaCreateMenuPlacement = SonaCreateMenuPlacement.ABOVE_END,
        layoutDirection: LayoutDirection = LayoutDirection.Ltr,
    ): Rect {
        val detachProgress = when {
            progress <= 0f -> 0f
            progress >= 1f -> progress
            else -> ((progress - 0.12f) / 0.88f).coerceIn(0f, 1f)
        }
        val width = lerp(anchorRect.width, targetRect.width, progress).coerceAtLeast(0f)
        val height = lerp(anchorRect.height, targetRect.height, progress).coerceAtLeast(0f)
        return when (placement) {
            SonaCreateMenuPlacement.ABOVE_END -> {
                val top = lerp(anchorRect.top, targetRect.top, progress)
                val bottom = lerp(anchorRect.bottom, targetRect.bottom, detachProgress)
                    .coerceAtLeast(top)
                val (left, right) = if (layoutDirection == LayoutDirection.Rtl) {
                    val l = lerp(anchorRect.left, targetRect.left, progress)
                    l to (l + width)
                } else {
                    val r = lerp(anchorRect.right, targetRect.right, progress)
                    (r - width) to r
                }
                Rect(
                    left = left,
                    top = top,
                    right = right,
                    bottom = bottom,
                )
            }
            SonaCreateMenuPlacement.END_TOP -> {
                val top = lerp(anchorRect.top, targetRect.top, progress)
                val (left, right) = if (layoutDirection == LayoutDirection.Rtl) {
                    val l = lerp(anchorRect.left, targetRect.left, progress)
                    val r = lerp(anchorRect.right, targetRect.right, detachProgress)
                        .coerceAtLeast(l)
                    l to r
                } else {
                    val l = lerp(anchorRect.left, targetRect.left, detachProgress)
                    val r = lerp(anchorRect.right, targetRect.right, progress)
                        .coerceAtLeast(l)
                    l to r
                }
                Rect(
                    left = left,
                    top = top,
                    right = right,
                    bottom = top + height,
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun SonaCreateMenuOverlay(
    expanded: Boolean,
    morphProgress: Animatable<Float, AnimationVector1D>,
    anchorBoundsInRoot: Rect?,
    placement: SonaCreateMenuPlacement,
    onDismiss: () -> Unit,
    onReopen: () -> Unit,
    onStartLiveRecording: () -> Unit,
    onStartBatchTranscription: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var actionDispatched by remember { mutableStateOf(false) }
    var isPredictiveScrubbing by remember { mutableStateOf(false) }
    val coroutineScope = rememberCoroutineScope()

    LaunchedEffect(expanded) {
        if (expanded) {
            actionDispatched = false
        }
        if (!isPredictiveScrubbing) {
            morphProgress.animateTo(
                targetValue = if (expanded) 1f else 0f,
                animationSpec = if (expanded) {
                    spring(
                        dampingRatio = 0.84f,
                        stiffness = 420f,
                        visibilityThreshold = 0.001f,
                    )
                } else {
                    spring(
                        dampingRatio = 0.92f,
                        stiffness = 580f,
                        visibilityThreshold = 0.001f,
                    )
                },
            )
        }
    }

    LaunchedEffect(placement) {
        if (!expanded) {
            isPredictiveScrubbing = false
            morphProgress.snapTo(0f)
        }
    }

    PredictiveBackHandler(enabled = expanded) { backProgress ->
        isPredictiveScrubbing = true
        try {
            backProgress.collect { backEvent ->
                val scrubbed = (1f - backEvent.progress * 0.65f).coerceIn(0.3f, 1f)
                morphProgress.snapTo(scrubbed)
            }
            isPredictiveScrubbing = false
            onDismiss()
        } catch (_: CancellationException) {
            isPredictiveScrubbing = false
            coroutineScope.launch {
                morphProgress.animateTo(
                    targetValue = 1f,
                    animationSpec = SonaNavMotion.predictiveBackCancelSpringSpec(),
                )
            }
        }
    }

    val progress = morphProgress.value
    val isOverlayActive = expanded || morphProgress.isRunning || progress > 0.002f

    val density = LocalDensity.current
    val layoutDirection = LocalLayoutDirection.current
    var overlayOriginInRoot by remember { mutableStateOf(Offset.Zero) }
    val scrimInteractionSource = remember { MutableInteractionSource() }

    Box(
        modifier = modifier
            .fillMaxSize()
            .onGloballyPositioned { coordinates ->
                overlayOriginInRoot = coordinates.boundsInRoot().topLeft
            },
    ) {
        val relativeAnchor = anchorBoundsInRoot?.translate(
            translateX = -overlayOriginInRoot.x,
            translateY = -overlayOriginInRoot.y,
        )

        if (isOverlayActive && relativeAnchor != null) {
            val clampedProgress = progress.coerceIn(0f, 1f)
            val scrimAlpha = 0.28f * clampedProgress
            val closeDesc = stringResource(R.string.create_menu_close_description)
            val openDesc = stringResource(R.string.create_action_description)

            if (scrimAlpha > 0.001f) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(Color.Black.copy(alpha = scrimAlpha))
                        .then(
                            if (expanded) {
                                Modifier.clickable(
                                    interactionSource = scrimInteractionSource,
                                    indication = null,
                                    onClickLabel = closeDesc,
                                    onClick = onDismiss,
                                )
                            } else {
                                Modifier
                            },
                        ),
                )
            }

            val menuGapPx = with(density) { 12.dp.toPx() }
            val screenEdgePaddingPx = with(density) { 16.dp.roundToPx() }
            val shadowBufferDp = 20.dp
            val shadowBufferPx = with(density) { shadowBufferDp.roundToPx() }
            val idleCornerRadius = when (placement) {
                SonaCreateMenuPlacement.ABOVE_END -> SonaFloatingDockDefaults.IdleCreateCornerRadius
                SonaCreateMenuPlacement.END_TOP -> SonaNavigationRailDefaults.FabCornerRadius
            }
            val expandedCornerRadius = when (placement) {
                SonaCreateMenuPlacement.ABOVE_END -> SonaFloatingDockDefaults.ExpandedCreateCornerRadius
                SonaCreateMenuPlacement.END_TOP -> SonaNavigationRailDefaults.FabCornerRadius
            }
            val anchorElevation = if (placement == SonaCreateMenuPlacement.ABOVE_END) {
                SonaFloatingDockDefaults.Elevation
            } else {
                4.dp
            }
            val primaryColor = MaterialTheme.colorScheme.primary
            val onPrimaryColor = MaterialTheme.colorScheme.onPrimary
            val expandedToggleContainerColor = MaterialTheme.colorScheme.primaryContainer
            val expandedToggleContentColor = MaterialTheme.colorScheme.onPrimaryContainer
            val surfaceContainerHighColor = MaterialTheme.colorScheme.surfaceContainerHigh
            val outlineVariantColor = MaterialTheme.colorScheme.outlineVariant

            val cardAlpha = ((progress - 0.03f) / 0.22f).coerceIn(0f, 1f)
            if (cardAlpha > 0.005f) {
                val contentReveal = ((progress - 0.18f) / 0.65f).coerceIn(0f, 1f)
                val canTriggerMenuItem = !actionDispatched && (expanded || progress > 0.45f)
                val cardCornerRadius = lerp(idleCornerRadius, 24.dp, clampedProgress)
                val borderAlpha = ((progress - 0.28f) / 0.72f).coerceIn(0f, 1f) * 0.45f
                val cardShadowElevation = 8.dp * cardAlpha
                val flowOffsetPx = with(density) { (12.dp * (1f - contentReveal)).toPx() }
                val contentShiftX = when (placement) {
                    SonaCreateMenuPlacement.ABOVE_END -> 0f
                    SonaCreateMenuPlacement.END_TOP ->
                        if (layoutDirection == LayoutDirection.Rtl) flowOffsetPx else -flowOffsetPx
                }
                val contentShiftY = when (placement) {
                    SonaCreateMenuPlacement.ABOVE_END -> flowOffsetPx
                    SonaCreateMenuPlacement.END_TOP -> 0f
                }
                val innerScale = lerp(0.92f, 1f, contentReveal)

                SubcomposeLayout(modifier = Modifier.fillMaxSize()) { constraints ->
                    val maxMenuWidthPx = (constraints.maxWidth - screenEdgePaddingPx * 2)
                        .coerceAtLeast(0)
                    val maxMenuHeightPx = (constraints.maxHeight - screenEdgePaddingPx * 2)
                        .coerceAtLeast(0)
                    val contentPlaceables = subcompose("menuContent") {
                        SonaCreateMenuCardContent(
                            enabled = canTriggerMenuItem,
                            onStartLiveRecording = {
                                if (!actionDispatched) {
                                    actionDispatched = true
                                    onStartLiveRecording()
                                }
                            },
                            onStartBatchTranscription = {
                                if (!actionDispatched) {
                                    actionDispatched = true
                                    onStartBatchTranscription()
                                }
                            },
                            modifier = Modifier.graphicsLayer {
                                alpha = contentReveal
                                scaleX = innerScale
                                scaleY = innerScale
                                translationX = contentShiftX
                                translationY = contentShiftY
                            },
                        )
                    }.map { measurable ->
                        measurable.measure(
                            Constraints(
                                minWidth = 0,
                                maxWidth = maxMenuWidthPx,
                                minHeight = 0,
                                maxHeight = maxMenuHeightPx,
                            ),
                        )
                    }

                    val targetWidthPx = contentPlaceables.maxOfOrNull { it.width }?.toFloat() ?: 0f
                    val targetHeightPx = contentPlaceables.maxOfOrNull { it.height }?.toFloat() ?: 0f
                    val targetRect = SonaCreateMenuGeometry.resolveTargetRect(
                        anchorRect = relativeAnchor,
                        cardWidthPx = targetWidthPx,
                        cardHeightPx = targetHeightPx,
                        placement = placement,
                        layoutDirection = layoutDirection,
                        viewportWidthPx = constraints.maxWidth.toFloat(),
                        viewportHeightPx = constraints.maxHeight.toFloat(),
                        menuGapPx = menuGapPx,
                        screenEdgePaddingPx = screenEdgePaddingPx.toFloat(),
                    )
                    val currentRect = SonaCreateMenuGeometry.interpolateMorphRect(
                        anchorRect = relativeAnchor,
                        targetRect = targetRect,
                        progress = progress,
                        placement = placement,
                        layoutDirection = layoutDirection,
                    )
                    val currentWidthDp = currentRect.width.toDp()
                    val currentHeightDp = currentRect.height.toDp()

                    val chromePlaceables = subcompose("menuChrome") {
                        Surface(
                            modifier = Modifier
                                .padding(shadowBufferDp)
                                .size(width = currentWidthDp, height = currentHeightDp)
                                .graphicsLayer { alpha = cardAlpha },
                            shape = RoundedCornerShape(cardCornerRadius),
                            color = surfaceContainerHighColor,
                            tonalElevation = 4.dp * cardAlpha,
                            shadowElevation = cardShadowElevation,
                            border = if (borderAlpha > 0.01f) {
                                BorderStroke(
                                    width = 0.8.dp,
                                    color = outlineVariantColor.copy(alpha = borderAlpha),
                                )
                            } else {
                                null
                            },
                        ) {}
                    }.map { measurable ->
                        measurable.measure(Constraints())
                    }

                    val contentX = (currentRect.left + (currentRect.width - targetWidthPx) / 2f)
                        .roundToInt()
                    val contentY = (currentRect.top + (currentRect.height - targetHeightPx) / 2f)
                        .roundToInt()
                    val clipShape = object : Shape {
                        override fun createOutline(
                            size: Size,
                            layoutDirection: LayoutDirection,
                            density: Density,
                        ): Outline {
                            val localLeft = currentRect.left - contentX
                            val localTop = currentRect.top - contentY
                            val radiusPx = with(density) { cardCornerRadius.toPx() }
                            return Outline.Rounded(
                                RoundRect(
                                    left = localLeft,
                                    top = localTop,
                                    right = localLeft + currentRect.width,
                                    bottom = localTop + currentRect.height,
                                    cornerRadius = CornerRadius(radiusPx, radiusPx),
                                ),
                            )
                        }
                    }

                    layout(constraints.maxWidth, constraints.maxHeight) {
                        chromePlaceables.forEach { placeable ->
                            placeable.place(
                                x = currentRect.left.roundToInt() - shadowBufferPx,
                                y = currentRect.top.roundToInt() - shadowBufferPx,
                            )
                        }
                        if (contentReveal > 0.005f) {
                            contentPlaceables.forEach { placeable ->
                                placeable.placeWithLayer(x = contentX, y = contentY) {
                                    clip = true
                                    shape = clipShape
                                }
                            }
                        }
                    }
                }
            }

            val anchorWidthDp = with(density) { relativeAnchor.width.toDp() }
            val anchorHeightDp = with(density) { relativeAnchor.height.toDp() }
            val toggleDesc = if (expanded) closeDesc else openDesc
            val buttonRotation = 45f * clampedProgress
            val toggleShape = RoundedCornerShape(
                lerp(idleCornerRadius, expandedCornerRadius, clampedProgress),
            )
            val buttonContainerColor = lerp(
                primaryColor,
                expandedToggleContainerColor,
                clampedProgress,
            )
            val buttonContentColor = lerp(
                onPrimaryColor,
                expandedToggleContentColor,
                clampedProgress,
            )
            val toggleCanClick = expanded || !actionDispatched

            Surface(
                modifier = Modifier
                    .offset {
                        IntOffset(
                            x = relativeAnchor.left.roundToInt(),
                            y = relativeAnchor.top.roundToInt(),
                        )
                    }
                    .size(width = anchorWidthDp, height = anchorHeightDp)
                    .clip(toggleShape)
                    .clickable(
                        enabled = toggleCanClick,
                        role = Role.Button,
                        onClick = {
                            if (expanded) {
                                onDismiss()
                            } else if (!actionDispatched) {
                                onReopen()
                            }
                        },
                    )
                    .semantics { contentDescription = toggleDesc },
                shape = toggleShape,
                color = buttonContainerColor,
                contentColor = buttonContentColor,
                shadowElevation = anchorElevation,
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        imageVector = Icons.Rounded.Add,
                        contentDescription = null,
                        modifier = Modifier
                            .size(24.dp)
                            .graphicsLayer { rotationZ = buttonRotation },
                    )
                }
            }
        }
    }
}

@Composable
private fun SonaCreateMenuCardContent(
    enabled: Boolean,
    onStartLiveRecording: () -> Unit,
    onStartBatchTranscription: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier = modifier
            .widthIn(min = 204.dp, max = 256.dp)
            .padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        SonaCreateMenuItem(
            icon = Icons.Rounded.Mic,
            label = stringResource(R.string.create_option_live_recording),
            badgeContainerColor = MaterialTheme.colorScheme.primaryContainer,
            badgeContentColor = MaterialTheme.colorScheme.onPrimaryContainer,
            enabled = enabled,
            onClick = onStartLiveRecording,
        )
        SonaCreateMenuItem(
            icon = Icons.Rounded.AudioFile,
            label = stringResource(R.string.create_option_batch_transcription),
            badgeContainerColor = MaterialTheme.colorScheme.secondaryContainer,
            badgeContentColor = MaterialTheme.colorScheme.onSecondaryContainer,
            enabled = enabled,
            onClick = onStartBatchTranscription,
        )
    }
}

@Composable
private fun SonaCreateMenuItem(
    icon: ImageVector,
    label: String,
    badgeContainerColor: Color,
    badgeContentColor: Color,
    enabled: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val itemShape = RoundedCornerShape(16.dp)
    Row(
        modifier = modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = 52.dp)
            .clip(itemShape)
            .clickable(
                enabled = enabled,
                interactionSource = interactionSource,
                indication = ripple(bounded = true),
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(
            modifier = Modifier
                .size(36.dp)
                .clip(RoundedCornerShape(12.dp))
                .background(badgeContainerColor),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                tint = badgeContentColor,
                modifier = Modifier.size(20.dp),
            )
        }
        Text(
            text = label,
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.SemiBold,
            color = MaterialTheme.colorScheme.onSurface,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
