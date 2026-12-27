package com.sona.android.app.feature.settings

import android.os.Build
import androidx.annotation.StringRes
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.sona.android.app.R
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SingleLineSwitchRow
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.component.SonaOptionSettingRow
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.component.rememberSonaListHorizontalPadding
import com.sona.android.app.ui.liquid.LiquidSegmentedControl
import com.sona.android.app.ui.liquid.SonaOptionSheet
import com.sona.android.app.ui.theme.SonaColorEngine
import com.sona.android.app.ui.theme.resolveDarkTheme
import com.sona.android.app.ui.theme.resolveSonaColorScheme
import com.sona.android.application.settings.AppearanceSettings
import com.sona.android.application.settings.ColorPalettePreset
import com.sona.android.application.settings.ColorSource
import com.sona.android.application.settings.ContrastLevel
import com.sona.android.application.settings.PaletteStyle
import com.sona.android.application.settings.ReadingLineSpacing
import com.sona.android.application.settings.ReadingPreferences
import com.sona.android.application.settings.ReadingTextSize
import com.sona.android.application.settings.ThemeMode
import com.sona.android.application.settings.TranscriptDisplayMode
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Pipette
import com.composables.icons.lucide.Wallpaper

private sealed interface ColorSwatchEntry {
    val stableKey: String

    data object SystemDynamic : ColorSwatchEntry {
        override val stableKey: String = "system_dynamic"
    }

    data class Preset(val preset: ColorPalettePreset) : ColorSwatchEntry {
        override val stableKey: String = "preset_${preset.wireValue}"
    }

    data object Custom : ColorSwatchEntry {
        override val stableKey: String = "custom"
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AppearanceSettingsPane(
    state: AppearanceSettingsUiState,
    onThemeModeChanged: (ThemeMode) -> Unit,
    onPureBlackDarkChanged: (Boolean) -> Unit,
    onSelectSystemDynamicColor: () -> Unit,
    onSelectPalettePreset: (ColorPalettePreset) -> Unit,
    onCustomSeedColorChanged: (Int) -> Unit,
    onPaletteStyleChanged: (PaletteStyle) -> Unit,
    onContrastLevelChanged: (ContrastLevel) -> Unit,
    modifier: Modifier = Modifier,
    onReadingPreferencesChanged: ((ReadingPreferences) -> ReadingPreferences) -> Unit = {},
    extraBottomPadding: Dp = 0.dp,
) {
    val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val supportsDynamicColor = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S
    val effectiveColorSource = if (state.colorSource == ColorSource.SYSTEM_DYNAMIC && !supportsDynamicColor) {
        ColorSource.PRESET
    } else {
        state.colorSource
    }
    val controlsEnabled = state.isLoaded
    var customColorDialogVisible by rememberSaveable { mutableStateOf(false) }
    var paletteStyleDialogVisible by rememberSaveable { mutableStateOf(false) }
    var contrastDialogVisible by rememberSaveable { mutableStateOf(false) }
    val resolvedDark = resolveDarkTheme(state.themeMode, isSystemInDarkTheme())
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    var launcherIcon by remember(context) {
        mutableStateOf(AppLauncherIconController.current(context))
    }
    DisposableEffect(lifecycleOwner, context) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                launcherIcon = AppLauncherIconController.current(context)
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
        }
    }

    val horizontalInset = rememberSonaListHorizontalPadding()
    Box(modifier = modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
                .widthIn(max = 720.dp)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(
                    start = horizontalInset,
                    end = horizontalInset,
                    top = 12.dp,
                    bottom = maxOf(navBarBottom + 16.dp, extraBottomPadding + 12.dp),
                )
                .align(Alignment.TopCenter),
            verticalArrangement = Arrangement.spacedBy(SonaCardDefaults.SectionGap),
        ) {
            if (state.hasError) {
                Surface(
                    modifier = Modifier.fillMaxWidth(),
                    shape = SonaCardDefaults.SubGroupShape,
                    color = MaterialTheme.colorScheme.errorContainer,
                ) {
                    Text(
                        text = stringResource(R.string.appearance_settings_error),
                        color = MaterialTheme.colorScheme.onErrorContainer,
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                    )
                }
            }

            Column(modifier = Modifier.fillMaxWidth()) {
                SettingsCategoryHeader(title = stringResource(R.string.appearance_theme_heading))
                InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                    LiquidSegmentedControl(
                        items = ThemeMode.entries,
                        selectedItem = state.themeMode,
                        onItemSelected = onThemeModeChanged,
                        labelProvider = { stringResource(it.labelRes()) },
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = SonaCardDefaults.RowHorizontalPadding, vertical = 14.dp),
                        enabled = controlsEnabled,
                    )

                    TwoLineItemDivider()

                    SingleLineSwitchRow(
                        headline = stringResource(R.string.appearance_pure_black_title),
                        checked = state.pureBlackDarkEnabled,
                        onCheckedChange = onPureBlackDarkChanged,
                        enabled = controlsEnabled,
                    )

                    TwoLineItemDivider()

                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = SonaCardDefaults.RowHorizontalPadding, vertical = 14.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Text(
                            text = stringResource(R.string.appearance_launcher_icon_label),
                            style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.Medium),
                            color = MaterialTheme.colorScheme.onSurface,
                        )
                        LiquidSegmentedControl(
                            items = AppLauncherIcon.entries,
                            selectedItem = launcherIcon,
                            onItemSelected = { selected ->
                                if (selected != launcherIcon) {
                                    launcherIcon = selected
                                    AppLauncherIconController.apply(context, selected)
                                }
                            },
                            labelProvider = { stringResource(it.labelRes) },
                            modifier = Modifier.fillMaxWidth(),
                            enabled = controlsEnabled,
                        )
                        Text(
                            text = stringResource(R.string.appearance_launcher_icon_hint),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }

            Column(modifier = Modifier.fillMaxWidth()) {
                SettingsCategoryHeader(title = stringResource(R.string.appearance_color_heading))
                InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                    Box(modifier = Modifier.padding(vertical = 12.dp)) {
                        ColorPaletteSwatchCarousel(
                            state = state,
                            effectiveColorSource = effectiveColorSource,
                            supportsDynamicColor = supportsDynamicColor,
                            resolvedDark = resolvedDark,
                            enabled = controlsEnabled,
                            onSelectSystemDynamicColor = onSelectSystemDynamicColor,
                            onSelectPalettePreset = onSelectPalettePreset,
                            onOpenCustomColorPicker = { customColorDialogVisible = true },
                        )
                    }

                    TwoLineItemDivider()

                    val isSystemDynamic = effectiveColorSource == ColorSource.SYSTEM_DYNAMIC
                    SonaOptionSettingRow(
                        headline = stringResource(R.string.appearance_palette_style_label),
                        selectedValueText = if (isSystemDynamic) {
                            stringResource(R.string.appearance_palette_style_system_hint)
                        } else {
                            stringResource(state.paletteStyle.labelRes())
                        },
                        enabled = controlsEnabled && !isSystemDynamic,
                        onClick = { paletteStyleDialogVisible = true },
                    )

                    TwoLineItemDivider()

                    SonaOptionSettingRow(
                        headline = stringResource(R.string.appearance_contrast_label),
                        selectedValueText = stringResource(state.contrastLevel.labelRes()),
                        enabled = controlsEnabled,
                        onClick = { contrastDialogVisible = true },
                    )
                }
            }

            Column(modifier = Modifier.fillMaxWidth()) {
                SettingsCategoryHeader(title = stringResource(R.string.appearance_reading_heading))
                InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = SonaCardDefaults.RowHorizontalPadding, vertical = 12.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = stringResource(R.string.reading_text_size_label),
                            style = MaterialTheme.typography.labelLarge,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        LiquidSegmentedControl(
                            items = ReadingTextSize.entries,
                            selectedItem = state.readingPreferences.textSize,
                            onItemSelected = { size ->
                                onReadingPreferencesChanged { it.copy(textSize = size) }
                            },
                            labelProvider = { stringResource(it.labelRes()) },
                            modifier = Modifier.fillMaxWidth(),
                            enabled = controlsEnabled,
                        )
                    }

                    TwoLineItemDivider()

                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = SonaCardDefaults.RowHorizontalPadding, vertical = 12.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = stringResource(R.string.reading_line_spacing_label),
                            style = MaterialTheme.typography.labelLarge,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        LiquidSegmentedControl(
                            items = ReadingLineSpacing.entries,
                            selectedItem = state.readingPreferences.lineSpacing,
                            onItemSelected = { spacing ->
                                onReadingPreferencesChanged { it.copy(lineSpacing = spacing) }
                            },
                            labelProvider = { stringResource(it.labelRes()) },
                            modifier = Modifier.fillMaxWidth(),
                            enabled = controlsEnabled,
                        )
                    }

                    TwoLineItemDivider()

                    SingleLineSwitchRow(
                        headline = stringResource(R.string.reading_show_timestamps_label),
                        checked = state.readingPreferences.showTimestamps,
                        onCheckedChange = { show ->
                            onReadingPreferencesChanged { it.copy(showTimestamps = show) }
                        },
                        enabled = controlsEnabled,
                    )

                    TwoLineItemDivider()

                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = SonaCardDefaults.RowHorizontalPadding, vertical = 12.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = stringResource(R.string.reading_display_mode_default_label),
                            style = MaterialTheme.typography.labelLarge,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        LiquidSegmentedControl(
                            items = TranscriptDisplayMode.entries,
                            selectedItem = state.readingPreferences.displayMode,
                            onItemSelected = { mode ->
                                onReadingPreferencesChanged { it.copy(displayMode = mode) }
                            },
                            labelProvider = { stringResource(it.labelRes()) },
                            modifier = Modifier.fillMaxWidth(),
                            enabled = controlsEnabled,
                        )
                    }
                }
            }
        }
    }

    if (customColorDialogVisible) {
        CustomColorPickerDialog(
            initialSeedArgb = state.customSeedColorArgb,
            paletteStyle = state.paletteStyle,
            contrastLevel = state.contrastLevel,
            pureBlackDarkEnabled = state.pureBlackDarkEnabled,
            isDark = resolvedDark,
            onApply = onCustomSeedColorChanged,
            onDismiss = { customColorDialogVisible = false },
        )
    }

    if (paletteStyleDialogVisible) {
        val styleOptions = PaletteStyle.entries.map { style ->
            SonaOptionItem(
                value = style,
                label = stringResource(style.labelRes()),
                supportingText = stringResource(style.descriptionRes()),
            )
        }
        SonaOptionSheet(
            title = stringResource(R.string.appearance_palette_style_label),
            options = styleOptions,
            selectedValue = state.paletteStyle,
            onSelect = onPaletteStyleChanged,
            onDismiss = { paletteStyleDialogVisible = false },
        )
    }

    if (contrastDialogVisible) {
        val contrastOptions = ContrastLevel.entries.map { level ->
            SonaOptionItem(
                value = level,
                label = stringResource(level.labelRes()),
                supportingText = stringResource(level.descriptionRes()),
            )
        }
        SonaOptionSheet(
            title = stringResource(R.string.appearance_contrast_label),
            options = contrastOptions,
            selectedValue = state.contrastLevel,
            onSelect = onContrastLevelChanged,
            onDismiss = { contrastDialogVisible = false },
        )
    }
}

@Composable
private fun ColorPaletteSwatchCarousel(
    state: AppearanceSettingsUiState,
    effectiveColorSource: ColorSource,
    supportsDynamicColor: Boolean,
    resolvedDark: Boolean,
    enabled: Boolean,
    onSelectSystemDynamicColor: () -> Unit,
    onSelectPalettePreset: (ColorPalettePreset) -> Unit,
    onOpenCustomColorPicker: () -> Unit,
) {
    val context = LocalContext.current
    val entries = remember(supportsDynamicColor) {
        buildList {
            if (supportsDynamicColor) {
                add(ColorSwatchEntry.SystemDynamic)
            }
            ColorPalettePreset.entries.forEach { preset ->
                add(ColorSwatchEntry.Preset(preset))
            }
            add(ColorSwatchEntry.Custom)
        }
    }

    LazyRow(
        modifier = Modifier.selectableGroup(),
        contentPadding = PaddingValues(horizontal = 18.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        items(entries, key = { it.stableKey }) { entry ->
            when (entry) {
                ColorSwatchEntry.SystemDynamic -> {
                    val dynamicScheme = remember(
                        resolvedDark,
                        state.contrastLevel,
                        state.pureBlackDarkEnabled,
                        context,
                    ) {
                        if (supportsDynamicColor) {
                            resolveSonaColorScheme(
                                settings = AppearanceSettings(
                                    themeMode = state.themeMode,
                                    pureBlackDarkEnabled = state.pureBlackDarkEnabled,
                                    colorSource = ColorSource.SYSTEM_DYNAMIC,
                                    contrastLevel = state.contrastLevel,
                                ),
                                isDark = resolvedDark,
                                context = context,
                            )
                        } else {
                            null
                        }
                    }
                    if (dynamicScheme != null) {
                        PaletteSwatchItem(
                            label = stringResource(R.string.color_source_system_dynamic),
                            scheme = dynamicScheme,
                            selected = effectiveColorSource == ColorSource.SYSTEM_DYNAMIC,
                            enabled = enabled,
                            badgeIcon = Lucide.Wallpaper,
                            onClick = onSelectSystemDynamicColor,
                        )
                    }
                }
                is ColorSwatchEntry.Preset -> {
                    val previewScheme = remember(
                        entry.preset,
                        state.paletteStyle,
                        state.contrastLevel,
                        state.pureBlackDarkEnabled,
                        resolvedDark,
                    ) {
                        SonaColorEngine.resolveStaticColorScheme(
                            settings = AppearanceSettings(
                                themeMode = state.themeMode,
                                pureBlackDarkEnabled = state.pureBlackDarkEnabled,
                                colorSource = ColorSource.PRESET,
                                palettePreset = entry.preset,
                                paletteStyle = state.paletteStyle,
                                contrastLevel = state.contrastLevel,
                            ),
                            isDark = resolvedDark,
                        )
                    }
                    PaletteSwatchItem(
                        label = stringResource(entry.preset.labelRes()),
                        scheme = previewScheme,
                        selected = effectiveColorSource == ColorSource.PRESET &&
                            state.palettePreset == entry.preset,
                        enabled = enabled,
                        badgeIcon = null,
                        onClick = { onSelectPalettePreset(entry.preset) },
                    )
                }
                ColorSwatchEntry.Custom -> {
                    val customScheme = remember(
                        state.customSeedColorArgb,
                        state.paletteStyle,
                        state.contrastLevel,
                        state.pureBlackDarkEnabled,
                        resolvedDark,
                    ) {
                        SonaColorEngine.resolveStaticColorScheme(
                            settings = AppearanceSettings(
                                themeMode = state.themeMode,
                                pureBlackDarkEnabled = state.pureBlackDarkEnabled,
                                colorSource = ColorSource.CUSTOM,
                                customSeedColorArgb = state.customSeedColorArgb,
                                paletteStyle = state.paletteStyle,
                                contrastLevel = state.contrastLevel,
                            ),
                            isDark = resolvedDark,
                        )
                    }
                    PaletteSwatchItem(
                        label = stringResource(R.string.color_source_custom),
                        scheme = customScheme,
                        selected = effectiveColorSource == ColorSource.CUSTOM,
                        enabled = enabled,
                        badgeIcon = Lucide.Pipette,
                        onClick = onOpenCustomColorPicker,
                    )
                }
            }
        }
    }
}

@Composable
private fun PaletteSwatchItem(
    label: String,
    scheme: ColorScheme,
    selected: Boolean,
    enabled: Boolean,
    badgeIcon: ImageVector?,
    onClick: () -> Unit,
) {
    Column(
        modifier = Modifier
            .widthIn(min = 72.dp, max = 88.dp)
            .clip(RoundedCornerShape(16.dp))
            .selectable(
                selected = selected,
                enabled = enabled,
                role = Role.RadioButton,
                onClick = onClick,
            )
            .padding(vertical = 6.dp, horizontal = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Surface(
            modifier = Modifier.size(56.dp),
            shape = RoundedCornerShape(18.dp),
            color = scheme.surfaceContainerHigh,
            border = if (selected) {
                BorderStroke(2.dp, MaterialTheme.colorScheme.primary)
            } else {
                BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant)
            },
        ) {
            Box(contentAlignment = Alignment.Center) {
                Canvas(
                    modifier = Modifier
                        .size(38.dp)
                        .clip(CircleShape),
                ) {
                    drawArc(
                        color = scheme.primary,
                        startAngle = 180f,
                        sweepAngle = 180f,
                        useCenter = true,
                    )
                    drawArc(
                        color = scheme.primaryContainer,
                        startAngle = 90f,
                        sweepAngle = 90f,
                        useCenter = true,
                    )
                    drawArc(
                        color = scheme.tertiary,
                        startAngle = 0f,
                        sweepAngle = 90f,
                        useCenter = true,
                    )
                }

                if (selected) {
                    Box(
                        modifier = Modifier
                            .size(22.dp)
                            .clip(CircleShape)
                            .background(MaterialTheme.colorScheme.primary)
                            .border(1.5.dp, MaterialTheme.colorScheme.surface, CircleShape),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            imageVector = Lucide.Check,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onPrimary,
                            modifier = Modifier.size(14.dp),
                        )
                    }
                } else if (badgeIcon != null) {
                    Box(
                        modifier = Modifier
                            .size(20.dp)
                            .clip(CircleShape)
                            .background(scheme.surface.copy(alpha = 0.88f)),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            imageVector = badgeIcon,
                            contentDescription = null,
                            tint = scheme.onSurface,
                            modifier = Modifier.size(12.dp),
                        )
                    }
                }
            }
        }

        Text(
            text = label,
            style = MaterialTheme.typography.labelSmall,
            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
            color = if (selected) {
                MaterialTheme.colorScheme.primary
            } else {
                MaterialTheme.colorScheme.onSurfaceVariant
            },
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
    }
}

@StringRes
internal fun ThemeMode.labelRes(): Int = when (this) {
    ThemeMode.FOLLOW_SYSTEM -> R.string.theme_mode_system
    ThemeMode.LIGHT -> R.string.theme_mode_light
    ThemeMode.DARK -> R.string.theme_mode_dark
}

@StringRes
internal fun ColorPalettePreset.labelRes(): Int = when (this) {
    ColorPalettePreset.TERRACOTTA -> R.string.color_preset_terracotta
    ColorPalettePreset.STONE_INK -> R.string.color_preset_stone_ink
    ColorPalettePreset.SAGE_FOREST -> R.string.color_preset_sage_forest
    ColorPalettePreset.OCEAN_SLATE -> R.string.color_preset_ocean_slate
    ColorPalettePreset.LAVENDER_IRIS -> R.string.color_preset_lavender_iris
    ColorPalettePreset.AMBER_OCHRE -> R.string.color_preset_amber_ochre
    ColorPalettePreset.ROSE_CLAY -> R.string.color_preset_rose_clay
}

@StringRes
internal fun PaletteStyle.labelRes(): Int = when (this) {
    PaletteStyle.TONAL_SPOT -> R.string.palette_style_tonal_spot
    PaletteStyle.VIBRANT -> R.string.palette_style_vibrant
    PaletteStyle.EXPRESSIVE -> R.string.palette_style_expressive
    PaletteStyle.NEUTRAL -> R.string.palette_style_neutral
    PaletteStyle.MONOCHROME -> R.string.palette_style_monochrome
}

@StringRes
private fun PaletteStyle.descriptionRes(): Int = when (this) {
    PaletteStyle.TONAL_SPOT -> R.string.palette_style_tonal_spot_desc
    PaletteStyle.VIBRANT -> R.string.palette_style_vibrant_desc
    PaletteStyle.EXPRESSIVE -> R.string.palette_style_expressive_desc
    PaletteStyle.NEUTRAL -> R.string.palette_style_neutral_desc
    PaletteStyle.MONOCHROME -> R.string.palette_style_monochrome_desc
}

@StringRes
internal fun ContrastLevel.labelRes(): Int = when (this) {
    ContrastLevel.STANDARD -> R.string.contrast_standard
    ContrastLevel.MEDIUM -> R.string.contrast_medium
    ContrastLevel.HIGH -> R.string.contrast_high
}

@StringRes
private fun ContrastLevel.descriptionRes(): Int = when (this) {
    ContrastLevel.STANDARD -> R.string.contrast_standard_desc
    ContrastLevel.MEDIUM -> R.string.contrast_medium_desc
    ContrastLevel.HIGH -> R.string.contrast_high_desc
}

@StringRes
internal fun ReadingTextSize.labelRes(): Int = when (this) {
    ReadingTextSize.SMALL -> R.string.reading_text_size_small
    ReadingTextSize.STANDARD -> R.string.reading_text_size_standard
    ReadingTextSize.LARGE -> R.string.reading_text_size_large
    ReadingTextSize.EXTRA_LARGE -> R.string.reading_text_size_extra_large
}

@StringRes
internal fun ReadingLineSpacing.labelRes(): Int = when (this) {
    ReadingLineSpacing.COMPACT -> R.string.reading_line_spacing_compact
    ReadingLineSpacing.COMFORTABLE -> R.string.reading_line_spacing_comfortable
    ReadingLineSpacing.RELAXED -> R.string.reading_line_spacing_relaxed
}

@StringRes
internal fun TranscriptDisplayMode.labelRes(): Int = when (this) {
    TranscriptDisplayMode.BILINGUAL -> R.string.reading_display_mode_bilingual
    TranscriptDisplayMode.ORIGINAL -> R.string.reading_display_mode_original
    TranscriptDisplayMode.TRANSLATION -> R.string.reading_display_mode_translation
}
