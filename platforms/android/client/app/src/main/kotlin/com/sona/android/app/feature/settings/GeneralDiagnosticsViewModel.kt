package com.sona.android.app.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.application.data.FileTransferPort
import com.sona.android.application.settings.AppBuildInfo
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.AppLogPort
import com.sona.android.application.settings.AudioCleanupReport
import com.sona.android.application.settings.DiagnosticsPort
import com.sona.android.application.settings.DiagnosticsSummary
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.LogRedactor
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.NetworkStatusPort
import com.sona.android.application.settings.StorageUsagePort
import com.sona.android.application.settings.StorageUsageSummary
import java.time.LocalDate
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

enum class GeneralDiagnosticsNotice {
    CACHE_CLEARED,
    LOGS_EXPORTED,
    LOGS_CLEARED,
    OPERATION_FAILED,
}

data class AudioCleanupPreview(val days: Int, val excluded: Set<String>, val report: AudioCleanupReport)

data class GeneralDiagnosticsUiState(
    val checkingAudio: Boolean = false,
    val audioPreview: AudioCleanupPreview? = null,
    val audioCleanupResult: AudioCleanupReport? = null,
    val settings: GeneralSettings = GeneralSettings(),
    val storageSummary: StorageUsageSummary? = null,
    val diagnosticsSummary: DiagnosticsSummary? = null,
    val logSizeBytes: Long = 0L,
    val loadingStorage: Boolean = false,
    val loadingDiagnostics: Boolean = false,
    val clearingCache: Boolean = false,
    val exportingLogs: Boolean = false,
    val recentLogsPreview: String? = null,
    val loadingLogsPreview: Boolean = false,
    val isMeteredNetwork: Boolean = false,
    val notice: GeneralDiagnosticsNotice? = null,
    val lastFreedBytes: Long = 0L,
)

class GeneralDiagnosticsViewModel(
    private val generalSettings: GeneralSettingsPort,
    private val storageUsage: StorageUsagePort,
    private val diagnostics: DiagnosticsPort,
    private val appLogs: AppLogPort,
    private val fileTransfers: FileTransferPort,
    private val permissionChecker: () -> Pair<Boolean, Boolean>,
    private val onBeforeClearTempCaches: (suspend () -> Unit)? = null,
    private val onUpdateCacheCleared: (() -> Unit)? = null,
    private val build: AppBuildInfo? = null,
    private val networkStatus: NetworkStatusPort? = null,
    private val protectedHistoryIds: suspend () -> Set<String> = { emptySet() },
    private val onAudioCleaned: () -> Unit = {},
    private val localDayKeyProvider: () -> String = { LocalDate.now().toString() },
    deferInitialLoad: Boolean = false,
) : ViewModel() {
    private val mutableState = MutableStateFlow(GeneralDiagnosticsUiState())
    val state: StateFlow<GeneralDiagnosticsUiState> = mutableState.asStateFlow()
    private var hasLoadedInitial = false
    private var autoCleanupInFlight = false
    private var autoCleanupJob: Job? = null
    private var lastAutoCleanupDayKey: String? = null

    init {
        viewModelScope.launch {
            generalSettings.settings.collect { settings ->
                mutableState.update { it.copy(settings = settings) }
            }
        }
        if (!deferInitialLoad) {
            ensureLoaded()
        }
    }

    fun ensureLoaded() {
        if (hasLoadedInitial) return
        hasLoadedInitial = true
        refresh()
    }

    fun refresh() {
        hasLoadedInitial = true
        refreshNetworkStatus()
        refreshStorage()
        refreshDiagnostics()
    }

    fun refreshNetworkStatus() {
        val metered = runCatching { networkStatus?.isActiveNetworkMetered() == true }.getOrDefault(false)
        mutableState.update { it.copy(isMeteredNetwork = metered) }
    }

    fun refreshStorage() {
        mutableState.update { it.copy(loadingStorage = true) }
        viewModelScope.launch {
            try {
                val summary = storageUsage.loadSummary()
                val logBytes = appLogs.logSizeBytes()
                mutableState.update {
                    it.copy(
                        storageSummary = summary,
                        logSizeBytes = logBytes,
                        loadingStorage = false,
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableState.update {
                    it.copy(
                        loadingStorage = false,
                        notice = GeneralDiagnosticsNotice.OPERATION_FAILED,
                    )
                }
            }
        }
    }

    fun refreshDiagnostics() {
        mutableState.update { it.copy(loadingDiagnostics = true) }
        viewModelScope.launch {
            try {
                val (micGranted, notificationGranted) = permissionChecker()
                val summary = diagnostics.loadSummary(micGranted, notificationGranted)
                val logBytes = appLogs.logSizeBytes()
                mutableState.update {
                    it.copy(
                        diagnosticsSummary = summary,
                        logSizeBytes = logBytes,
                        loadingDiagnostics = false,
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableState.update {
                    it.copy(
                        loadingDiagnostics = false,
                        notice = GeneralDiagnosticsNotice.OPERATION_FAILED,
                    )
                }
            }
        }
    }

    fun setAutoCheckUpdates(enabled: Boolean) {
        viewModelScope.launch { generalSettings.setAutoCheckUpdates(enabled) }
    }

    fun setAutoDownloadUpdates(enabled: Boolean) {
        viewModelScope.launch { generalSettings.setAutoDownloadUpdates(enabled) }
    }

    fun setGitHubMirror(strategy: GitHubMirrorStrategy) {
        viewModelScope.launch { generalSettings.setGitHubMirror(strategy) }
    }

    fun setGitHubCustomMirrorUrl(url: String?) {
        viewModelScope.launch { generalSettings.setGitHubCustomMirrorUrl(url) }
    }

    fun setHuggingFaceMirror(strategy: HuggingFaceMirrorStrategy) {
        viewModelScope.launch { generalSettings.setHuggingFaceMirror(strategy) }
    }

    fun setHuggingFaceCustomMirrorUrl(url: String?) {
        viewModelScope.launch { generalSettings.setHuggingFaceCustomMirrorUrl(url) }
    }

    fun setMeteredDownloadPolicy(policy: MeteredDownloadPolicy) {
        viewModelScope.launch { generalSettings.setMeteredDownloadPolicy(policy) }
    }

    fun setLogLevel(level: AppLogLevel) {
        appLogs.applyLogLevel(level)
        viewModelScope.launch { generalSettings.setLogLevel(level) }
    }

    fun clearIgnoredUpdateVersion() {
        viewModelScope.launch { generalSettings.setIgnoredUpdateVersionCode(null) }
    }

    fun setHistoryAudioRetentionDays(days: Int?) {
        if (days != null && days < 0) return
        mutableState.update { it.copy(audioPreview = null, audioCleanupResult = null) }
        viewModelScope.launch {
            try {
                generalSettings.setHistoryAudioRetentionDays(days)
                lastAutoCleanupDayKey = localDayKeyProvider()
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableState.update { it.copy(notice = GeneralDiagnosticsNotice.OPERATION_FAILED) }
            }
        }
    }

    fun runAutoAudioCleanupIfDue() {
        val dayKey = localDayKeyProvider()
        if (autoCleanupInFlight || state.value.checkingAudio || lastAutoCleanupDayKey == dayKey) return
        autoCleanupInFlight = true
        autoCleanupJob = viewModelScope.launch {
            var attemptedCleanup = false
            try {
                val retentionDays = generalSettings.load().historyAudioRetentionDays
                if (retentionDays == null || retentionDays < 0 || lastAutoCleanupDayKey == dayKey) {
                    return@launch
                }
                val excluded = protectedHistoryIds()
                // Re-check retention in case the user changed it (e.g. to Keep forever) while suspended.
                val latestRetentionDays = generalSettings.load().historyAudioRetentionDays
                if (latestRetentionDays != retentionDays || lastAutoCleanupDayKey == dayKey) {
                    return@launch
                }
                attemptedCleanup = true
                lastAutoCleanupDayKey = dayKey
                val report = storageUsage.cleanupAudio(retentionDays, excluded)
                if (report.removedCount > 0L || report.missingMarkedCount > 0L) {
                    onAudioCleaned()
                    if (hasLoadedInitial) {
                        refreshStorage()
                    }
                }
            } catch (error: CancellationException) {
                if (attemptedCleanup) {
                    lastAutoCleanupDayKey = null
                }
                throw error
            } catch (_: Exception) {
                if (attemptedCleanup) {
                    lastAutoCleanupDayKey = null
                }
                // Background auto-cleanup stays silent; manual cleanup reports errors.
            } finally {
                autoCleanupInFlight = false
                autoCleanupJob = null
            }
        }
    }

    fun previewAudioCleanup(days: Int? = state.value.settings.historyAudioRetentionDays) {
        if (days == null || days < 0 || state.value.checkingAudio) return
        runAudioOperation {
            val excluded = protectedHistoryIds()
            val report = storageUsage.previewAudioCleanup(days, excluded)
            mutableState.update { it.copy(audioPreview = AudioCleanupPreview(days, excluded, report)) }
        }
    }

    fun dismissAudioPreview() = mutableState.update { it.copy(audioPreview = null) }

    fun confirmAudioCleanup() {
        val preview = state.value.audioPreview ?: return
        val hasWork = preview.report.removedCount > 0L || preview.report.missingMarkedCount > 0L
        if (state.value.checkingAudio || !hasWork) return
        runAudioOperation {
            // Keep all preview exclusions and additionally protect tasks started while the dialog was open.
            val excluded = preview.excluded + protectedHistoryIds()
            val current = storageUsage.previewAudioCleanup(preview.days, excluded)
            if (current != preview.report) {
                mutableState.update { it.copy(audioPreview = AudioCleanupPreview(preview.days, excluded, current)) }
                return@runAudioOperation
            }
            val report = storageUsage.cleanupAudio(preview.days, excluded)
            mutableState.update { it.copy(audioCleanupResult = report) }
            onAudioCleaned()
            refreshStorage()
        }
    }

    private fun runAudioOperation(operation: suspend () -> Unit) {
        val pendingAutoCleanup = autoCleanupJob
        mutableState.update { it.copy(checkingAudio = true, audioPreview = null, audioCleanupResult = null, notice = null) }
        viewModelScope.launch {
            try {
                pendingAutoCleanup?.join()
                operation()
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableState.update { it.copy(notice = GeneralDiagnosticsNotice.OPERATION_FAILED) }
            } finally {
                mutableState.update { it.copy(checkingAudio = false) }
            }
        }
    }

    fun clearTemporaryCaches() {
        if (mutableState.value.clearingCache) return
        mutableState.update { it.copy(clearingCache = true, notice = null) }
        viewModelScope.launch {
            try {
                onBeforeClearTempCaches?.invoke()
                val freed = storageUsage.clearTempCaches()
                onUpdateCacheCleared?.invoke()
                val summary = storageUsage.loadSummary()
                mutableState.update {
                    it.copy(
                        clearingCache = false,
                        storageSummary = summary,
                        lastFreedBytes = freed,
                        notice = GeneralDiagnosticsNotice.CACHE_CLEARED,
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableState.update {
                    it.copy(
                        clearingCache = false,
                        notice = GeneralDiagnosticsNotice.OPERATION_FAILED,
                    )
                }
            }
        }
    }

    fun exportLogs(destinationUri: String) {
        if (mutableState.value.exportingLogs) return
        mutableState.update { it.copy(exportingLogs = true, notice = null) }
        viewModelScope.launch {
            try {
                val report = buildDiagnosticReportText()
                val logs = appLogs.readRecentLogs()
                val content = LogRedactor.redact(
                    buildString {
                        appendLine(report)
                        appendLine()
                        appendLine("=== Application Logs ===")
                        append(if (logs.isBlank()) "(no logs recorded)" else logs)
                    },
                )
                fileTransfers.publishText(content, destinationUri)
                mutableState.update {
                    it.copy(
                        exportingLogs = false,
                        notice = GeneralDiagnosticsNotice.LOGS_EXPORTED,
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableState.update {
                    it.copy(
                        exportingLogs = false,
                        notice = GeneralDiagnosticsNotice.OPERATION_FAILED,
                    )
                }
            }
        }
    }

    fun loadRecentLogsPreview() {
        if (mutableState.value.loadingLogsPreview) return
        mutableState.update { it.copy(loadingLogsPreview = true) }
        viewModelScope.launch {
            try {
                val raw = appLogs.readRecentLogs(maxBytes = RECENT_LOG_PREVIEW_MAX_BYTES)
                val redacted = LogRedactor.redact(raw)
                val logBytes = appLogs.logSizeBytes()
                mutableState.update {
                    it.copy(
                        recentLogsPreview = redacted,
                        logSizeBytes = logBytes,
                        loadingLogsPreview = false,
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableState.update {
                    it.copy(
                        loadingLogsPreview = false,
                        notice = GeneralDiagnosticsNotice.OPERATION_FAILED,
                    )
                }
            }
        }
    }

    fun clearLogs() {
        viewModelScope.launch {
            try {
                appLogs.clearLogs()
                mutableState.update {
                    it.copy(
                        logSizeBytes = 0L,
                        recentLogsPreview = "",
                        notice = GeneralDiagnosticsNotice.LOGS_CLEARED,
                    )
                }
                refreshDiagnostics()
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableState.update { it.copy(notice = GeneralDiagnosticsNotice.OPERATION_FAILED) }
            }
        }
    }

    fun dismissNotice() {
        mutableState.update { it.copy(notice = null) }
    }

    fun buildDiagnosticReportText(): String {
        val diag = mutableState.value.diagnosticsSummary
        val storage = mutableState.value.storageSummary
        val settings = mutableState.value.settings
        return buildString {
            appendLine("=== Sona Android Diagnostics ===")
            build?.let { info ->
                appendLine(
                    "App: ${info.appName} v${info.displayVersion} (${info.channel.wireValue}, code ${info.versionCode})",
                )
                appendLine("Commit: ${info.commitSha}${if (info.isDirty) " (dirty)" else ""}")
                appendLine("Update Supported: ${info.isUpdateSupported}")
            }
            appendLine("GitHub Mirror: ${settings.githubMirror.wireValue}")
            appendLine("Hugging Face Mirror: ${settings.huggingfaceMirror.wireValue}")
            appendLine("Auto Check Updates: ${settings.autoCheckUpdates}")
            appendLine("Auto Download Updates: ${settings.autoDownloadUpdates}")
            appendLine("Metered Download Policy: ${settings.meteredDownloadPolicy.wireValue}")
            appendLine("Log Level: ${settings.logLevel.wireValue}")
            if (diag != null) {
                appendLine("Overall Status: ${diag.overallStatus}")
                appendLine("Device ABI: ${diag.deviceAbi} (${diag.deviceTier}, ${diag.cpuCores} cores)")
                appendLine("Mic Permission: ${diag.microphonePermissionGranted}")
                appendLine("Notification Permission: ${diag.notificationPermissionGranted}")
                appendLine("Live Model: ${diag.liveModelCheck.label} [${diag.liveModelCheck.detail}]")
                appendLine("Batch Model: ${diag.batchModelCheck.label} [${diag.batchModelCheck.detail}]")
                appendLine("Scanned At: ${diag.scannedAt}")
            }
            if (storage != null) {
                appendLine("App Storage Total: ${storage.totalAppBytes} bytes")
                appendLine("Recordings: ${storage.audioBytes} bytes | Models: ${storage.localModelsBytes} bytes | DB: ${storage.databaseBytes} bytes")
                appendLine("Update Cache: ${storage.updateCacheBytes} bytes | Temp Cache: ${storage.tempCacheBytes} bytes")
            }
        }.trimEnd()
    }

    companion object {
        val AUDIO_RETENTION_OPTIONS: List<Int?> = listOf(null, 0, 7, 30, 90, 180, 365)
        private const val RECENT_LOG_PREVIEW_MAX_BYTES = 64 * 1024

        fun factory(
            generalSettings: GeneralSettingsPort,
            storageUsage: StorageUsagePort,
            diagnostics: DiagnosticsPort,
            appLogs: AppLogPort,
            fileTransfers: FileTransferPort,
            permissionChecker: () -> Pair<Boolean, Boolean>,
            onBeforeClearTempCaches: (suspend () -> Unit)? = null,
            onUpdateCacheCleared: (() -> Unit)? = null,
            build: AppBuildInfo? = null,
            networkStatus: NetworkStatusPort? = null,
            protectedHistoryIds: suspend () -> Set<String>,
            onAudioCleaned: () -> Unit,
            localDayKeyProvider: () -> String = { LocalDate.now().toString() },
            deferInitialLoad: Boolean = false,
        ): ViewModelProvider.Factory = object : ViewModelProvider.Factory {
            @Suppress("UNCHECKED_CAST")
            override fun <T : ViewModel> create(modelClass: Class<T>): T {
                require(modelClass.isAssignableFrom(GeneralDiagnosticsViewModel::class.java))
                return GeneralDiagnosticsViewModel(
                    generalSettings = generalSettings,
                    storageUsage = storageUsage,
                    diagnostics = diagnostics,
                    appLogs = appLogs,
                    fileTransfers = fileTransfers,
                    permissionChecker = permissionChecker,
                    onBeforeClearTempCaches = onBeforeClearTempCaches,
                    onUpdateCacheCleared = onUpdateCacheCleared,
                    build = build,
                    networkStatus = networkStatus,
                    protectedHistoryIds = protectedHistoryIds,
                    onAudioCleaned = onAudioCleaned,
                    localDayKeyProvider = localDayKeyProvider,
                    deferInitialLoad = deferInitialLoad,
                ) as T
            }
        }
    }
}
