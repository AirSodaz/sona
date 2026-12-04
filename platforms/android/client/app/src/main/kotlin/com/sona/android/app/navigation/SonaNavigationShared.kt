package com.sona.android.app.navigation

import androidx.activity.compose.BackHandler
import androidx.compose.animation.animateColor
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Transition
import androidx.compose.animation.core.animateDp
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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.window.core.layout.WindowSizeClass
import com.sona.android.app.R
import com.sona.android.app.ui.theme.LocalSonaSemanticColors
import com.sona.android.application.recording.LiveRecordingState
import kotlin.math.roundToInt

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
    isMenuExpanded: Boolean = false,
): CaptureCapsuleColors {
    val semanticColors = LocalSonaSemanticColors.current
    val motionScheme = MaterialTheme.motionScheme
    val containerColor by animateColorAsState(
        targetValue = when {
            isActive && !isPaused -> semanticColors.recording
            isActive && isPaused -> MaterialTheme.colorScheme.tertiaryContainer
            isMenuExpanded -> MaterialTheme.colorScheme.secondaryContainer
            else -> MaterialTheme.colorScheme.primary
        },
        animationSpec = motionScheme.fastEffectsSpec(),
        label = "captureCapsuleBg",
    )
    val contentColor by animateColorAsState(
        targetValue = when {
            isActive && !isPaused -> semanticColors.onRecording
            isActive && isPaused -> MaterialTheme.colorScheme.onTertiaryContainer
            isMenuExpanded -> MaterialTheme.colorScheme.onSecondaryContainer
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

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun SonaCreateMenuOverlay(
    transition: Transition<Boolean>,
    anchorBoundsInRoot: Rect?,
    placement: SonaCreateMenuPlacement,
    onDismiss: () -> Unit,
    onStartLiveRecording: () -> Unit,
    onStartBatchTranscription: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val expanded = transition.targetState
    val isOverlayActive = transition.currentState || transition.targetState
    BackHandler(enabled = expanded, onBack = onDismiss)

    val motionScheme = MaterialTheme.motionScheme
    val density = LocalDensity.current
    var overlayOriginInRoot by remember { mutableStateOf(Offset.Zero) }
    val scrimInteractionSource = remember { MutableInteractionSource() }

    val scrimAlpha by transition.animateFloat(
        transitionSpec = { motionScheme.fastEffectsSpec() },
        label = "createMenuScrimAlpha",
    ) { isExpanded ->
        if (isExpanded) 0.28f else 0f
    }
    val menuScale by transition.animateFloat(
        transitionSpec = {
            if (targetState) {
                spring(
                    dampingRatio = 0.82f,
                    stiffness = 750f,
                    visibilityThreshold = 0.005f,
                )
            } else {
                spring(
                    dampingRatio = 0.95f,
                    stiffness = 1400f,
                    visibilityThreshold = 0.01f,
                )
            }
        },
        label = "createMenuScale",
    ) { isExpanded ->
        if (isExpanded) 1f else 0.5f
    }
    val menuAlpha by transition.animateFloat(
        transitionSpec = { motionScheme.fastEffectsSpec() },
        label = "createMenuAlpha",
    ) { isExpanded ->
        if (isExpanded) 1f else 0f
    }
    val menuOffsetDp by transition.animateDp(
        transitionSpec = {
            if (targetState) {
                spring(
                    dampingRatio = 0.82f,
                    stiffness = 750f,
                    visibilityThreshold = 0.5.dp,
                )
            } else {
                spring(
                    dampingRatio = 0.95f,
                    stiffness = 1400f,
                    visibilityThreshold = 0.5.dp,
                )
            }
        },
        label = "createMenuSlideOffset",
    ) { isExpanded ->
        if (isExpanded) 0.dp else 20.dp
    }
    val buttonRotation by transition.animateFloat(
        transitionSpec = {
            spring(
                dampingRatio = 0.82f,
                stiffness = 1000f,
                visibilityThreshold = 0.5f,
            )
        },
        label = "createToggleRotation",
    ) { isExpanded ->
        if (isExpanded) 45f else 0f
    }
    val buttonCornerRadius by transition.animateDp(
        transitionSpec = {
            spring(
                dampingRatio = 0.85f,
                stiffness = 1000f,
                visibilityThreshold = 0.5.dp,
            )
        },
        label = "createToggleCorner",
    ) { isExpanded ->
        when (placement) {
            SonaCreateMenuPlacement.ABOVE_END -> if (isExpanded) 20.dp else 28.dp
            SonaCreateMenuPlacement.END_TOP -> 18.dp
        }
    }
    val buttonContainerColor by transition.animateColor(
        transitionSpec = { motionScheme.fastEffectsSpec() },
        label = "createToggleContainerColor",
    ) { isExpanded ->
        if (isExpanded) {
            MaterialTheme.colorScheme.secondaryContainer
        } else {
            MaterialTheme.colorScheme.primary
        }
    }
    val buttonContentColor by transition.animateColor(
        transitionSpec = { motionScheme.fastEffectsSpec() },
        label = "createToggleContentColor",
    ) { isExpanded ->
        if (isExpanded) {
            MaterialTheme.colorScheme.onSecondaryContainer
        } else {
            MaterialTheme.colorScheme.onPrimary
        }
    }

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
                                    onClick = onDismiss,
                                )
                            } else {
                                Modifier
                            },
                        ),
                )
            }

            val anchorWidthDp = with(density) { relativeAnchor.width.toDp() }
            val anchorHeightDp = with(density) { relativeAnchor.height.toDp() }
            val menuGapPx = with(density) { 12.dp.roundToPx() }
            val screenEdgePaddingPx = with(density) { 16.dp.roundToPx() }
            // Reserve padding inside the graphicsLayer so Surface shadow is never clipped during fade/scale.
            val shadowBufferDp = 20.dp
            val shadowBufferPx = with(density) { shadowBufferDp.roundToPx() }
            val safeMenuAlpha = menuAlpha.coerceIn(0f, 1f)
            val safeMenuScale = menuScale.coerceAtLeast(0.01f)
            val menuSlidePx = with(density) { menuOffsetDp.toPx() }

            if (safeMenuAlpha > 0.005f) {
                Box(
                    modifier = Modifier
                        .layout { measurable, constraints ->
                            val looseConstraints = constraints.copy(minWidth = 0, minHeight = 0)
                            val placeable = measurable.measure(looseConstraints)
                            val visualWidth = (placeable.width - shadowBufferPx * 2).coerceAtLeast(0)
                            val visualHeight = (placeable.height - shadowBufferPx * 2).coerceAtLeast(0)
                            val maxVisualX = (constraints.maxWidth - visualWidth - screenEdgePaddingPx)
                                .coerceAtLeast(screenEdgePaddingPx)
                            val maxVisualY = (constraints.maxHeight - visualHeight - screenEdgePaddingPx)
                                .coerceAtLeast(screenEdgePaddingPx)
                            val targetVisualX = when (placement) {
                                SonaCreateMenuPlacement.ABOVE_END ->
                                    (relativeAnchor.right.roundToInt() - visualWidth)
                                SonaCreateMenuPlacement.END_TOP ->
                                    (relativeAnchor.right.roundToInt() + menuGapPx)
                            }.coerceIn(screenEdgePaddingPx, maxVisualX)
                            val targetVisualY = when (placement) {
                                SonaCreateMenuPlacement.ABOVE_END ->
                                    (relativeAnchor.top.roundToInt() - visualHeight - menuGapPx)
                                SonaCreateMenuPlacement.END_TOP ->
                                    relativeAnchor.top.roundToInt()
                            }.coerceIn(screenEdgePaddingPx, maxVisualY)
                            layout(constraints.maxWidth, constraints.maxHeight) {
                                placeable.place(
                                    x = targetVisualX - shadowBufferPx,
                                    y = targetVisualY - shadowBufferPx,
                                )
                            }
                        }
                        .graphicsLayer {
                            alpha = safeMenuAlpha
                            scaleX = safeMenuScale
                            scaleY = safeMenuScale
                            when (placement) {
                                SonaCreateMenuPlacement.ABOVE_END -> {
                                    transformOrigin = TransformOrigin(0.84f, 0.92f)
                                    translationY = menuSlidePx
                                }
                                SonaCreateMenuPlacement.END_TOP -> {
                                    transformOrigin = TransformOrigin(0.08f, 0.2f)
                                    translationX = -menuSlidePx
                                }
                            }
                        }
                        .padding(shadowBufferDp),
                ) {
                    SonaCreateMenuCard(
                        shadowElevation = (8f * safeMenuAlpha).dp,
                        onStartLiveRecording = onStartLiveRecording,
                        onStartBatchTranscription = onStartBatchTranscription,
                    )
                }
            }

            val toggleDesc = stringResource(
                if (expanded) R.string.create_menu_close_description else R.string.create_action_description,
            )
            val toggleShape = RoundedCornerShape(buttonCornerRadius)
            val toggleElevation = if (placement == SonaCreateMenuPlacement.ABOVE_END) {
                SonaFloatingDockDefaults.Elevation
            } else {
                4.dp
            }

            Surface(
                modifier = Modifier
                    .offset {
                        IntOffset(
                            x = relativeAnchor.left.roundToInt(),
                            y = relativeAnchor.top.roundToInt(),
                        )
                    }
                    .size(width = anchorWidthDp, height = anchorHeightDp)
                    .then(
                        if (expanded) {
                            Modifier
                                .clip(toggleShape)
                                .clickable(
                                    role = Role.Button,
                                    onClick = onDismiss,
                                )
                                .semantics { contentDescription = toggleDesc }
                        } else {
                            Modifier
                        },
                    ),
                shape = toggleShape,
                color = buttonContainerColor,
                contentColor = buttonContentColor,
                shadowElevation = toggleElevation,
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
private fun SonaCreateMenuCard(
    shadowElevation: Dp,
    onStartLiveRecording: () -> Unit,
    onStartBatchTranscription: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val cardShape = RoundedCornerShape(24.dp)
    Surface(
        modifier = modifier.widthIn(min = 204.dp, max = 256.dp),
        shape = cardShape,
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        tonalElevation = 4.dp,
        shadowElevation = shadowElevation,
        border = BorderStroke(
            width = 0.8.dp,
            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f),
        ),
    ) {
        Column(
            modifier = Modifier.padding(8.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            SonaCreateMenuItem(
                icon = Icons.Rounded.Mic,
                label = stringResource(R.string.create_option_live_recording),
                badgeContainerColor = MaterialTheme.colorScheme.primaryContainer,
                badgeContentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                onClick = onStartLiveRecording,
            )
            SonaCreateMenuItem(
                icon = Icons.Rounded.AudioFile,
                label = stringResource(R.string.create_option_batch_transcription),
                badgeContainerColor = MaterialTheme.colorScheme.secondaryContainer,
                badgeContentColor = MaterialTheme.colorScheme.onSecondaryContainer,
                onClick = onStartBatchTranscription,
            )
        }
    }
}

@Composable
private fun SonaCreateMenuItem(
    icon: ImageVector,
    label: String,
    badgeContainerColor: Color,
    badgeContentColor: Color,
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
