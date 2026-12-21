package com.sona.android.app.ui.component

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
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
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.navigation.SonaNavMotion
import com.sona.android.app.ui.liquid.LocalInSonaSheet
import com.sona.android.app.ui.liquid.LocalSonaSurfaceLevel
import com.sona.android.app.ui.liquid.ProvideSonaSurfaceLevel
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.liquid.resolveColor

/**
 * Corner radius, spacing, and alignment tokens modeled after `prism_ui` (`shape.dart`,
 * `metrics.dart`, `list_row.dart`, `glyph_badge.dart`).
 */
object SonaCardDefaults {
    /** `prism_ui` `AppCorner.listGroup = 26`. */
    val CardShape: Shape = RoundedCornerShape(26.dp)
    /** `prism_ui` `AppCorner.md = 16`. */
    val SubGroupShape: Shape = RoundedCornerShape(16.dp)
    val Elevation: Dp = 0.dp
    val DividerThickness: Dp = 0.75.dp

    val RowHorizontalPadding: Dp = 16.dp
    val SingleLineMinHeight: Dp = 50.dp
    val TwoLineMinHeight: Dp = 54.dp

    /** `prism_ui` `listBadgeSize = 30`, `AppCorner.sm = 8`, `listBadgeTitleGap = 12`. */
    val BadgeSize: Dp = 30.dp
    val BadgeCornerRadius: Dp = 8.dp
    val BadgeIconSize: Dp = 18.dp
    val BadgeTitleGap: Dp = 12.dp
    val LeadingIconGap: Dp = 14.dp

    /** Divider start indents aligned precisely to the title ink start. */
    val DividerIndent: Dp = 16.dp
    val DividerIndentWithIcon: Dp = 50.dp
    val DividerIndentWithBadge: Dp = 58.dp

    val SectionGap: Dp = 24.dp
    val HeaderBottomGap: Dp = 6.dp
    val FooterTopGap: Dp = 6.dp

    /** `prism_ui` `ListInsets`: compact (< 400 dp) -> 16 dp, regular/wide (>= 400 dp) -> 20 dp. */
    val CompactHorizontalInset: Dp = 16.dp
    val RegularHorizontalInset: Dp = 20.dp
    const val REGULAR_WIDTH_BREAKPOINT_DP: Int = 400

    fun horizontalInsetForWidthDp(widthDp: Int): Dp =
        if (widthDp >= REGULAR_WIDTH_BREAKPOINT_DP) RegularHorizontalInset else CompactHorizontalInset
}

/**
 * Adaptive page horizontal margin matching `prism_ui` `ListInsets.forWidth`.
 */
@Composable
fun rememberSonaListHorizontalPadding(): Dp {
    val containerWidthPx = LocalWindowInfo.current.containerSize.width
    val widthDp = with(LocalDensity.current) { containerWidthPx.toDp().value.toInt() }
    return SonaCardDefaults.horizontalInsetForWidthDp(widthDp)
}

/**
 * `prism_ui` `PressSurface`-modeled press highlight: smoothly tints row background without
 * scaling bounce or harsh ripple rings.
 */
@Composable
fun Modifier.prismPressHighlight(
    interactionSource: MutableInteractionSource,
    enabled: Boolean = true,
    highlightColor: Color = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.06f),
): Modifier {
    val isPressed by interactionSource.collectIsPressedAsState()
    val overlay by animateColorAsState(
        targetValue = if (isPressed && enabled) highlightColor else Color.Transparent,
        animationSpec = tween(
            durationMillis = SonaLiquidMotion.PRESS_HIGHLIGHT_DURATION_MS,
            easing = FastOutSlowInEasing,
        ),
        label = "prismPressHighlight",
    )
    return background(overlay)
}

/**
 * Compact `30.dp` rounded-square icon badge modeled after `prism_ui` `GlyphBadge`.
 */
@Composable
fun SonaSettingsBadge(
    icon: ImageVector,
    modifier: Modifier = Modifier,
    selected: Boolean = false,
    containerColor: Color = if (selected) {
        MaterialTheme.colorScheme.primary
    } else {
        MaterialTheme.colorScheme.primaryContainer
    },
    contentColor: Color = if (selected) {
        MaterialTheme.colorScheme.onPrimary
    } else {
        MaterialTheme.colorScheme.onPrimaryContainer
    },
) {
    Surface(
        shape = RoundedCornerShape(SonaCardDefaults.BadgeCornerRadius),
        color = containerColor,
        contentColor = contentColor,
        modifier = modifier.size(SonaCardDefaults.BadgeSize),
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                modifier = Modifier.size(SonaCardDefaults.BadgeIconSize),
            )
        }
    }
}

/**
 * Inset-grouped section container with `prism_ui` `26.dp` corner radius and zero tonal elevation,
 * preserving Sona's existing `surfaceContainer` / `SonaSurfaceLevel` hierarchy.
 */
@Composable
fun InsetGroupedCard(
    modifier: Modifier = Modifier,
    shape: Shape = SonaCardDefaults.CardShape,
    containerColor: Color = if (LocalInSonaSheet.current) {
        LocalSonaSurfaceLevel.current.next.resolveColor()
    } else {
        MaterialTheme.colorScheme.surfaceContainer
    },
    elevation: Dp = if (LocalInSonaSheet.current) 0.dp else SonaCardDefaults.Elevation,
    border: BorderStroke? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val nextLevel = if (LocalInSonaSheet.current) {
        LocalSonaSurfaceLevel.current.next
    } else {
        LocalSonaSurfaceLevel.current
    }
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = shape,
        color = containerColor,
        tonalElevation = elevation,
        shadowElevation = 0.dp,
        border = border,
    ) {
        ProvideSonaSurfaceLevel(level = nextLevel) {
            Column(
                modifier = Modifier.fillMaxWidth(),
                content = content,
            )
        }
    }
}

/**
 * Elevated interactive card with tactile press scaling (`0.985f`) and MD3 ripple.
 */
@Composable
fun SonaElevatedCard(
    modifier: Modifier = Modifier,
    onClick: (() -> Unit)? = null,
    enabled: Boolean = true,
    shape: Shape = SonaCardDefaults.CardShape,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainer,
    elevation: Dp = SonaCardDefaults.Elevation,
    border: BorderStroke? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val isPressed by interactionSource.collectIsPressedAsState()

    val scale by animateFloatAsState(
        targetValue = if (isPressed && enabled && onClick != null) 0.985f else 1.0f,
        animationSpec = SonaNavMotion.tactilePressSpringSpec(),
        label = "elevatedCardPressScale",
    )

    Surface(
        modifier = modifier
            .fillMaxWidth()
            .graphicsLayer {
                scaleX = scale
                scaleY = scale
            }
            .then(
                if (onClick != null) {
                    Modifier
                        .clip(shape)
                        .clickable(
                            interactionSource = interactionSource,
                            indication = ripple(bounded = true),
                            enabled = enabled,
                            role = Role.Button,
                            onClick = onClick,
                        )
                } else {
                    Modifier
                },
            ),
        shape = shape,
        color = containerColor,
        tonalElevation = elevation,
        shadowElevation = 0.dp,
        border = border,
    ) {
        Column(
            modifier = Modifier.fillMaxWidth(),
            content = content,
        )
    }
}

/**
 * Two-line grouped list row modeled after `prism_ui` `ListRow`:
 * subtle press highlight (no bounce), crisp title/subtitle hierarchy, and optional leading/trailing slots.
 */
@Composable
fun TwoLineItemRow(
    headline: String,
    modifier: Modifier = Modifier,
    supportingText: String? = null,
    leadingContent: (@Composable () -> Unit)? = null,
    trailingContent: (@Composable () -> Unit)? = null,
    showDefaultTrailingChevron: Boolean = true,
    onClick: (() -> Unit)? = null,
    enabled: Boolean = true,
    leadingGap: Dp = SonaCardDefaults.BadgeTitleGap,
    interactionSource: MutableInteractionSource = remember { MutableInteractionSource() },
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = SonaCardDefaults.TwoLineMinHeight)
            .then(
                if (onClick != null) {
                    Modifier
                        .prismPressHighlight(interactionSource = interactionSource, enabled = enabled)
                        .clickable(
                            interactionSource = interactionSource,
                            indication = null,
                            enabled = enabled,
                            role = Role.Button,
                            onClick = onClick,
                        )
                } else {
                    Modifier
                },
            )
            .padding(horizontal = SonaCardDefaults.RowHorizontalPadding, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        if (leadingContent != null) {
            Box(
                modifier = Modifier.padding(end = leadingGap),
                contentAlignment = Alignment.Center,
            ) {
                leadingContent()
            }
        }

        Column(
            modifier = Modifier
                .weight(1f)
                .padding(vertical = 1.dp),
            verticalArrangement = Arrangement.Center,
        ) {
            Text(
                text = headline,
                style = MaterialTheme.typography.bodyLarge,
                fontWeight = FontWeight.Medium,
                color = if (enabled) {
                    MaterialTheme.colorScheme.onSurface
                } else {
                    MaterialTheme.colorScheme.onSurface.copy(alpha = 0.38f)
                },
            )
            if (!supportingText.isNullOrBlank()) {
                Spacer(modifier = Modifier.height(2.dp))
                Text(
                    text = supportingText,
                    style = MaterialTheme.typography.bodySmall,
                    color = if (enabled) {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.38f)
                    },
                )
            }
        }

        if (trailingContent != null) {
            Box(
                modifier = Modifier.padding(start = 12.dp),
                contentAlignment = Alignment.Center,
            ) {
                trailingContent()
            }
        } else if (showDefaultTrailingChevron && onClick != null) {
            Icon(
                imageVector = Icons.AutoMirrored.Rounded.KeyboardArrowRight,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.55f),
                modifier = Modifier
                    .padding(start = 8.dp)
                    .size(20.dp),
            )
        }
    }
}

/**
 * Neutral section header placed outside above an [InsetGroupedCard], modeled after `prism_ui`
 * `ListHeader`.
 */
@Composable
fun SettingsCategoryHeader(
    title: String,
    modifier: Modifier = Modifier,
    caption: String? = null,
    trailing: (@Composable () -> Unit)? = null,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(
                start = SonaCardDefaults.RowHorizontalPadding,
                end = SonaCardDefaults.RowHorizontalPadding,
                bottom = SonaCardDefaults.HeaderBottomGap,
            ),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                text = title,
                style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            if (!caption.isNullOrBlank()) {
                Text(
                    text = caption,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.85f),
                )
            }
        }
        if (trailing != null) {
            Box(modifier = Modifier.padding(start = 12.dp)) {
                trailing()
            }
        }
    }
}

/**
 * Explanatory footnote placed outside below an [InsetGroupedCard], modeled after `prism_ui`
 * `ListFooter`.
 */
@Composable
fun SettingsSectionFooter(
    text: String,
    modifier: Modifier = Modifier,
) {
    Text(
        text = text,
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = modifier
            .fillMaxWidth()
            .padding(
                start = SonaCardDefaults.RowHorizontalPadding,
                end = SonaCardDefaults.RowHorizontalPadding,
                top = SonaCardDefaults.FooterTopGap,
            ),
    )
}

/**
 * Single-line grouped settings row modeled after `prism_ui` `ListRow`:
 * compact `50.dp` minimum height, subtle background press highlight, optional `30.dp` leading
 * badge/icon, single-line title, muted trailing value, and optional chevron.
 */
@Composable
fun SingleLineSettingRow(
    headline: String,
    modifier: Modifier = Modifier,
    trailingValue: String? = null,
    leadingContent: (@Composable () -> Unit)? = null,
    trailingContent: (@Composable () -> Unit)? = null,
    showDefaultTrailingChevron: Boolean = true,
    onClick: (() -> Unit)? = null,
    enabled: Boolean = true,
    leadingGap: Dp = SonaCardDefaults.BadgeTitleGap,
    interactionSource: MutableInteractionSource = remember { MutableInteractionSource() },
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = SonaCardDefaults.SingleLineMinHeight)
            .then(
                if (onClick != null) {
                    Modifier
                        .prismPressHighlight(interactionSource = interactionSource, enabled = enabled)
                        .clickable(
                            interactionSource = interactionSource,
                            indication = null,
                            enabled = enabled,
                            role = Role.Button,
                            onClick = onClick,
                        )
                } else {
                    Modifier
                },
            )
            .padding(horizontal = SonaCardDefaults.RowHorizontalPadding, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        if (leadingContent != null) {
            Box(
                modifier = Modifier.padding(end = leadingGap),
                contentAlignment = Alignment.Center,
            ) {
                leadingContent()
            }
        }

        Text(
            text = headline,
            style = MaterialTheme.typography.bodyLarge,
            fontWeight = FontWeight.Medium,
            color = if (enabled) {
                MaterialTheme.colorScheme.onSurface
            } else {
                MaterialTheme.colorScheme.onSurface.copy(alpha = 0.38f)
            },
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier
                .weight(1f)
                .padding(end = 12.dp),
        )

        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            if (!trailingValue.isNullOrBlank()) {
                Text(
                    text = trailingValue,
                    style = MaterialTheme.typography.bodyMedium,
                    color = if (enabled) {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.38f)
                    },
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.widthIn(max = 160.dp),
                )
            }
            if (trailingContent != null) {
                trailingContent()
            } else if (showDefaultTrailingChevron && onClick != null) {
                Icon(
                    imageVector = Icons.AutoMirrored.Rounded.KeyboardArrowRight,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.55f),
                    modifier = Modifier.size(20.dp),
                )
            }
        }
    }
}

/**
 * Grouped switch row using the `prism_ui`-modeled [SonaSwitch] and subtle press highlight.
 */
@Composable
fun SingleLineSwitchRow(
    headline: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    supportingText: String? = null,
    leadingContent: (@Composable () -> Unit)? = null,
    enabled: Boolean = true,
) {
    val interactionSource = remember { MutableInteractionSource() }
    Row(
        modifier = modifier
            .fillMaxWidth()
            .defaultMinSize(
                minHeight = if (supportingText.isNullOrBlank()) {
                    SonaCardDefaults.SingleLineMinHeight
                } else {
                    SonaCardDefaults.TwoLineMinHeight
                },
            )
            .prismPressHighlight(interactionSource = interactionSource, enabled = enabled)
            .toggleable(
                value = checked,
                enabled = enabled,
                role = Role.Switch,
                interactionSource = interactionSource,
                indication = null,
                onValueChange = onCheckedChange,
            )
            .padding(
                start = SonaCardDefaults.RowHorizontalPadding,
                end = 12.dp,
                top = 8.dp,
                bottom = 8.dp,
            ),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        if (leadingContent != null) {
            Box(
                modifier = Modifier.padding(end = SonaCardDefaults.BadgeTitleGap),
                contentAlignment = Alignment.Center,
            ) {
                leadingContent()
            }
        }
        Column(
            modifier = Modifier
                .weight(1f)
                .padding(end = 12.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                text = headline,
                style = MaterialTheme.typography.bodyLarge,
                fontWeight = FontWeight.Medium,
                color = if (enabled) {
                    MaterialTheme.colorScheme.onSurface
                } else {
                    MaterialTheme.colorScheme.onSurface.copy(alpha = 0.38f)
                },
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            if (!supportingText.isNullOrBlank()) {
                Text(
                    text = supportingText,
                    style = MaterialTheme.typography.bodySmall,
                    color = if (enabled) {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.38f)
                    },
                )
            }
        }
        SonaSwitch(
            checked = checked,
            onCheckedChange = null,
            enabled = enabled,
        )
    }
}

/**
 * Crisp `0.75.dp` hairline divider aligned to row title ink start, modeled after `prism_ui`
 * `_ListRowSeparator`.
 */
@Composable
fun TwoLineItemDivider(
    modifier: Modifier = Modifier,
    startIndent: Dp = SonaCardDefaults.DividerIndent,
    endIndent: Dp = 0.dp,
    color: Color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f),
) {
    HorizontalDivider(
        modifier = modifier.padding(start = startIndent, end = endIndent),
        thickness = SonaCardDefaults.DividerThickness,
        color = color,
    )
}
