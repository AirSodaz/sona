package com.sona.android.app.feature.settings

import com.sona.android.app.MainDispatcherRule
import com.sona.android.application.settings.ApkInstallerPort
import com.sona.android.application.settings.AppApkAsset
import com.sona.android.application.settings.AppBuildInfo
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.AppReleaseInfo
import com.sona.android.application.settings.AppUpdateChannel
import com.sona.android.application.settings.AppUpdateDownloadPort
import com.sona.android.application.settings.AppUpdateDownloadProgress
import com.sona.android.application.settings.AppUpdateDownloadStage
import com.sona.android.application.settings.AppUpdateErrorCategory
import com.sona.android.application.settings.AppUpdatePort
import com.sona.android.application.settings.CheckForAppUpdate
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.MirrorPreferences
import com.sona.android.application.settings.NetworkStatusPort
import java.net.SocketTimeoutException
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

class AboutSettingsViewModelTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @Test
    fun `startup check runs once and keeps silent check idle when already up to date`() = runTest {
        val updates = FakeUpdatePort(release(versionCode = 11))
        val settings = FakeGeneralSettingsPort(GeneralSettings(autoCheckUpdates = true))
        val viewModel = viewModel(updates, settings = settings)

        viewModel.checkOnStartupIfEnabled()
        viewModel.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertEquals(1, updates.calls)
        assertTrue(viewModel.state.value.updateStatus is AboutUpdateStatus.Idle)
    }

    @Test
    fun `startup check publishes an available update when newer version exists`() = runTest {
        val updates = FakeUpdatePort(release(versionCode = 12))
        val settings = FakeGeneralSettingsPort(GeneralSettings(autoCheckUpdates = true))
        val viewModel = viewModel(updates, settings = settings)

        viewModel.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertEquals(1, updates.calls)
        assertTrue(viewModel.state.value.updateStatus is AboutUpdateStatus.UpdateAvailable)
    }

    @Test
    fun `startup check respects autoCheckUpdates and ignored version code`() = runTest {
        val updates = FakeUpdatePort(release(versionCode = 12))
        val settings = FakeGeneralSettingsPort(
            GeneralSettings(autoCheckUpdates = false, ignoredUpdateVersionCode = 12),
        )
        val disabledVm = viewModel(updates, settings = settings)
        disabledVm.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(0, updates.calls)

        settings.setAutoCheckUpdates(true)
        val enabledVm = viewModel(updates, settings = settings)
        enabledVm.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertEquals(1, updates.calls)
        val status = enabledVm.state.value.updateStatus as AboutUpdateStatus.UpdateAvailable
        assertTrue(status.isIgnored)
        assertFalse(enabledVm.state.value.hasActionableUpdateBadge)
        assertFalse(enabledVm.state.value.showStartupBanner)
    }

    @Test
    fun `manual retry checks again after a manual check error`() = runTest {
        val updates = FakeUpdatePort(release()).apply {
            failure = SocketTimeoutException("network detail")
        }
        val viewModel = viewModel(updates)

        viewModel.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(viewModel.state.value.updateStatus is AboutUpdateStatus.Error)

        updates.failure = null
        viewModel.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertEquals(2, updates.calls)
        assertTrue(viewModel.state.value.updateStatus is AboutUpdateStatus.UpdateAvailable)
    }

    @Test
    fun `concurrent checks are suppressed`() = runTest {
        val updates = FakeUpdatePort(release()).apply { gate = CompletableDeferred() }
        val viewModel = viewModel(updates)

        viewModel.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        viewModel.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertEquals(1, updates.calls)
        assertTrue(viewModel.state.value.updateStatus is AboutUpdateStatus.Checking)
        updates.gate?.complete(Unit)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
    }

    @OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
    @Test
    fun `equal version is reported as up to date and resets to idle after delay or dispose`() = runTest {
        val updates = FakeUpdatePort(release(versionCode = 11))
        val viewModel = viewModel(updates)

        viewModel.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(viewModel.state.value.updateStatus is AboutUpdateStatus.UpToDate)

        mainDispatcherRule.dispatcher.scheduler.advanceTimeBy(AboutSettingsViewModel.UPTODATE_RESET_DELAY_MS)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(viewModel.state.value.updateStatus is AboutUpdateStatus.Idle)

        viewModel.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(viewModel.state.value.updateStatus is AboutUpdateStatus.UpToDate)

        viewModel.resetStatus()
        assertTrue(viewModel.state.value.updateStatus is AboutUpdateStatus.Idle)
    }

    @Test
    fun `update check is skipped when channel is dev or ci`() = runTest {
        val updates = FakeUpdatePort(release())
        for (channel in listOf(AppUpdateChannel.DEV, AppUpdateChannel.CI)) {
            val downloader = FakeDownloader()
            val unsupportedBuild = build().copy(channel = channel, isUpdateSupported = false)
            val viewModel = AboutSettingsViewModel(
                build = unsupportedBuild,
                checkForAppUpdate = CheckForAppUpdate(updates),
                updateDownloader = downloader,
            )

            viewModel.checkOnStartupIfEnabled()
            mainDispatcherRule.dispatcher.scheduler.runCurrent()
            assertEquals(0, updates.calls)
            assertEquals(1, downloader.cleanupCalls)

            viewModel.checkForUpdates()
            mainDispatcherRule.dispatcher.scheduler.runCurrent()
            assertEquals(0, updates.calls)
        }
    }

    @Test
    fun `metered network prompts for confirmation or blocks when meteredDownloadPolicy is block`() = runTest {
        val updates = FakeUpdatePort(releaseWithAsset())
        val settings = FakeGeneralSettingsPort(
            GeneralSettings(meteredDownloadPolicy = MeteredDownloadPolicy.ASK),
        )
        val installer = FakeApkInstaller(canInstall = true)
        val downloader = FakeDownloader()
        val vm = viewModel(
            updates = updates,
            downloader = downloader,
            installer = installer,
            settings = settings,
            networkStatus = NetworkStatusPort { true },
        )

        vm.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        vm.startDownload()
        assertTrue(vm.state.value.showCellularConfirmDialog)

        vm.confirmCellularDownload()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertFalse(vm.state.value.showCellularConfirmDialog)
        assertTrue(vm.state.value.updateStatus is AboutUpdateStatus.ReadyToInstall)
        assertEquals("/cache/sona-update-12.apk", installer.installedPath)

        settings.setMeteredDownloadPolicy(MeteredDownloadPolicy.BLOCK)
        val wifiOnlyVm = viewModel(
            updates = updates,
            downloader = downloader,
            installer = installer,
            settings = settings,
            networkStatus = NetworkStatusPort { true },
        )
        wifiOnlyVm.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        wifiOnlyVm.startDownload()
        val error = wifiOnlyVm.state.value.updateStatus as AboutUpdateStatus.Error
        assertEquals(AppUpdateErrorCategory.WIFI_REQUIRED, error.category)

        settings.setMeteredDownloadPolicy(MeteredDownloadPolicy.ALLOW)
        val allowInstaller = FakeApkInstaller(canInstall = true)
        val allowVm = viewModel(
            updates = updates,
            downloader = FakeDownloader(),
            installer = allowInstaller,
            settings = settings,
            networkStatus = NetworkStatusPort { true },
        )
        allowVm.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        allowVm.startDownload()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertFalse(allowVm.state.value.showCellularConfirmDialog)
        assertEquals("/cache/sona-update-12.apk", allowInstaller.installedPath)

        settings.setMeteredDownloadPolicy(MeteredDownloadPolicy.ASK)
        val retryVm = viewModel(
            updates = updates,
            downloader = FakeDownloader(),
            installer = FakeApkInstaller(canInstall = true),
            settings = settings,
            networkStatus = NetworkStatusPort { true },
        )
        retryVm.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        retryVm.retryDownloadWithMirror(GitHubMirrorStrategy.GH_PROXY)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(retryVm.state.value.showCellularConfirmDialog)
        assertEquals(GitHubMirrorStrategy.GH_PROXY, retryVm.state.value.githubMirror)
    }

    @Test
    fun `install permission flow resumes automatically on host resume`() = runTest {
        val updates = FakeUpdatePort(releaseWithAsset())
        val installer = FakeApkInstaller(canInstall = false)
        val downloader = FakeDownloader()
        val vm = viewModel(
            updates = updates,
            downloader = downloader,
            installer = installer,
            networkStatus = NetworkStatusPort { false },
        )

        vm.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        vm.startDownload()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertTrue(vm.state.value.showInstallPermissionDialog)
        assertNull(installer.installedPath)

        vm.openInstallPermissionSettings()
        assertTrue(installer.openedSettings)
        installer.canInstall = true
        vm.onHostResumed()

        assertEquals("/cache/sona-update-12.apk", installer.installedPath)
        assertFalse(vm.state.value.showInstallPermissionDialog)
    }

    @Test
    fun `manual check during silent startup check promotes to visible checking without duplicate request`() = runTest {
        val updates = FakeUpdatePort(release()).apply { gate = CompletableDeferred() }
        val settings = FakeGeneralSettingsPort(GeneralSettings(autoCheckUpdates = true))
        val vm = viewModel(updates = updates, settings = settings)

        vm.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(1, updates.calls)

        vm.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(1, updates.calls)
        assertTrue(vm.state.value.updateStatus is AboutUpdateStatus.Checking)

        updates.gate?.complete(Unit)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(viewModelStatusIsUpdateAvailable(vm))
    }

    @Test
    fun `clearing update cache reverts ready-to-install back to update available`() = runTest {
        val updates = FakeUpdatePort(releaseWithAsset())
        val installer = FakeApkInstaller(canInstall = true)
        val downloader = FakeDownloader()
        val notifications = FakeNotificationPort()
        val vm = AboutSettingsViewModel(
            build = build(),
            checkForAppUpdate = CheckForAppUpdate(updates),
            updateDownloader = downloader,
            apkInstaller = installer,
            networkStatus = NetworkStatusPort { false },
            notificationPort = notifications,
        )

        vm.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        vm.startDownload()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(vm.state.value.updateStatus is AboutUpdateStatus.ReadyToInstall)
        assertEquals(1, notifications.readyCount)

        vm.onUpdateCacheCleared()
        assertTrue(vm.state.value.updateStatus is AboutUpdateStatus.UpdateAvailable)
        assertEquals(1, notifications.cancelCount)
    }

    @Test
    fun `returning from install settings without permission clears pending install path`() = runTest {
        val updates = FakeUpdatePort(releaseWithAsset())
        val installer = FakeApkInstaller(canInstall = false)
        val downloader = FakeDownloader()
        val vm = viewModel(
            updates = updates,
            downloader = downloader,
            installer = installer,
            networkStatus = NetworkStatusPort { false },
        )

        vm.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        vm.startDownload()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals("/cache/sona-update-12.apk", vm.state.value.pendingInstallApkPath)

        vm.openInstallPermissionSettings()
        vm.onHostResumed()
        assertNull(vm.state.value.pendingInstallApkPath)
        assertNull(installer.installedPath)
    }

    @Test
    fun `cancelDownloadAndAwait cancels active download and restores update available`() = runTest {
        val gate = CompletableDeferred<Unit>()
        val updates = FakeUpdatePort(releaseWithAsset())
        val downloader = object : AppUpdateDownloadPort {
            override suspend fun downloadApk(
                asset: AppApkAsset,
                versionCode: Int,
                mirror: MirrorPreferences,
                onProgress: (AppUpdateDownloadProgress) -> Unit,
            ): String {
                onProgress(AppUpdateDownloadProgress(128L, 1024L, AppUpdateDownloadStage.DOWNLOADING))
                gate.await()
                return "/cache/sona-update-$versionCode.apk"
            }

            override suspend fun findCachedApk(release: AppReleaseInfo, supportedAbis: List<String>) = null
            override suspend fun cleanupStaleUpdates(currentVersionCode: Int) = Unit
            override suspend fun clearCachedUpdates(): Long = 0L
        }
        val vm = viewModel(
            updates = updates,
            downloader = downloader,
            installer = FakeApkInstaller(canInstall = true),
            networkStatus = NetworkStatusPort { false },
        )

        vm.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        vm.startDownload()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(vm.state.value.updateStatus is AboutUpdateStatus.Downloading)

        vm.cancelDownloadAndAwait()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(vm.state.value.updateStatus is AboutUpdateStatus.UpdateAvailable)
    }

    private fun viewModelStatusIsUpdateAvailable(vm: AboutSettingsViewModel): Boolean =
        vm.state.value.updateStatus is AboutUpdateStatus.UpdateAvailable

    private fun viewModel(
        updates: AppUpdatePort,
        downloader: AppUpdateDownloadPort? = null,
        installer: ApkInstallerPort? = null,
        settings: GeneralSettingsPort? = null,
        networkStatus: NetworkStatusPort? = null,
    ) = AboutSettingsViewModel(
        build = build(),
        checkForAppUpdate = CheckForAppUpdate(updates),
        updateDownloader = downloader,
        apkInstaller = installer,
        generalSettings = settings,
        networkStatus = networkStatus,
    )

    private class FakeUpdatePort(
        private val release: AppReleaseInfo,
    ) : AppUpdatePort {
        var calls = 0
        var failure: Throwable? = null
        var gate: CompletableDeferred<Unit>? = null

        override suspend fun latestRelease(
            channel: AppUpdateChannel,
            mirror: MirrorPreferences,
        ): AppReleaseInfo {
            calls += 1
            gate?.await()
            failure?.let { throw it }
            return release
        }
    }

    private class FakeDownloader : AppUpdateDownloadPort {
        var cleanupCalls = 0

        override suspend fun downloadApk(
            asset: AppApkAsset,
            versionCode: Int,
            mirror: MirrorPreferences,
            onProgress: (AppUpdateDownloadProgress) -> Unit,
        ): String {
            onProgress(AppUpdateDownloadProgress(512L, 1024L, AppUpdateDownloadStage.DOWNLOADING))
            onProgress(AppUpdateDownloadProgress(1024L, 1024L, AppUpdateDownloadStage.VERIFYING))
            onProgress(AppUpdateDownloadProgress(1024L, 1024L, AppUpdateDownloadStage.READY))
            return "/cache/sona-update-$versionCode.apk"
        }

        override suspend fun findCachedApk(release: AppReleaseInfo, supportedAbis: List<String>) = null
        override suspend fun cleanupStaleUpdates(currentVersionCode: Int) {
            cleanupCalls += 1
        }
        override suspend fun clearCachedUpdates(): Long = 0L
    }

    private class FakeNotificationPort : AppUpdateNotificationPort {
        var readyCount = 0
        var cancelCount = 0
        override fun updateProgress(versionName: String, progress: AppUpdateDownloadProgress) = Unit
        override fun showReadyToInstall(versionName: String) {
            readyCount += 1
        }
        override fun showFailed(versionName: String) = Unit
        override fun cancel() {
            cancelCount += 1
        }
    }

    private class FakeApkInstaller(var canInstall: Boolean) : ApkInstallerPort {
        var installedPath: String? = null
        var openedSettings = false

        override fun supportedAbis(): List<String> = listOf("arm64-v8a", "x86_64")
        override fun canRequestPackageInstalls(): Boolean = canInstall
        override fun installApk(apkPath: String) {
            installedPath = apkPath
        }
        override fun openInstallPermissionSettings() {
            openedSettings = true
        }
    }

    private class FakeGeneralSettingsPort(
        initial: GeneralSettings = GeneralSettings(),
    ) : GeneralSettingsPort {
        private val state = MutableStateFlow(initial)
        override val settings: Flow<GeneralSettings> = state
        override suspend fun load(): GeneralSettings = state.value
        override suspend fun setAutoCheckUpdates(enabled: Boolean) {
            state.value = state.value.copy(autoCheckUpdates = enabled)
        }
        override suspend fun setAutoDownloadUpdates(enabled: Boolean) {
            state.value = state.value.copy(autoDownloadUpdates = enabled)
        }
        override suspend fun setIgnoredUpdateVersionCode(versionCode: Int?) {
            state.value = state.value.copy(ignoredUpdateVersionCode = versionCode)
        }
        override suspend fun setGitHubMirror(strategy: GitHubMirrorStrategy) {
            state.value = state.value.copy(githubMirror = strategy)
        }
        override suspend fun setGitHubCustomMirrorUrl(url: String?) {
            state.value = state.value.copy(githubCustomMirrorUrl = url)
        }
        override suspend fun setHuggingFaceMirror(strategy: HuggingFaceMirrorStrategy) {
            state.value = state.value.copy(huggingfaceMirror = strategy)
        }
        override suspend fun setHuggingFaceCustomMirrorUrl(url: String?) {
            state.value = state.value.copy(huggingfaceCustomMirrorUrl = url)
        }
        override suspend fun setMeteredDownloadPolicy(policy: MeteredDownloadPolicy) {
            state.value = state.value.copy(meteredDownloadPolicy = policy)
        }
        override suspend fun setLogLevel(level: AppLogLevel) {
            state.value = state.value.copy(logLevel = level)
        }
        override suspend fun setHistoryAudioRetentionDays(days: Int?) {
            state.value = state.value.copy(historyAudioRetentionDays = days)
        }
    }

    companion object {
        private fun build() = AppBuildInfo(
            appName = "Sona",
            versionName = "1.2.3",
            versionCode = 11,
            channel = AppUpdateChannel.STABLE,
        )

        private fun release(versionCode: Int = 12) = AppReleaseInfo(
            versionName = "1.2.4",
            versionCode = versionCode,
            channel = AppUpdateChannel.STABLE,
            releasePageUrl = "https://github.com/AirSodaz/sona/releases/latest",
        )

        private fun releaseWithAsset(versionCode: Int = 12) = release(versionCode).copy(
            assets = mapOf(
                "arm64-v8a" to AppApkAsset(
                    abi = "arm64-v8a",
                    url = "https://github.com/AirSodaz/sona/releases/download/v1.2.4/app-arm64-v8a-debug.apk",
                    sha256 = "a".repeat(64),
                    sizeBytes = 1024L,
                ),
            ),
        )
    }
}
