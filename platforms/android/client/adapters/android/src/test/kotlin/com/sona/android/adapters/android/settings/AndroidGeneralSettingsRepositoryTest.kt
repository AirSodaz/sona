package com.sona.android.adapters.android.settings

import androidx.datastore.core.handlers.ReplaceFileCorruptionHandler
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.emptyPreferences
import androidx.datastore.preferences.core.stringPreferencesKey
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.DEFAULT_PROXY_BYPASS
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.LEGACY_DEFAULT_PROXY_BYPASS
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.NetworkProxyConfig
import com.sona.android.application.settings.NetworkProxyMode
import com.sona.android.application.sync.SyncSecretStorePort
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class AndroidGeneralSettingsRepositoryTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    @Test
    fun `general settings default values and mutations persist cleanly`() = runTest {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        val dataStore = PreferenceDataStoreFactory.create(
            corruptionHandler = ReplaceFileCorruptionHandler { emptyPreferences() },
            scope = scope,
            produceFile = { File(temporaryFolder.newFolder("ds"), "general.preferences_pb") },
        )
        try {
            val repo = AndroidGeneralSettingsRepository(dataStore, AppLogLevel.INFO)
            assertEquals(GeneralSettings(), repo.load())

            val customProxy = NetworkProxyConfig(
                mode = NetworkProxyMode.CUSTOM,
                url = "socks5://127.0.0.1:1080",
                username = "alice",
                password = "secret",
                bypass = "localhost,127.0.0.1,::1,*.internal.example",
            )
            repo.setAutoCheckUpdates(false)
            repo.setMeteredDownloadPolicy(MeteredDownloadPolicy.BLOCK)
            repo.setIgnoredUpdateVersionCode(42)
            repo.setGitHubMirror(GitHubMirrorStrategy.CUSTOM)
            repo.setGitHubCustomMirrorUrl("https://gh.example.com")
            repo.setHuggingFaceMirror(HuggingFaceMirrorStrategy.HF_MIRROR)
            repo.setNetworkProxy(customProxy)
            repo.setLogLevel(AppLogLevel.DEBUG)

            assertEquals(
                GeneralSettings(
                    autoCheckUpdates = false,
                    ignoredUpdateVersionCode = 42,
                    githubMirror = GitHubMirrorStrategy.CUSTOM,
                    githubCustomMirrorUrl = "https://gh.example.com",
                    huggingfaceMirror = HuggingFaceMirrorStrategy.HF_MIRROR,
                    networkProxy = customProxy,
                    meteredDownloadPolicy = MeteredDownloadPolicy.BLOCK,
                    logLevel = AppLogLevel.DEBUG,
                ),
                repo.settings.first(),
            )

            repo.setIgnoredUpdateVersionCode(null)
            assertNull(repo.load().ignoredUpdateVersionCode)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun `legacy downloadMirror and wifiOnlyUpdates migrate into split mirrors and metered policy`() = runTest {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        val dataStore = PreferenceDataStoreFactory.create(
            corruptionHandler = ReplaceFileCorruptionHandler { emptyPreferences() },
            scope = scope,
            produceFile = { File(temporaryFolder.newFolder("ds-legacy"), "general.preferences_pb") },
        )
        try {
            dataStore.edit { prefs ->
                prefs[stringPreferencesKey("download_mirror")] = "hf-mirror"
                prefs[booleanPreferencesKey("wifi_only_updates")] = true
            }
            val repo = AndroidGeneralSettingsRepository(dataStore, AppLogLevel.INFO)
            val loaded = repo.load()
            assertEquals(GitHubMirrorStrategy.AUTO, loaded.githubMirror)
            assertEquals(HuggingFaceMirrorStrategy.HF_MIRROR, loaded.huggingfaceMirror)
            assertEquals(MeteredDownloadPolicy.BLOCK, loaded.meteredDownloadPolicy)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun `proxy password persists only in secretStore and migrates legacy plaintext entries`() = runTest {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        val dataStore = PreferenceDataStoreFactory.create(
            corruptionHandler = ReplaceFileCorruptionHandler { emptyPreferences() },
            scope = scope,
            produceFile = { File(temporaryFolder.newFolder("ds-secrets"), "general.preferences_pb") },
        )
        val secretStore = FakeSyncSecretStore()
        try {
            dataStore.edit { prefs ->
                prefs[stringPreferencesKey("network_proxy_mode")] = "custom"
                prefs[stringPreferencesKey("network_proxy_url")] = "http://127.0.0.1:7890"
                prefs[stringPreferencesKey("network_proxy_username")] = "legacy-user"
                prefs[stringPreferencesKey("network_proxy_password")] = "legacy-secret"
                prefs[stringPreferencesKey("network_proxy_bypass")] = LEGACY_DEFAULT_PROXY_BYPASS
            }

            val repo = AndroidGeneralSettingsRepository(dataStore, AppLogLevel.INFO, secretStore)
            val migrated = repo.load()
            assertEquals("legacy-secret", migrated.networkProxy.password)
            assertEquals(DEFAULT_PROXY_BYPASS, migrated.networkProxy.bypass)
            assertEquals(
                "legacy-secret",
                secretStore.get(AndroidGeneralSettingsRepository.PROXY_PASSWORD_SECRET_KEY)?.decodeToString(),
            )
            val rawAfterMigration = dataStore.data.first()
            assertFalse(rawAfterMigration.contains(stringPreferencesKey("network_proxy_password")))

            repo.setNetworkProxy(
                NetworkProxyConfig(
                    mode = NetworkProxyMode.CUSTOM,
                    url = "http://alice:top-secret@127.0.0.1:7890",
                    bypass = LEGACY_DEFAULT_PROXY_BYPASS,
                ),
            )
            val updated = repo.load()
            assertEquals("http://127.0.0.1:7890", updated.networkProxy.url)
            assertEquals("alice", updated.networkProxy.username)
            assertEquals("top-secret", updated.networkProxy.password)
            assertEquals(LEGACY_DEFAULT_PROXY_BYPASS, updated.networkProxy.bypass)
            assertFalse(dataStore.data.first().contains(stringPreferencesKey("network_proxy_password")))
            assertEquals(
                "top-secret",
                secretStore.get(AndroidGeneralSettingsRepository.PROXY_PASSWORD_SECRET_KEY)?.decodeToString(),
            )
        } finally {
            scope.cancel()
        }
    }

    private class FakeSyncSecretStore : SyncSecretStorePort {
        private val entries = mutableMapOf<String, ByteArray>()

        override suspend fun get(logicalKey: String): ByteArray? = entries[logicalKey]?.copyOf()

        override suspend fun set(logicalKey: String, value: ByteArray) {
            entries[logicalKey] = value.copyOf()
        }

        override suspend fun delete(logicalKey: String) {
            entries.remove(logicalKey)
        }
    }
}
