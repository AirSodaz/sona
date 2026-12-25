package com.sona.android.application.settings

import com.sona.android.application.recording.AsrModelSelection

data class LegacyAppearanceSettingsPatch(
    val themeMode: ThemeMode? = null,
    val pureBlackDarkEnabled: Boolean? = null,
    val colorSource: ColorSource? = null,
    val palettePreset: ColorPalettePreset? = null,
    val customSeedColorArgb: Int? = null,
    val paletteStyle: PaletteStyle? = null,
    val contrastLevel: ContrastLevel? = null,
    val readingTextSize: ReadingTextSize? = null,
    val readingLineSpacing: ReadingLineSpacing? = null,
    val readingShowTimestamps: Boolean? = null,
    val readingDisplayMode: TranscriptDisplayMode? = null,
) {
    companion object {
        fun fromFull(settings: AppearanceSettings): LegacyAppearanceSettingsPatch =
            LegacyAppearanceSettingsPatch(
                themeMode = settings.themeMode,
                pureBlackDarkEnabled = settings.pureBlackDarkEnabled,
                colorSource = settings.colorSource,
                palettePreset = settings.palettePreset,
                customSeedColorArgb = settings.customSeedColorArgb,
                paletteStyle = settings.paletteStyle,
                contrastLevel = settings.contrastLevel,
                readingTextSize = settings.readingPreferences.textSize,
                readingLineSpacing = settings.readingPreferences.lineSpacing,
                readingShowTimestamps = settings.readingPreferences.showTimestamps,
                readingDisplayMode = settings.readingPreferences.displayMode,
            )
    }
}

data class LegacyGeneralSettingsPatch(
    val autoCheckUpdates: Boolean? = null,
    val autoDownloadUpdates: Boolean? = null,
    val ignoredUpdateVersionCode: Int? = null,
    val githubMirror: GitHubMirrorStrategy? = null,
    val githubCustomMirrorUrl: String? = null,
    val huggingfaceMirror: HuggingFaceMirrorStrategy? = null,
    val huggingfaceCustomMirrorUrl: String? = null,
    val meteredDownloadPolicy: MeteredDownloadPolicy? = null,
    val logLevel: AppLogLevel? = null,
) {
    companion object {
        fun fromFull(settings: GeneralSettings): LegacyGeneralSettingsPatch =
            LegacyGeneralSettingsPatch(
                autoCheckUpdates = settings.autoCheckUpdates,
                autoDownloadUpdates = settings.autoDownloadUpdates,
                ignoredUpdateVersionCode = settings.ignoredUpdateVersionCode,
                githubMirror = settings.githubMirror,
                githubCustomMirrorUrl = settings.githubCustomMirrorUrl,
                huggingfaceMirror = settings.huggingfaceMirror,
                huggingfaceCustomMirrorUrl = settings.huggingfaceCustomMirrorUrl,
                meteredDownloadPolicy = settings.meteredDownloadPolicy,
                logLevel = settings.logLevel,
            )
    }
}

data class LegacyAndroidSettingsSnapshot(
    val appearance: AppearanceSettings? = null,
    val general: GeneralSettings? = null,
    val appearancePatch: LegacyAppearanceSettingsPatch? = null,
    val generalPatch: LegacyGeneralSettingsPatch? = null,
    val selectedOnlineBatchProviderId: String? = null,
    val liveSelection: AsrModelSelection? = null,
    val batchSelection: AsrModelSelection? = null,
    val localModelRevision: Int = 0,
)

fun interface LegacyAndroidSettingsSource {
    suspend fun readIfPresent(): LegacyAndroidSettingsSnapshot?

    suspend fun cleanupLegacyFiles() {}
}
