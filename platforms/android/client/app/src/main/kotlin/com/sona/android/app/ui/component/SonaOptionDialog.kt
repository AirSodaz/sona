package com.sona.android.app.ui.component

import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.UnfoldMore
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/**
 * Option entry displayed inside option pickers such as [com.sona.android.app.ui.liquid.SonaOptionSheet].
 */
data class SonaOptionItem<T>(
    val value: T,
    val label: String,
    val supportingText: String? = null,
    val enabled: Boolean = true,
)

/**
 * Native Android setting row displaying a single-line title with the currently
 * selected value and a trailing picker affordance.
 */
@Composable
fun SonaOptionSettingRow(
    headline: String,
    selectedValueText: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    leadingContent: (@Composable () -> Unit)? = null,
) {
    SingleLineSettingRow(
        headline = headline,
        trailingValue = selectedValueText,
        leadingContent = leadingContent,
        trailingContent = {
            Icon(
                imageVector = Icons.Rounded.UnfoldMore,
                contentDescription = null,
                tint = if (enabled) {
                    MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.65f)
                } else {
                    MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.32f)
                },
                modifier = Modifier.size(18.dp),
            )
        },
        onClick = onClick,
        enabled = enabled,
        modifier = modifier,
    )
}
