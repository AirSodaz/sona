package com.sona.android.application.settings

import com.sona.android.application.recording.AsrModelSelection

data class LegacyAndroidSettingsSnapshot(
    val appearance: AppearanceSettings? = null,
    val general: GeneralSettings? = null,
    val liveSelection: AsrModelSelection? = null,
    val batchSelection: AsrModelSelection? = null,
    val localModelRevision: Int = 0,
)

fun interface LegacyAndroidSettingsSource {
    suspend fun readIfPresent(): LegacyAndroidSettingsSnapshot?
}
