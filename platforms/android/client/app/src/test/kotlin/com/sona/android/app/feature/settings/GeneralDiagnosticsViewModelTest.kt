package com.sona.android.app.feature.settings

import com.sona.android.app.MainDispatcherRule
import com.sona.android.application.data.FileTransferPort
import com.sona.android.application.settings.AppBuildInfo
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.AppLogPort
import com.sona.android.application.settings.AppUpdateChannel
import com.sona.android.application.settings.AudioCleanupReport
import com.sona.android.application.settings.DiagnosticsModelCheck
import com.sona.android.application.settings.DiagnosticsPort
import com.sona.android.application.settings.DiagnosticsSummary
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.NetworkStatusPort
import com.sona.android.application.settings.StorageUsagePort
import com.sona.android.application.settings.StorageUsageSummary
import java.time.ZoneOffset
import java.util.Locale
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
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
        )

        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals("ready", vm.state.value.diagnosticsSummary?.overallStatus)
        assertEquals(2048L, vm.state.value.logSizeBytes)
        assertEquals(0, logger.applyCalls)
        assertTrue(vm.state.value.isMeteredNetwork)

        vm.setGitHubMirror(GitHubMirrorStrategy.GH_NET)
        vm.setHuggingFaceMirror(HuggingFaceMirrorStrategy.HF_MIRROR)
        vm.setMeteredDownloadPolicy(MeteredDownloadPolicy.ALLOW)
        vm.setLogLevel(AppLogLevel.DEBUG)
        vm.clearTemporaryCaches()
        vm.exportLogs("content://test/logs.txt")
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertEquals(1, beforeClearCacheCount)
        assertEquals(1, cacheClearedCallbackCount)
        assertEquals(GitHubMirrorStrategy.GH_NET, vm.state.value.settings.githubMirror)
        assertEquals(HuggingFaceMirrorStrategy.HF_MIRROR, vm.state.value.settings.huggingfaceMirror)
        assertEquals(MeteredDownloadPolicy.ALLOW, vm.state.value.settings.meteredDownloadPolicy)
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
    fun `cleanup requires a fresh preview and protects newly active recordings`() = runTest {
        val storage = InMemoryStoragePort()
        var protected = setOf("playing")
        var refreshes = 0
        val vm = GeneralDiagnosticsViewModel(
            generalSettings = InMemoryGeneralSettingsPort(), storageUsage = storage,
            diagnostics = DiagnosticsPort { _, _ -> error("unexpected diagnostics") },
            appLogs = InMemoryAppLogPort(), fileTransfers = InMemoryFileTransferPort(),
            permissionChecker = { false to false }, deferInitialLoad = true,
            protectedHistoryIds = { protected }, onAudioCleaned = { refreshes++ },
        )
        vm.previewAudioCleanup(null)
        vm.previewAudioCleanup(-1)
        vm.confirmAudioCleanup()
        assertEquals(0, storage.previews)
        vm.previewAudioCleanup(0)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(2L, vm.state.value.audioPreview?.report?.removedCount)
        vm.dismissAudioPreview()
        vm.confirmAudioCleanup()
        assertTrue(storage.removals.isEmpty())
        vm.previewAudioCleanup(30)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        protected = setOf("queued")
        vm.confirmAudioCleanup()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(storage.removals.isEmpty())
        assertEquals(1L, vm.state.value.audioPreview?.report?.removedCount)
        vm.confirmAudioCleanup()
        vm.confirmAudioCleanup()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(listOf(30 to setOf("playing", "queued")), storage.removals)
        assertEquals(1, refreshes)
        assertEquals(null, vm.state.value.audioPreview)
        assertEquals(1L, vm.state.value.audioCleanupResult?.removedCount)
    }

    @Test
    fun `auto audio cleanup runs once per day when retention is finite and skips when forever`() = runTest {
        val repo = InMemoryGeneralSettingsPort()
        val storage = InMemoryStoragePort()
        var currentDay = "2026-12-23"
        var refreshes = 0
        val vm = GeneralDiagnosticsViewModel(
            generalSettings = repo,
            storageUsage = storage,
            diagnostics = DiagnosticsPort { _, _ -> error("unexpected diagnostics") },
            appLogs = InMemoryAppLogPort(),
            fileTransfers = InMemoryFileTransferPort(),
            permissionChecker = { false to false },
            protectedHistoryIds = { setOf("active") },
            onAudioCleaned = { refreshes++ },
            localDayKeyProvider = { currentDay },
            deferInitialLoad = true,
        )

        // Default keep forever (null) performs no cleanup.
        vm.runAutoAudioCleanupIfDue()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(storage.removals.isEmpty())

        // Changing retention clears stale preview/result and defers auto-cleanup until next run/day.
        vm.setHistoryAudioRetentionDays(7)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(7, vm.state.value.settings.historyAudioRetentionDays)
        vm.runAutoAudioCleanupIfDue()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(storage.removals.isEmpty())

        // Next day triggers automatic cleanup once.
        currentDay = "2026-12-24"
        vm.runAutoAudioCleanupIfDue()
        vm.runAutoAudioCleanupIfDue()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(listOf(7 to setOf("active")), storage.removals)
        assertEquals(1, refreshes)
    }

    @Test
    fun `auto audio cleanup retries after failure and failed retention save does not suppress it`() = runTest {
        val repo = InMemoryGeneralSettingsPort().apply {
            setHistoryAudioRetentionDays(7)
        }
        val storage = InMemoryStoragePort().apply {
            failNextCleanup = true
        }
        val vm = GeneralDiagnosticsViewModel(
            generalSettings = repo,
            storageUsage = storage,
            diagnostics = DiagnosticsPort { _, _ -> error("unexpected diagnostics") },
            appLogs = InMemoryAppLogPort(),
            fileTransfers = InMemoryFileTransferPort(),
            permissionChecker = { false to false },
            localDayKeyProvider = { "2026-12-23" },
            deferInitialLoad = true,
        )

        // Failed retention update leaves auto-cleanup eligible for today.
        repo.failNextRetentionWrite = true
        vm.setHistoryAudioRetentionDays(30)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(GeneralDiagnosticsNotice.OPERATION_FAILED, vm.state.value.notice)
        assertEquals(7, repo.load().historyAudioRetentionDays)

        // First auto-cleanup fails and resets the day key so the next trigger retries.
        vm.runAutoAudioCleanupIfDue()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(0, storage.removals.size)

        vm.runAutoAudioCleanupIfDue()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(listOf(7 to emptySet<String>()), storage.removals)
    }

    @Test
    fun `manual preview waits for in-flight auto cleanup and auto cleanup respects retention changes while suspended`() = runTest {
        val repo = InMemoryGeneralSettingsPort().apply {
            setHistoryAudioRetentionDays(7)
        }
        val gate = CompletableDeferred<Unit>()
        val events = mutableListOf<String>()
        val storage = InMemoryStoragePort().apply {
            onCleanup = {
                events += "auto-start"
                gate.await()
                events += "auto-end"
            }
            onPreview = {
                events += "preview"
            }
        }
        val vm = GeneralDiagnosticsViewModel(
            generalSettings = repo,
            storageUsage = storage,
            diagnostics = DiagnosticsPort { _, _ -> error("unexpected diagnostics") },
            appLogs = InMemoryAppLogPort(),
            fileTransfers = InMemoryFileTransferPort(),
            permissionChecker = { false to false },
            localDayKeyProvider = { "2026-12-23" },
            deferInitialLoad = true,
        )

        vm.runAutoAudioCleanupIfDue()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        vm.previewAudioCleanup(7)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(listOf("auto-start"), events)

        gate.complete(Unit)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(listOf("auto-start", "auto-end", "preview"), events)

        // Verify changing retention to forever while protectedHistoryIds suspends aborts cleanup.
        val protectGate = CompletableDeferred<Unit>()
        val repo2 = InMemoryGeneralSettingsPort().apply {
            setHistoryAudioRetentionDays(7)
        }
        val storage2 = InMemoryStoragePort()
        val vm2 = GeneralDiagnosticsViewModel(
            generalSettings = repo2,
            storageUsage = storage2,
            diagnostics = DiagnosticsPort { _, _ -> error("unexpected diagnostics") },
            appLogs = InMemoryAppLogPort(),
            fileTransfers = InMemoryFileTransferPort(),
            permissionChecker = { false to false },
            protectedHistoryIds = {
                protectGate.await()
                emptySet()
            },
            localDayKeyProvider = { "2026-12-23" },
            deferInitialLoad = true,
        )
        vm2.runAutoAudioCleanupIfDue()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        vm2.setHistoryAudioRetentionDays(null)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        protectGate.complete(Unit)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(storage2.removals.isEmpty())
    }

    @Test
    fun `loads redacted recent logs preview and clears it when logs are cleared`() = runTest {
        val logger = InMemoryAppLogPort(sampleLogs = "Authorization: Bearer super-secret-token\nline 2")
        val vm = GeneralDiagnosticsViewModel(
            generalSettings = InMemoryGeneralSettingsPort(),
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
                    scannedAt = "2026-11-28T12:00:00Z",
                )
            },
            appLogs = logger,
            fileTransfers = InMemoryFileTransferPort(),
            permissionChecker = { true to true },
            deferInitialLoad = true,
        )

        vm.loadRecentLogsPreview()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        val preview = vm.state.value.recentLogsPreview
        assertNotNull(preview)
        assertFalse(preview.orEmpty().contains("super-secret-token"))
        assertTrue(preview.orEmpty().contains("line 2"))
        assertFalse(vm.state.value.loadingLogsPreview)

        vm.clearLogs()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertEquals(0L, vm.state.value.logSizeBytes)
        assertEquals("", vm.state.value.recentLogsPreview)
    }

    @Test
    fun `diagnostics helpers route model checks and format scan timestamps`() {
        assertEquals(
            SettingsSection.ONLINE_MODELS,
            targetSectionForModelCheck(DiagnosticsModelCheck("live", "Volcengine", false, "credential_missing")),
        )
        assertEquals(
            SettingsSection.ONLINE_MODELS,
            targetSectionForModelCheck(DiagnosticsModelCheck("live", "Volcengine", true, "credential_configured")),
        )
        assertEquals(
            SettingsSection.LOCAL_MODELS,
            targetSectionForModelCheck(DiagnosticsModelCheck("batch", "SenseVoice", false, "model_missing")),
        )
        assertEquals(
            SettingsSection.LOCAL_MODELS,
            targetSectionForModelCheck(DiagnosticsModelCheck("batch", "SenseVoice", true, "installed")),
        )
        assertNotNull(formatDiagnosticScanTime("2026-11-28T12:30:00Z", ZoneOffset.UTC, Locale.US))
        assertNull(formatDiagnosticScanTime("not-a-timestamp", ZoneOffset.UTC, Locale.US))
        assertNull(formatDiagnosticScanTime("", ZoneOffset.UTC, Locale.US))
    }

    private class InMemoryGeneralSettingsPort : GeneralSettingsPort {
        private val flow = MutableStateFlow(GeneralSettings())
        var failNextRetentionWrite = false
        override val settings: Flow<GeneralSettings> = flow
        override suspend fun load(): GeneralSettings = flow.value
        override suspend fun setAutoCheckUpdates(enabled: Boolean) {
            flow.value = flow.value.copy(autoCheckUpdates = enabled)
        }
        override suspend fun setAutoDownloadUpdates(enabled: Boolean) {
            flow.value = flow.value.copy(autoDownloadUpdates = enabled)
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
        override suspend fun setMeteredDownloadPolicy(policy: MeteredDownloadPolicy) {
            flow.value = flow.value.copy(meteredDownloadPolicy = policy)
        }
        override suspend fun setLogLevel(level: AppLogLevel) {
            flow.value = flow.value.copy(logLevel = level)
        }
        override suspend fun setHistoryAudioRetentionDays(days: Int?) {
            if (failNextRetentionWrite) {
                failNextRetentionWrite = false
                error("save failed")
            }
            flow.value = flow.value.copy(historyAudioRetentionDays = days)
        }
    }

    private class InMemoryStoragePort : StorageUsagePort {
        var previews = 0
        var failNextCleanup = false
        var onCleanup: (suspend () -> Unit)? = null
        var onPreview: (suspend () -> Unit)? = null
        val removals = mutableListOf<Pair<Int, Set<String>>>()
        override suspend fun previewAudioCleanup(days: Int, excluded: Set<String>): AudioCleanupReport {
            onPreview?.invoke()
            previews++
            return AudioCleanupReport(3, 3L - excluded.size, 100, 0, 0, excluded.size.toLong())
        }
        override suspend fun cleanupAudio(days: Int, excluded: Set<String>): AudioCleanupReport {
            onCleanup?.invoke()
            if (failNextCleanup) {
                failNextCleanup = false
                error("transient cleanup error")
            }
            removals += days to excluded
            return AudioCleanupReport(3, 3L - excluded.size, 100, 0, 0, excluded.size.toLong())
        }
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

    private class InMemoryAppLogPort(
        private val sampleLogs: String = "sample log line",
    ) : AppLogPort {
        private var level = AppLogLevel.INFO
        private var size = 2048L
        var applyCalls = 0
        override fun currentLogLevel(): AppLogLevel = level
        override fun applyLogLevel(level: AppLogLevel) {
            applyCalls += 1
            this.level = level
        }
        override suspend fun logSizeBytes(): Long = size
        override suspend fun readRecentLogs(maxBytes: Int): String = sampleLogs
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
