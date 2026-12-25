package com.sona.android.adapters.android.settings

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.core.handlers.ReplaceFileCorruptionHandler
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.emptyPreferences
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStoreFile
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.MirrorPreferences
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map

class AndroidGeneralSettingsRepository internal constructor(
    private val dataStore: DataStore<Preferences>,
    private val defaultLogLevel: AppLogLevel = AppLogLevel.INFO,
) : GeneralSettingsPort {
    override val settings: Flow<GeneralSettings> = dataStore.data
        .catch { error ->
            if (error is IOException) {
                emit(emptyPreferences())
            } else {
                throw error
            }
        }
        .map { preferences ->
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

            GeneralSettings(
                autoCheckUpdates = preferences[AUTO_CHECK_UPDATES] ?: true,
                autoDownloadUpdates = preferences[AUTO_DOWNLOAD_UPDATES] ?: true,
                ignoredUpdateVersionCode = preferences[IGNORED_UPDATE_VERSION_CODE],
                githubMirror = githubMirror,
                githubCustomMirrorUrl = preferences[GITHUB_CUSTOM_MIRROR_URL]?.takeIf { it.isNotBlank() },
                huggingfaceMirror = huggingfaceMirror,
                huggingfaceCustomMirrorUrl = preferences[HUGGINGFACE_CUSTOM_MIRROR_URL]
                    ?.takeIf { it.isNotBlank() },
                meteredDownloadPolicy = meteredDownloadPolicy,
                logLevel = AppLogLevel.fromWireValue(preferences[LOG_LEVEL], defaultLogLevel),
                historyAudioRetentionDays = preferences[HISTORY_AUDIO_RETENTION_DAYS]?.takeIf { it >= 0 },
            )
        }
        .distinctUntilChanged()

    override suspend fun load(): GeneralSettings = settings.first()

    override suspend fun setAutoCheckUpdates(enabled: Boolean) {
        dataStore.edit { it[AUTO_CHECK_UPDATES] = enabled }
    }

    override suspend fun setAutoDownloadUpdates(enabled: Boolean) {
        dataStore.edit { it[AUTO_DOWNLOAD_UPDATES] = enabled }
    }

    override suspend fun setIgnoredUpdateVersionCode(versionCode: Int?) {
        dataStore.edit { preferences ->
            if (versionCode == null) {
                preferences.remove(IGNORED_UPDATE_VERSION_CODE)
            } else {
                preferences[IGNORED_UPDATE_VERSION_CODE] = versionCode
            }
        }
    }

    override suspend fun setGitHubMirror(strategy: GitHubMirrorStrategy) {
        dataStore.edit { it[GITHUB_MIRROR] = strategy.wireValue }
    }

    override suspend fun setGitHubCustomMirrorUrl(url: String?) {
        dataStore.edit { preferences ->
            val trimmed = url?.trim()?.takeIf { it.isNotEmpty() }
            if (trimmed == null) {
                preferences.remove(GITHUB_CUSTOM_MIRROR_URL)
            } else {
                preferences[GITHUB_CUSTOM_MIRROR_URL] = trimmed
            }
        }
    }

    override suspend fun setHuggingFaceMirror(strategy: HuggingFaceMirrorStrategy) {
        dataStore.edit { it[HUGGINGFACE_MIRROR] = strategy.wireValue }
    }

    override suspend fun setHuggingFaceCustomMirrorUrl(url: String?) {
        dataStore.edit { preferences ->
            val trimmed = url?.trim()?.takeIf { it.isNotEmpty() }
            if (trimmed == null) {
                preferences.remove(HUGGINGFACE_CUSTOM_MIRROR_URL)
            } else {
                preferences[HUGGINGFACE_CUSTOM_MIRROR_URL] = trimmed
            }
        }
    }

    override suspend fun setMeteredDownloadPolicy(policy: MeteredDownloadPolicy) {
        dataStore.edit { it[METERED_DOWNLOAD_POLICY] = policy.wireValue }
    }

    override suspend fun setLogLevel(level: AppLogLevel) {
        dataStore.edit { it[LOG_LEVEL] = level.wireValue }
    }

    override suspend fun setHistoryAudioRetentionDays(days: Int?) {
        require(days == null || days >= 0) { "History audio retention days must be non-negative or null." }
        dataStore.edit { preferences ->
            if (days == null) {
                preferences.remove(HISTORY_AUDIO_RETENTION_DAYS)
            } else {
                preferences[HISTORY_AUDIO_RETENTION_DAYS] = days
            }
        }
    }

    companion object {
        private const val DATASTORE_NAME = "general_settings"
        private val AUTO_CHECK_UPDATES = booleanPreferencesKey("auto_check_updates")
        private val AUTO_DOWNLOAD_UPDATES = booleanPreferencesKey("auto_download_updates")
        private val WIFI_ONLY_UPDATES = booleanPreferencesKey("wifi_only_updates")
        private val IGNORED_UPDATE_VERSION_CODE = intPreferencesKey("ignored_update_version_code")
        private val DOWNLOAD_MIRROR = stringPreferencesKey("download_mirror")
        private val GITHUB_MIRROR = stringPreferencesKey("github_mirror")
        private val GITHUB_CUSTOM_MIRROR_URL = stringPreferencesKey("github_custom_mirror_url")
        private val HUGGINGFACE_MIRROR = stringPreferencesKey("huggingface_mirror")
        private val HUGGINGFACE_CUSTOM_MIRROR_URL =
            stringPreferencesKey("huggingface_custom_mirror_url")
        private val METERED_DOWNLOAD_POLICY = stringPreferencesKey("metered_download_policy")
        private val LOG_LEVEL = stringPreferencesKey("log_level")
        private val HISTORY_AUDIO_RETENTION_DAYS = intPreferencesKey("history_audio_retention_days")

        @JvmStatic
        fun create(
            context: Context,
            isDebugBuild: Boolean,
        ): AndroidGeneralSettingsRepository =
            AndroidGeneralSettingsRepository(
                dataStore = PreferenceDataStoreFactory.create(
                    corruptionHandler = ReplaceFileCorruptionHandler { emptyPreferences() },
                    scope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
                    produceFile = {
                        context.applicationContext.preferencesDataStoreFile(DATASTORE_NAME)
                    },
                ),
                defaultLogLevel = if (isDebugBuild) AppLogLevel.DEBUG else AppLogLevel.INFO,
            )
    }
}
