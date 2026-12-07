package com.sona.android.app.ui.liquid

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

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
        Column(content = content)
    }
}

/**
 * Fluid tonal pill chip with FlClash-inspired inverted active contrast, tactile press spring,
 * optional icons, optional count badge, and optional long-click.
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
    leadingIcon: (@Composable () -> Unit)? = null,
    trailingIcon: (@Composable () -> Unit)? = null,
    role: Role = Role.Tab,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val containerColor by animateColorAsState(
        targetValue = if (selected) {
            MaterialTheme.colorScheme.inverseSurface
        } else {
            MaterialTheme.colorScheme.surfaceContainerLow
        },
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "liquidChipBg",
    )
    val contentColor by animateColorAsState(
        targetValue = if (selected) {
            MaterialTheme.colorScheme.inverseOnSurface
        } else {
            MaterialTheme.colorScheme.onSurfaceVariant
        },
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "liquidChipFg",
    )

    Surface(
        shape = CircleShape,
        color = containerColor,
        contentColor = contentColor,
        border = if (selected) {
            null
        } else {
            BorderStroke(
                width = 0.8.dp,
                color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.36f),
            )
        },
        modifier = modifier
            .graphicsLayer { alpha = if (enabled) 1f else 0.45f }
            .liquidPressFeedback(
                interactionSource = interactionSource,
                enabled = enabled,
                pressedScale = 0.96f,
            )
            .clip(CircleShape)
            .combinedClickable(
                interactionSource = interactionSource,
                indication = ripple(bounded = true),
                enabled = enabled,
                role = role,
                onClick = onClick,
                onLongClick = onLongClick,
            ),
    ) {
        val showCount = count != null && count > 0
        Row(
            modifier = Modifier.padding(
                start = if (leadingIcon != null) 10.dp else 14.dp,
                end = if (trailingIcon != null || showCount) 10.dp else 14.dp,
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
                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (showCount) {
                Surface(
                    shape = RoundedCornerShape(10.dp),
                    color = if (selected) {
                        contentColor.copy(alpha = 0.16f)
                    } else {
                        MaterialTheme.colorScheme.surfaceContainerHighest
                    },
                    contentColor = contentColor,
                ) {
                    Text(
                        text = "$count",
                        style = MaterialTheme.typography.labelSmall,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                    )
                }
            }
            if (trailingIcon != null) {
                Box(contentAlignment = Alignment.Center) {
                    trailingIcon()
                }
            }
        }
    }
}
