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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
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
    val unselectedContainer = MaterialTheme.colorScheme.surfaceContainerHigh
    val selectedContainer = MaterialTheme.colorScheme.primary
    val unselectedContent = MaterialTheme.colorScheme.onSurfaceVariant
    val selectedContent = MaterialTheme.colorScheme.onPrimary

    Row(
        modifier = modifier
            .fillMaxWidth()
            .height(44.dp)
            .graphicsLayer { alpha = if (enabled) 1f else 0.50f },
        horizontalArrangement = Arrangement.spacedBy(3.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        items.forEachIndexed { index, item ->
            val isSelected = index == selectedIndex
            val selectProgress by animateFloatAsState(
                targetValue = if (isSelected) 1f else 0f,
                animationSpec = SonaLiquidMotion.connectedMorphSpec(),
                label = "connectedSegmentMorph",
            )
            val corners = SonaLiquidMotion.computeConnectedSegmentCorners(
                index = index,
                count = items.size,
                selectedProgress = selectProgress,
                outerRadiusDp = 22f,
                innerRadiusDp = 10f,
            )
            val shape = RoundedCornerShape(
                topStart = corners.startDp.dp,
                bottomStart = corners.startDp.dp,
                topEnd = corners.endDp.dp,
                bottomEnd = corners.endDp.dp,
            )
            val backgroundColor = lerp(unselectedContainer, selectedContainer, selectProgress)
            val textColor = lerp(unselectedContent, selectedContent, selectProgress)
            val label = labelProvider(item)

            Surface(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .zIndex(if (index == lastPressedIndex) 1f else 0f)
                    .liquidElasticPress(
                        enabled = enabled,
                        maxGrowth = 12.dp,
                        onPressStart = { lastPressedIndex = index },
                    ),
                shape = shape,
                color = backgroundColor,
                contentColor = textColor,
            ) {
                Box(
                    modifier = Modifier
                        .clip(shape)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = ripple(bounded = true),
                            enabled = enabled,
                            role = Role.Tab,
                            onClick = { if (!isSelected) onItemSelected(item) },
                        )
                        .semantics { selected = isSelected }
                        .padding(horizontal = 8.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = label,
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = FontWeight.SemiBold,
                        color = textColor,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}
