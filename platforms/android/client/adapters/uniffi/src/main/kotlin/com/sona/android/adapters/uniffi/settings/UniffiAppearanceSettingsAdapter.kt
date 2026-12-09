package com.sona.android.adapters.uniffi.settings

import com.sona.android.adapters.uniffi.config.AndroidReadingPreferencesDto
import com.sona.android.adapters.uniffi.config.DeviceConfigDto
import com.sona.android.adapters.uniffi.config.UniffiUnifiedConfigRepository
import com.sona.android.application.settings.AppearanceSettings
import com.sona.android.application.settings.AppearanceSettingsPort
import com.sona.android.application.settings.ColorPalettePreset
import com.sona.android.application.settings.ColorSource
import com.sona.android.application.settings.ContrastLevel
import com.sona.android.application.settings.PaletteStyle
import com.sona.android.application.settings.ReadingLineSpacing
import com.sona.android.application.settings.ReadingPreferences
import com.sona.android.application.settings.ReadingTextSize
import com.sona.android.application.settings.ThemeMode
import com.sona.android.application.settings.TranscriptDisplayMode
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

class UniffiAppearanceSettingsAdapter(
    private val unifiedConfig: UniffiUnifiedConfigRepository,
) : AppearanceSettingsPort {
    override val settings: Flow<AppearanceSettings> = unifiedConfig.deviceFlow
        .map(::toAppearanceSettings)
        .distinctUntilChanged()

    override suspend fun setThemeMode(mode: ThemeMode) {
        val wireTheme = if (mode == ThemeMode.FOLLOW_SYSTEM) "auto" else mode.wireValue
        unifiedConfig.patchDevice(
            buildJsonObject {
                put(
                    "general",
                    buildJsonObject {
                        put("theme", wireTheme)
                    },
                )
            },
        )
    }

    override suspend fun setPureBlackDarkEnabled(enabled: Boolean) {
        unifiedConfig.updateDeviceAndroid { it.copy(pureBlackDarkEnabled = enabled) }
    }

    override suspend fun selectSystemDynamicColor() {
        unifiedConfig.updateDeviceAndroid {
            it.copy(colorSource = ColorSource.SYSTEM_DYNAMIC.wireValue)
        }
    }

    override suspend fun selectPalettePreset(preset: ColorPalettePreset) {
        unifiedConfig.updateDeviceAndroid {
            it.copy(
                colorSource = ColorSource.PRESET.wireValue,
                palettePreset = preset.wireValue,
            )
        }
    }

    override suspend fun setCustomSeedColor(argb: Int) {
        val opaqueColor = argb or 0xFF000000.toInt()
        unifiedConfig.updateDeviceAndroid {
            it.copy(
                colorSource = ColorSource.CUSTOM.wireValue,
                customSeedColorArgb = opaqueColor,
            )
        }
    }

    override suspend fun setPaletteStyle(style: PaletteStyle) {
        unifiedConfig.updateDeviceAndroid { it.copy(paletteStyle = style.wireValue) }
    }

    override suspend fun setContrastLevel(level: ContrastLevel) {
        unifiedConfig.updateDeviceAndroid { it.copy(contrastLevel = level.wireValue) }
    }

    override suspend fun setReadingPreferences(preferences: ReadingPreferences) {
        unifiedConfig.updateDeviceAndroid {
            it.copy(
                readingPreferences = AndroidReadingPreferencesDto(
                    textSize = preferences.textSize.wireValue,
                    lineSpacing = preferences.lineSpacing.wireValue,
                    showTimestamps = preferences.showTimestamps,
                    displayMode = preferences.displayMode.wireValue,
                ),
            )
        }
    }

    private fun toAppearanceSettings(device: DeviceConfigDto): AppearanceSettings {
        val android = device.android
        val theme = when (device.general.theme.trim().lowercase()) {
            "light" -> ThemeMode.LIGHT
            "dark" -> ThemeMode.DARK
            else -> ThemeMode.FOLLOW_SYSTEM
        }
        return AppearanceSettings(
            themeMode = theme,
            pureBlackDarkEnabled = android.pureBlackDarkEnabled,
            colorSource = ColorSource.fromWireValue(android.colorSource),
            palettePreset = ColorPalettePreset.fromWireValue(android.palettePreset),
            customSeedColorArgb = android.customSeedColorArgb or 0xFF000000.toInt(),
            paletteStyle = PaletteStyle.fromWireValue(android.paletteStyle),
            contrastLevel = ContrastLevel.fromWireValue(android.contrastLevel),
            readingPreferences = ReadingPreferences(
                textSize = ReadingTextSize.fromWireValue(android.readingPreferences.textSize),
                lineSpacing = ReadingLineSpacing.fromWireValue(android.readingPreferences.lineSpacing),
                showTimestamps = android.readingPreferences.showTimestamps,
                displayMode = TranscriptDisplayMode.fromWireValue(android.readingPreferences.displayMode),
            ),
        )
    }
}
