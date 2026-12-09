package com.sona.android.adapters.android.settings

import android.content.Context
import androidx.datastore.core.handlers.ReplaceFileCorruptionHandler
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.emptyPreferences
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStoreFile
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.AppearanceSettings
import com.sona.android.application.settings.ColorPalettePreset
import com.sona.android.application.settings.ColorSource
import com.sona.android.application.settings.ContrastLevel
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.LegacyAndroidSettingsSnapshot
import com.sona.android.application.settings.LegacyAndroidSettingsSource
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.MirrorPreferences
import com.sona.android.application.settings.PaletteStyle
import com.sona.android.application.settings.ReadingLineSpacing
import com.sona.android.application.settings.ReadingPreferences
import com.sona.android.application.settings.ReadingTextSize
import com.sona.android.application.settings.ThemeMode
import com.sona.android.application.settings.TranscriptDisplayMode
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first

/**
 * Reads legacy Jetpack DataStore settings files (`appearance_settings`, `general_settings`,
 * `recognition_settings`) once when migrating Android settings into SQLite `config_device`.
 * Never creates DataStore files that do not already exist on disk.
 */
class AndroidLegacyDataStoreSettingsSource(
    context: Context,
    private val defaultLogLevel: AppLogLevel = AppLogLevel.INFO,
) : LegacyAndroidSettingsSource {
    private val appContext = context.applicationContext

    override suspend fun readIfPresent(): LegacyAndroidSettingsSnapshot? {
        val appearanceFile = appContext.preferencesDataStoreFile(APPEARANCE_DATASTORE_NAME)
        val generalFile = appContext.preferencesDataStoreFile(GENERAL_DATASTORE_NAME)
        val recognitionFile = appContext.preferencesDataStoreFile(RECOGNITION_DATASTORE_NAME)

        if (!appearanceFile.exists() && !generalFile.exists() && !recognitionFile.exists()) {
            return null
        }

        val appearance = readPreferencesIfPresent(appearanceFile)?.let(::parseAppearance)
        val general = readPreferencesIfPresent(generalFile)?.let(::parseGeneral)
        val recognitionPrefs = readPreferencesIfPresent(recognitionFile)

        return LegacyAndroidSettingsSnapshot(
            appearance = appearance,
            general = general,
            liveSelection = recognitionPrefs?.let { readSelection(it, AsrSelectionSlot.LIVE) },
            batchSelection = recognitionPrefs?.let { readSelection(it, AsrSelectionSlot.BATCH) },
            localModelRevision = recognitionPrefs?.get(MODEL_REVISION) ?: 0,
        )
    }

    private suspend fun readPreferencesIfPresent(file: File): Preferences? {
        if (!file.exists()) return null
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        return try {
            val store = PreferenceDataStoreFactory.create(
                corruptionHandler = ReplaceFileCorruptionHandler { emptyPreferences() },
                scope = scope,
                produceFile = { file },
            )
            store.data.first()
        } finally {
            scope.cancel()
        }
    }

    private fun parseAppearance(preferences: Preferences): AppearanceSettings {
        val storedColorSource = preferences[COLOR_SOURCE]
        val resolvedColorSource = when {
            storedColorSource != null -> ColorSource.fromWireValue(storedColorSource)
            preferences[DYNAMIC_COLOR_ENABLED] == true -> ColorSource.SYSTEM_DYNAMIC
            else -> ColorSource.PRESET
        }
        return AppearanceSettings(
            themeMode = ThemeMode.fromWireValue(preferences[THEME_MODE]),
            pureBlackDarkEnabled = preferences[PURE_BLACK_DARK_ENABLED] ?: false,
            colorSource = resolvedColorSource,
            palettePreset = ColorPalettePreset.fromWireValue(preferences[PALETTE_PRESET]),
            customSeedColorArgb = (
                preferences[CUSTOM_SEED_COLOR_ARGB]
                    ?: AppearanceSettings.DEFAULT_CUSTOM_SEED_COLOR_ARGB
                ) or 0xFF000000.toInt(),
            paletteStyle = PaletteStyle.fromWireValue(preferences[PALETTE_STYLE]),
            contrastLevel = ContrastLevel.fromWireValue(preferences[CONTRAST_LEVEL]),
            readingPreferences = ReadingPreferences(
                textSize = ReadingTextSize.fromWireValue(preferences[READING_TEXT_SIZE]),
                lineSpacing = ReadingLineSpacing.fromWireValue(preferences[READING_LINE_SPACING]),
                showTimestamps = preferences[READING_SHOW_TIMESTAMPS] ?: true,
                displayMode = TranscriptDisplayMode.fromWireValue(preferences[READING_DISPLAY_MODE]),
            ),
        )
    }

    private fun parseGeneral(preferences: Preferences): GeneralSettings {
        val legacyMirrors = MirrorPreferences.fromLegacyMirror(preferences[DOWNLOAD_MIRROR])
        val githubMirror = preferences[GITHUB_MIRROR]
            ?.let(GitHubMirrorStrategy::fromWireValue)
            ?: legacyMirrors.githubMirror
        val huggingfaceMirror = preferences[HUGGINGFACE_MIRROR]
            ?.let(HuggingFaceMirrorStrategy::fromWireValue)
            ?: legacyMirrors.huggingfaceMirror
        val meteredDownloadPolicy = preferences[METERED_DOWNLOAD_POLICY]
            ?.let(MeteredDownloadPolicy::fromWireValue)
            ?: if (preferences[WIFI_ONLY_UPDATES] == true) {
                MeteredDownloadPolicy.BLOCK
            } else {
                MeteredDownloadPolicy.ASK
            }
        return GeneralSettings(
            autoCheckUpdates = preferences[AUTO_CHECK_UPDATES] ?: true,
            ignoredUpdateVersionCode = preferences[IGNORED_UPDATE_VERSION_CODE],
            githubMirror = githubMirror,
            githubCustomMirrorUrl = preferences[GITHUB_CUSTOM_MIRROR_URL]?.takeIf { it.isNotBlank() },
            huggingfaceMirror = huggingfaceMirror,
            huggingfaceCustomMirrorUrl = preferences[HUGGINGFACE_CUSTOM_MIRROR_URL]?.takeIf { it.isNotBlank() },
            meteredDownloadPolicy = meteredDownloadPolicy,
            logLevel = AppLogLevel.fromWireValue(preferences[LOG_LEVEL], defaultLogLevel),
        )
    }

    private fun readSelection(preferences: Preferences, slot: AsrSelectionSlot): AsrModelSelection? {
        val kindKey = if (slot == AsrSelectionSlot.LIVE) LIVE_SELECTION_KIND else BATCH_SELECTION_KIND
        val valueKey = if (slot == AsrSelectionSlot.LIVE) LIVE_SELECTION_VALUE else BATCH_SELECTION_VALUE
        val modelKey = if (slot == AsrSelectionSlot.LIVE) LIVE_SELECTION_MODEL else BATCH_SELECTION_MODEL
        return when (preferences[kindKey]) {
            "LOCAL" -> preferences[valueKey]?.let(AsrModelSelection::Local)
            "ONLINE" -> OnlineAsrProviderIds.normalizeLegacyId(preferences[valueKey])?.let { providerId ->
                AsrModelSelection.Online(
                    providerId = providerId,
                    modelId = preferences[modelKey]?.takeIf { it.isNotBlank() },
                )
            }
            else -> null
        }
    }

    companion object {
        private const val APPEARANCE_DATASTORE_NAME = "appearance_settings"
        private const val GENERAL_DATASTORE_NAME = "general_settings"
        private const val RECOGNITION_DATASTORE_NAME = "recognition_settings"

        private val DYNAMIC_COLOR_ENABLED = booleanPreferencesKey("dynamic_color_enabled")
        private val THEME_MODE = stringPreferencesKey("theme_mode")
        private val PURE_BLACK_DARK_ENABLED = booleanPreferencesKey("pure_black_dark_enabled")
        private val COLOR_SOURCE = stringPreferencesKey("color_source")
        private val PALETTE_PRESET = stringPreferencesKey("palette_preset")
        private val CUSTOM_SEED_COLOR_ARGB = intPreferencesKey("custom_seed_color_argb")
        private val PALETTE_STYLE = stringPreferencesKey("palette_style")
        private val CONTRAST_LEVEL = stringPreferencesKey("contrast_level")
        private val READING_TEXT_SIZE = stringPreferencesKey("reading_text_size")
        private val READING_LINE_SPACING = stringPreferencesKey("reading_line_spacing")
        private val READING_SHOW_TIMESTAMPS = booleanPreferencesKey("reading_show_timestamps")
        private val READING_DISPLAY_MODE = stringPreferencesKey("reading_display_mode")

        private val AUTO_CHECK_UPDATES = booleanPreferencesKey("auto_check_updates")
        private val WIFI_ONLY_UPDATES = booleanPreferencesKey("wifi_only_updates")
        private val IGNORED_UPDATE_VERSION_CODE = intPreferencesKey("ignored_update_version_code")
        private val DOWNLOAD_MIRROR = stringPreferencesKey("download_mirror")
        private val GITHUB_MIRROR = stringPreferencesKey("github_mirror")
        private val GITHUB_CUSTOM_MIRROR_URL = stringPreferencesKey("github_custom_mirror_url")
        private val HUGGINGFACE_MIRROR = stringPreferencesKey("huggingface_mirror")
        private val HUGGINGFACE_CUSTOM_MIRROR_URL = stringPreferencesKey("huggingface_custom_mirror_url")
        private val METERED_DOWNLOAD_POLICY = stringPreferencesKey("metered_download_policy")
        private val LOG_LEVEL = stringPreferencesKey("log_level")

        private val MODEL_REVISION = intPreferencesKey("local_model_revision")
        private val LIVE_SELECTION_KIND = stringPreferencesKey("live_selection_kind")
        private val LIVE_SELECTION_VALUE = stringPreferencesKey("live_selection_value")
        private val LIVE_SELECTION_MODEL = stringPreferencesKey("live_selection_model")
        private val BATCH_SELECTION_KIND = stringPreferencesKey("batch_selection_kind")
        private val BATCH_SELECTION_VALUE = stringPreferencesKey("batch_selection_value")
        private val BATCH_SELECTION_MODEL = stringPreferencesKey("batch_selection_model")
    }
}
