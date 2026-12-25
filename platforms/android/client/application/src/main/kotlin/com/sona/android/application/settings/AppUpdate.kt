package com.sona.android.application.settings

const val MAXIMUM_ANDROID_VERSION_CODE = 2_100_000_000

enum class AppUpdateChannel(val wireValue: String) {
    STABLE("stable"),
    NIGHTLY("nightly"),
    CI("ci"),
    DEV("dev"),
    ;

    val isUpdateSupported: Boolean
        get() = this == STABLE || this == NIGHTLY

    companion object {
        fun fromWireValue(value: String): AppUpdateChannel =
            entries.firstOrNull { it.wireValue == value }
                ?: throw IllegalArgumentException("Unsupported app update channel")
    }
}

data class AppBuildInfo(
    val appName: String,
    val versionName: String,
    val versionCode: Int,
    val channel: AppUpdateChannel,
    val semver: String = versionName,
    val commitSha: String = "unknown",
    val isDirty: Boolean = false,
    val buildNumber: String? = null,
    val buildTimestamp: String = "",
    val displayVersion: String = versionName,
    val isUpdateSupported: Boolean = channel.isUpdateSupported,
) {
    init {
        require(appName.isNotBlank())
        require(versionName.isNotBlank())
        require(semver.isNotBlank())
        require(displayVersion.isNotBlank())
        require(versionCode in 1..MAXIMUM_ANDROID_VERSION_CODE)
    }
}

data class AppApkAsset(
    val abi: String,
    val url: String,
    val sha256: String,
    val sizeBytes: Long,
) {
    init {
        require(abi.isNotBlank())
        require(url.startsWith("https://"))
        require(sha256.matches(Regex("[0-9a-f]{64}")))
        require(sizeBytes > 0L)
    }
}

data class AppReleaseInfo(
    val versionName: String,
    val versionCode: Int,
    val channel: AppUpdateChannel,
    val releasePageUrl: String,
    val pubDate: String? = null,
    val notes: String? = null,
    val signing: String? = null,
    val assets: Map<String, AppApkAsset> = emptyMap(),
) {
    init {
        require(versionName.isNotBlank())
        require(versionCode in 1..MAXIMUM_ANDROID_VERSION_CODE)
        require(releasePageUrl.startsWith("https://"))
    }

    fun selectAssetForAbis(supportedAbis: List<String>): AppApkAsset? {
        for (abi in supportedAbis) {
            assets[abi]?.let { return it }
        }
        return null
    }
}

enum class AppUpdateDownloadStage {
    DOWNLOADING,
    VERIFYING,
    READY,
}

data class AppUpdateDownloadProgress(
    val downloadedBytes: Long,
    val totalBytes: Long?,
    val stage: AppUpdateDownloadStage,
    val speedBytesPerSec: Long? = null,
)

data class StagedAppUpdate(
    val release: AppReleaseInfo,
    val asset: AppApkAsset,
    val apkPath: String,
    val lastApplyError: String? = null,
)

data class CachedReleaseNotesMetadata(
    val versionName: String,
    val versionCode: Int? = null,
    val body: String? = null,
    val pubDate: String? = null,
)

data class AppUpdatePersistedState(
    val lastCheckedAtMillis: Long? = null,
    val lastSeenVersionCode: Int? = null,
    val lastSeenVersionName: String? = null,
    val lastSeenCommitSha: String? = null,
    val pendingReleaseNotes: CachedReleaseNotesMetadata? = null,
    val whatsNewDismissedVersion: String? = null,
)

interface AppUpdateStateStorePort {
    fun readState(): AppUpdatePersistedState
    fun writeLastCheckedAt(timestampMillis: Long)
    fun writeLastSeenBuild(versionCode: Int, versionName: String, commitSha: String?)
    fun writePendingReleaseNotes(metadata: CachedReleaseNotesMetadata)
    fun clearPendingReleaseNotes()
    fun writeWhatsNewDismissedVersion(version: String)
}

enum class AppUpdateErrorCategory {
    NETWORK,
    VERIFICATION_FAILED,
    UNSUPPORTED_ABI,
    WIFI_REQUIRED,
    INSTALL_PERMISSION_REQUIRED,
    INSTALL_FAILED,
}

class AppUpdateException(
    val category: AppUpdateErrorCategory,
    message: String,
    cause: Throwable? = null,
) : RuntimeException(message, cause)

fun interface AppUpdatePort {
    suspend fun latestRelease(
        channel: AppUpdateChannel,
        mirror: MirrorPreferences,
    ): AppReleaseInfo
}

interface AppUpdateDownloadPort {
    suspend fun downloadApk(
        asset: AppApkAsset,
        versionCode: Int,
        mirror: MirrorPreferences,
        onProgress: (AppUpdateDownloadProgress) -> Unit,
    ): String

    suspend fun downloadApk(
        release: AppReleaseInfo,
        asset: AppApkAsset,
        mirror: MirrorPreferences,
        onProgress: (AppUpdateDownloadProgress) -> Unit,
    ): String = downloadApk(
        asset = asset,
        versionCode = release.versionCode,
        mirror = mirror,
        onProgress = onProgress,
    )

    suspend fun findCachedApk(release: AppReleaseInfo, supportedAbis: List<String>): Pair<AppApkAsset, String>?

    suspend fun ensureStagedMetadata(
        release: AppReleaseInfo,
        asset: AppApkAsset,
        apkPath: String,
    ) {}

    suspend fun readStagedUpdate(
        currentVersionCode: Int,
        expectedChannel: AppUpdateChannel,
        supportedAbis: List<String>,
    ): StagedAppUpdate? = null

    suspend fun recordApplyError(versionCode: Int, errorMessage: String?) {}

    suspend fun cleanupStaleUpdates(currentVersionCode: Int)

    suspend fun clearCachedUpdates(): Long
}

sealed interface AppUpdateCheckResult {
    val latest: AppReleaseInfo

    data class UpToDate(
        override val latest: AppReleaseInfo,
    ) : AppUpdateCheckResult

    data class UpdateAvailable(
        override val latest: AppReleaseInfo,
    ) : AppUpdateCheckResult
}

class CheckForAppUpdate(
    private val updates: AppUpdatePort,
) {
    suspend operator fun invoke(
        current: AppBuildInfo,
        mirror: MirrorPreferences = MirrorPreferences(),
    ): AppUpdateCheckResult {
        require(current.isUpdateSupported) {
            "Auto-update is not supported for ${current.channel.wireValue} channel"
        }
        val latest = updates.latestRelease(current.channel, mirror)
        require(latest.channel == current.channel) {
            "The update channel does not match the current build"
        }
        return if (latest.versionCode > current.versionCode) {
            AppUpdateCheckResult.UpdateAvailable(latest)
        } else {
            AppUpdateCheckResult.UpToDate(latest)
        }
    }

    suspend operator fun invoke(
        current: AppBuildInfo,
        mirror: DownloadMirror,
    ): AppUpdateCheckResult = invoke(current, mirror.toMirrorPreferences())
}
