package com.sona.android.app.feature.settings

import com.sona.android.app.MainDispatcherRule
import com.sona.android.application.data.FileTransferPort
import com.sona.android.application.settings.AppBuildInfo
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.AppLogPort
import com.sona.android.application.settings.AppUpdateChannel
import com.sona.android.application.settings.DiagnosticsModelCheck
import com.sona.android.application.settings.DiagnosticsPort
import com.sona.android.application.settings.DiagnosticsSummary
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.NetworkProxyConfig
import com.sona.android.application.settings.NetworkProxyMode
import com.sona.android.application.settings.NetworkProxyTestPort
import com.sona.android.application.settings.NetworkStatusPort
import com.sona.android.application.settings.ProxyTestResult
import com.sona.android.application.settings.StorageUsagePort
import com.sona.android.application.settings.StorageUsageSummary
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class GeneralDiagnosticsViewModelTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @Test
    fun `loads storage, diagnostics, updates mirror and log level, and clears caches`() = runTest {
        val repo = InMemoryGeneralSettingsPort()
        val logger = InMemoryAppLogPort()
        val storage = InMemoryStoragePort()
        val transfers = InMemoryFileTransferPort()
        var beforeClearCacheCount = 0
        var cacheClearedCallbackCount = 0
        val vm = GeneralDiagnosticsViewModel(
            generalSettings = repo,
            storageUsage = storage,
            diagnostics = DiagnosticsPort { mic, notif ->
                DiagnosticsSummary(
                    overallStatus = if (mic) "ready" else "attention",
                    deviceAbi = "arm64-v8a",
                    deviceTier = "high",
                    cpuCores = 8,
                    totalMemoryBytes = 8_000_000_000L,
                    availableStorageBytes = 20_000_000_000L,
                    microphonePermissionGranted = mic,
                    notificationPermissionGranted = notif,
                    liveModelCheck = DiagnosticsModelCheck("live", "Volcengine", true, "credential_configured"),
                    batchModelCheck = DiagnosticsModelCheck("batch", "SenseVoice", true, "installed"),
                    logFileSizeBytes = 2048L,
                    scannedAt = "2026-11-28T12:00:00Z",
                )
            },
            appLogs = logger,
            fileTransfers = transfers,
            permissionChecker = { true to true },
            onBeforeClearTempCaches = { beforeClearCacheCount += 1 },
            onUpdateCacheCleared = { cacheClearedCallbackCount += 1 },
            build = AppBuildInfo(
                appName = "Sona",
                versionName = "0.10.7+dev.abc1234.dirty",
                versionCode = 1,
                channel = AppUpdateChannel.DEV,
                semver = "0.10.7",
                commitSha = "abc1234",
                isDirty = true,
                displayVersion = "0.10.7+dev.abc1234.dirty",
                isUpdateSupported = false,
            ),
            networkStatus = NetworkStatusPort { true },
            networkProxyTest = NetworkProxyTestPort { proxy, _ ->
                ProxyTestResult(
                    ok = true,
                    latencyMs = 25L,
                    testedUrl = "https://github.com",
                    error = if (proxy.mode == NetworkProxyMode.CUSTOM) null else null,
                )
            },
        )

        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals("ready", vm.state.value.diagnosticsSummary?.overallStatus)
        assertEquals(2048L, vm.state.value.logSizeBytes)
        assertEquals(0, logger.applyCalls)
        assertTrue(vm.state.value.isMeteredNetwork)

        vm.setGitHubMirror(GitHubMirrorStrategy.GH_NET)
        vm.setHuggingFaceMirror(HuggingFaceMirrorStrategy.HF_MIRROR)
        vm.setMeteredDownloadPolicy(MeteredDownloadPolicy.ALLOW)
        vm.setNetworkProxy(NetworkProxyConfig(mode = NetworkProxyMode.CUSTOM, url = "socks5://127.0.0.1:1080"))
        vm.testNetworkProxy()
        vm.setLogLevel(AppLogLevel.DEBUG)
        vm.clearTemporaryCaches()
        vm.exportLogs("content://test/logs.txt")
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertEquals(1, beforeClearCacheCount)
        assertEquals(1, cacheClearedCallbackCount)
        assertEquals(GitHubMirrorStrategy.GH_NET, vm.state.value.settings.githubMirror)
        assertEquals(HuggingFaceMirrorStrategy.HF_MIRROR, vm.state.value.settings.huggingfaceMirror)
        assertEquals(MeteredDownloadPolicy.ALLOW, vm.state.value.settings.meteredDownloadPolicy)
        assertEquals(NetworkProxyMode.CUSTOM, vm.state.value.settings.networkProxy.mode)
        assertEquals(25L, vm.state.value.proxyTestResult?.latencyMs)
        assertEquals(AppLogLevel.DEBUG, logger.currentLogLevel())
        assertEquals(1, logger.applyCalls)
        val report = transfers.publishedTexts.single()
        assertTrue(report.contains("Sona Android Diagnostics"))
        assertTrue(report.contains("App: Sona v0.10.7+dev.abc1234.dirty (dev, code 1)"))
        assertTrue(report.contains("Commit: abc1234 (dirty)"))
        assertTrue(report.contains("Update Supported: false"))
        assertEquals(GeneralDiagnosticsNotice.LOGS_EXPORTED, vm.state.value.notice)
    }

    @Test
    fun `setNetworkProxy cancels in-flight proxy test and clears proxyTesting flag`() = runTest {
        val gate = CompletableDeferred<ProxyTestResult>()
        val repo = InMemoryGeneralSettingsPort()
        val vm = GeneralDiagnosticsViewModel(
            generalSettings = repo,
            storageUsage = InMemoryStoragePort(),
            diagnostics = DiagnosticsPort { mic, notif ->
                DiagnosticsSummary(
                    overallStatus = "ready",
                    deviceAbi = "arm64-v8a",
                    deviceTier = "high",
                    cpuCores = 8,
                    totalMemoryBytes = 8_000_000_000L,
                    availableStorageBytes = 20_000_000_000L,
                    microphonePermissionGranted = mic,
                    notificationPermissionGranted = notif,
                    liveModelCheck = DiagnosticsModelCheck("live", "Volcengine", true, "credential_configured"),
                    batchModelCheck = DiagnosticsModelCheck("batch", "SenseVoice", true, "installed"),
                    logFileSizeBytes = 0L,
                    scannedAt = "2026-12-03T00:00:00Z",
                )
            },
            appLogs = InMemoryAppLogPort(),
            fileTransfers = InMemoryFileTransferPort(),
            permissionChecker = { true to true },
            onBeforeClearTempCaches = {},
            onUpdateCacheCleared = {},
            build = AppBuildInfo(
                appName = "Sona",
                versionName = "0.10.8",
                versionCode = 1,
                channel = AppUpdateChannel.DEV,
            ),
            networkStatus = NetworkStatusPort { false },
            networkProxyTest = NetworkProxyTestPort { _, _ -> gate.await() },
        )
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        vm.testNetworkProxy()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(vm.state.value.proxyTesting)

        vm.setNetworkProxy(NetworkProxyConfig(mode = NetworkProxyMode.DIRECT))
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertFalse(vm.state.value.proxyTesting)
        assertNull(vm.state.value.proxyTestResult)
    }

    private class InMemoryGeneralSettingsPort : GeneralSettingsPort {
        private val flow = MutableStateFlow(GeneralSettings())
        override val settings: Flow<GeneralSettings> = flow
        override suspend fun load(): GeneralSettings = flow.value
        override suspend fun setAutoCheckUpdates(enabled: Boolean) {
            flow.value = flow.value.copy(autoCheckUpdates = enabled)
        }
        override suspend fun setIgnoredUpdateVersionCode(versionCode: Int?) {
            flow.value = flow.value.copy(ignoredUpdateVersionCode = versionCode)
        }
        override suspend fun setGitHubMirror(strategy: GitHubMirrorStrategy) {
            flow.value = flow.value.copy(githubMirror = strategy)
        }
        override suspend fun setGitHubCustomMirrorUrl(url: String?) {
            flow.value = flow.value.copy(githubCustomMirrorUrl = url)
        }
        override suspend fun setHuggingFaceMirror(strategy: HuggingFaceMirrorStrategy) {
            flow.value = flow.value.copy(huggingfaceMirror = strategy)
        }
        override suspend fun setHuggingFaceCustomMirrorUrl(url: String?) {
            flow.value = flow.value.copy(huggingfaceCustomMirrorUrl = url)
        }
        override suspend fun setNetworkProxy(proxy: NetworkProxyConfig) {
            flow.value = flow.value.copy(networkProxy = proxy)
        }
        override suspend fun setMeteredDownloadPolicy(policy: MeteredDownloadPolicy) {
            flow.value = flow.value.copy(meteredDownloadPolicy = policy)
        }
        override suspend fun setLogLevel(level: AppLogLevel) {
            flow.value = flow.value.copy(logLevel = level)
        }
    }

    private class InMemoryStoragePort : StorageUsagePort {
        private var cacheBytes = 4096L
        override suspend fun loadSummary(): StorageUsageSummary = StorageUsageSummary(
            totalAppBytes = 10_000L + cacheBytes,
            audioBytes = 4_000L,
            databaseBytes = 2_000L,
            localModelsBytes = 4_000L,
            updateCacheBytes = cacheBytes,
            tempCacheBytes = 0L,
            availableDeviceBytes = 50_000_000L,
        )
        override suspend fun clearTempCaches(): Long {
            val freed = cacheBytes
            cacheBytes = 0L
            return freed
        }
    }

    private class InMemoryAppLogPort : AppLogPort {
        private var level = AppLogLevel.INFO
        private var size = 2048L
        var applyCalls = 0
        override fun currentLogLevel(): AppLogLevel = level
        override fun applyLogLevel(level: AppLogLevel) {
            applyCalls += 1
            this.level = level
        }
        override suspend fun logSizeBytes(): Long = size
        override suspend fun readRecentLogs(maxBytes: Int): String = "sample log line"
        override suspend fun clearLogs() {
            size = 0L
        }
    }

    private class InMemoryFileTransferPort : FileTransferPort {
        val publishedTexts = mutableListOf<String>()
        override suspend fun stageImport(sourceUri: String): String = ""
        override suspend fun publishExport(stagedPath: String, destinationUri: String) = Unit
        override suspend fun createExportStagingPath(fileName: String): String = ""
        override suspend fun cleanup(path: String) = Unit
        override suspend fun publishText(text: String, destinationUri: String) {
            publishedTexts += text
        }
    }
}
