package com.sona.android.app.ui.liquid

import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * Semantic tonal palette for [SonaTonalTag], modeled after `prism_ui`'s `TonalChip`.
 *
 * [Neutral] always maps to `surfaceContainerHighest` so read-only badges remain clearly
 * separated from both sheet (`Page`) and card (`Card`) surfaces in light and dark modes.
 */
enum class SonaTagTone {
    Neutral,
    Primary,
    Secondary,
    Tertiary,
    Error,
}

/**
 * Semantic tone for [SonaSheetSectionLabel], modeled after `prism_ui`'s `ListHeader`.
 */
enum class SonaSheetSectionTone {
    Default,
    Error,
}

object SonaTagDefaults {
    val TagCornerRadius = 8.dp
    val TagShape = RoundedCornerShape(TagCornerRadius)
}

/**
 * Compact read-only (or optionally clickable) metadata / status tag modeled after `prism_ui`'s
 * `TonalChip`: `8.dp` rounded rectangle (`AppCorner.sm`), emphasized `labelSmall`, optical
 * vertical centering (`includeFontPadding = false`), and semantic container contrast.
 */
@Composable
fun SonaTonalTag(
    text: String,
    modifier: Modifier = Modifier,
    tone: SonaTagTone = SonaTagTone.Neutral,
    compact: Boolean = false,
    tabularNumbers: Boolean = false,
    leadingIcon: (@Composable () -> Unit)? = null,
    onClick: (() -> Unit)? = null,
) {
    val colorScheme = MaterialTheme.colorScheme
    val (containerColor, contentColor) = when (tone) {
        SonaTagTone.Neutral -> colorScheme.surfaceContainerHighest to colorScheme.onSurfaceVariant
        SonaTagTone.Primary -> colorScheme.primaryContainer to colorScheme.onPrimaryContainer
        SonaTagTone.Secondary -> colorScheme.secondaryContainer to colorScheme.onSecondaryContainer
        SonaTagTone.Tertiary -> colorScheme.tertiaryContainer to colorScheme.onTertiaryContainer
        SonaTagTone.Error -> colorScheme.errorContainer to colorScheme.onErrorContainer
    }
    SonaTonalTag(
        text = text,
        containerColor = containerColor,
        contentColor = contentColor,
        modifier = modifier,
        compact = compact,
        tabularNumbers = tabularNumbers,
        leadingIcon = leadingIcon,
        onClick = onClick,
    )
}

/**
 * Explicit-color overload of [SonaTonalTag] for custom palette surfaces that still share the
 * unified `8.dp` shape, typography, and optical centering spec.
 */
@Composable
fun SonaTonalTag(
    text: String,
    containerColor: Color,
    contentColor: Color,
    modifier: Modifier = Modifier,
    compact: Boolean = false,
    tabularNumbers: Boolean = false,
    leadingIcon: (@Composable () -> Unit)? = null,
    onClick: (() -> Unit)? = null,
) {
    val baseStyle = MaterialTheme.typography.labelSmall.copy(
        fontWeight = FontWeight.SemiBold,
        fontFeatureSettings = if (tabularNumbers) "tnum" else null,
        platformStyle = PlatformTextStyle(includeFontPadding = false),
    )
    val horizontalPadding = if (compact) 6.dp else 8.dp
    val verticalPadding = if (compact) 2.dp else 3.dp

    val interactiveModifier = if (onClick != null) {
        val interactionSource = remember { MutableInteractionSource() }
        Modifier
            .liquidPressFeedback(
                interactionSource = interactionSource,
                pressedScale = 0.96f,
            )
            .clip(SonaTagDefaults.TagShape)
            .clickable(
                interactionSource = interactionSource,
                indication = ripple(bounded = true),
                role = Role.Button,
                onClick = onClick,
            )
    } else {
        Modifier
    }

    Surface(
        modifier = modifier.then(interactiveModifier),
        shape = SonaTagDefaults.TagShape,
        color = containerColor,
        contentColor = contentColor,
    ) {
        Row(
            modifier = Modifier.padding(
                horizontal = horizontalPadding,
                vertical = verticalPadding,
            ),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            if (leadingIcon != null) {
                Box(contentAlignment = Alignment.Center) {
                    leadingIcon()
                }
            }
            Text(
                text = text,
                style = baseStyle,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/**
 * Unified section header inside sheets, modeled after `prism_ui`'s `ListHeader`:
 * emphasized `labelLarge` in subdued `onSurfaceVariant` (or `error` for error groups),
 * with optional caption and trailing slot.
 */
@Composable
fun SonaSheetSectionLabel(
    title: String,
    modifier: Modifier = Modifier,
    caption: String? = null,
    tone: SonaSheetSectionTone = SonaSheetSectionTone.Default,
    trailing: (@Composable () -> Unit)? = null,
) {
    val titleColor = when (tone) {
        SonaSheetSectionTone.Default -> MaterialTheme.colorScheme.onSurfaceVariant
        SonaSheetSectionTone.Error -> MaterialTheme.colorScheme.error
    }
    Row(
        modifier = modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                text = title,
                style = MaterialTheme.typography.labelLarge,
                fontWeight = FontWeight.SemiBold,
                color = titleColor,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            if (!caption.isNullOrBlank()) {
                Text(
                    text = caption,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (trailing != null) {
            Box(
                modifier = Modifier.padding(start = 12.dp),
                contentAlignment = Alignment.CenterEnd,
            ) {
                trailing()
            }
        }
    }
}
