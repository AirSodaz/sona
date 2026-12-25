package com.sona.android.adapters.uniffi.settings

import com.sona.android.adapters.uniffi.config.DeviceConfigDto
import com.sona.android.adapters.uniffi.config.UniffiUnifiedConfigRepository
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MeteredDownloadPolicy
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

class UniffiGeneralSettingsAdapter(
    private val unifiedConfig: UniffiUnifiedConfigRepository,
    private val defaultLogLevel: AppLogLevel = AppLogLevel.INFO,
) : GeneralSettingsPort {
    override val settings: Flow<GeneralSettings> = unifiedConfig.deviceFlow
        .map(::toGeneralSettings)
        .distinctUntilChanged()

    override suspend fun load(): GeneralSettings = toGeneralSettings(unifiedConfig.currentDevice())

    override suspend fun setAutoCheckUpdates(enabled: Boolean) {
        unifiedConfig.patchDevice(
            buildJsonObject {
                put("general", buildJsonObject { put("autoCheckUpdates", enabled) })
            },
        )
    }

    override suspend fun setAutoDownloadUpdates(enabled: Boolean) {
        unifiedConfig.patchDevice(
            buildJsonObject {
                put("general", buildJsonObject { put("autoDownloadUpdates", enabled) })
            },
        )
    }

    override suspend fun setIgnoredUpdateVersionCode(versionCode: Int?) {
        unifiedConfig.updateDeviceAndroid { it.copy(ignoredUpdateVersionCode = versionCode) }
    }

    override suspend fun setGitHubMirror(strategy: GitHubMirrorStrategy) {
        unifiedConfig.patchDevice(
            buildJsonObject {
                put("network", buildJsonObject { put("githubMirror", strategy.wireValue) })
            },
        )
    }

    override suspend fun setGitHubCustomMirrorUrl(url: String?) {
        val trimmed = url?.trim()?.takeIf { it.isNotEmpty() }.orEmpty()
        unifiedConfig.patchDevice(
            buildJsonObject {
                put("network", buildJsonObject { put("githubCustomMirrorUrl", trimmed) })
            },
        )
    }

    override suspend fun setHuggingFaceMirror(strategy: HuggingFaceMirrorStrategy) {
        unifiedConfig.patchDevice(
            buildJsonObject {
                put("network", buildJsonObject { put("huggingfaceMirror", strategy.wireValue) })
            },
        )
    }

    override suspend fun setHuggingFaceCustomMirrorUrl(url: String?) {
        val trimmed = url?.trim()?.takeIf { it.isNotEmpty() }.orEmpty()
        unifiedConfig.patchDevice(
            buildJsonObject {
                put("network", buildJsonObject { put("huggingfaceCustomMirrorUrl", trimmed) })
            },
        )
    }

    override suspend fun setMeteredDownloadPolicy(policy: MeteredDownloadPolicy) {
        unifiedConfig.patchDevice(
            buildJsonObject {
                put("network", buildJsonObject { put("meteredDownloadPolicy", policy.wireValue) })
            },
        )
    }

    override suspend fun setLogLevel(level: AppLogLevel) {
        unifiedConfig.patchDevice(
            buildJsonObject {
                put("general", buildJsonObject { put("logLevel", level.wireValue) })
            },
        )
    }

    override suspend fun setHistoryAudioRetentionDays(days: Int?) {
        require(days == null || days >= 0) { "History audio retention days must be non-negative or null." }
        unifiedConfig.updateDeviceAndroid { it.copy(historyAudioRetentionDays = days) }
    }

    private fun toGeneralSettings(device: DeviceConfigDto): GeneralSettings = GeneralSettings(
        autoCheckUpdates = device.general.autoCheckUpdates,
        autoDownloadUpdates = device.general.autoDownloadUpdates,
        ignoredUpdateVersionCode = device.android.ignoredUpdateVersionCode,
        githubMirror = GitHubMirrorStrategy.fromWireValue(device.network.githubMirror),
        githubCustomMirrorUrl = device.network.githubCustomMirrorUrl.trim().takeIf { it.isNotEmpty() },
        huggingfaceMirror = HuggingFaceMirrorStrategy.fromWireValue(device.network.huggingfaceMirror),
        huggingfaceCustomMirrorUrl =
            device.network.huggingfaceCustomMirrorUrl.trim().takeIf { it.isNotEmpty() },
        meteredDownloadPolicy = MeteredDownloadPolicy.fromWireValue(device.network.meteredDownloadPolicy),
        logLevel = AppLogLevel.fromWireValue(device.general.logLevel, defaultLogLevel),
        historyAudioRetentionDays = device.android.historyAudioRetentionDays?.takeIf { it >= 0 },
    )
}
