package com.sona.android.app.ui.liquid

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex

/**
 * M3 Expressive connected button bar modeled after FlClash's `ConnectedButtonBar` /
 * `ConnectedButtonGroup`: outer corners stay pill-rounded, inner corners tighten, and selecting
 * a segment smoothly morphs all of its corners into a standalone pill while using theme
 * `primary` / `onPrimary` contrast and elastic liquid press deformation.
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
    var lastPressedIndex by remember { mutableIntStateOf(selectedIndex) }
    val compactDensity = items.size >= 4
    val itemHorizontalPadding = if (compactDensity) 4.dp else 8.dp
    val labelStyle = if (compactDensity) {
        MaterialTheme.typography.labelMedium
    } else {
        MaterialTheme.typography.labelLarge
    }
    val unselectedContainer = MaterialTheme.colorScheme.surfaceContainerHigh
    val selectedContainer = MaterialTheme.colorScheme.primary
    val unselectedContent = MaterialTheme.colorScheme.onSurfaceVariant
    val selectedContent = MaterialTheme.colorScheme.onPrimary

    Row(
        modifier = modifier
            .fillMaxWidth()
            .height(44.dp)
            .selectableGroup()
            .graphicsLayer { alpha = if (enabled) 1f else 0.50f },
        horizontalArrangement = Arrangement.spacedBy(3.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        items.forEachIndexed { index, item ->
            val isSelected = index == selectedIndex
            val selectProgressState = animateFloatAsState(
                targetValue = if (isSelected) 1f else 0f,
                animationSpec = SonaLiquidMotion.connectedMorphSpec(),
                label = "connectedSegmentMorph",
            )
            val segmentShape = remember(index, items.size) {
                object : Shape {
                    override fun createOutline(
                        size: Size,
                        layoutDirection: LayoutDirection,
                        density: Density,
                    ): Outline {
                        val corners = SonaLiquidMotion.computeConnectedSegmentCorners(
                            index = index,
                            count = items.size,
                            selectedProgress = selectProgressState.value,
                            outerRadiusDp = 22f,
                            innerRadiusDp = 10f,
                        )
                        val startRadiusPx = with(density) { corners.startDp.dp.toPx() }
                        val endRadiusPx = with(density) { corners.endDp.dp.toPx() }
                        val leftRadius = if (layoutDirection == LayoutDirection.Rtl) endRadiusPx else startRadiusPx
                        val rightRadius = if (layoutDirection == LayoutDirection.Rtl) startRadiusPx else endRadiusPx
                        return Outline.Rounded(
                            RoundRect(
                                left = 0f,
                                top = 0f,
                                right = size.width,
                                bottom = size.height,
                                topLeftCornerRadius = CornerRadius(leftRadius, leftRadius),
                                bottomLeftCornerRadius = CornerRadius(leftRadius, leftRadius),
                                topRightCornerRadius = CornerRadius(rightRadius, rightRadius),
                                bottomRightCornerRadius = CornerRadius(rightRadius, rightRadius),
                            ),
                        )
                    }
                }
            }
            val label = labelProvider(item)

            Box(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .zIndex(if (index == lastPressedIndex) 1f else 0f)
                    .liquidElasticPress(
                        enabled = enabled,
                        maxGrowth = 12.dp,
                        onPressStart = { lastPressedIndex = index },
                    )
                    .graphicsLayer {
                        clip = true
                        shape = segmentShape
                    }
                    .drawBehind {
                        drawRect(
                            lerp(
                                unselectedContainer,
                                selectedContainer,
                                selectProgressState.value,
                            ),
                        )
                    }
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = ripple(bounded = true),
                        enabled = enabled,
                        role = Role.Tab,
                        onClick = { if (!isSelected) onItemSelected(item) },
                    )
                    .semantics { selected = isSelected }
                    .padding(horizontal = itemHorizontalPadding),
                contentAlignment = Alignment.Center,
            ) {
                LiquidSegmentLabel(
                    label = label,
                    textStyle = labelStyle,
                    progressProvider = { selectProgressState.value },
                    unselectedContent = unselectedContent,
                    selectedContent = selectedContent,
                )
            }
        }
    }
}

@Composable
private fun LiquidSegmentLabel(
    label: String,
    textStyle: TextStyle,
    progressProvider: () -> Float,
    unselectedContent: Color,
    selectedContent: Color,
) {
    Text(
        text = label,
        style = textStyle,
        fontWeight = FontWeight.SemiBold,
        color = lerp(unselectedContent, selectedContent, progressProvider()),
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
}
