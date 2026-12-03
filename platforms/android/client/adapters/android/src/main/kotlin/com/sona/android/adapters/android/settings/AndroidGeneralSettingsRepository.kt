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
import com.sona.android.application.settings.DEFAULT_PROXY_BYPASS
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.LEGACY_DEFAULT_PROXY_BYPASS
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.MirrorPreferences
import com.sona.android.application.settings.NetworkProxyConfig
import com.sona.android.application.settings.NetworkProxyMode
import com.sona.android.application.sync.SyncSecretStorePort
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

class AndroidGeneralSettingsRepository internal constructor(
    private val dataStore: DataStore<Preferences>,
    private val defaultLogLevel: AppLogLevel = AppLogLevel.INFO,
    secretStore: SyncSecretStorePort? = null,
) : GeneralSettingsPort {
    private val effectiveSecretStore: SyncSecretStorePort = secretStore ?: InMemorySyncSecretStore()
    private val secretVersion = MutableStateFlow(0L)
    private val migrationMutex = Mutex()

    override val settings: Flow<GeneralSettings> = combine(
        dataStore.data.catch { error ->
            if (error is IOException) {
                emit(emptyPreferences())
            } else {
                throw error
            }
        },
        secretVersion,
    ) { preferences, _ ->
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

        val legacyPassword = preferences[PROXY_PASSWORD]?.takeIf { it.isNotEmpty() }
        var storedPassword = readStoredProxyPassword()
        val storedBypass = preferences[PROXY_BYPASS]?.trim()
        val needsBypassUpgrade =
            preferences[PROXY_BYPASS_LAN_V2_MIGRATED] != true &&
                (storedBypass.isNullOrEmpty() || storedBypass == LEGACY_DEFAULT_PROXY_BYPASS)

        if (legacyPassword != null || preferences.contains(PROXY_PASSWORD) || needsBypassUpgrade) {
            migrationMutex.withLock {
                if (legacyPassword != null && storedPassword == null) {
                    val migrated = writeStoredProxyPassword(legacyPassword)
                    if (migrated) {
                        storedPassword = legacyPassword
                    }
                }
                val canRemoveLegacyPassword = legacyPassword == null || storedPassword != null
                if ((preferences.contains(PROXY_PASSWORD) && canRemoveLegacyPassword) || needsBypassUpgrade) {
                    dataStore.edit { editable ->
                        if (canRemoveLegacyPassword) {
                            editable.remove(PROXY_PASSWORD)
                        }
                        if (editable[PROXY_BYPASS_LAN_V2_MIGRATED] != true) {
                            val currentBypass = editable[PROXY_BYPASS]?.trim()
                            if (currentBypass.isNullOrEmpty() || currentBypass == LEGACY_DEFAULT_PROXY_BYPASS) {
                                editable[PROXY_BYPASS] = DEFAULT_PROXY_BYPASS
                            }
                            editable[PROXY_BYPASS_LAN_V2_MIGRATED] = true
                        }
                    }
                }
            }
        }

        val effectiveBypass = if (needsBypassUpgrade) {
            DEFAULT_PROXY_BYPASS
        } else {
            storedBypass?.takeIf { it.isNotEmpty() } ?: DEFAULT_PROXY_BYPASS
        }
        val networkProxy = NetworkProxyConfig(
            mode = NetworkProxyMode.fromWireValue(preferences[PROXY_MODE]),
            url = preferences[PROXY_URL].orEmpty(),
            username = preferences[PROXY_USERNAME]?.takeIf { it.isNotBlank() },
            password = storedPassword ?: legacyPassword,
            bypass = effectiveBypass,
        )

        GeneralSettings(
            autoCheckUpdates = preferences[AUTO_CHECK_UPDATES] ?: true,
            ignoredUpdateVersionCode = preferences[IGNORED_UPDATE_VERSION_CODE],
            githubMirror = githubMirror,
            githubCustomMirrorUrl = preferences[GITHUB_CUSTOM_MIRROR_URL]?.takeIf { it.isNotBlank() },
            huggingfaceMirror = huggingfaceMirror,
            huggingfaceCustomMirrorUrl = preferences[HUGGINGFACE_CUSTOM_MIRROR_URL]
                ?.takeIf { it.isNotBlank() },
            networkProxy = networkProxy,
            meteredDownloadPolicy = meteredDownloadPolicy,
            logLevel = AppLogLevel.fromWireValue(preferences[LOG_LEVEL], defaultLogLevel),
        )
    }.distinctUntilChanged()

    private suspend fun readStoredProxyPassword(): String? = try {
        effectiveSecretStore.get(PROXY_PASSWORD_SECRET_KEY)
            ?.decodeToString()
            ?.takeIf { it.isNotEmpty() }
    } catch (error: CancellationException) {
        throw error
    } catch (_: Throwable) {
        null
    }

    private suspend fun writeStoredProxyPassword(password: String): Boolean = try {
        effectiveSecretStore.set(PROXY_PASSWORD_SECRET_KEY, password.encodeToByteArray())
        true
    } catch (error: CancellationException) {
        throw error
    } catch (_: Throwable) {
        false
    }

    override suspend fun load(): GeneralSettings = settings.first()

    override suspend fun setAutoCheckUpdates(enabled: Boolean) {
        dataStore.edit { it[AUTO_CHECK_UPDATES] = enabled }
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

    override suspend fun setNetworkProxy(proxy: NetworkProxyConfig) {
        val normalized = proxy.normalizedForStorage()
        val password = normalized.password
        if (password.isNullOrEmpty()) {
            effectiveSecretStore.delete(PROXY_PASSWORD_SECRET_KEY)
        } else {
            effectiveSecretStore.set(PROXY_PASSWORD_SECRET_KEY, password.encodeToByteArray())
        }
        dataStore.edit { preferences ->
            preferences[PROXY_MODE] = normalized.mode.wireValue
            if (normalized.url.isEmpty()) {
                preferences.remove(PROXY_URL)
            } else {
                preferences[PROXY_URL] = normalized.url
            }
            val username = normalized.username
            if (username == null) {
                preferences.remove(PROXY_USERNAME)
            } else {
                preferences[PROXY_USERNAME] = username
            }
            preferences.remove(PROXY_PASSWORD)
            preferences[PROXY_BYPASS] = normalized.bypass
            preferences[PROXY_BYPASS_LAN_V2_MIGRATED] = true
        }
        secretVersion.update { it + 1L }
    }

    override suspend fun setMeteredDownloadPolicy(policy: MeteredDownloadPolicy) {
        dataStore.edit { it[METERED_DOWNLOAD_POLICY] = policy.wireValue }
    }

    override suspend fun setLogLevel(level: AppLogLevel) {
        dataStore.edit { it[LOG_LEVEL] = level.wireValue }
    }

    companion object {
        private const val DATASTORE_NAME = "general_settings"
        internal const val PROXY_PASSWORD_SECRET_KEY = "network.proxy.password"
        private val AUTO_CHECK_UPDATES = booleanPreferencesKey("auto_check_updates")
        private val WIFI_ONLY_UPDATES = booleanPreferencesKey("wifi_only_updates")
        private val IGNORED_UPDATE_VERSION_CODE = intPreferencesKey("ignored_update_version_code")
        private val DOWNLOAD_MIRROR = stringPreferencesKey("download_mirror")
        private val GITHUB_MIRROR = stringPreferencesKey("github_mirror")
        private val GITHUB_CUSTOM_MIRROR_URL = stringPreferencesKey("github_custom_mirror_url")
        private val HUGGINGFACE_MIRROR = stringPreferencesKey("huggingface_mirror")
        private val HUGGINGFACE_CUSTOM_MIRROR_URL =
            stringPreferencesKey("huggingface_custom_mirror_url")
        private val PROXY_MODE = stringPreferencesKey("network_proxy_mode")
        private val PROXY_URL = stringPreferencesKey("network_proxy_url")
        private val PROXY_USERNAME = stringPreferencesKey("network_proxy_username")
        private val PROXY_PASSWORD = stringPreferencesKey("network_proxy_password")
        private val PROXY_BYPASS = stringPreferencesKey("network_proxy_bypass")
        private val PROXY_BYPASS_LAN_V2_MIGRATED =
            booleanPreferencesKey("network_proxy_bypass_lan_v2_migrated")
        private val METERED_DOWNLOAD_POLICY = stringPreferencesKey("metered_download_policy")
        private val LOG_LEVEL = stringPreferencesKey("log_level")

        @JvmStatic
        fun create(
            context: Context,
            isDebugBuild: Boolean,
            secretStore: SyncSecretStorePort? = null,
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
                secretStore = secretStore,
            )

        private class InMemorySyncSecretStore : SyncSecretStorePort {
            private val values = mutableMapOf<String, ByteArray>()

            override suspend fun get(logicalKey: String): ByteArray? = values[logicalKey]?.copyOf()

            override suspend fun set(logicalKey: String, value: ByteArray) {
                values[logicalKey] = value.copyOf()
            }

            override suspend fun delete(logicalKey: String) {
                values.remove(logicalKey)
            }
        }
    }
}
