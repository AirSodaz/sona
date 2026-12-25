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
import com.sona.android.application.settings.AppUpdateException
import com.sona.android.application.settings.AppUpdatePersistedState
import com.sona.android.application.settings.AppUpdatePort
import com.sona.android.application.settings.AppUpdateStateStorePort
import com.sona.android.application.settings.CachedReleaseNotesMetadata
import com.sona.android.application.settings.CheckForAppUpdate
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.MirrorPreferences
import com.sona.android.application.settings.NetworkStatusPort
import com.sona.android.application.settings.StagedAppUpdate
import java.io.IOException
import java.time.ZoneOffset
import java.util.Locale
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.async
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

class AppUpdateCoordinatorTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @Test
    fun `startup hydrates offline staged update without hitting network`() = runTest {
        val updates = FakeUpdatePort(releaseWithAsset(versionCode = 12))
        val stagedRelease = releaseWithAsset(versionCode = 12)
        val downloader = FakeDownloader(
            stagedUpdate = StagedAppUpdate(
                release = stagedRelease,
                asset = stagedRelease.assets.getValue("arm64-v8a"),
                apkPath = "/cache/updates/sona-update-12-arm64-v8a.apk",
                lastApplyError = "Previous install failed",
            ),
        )
        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 11),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(updates),
            updateDownloader = downloader,
            apkInstaller = FakeInstaller(),
            generalSettings = FakeGeneralSettings(GeneralSettings(autoCheckUpdates = true)),
            apkExists = { true },
        )

        coordinator.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertEquals(0, updates.calls)
        val ready = coordinator.state.value.updateStatus as AboutUpdateStatus.ReadyToInstall
        assertEquals(12, ready.release.versionCode)
        assertEquals("Previous install failed", ready.lastApplyError)
    }

    @Test
    fun `startup rejects cross-channel staged update`() = runTest {
        val nightlyRelease = releaseWithAsset(versionCode = 12, channel = AppUpdateChannel.NIGHTLY)
        val downloader = FakeDownloader(
            stagedUpdate = StagedAppUpdate(
                release = nightlyRelease,
                asset = nightlyRelease.assets.getValue("arm64-v8a"),
                apkPath = "/cache/updates/sona-update-12-arm64-v8a.apk",
            ),
        )
        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 11, channel = AppUpdateChannel.STABLE),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(FakeUpdatePort(releaseWithAsset(versionCode = 11))),
            updateDownloader = downloader,
            apkInstaller = FakeInstaller(),
            generalSettings = FakeGeneralSettings(GeneralSettings(autoCheckUpdates = false)),
            apkExists = { true },
        )

        coordinator.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertTrue(coordinator.state.value.updateStatus is AboutUpdateStatus.Idle)
    }

    @Test
    fun `post-update whats new opens once with real notes and skips placeholders`() = runTest {
        val store = InMemoryStateStore(
            AppUpdatePersistedState(
                lastSeenVersionCode = 11,
                lastSeenVersionName = "0.10.12-nightly.11",
                lastSeenCommitSha = "aaaaaaa",
                pendingReleaseNotes = CachedReleaseNotesMetadata(
                    versionName = "0.10.13-nightly.12",
                    versionCode = 12,
                    body = "<!-- sona-nightly: from=aaaaaaa to=bbbbbbb to_build=12 -->\n\n### Features\n- Modern updater (#625)",
                    pubDate = "2026-12-25T10:00:00Z",
                ),
            ),
        )
        val coordinator = AppUpdateCoordinator(
            build = build(
                versionCode = 12,
                versionName = "0.10.13-nightly.12",
                channel = AppUpdateChannel.NIGHTLY,
                commitSha = "bbbbbbb",
                buildNumber = "12",
            ),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(FakeUpdatePort(releaseWithAsset(versionCode = 12))),
            generalSettings = FakeGeneralSettings(GeneralSettings(autoCheckUpdates = false)),
            stateStore = store,
            apkExists = { true },
        )

        coordinator.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        val sheet = coordinator.state.value.releaseNotesSheet
        assertNotNull(sheet)
        assertEquals(ReleaseNotesSheetSource.WHATS_NEW, sheet?.source)
        assertEquals("aaaaaaa", sheet?.fromCommitSha)
        assertEquals("11", sheet?.fromBuildNumber)
        assertNull(store.readState().pendingReleaseNotes)

        coordinator.closeReleaseNotesSheet()
        assertNull(coordinator.state.value.releaseNotesSheet)
        assertEquals("0.10.13-nightly.12", store.readState().whatsNewDismissedVersion)

        // Placeholder notes must never pop up an empty What's New modal.
        val placeholderStore = InMemoryStateStore(
            AppUpdatePersistedState(
                lastSeenVersionCode = 11,
                lastSeenVersionName = "0.10.12",
                pendingReleaseNotes = CachedReleaseNotesMetadata(
                    versionName = "0.10.13",
                    versionCode = 12,
                    body = "See release page for details.",
                ),
            ),
        )
        val placeholderCoordinator = AppUpdateCoordinator(
            build = build(versionCode = 12, versionName = "0.10.13"),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(FakeUpdatePort(releaseWithAsset(versionCode = 12))),
            generalSettings = FakeGeneralSettings(GeneralSettings(autoCheckUpdates = false)),
            stateStore = placeholderStore,
            apkExists = { true },
        )
        placeholderCoordinator.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertNull(placeholderCoordinator.state.value.releaseNotesSheet)
        assertEquals("0.10.13", placeholderStore.readState().whatsNewDismissedVersion)
    }

    @Test
    fun `early manual checkForUpdates does not skip startup whats new hydration`() = runTest {
        val store = InMemoryStateStore(
            AppUpdatePersistedState(
                lastSeenVersionCode = 11,
                lastSeenVersionName = "0.10.12",
                pendingReleaseNotes = CachedReleaseNotesMetadata(
                    versionName = "0.10.13",
                    versionCode = 12,
                    body = "### Features\n- Fresh update",
                ),
            ),
        )
        val updates = FakeUpdatePort(releaseWithAsset(versionCode = 12))
        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 12, versionName = "0.10.13"),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(updates),
            generalSettings = FakeGeneralSettings(GeneralSettings(autoCheckUpdates = true)),
            stateStore = store,
            apkExists = { true },
        )

        coordinator.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(1, updates.calls)

        coordinator.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        // Startup hydration ran What's New without issuing a duplicate startup network check.
        assertEquals(1, updates.calls)
        assertEquals(ReleaseNotesSheetSource.WHATS_NEW, coordinator.state.value.releaseNotesSheet?.source)
    }

    @Test
    fun `concurrent notification install waits for in-flight staged hydration`() = runTest {
        val gate = CompletableDeferred<Unit>()
        val stagedRelease = releaseWithAsset(versionCode = 12)
        val downloader = object : FakeDownloader(
            stagedUpdate = StagedAppUpdate(
                release = stagedRelease,
                asset = stagedRelease.assets.getValue("arm64-v8a"),
                apkPath = "/cache/sona-update-12.apk",
            ),
        ) {
            override suspend fun readStagedUpdate(
                currentVersionCode: Int,
                expectedChannel: AppUpdateChannel,
                supportedAbis: List<String>,
            ): StagedAppUpdate? {
                gate.await()
                return super.readStagedUpdate(currentVersionCode, expectedChannel, supportedAbis)
            }
        }
        val installer = FakeInstaller(canInstall = true)
        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 11),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(FakeUpdatePort(stagedRelease)),
            updateDownloader = downloader,
            apkInstaller = installer,
            generalSettings = FakeGeneralSettings(GeneralSettings(autoCheckUpdates = false)),
            apkExists = { true },
        )

        coordinator.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        val deferredResult = async { coordinator.installDownloadedApkFromNotification() }
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertFalse(deferredResult.isCompleted)

        gate.complete(Unit)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(InstallTriggerResult.LAUNCHED, deferredResult.await())
        assertEquals("/cache/sona-update-12.apk", installer.installedPath)
    }

    @Test
    fun `silent auto-download stages update on unmetered network without auto-launching installer`() = runTest {
        val updates = FakeUpdatePort(releaseWithAsset(versionCode = 12))
        val downloader = FakeDownloader()
        val installer = FakeInstaller(canInstall = true)
        val service = FakeServiceController()
        val notifications = FakeNotificationPort()
        val store = InMemoryStateStore()
        val now = 1_000_000L

        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 11),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(updates),
            updateDownloader = downloader,
            apkInstaller = installer,
            generalSettings = FakeGeneralSettings(
                GeneralSettings(autoCheckUpdates = true, autoDownloadUpdates = true),
            ),
            networkStatus = NetworkStatusPort { false },
            notificationPort = notifications,
            stateStore = store,
            serviceController = service,
            isAppInForeground = { true },
            isRecordingActive = { false },
            clockMillis = { now },
            apkExists = { true },
        )

        coordinator.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertTrue(coordinator.state.value.updateStatus is AboutUpdateStatus.ReadyToInstall)
        assertNull(installer.installedPath)
        assertEquals(1, service.startedCalls)
        assertEquals(1, service.stoppedCalls)
        assertEquals(1, notifications.readyCount)
        assertEquals(now, store.readState().lastCheckedAtMillis)
    }

    @Test
    fun `disabling autoDownloadUpdates mid-check suppresses silent auto-download`() = runTest {
        val checkGate = CompletableDeferred<Unit>()
        val updates = FakeUpdatePort(releaseWithAsset(versionCode = 12), gate = checkGate)
        val settings = FakeGeneralSettings(GeneralSettings(autoCheckUpdates = true, autoDownloadUpdates = true))
        val downloader = FakeDownloader()
        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 11),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(updates),
            updateDownloader = downloader,
            apkInstaller = FakeInstaller(),
            generalSettings = settings,
            networkStatus = NetworkStatusPort { false },
            apkExists = { true },
        )

        coordinator.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        settings.setAutoDownloadUpdates(false)
        checkGate.complete(Unit)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertTrue(coordinator.state.value.updateStatus is AboutUpdateStatus.UpdateAvailable)
        assertEquals(0, downloader.downloadCalls)
    }

    @Test
    fun `silent auto-download skips metered network when policy is ask`() = runTest {
        val updates = FakeUpdatePort(releaseWithAsset(versionCode = 12))
        val downloader = FakeDownloader()
        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 11),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(updates),
            updateDownloader = downloader,
            apkInstaller = FakeInstaller(),
            generalSettings = FakeGeneralSettings(
                GeneralSettings(
                    autoCheckUpdates = true,
                    autoDownloadUpdates = true,
                    meteredDownloadPolicy = MeteredDownloadPolicy.ASK,
                ),
            ),
            networkStatus = NetworkStatusPort { true },
            apkExists = { true },
        )

        coordinator.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertTrue(coordinator.state.value.updateStatus is AboutUpdateStatus.UpdateAvailable)
        assertEquals(0, downloader.downloadCalls)
        assertFalse(coordinator.state.value.showCellularConfirmDialog)
    }

    @Test
    fun `manual download defers installer while backgrounded or actively recording`() = runTest {
        val updates = FakeUpdatePort(releaseWithAsset(versionCode = 12))
        val downloader = FakeDownloader()
        val installer = FakeInstaller(canInstall = true)
        var recording = true

        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 11),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(updates),
            updateDownloader = downloader,
            apkInstaller = installer,
            generalSettings = FakeGeneralSettings(GeneralSettings(autoDownloadUpdates = false)),
            networkStatus = NetworkStatusPort { false },
            isAppInForeground = { true },
            isRecordingActive = { recording },
            apkExists = { true },
        )

        coordinator.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        coordinator.startDownload()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertTrue(coordinator.state.value.updateStatus is AboutUpdateStatus.ReadyToInstall)
        assertNull(installer.installedPath)

        recording = false
        assertEquals(InstallTriggerResult.LAUNCHED, coordinator.installDownloadedApk())
        assertEquals("/cache/sona-update-12.apk", installer.installedPath)
    }

    @Test
    fun `installDownloadedApk reverts to UpdateAvailable if cached apk was evicted by OS`() = runTest {
        val stagedRelease = releaseWithAsset(versionCode = 12)
        var filePresent = true
        val downloader = FakeDownloader(
            stagedUpdate = StagedAppUpdate(
                release = stagedRelease,
                asset = stagedRelease.assets.getValue("arm64-v8a"),
                apkPath = "/cache/sona-update-12.apk",
            ),
        )
        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 11),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(FakeUpdatePort(stagedRelease)),
            updateDownloader = downloader,
            apkInstaller = FakeInstaller(canInstall = true),
            generalSettings = FakeGeneralSettings(GeneralSettings(autoCheckUpdates = false)),
            apkExists = { filePresent },
        )

        coordinator.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(coordinator.state.value.updateStatus is AboutUpdateStatus.ReadyToInstall)

        filePresent = false
        assertEquals(InstallTriggerResult.NOT_READY, coordinator.installDownloadedApk())
        assertTrue(coordinator.state.value.updateStatus is AboutUpdateStatus.UpdateAvailable)
    }

    @Test
    fun `onHostResumed keeps install permission dialog open until user visits settings`() = runTest {
        val updates = FakeUpdatePort(releaseWithAsset(versionCode = 12))
        val installer = FakeInstaller(canInstall = false)
        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 11),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(updates),
            updateDownloader = FakeDownloader(),
            apkInstaller = installer,
            generalSettings = FakeGeneralSettings(GeneralSettings(autoDownloadUpdates = false)),
            networkStatus = NetworkStatusPort { false },
            apkExists = { true },
        )

        coordinator.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        coordinator.startDownload()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(coordinator.state.value.showInstallPermissionDialog)

        // Spurious onResume (e.g. notification shade or warm-start resume) must NOT dismiss the dialog.
        coordinator.onHostResumed()
        assertTrue(coordinator.state.value.showInstallPermissionDialog)
        assertNotNull(coordinator.state.value.pendingInstallApkPath)

        // Once user taps Open Settings and returns with permission granted, install resumes.
        coordinator.openInstallPermissionSettings()
        installer.canInstall = true
        coordinator.onHostResumed()
        assertFalse(coordinator.state.value.showInstallPermissionDialog)
        assertNull(coordinator.state.value.pendingInstallApkPath)
        assertEquals("/cache/sona-update-12.apk", installer.installedPath)
    }

    @Test
    fun `foreground resume re-checks after 6h or clock jump and respects failed-check cooldown`() = runTest {
        var now = 10_000_000L
        val updates = FakeUpdatePort(releaseWithAsset(versionCode = 11))
        val store = InMemoryStateStore()
        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 11),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(updates),
            generalSettings = FakeGeneralSettings(GeneralSettings(autoCheckUpdates = true)),
            stateStore = store,
            clockMillis = { now },
            apkExists = { true },
        )

        coordinator.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(1, updates.calls)

        now += AppUpdateCoordinator.AUTO_UPDATE_CHECK_INTERVAL_MS - 1_000L
        coordinator.onHostResumed()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(1, updates.calls)

        now += 1_000L
        coordinator.onHostResumed()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(2, updates.calls)

        // Backward clock jump triggers re-check immediately.
        now -= 5_000_000L
        updates.failure = IOException("offline")
        coordinator.onHostResumed()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(3, updates.calls)

        // Repeated resumes within retry cooldown do not hammer network.
        now += 60_000L
        coordinator.onHostResumed()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(3, updates.calls)
    }

    @Test
    fun `retryDownloadWithMirror retries manifest check when release is null`() = runTest {
        val updates = FakeUpdatePort(releaseWithAsset(versionCode = 12)).apply {
            failure = IOException("direct blocked")
        }
        val settings = FakeGeneralSettings(GeneralSettings(autoCheckUpdates = false))
        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 11),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(updates),
            generalSettings = settings,
            apkExists = { true },
        )

        coordinator.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(coordinator.state.value.updateStatus is AboutUpdateStatus.Error)

        updates.failure = null
        coordinator.retryDownloadWithMirror(GitHubMirrorStrategy.GH_PROXY)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertEquals(GitHubMirrorStrategy.GH_PROXY, settings.load().githubMirror)
        assertTrue(coordinator.state.value.updateStatus is AboutUpdateStatus.UpdateAvailable)
    }

    @Test
    fun `cancel is ignored once verifying and cancelDownloadAndAwait suppresses post-verify auto-install`() = runTest {
        val verifyGate = CompletableDeferred<Unit>()
        val downloader = object : FakeDownloader() {
            override suspend fun downloadApk(
                release: AppReleaseInfo,
                asset: AppApkAsset,
                mirror: MirrorPreferences,
                onProgress: (AppUpdateDownloadProgress) -> Unit,
            ): String {
                onProgress(AppUpdateDownloadProgress(512L, 1024L, AppUpdateDownloadStage.DOWNLOADING))
                onProgress(AppUpdateDownloadProgress(1024L, 1024L, AppUpdateDownloadStage.VERIFYING))
                verifyGate.await()
                onProgress(AppUpdateDownloadProgress(1024L, 1024L, AppUpdateDownloadStage.READY))
                return "/cache/sona-update-${release.versionCode}.apk"
            }
        }
        val installer = FakeInstaller(canInstall = true)
        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 11),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(FakeUpdatePort(releaseWithAsset(versionCode = 12))),
            updateDownloader = downloader,
            apkInstaller = installer,
            generalSettings = FakeGeneralSettings(GeneralSettings(autoDownloadUpdates = false)),
            isAppInForeground = { true },
            apkExists = { true },
        )

        coordinator.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        coordinator.startDownload()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertTrue(coordinator.state.value.updateStatus is AboutUpdateStatus.Verifying)
        coordinator.cancelDownload()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertTrue(coordinator.state.value.updateStatus is AboutUpdateStatus.Verifying)

        val awaitJob = async { coordinator.cancelDownloadAndAwait() }
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        verifyGate.complete(Unit)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        awaitJob.await()

        assertTrue(coordinator.state.value.updateStatus is AboutUpdateStatus.ReadyToInstall)
        assertNull(installer.installedPath)
    }

    @Test
    fun `notification install hydrates offline staged update and records apply errors`() = runTest {
        val stagedRelease = releaseWithAsset(versionCode = 12)
        val downloader = FakeDownloader(
            stagedUpdate = StagedAppUpdate(
                release = stagedRelease,
                asset = stagedRelease.assets.getValue("arm64-v8a"),
                apkPath = "/cache/sona-update-12.apk",
            ),
        )
        val installer = FakeInstaller(canInstall = true, failInstall = true)
        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 11),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(FakeUpdatePort(stagedRelease)),
            updateDownloader = downloader,
            apkInstaller = installer,
            apkExists = { true },
        )

        val result = coordinator.installDownloadedApkFromNotification()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        assertEquals(InstallTriggerResult.FAILED, result)
        val ready = coordinator.state.value.updateStatus as AboutUpdateStatus.ReadyToInstall
        assertEquals("Installer failed", ready.lastApplyError)
        assertEquals("Installer failed", downloader.lastRecordedApplyError)
    }

    @Test
    fun `silent auto-download cancels fallback progress notification when download fails`() = runTest {
        val release = releaseWithAsset(versionCode = 12)
        val failures = listOf<Throwable>(
            AppUpdateException(AppUpdateErrorCategory.VERIFICATION_FAILED, "checksum mismatch"),
            IOException("connection reset"),
        )

        for (failure in failures) {
            val downloader = object : FakeDownloader() {
                override suspend fun downloadApk(
                    asset: AppApkAsset,
                    versionCode: Int,
                    mirror: MirrorPreferences,
                    onProgress: (AppUpdateDownloadProgress) -> Unit,
                ): String {
                    onProgress(AppUpdateDownloadProgress(256L, 1024L, AppUpdateDownloadStage.DOWNLOADING, 1024L))
                    throw failure
                }
            }
            val notifications = FakeNotificationPort()
            val service = FakeServiceController(startResult = false)
            val coordinator = AppUpdateCoordinator(
                build = build(versionCode = 11),
                scope = backgroundScope,
                checkForAppUpdate = CheckForAppUpdate(FakeUpdatePort(release)),
                updateDownloader = downloader,
                apkInstaller = FakeInstaller(),
                generalSettings = FakeGeneralSettings(
                    GeneralSettings(autoCheckUpdates = true, autoDownloadUpdates = true),
                ),
                networkStatus = NetworkStatusPort { false },
                notificationPort = notifications,
                serviceController = service,
                apkExists = { true },
            )

            coordinator.checkOnStartupIfEnabled()
            mainDispatcherRule.dispatcher.scheduler.runCurrent()

            assertTrue(coordinator.state.value.updateStatus is AboutUpdateStatus.UpdateAvailable)
            assertEquals(1, service.startedCalls)
            assertEquals(1, service.stoppedCalls)
            assertEquals(1, notifications.progressUpdates)
            assertEquals(0, notifications.failedCount)
            assertEquals(1, notifications.cancelCount)
        }
    }

    @Test
    fun `onHostResumed before startup hydration completes does not bypass autoCheckUpdates=false`() = runTest {
        val hydrationGate = CompletableDeferred<Unit>()
        val updates = FakeUpdatePort(releaseWithAsset(versionCode = 12))
        val stagedRelease = releaseWithAsset(versionCode = 12)
        val downloader = object : FakeDownloader(
            stagedUpdate = StagedAppUpdate(
                release = stagedRelease,
                asset = stagedRelease.assets.getValue("arm64-v8a"),
                apkPath = "/cache/sona-update-12.apk",
            ),
        ) {
            override suspend fun readStagedUpdate(
                currentVersionCode: Int,
                expectedChannel: AppUpdateChannel,
                supportedAbis: List<String>,
            ): StagedAppUpdate? {
                hydrationGate.await()
                return super.readStagedUpdate(currentVersionCode, expectedChannel, supportedAbis)
            }
        }
        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 11),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(updates),
            updateDownloader = downloader,
            apkInstaller = FakeInstaller(),
            generalSettings = FakeGeneralSettings(GeneralSettings(autoCheckUpdates = false)),
            apkExists = { true },
        )

        coordinator.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()

        // Resume while startup hydration is still suspended must NOT trigger a premature check.
        coordinator.onHostResumed()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(0, updates.calls)

        hydrationGate.complete(Unit)
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(0, updates.calls)
        assertTrue(coordinator.state.value.updateStatus is AboutUpdateStatus.ReadyToInstall)
    }

    @Test
    fun `startup whats new does not overwrite an already open release notes sheet`() = runTest {
        val store = InMemoryStateStore(
            AppUpdatePersistedState(
                lastSeenVersionCode = 11,
                lastSeenVersionName = "0.10.12",
                pendingReleaseNotes = CachedReleaseNotesMetadata(
                    versionName = "0.10.13",
                    versionCode = 12,
                    body = "### Features\n- Installed update notes",
                ),
            ),
        )
        val updates = FakeUpdatePort(releaseWithAsset(versionCode = 13))
        val coordinator = AppUpdateCoordinator(
            build = build(versionCode = 12, versionName = "0.10.13"),
            scope = backgroundScope,
            checkForAppUpdate = CheckForAppUpdate(updates),
            generalSettings = FakeGeneralSettings(GeneralSettings(autoCheckUpdates = false)),
            stateStore = store,
            apkExists = { true },
        )

        coordinator.checkForUpdates()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        coordinator.openReleaseNotesForCurrentUpdate()
        assertEquals(ReleaseNotesSheetSource.UPDATE, coordinator.state.value.releaseNotesSheet?.source)

        coordinator.checkOnStartupIfEnabled()
        mainDispatcherRule.dispatcher.scheduler.runCurrent()
        assertEquals(ReleaseNotesSheetSource.UPDATE, coordinator.state.value.releaseNotesSheet?.source)
    }

    @Test
    fun `resolveDownloadServiceNotificationAction preserves verifying and terminal transitions and throttles downloading`() {
        val release = releaseWithAsset(versionCode = 12)
        val asset = release.assets.getValue("arm64-v8a")
        val dl0 = AboutUpdateStatus.Downloading(release, asset, downloadedBytes = 0L, totalBytes = 1024L)
        val dl1 = AboutUpdateStatus.Downloading(release, asset, downloadedBytes = 256L, totalBytes = 1024L)
        val verifying = AboutUpdateStatus.Verifying(release)
        val ready = AboutUpdateStatus.ReadyToInstall(release, "/cache/sona-update-12.apk")

        assertEquals(
            DownloadServiceNotificationAction.SKIP,
            resolveDownloadServiceNotificationAction(dl0, dl0, 0L, 400L),
        )
        assertEquals(
            DownloadServiceNotificationAction.SKIP,
            resolveDownloadServiceNotificationAction(dl1, dl0, 150L, 400L),
        )
        assertEquals(
            DownloadServiceNotificationAction.UPDATE_NOTIFICATION,
            resolveDownloadServiceNotificationAction(dl1, dl0, 400L, 400L),
        )
        assertEquals(
            DownloadServiceNotificationAction.UPDATE_NOTIFICATION,
            resolveDownloadServiceNotificationAction(verifying, dl0, 10L, 400L),
        )
        assertEquals(
            DownloadServiceNotificationAction.SKIP,
            resolveDownloadServiceNotificationAction(verifying, verifying, 10L, 400L),
        )
        assertEquals(
            DownloadServiceNotificationAction.STOP_SELF,
            resolveDownloadServiceNotificationAction(ready, dl0, 10L, 400L),
        )
        assertEquals(
            DownloadServiceNotificationAction.STOP_SELF,
            resolveDownloadServiceNotificationAction(AboutUpdateStatus.Idle, verifying, 10L, 400L),
        )
    }

    @Test
    fun `formatReleaseDate handles UTC, numeric offsets, plain dates, and rejects invalid strings`() {
        assertNotNull(formatReleaseDate("2026-12-25T10:00:00Z", Locale.US, ZoneOffset.UTC))
        assertNotNull(formatReleaseDate("2026-12-25T18:00:00+08:00", Locale.US, ZoneOffset.UTC))
        assertNotNull(formatReleaseDate("2026-12-25", Locale.US, ZoneOffset.UTC))
        assertNull(formatReleaseDate("not-a-valid-date-string", Locale.US, ZoneOffset.UTC))
        assertNull(formatReleaseDate("", Locale.US, ZoneOffset.UTC))
    }

    private class FakeUpdatePort(
        private val release: AppReleaseInfo,
        private val gate: CompletableDeferred<Unit>? = null,
    ) : AppUpdatePort {
        var calls = 0
        var failure: Throwable? = null
        override suspend fun latestRelease(channel: AppUpdateChannel, mirror: MirrorPreferences): AppReleaseInfo {
            calls += 1
            gate?.await()
            failure?.let { throw it }
            return release
        }
    }

    private open class FakeDownloader(
        private val stagedUpdate: StagedAppUpdate? = null,
    ) : AppUpdateDownloadPort {
        var downloadCalls = 0
        var lastRecordedApplyError: String? = null

        override suspend fun downloadApk(
            asset: AppApkAsset,
            versionCode: Int,
            mirror: MirrorPreferences,
            onProgress: (AppUpdateDownloadProgress) -> Unit,
        ): String {
            downloadCalls += 1
            onProgress(AppUpdateDownloadProgress(512L, 1024L, AppUpdateDownloadStage.DOWNLOADING, 1024L))
            onProgress(AppUpdateDownloadProgress(1024L, 1024L, AppUpdateDownloadStage.VERIFYING))
            onProgress(AppUpdateDownloadProgress(1024L, 1024L, AppUpdateDownloadStage.READY))
            return "/cache/sona-update-$versionCode.apk"
        }

        override suspend fun findCachedApk(release: AppReleaseInfo, supportedAbis: List<String>) = null
        override suspend fun readStagedUpdate(
            currentVersionCode: Int,
            expectedChannel: AppUpdateChannel,
            supportedAbis: List<String>,
        ): StagedAppUpdate? = stagedUpdate?.takeIf { it.release.channel == expectedChannel }

        override suspend fun recordApplyError(versionCode: Int, errorMessage: String?) {
            lastRecordedApplyError = errorMessage
        }
        override suspend fun cleanupStaleUpdates(currentVersionCode: Int) = Unit
        override suspend fun clearCachedUpdates(): Long = 0L
    }

    private class FakeInstaller(
        var canInstall: Boolean = true,
        var failInstall: Boolean = false,
    ) : ApkInstallerPort {
        var installedPath: String? = null
        override fun supportedAbis(): List<String> = listOf("arm64-v8a", "x86_64")
        override fun canRequestPackageInstalls(): Boolean = canInstall
        override fun installApk(apkPath: String) {
            if (failInstall) {
                throw AppUpdateException(AppUpdateErrorCategory.INSTALL_FAILED, "Installer failed")
            }
            installedPath = apkPath
        }
        override fun openInstallPermissionSettings() = Unit
    }

    private class FakeServiceController(
        private val startResult: Boolean = true,
    ) : AppUpdateServiceController {
        var startedCalls = 0
        var stoppedCalls = 0
        override fun ensureStarted(): Boolean {
            startedCalls += 1
            return startResult
        }
        override fun stopIfIdle() {
            stoppedCalls += 1
        }
    }

    private class FakeNotificationPort : AppUpdateNotificationPort {
        var progressUpdates = 0
        var readyCount = 0
        var failedCount = 0
        var cancelCount = 0
        override fun updateProgress(versionName: String, progress: AppUpdateDownloadProgress) {
            progressUpdates += 1
        }
        override fun showReadyToInstall(versionName: String) {
            readyCount += 1
        }
        override fun showFailed(versionName: String) {
            failedCount += 1
        }
        override fun cancel() {
            cancelCount += 1
        }
    }

    private class InMemoryStateStore(
        initial: AppUpdatePersistedState = AppUpdatePersistedState(),
    ) : AppUpdateStateStorePort {
        private var state = initial
        override fun readState(): AppUpdatePersistedState = state
        override fun writeLastCheckedAt(timestampMillis: Long) {
            state = state.copy(lastCheckedAtMillis = timestampMillis)
        }
        override fun writeLastSeenBuild(versionCode: Int, versionName: String, commitSha: String?) {
            state = state.copy(
                lastSeenVersionCode = versionCode,
                lastSeenVersionName = versionName,
                lastSeenCommitSha = commitSha?.takeIf { it.isNotBlank() && it != "unknown" },
            )
        }
        override fun writePendingReleaseNotes(metadata: CachedReleaseNotesMetadata) {
            state = state.copy(pendingReleaseNotes = metadata)
        }
        override fun clearPendingReleaseNotes() {
            state = state.copy(pendingReleaseNotes = null)
        }
        override fun writeWhatsNewDismissedVersion(version: String) {
            state = state.copy(whatsNewDismissedVersion = version)
        }
    }

    private class FakeGeneralSettings(
        initial: GeneralSettings = GeneralSettings(),
    ) : GeneralSettingsPort {
        private val flow = MutableStateFlow(initial)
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
        override suspend fun setGitHubCustomMirrorUrl(url: String?) = Unit
        override suspend fun setHuggingFaceMirror(strategy: HuggingFaceMirrorStrategy) = Unit
        override suspend fun setHuggingFaceCustomMirrorUrl(url: String?) = Unit
        override suspend fun setMeteredDownloadPolicy(policy: MeteredDownloadPolicy) = Unit
        override suspend fun setLogLevel(level: AppLogLevel) = Unit
        override suspend fun setHistoryAudioRetentionDays(days: Int?) = Unit
    }

    companion object {
        private fun build(
            versionCode: Int = 11,
            versionName: String = "0.10.12",
            channel: AppUpdateChannel = AppUpdateChannel.STABLE,
            commitSha: String = "1234567",
            buildNumber: String? = null,
        ) = AppBuildInfo(
            appName = "Sona",
            versionName = versionName,
            versionCode = versionCode,
            channel = channel,
            commitSha = commitSha,
            buildNumber = buildNumber,
            displayVersion = versionName,
        )

        private fun releaseWithAsset(
            versionCode: Int = 12,
            channel: AppUpdateChannel = AppUpdateChannel.STABLE,
        ) = AppReleaseInfo(
            versionName = "0.10.13",
            versionCode = versionCode,
            channel = channel,
            releasePageUrl = "https://github.com/AirSodaz/sona/releases/latest",
            pubDate = "2026-12-25T10:00:00Z",
            notes = "### Features\n- Faster updates (#625)",
            assets = mapOf(
                "arm64-v8a" to AppApkAsset(
                    abi = "arm64-v8a",
                    url = "https://github.com/AirSodaz/sona/releases/download/v0.10.13/app-arm64-v8a-release.apk",
                    sha256 = "a".repeat(64),
                    sizeBytes = 1024L,
                ),
            ),
        )
    }
}
