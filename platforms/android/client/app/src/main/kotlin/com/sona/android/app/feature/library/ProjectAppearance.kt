package com.sona.android.app.feature.library

import androidx.annotation.StringRes
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Code
import com.composables.icons.lucide.FileText
import com.composables.icons.lucide.Folder
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Mic
import com.composables.icons.lucide.Pipette
import com.sona.android.app.R
import com.sona.android.app.ui.liquid.LocalSonaSurfaceLevel
import com.sona.android.app.ui.liquid.SonaColorPaletteMath
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.liquid.SonaSurfaceLevel
import com.sona.android.app.ui.liquid.liquidElasticPress
import com.sona.android.app.ui.liquid.resolveColor
import com.sona.android.application.library.ProjectRecord

// Stored identifiers and presets match desktop `IconPicker.tsx` and `constants/colors.ts`.
// Unknown icons (such as desktop-synced emojis) and custom hex colors remain untouched unless changed.
internal const val DEFAULT_PROJECT_ICON = "system:folder"
internal const val DEFAULT_PROJECT_COLOR = "#78716C"

internal val PROJECT_COLOR_PRESETS = listOf(
    "#F4F3EF",
    "#1E1E21",
    "#78716C",
    "#5B82E8",
    "#4EC39D",
    "#E2A03F",
    "#C96F6B",
)

private val CUSTOM_RAINBOW_SWATCH_COLORS = listOf(
    Color(0xFFC96F6B),
    Color(0xFFE2A03F),
    Color(0xFF4EC39D),
    Color(0xFF5B82E8),
    Color(0xFF8C78B8),
    Color(0xFFC96F6B),
)

internal data class ProjectSystemIconOption(
    val id: String,
    @StringRes val labelRes: Int,
    val image: ImageVector,
)

internal val PROJECT_SYSTEM_ICONS = listOf(
    ProjectSystemIconOption(
        id = "system:folder",
        labelRes = R.string.project_icon_folder,
        image = Lucide.Folder,
    ),
    ProjectSystemIconOption(
        id = "system:mic",
        labelRes = R.string.project_icon_mic,
        image = Lucide.Mic,
    ),
    ProjectSystemIconOption(
        id = "system:file",
        labelRes = R.string.project_icon_file,
        image = Lucide.FileText,
    ),
    ProjectSystemIconOption(
        id = "system:code",
        labelRes = R.string.project_icon_code,
        image = Lucide.Code,
    ),
)

internal fun isKnownSystemProjectIcon(icon: String): Boolean {
    val effective = icon.ifBlank { DEFAULT_PROJECT_ICON }
    return PROJECT_SYSTEM_ICONS.any { it.id == effective }
}

internal fun parseProjectColorArgb(value: String): Int =
    SonaColorPaletteMath.parseHexRgb(value)
        ?: SonaColorPaletteMath.parseHexRgb(DEFAULT_PROJECT_COLOR)
        ?: 0xFF78716C.toInt()

internal fun normalizeProjectColorHex(value: String): String =
    SonaColorPaletteMath.formatHexRgb(parseProjectColorArgb(value), includeHash = true)

internal fun isCustomProjectColor(value: String): Boolean {
    val parsed = SonaColorPaletteMath.parseHexRgb(value) ?: return false
    val normalized = SonaColorPaletteMath.formatHexRgb(parsed, includeHash = true)
    return PROJECT_COLOR_PRESETS.none { it.equals(normalized, ignoreCase = true) }
}

internal fun projectTint(value: String): Color = Color(parseProjectColorArgb(value))

@Composable
internal fun ProjectVisual(
    project: ProjectRecord,
    modifier: Modifier = Modifier,
    iconSize: Dp = 20.dp,
) {
    ProjectVisual(
        icon = project.icon,
        colorHex = project.color,
        modifier = modifier,
        iconSize = iconSize,
    )
}

@Composable
internal fun ProjectVisual(
    icon: String,
    colorHex: String,
    modifier: Modifier = Modifier,
    iconSize: Dp = 20.dp,
) {
    if (icon.isNotBlank() && !icon.startsWith("system:")) {
        Box(
            modifier = modifier.size(iconSize),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = icon,
                maxLines = 1,
                style = MaterialTheme.typography.titleMedium,
            )
        }
    } else {
        ProjectGlyph(
            id = icon,
            color = projectTint(colorHex),
            modifier = modifier,
            size = iconSize,
        )
    }
}

@Composable
private fun ProjectGlyph(
    id: String,
    color: Color,
    modifier: Modifier = Modifier,
    size: Dp = 20.dp,
) {
    val image = when (id) {
        "system:mic" -> Lucide.Mic
        "system:file" -> Lucide.FileText
        "system:code" -> Lucide.Code
        else -> Lucide.Folder
    }
    Icon(
        imageVector = image,
        contentDescription = null,
        tint = color,
        modifier = modifier.size(size),
    )
}

/**
 * Tinted rounded badge for project previews that automatically protects icon legibility when
 * the chosen project color is very close in luminance to the enclosing surface (such as
 * `#F4F3EF` in light mode or `#1E1E21` in dark mode).
 */
@Composable
internal fun ProjectIconBadge(
    icon: String,
    colorHex: String,
    modifier: Modifier = Modifier,
    badgeSize: Dp = 46.dp,
    iconSize: Dp = 22.dp,
    cornerRadius: Dp = 14.dp,
) {
    val tintArgb = parseProjectColorArgb(colorHex)
    val tintColor = Color(tintArgb)
    val enclosingSurfaceColor = LocalSonaSurfaceLevel.current.resolveColor()
    val tintedContainerColor = tintColor.copy(alpha = 0.14f).compositeOver(enclosingSurfaceColor)
    val lowContrast = SonaColorPaletteMath.needsContrastBacking(
        foregroundArgb = tintArgb,
        backgroundArgb = tintedContainerColor.toArgb(),
    )

    val containerColor = when {
        lowContrast && SonaColorPaletteMath.isLightColor(tintArgb) -> Color(0xFF2B2B30)
        lowContrast -> Color(0xFFE7E5E0)
        else -> tintColor.copy(alpha = 0.14f)
    }
    val borderColor = when {
        lowContrast -> MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.55f)
        else -> tintColor.copy(alpha = 0.30f)
    }

    Surface(
        modifier = modifier.size(badgeSize),
        shape = RoundedCornerShape(cornerRadius),
        color = containerColor,
        border = BorderStroke(1.dp, borderColor),
    ) {
        Box(contentAlignment = Alignment.Center) {
            ProjectVisual(
                icon = icon,
                colorHex = colorHex,
                iconSize = iconSize,
            )
        }
    }
}

@Composable
internal fun ProjectIconSelector(
    icon: String,
    colorHex: String,
    onIconSelected: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val haptic = LocalHapticFeedback.current
    val effectiveSelectedId = if (icon.isBlank()) DEFAULT_PROJECT_ICON else icon
    val tintArgb = parseProjectColorArgb(colorHex)
    val tintColor = Color(tintArgb)
    val enclosingSurfaceColor = LocalSonaSurfaceLevel.current.resolveColor()
    val tileUnselectedBg = SonaSurfaceLevel.Block.resolveColor()
    val tileSelectedBg = MaterialTheme.colorScheme.primaryContainer
        .copy(alpha = 0.65f)
        .compositeOver(enclosingSurfaceColor)

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (icon.isNotBlank() && !isKnownSystemProjectIcon(icon)) {
            Text(
                text = stringResource(R.string.project_synced_icon_preserved),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .selectableGroup(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            PROJECT_SYSTEM_ICONS.forEach { option ->
                val selected = effectiveSelectedId == option.id
                val label = stringResource(option.labelRes)
                val effectiveTileBg = if (selected) tileSelectedBg else tileUnselectedBg
                val needsContrastChip = SonaColorPaletteMath.needsContrastBacking(
                    foregroundArgb = tintArgb,
                    backgroundArgb = effectiveTileBg.toArgb(),
                )
                val containerColor by animateColorAsState(
                    targetValue = if (selected) {
                        MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.65f)
                    } else {
                        tileUnselectedBg
                    },
                    animationSpec = SonaLiquidMotion.effectsFast(),
                    label = "projectIconTileBg",
                )
                val borderColor by animateColorAsState(
                    targetValue = if (selected) {
                        MaterialTheme.colorScheme.primary
                    } else {
                        Color.Transparent
                    },
                    animationSpec = SonaLiquidMotion.effectsFast(),
                    label = "projectIconTileBorder",
                )

                val shape = RoundedCornerShape(14.dp)
                val interactionSource = remember { MutableInteractionSource() }
                Surface(
                    modifier = Modifier
                        .weight(1f)
                        .liquidElasticPress(maxGrowth = 6.dp)
                        .clip(shape)
                        .selectable(
                            selected = selected,
                            role = Role.RadioButton,
                            interactionSource = interactionSource,
                            indication = null,
                            onClick = {
                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                onIconSelected(option.id)
                            },
                        ),
                    shape = shape,
                    color = containerColor,
                    border = BorderStroke(1.8.dp, borderColor),
                ) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 10.dp, horizontal = 4.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(5.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(30.dp)
                                .then(
                                    if (needsContrastChip) {
                                        Modifier
                                            .clip(CircleShape)
                                            .background(
                                                if (SonaColorPaletteMath.isLightColor(tintArgb)) {
                                                    Color(0xFF2B2B30)
                                                } else {
                                                    Color(0xFFE7E5E0)
                                                },
                                            )
                                    } else {
                                        Modifier
                                    },
                                ),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                imageVector = option.image,
                                contentDescription = null,
                                tint = tintColor,
                                modifier = Modifier.size(20.dp),
                            )
                        }
                        Text(
                            text = label,
                            style = MaterialTheme.typography.labelSmall,
                            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                            color = if (selected) {
                                MaterialTheme.colorScheme.onPrimaryContainer
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant
                            },
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
    }
}

private sealed interface ProjectColorCell {
    data class Preset(val hex: String) : ProjectColorCell
    data object Custom : ProjectColorCell
}

@Composable
internal fun ProjectColorSelector(
    colorHex: String,
    onSelectPreset: (String) -> Unit,
    onOpenCustomPalette: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val haptic = LocalHapticFeedback.current
    val outlineColor = MaterialTheme.colorScheme.primary
    val normalizedActive = normalizeProjectColorHex(colorHex)
    val customActive = isCustomProjectColor(colorHex)
    val customColorLabel = stringResource(R.string.project_custom_color_description)

    val cells = remember {
        PROJECT_COLOR_PRESETS.map { ProjectColorCell.Preset(it) } + ProjectColorCell.Custom
    }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .selectableGroup(),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        cells.chunked(4).forEach { rowCells ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceEvenly,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                rowCells.forEach { cell ->
                    when (cell) {
                        is ProjectColorCell.Preset -> {
                            val selected = !customActive && cell.hex.equals(normalizedActive, ignoreCase = true)
                            val presetArgb = parseProjectColorArgb(cell.hex)
                            val checkTint = if (SonaColorPaletteMath.isLightColor(presetArgb)) {
                                Color(0xFF0F172A)
                            } else {
                                Color.White
                            }
                            val swatchDescription = stringResource(
                                R.string.custom_color_swatch_description,
                                cell.hex.removePrefix("#"),
                            )
                            Box(
                                modifier = Modifier
                                    .size(48.dp)
                                    .clip(CircleShape)
                                    .selectable(
                                        selected = selected,
                                        role = Role.RadioButton,
                                        onClick = {
                                            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                            onSelectPreset(cell.hex)
                                        },
                                    )
                                    .semantics { contentDescription = swatchDescription },
                                contentAlignment = Alignment.Center,
                            ) {
                                if (selected) {
                                    Box(
                                        modifier = Modifier
                                            .size(40.dp)
                                            .border(2.dp, outlineColor, CircleShape),
                                    )
                                }
                                Box(
                                    modifier = Modifier
                                        .size(32.dp)
                                        .clip(CircleShape)
                                        .background(Color(presetArgb))
                                        .border(
                                            width = 1.dp,
                                            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.75f),
                                            shape = CircleShape,
                                        ),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    if (selected) {
                                        Icon(
                                            imageVector = Lucide.Check,
                                            contentDescription = null,
                                            tint = checkTint,
                                            modifier = Modifier.size(15.dp),
                                        )
                                    }
                                }
                            }
                        }

                        ProjectColorCell.Custom -> {
                            val activeArgb = parseProjectColorArgb(colorHex)
                            val pipetteTint = when {
                                customActive && SonaColorPaletteMath.isLightColor(activeArgb) -> Color(0xFF0F172A)
                                else -> Color.White
                            }
                            val description = if (customActive) {
                                "$customColorLabel: $normalizedActive"
                            } else {
                                customColorLabel
                            }
                            Box(
                                modifier = Modifier
                                    .size(48.dp)
                                    .clip(CircleShape)
                                    .clickable(
                                        role = Role.Button,
                                        onClick = {
                                            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                            onOpenCustomPalette()
                                        },
                                    )
                                    .semantics { contentDescription = description },
                                contentAlignment = Alignment.Center,
                            ) {
                                if (customActive) {
                                    Box(
                                        modifier = Modifier
                                            .size(40.dp)
                                            .border(2.dp, outlineColor, CircleShape),
                                    )
                                }
                                Box(
                                    modifier = Modifier
                                        .size(32.dp)
                                        .clip(CircleShape)
                                        .then(
                                            if (customActive) {
                                                Modifier.background(Color(activeArgb))
                                            } else {
                                                Modifier.background(
                                                    Brush.sweepGradient(CUSTOM_RAINBOW_SWATCH_COLORS),
                                                )
                                            },
                                        )
                                        .border(
                                            width = 1.dp,
                                            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.75f),
                                            shape = CircleShape,
                                        ),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Icon(
                                        imageVector = Lucide.Pipette,
                                        contentDescription = null,
                                        tint = pipetteTint,
                                        modifier = Modifier.size(15.dp),
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
