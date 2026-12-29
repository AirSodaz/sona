package com.sona.android.app.ui.liquid

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Lucide
import com.sona.android.app.R
import java.util.Locale
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt

/**
 * Pure JVM color and coordinate conversion helpers backing [SonaColorPaletteSheet].
 */
internal data class SonaHsvColor(
    val hue: Float,
    val saturation: Float,
    val value: Float,
)

internal object SonaColorPaletteMath {
    private const val OPAQUE_ALPHA_MASK = 0xFF000000.toInt()
    private const val RGB_MASK = 0x00FFFFFF

    fun rgbToHsv(argb: Int): SonaHsvColor {
        val r = ((argb shr 16) and 0xFF) / 255f
        val g = ((argb shr 8) and 0xFF) / 255f
        val b = (argb and 0xFF) / 255f

        val maxChannel = max(r, max(g, b))
        val minChannel = min(r, min(g, b))
        val delta = maxChannel - minChannel

        val hue = when {
            delta <= 0f -> 0f
            maxChannel == r -> (((g - b) / delta) + if (g < b) 6f else 0f) * 60f
            maxChannel == g -> (((b - r) / delta) + 2f) * 60f
            else -> (((r - g) / delta) + 4f) * 60f
        }.let { normalized ->
            val mod = normalized % 360f
            if (mod < 0f) mod + 360f else mod
        }

        val saturation = if (maxChannel <= 0f) 0f else (delta / maxChannel).coerceIn(0f, 1f)
        val value = maxChannel.coerceIn(0f, 1f)
        return SonaHsvColor(hue = hue, saturation = saturation, value = value)
    }

    fun hsvToArgb(hsv: SonaHsvColor): Int {
        val h = ((hsv.hue % 360f) + 360f) % 360f
        val s = hsv.saturation.coerceIn(0f, 1f)
        val v = hsv.value.coerceIn(0f, 1f)

        val c = v * s
        val x = c * (1f - abs(((h / 60f) % 2f) - 1f))
        val m = v - c

        val (r1, g1, b1) = when {
            h < 60f -> Triple(c, x, 0f)
            h < 120f -> Triple(x, c, 0f)
            h < 180f -> Triple(0f, c, x)
            h < 240f -> Triple(0f, x, c)
            h < 300f -> Triple(x, 0f, c)
            else -> Triple(c, 0f, x)
        }

        val r = ((r1 + m) * 255f).roundToInt().coerceIn(0, 255)
        val g = ((g1 + m) * 255f).roundToInt().coerceIn(0, 255)
        val b = ((b1 + m) * 255f).roundToInt().coerceIn(0, 255)
        return OPAQUE_ALPHA_MASK or (r shl 16) or (g shl 8) or b
    }

    fun sanitizeHexInput(raw: String): String = raw
        .trim()
        .removePrefix("#")
        .uppercase(Locale.ROOT)
        .filter { it in '0'..'9' || it in 'A'..'F' }
        .take(6)

    fun parseHexRgb(raw: String): Int? {
        val cleaned = raw.trim().removePrefix("#")
        if (cleaned.length != 6 || !cleaned.all { it in '0'..'9' || it in 'A'..'F' || it in 'a'..'f' }) {
            return null
        }
        val rgb = cleaned.toIntOrNull(16) ?: return null
        return OPAQUE_ALPHA_MASK or (rgb and RGB_MASK)
    }

    fun formatHexRgb(argb: Int, includeHash: Boolean = false): String {
        val hex = String.format(Locale.ROOT, "%06X", argb and RGB_MASK)
        return if (includeHash) "#$hex" else hex
    }

    fun boardPositionToSv(
        x: Float,
        y: Float,
        width: Float,
        height: Float,
    ): Pair<Float, Float> {
        if (width <= 0f || height <= 0f) return 0f to 1f
        val saturation = (x / width).coerceIn(0f, 1f)
        val value = (1f - (y / height)).coerceIn(0f, 1f)
        return saturation to value
    }

    fun hueBarPositionToHue(
        x: Float,
        width: Float,
        horizontalInset: Float = 0f,
    ): Float {
        val inset = horizontalInset.coerceAtLeast(0f)
        val usableWidth = width - inset * 2f
        if (usableWidth <= 0f) return 0f
        return (((x - inset) / usableWidth).coerceIn(0f, 1f) * 360f).coerceIn(0f, 360f)
    }

    fun applyHueInteraction(current: SonaHsvColor, nextHue: Float): SonaHsvColor {
        val clampedHue = nextHue.coerceIn(0f, 360f)
        val nextSaturation = if (current.saturation < 0.01f) 1f else current.saturation
        val nextValue = if (current.value < 0.01f) 1f else current.value
        return SonaHsvColor(
            hue = clampedHue,
            saturation = nextSaturation,
            value = nextValue,
        )
    }

    /**
     * Matches desktop `getContrastTextColor` (YIQ luminance >= 150 indicates a light surface).
     */
    fun isLightColor(argb: Int): Boolean {
        val r = (argb shr 16) and 0xFF
        val g = (argb shr 8) and 0xFF
        val b = argb and 0xFF
        val yiq = (r * 299 + g * 587 + b * 114) / 1000f
        return yiq >= 150f
    }

    private fun linearizeSrgbChannel(channel: Float): Float =
        if (channel <= 0.04045f) {
            channel / 12.92f
        } else {
            ((channel + 0.055f) / 1.055f).toDouble().pow(2.4).toFloat()
        }

    /**
     * WCAG 2.1 sRGB-linearized relative luminance in `[0f, 1f]`.
     */
    fun relativeLuminance(argb: Int): Float {
        val r = linearizeSrgbChannel(((argb shr 16) and 0xFF) / 255f)
        val g = linearizeSrgbChannel(((argb shr 8) and 0xFF) / 255f)
        val b = linearizeSrgbChannel((argb and 0xFF) / 255f)
        return 0.2126f * r + 0.7152f * g + 0.0722f * b
    }

    fun contrastRatio(foregroundArgb: Int, backgroundArgb: Int): Float {
        val l1 = relativeLuminance(foregroundArgb)
        val l2 = relativeLuminance(backgroundArgb)
        val lighter = max(l1, l2)
        val darker = min(l1, l2)
        return (lighter + 0.05f) / (darker + 0.05f)
    }

    fun needsContrastBacking(
        foregroundArgb: Int,
        backgroundArgb: Int,
        minContrastRatio: Float = 1.8f,
    ): Boolean = contrastRatio(foregroundArgb, backgroundArgb) < minContrastRatio
}

private val HUE_SPECTRUM_COLORS = listOf(
    Color(0xFFFF0000),
    Color(0xFFFFFF00),
    Color(0xFF00FF00),
    Color(0xFF00FFFF),
    Color(0xFF0000FF),
    Color(0xFFFF00FF),
    Color(0xFFFF0000),
)

private val SV_WHITE_TO_TRANSPARENT = listOf(Color.White, Color.Transparent)
private val SV_TRANSPARENT_TO_BLACK = listOf(Color.Transparent, Color.Black)

/**
 * Reusable secondary [SonaSnapSheet] featuring a 2D Saturation/Value color board,
 * rainbow Hue bar, optional quick swatches, and two-way synced HEX input.
 */
@Composable
fun SonaColorPaletteSheet(
    title: String,
    initialColorArgb: Int,
    onApply: (Int) -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    confirmText: String = stringResource(R.string.custom_color_apply),
    quickSwatches: List<Int> = emptyList(),
    previewContent: (@Composable (selectedArgb: Int, selectedColor: Color) -> Unit)? = null,
) {
    val opaqueInitial = initialColorArgb or 0xFF000000.toInt()
    val initialHsv = remember(opaqueInitial) { SonaColorPaletteMath.rgbToHsv(opaqueInitial) }

    var selectedArgb by rememberSaveable(opaqueInitial) { mutableIntStateOf(opaqueInitial) }
    var hue by rememberSaveable(opaqueInitial) { mutableFloatStateOf(initialHsv.hue) }
    var saturation by rememberSaveable(opaqueInitial) { mutableFloatStateOf(initialHsv.saturation) }
    var value by rememberSaveable(opaqueInitial) { mutableFloatStateOf(initialHsv.value) }
    var hexInput by rememberSaveable(opaqueInitial) {
        mutableStateOf(SonaColorPaletteMath.formatHexRgb(opaqueInitial))
    }
    var showValidationOnIncomplete by rememberSaveable(opaqueInitial) { mutableStateOf(false) }

    val parsedHex = remember(hexInput) { SonaColorPaletteMath.parseHexRgb(hexInput) }
    val isHexValid = parsedHex != null
    val showHexError = (hexInput.length == 6 && !isHexValid) ||
        (showValidationOnIncomplete && !isHexValid)

    val currentColor = Color(selectedArgb)
    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current
    val haptic = LocalHapticFeedback.current
    var pendingApplyArgb by remember { mutableStateOf<Int?>(null) }

    val syncFromArgb: (Int) -> Unit = { argb ->
        val opaque = argb or 0xFF000000.toInt()
        val hsv = SonaColorPaletteMath.rgbToHsv(opaque)
        selectedArgb = opaque
        hue = hsv.hue
        saturation = hsv.saturation
        value = hsv.value
        hexInput = SonaColorPaletteMath.formatHexRgb(opaque)
        showValidationOnIncomplete = false
    }
    val clearHexFocus: () -> Unit = {
        focusManager.clearFocus()
        keyboardController?.hide()
    }

    SonaSnapSheet(
        onDismissRequest = {
            keyboardController?.hide()
            val argbToApply = pendingApplyArgb
            pendingApplyArgb = null
            onDismiss()
            if (argbToApply != null) {
                onApply(argbToApply)
            }
        },
        title = title,
        detents = listOf(0.90f),
        modifier = modifier,
        footer = { dismissWithAnimation ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                OutlinedButton(
                    onClick = {
                        keyboardController?.hide()
                        focusManager.clearFocus()
                        dismissWithAnimation()
                    },
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(R.string.action_cancel))
                }
                Button(
                    enabled = isHexValid && pendingApplyArgb == null,
                    onClick = {
                        keyboardController?.hide()
                        focusManager.clearFocus()
                        pendingApplyArgb = selectedArgb
                        dismissWithAnimation()
                    },
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Text(confirmText)
                }
            }
        },
    ) { dismissWithAnimation ->
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            if (previewContent != null) {
                previewContent(selectedArgb, currentColor)
            } else {
                DefaultColorPreviewCard(
                    selectedArgb = selectedArgb,
                    selectedColor = currentColor,
                )
            }

            if (quickSwatches.isNotEmpty()) {
                QuickColorSwatchesGrid(
                    swatches = quickSwatches,
                    selectedArgb = selectedArgb,
                    onSelect = { argb ->
                        clearHexFocus()
                        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        syncFromArgb(argb)
                    },
                )
            }

            SonaSaturationValueBoard(
                hue = hue,
                saturation = saturation,
                value = value,
                selectedColor = currentColor,
                onInteractionStart = clearHexFocus,
                onSaturationValueChange = { nextS, nextV ->
                    saturation = nextS
                    value = nextV
                    val nextArgb = SonaColorPaletteMath.hsvToArgb(SonaHsvColor(hue, nextS, nextV))
                    selectedArgb = nextArgb
                    hexInput = SonaColorPaletteMath.formatHexRgb(nextArgb)
                    showValidationOnIncomplete = false
                },
            )

            SonaHueRainbowBar(
                hue = hue,
                onInteractionStart = clearHexFocus,
                onHueChange = { nextHue ->
                    val updated = SonaColorPaletteMath.applyHueInteraction(
                        current = SonaHsvColor(hue, saturation, value),
                        nextHue = nextHue,
                    )
                    hue = updated.hue
                    saturation = updated.saturation
                    value = updated.value
                    val nextArgb = SonaColorPaletteMath.hsvToArgb(updated)
                    selectedArgb = nextArgb
                    hexInput = SonaColorPaletteMath.formatHexRgb(nextArgb)
                    showValidationOnIncomplete = false
                },
            )

            OutlinedTextField(
                value = hexInput,
                onValueChange = { raw ->
                    val filtered = SonaColorPaletteMath.sanitizeHexInput(raw)
                    hexInput = filtered
                    val parsed = SonaColorPaletteMath.parseHexRgb(filtered)
                    if (parsed != null) {
                        val hsv = SonaColorPaletteMath.rgbToHsv(parsed)
                        selectedArgb = parsed
                        hue = hsv.hue
                        saturation = hsv.saturation
                        value = hsv.value
                        showValidationOnIncomplete = false
                    }
                },
                label = { Text(stringResource(R.string.custom_color_hex_label)) },
                prefix = {
                    Text(
                        text = "#",
                        fontFamily = FontFamily.Monospace,
                        fontWeight = FontWeight.Medium,
                    )
                },
                textStyle = MaterialTheme.typography.bodyLarge.copy(
                    fontFamily = FontFamily.Monospace,
                    fontWeight = FontWeight.Medium,
                ),
                shape = RoundedCornerShape(16.dp),
                isError = showHexError,
                supportingText = if (showHexError) {
                    { Text(stringResource(R.string.custom_color_hex_invalid)) }
                } else {
                    null
                },
                singleLine = true,
                keyboardOptions = KeyboardOptions(
                    capitalization = KeyboardCapitalization.Characters,
                    imeAction = ImeAction.Done,
                ),
                keyboardActions = KeyboardActions(
                    onDone = {
                        keyboardController?.hide()
                        if (isHexValid && pendingApplyArgb == null) {
                            focusManager.clearFocus()
                            pendingApplyArgb = selectedArgb
                            dismissWithAnimation()
                        } else {
                            showValidationOnIncomplete = true
                        }
                    },
                ),
                modifier = Modifier
                    .fillMaxWidth()
                    .onFocusChanged { focusState ->
                        if (!focusState.isFocused && !isHexValid) {
                            showValidationOnIncomplete = true
                        }
                    },
            )
        }
    }
}

@Composable
private fun DefaultColorPreviewCard(
    selectedArgb: Int,
    selectedColor: Color,
) {
    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(18.dp),
        color = raisedSonaSurfaceColor(),
        border = BorderStroke(0.8.dp, MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f)),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(40.dp)
                    .clip(CircleShape)
                    .background(selectedColor)
                    .border(
                        width = 1.dp,
                        color = MaterialTheme.colorScheme.outlineVariant,
                        shape = CircleShape,
                    ),
            )
            Text(
                text = SonaColorPaletteMath.formatHexRgb(selectedArgb, includeHash = true),
                style = MaterialTheme.typography.titleMedium,
                fontFamily = FontFamily.Monospace,
                fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.onSurface,
            )
        }
    }
}

@Composable
private fun QuickColorSwatchesGrid(
    swatches: List<Int>,
    selectedArgb: Int,
    onSelect: (Int) -> Unit,
) {
    val outlineColor = MaterialTheme.colorScheme.primary
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .selectableGroup(),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        swatches.chunked(4).forEach { rowColors ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceEvenly,
            ) {
                rowColors.forEach { presetArgb ->
                    val isSelected = (presetArgb and 0x00FFFFFF) == (selectedArgb and 0x00FFFFFF)
                    val swatchDescription = stringResource(
                        R.string.custom_color_swatch_description,
                        SonaColorPaletteMath.formatHexRgb(presetArgb),
                    )
                    val checkTint = if (SonaColorPaletteMath.isLightColor(presetArgb)) {
                        Color(0xFF0F172A)
                    } else {
                        Color.White
                    }
                    Box(
                        modifier = Modifier
                            .size(48.dp)
                            .clip(CircleShape)
                            .selectable(
                                selected = isSelected,
                                role = Role.RadioButton,
                                onClick = { onSelect(presetArgb) },
                            )
                            .semantics { contentDescription = swatchDescription },
                        contentAlignment = Alignment.Center,
                    ) {
                        if (isSelected) {
                            Box(
                                modifier = Modifier
                                    .size(38.dp)
                                    .border(2.dp, outlineColor, CircleShape),
                            )
                        }
                        Box(
                            modifier = Modifier
                                .size(30.dp)
                                .clip(CircleShape)
                                .background(Color(presetArgb))
                                .border(
                                    width = 1.dp,
                                    color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.65f),
                                    shape = CircleShape,
                                ),
                            contentAlignment = Alignment.Center,
                        ) {
                            if (isSelected) {
                                Icon(
                                    imageVector = Lucide.Check,
                                    contentDescription = null,
                                    tint = checkTint,
                                    modifier = Modifier.size(14.dp),
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SonaSaturationValueBoard(
    hue: Float,
    saturation: Float,
    value: Float,
    selectedColor: Color,
    onInteractionStart: () -> Unit,
    onSaturationValueChange: (Float, Float) -> Unit,
) {
    val currentInteractionStart by rememberUpdatedState(onInteractionStart)
    val currentCallback by rememberUpdatedState(onSaturationValueChange)
    val boardDescription = stringResource(R.string.color_palette_board_description)
    val saturationLabel = stringResource(R.string.custom_color_saturation)
    val brightnessLabel = stringResource(R.string.custom_color_brightness)
    val borderColor = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.7f)
    val pureHueColor = remember(hue) {
        Color(SonaColorPaletteMath.hsvToArgb(SonaHsvColor(hue = hue, saturation = 1f, value = 1f)))
    }

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(188.dp)
            .clip(RoundedCornerShape(16.dp))
            .border(1.dp, borderColor, RoundedCornerShape(16.dp))
            .semantics {
                contentDescription = boardDescription
                stateDescription = "$saturationLabel ${(saturation * 100).roundToInt()}%, $brightnessLabel ${(value * 100).roundToInt()}%"
            }
            .pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    down.consume()
                    currentInteractionStart()
                    val (initialS, initialV) = SonaColorPaletteMath.boardPositionToSv(
                        x = down.position.x,
                        y = down.position.y,
                        width = size.width.toFloat(),
                        height = size.height.toFloat(),
                    )
                    currentCallback(initialS, initialV)
                    drag(down.id) { change ->
                        change.consume()
                        val (nextS, nextV) = SonaColorPaletteMath.boardPositionToSv(
                            x = change.position.x,
                            y = change.position.y,
                            width = size.width.toFloat(),
                            height = size.height.toFloat(),
                        )
                        currentCallback(nextS, nextV)
                    }
                }
            }
            .drawWithCache {
                val whiteBrush = Brush.horizontalGradient(colors = SV_WHITE_TO_TRANSPARENT)
                val blackBrush = Brush.verticalGradient(colors = SV_TRANSPARENT_TO_BLACK)
                val thumbRadius = 11.dp.toPx()
                val shadowRadius = thumbRadius + 2.dp.toPx()
                val innerRadius = thumbRadius - 2.8.dp.toPx()
                onDrawBehind {
                    drawRect(color = pureHueColor)
                    drawRect(brush = whiteBrush)
                    drawRect(brush = blackBrush)

                    val thumbCenter = Offset(
                        x = (saturation.coerceIn(0f, 1f) * size.width)
                            .coerceIn(thumbRadius, (size.width - thumbRadius).coerceAtLeast(thumbRadius)),
                        y = ((1f - value.coerceIn(0f, 1f)) * size.height)
                            .coerceIn(thumbRadius, (size.height - thumbRadius).coerceAtLeast(thumbRadius)),
                    )
                    drawCircle(
                        color = Color.Black.copy(alpha = 0.28f),
                        radius = shadowRadius,
                        center = thumbCenter,
                    )
                    drawCircle(
                        color = Color.White,
                        radius = thumbRadius,
                        center = thumbCenter,
                    )
                    drawCircle(
                        color = selectedColor,
                        radius = innerRadius,
                        center = thumbCenter,
                    )
                }
            },
    )
}

@Composable
private fun SonaHueRainbowBar(
    hue: Float,
    onInteractionStart: () -> Unit,
    onHueChange: (Float) -> Unit,
) {
    val currentInteractionStart by rememberUpdatedState(onInteractionStart)
    val currentCallback by rememberUpdatedState(onHueChange)
    val density = LocalDensity.current
    val thumbRadiusPx = with(density) { 11.dp.toPx() }
    val hueLabel = stringResource(R.string.custom_color_hue)
    val borderColor = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.6f)
    val thumbFillColor = remember(hue) {
        Color(SonaColorPaletteMath.hsvToArgb(SonaHsvColor(hue = hue, saturation = 1f, value = 1f)))
    }

    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = hueLabel,
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Text(
                text = "${hue.roundToInt()}°",
                style = MaterialTheme.typography.labelMedium,
                fontFamily = FontFamily.Monospace,
                color = MaterialTheme.colorScheme.onSurface,
            )
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(48.dp)
                .semantics {
                    contentDescription = hueLabel
                    stateDescription = "${hue.roundToInt()}°"
                    progressBarRangeInfo = ProgressBarRangeInfo(
                        current = hue.coerceIn(0f, 360f),
                        range = 0f..360f,
                    )
                    setProgress { target ->
                        currentInteractionStart()
                        currentCallback(target.coerceIn(0f, 360f))
                        true
                    }
                }
                .pointerInput(thumbRadiusPx) {
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        down.consume()
                        currentInteractionStart()
                        currentCallback(
                            SonaColorPaletteMath.hueBarPositionToHue(
                                x = down.position.x,
                                width = size.width.toFloat(),
                                horizontalInset = thumbRadiusPx,
                            ),
                        )
                        drag(down.id) { change ->
                            change.consume()
                            currentCallback(
                                SonaColorPaletteMath.hueBarPositionToHue(
                                    x = change.position.x,
                                    width = size.width.toFloat(),
                                    horizontalInset = thumbRadiusPx,
                                ),
                            )
                        }
                    }
                }
                .drawWithCache {
                    val trackHeight = 16.dp.toPx()
                    val trackTop = (size.height - trackHeight) / 2f
                    val corner = CornerRadius(trackHeight / 2f, trackHeight / 2f)
                    val usableWidth = (size.width - thumbRadiusPx * 2f).coerceAtLeast(0f)
                    val rainbowBrush = Brush.horizontalGradient(
                        colors = HUE_SPECTRUM_COLORS,
                        startX = thumbRadiusPx,
                        endX = (size.width - thumbRadiusPx).coerceAtLeast(thumbRadiusPx + 1f),
                    )
                    val borderStroke = Stroke(width = 1.dp.toPx())
                    val shadowRadius = thumbRadiusPx + 1.8.dp.toPx()
                    val innerRadius = thumbRadiusPx - 2.8.dp.toPx()
                    onDrawBehind {
                        drawRoundRect(
                            brush = rainbowBrush,
                            topLeft = Offset(0f, trackTop),
                            size = androidx.compose.ui.geometry.Size(size.width, trackHeight),
                            cornerRadius = corner,
                        )
                        drawRoundRect(
                            color = borderColor,
                            topLeft = Offset(0f, trackTop),
                            size = androidx.compose.ui.geometry.Size(size.width, trackHeight),
                            cornerRadius = corner,
                            style = borderStroke,
                        )

                        val thumbX = thumbRadiusPx + ((hue.coerceIn(0f, 360f) / 360f) * usableWidth)
                        val thumbCenter = Offset(thumbX, size.height / 2f)

                        drawCircle(
                            color = Color.Black.copy(alpha = 0.25f),
                            radius = shadowRadius,
                            center = thumbCenter,
                        )
                        drawCircle(
                            color = Color.White,
                            radius = thumbRadiusPx,
                            center = thumbCenter,
                        )
                        drawCircle(
                            color = thumbFillColor,
                            radius = innerRadius,
                            center = thumbCenter,
                        )
                    }
                },
        )
    }
}
