package com.sona.android.app.ui.liquid

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.ui.component.prismPressHighlight
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Lucide

/**
 * Shared geometry and motion tokens for vertical large option cards inside [SonaSnapSheet].
 *
 * Modeled after `prism_ui`'s `Card(fillsSelection = true)` and `ElasticPress` (`card.dart`,
 * `navigation_dock.dart`), aligned visually with [LiquidChip].
 */
object SonaSheetOptionDefaults {
    val CornerRadius: Dp = 18.dp
    val Shape: Shape = RoundedCornerShape(CornerRadius)
    val MinHeight: Dp = 54.dp
    val HorizontalPadding: Dp = 16.dp
    val VerticalPadding: Dp = 12.dp
    val ItemSpacing: Dp = 8.dp
    val PressMaxGrowth: Dp = 10.dp
}

/**
 * Unified vertical large option / action card for bottom sheets:
 * - Selected state uses full color inversion (`primary` fill + `onPrimary` text/icons,
 *   `onPrimary` at 78% alpha for supporting text).
 * - Unselected state sits cleanly on [raisedSonaSurfaceColor] with no outline stroke.
 * - Press interaction uses [liquidElasticPress] (elastic swell + rubber-band finger follow,
 *   cancelling seamlessly when a parent scrollable takes over) paired with a subtle surface
 *   press highlight instead of a circular Material ripple.
 */
@Composable
fun SonaSheetOptionCard(
    title: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
    subtitleMaxLines: Int = 2,
    selected: Boolean = false,
    selectableRole: Boolean = true,
    enabled: Boolean = true,
    showCheckmark: Boolean = selected,
    leadingContent: (@Composable () -> Unit)? = null,
    trailingContent: (@Composable RowScope.() -> Unit)? = null,
) {
    val colorScheme = MaterialTheme.colorScheme
    val interactionSource = remember { MutableInteractionSource() }
    val haptic = LocalHapticFeedback.current
    val unselectedContainer = raisedSonaSurfaceColor()

    val targetContainer = if (selected) colorScheme.primary else unselectedContainer
    val targetContent = if (selected) {
        if (enabled) colorScheme.onPrimary else colorScheme.onPrimary.copy(alpha = 0.45f)
    } else {
        if (enabled) colorScheme.onSurface else colorScheme.onSurface.copy(alpha = 0.38f)
    }
    val targetSupporting = if (selected) {
        if (enabled) colorScheme.onPrimary.copy(alpha = 0.78f) else colorScheme.onPrimary.copy(alpha = 0.38f)
    } else {
        if (enabled) colorScheme.onSurfaceVariant else colorScheme.onSurfaceVariant.copy(alpha = 0.38f)
    }

    val containerColor by animateColorAsState(
        targetValue = targetContainer,
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "sheetOptionCardBg",
    )
    val contentColor by animateColorAsState(
        targetValue = targetContent,
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "sheetOptionCardFg",
    )
    val supportingColor by animateColorAsState(
        targetValue = targetSupporting,
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "sheetOptionCardSubFg",
    )

    val pressHighlightColor = if (selected) {
        colorScheme.onPrimary.copy(alpha = 0.12f)
    } else {
        colorScheme.onSurface.copy(alpha = 0.06f)
    }

    val nextLevel = if (LocalInSonaSheet.current) {
        LocalSonaSurfaceLevel.current.next
    } else {
        LocalSonaSurfaceLevel.current
    }

    val handleClick: () -> Unit = {
        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
        onClick()
    }
    val interactionModifier = if (selectableRole) {
        Modifier.selectable(
            selected = selected,
            enabled = enabled,
            role = Role.RadioButton,
            interactionSource = interactionSource,
            indication = null,
            onClick = handleClick,
        )
    } else {
        Modifier.clickable(
            enabled = enabled,
            role = Role.Button,
            interactionSource = interactionSource,
            indication = null,
            onClick = handleClick,
        )
    }

    Surface(
        modifier = modifier
            .fillMaxWidth()
            .liquidElasticPress(
                enabled = enabled,
                maxGrowth = SonaSheetOptionDefaults.PressMaxGrowth,
            )
            .clip(SonaSheetOptionDefaults.Shape)
            .then(interactionModifier),
        shape = SonaSheetOptionDefaults.Shape,
        color = containerColor,
        contentColor = contentColor,
        tonalElevation = 0.dp,
        shadowElevation = 0.dp,
        border = null,
    ) {
        ProvideSonaSurfaceLevel(level = nextLevel) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .prismPressHighlight(
                        interactionSource = interactionSource,
                        enabled = enabled,
                        highlightColor = pressHighlightColor,
                    )
                    .defaultMinSize(minHeight = SonaSheetOptionDefaults.MinHeight)
                    .padding(
                        horizontal = SonaSheetOptionDefaults.HorizontalPadding,
                        vertical = SonaSheetOptionDefaults.VerticalPadding,
                    ),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (leadingContent != null) {
                    Box(contentAlignment = Alignment.Center) {
                        leadingContent()
                    }
                    Spacer(Modifier.width(12.dp))
                }

                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    Text(
                        text = title,
                        style = MaterialTheme.typography.bodyLarge,
                        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                        color = contentColor,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (!subtitle.isNullOrBlank()) {
                        Text(
                            text = subtitle,
                            style = MaterialTheme.typography.bodySmall,
                            color = supportingColor,
                            maxLines = subtitleMaxLines,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }

                if (trailingContent != null) {
                    Spacer(Modifier.width(8.dp))
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(2.dp),
                        content = trailingContent,
                    )
                }

                if (showCheckmark && selected) {
                    Spacer(Modifier.width(if (trailingContent != null) 4.dp else 12.dp))
                    Icon(
                        imageVector = Lucide.Check,
                        contentDescription = null,
                        tint = LocalContentColor.current,
                        modifier = Modifier.size(20.dp),
                    )
                }
            }
        }
    }
}
