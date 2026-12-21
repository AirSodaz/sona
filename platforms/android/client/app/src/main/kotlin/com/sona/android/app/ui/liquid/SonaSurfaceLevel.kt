package com.sona.android.app.ui.liquid

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.graphics.Color
import com.sona.android.app.ui.theme.LocalSonaDarkTheme

/**
 * Tonal surface hierarchy modeled after `prism_ui`'s `SurfaceLevel` (`surface.dart`).
 *
 * Components nested inside a [SonaSnapSheet] automatically step upward along
 * `Page -> Card -> Block -> Inset` so interactive chips, segmented controls, cards, and neutral
 * tags maintain clear visual separation from their parent container in both light and dark modes.
 */
enum class SonaSurfaceLevel {
    Page,
    Card,
    Block,
    Inset,
    ;

    val next: SonaSurfaceLevel
        get() = when (this) {
            Page -> Card
            Card -> Block
            Block, Inset -> Inset
        }

    fun colorOf(
        colorScheme: ColorScheme,
        isDark: Boolean,
    ): Color = when (this) {
        Page -> colorScheme.surfaceContainer
        Card -> if (isDark) colorScheme.surfaceContainerHigh else colorScheme.surfaceContainerLowest
        Block -> if (isDark) colorScheme.surfaceContainerHighest else colorScheme.surfaceContainer
        Inset -> colorScheme.surfaceContainerHighest
    }
}

/**
 * Current surface level of the enclosing container. Sheets establish [SonaSurfaceLevel.Page];
 * cards inside sheets advance to [SonaSurfaceLevel.Card].
 */
val LocalSonaSurfaceLevel = compositionLocalOf { SonaSurfaceLevel.Page }

/**
 * Whether the current composition tree is rendered inside a [SonaSnapSheet].
 */
val LocalInSonaSheet = compositionLocalOf { false }

@Composable
fun SonaSurfaceLevel.resolveColor(): Color = colorOf(
    colorScheme = MaterialTheme.colorScheme,
    isDark = LocalSonaDarkTheme.current,
)

@Composable
fun raisedSonaSurfaceColor(): Color = if (LocalInSonaSheet.current) {
    LocalSonaSurfaceLevel.current.next.resolveColor()
} else {
    MaterialTheme.colorScheme.surfaceContainerHigh
}

@Composable
fun ProvideSonaSurfaceLevel(
    level: SonaSurfaceLevel,
    inSheet: Boolean = LocalInSonaSheet.current,
    content: @Composable () -> Unit,
) {
    CompositionLocalProvider(
        LocalSonaSurfaceLevel provides level,
        LocalInSonaSheet provides inSheet,
        content = content,
    )
}
