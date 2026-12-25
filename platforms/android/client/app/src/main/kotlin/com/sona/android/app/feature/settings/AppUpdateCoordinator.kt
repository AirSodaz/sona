package com.sona.android.app.feature.settings

import com.sona.android.application.settings.ApkInstallerPort
import com.sona.android.application.settings.AppApkAsset
import com.sona.android.application.settings.AppBuildInfo
import com.sona.android.application.settings.AppReleaseInfo
import com.sona.android.application.settings.AppUpdateChannel
import com.sona.android.application.settings.AppUpdateCheckResult
import com.sona.android.application.settings.AppUpdateDownloadPort
import com.sona.android.application.settings.AppUpdateDownloadProgress
import com.sona.android.application.settings.AppUpdateDownloadStage
import com.sona.android.application.settings.AppUpdateErrorCategory
import com.sona.android.application.settings.AppUpdateException
import com.sona.android.application.settings.AppUpdateStateStorePort
import com.sona.android.application.settings.CachedReleaseNotesMetadata
import com.sona.android.application.settings.CheckForAppUpdate
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.NetworkStatusPort
import com.sona.android.application.settings.ReleaseNotesParser
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

interface AppUpdateServiceController {
    fun ensureStarted(): Boolean
    fun stopIfIdle()
}

enum class ReleaseNotesSheetSource {
    UPDATE,
    WHATS_NEW,
}

data class ReleaseNotesSheetState(
    val version: String,
    val body: String?,
    val date: String?,
    val source: ReleaseNotesSheetSource,
    val fromCommitSha: String? = null,
    val fromBuildNumber: String? = null,
)

enum class InstallTriggerResult {
    LAUNCHED,
    NEEDS_PERMISSION_UI,
    FAILED,
    NOT_READY,
}

class AppUpdateCoordinator(
    build: AppBuildInfo,
    private val scope: CoroutineScope,
    private val checkForAppUpdate: CheckForAppUpdate,
    private val updateDownloader: AppUpdateDownloadPort? = null,
    private val apkInstaller: ApkInstallerPort? = null,
    private val generalSettings: GeneralSettingsPort? = null,
    private val networkStatus: NetworkStatusPort? = null,
    private val notificationPort: AppUpdateNotificationPort? = null,
    private val stateStore: AppUpdateStateStorePort? = null,
    private val serviceController: AppUpdateServiceController? = null,
    private val isAppInForeground: () -> Boolean = { true },
    private val isRecordingActive: () -> Boolean = { false },
    private val clockMillis: () -> Long = { System.currentTimeMillis() },
    private val apkExists: (String) -> Boolean = { path -> File(path).isFile },
) {
    private val mutableState = MutableStateFlow(AboutSettingsUiState(build = build))
    val state: StateFlow<AboutSettingsUiState> = mutableState.asStateFlow()

    private var startupHydrationStarted = false
    private var startupHydrationCompleted = false
    private var startupAutoCheckConsumed = false
    private var stagedHydrationCompleted = false
    private var stagedHydrationJob: Job? = null
    private var checkJob: Job? = null
    private var activeCheckSilent = true
    private var downloadJob: Job? = null
    @Volatile
    private var activeDownloadGeneration = 0L
    @Volatile
    private var downloadIsVerifying = false
    @Volatile
    private var suppressPostVerifyAutoInstall = false
    private var awaitingInstallPermissionReturn = false
    private var lastCheckAttemptAtMillis: Long? = null
    private var uptodateResetJob: Job? = null

    init {
        if (generalSettings != null) {
            scope.launch {
                generalSettings.settings.collect { settings ->
                    mutableState.update { current ->
                        val updatedStatus = when (val status = current.updateStatus) {
                            is AboutUpdateStatus.UpdateAvailable -> status.copy(
                                isIgnored = settings.ignoredUpdateVersionCode == status.release.versionCode,
                            )
                            else -> status
                        }
                        current.copy(
                            updateStatus = updatedStatus,
                            autoCheckUpdates = settings.autoCheckUpdates,
                            autoDownloadUpdates = settings.autoDownloadUpdates,
                            githubMirror = settings.githubMirror,
                            githubCustomMirrorUrl = settings.githubCustomMirrorUrl,
                            meteredDownloadPolicy = settings.meteredDownloadPolicy,
                            ignoredVersionCode = settings.ignoredUpdateVersionCode,
                        )
                    }
                }
            }
        }
    }

    fun checkOnStartupIfEnabled() {
        if (startupHydrationStarted) return
        startupHydrationStarted = true
        val build = mutableState.value.build
        scope.launch {
            hydrateWhatsNewAndLastChecked(build)
            runCatching { updateDownloader?.cleanupStaleUpdates(build.versionCode) }
            if (!build.isUpdateSupported) return@launch

            hydrateStagedUpdateOffline(build)

            val settings = runCatching { generalSettings?.load() }.getOrNull()
            if (settings != null) {
                mutableState.update {
                    it.copy(
                        autoCheckUpdates = settings.autoCheckUpdates,
                        autoDownloadUpdates = settings.autoDownloadUpdates,
                        githubMirror = settings.githubMirror,
                        githubCustomMirrorUrl = settings.githubCustomMirrorUrl,
                        meteredDownloadPolicy = settings.meteredDownloadPolicy,
                        ignoredVersionCode = settings.ignoredUpdateVersionCode,
                    )
                }
            }
            startupHydrationCompleted = true
            if (!startupAutoCheckConsumed &&
                settings?.autoCheckUpdates != false &&
                mutableState.value.updateStatus !is AboutUpdateStatus.ReadyToInstall
            ) {
                startupAutoCheckConsumed = true
                performUpdateCheck(silent = true)
            }
        }
    }

    private fun hydrateWhatsNewAndLastChecked(build: AppBuildInfo) {
        val store = stateStore ?: return
        val persisted = runCatching { store.readState() }.getOrNull() ?: return
        val currentVersion = build.displayVersion
        mutableState.update { it.copy(lastCheckedAtMillis = persisted.lastCheckedAtMillis) }

        val previousCode = persisted.lastSeenVersionCode
        val isUpgrade = previousCode != null && build.versionCode > previousCode
        if (isUpgrade) {
            val cachedMeta = persisted.pendingReleaseNotes
            val normalizedCurrent = currentVersion.trim().trimStart('v', 'V')
            val matchesCached = cachedMeta != null && (
                cachedMeta.versionCode == build.versionCode ||
                    cachedMeta.versionName.trim().trimStart('v', 'V') == normalizedCurrent
                )
            val matchingMeta = if (matchesCached) cachedMeta else null
            val cleanNotes = ReleaseNotesParser.sanitizeReleaseNotes(matchingMeta?.body)
            if (persisted.whatsNewDismissedVersion != currentVersion) {
                if (cleanNotes != null && matchingMeta != null) {
                    val sheetState = ReleaseNotesSheetState(
                        version = currentVersion,
                        body = matchingMeta.body,
                        date = matchingMeta.pubDate,
                        source = ReleaseNotesSheetSource.WHATS_NEW,
                        fromCommitSha = if (build.channel == AppUpdateChannel.NIGHTLY) {
                            persisted.lastSeenCommitSha
                        } else {
                            null
                        },
                        fromBuildNumber = if (build.channel == AppUpdateChannel.NIGHTLY) {
                            ReleaseNotesParser.extractNightlyBuildNumber(persisted.lastSeenVersionName)
                        } else {
                            null
                        },
                    )
                    mutableState.update { current ->
                        if (current.releaseNotesSheet == null) {
                            current.copy(releaseNotesSheet = sheetState)
                        } else {
                            current
                        }
                    }
                } else {
                    runCatching { store.writeWhatsNewDismissedVersion(currentVersion) }
                }
            }
            runCatching { store.clearPendingReleaseNotes() }
        }

        runCatching {
            store.writeLastSeenBuild(
                versionCode = build.versionCode,
                versionName = currentVersion,
                commitSha = build.commitSha,
            )
        }
    }

    private suspend fun hydrateStagedUpdateOffline(build: AppBuildInfo) {
        if (!build.isUpdateSupported) return
        if (stagedHydrationCompleted) return
        val existing = stagedHydrationJob
        if (existing != null) {
            existing.join()
            return
        }
        val downloader = updateDownloader ?: run {
            stagedHydrationCompleted = true
            return
        }
        val job = scope.launch(start = CoroutineStart.UNDISPATCHED) {
            val supportedAbis = apkInstaller?.supportedAbis() ?: DEFAULT_SUPPORTED_ABIS
            val staged = downloader.readStagedUpdate(
                currentVersionCode = build.versionCode,
                expectedChannel = build.channel,
                supportedAbis = supportedAbis,
            )
            if (staged != null && staged.release.channel == build.channel) {
                mutableState.update { current ->
                    if (current.updateStatus is AboutUpdateStatus.Checking ||
                        current.updateStatus is AboutUpdateStatus.Downloading ||
                        current.updateStatus is AboutUpdateStatus.Verifying
                    ) {
                        current
                    } else {
                        current.copy(
                            updateStatus = AboutUpdateStatus.ReadyToInstall(
                                release = staged.release,
                                apkPath = staged.apkPath,
                                lastApplyError = staged.lastApplyError,
                            ),
                        )
                    }
                }
            }
            stagedHydrationCompleted = true
        }
        stagedHydrationJob = job
        try {
            job.join()
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            // Allow future hydration attempts after transient failures.
        } finally {
            if (stagedHydrationJob === job) {
                stagedHydrationJob = null
            }
        }
    }

    fun resetStatus() {
        clearUptodateResetTimer()
        if (mutableState.value.updateStatus is AboutUpdateStatus.UpToDate) {
            mutableState.update { it.copy(updateStatus = AboutUpdateStatus.Idle) }
        }
    }

    fun checkForUpdates() {
        if (!mutableState.value.build.isUpdateSupported) return
        val status = mutableState.value.updateStatus
        if (status is AboutUpdateStatus.Checking ||
            status is AboutUpdateStatus.Downloading ||
            status is AboutUpdateStatus.Verifying
        ) {
            return
        }
        startupAutoCheckConsumed = true
        performUpdateCheck(silent = false)
    }

    private fun clearUptodateResetTimer() {
        uptodateResetJob?.cancel()
        uptodateResetJob = null
    }

    private fun scheduleUptodateReset() {
        clearUptodateResetTimer()
        uptodateResetJob = scope.launch {
            delay(UPTODATE_RESET_DELAY_MS)
            if (mutableState.value.updateStatus is AboutUpdateStatus.UpToDate) {
                mutableState.update { it.copy(updateStatus = AboutUpdateStatus.Idle) }
            }
            uptodateResetJob = null
        }
    }

    private fun performUpdateCheck(silent: Boolean, allowWhenNonIdle: Boolean = false) {
        val currentStatus = mutableState.value.updateStatus
        if (currentStatus is AboutUpdateStatus.Downloading ||
            currentStatus is AboutUpdateStatus.Verifying
        ) {
            return
        }
        if (silent && currentStatus is AboutUpdateStatus.ReadyToInstall) {
            return
        }
        if (silent && !allowWhenNonIdle && currentStatus !is AboutUpdateStatus.Idle) {
            return
        }
        clearUptodateResetTimer()
        if (checkJob?.isActive == true) {
            if (!silent && activeCheckSilent) {
                activeCheckSilent = false
                mutableState.update { it.copy(updateStatus = AboutUpdateStatus.Checking) }
            }
            return
        }
        val previousStatus = currentStatus
        activeCheckSilent = silent
        lastCheckAttemptAtMillis = clockMillis()
        if (!silent) {
            mutableState.update { it.copy(updateStatus = AboutUpdateStatus.Checking) }
        }
        val job = scope.launch {
            try {
                val loadedBefore = runCatching { generalSettings?.load() }.getOrNull()
                val mirrorPrefs = loadedBefore?.mirrorPreferences ?: mutableState.value.mirrorPreferences
                val result = checkForAppUpdate(mutableState.value.build, mirrorPrefs)

                // Re-read settings after network roundtrip so mid-check user toggles are respected.
                val loadedAfter = runCatching { generalSettings?.load() }.getOrNull() ?: loadedBefore
                val ignoredCode = loadedAfter?.ignoredUpdateVersionCode
                    ?: mutableState.value.ignoredVersionCode
                val autoDownloadEnabled = loadedAfter?.autoDownloadUpdates
                    ?: mutableState.value.autoDownloadUpdates
                val meteredPolicy = loadedAfter?.meteredDownloadPolicy
                    ?: mutableState.value.meteredDownloadPolicy
                val supportedAbis = apkInstaller?.supportedAbis() ?: DEFAULT_SUPPORTED_ABIS
                val wasSilent = activeCheckSilent
                val checkedAt = clockMillis()
                runCatching { stateStore?.writeLastCheckedAt(checkedAt) }

                val cached = if (result is AppUpdateCheckResult.UpdateAvailable) {
                    updateDownloader?.findCachedApk(result.latest, supportedAbis)
                } else {
                    null
                }
                if (result is AppUpdateCheckResult.UpdateAvailable && cached != null) {
                    runCatching {
                        updateDownloader?.ensureStagedMetadata(result.latest, cached.first, cached.second)
                    }
                }
                val matchingAsset = if (result is AppUpdateCheckResult.UpdateAvailable) {
                    result.latest.selectAssetForAbis(supportedAbis)
                } else {
                    null
                }

                if (result is AppUpdateCheckResult.UpdateAvailable) {
                    runCatching {
                        stateStore?.writePendingReleaseNotes(
                            CachedReleaseNotesMetadata(
                                versionName = result.latest.versionName,
                                versionCode = result.latest.versionCode,
                                body = ReleaseNotesParser.prepareReleaseNotesForStorage(result.latest.notes),
                                pubDate = result.latest.pubDate,
                            ),
                        )
                    }
                }

                val previousReady = previousStatus as? AboutUpdateStatus.ReadyToInstall
                var appliedCheckResult = false
                mutableState.update { current ->
                    if (current.updateStatus is AboutUpdateStatus.Downloading ||
                        current.updateStatus is AboutUpdateStatus.Verifying
                    ) {
                        return@update current.copy(lastCheckedAtMillis = checkedAt)
                    }
                    appliedCheckResult = true
                    val nextStatus = when (result) {
                        is AppUpdateCheckResult.UpToDate ->
                            if (wasSilent) AboutUpdateStatus.Idle else AboutUpdateStatus.UpToDate(result.latest)
                        is AppUpdateCheckResult.UpdateAvailable -> {
                            if (cached != null) {
                                val preservedError = if (previousReady?.release?.versionCode == result.latest.versionCode) {
                                    previousReady.lastApplyError
                                } else {
                                    null
                                }
                                AboutUpdateStatus.ReadyToInstall(
                                    release = result.latest,
                                    apkPath = cached.second,
                                    lastApplyError = preservedError,
                                )
                            } else {
                                AboutUpdateStatus.UpdateAvailable(
                                    release = result.latest,
                                    matchingAsset = matchingAsset,
                                    isIgnored = ignoredCode == result.latest.versionCode,
                                )
                            }
                        }
                    }
                    current.copy(
                        updateStatus = nextStatus,
                        ignoredVersionCode = ignoredCode,
                        autoDownloadUpdates = autoDownloadEnabled,
                        meteredDownloadPolicy = meteredPolicy,
                        lastCheckedAtMillis = checkedAt,
                        bannerDismissedForSession = if (!wasSilent && result is AppUpdateCheckResult.UpdateAvailable) {
                            false
                        } else {
                            current.bannerDismissedForSession
                        },
                    )
                }

                if (!appliedCheckResult) return@launch

                if (result is AppUpdateCheckResult.UpToDate && !wasSilent) {
                    scheduleUptodateReset()
                } else if (
                    result is AppUpdateCheckResult.UpdateAvailable &&
                    cached == null &&
                    wasSilent &&
                    autoDownloadEnabled &&
                    ignoredCode != result.latest.versionCode &&
                    matchingAsset != null
                ) {
                    val isMetered = networkStatus?.isActiveNetworkMetered() == true
                    if (!isMetered || meteredPolicy == MeteredDownloadPolicy.ALLOW) {
                        startDownload(allowMetered = false, silent = true)
                    }
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                if (!activeCheckSilent) {
                    mutableState.update { current ->
                        if (current.updateStatus is AboutUpdateStatus.Downloading ||
                            current.updateStatus is AboutUpdateStatus.Verifying
                        ) {
                            current
                        } else if (previousStatus is AboutUpdateStatus.ReadyToInstall) {
                            current.copy(updateStatus = previousStatus)
                        } else {
                            current.copy(updateStatus = AboutUpdateStatus.Error(AppUpdateErrorCategory.NETWORK))
                        }
                    }
                }
            } finally {
                if (checkJob === coroutineContext[Job]) {
                    checkJob = null
                }
            }
        }
        checkJob = job
    }

    fun startDownload(allowMetered: Boolean = false, silent: Boolean = false) {
        val existingDownload = downloadJob
        if (existingDownload != null && existingDownload.isActive) return
        val release = currentReleaseFromState() ?: return
        val downloader = updateDownloader ?: return
        val supportedAbis = apkInstaller?.supportedAbis() ?: DEFAULT_SUPPORTED_ABIS
        val asset = release.selectAssetForAbis(supportedAbis)
        if (asset == null) {
            if (!silent) {
                mutableState.update {
                    it.copy(
                        updateStatus = AboutUpdateStatus.Error(
                            category = AppUpdateErrorCategory.UNSUPPORTED_ABI,
                            release = release,
                        ),
                    )
                }
            }
            return
        }

        // Cancel any in-flight check so it cannot overwrite the upcoming download state.
        checkJob?.cancel()
        checkJob = null

        val priorStatus = mutableState.value.updateStatus
        val generation = ++activeDownloadGeneration
        downloadIsVerifying = false
        suppressPostVerifyAutoInstall = false
        val job = scope.launch(start = CoroutineStart.UNDISPATCHED) {
            try {
                // Wait for any cancelling previous download job to finish unwinding before touching .part.
                existingDownload?.join()

                val cached = downloader.findCachedApk(release, supportedAbis)
                if (cached != null) {
                    runCatching { downloader.ensureStagedMetadata(release, cached.first, cached.second) }
                    if (activeDownloadGeneration != generation) return@launch
                    mutableState.update {
                        it.copy(
                            updateStatus = AboutUpdateStatus.ReadyToInstall(
                                release = release,
                                apkPath = cached.second,
                            ),
                        )
                    }
                    if (!silent && !suppressPostVerifyAutoInstall && isAppInForeground() && !isRecordingActive()) {
                        installDownloadedApk()
                    }
                    return@launch
                }

                val loaded = runCatching { generalSettings?.load() }.getOrNull()
                val freshPolicy = loaded?.meteredDownloadPolicy ?: mutableState.value.meteredDownloadPolicy
                val metered = networkStatus?.isActiveNetworkMetered() == true
                if (metered) {
                    if (silent) {
                        if (freshPolicy != MeteredDownloadPolicy.ALLOW) {
                            mutableState.update { it.copy(meteredDownloadPolicy = freshPolicy) }
                            return@launch
                        }
                    } else {
                        when (freshPolicy) {
                            MeteredDownloadPolicy.BLOCK -> {
                                mutableState.update {
                                    it.copy(
                                        meteredDownloadPolicy = freshPolicy,
                                        updateStatus = AboutUpdateStatus.Error(
                                            category = AppUpdateErrorCategory.WIFI_REQUIRED,
                                            release = release,
                                        ),
                                    )
                                }
                                return@launch
                            }
                            MeteredDownloadPolicy.ASK -> if (!allowMetered) {
                                mutableState.update {
                                    it.copy(
                                        meteredDownloadPolicy = freshPolicy,
                                        showCellularConfirmDialog = true,
                                    )
                                }
                                return@launch
                            }
                            MeteredDownloadPolicy.ALLOW -> Unit
                        }
                    }
                }

                mutableState.update {
                    it.copy(
                        meteredDownloadPolicy = freshPolicy,
                        showCellularConfirmDialog = false,
                        updateStatus = AboutUpdateStatus.Downloading(
                            release = release,
                            asset = asset,
                            downloadedBytes = 0L,
                            totalBytes = asset.sizeBytes,
                            speedBytesPerSec = null,
                        ),
                    )
                }

                if (priorStatus is AboutUpdateStatus.Error || priorStatus is AboutUpdateStatus.ReadyToInstall) {
                    notificationPort?.cancel()
                }
                val fgsStarted = serviceController?.ensureStarted() ?: false

                val mirrorPrefs = loaded?.mirrorPreferences ?: mutableState.value.mirrorPreferences
                val apkPath = downloader.downloadApk(
                    release = release,
                    asset = asset,
                    mirror = mirrorPrefs,
                ) { progress ->
                    if (activeDownloadGeneration != generation) return@downloadApk
                    if (progress.stage == AppUpdateDownloadStage.VERIFYING) {
                        downloadIsVerifying = true
                    }
                    if (!fgsStarted && progress.stage != AppUpdateDownloadStage.READY) {
                        notificationPort?.updateProgress(release.versionName, progress)
                    }
                    mutableState.update { current ->
                        val nextStatus = when (progress.stage) {
                            AppUpdateDownloadStage.DOWNLOADING -> AboutUpdateStatus.Downloading(
                                release = release,
                                asset = asset,
                                downloadedBytes = progress.downloadedBytes,
                                totalBytes = progress.totalBytes ?: asset.sizeBytes,
                                speedBytesPerSec = progress.speedBytesPerSec,
                            )
                            AppUpdateDownloadStage.VERIFYING -> AboutUpdateStatus.Verifying(release)
                            AppUpdateDownloadStage.READY -> current.updateStatus
                        }
                        current.copy(updateStatus = nextStatus)
                    }
                }

                if (activeDownloadGeneration != generation) return@launch
                downloadIsVerifying = false
                mutableState.update {
                    it.copy(
                        updateStatus = AboutUpdateStatus.ReadyToInstall(
                            release = release,
                            apkPath = apkPath,
                            lastApplyError = null,
                        ),
                    )
                }
                serviceController?.stopIfIdle()
                notificationPort?.showReadyToInstall(release.versionName)

                if (!silent && !suppressPostVerifyAutoInstall && isAppInForeground() && !isRecordingActive()) {
                    installDownloadedApk(clearNotification = false)
                }
            } catch (error: CancellationException) {
                if (activeDownloadGeneration == generation) {
                    downloadIsVerifying = false
                    serviceController?.stopIfIdle()
                    notificationPort?.cancel()
                    mutableState.update { current ->
                        current.copy(
                            updateStatus = AboutUpdateStatus.UpdateAvailable(
                                release = release,
                                matchingAsset = asset,
                                isIgnored = current.ignoredVersionCode == release.versionCode,
                            ),
                        )
                    }
                }
                throw error
            } catch (error: AppUpdateException) {
                if (activeDownloadGeneration == generation) {
                    downloadIsVerifying = false
                    serviceController?.stopIfIdle()
                    if (!silent) {
                        notificationPort?.showFailed(release.versionName)
                        mutableState.update {
                            it.copy(
                                updateStatus = AboutUpdateStatus.Error(
                                    category = error.category,
                                    release = release,
                                ),
                            )
                        }
                    } else {
                        notificationPort?.cancel()
                        mutableState.update { current ->
                            current.copy(
                                updateStatus = AboutUpdateStatus.UpdateAvailable(
                                    release = release,
                                    matchingAsset = asset,
                                    isIgnored = current.ignoredVersionCode == release.versionCode,
                                ),
                            )
                        }
                    }
                }
            } catch (_: Exception) {
                if (activeDownloadGeneration == generation) {
                    downloadIsVerifying = false
                    serviceController?.stopIfIdle()
                    if (!silent) {
                        notificationPort?.showFailed(release.versionName)
                        mutableState.update {
                            it.copy(
                                updateStatus = AboutUpdateStatus.Error(
                                    category = AppUpdateErrorCategory.NETWORK,
                                    release = release,
                                ),
                            )
                        }
                    } else {
                        notificationPort?.cancel()
                        mutableState.update { current ->
                            current.copy(
                                updateStatus = AboutUpdateStatus.UpdateAvailable(
                                    release = release,
                                    matchingAsset = asset,
                                    isIgnored = current.ignoredVersionCode == release.versionCode,
                                ),
                            )
                        }
                    }
                }
            } finally {
                if (activeDownloadGeneration == generation) {
                    downloadIsVerifying = false
                }
                if (downloadJob === coroutineContext[Job]) {
                    downloadJob = null
                }
            }
        }
        if (job.isActive) {
            downloadJob = job
        }
    }

    fun confirmCellularDownload() {
        mutableState.update { it.copy(showCellularConfirmDialog = false) }
        startDownload(allowMetered = true, silent = false)
    }

    fun dismissCellularConfirmDialog() {
        mutableState.update { it.copy(showCellularConfirmDialog = false) }
    }

    fun cancelDownload() {
        if (downloadIsVerifying || mutableState.value.updateStatus is AboutUpdateStatus.Verifying) {
            return
        }
        downloadJob?.cancel()
    }

    suspend fun cancelDownloadAndAwait() {
        val job = downloadJob ?: return
        suppressPostVerifyAutoInstall = true
        try {
            if (downloadIsVerifying || mutableState.value.updateStatus is AboutUpdateStatus.Verifying) {
                job.join()
            } else {
                job.cancelAndJoin()
            }
        } finally {
            suppressPostVerifyAutoInstall = false
        }
    }

    fun retryDownloadWithMirror(mirror: GitHubMirrorStrategy) {
        scope.launch {
            generalSettings?.setGitHubMirror(mirror)
            mutableState.update { it.copy(githubMirror = mirror) }
            if (currentReleaseFromState() == null) {
                checkForUpdates()
            } else {
                startDownload(allowMetered = false, silent = false)
            }
        }
    }

    fun ignoreAvailableUpdate() {
        val release = currentReleaseFromState() ?: return
        scope.launch {
            generalSettings?.setIgnoredUpdateVersionCode(release.versionCode)
            mutableState.update { current ->
                val status = current.updateStatus
                current.copy(
                    ignoredVersionCode = release.versionCode,
                    bannerDismissedForSession = true,
                    updateStatus = if (status is AboutUpdateStatus.UpdateAvailable) {
                        status.copy(isIgnored = true)
                    } else {
                        status
                    },
                )
            }
        }
    }

    fun clearIgnoredUpdate() {
        scope.launch {
            generalSettings?.setIgnoredUpdateVersionCode(null)
            mutableState.update { current ->
                val status = current.updateStatus
                current.copy(
                    ignoredVersionCode = null,
                    bannerDismissedForSession = false,
                    updateStatus = if (status is AboutUpdateStatus.UpdateAvailable) {
                        status.copy(isIgnored = false)
                    } else {
                        status
                    },
                )
            }
        }
    }

    fun dismissBannerForSession() {
        mutableState.update { it.copy(bannerDismissedForSession = true) }
    }

    fun openReleaseNotesForCurrentUpdate() {
        val release = currentReleaseFromState() ?: return
        val body = release.notes
        if (ReleaseNotesParser.sanitizeReleaseNotes(body) == null) return
        mutableState.update {
            it.copy(
                releaseNotesSheet = ReleaseNotesSheetState(
                    version = release.versionName,
                    body = body,
                    date = release.pubDate,
                    source = ReleaseNotesSheetSource.UPDATE,
                ),
            )
        }
    }

    fun closeReleaseNotesSheet() {
        val current = mutableState.value.releaseNotesSheet
        if (current?.source == ReleaseNotesSheetSource.WHATS_NEW) {
            runCatching { stateStore?.writeWhatsNewDismissedVersion(current.version) }
        }
        mutableState.update { it.copy(releaseNotesSheet = null) }
    }

    fun installDownloadedApk(clearNotification: Boolean = true): InstallTriggerResult {
        val ready = mutableState.value.updateStatus as? AboutUpdateStatus.ReadyToInstall
            ?: return InstallTriggerResult.NOT_READY
        val installer = apkInstaller ?: return InstallTriggerResult.NOT_READY
        if (!apkExists(ready.apkPath)) {
            val supportedAbis = installer.supportedAbis()
            notificationPort?.cancel()
            mutableState.update { current ->
                current.copy(
                    showInstallPermissionDialog = false,
                    pendingInstallApkPath = null,
                    updateStatus = AboutUpdateStatus.UpdateAvailable(
                        release = ready.release,
                        matchingAsset = ready.release.selectAssetForAbis(supportedAbis),
                        isIgnored = current.ignoredVersionCode == ready.release.versionCode,
                    ),
                )
            }
            return InstallTriggerResult.NOT_READY
        }
        if (!installer.canRequestPackageInstalls()) {
            awaitingInstallPermissionReturn = false
            mutableState.update {
                it.copy(
                    showInstallPermissionDialog = true,
                    pendingInstallApkPath = ready.apkPath,
                )
            }
            return InstallTriggerResult.NEEDS_PERMISSION_UI
        }
        return try {
            if (ready.lastApplyError != null) {
                mutableState.update { current ->
                    val status = current.updateStatus
                    if (status is AboutUpdateStatus.ReadyToInstall) {
                        current.copy(updateStatus = status.copy(lastApplyError = null))
                    } else {
                        current
                    }
                }
                scope.launch { runCatching { updateDownloader?.recordApplyError(ready.release.versionCode, null) } }
            }
            if (clearNotification) {
                notificationPort?.cancel()
            }
            installer.installApk(ready.apkPath)
            InstallTriggerResult.LAUNCHED
        } catch (error: AppUpdateException) {
            val detail = error.message?.takeIf { it.isNotBlank() }
            scope.launch { runCatching { updateDownloader?.recordApplyError(ready.release.versionCode, detail) } }
            mutableState.update {
                it.copy(
                    updateStatus = AboutUpdateStatus.ReadyToInstall(
                        release = ready.release,
                        apkPath = ready.apkPath,
                        lastApplyError = detail,
                    ),
                )
            }
            InstallTriggerResult.FAILED
        }
    }

    suspend fun installDownloadedApkFromNotification(): InstallTriggerResult {
        if (!mutableState.value.build.isUpdateSupported) {
            return InstallTriggerResult.NOT_READY
        }
        if (mutableState.value.updateStatus !is AboutUpdateStatus.ReadyToInstall) {
            hydrateStagedUpdateOffline(mutableState.value.build)
        }
        return installDownloadedApk()
    }

    fun openInstallPermissionSettings() {
        awaitingInstallPermissionReturn = true
        mutableState.update { it.copy(showInstallPermissionDialog = false) }
        try {
            apkInstaller?.openInstallPermissionSettings()
        } catch (error: AppUpdateException) {
            awaitingInstallPermissionReturn = false
            val release = currentReleaseFromState()
            mutableState.update {
                it.copy(
                    pendingInstallApkPath = null,
                    updateStatus = AboutUpdateStatus.Error(
                        category = error.category,
                        release = release,
                    ),
                )
            }
        }
    }

    fun dismissInstallPermissionDialog() {
        awaitingInstallPermissionReturn = false
        mutableState.update {
            it.copy(
                showInstallPermissionDialog = false,
                pendingInstallApkPath = null,
            )
        }
    }

    fun onHostResumed() {
        val pendingPath = mutableState.value.pendingInstallApkPath
        if (pendingPath != null && awaitingInstallPermissionReturn) {
            awaitingInstallPermissionReturn = false
            val installer = apkInstaller
            mutableState.update {
                it.copy(
                    showInstallPermissionDialog = false,
                    pendingInstallApkPath = null,
                )
            }
            if (installer != null && installer.canRequestPackageInstalls()) {
                val ready = mutableState.value.updateStatus as? AboutUpdateStatus.ReadyToInstall
                if (!apkExists(pendingPath)) {
                    if (ready != null) {
                        notificationPort?.cancel()
                        mutableState.update { current ->
                            current.copy(
                                updateStatus = AboutUpdateStatus.UpdateAvailable(
                                    release = ready.release,
                                    matchingAsset = ready.release.selectAssetForAbis(installer.supportedAbis()),
                                    isIgnored = current.ignoredVersionCode == ready.release.versionCode,
                                ),
                            )
                        }
                    }
                    return
                }
                try {
                    notificationPort?.cancel()
                    installer.installApk(pendingPath)
                    if (ready != null && ready.lastApplyError != null) {
                        mutableState.update { it.copy(updateStatus = ready.copy(lastApplyError = null)) }
                        scope.launch { runCatching { updateDownloader?.recordApplyError(ready.release.versionCode, null) } }
                    }
                } catch (error: AppUpdateException) {
                    val detail = error.message?.takeIf { it.isNotBlank() }
                    if (ready != null) {
                        scope.launch { runCatching { updateDownloader?.recordApplyError(ready.release.versionCode, detail) } }
                        mutableState.update { it.copy(updateStatus = ready.copy(lastApplyError = detail)) }
                    } else {
                        val release = currentReleaseFromState()
                        mutableState.update {
                            it.copy(
                                updateStatus = AboutUpdateStatus.Error(
                                    category = error.category,
                                    release = release,
                                ),
                            )
                        }
                    }
                }
            }
            return
        }

        maybeCheckIfStaleOnForegroundResume()
    }

    private fun maybeCheckIfStaleOnForegroundResume() {
        if (!startupHydrationCompleted) return
        val current = mutableState.value
        if (!current.build.isUpdateSupported || !current.autoCheckUpdates) return
        when (current.updateStatus) {
            AboutUpdateStatus.Checking,
            is AboutUpdateStatus.Downloading,
            is AboutUpdateStatus.Verifying,
            is AboutUpdateStatus.ReadyToInstall,
            -> return
            else -> Unit
        }
        val now = clockMillis()
        val lastAttempt = lastCheckAttemptAtMillis
        if (lastAttempt != null && now >= lastAttempt && now - lastAttempt < FAILED_CHECK_RETRY_COOLDOWN_MS) {
            return
        }
        val lastChecked = current.lastCheckedAtMillis
            ?: runCatching { stateStore?.readState()?.lastCheckedAtMillis }.getOrNull()
            ?: 0L
        val elapsed = now - lastChecked
        if (lastChecked <= 0L || elapsed >= AUTO_UPDATE_CHECK_INTERVAL_MS || elapsed < -CLOCK_SKEW_TOLERANCE_MS) {
            performUpdateCheck(silent = true, allowWhenNonIdle = true)
        }
    }

    fun onUpdateCacheCleared() {
        val ready = mutableState.value.updateStatus as? AboutUpdateStatus.ReadyToInstall ?: return
        val supportedAbis = apkInstaller?.supportedAbis() ?: DEFAULT_SUPPORTED_ABIS
        scope.launch(start = CoroutineStart.UNDISPATCHED) {
            if (updateDownloader?.findCachedApk(ready.release, supportedAbis) != null) return@launch
            notificationPort?.cancel()
            awaitingInstallPermissionReturn = false
            mutableState.update { current ->
                val currentReady = current.updateStatus as? AboutUpdateStatus.ReadyToInstall
                if (currentReady == null || currentReady.release.versionCode != ready.release.versionCode) {
                    return@update current
                }
                current.copy(
                    showInstallPermissionDialog = false,
                    pendingInstallApkPath = null,
                    updateStatus = AboutUpdateStatus.UpdateAvailable(
                        release = ready.release,
                        matchingAsset = ready.release.selectAssetForAbis(supportedAbis),
                        isIgnored = current.ignoredVersionCode == ready.release.versionCode,
                    ),
                )
            }
        }
    }

    private fun currentReleaseFromState(): AppReleaseInfo? = when (val status = mutableState.value.updateStatus) {
        is AboutUpdateStatus.UpdateAvailable -> status.release
        is AboutUpdateStatus.Downloading -> status.release
        is AboutUpdateStatus.Verifying -> status.release
        is AboutUpdateStatus.ReadyToInstall -> status.release
        is AboutUpdateStatus.Error -> status.release
        else -> null
    }

    companion object {
        const val UPTODATE_RESET_DELAY_MS = 6_000L
        const val AUTO_UPDATE_CHECK_INTERVAL_MS = 6L * 60L * 60L * 1_000L
        const val FAILED_CHECK_RETRY_COOLDOWN_MS = 15L * 60L * 1_000L
        private const val CLOCK_SKEW_TOLERANCE_MS = 60_000L
        private val DEFAULT_SUPPORTED_ABIS = listOf("arm64-v8a", "x86_64")
    }
}
