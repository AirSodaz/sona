package com.sona.android.application.settings

import java.net.URI
import kotlinx.coroutines.flow.Flow

enum class DownloadMirror(val wireValue: String) {
    AUTO("auto"),
    DIRECT("direct"),
    GH_PROXY("ghproxy"),
    GH_NET("ghnet"),
    HF_MIRROR("hf-mirror"),
    ;

    fun toMirrorPreferences(): MirrorPreferences = MirrorPreferences.fromLegacyMirror(wireValue)

    companion object {
        fun fromWireValue(value: String?): DownloadMirror =
            entries.firstOrNull { it.wireValue == value?.trim()?.lowercase() } ?: AUTO
    }
}

enum class GitHubMirrorStrategy(val wireValue: String) {
    AUTO("auto"),
    DIRECT("direct"),
    GH_PROXY("ghproxy"),
    GH_NET("ghnet"),
    CUSTOM("custom"),
    ;

    companion object {
        fun fromWireValue(value: String?): GitHubMirrorStrategy =
            entries.firstOrNull { it.wireValue == value?.trim()?.lowercase() } ?: AUTO
    }
}

enum class HuggingFaceMirrorStrategy(val wireValue: String) {
    AUTO("auto"),
    DIRECT("direct"),
    HF_MIRROR("hf-mirror"),
    CUSTOM("custom"),
    ;

    companion object {
        fun fromWireValue(value: String?): HuggingFaceMirrorStrategy =
            entries.firstOrNull { it.wireValue == value?.trim()?.lowercase() } ?: AUTO
    }
}

data class MirrorPreferences(
    val githubMirror: GitHubMirrorStrategy = GitHubMirrorStrategy.AUTO,
    val githubCustomMirrorUrl: String? = null,
    val huggingfaceMirror: HuggingFaceMirrorStrategy = HuggingFaceMirrorStrategy.AUTO,
    val huggingfaceCustomMirrorUrl: String? = null,
) {
    companion object {
        fun fromLegacyMirror(wireValue: String?): MirrorPreferences =
            when (wireValue?.trim()?.lowercase()) {
                "direct" -> MirrorPreferences(
                    githubMirror = GitHubMirrorStrategy.DIRECT,
                    huggingfaceMirror = HuggingFaceMirrorStrategy.DIRECT,
                )
                "ghproxy" -> MirrorPreferences(
                    githubMirror = GitHubMirrorStrategy.GH_PROXY,
                    huggingfaceMirror = HuggingFaceMirrorStrategy.AUTO,
                )
                "ghnet" -> MirrorPreferences(
                    githubMirror = GitHubMirrorStrategy.GH_NET,
                    huggingfaceMirror = HuggingFaceMirrorStrategy.AUTO,
                )
                "hf-mirror" -> MirrorPreferences(
                    githubMirror = GitHubMirrorStrategy.AUTO,
                    huggingfaceMirror = HuggingFaceMirrorStrategy.HF_MIRROR,
                )
                else -> MirrorPreferences()
            }
    }
}

enum class MeteredDownloadPolicy(val wireValue: String) {
    ALLOW("allow"),
    ASK("ask"),
    BLOCK("block"),
    ;

    companion object {
        fun fromWireValue(value: String?): MeteredDownloadPolicy =
            entries.firstOrNull { it.wireValue == value?.trim()?.lowercase() } ?: ASK
    }
}

enum class AppLogLevel(val wireValue: String, val priority: Int) {
    TRACE("trace", 0),
    DEBUG("debug", 1),
    INFO("info", 2),
    WARN("warn", 3),
    ERROR("error", 4),
    ;

    fun allows(level: AppLogLevel): Boolean = level.priority >= this.priority

    companion object {
        fun fromWireValue(value: String?, fallback: AppLogLevel = INFO): AppLogLevel =
            entries.firstOrNull { it.wireValue == value?.trim()?.lowercase() } ?: fallback
    }
}

data class GeneralSettings(
    val autoCheckUpdates: Boolean = true,
    val autoDownloadUpdates: Boolean = true,
    val ignoredUpdateVersionCode: Int? = null,
    val githubMirror: GitHubMirrorStrategy = GitHubMirrorStrategy.AUTO,
    val githubCustomMirrorUrl: String? = null,
    val huggingfaceMirror: HuggingFaceMirrorStrategy = HuggingFaceMirrorStrategy.AUTO,
    val huggingfaceCustomMirrorUrl: String? = null,
    val meteredDownloadPolicy: MeteredDownloadPolicy = MeteredDownloadPolicy.ASK,
    val logLevel: AppLogLevel = AppLogLevel.INFO,
    val historyAudioRetentionDays: Int? = null,
) {
    val mirrorPreferences: MirrorPreferences
        get() = MirrorPreferences(
            githubMirror = githubMirror,
            githubCustomMirrorUrl = githubCustomMirrorUrl,
            huggingfaceMirror = huggingfaceMirror,
            huggingfaceCustomMirrorUrl = huggingfaceCustomMirrorUrl,
        )

    val wifiOnlyUpdates: Boolean
        get() = meteredDownloadPolicy == MeteredDownloadPolicy.BLOCK
}

interface GeneralSettingsPort {
    val settings: Flow<GeneralSettings>

    suspend fun load(): GeneralSettings
    suspend fun setAutoCheckUpdates(enabled: Boolean)
    suspend fun setAutoDownloadUpdates(enabled: Boolean)
    suspend fun setIgnoredUpdateVersionCode(versionCode: Int?)
    suspend fun setGitHubMirror(strategy: GitHubMirrorStrategy)
    suspend fun setGitHubCustomMirrorUrl(url: String?)
    suspend fun setHuggingFaceMirror(strategy: HuggingFaceMirrorStrategy)
    suspend fun setHuggingFaceCustomMirrorUrl(url: String?)
    suspend fun setMeteredDownloadPolicy(policy: MeteredDownloadPolicy)
    suspend fun setLogLevel(level: AppLogLevel)
    suspend fun setHistoryAudioRetentionDays(days: Int?)
}

object DownloadUrlResolver {
    private const val GHPROXY_PREFIX = "https://gh-proxy.org/"
    private const val GHNET_PREFIX = "https://ghproxy.net/"
    private const val HF_MIRROR_ORIGIN = "https://hf-mirror.com"
    private const val HUGGINGFACE_ORIGIN = "https://huggingface.co"

    fun candidatesForGitHubUrl(originalUrl: String, mirror: DownloadMirror): List<String> =
        candidatesForGitHubUrl(originalUrl, mirror.toMirrorPreferences())

    fun candidatesForGitHubUrl(originalUrl: String, preferences: MirrorPreferences): List<String> {
        require(originalUrl.startsWith("https://")) { "Download URL must use HTTPS." }
        return candidatesForUrl(originalUrl, preferences)
    }

    fun candidatesForUrl(originalUrl: String, preferences: MirrorPreferences): List<String> {
        if (isGitHubHost(originalUrl)) {
            val ghNet = "$GHNET_PREFIX$originalUrl"
            val ghProxy = "$GHPROXY_PREFIX$originalUrl"
            return when (preferences.githubMirror) {
                GitHubMirrorStrategy.DIRECT -> listOf(originalUrl)
                GitHubMirrorStrategy.AUTO -> listOf(originalUrl, ghProxy, ghNet)
                GitHubMirrorStrategy.GH_NET -> listOf(ghNet, originalUrl, ghProxy)
                GitHubMirrorStrategy.GH_PROXY -> listOf(ghProxy, originalUrl, ghNet)
                GitHubMirrorStrategy.CUSTOM -> buildList {
                    normalizeCustomGitHubMirrorPrefix(preferences.githubCustomMirrorUrl)
                        ?.let { add("$it$originalUrl") }
                    add(originalUrl)
                    add(ghProxy)
                    add(ghNet)
                }
            }.distinct()
        }

        if (isHuggingFaceHost(originalUrl)) {
            val hfMirror = rewriteHuggingFaceUrl(originalUrl, HF_MIRROR_ORIGIN)
            return when (preferences.huggingfaceMirror) {
                HuggingFaceMirrorStrategy.DIRECT -> listOf(originalUrl)
                HuggingFaceMirrorStrategy.AUTO -> listOfNotNull(originalUrl, hfMirror)
                HuggingFaceMirrorStrategy.HF_MIRROR -> listOfNotNull(hfMirror, originalUrl)
                HuggingFaceMirrorStrategy.CUSTOM -> buildList {
                    normalizeCustomHuggingFaceMirrorOrigin(preferences.huggingfaceCustomMirrorUrl)
                        ?.let { customOrigin ->
                            rewriteHuggingFaceUrl(originalUrl, customOrigin)?.let(::add)
                        }
                    add(originalUrl)
                    hfMirror?.let(::add)
                }
            }.distinct()
        }

        return listOf(originalUrl)
    }

    fun normalizeCustomGitHubMirrorPrefix(raw: String?): String? {
        val trimmed = hasValidHttpSchemeAndHost(raw, requireHttps = true) ?: return null
        return if (trimmed.endsWith('/') || trimmed.endsWith('=') || trimmed.endsWith('?')) {
            trimmed
        } else {
            "$trimmed/"
        }
    }

    fun normalizeCustomHuggingFaceMirrorOrigin(raw: String?): String? {
        val trimmed = hasValidHttpSchemeAndHost(raw, requireHttps = true) ?: return null
        return trimmed.trimEnd('/')
    }

    private fun hasValidHttpSchemeAndHost(
        raw: String?,
        requireHttps: Boolean = false,
    ): String? {
        val trimmed = raw?.trim().orEmpty()
        if (trimmed.isEmpty()) return null
        if (trimmed.any { it.isWhitespace() || it.isISOControl() }) return null
        val sepIdx = trimmed.indexOf("://")
        if (sepIdx <= 0) return null
        val lowerScheme = trimmed.substring(0, sepIdx).lowercase()
        val validScheme = if (requireHttps) lowerScheme == "https" else (lowerScheme == "http" || lowerScheme == "https")
        if (!validScheme) return null
        val rest = trimmed.substring(sepIdx + 3)
        val authority = rest.substringBefore('/').substringBefore('\\').substringBefore('?').substringBefore('#')
        val hostPort = authority.substringAfterLast('@')
        if (hostPort.isEmpty() || hostPort.startsWith(':')) return null
        return "$lowerScheme://$rest"
    }

    private fun rewriteHuggingFaceUrl(url: String, mirrorOrigin: String): String? {
        return runCatching {
            val uri = URI(url)
            val host = uri.host?.lowercase() ?: return null
            if (host != "huggingface.co" && !host.endsWith(".huggingface.co")) {
                return null
            }
            val rawPath = uri.rawPath.orEmpty()
            val query = uri.rawQuery?.let { "?$it" }.orEmpty()
            val fragment = uri.rawFragment?.let { "#$it" }.orEmpty()
            "${mirrorOrigin.trimEnd('/')}$rawPath$query$fragment"
        }.getOrNull()
    }

    private fun hostOf(url: String): String {
        val fromUri = runCatching { URI(url).host?.trimEnd('.')?.lowercase() }.getOrNull()
        if (!fromUri.isNullOrBlank()) return fromUri
        val afterScheme = if ("://" in url) url.substringAfter("://") else url
        val authority = afterScheme.substringBefore('/').substringBefore('\\').substringBefore('?').substringBefore('#')
        val hostPort = authority.substringAfterLast('@')
        val bareHost = if (hostPort.startsWith('[')) {
            hostPort.substringAfter('[').substringBefore(']')
        } else {
            hostPort.substringBefore(':')
        }
        return bareHost.trimEnd('.').lowercase()
    }

    private fun isGitHubHost(url: String): Boolean {
        val host = hostOf(url)
        return host == "github.com" ||
            host.endsWith(".github.com") ||
            host == "githubusercontent.com" ||
            host.endsWith(".githubusercontent.com")
    }

    private fun isHuggingFaceHost(url: String): Boolean {
        val host = hostOf(url)
        return host == "huggingface.co" || host.endsWith(".huggingface.co")
    }
}
