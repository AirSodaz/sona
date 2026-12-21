package com.sona.android.app.ui.liquid

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Cancel
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.theme.LocalSonaDarkTheme

/**
 * Geometry and threshold tokens modeled after `prism_ui`'s `SearchField` and `FloatingFootBar`
 * (`search_field.dart`, `foot_bar.dart`, `inherited.dart`).
 */
object SonaSearchFieldDefaults {
    /** `prism_ui` `BottomInsetScope.dockedSearchHeight = 48`. */
    val Height: Dp = 48.dp

    /** `prism_ui` `BottomInsetScope.dockedSearchMargin = 16`. */
    val FloatingMargin: Dp = 16.dp

    /** Bottom scroll padding needed so list content clears the floating search pill cleanly. */
    val FloatingBottomContentInset: Dp = Height + FloatingMargin + 12.dp

    /** `prism_ui` `sheetSearchMinItemCount = 10`. */
    const val SheetSearchMinItemCount: Int = 10
}

/**
 * Borderless full-pill search field modeled after `prism_ui`'s `SearchField`:
 * - `48.dp` height, `CircleShape`, no outline stroke.
 * - Floating fill follows `prism_ui` `SurfaceLevel.floatingOf(colorScheme)` with soft elevation;
 *   inline (`floating = false`) uses the raised sheet surface without shadow.
 * - Leading `20.dp` search glyph and animated trailing solid circular clear button.
 */
@Composable
fun SonaSearchField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    floating: Boolean = true,
    onSearch: (() -> Unit)? = null,
) {
    val colorScheme = MaterialTheme.colorScheme
    val isDark = LocalSonaDarkTheme.current
    val keyboardController = LocalSoftwareKeyboardController.current

    val containerColor = if (floating) {
        if (isDark) colorScheme.surfaceContainerHighest else colorScheme.surfaceContainerLowest
    } else {
        raisedSonaSurfaceColor()
    }
    val border = if (floating && isDark) {
        BorderStroke(0.5.dp, colorScheme.outlineVariant.copy(alpha = 0.28f))
    } else {
        null
    }
    val shadowElevation = if (floating) 6.dp else 0.dp

    Surface(
        modifier = modifier
            .fillMaxWidth()
            .height(SonaSearchFieldDefaults.Height),
        shape = CircleShape,
        color = containerColor,
        contentColor = colorScheme.onSurface,
        tonalElevation = 0.dp,
        shadowElevation = shadowElevation,
        border = border,
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 14.dp, end = if (value.isNotEmpty()) 6.dp else 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                imageVector = Icons.Rounded.Search,
                contentDescription = null,
                tint = colorScheme.onSurfaceVariant,
                modifier = Modifier.size(20.dp),
            )
            Spacer(Modifier.width(10.dp))
            Box(
                modifier = Modifier.weight(1f),
                contentAlignment = Alignment.CenterStart,
            ) {
                if (value.isEmpty()) {
                    Text(
                        text = placeholder,
                        style = MaterialTheme.typography.bodyLarge,
                        color = colorScheme.onSurfaceVariant.copy(alpha = 0.72f),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                BasicTextField(
                    value = value,
                    onValueChange = onValueChange,
                    singleLine = true,
                    textStyle = MaterialTheme.typography.bodyLarge.copy(
                        color = colorScheme.onSurface,
                    ),
                    cursorBrush = SolidColor(colorScheme.primary),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                    keyboardActions = KeyboardActions(
                        onSearch = {
                            keyboardController?.hide()
                            onSearch?.invoke()
                        },
                    ),
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            AnimatedVisibility(
                visible = value.isNotEmpty(),
                enter = fadeIn(SonaLiquidMotion.smoothFadeSpec()),
                exit = fadeOut(SonaLiquidMotion.smoothFadeSpec()),
            ) {
                Box(
                    modifier = Modifier
                        .size(36.dp)
                        .clip(CircleShape)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClickLabel = stringResource(R.string.action_clear_search),
                            onClick = { onValueChange("") },
                        ),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Cancel,
                        contentDescription = stringResource(R.string.action_clear_search),
                        tint = colorScheme.onSurfaceVariant.copy(alpha = 0.72f),
                        modifier = Modifier.size(20.dp),
                    )
                }
            }
        }
    }
}

/**
 * Docked bottom floating search bar for [SonaSnapSheet]'s `floatingFooter` slot,
 * matching `prism_ui`'s `FloatingFootBar` margins (`16.dp`).
 */
@Composable
fun SonaFloatingSearchBar(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    onSearch: (() -> Unit)? = null,
) {
    Box(
        modifier = modifier
            .fillMaxWidth()
            .padding(
                start = SonaSearchFieldDefaults.FloatingMargin,
                end = SonaSearchFieldDefaults.FloatingMargin,
                top = 8.dp,
                bottom = SonaSearchFieldDefaults.FloatingMargin,
            ),
    ) {
        SonaSearchField(
            value = value,
            onValueChange = onValueChange,
            placeholder = placeholder,
            floating = true,
            onSearch = onSearch,
        )
    }
}
