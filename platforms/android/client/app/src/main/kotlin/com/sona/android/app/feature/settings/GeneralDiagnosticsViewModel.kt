package com.sona.android.app.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.application.data.FileTransferPort
import com.sona.android.application.settings.AppBuildInfo
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.AppLogPort
import com.sona.android.application.settings.DiagnosticsPort
import com.sona.android.application.settings.DiagnosticsSummary
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.NetworkProxyConfig
import com.sona.android.application.settings.NetworkProxyTestPort
import com.sona.android.application.settings.NetworkStatusPort
import com.sona.android.application.settings.ProxyTestResult
import com.sona.android.application.settings.StorageUsagePort
import com.sona.android.application.settings.StorageUsageSummary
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

data class GeneralDiagnosticsUiState(
    val settings: GeneralSettings = GeneralSettings(),
    val storageSummary: StorageUsageSummary? = null,
    val diagnosticsSummary: DiagnosticsSummary? = null,
    val logSizeBytes: Long = 0L,
    val loadingStorage: Boolean = false,
    val loadingDiagnostics: Boolean = false,
    val clearingCache: Boolean = false,
    val exportingLogs: Boolean = false,
    val isMeteredNetwork: Boolean = false,
    val proxyTesting: Boolean = false,
    val proxyTestResult: ProxyTestResult? = null,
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
    private val networkProxyTest: NetworkProxyTestPort? = null,
) : ViewModel() {
    private val mutableState = MutableStateFlow(GeneralDiagnosticsUiState())
    val state: StateFlow<GeneralDiagnosticsUiState> = mutableState.asStateFlow()
    private var proxyTestJob: Job? = null

    init {
        viewModelScope.launch {
            generalSettings.settings.collect { settings ->
                mutableState.update { it.copy(settings = settings) }
            }
        }
        refresh()
    }

    fun refresh() {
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

    fun setNetworkProxy(proxy: NetworkProxyConfig) {
        proxyTestJob?.cancel()
        proxyTestJob = null
        mutableState.update { it.copy(proxyTesting = false, proxyTestResult = null) }
        viewModelScope.launch { generalSettings.setNetworkProxy(proxy) }
    }

    fun testNetworkProxy(proxy: NetworkProxyConfig = mutableState.value.settings.networkProxy) {
        val tester = networkProxyTest ?: return
        proxyTestJob?.cancel()
        mutableState.update { it.copy(proxyTesting = true, proxyTestResult = null) }
        proxyTestJob = viewModelScope.launch {
            val result = try {
                tester.testConnection(proxy, null)
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                ProxyTestResult(
                    ok = false,
                    latencyMs = 0L,
                    testedUrl = "https://github.com",
                    error = error.message ?: "Connection failed",
                )
            }
            mutableState.update { it.copy(proxyTesting = false, proxyTestResult = result) }
        }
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
                val content = buildString {
                    appendLine(report)
                    appendLine()
                    appendLine("=== Application Logs ===")
                    append(if (logs.isBlank()) "(no logs recorded)" else logs)
                }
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

    fun clearLogs() {
        viewModelScope.launch {
            try {
                appLogs.clearLogs()
                mutableState.update {
                    it.copy(
                        logSizeBytes = 0L,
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
            appendLine("Network Proxy: ${settings.networkProxy.mode.wireValue}")
            appendLine("GitHub Mirror: ${settings.githubMirror.wireValue}")
            appendLine("Hugging Face Mirror: ${settings.huggingfaceMirror.wireValue}")
            appendLine("Auto Check Updates: ${settings.autoCheckUpdates}")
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
            networkProxyTest: NetworkProxyTestPort? = null,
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
                    networkProxyTest = networkProxyTest,
                ) as T
            }
        }
    }
}
