package com.sona.android.app.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.application.settings.ApkInstallerPort
import com.sona.android.application.settings.AppApkAsset
import com.sona.android.application.settings.AppBuildInfo
import com.sona.android.application.settings.AppReleaseInfo
import com.sona.android.application.settings.AppUpdateDownloadPort
import com.sona.android.application.settings.AppUpdateDownloadProgress
import com.sona.android.application.settings.AppUpdateErrorCategory
import com.sona.android.application.settings.AppUpdateStateStorePort
import com.sona.android.application.settings.CheckForAppUpdate
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.MirrorPreferences
import com.sona.android.application.settings.NetworkStatusPort
import kotlinx.coroutines.flow.StateFlow

interface AppUpdateNotificationPort {
    fun updateProgress(versionName: String, progress: AppUpdateDownloadProgress)
    fun showReadyToInstall(versionName: String)
    fun showFailed(versionName: String)
    fun cancel()
}

sealed interface AboutUpdateStatus {
    data object Idle : AboutUpdateStatus
    data object Checking : AboutUpdateStatus
    data class UpToDate(val latest: AppReleaseInfo) : AboutUpdateStatus
    data class UpdateAvailable(
        val release: AppReleaseInfo,
        val matchingAsset: AppApkAsset? = null,
        val isIgnored: Boolean = false,
    ) : AboutUpdateStatus
    data class Downloading(
        val release: AppReleaseInfo,
        val asset: AppApkAsset,
        val downloadedBytes: Long = 0L,
        val totalBytes: Long? = asset.sizeBytes,
        val speedBytesPerSec: Long? = null,
    ) : AboutUpdateStatus
    data class Verifying(val release: AppReleaseInfo) : AboutUpdateStatus
    data class ReadyToInstall(
        val release: AppReleaseInfo,
        val apkPath: String,
        val lastApplyError: String? = null,
    ) : AboutUpdateStatus
    data class Error(
        val category: AppUpdateErrorCategory = AppUpdateErrorCategory.NETWORK,
        val release: AppReleaseInfo? = null,
    ) : AboutUpdateStatus
}

data class AboutSettingsUiState(
    val build: AppBuildInfo,
    val updateStatus: AboutUpdateStatus = AboutUpdateStatus.Idle,
    val autoCheckUpdates: Boolean = true,
    val autoDownloadUpdates: Boolean = true,
    val githubMirror: GitHubMirrorStrategy = GitHubMirrorStrategy.AUTO,
    val githubCustomMirrorUrl: String? = null,
    val meteredDownloadPolicy: MeteredDownloadPolicy = MeteredDownloadPolicy.ASK,
    val ignoredVersionCode: Int? = null,
    val lastCheckedAtMillis: Long? = null,
    val showCellularConfirmDialog: Boolean = false,
    val showInstallPermissionDialog: Boolean = false,
    val pendingInstallApkPath: String? = null,
    val bannerDismissedForSession: Boolean = false,
    val releaseNotesSheet: ReleaseNotesSheetState? = null,
) {
    val mirrorPreferences: MirrorPreferences
        get() = MirrorPreferences(
            githubMirror = githubMirror,
            githubCustomMirrorUrl = githubCustomMirrorUrl,
        )

    val hasActionableUpdateBadge: Boolean
        get() = when (updateStatus) {
            is AboutUpdateStatus.UpdateAvailable -> !updateStatus.isIgnored
            is AboutUpdateStatus.Downloading -> true
            is AboutUpdateStatus.Verifying -> true
            is AboutUpdateStatus.ReadyToInstall -> true
            else -> false
        }

    val showStartupBanner: Boolean
        get() = !bannerDismissedForSession && when (updateStatus) {
            is AboutUpdateStatus.UpdateAvailable -> !updateStatus.isIgnored
            is AboutUpdateStatus.Downloading -> true
            is AboutUpdateStatus.Verifying -> true
            is AboutUpdateStatus.ReadyToInstall -> true
            else -> false
        }
}

class AboutSettingsViewModel private constructor(
    private val coordinatorProvider: (ViewModel) -> AppUpdateCoordinator,
) : ViewModel() {
    private val coordinator: AppUpdateCoordinator = coordinatorProvider(this)
    val state: StateFlow<AboutSettingsUiState> = coordinator.state

    constructor(coordinator: AppUpdateCoordinator) : this({ coordinator })

    constructor(
        build: AppBuildInfo,
        checkForAppUpdate: CheckForAppUpdate,
        updateDownloader: AppUpdateDownloadPort? = null,
        apkInstaller: ApkInstallerPort? = null,
        generalSettings: GeneralSettingsPort? = null,
        networkStatus: NetworkStatusPort? = null,
        notificationPort: AppUpdateNotificationPort? = null,
        stateStore: AppUpdateStateStorePort? = null,
        serviceController: AppUpdateServiceController? = null,
        isAppInForeground: () -> Boolean = { true },
        isRecordingActive: () -> Boolean = { false },
        clockMillis: () -> Long = { System.currentTimeMillis() },
        apkExists: (String) -> Boolean = { true },
    ) : this(
        coordinatorProvider = { vm ->
            AppUpdateCoordinator(
                build = build,
                scope = vm.viewModelScope,
                checkForAppUpdate = checkForAppUpdate,
                updateDownloader = updateDownloader,
                apkInstaller = apkInstaller,
                generalSettings = generalSettings,
                networkStatus = networkStatus,
                notificationPort = notificationPort,
                stateStore = stateStore,
                serviceController = serviceController,
                isAppInForeground = isAppInForeground,
                isRecordingActive = isRecordingActive,
                clockMillis = clockMillis,
                apkExists = apkExists,
            )
        },
    )

    fun checkOnStartupIfEnabled() = coordinator.checkOnStartupIfEnabled()

    fun resetStatus() = coordinator.resetStatus()

    fun checkForUpdates() = coordinator.checkForUpdates()

    fun startDownload(allowMetered: Boolean = false) =
        coordinator.startDownload(allowMetered = allowMetered, silent = false)

    fun confirmCellularDownload() = coordinator.confirmCellularDownload()

    fun dismissCellularConfirmDialog() = coordinator.dismissCellularConfirmDialog()

    fun cancelDownload() = coordinator.cancelDownload()

    suspend fun cancelDownloadAndAwait() = coordinator.cancelDownloadAndAwait()

    fun retryDownloadWithMirror(mirror: GitHubMirrorStrategy) =
        coordinator.retryDownloadWithMirror(mirror)

    fun ignoreAvailableUpdate() = coordinator.ignoreAvailableUpdate()

    fun clearIgnoredUpdate() = coordinator.clearIgnoredUpdate()

    fun dismissBannerForSession() = coordinator.dismissBannerForSession()

    fun openReleaseNotesForCurrentUpdate() = coordinator.openReleaseNotesForCurrentUpdate()

    fun closeReleaseNotesSheet() = coordinator.closeReleaseNotesSheet()

    fun installDownloadedApk(): InstallTriggerResult = coordinator.installDownloadedApk()

    suspend fun installDownloadedApkFromNotification(): InstallTriggerResult =
        coordinator.installDownloadedApkFromNotification()

    fun openInstallPermissionSettings() = coordinator.openInstallPermissionSettings()

    fun dismissInstallPermissionDialog() = coordinator.dismissInstallPermissionDialog()

    fun onHostResumed() = coordinator.onHostResumed()

    fun onUpdateCacheCleared() = coordinator.onUpdateCacheCleared()

    companion object {
        const val UPTODATE_RESET_DELAY_MS = AppUpdateCoordinator.UPTODATE_RESET_DELAY_MS

        fun factory(coordinator: AppUpdateCoordinator): ViewModelProvider.Factory =
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T {
                    require(modelClass.isAssignableFrom(AboutSettingsViewModel::class.java))
                    return AboutSettingsViewModel(coordinator) as T
                }
            }

        fun factory(
            build: AppBuildInfo,
            checkForAppUpdate: CheckForAppUpdate,
            updateDownloader: AppUpdateDownloadPort? = null,
            apkInstaller: ApkInstallerPort? = null,
            generalSettings: GeneralSettingsPort? = null,
            networkStatus: NetworkStatusPort? = null,
            notificationPort: AppUpdateNotificationPort? = null,
            stateStore: AppUpdateStateStorePort? = null,
            serviceController: AppUpdateServiceController? = null,
        ): ViewModelProvider.Factory = object : ViewModelProvider.Factory {
            @Suppress("UNCHECKED_CAST")
            override fun <T : ViewModel> create(modelClass: Class<T>): T {
                require(modelClass.isAssignableFrom(AboutSettingsViewModel::class.java))
                return AboutSettingsViewModel(
                    build = build,
                    checkForAppUpdate = checkForAppUpdate,
                    updateDownloader = updateDownloader,
                    apkInstaller = apkInstaller,
                    generalSettings = generalSettings,
                    networkStatus = networkStatus,
                    notificationPort = notificationPort,
                    stateStore = stateStore,
                    serviceController = serviceController,
                ) as T
            }
        }
    }
}
