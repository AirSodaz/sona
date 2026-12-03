package com.sona.android.adapters.android.settings

import androidx.datastore.core.handlers.ReplaceFileCorruptionHandler
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.emptyPreferences
import androidx.datastore.preferences.core.stringPreferencesKey
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.NetworkProxyConfig
import com.sona.android.application.settings.NetworkProxyMode
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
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
}
