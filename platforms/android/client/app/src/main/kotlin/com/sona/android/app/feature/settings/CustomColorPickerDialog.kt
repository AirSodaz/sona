package com.sona.android.app.feature.settings

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.liquid.SonaColorPaletteMath
import com.sona.android.app.ui.liquid.SonaColorPaletteSheet
import com.sona.android.app.ui.theme.SonaColorEngine
import com.sona.android.application.settings.ContrastLevel
import com.sona.android.application.settings.PaletteStyle

private val QUICK_SEED_COLORS = listOf(
    0xFF7B4E3B.toInt(),
    0xFFD94A38.toInt(),
    0xFFCC7A00.toInt(),
    0xFF2E7D32.toInt(),
    0xFF00796B.toInt(),
    0xFF1976D2.toInt(),
    0xFF5E35B1.toInt(),
    0xFFC2185B.toInt(),
)

@Composable
internal fun CustomColorPickerDialog(
    initialSeedArgb: Int,
    paletteStyle: PaletteStyle,
    contrastLevel: ContrastLevel,
    pureBlackDarkEnabled: Boolean = false,
    isDark: Boolean = isSystemInDarkTheme(),
    onApply: (Int) -> Unit,
    onDismiss: () -> Unit,
) {
    SonaColorPaletteSheet(
        title = stringResource(R.string.custom_color_dialog_title),
        initialColorArgb = initialSeedArgb,
        quickSwatches = QUICK_SEED_COLORS,
        onApply = onApply,
        onDismiss = onDismiss,
        previewContent = { selectedArgb, selectedColor ->
            val generatedPreviewScheme = remember(
                selectedArgb,
                paletteStyle,
                contrastLevel,
                pureBlackDarkEnabled,
                isDark,
            ) {
                val raw = SonaColorEngine.generateColorScheme(
                    seedArgb = selectedArgb,
                    style = paletteStyle,
                    contrastLevel = contrastLevel,
                    isDark = isDark,
                )
                if (isDark && pureBlackDarkEnabled) {
                    SonaColorEngine.applyPureBlackSurfaces(raw, contrastLevel)
                } else {
                    raw
                }
            }

            Surface(
                modifier = Modifier.fillMaxWidth(),
                shape = RoundedCornerShape(18.dp),
                color = generatedPreviewScheme.surfaceContainer,
                border = BorderStroke(1.dp, generatedPreviewScheme.outlineVariant),
            ) {
                Row(
                    modifier = Modifier.padding(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Box(
                        modifier = Modifier
                            .size(44.dp)
                            .clip(CircleShape)
                            .background(selectedColor)
                            .border(1.5.dp, generatedPreviewScheme.outlineVariant, CircleShape),
                    )
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = SonaColorPaletteMath.formatHexRgb(selectedArgb, includeHash = true),
                            style = MaterialTheme.typography.titleMedium,
                            fontFamily = FontFamily.Monospace,
                            fontWeight = FontWeight.SemiBold,
                            color = generatedPreviewScheme.onSurface,
                        )
                        Spacer(modifier = Modifier.height(6.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            Box(
                                modifier = Modifier
                                    .weight(1f)
                                    .height(14.dp)
                                    .clip(RoundedCornerShape(999.dp))
                                    .background(generatedPreviewScheme.primary),
                            )
                            Box(
                                modifier = Modifier
                                    .weight(1f)
                                    .height(14.dp)
                                    .clip(RoundedCornerShape(999.dp))
                                    .background(generatedPreviewScheme.primaryContainer),
                            )
                            Box(
                                modifier = Modifier
                                    .weight(1f)
                                    .height(14.dp)
                                    .clip(RoundedCornerShape(999.dp))
                                    .background(generatedPreviewScheme.tertiary),
                            )
                        }
                    }
                }
            }
        },
    )
}
