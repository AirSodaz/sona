package com.sona.android.app.navigation

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AudioFile
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.window.core.layout.WindowSizeClass
import com.sona.android.app.R
import com.sona.android.app.ui.theme.LocalSonaSemanticColors
import com.sona.android.application.recording.LiveRecordingState

enum class SonaNavigationChromeMode {
    FLOATING_DOCK,
    NAVIGATION_RAIL,
}

enum class SonaDockLayoutMode {
    STANDARD,
    COMPACT_NARROW,
}

internal object SonaAdaptiveNavigationPolicy {
    val RailBreakpointWidth = WindowSizeClass.WIDTH_DP_MEDIUM_LOWER_BOUND.dp
    val NarrowDockIdleThreshold = 410.dp
    val NarrowDockActiveThreshold = 390.dp

    fun resolveChromeMode(windowSizeClass: WindowSizeClass): SonaNavigationChromeMode =
        if (windowSizeClass.isWidthAtLeastBreakpoint(WindowSizeClass.WIDTH_DP_MEDIUM_LOWER_BOUND)) {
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

    fun resolveDockLayoutMode(
        availableWidthDp: Dp,
        fontScale: Float = 1f,
        isActiveRecording: Boolean = false,
    ): SonaDockLayoutMode {
        val safeFontScale = fontScale.coerceAtLeast(1f)
        val effectiveWidthDp = (availableWidthDp.value / safeFontScale).dp
        val threshold = if (isActiveRecording) {
            NarrowDockActiveThreshold
        } else {
            NarrowDockIdleThreshold
        }
        return if (effectiveWidthDp < threshold) {
            SonaDockLayoutMode.COMPACT_NARROW
        } else {
            SonaDockLayoutMode.STANDARD
        }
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

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun ImportAudioQuickButton(
    visible: Boolean,
    onClick: () -> Unit,
    buttonSize: Dp,
    modifier: Modifier = Modifier,
    iconSize: Dp = 22.dp,
    elevation: Dp = SonaFloatingDockDefaults.Elevation,
    enter: EnterTransition? = null,
    exit: ExitTransition? = null,
) {
    val motionScheme = MaterialTheme.motionScheme
    AnimatedVisibility(
        visible = visible,
        enter = enter ?: fadeIn(animationSpec = motionScheme.fastEffectsSpec()),
        exit = exit ?: fadeOut(animationSpec = motionScheme.fastEffectsSpec()),
        modifier = modifier,
    ) {
        val importDesc = stringResource(R.string.file_select_audio)
        Surface(
            modifier = Modifier
                .size(buttonSize)
                .shadow(
                    elevation = elevation,
                    shape = CircleShape,
                    clip = false,
                )
                .clip(CircleShape)
                .clickable(
                    role = Role.Button,
                    onClick = onClick,
                )
                .semantics { contentDescription = importDesc },
            shape = CircleShape,
            color = MaterialTheme.colorScheme.secondaryContainer,
            contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
            border = BorderStroke(
                width = 0.8.dp,
                color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f),
            ),
        ) {
            Box(contentAlignment = Alignment.Center) {
                Icon(
                    imageVector = Icons.Rounded.AudioFile,
                    contentDescription = null,
                    modifier = Modifier.size(iconSize),
                )
            }
        }
    }
}
