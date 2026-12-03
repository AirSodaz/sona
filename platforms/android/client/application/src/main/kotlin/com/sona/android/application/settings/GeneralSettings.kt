package com.sona.android.application.settings

import java.net.Inet4Address
import java.net.Inet6Address
import java.net.InetAddress
import java.net.URI
import java.net.URLDecoder
import java.nio.charset.StandardCharsets
import kotlinx.coroutines.flow.Flow

const val LEGACY_DEFAULT_PROXY_BYPASS = "localhost,127.0.0.1,::1"
const val DEFAULT_PROXY_BYPASS =
    "localhost,127.0.0.1,::1,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16,169.254.0.0/16,*.local"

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
    GH_NET("ghnet"),
    GH_PROXY("ghproxy"),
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

enum class NetworkProxyMode(val wireValue: String) {
    SYSTEM("system"),
    DIRECT("direct"),
    CUSTOM("custom"),
    ;

    companion object {
        fun fromWireValue(value: String?): NetworkProxyMode =
            entries.firstOrNull { it.wireValue == value?.trim()?.lowercase() } ?: SYSTEM
    }
}

data class NetworkProxyConfig(
    val mode: NetworkProxyMode = NetworkProxyMode.SYSTEM,
    val url: String = "",
    val username: String? = null,
    val password: String? = null,
    val bypass: String = DEFAULT_PROXY_BYPASS,
) {
    fun normalizedForStorage(): NetworkProxyConfig {
        val trimmedUrl = url.trim()
        val parsed = trimmedUrl.takeIf { it.isNotEmpty() }?.let(DownloadUrlResolver::parseProxyUrl)
        val normalizedUrl = parsed?.normalizedUrl ?: trimmedUrl
        val normalizedUsername = username?.trim()?.takeIf { it.isNotEmpty() }
            ?: parsed?.username?.trim()?.takeIf { it.isNotEmpty() }
        val normalizedPassword = password?.takeIf { it.isNotEmpty() }
            ?: parsed?.password?.takeIf { it.isNotEmpty() }
        val normalizedBypass = bypass.trim().ifEmpty { DEFAULT_PROXY_BYPASS }
        return copy(
            url = normalizedUrl,
            username = normalizedUsername,
            password = normalizedPassword,
            bypass = normalizedBypass,
        )
    }
}

data class ParsedProxyUrl(
    val scheme: String,
    val host: String,
    val port: Int,
    val normalizedUrl: String,
    val username: String? = null,
    val password: String? = null,
)

data class ProxyTestResult(
    val ok: Boolean,
    val latencyMs: Long,
    val testedUrl: String,
    val error: String? = null,
)

fun interface NetworkProxyTestPort {
    suspend fun testConnection(proxy: NetworkProxyConfig, targetUrl: String?): ProxyTestResult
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
    val ignoredUpdateVersionCode: Int? = null,
    val githubMirror: GitHubMirrorStrategy = GitHubMirrorStrategy.AUTO,
    val githubCustomMirrorUrl: String? = null,
    val huggingfaceMirror: HuggingFaceMirrorStrategy = HuggingFaceMirrorStrategy.AUTO,
    val huggingfaceCustomMirrorUrl: String? = null,
    val networkProxy: NetworkProxyConfig = NetworkProxyConfig(),
    val meteredDownloadPolicy: MeteredDownloadPolicy = MeteredDownloadPolicy.ASK,
    val logLevel: AppLogLevel = AppLogLevel.INFO,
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
    suspend fun setIgnoredUpdateVersionCode(versionCode: Int?)
    suspend fun setGitHubMirror(strategy: GitHubMirrorStrategy)
    suspend fun setGitHubCustomMirrorUrl(url: String?)
    suspend fun setHuggingFaceMirror(strategy: HuggingFaceMirrorStrategy)
    suspend fun setHuggingFaceCustomMirrorUrl(url: String?)
    suspend fun setNetworkProxy(proxy: NetworkProxyConfig)
    suspend fun setMeteredDownloadPolicy(policy: MeteredDownloadPolicy)
    suspend fun setLogLevel(level: AppLogLevel)
}

object DownloadUrlResolver {
    private const val GHPROXY_PREFIX = "https://mirror.ghproxy.com/"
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
                GitHubMirrorStrategy.AUTO -> listOf(originalUrl, ghNet, ghProxy)
                GitHubMirrorStrategy.GH_NET -> listOf(ghNet, originalUrl, ghProxy)
                GitHubMirrorStrategy.GH_PROXY -> listOf(ghProxy, originalUrl, ghNet)
                GitHubMirrorStrategy.CUSTOM -> buildList {
                    normalizeCustomGitHubMirrorPrefix(preferences.githubCustomMirrorUrl)
                        ?.let { add("$it$originalUrl") }
                    add(originalUrl)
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
        val trimmed = hasValidHttpSchemeAndHost(raw) ?: return null
        return if (trimmed.endsWith('/') || trimmed.endsWith('=') || trimmed.endsWith('?')) {
            trimmed
        } else {
            "$trimmed/"
        }
    }

    fun normalizeCustomHuggingFaceMirrorOrigin(raw: String?): String? {
        val trimmed = hasValidHttpSchemeAndHost(raw) ?: return null
        return trimmed.trimEnd('/')
    }

    fun parseProxyUrl(raw: String): ParsedProxyUrl? {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) return null
        if (trimmed.any { it.isWhitespace() || it.isISOControl() }) return null
        val (scheme, rest) = if ("://" in trimmed) {
            val idx = trimmed.indexOf("://")
            if (idx <= 0) return null
            trimmed.substring(0, idx).lowercase() to trimmed.substring(idx + 3)
        } else {
            "http" to trimmed
        }
        if (scheme !in setOf("http", "https", "socks5", "socks5h", "socks4", "socks4a")) {
            return null
        }
        val authority = rest.substringBefore('/').substringBefore('\\').substringBefore('?').substringBefore('#')
        if (authority.isEmpty()) return null

        val atIdx = authority.lastIndexOf('@')
        val (rawUserInfo, hostPort) = if (atIdx >= 0) {
            authority.substring(0, atIdx) to authority.substring(atIdx + 1)
        } else {
            null to authority
        }
        if (hostPort.isEmpty()) return null

        val (host, portStr) = if (hostPort.startsWith('[')) {
            val closeIdx = hostPort.indexOf(']')
            if (closeIdx <= 1) return null
            val remainder = hostPort.substring(closeIdx + 1)
            if (!remainder.startsWith(':')) return null
            val candidateHost = hostPort.substring(1, closeIdx)
            if ('[' in candidateHost || ']' in candidateHost) return null
            (parseIpLiteralOrNull(candidateHost) as? Inet6Address) ?: return null
            candidateHost to remainder.substring(1)
        } else {
            val colonIdx = hostPort.indexOf(':')
            if (colonIdx <= 0) return null
            val candidateHost = hostPort.substring(0, colonIdx)
            val candidatePort = hostPort.substring(colonIdx + 1)
            // Reject unbracketed IPv6 or extra colons.
            if (':' in candidatePort || '[' in candidateHost || ']' in candidateHost) return null
            candidateHost to candidatePort
        }
        val port = portStr.toIntOrNull() ?: return null
        if (port !in 1..65535 || host.isBlank()) return null

        var username: String? = null
        var password: String? = null
        if (!rawUserInfo.isNullOrEmpty()) {
            val userColonIdx = rawUserInfo.indexOf(':')
            if (userColonIdx >= 0) {
                username = decodeUserInfoPart(rawUserInfo.substring(0, userColonIdx))
                    .takeIf { it.isNotEmpty() }
                password = decodeUserInfoPart(rawUserInfo.substring(userColonIdx + 1))
                    .takeIf { it.isNotEmpty() }
            } else {
                username = decodeUserInfoPart(rawUserInfo).takeIf { it.isNotEmpty() }
            }
        }

        val bracketHost = if (':' in host) "[$host]" else host
        return ParsedProxyUrl(
            scheme = scheme,
            host = host,
            port = port,
            normalizedUrl = "$scheme://$bracketHost:$port",
            username = username,
            password = password,
        )
    }

    private fun decodeUserInfoPart(raw: String): String =
        runCatching { URLDecoder.decode(raw.replace("+", "%2B"), StandardCharsets.UTF_8) }
            .getOrElse { raw }

    fun isValidProxyUrl(raw: String): Boolean = parseProxyUrl(raw) != null

    fun shouldBypassHost(host: String, bypass: String): Boolean {
        val normalizedHost = host
            .trim()
            .trimStart('[')
            .trimEnd(']')
            .trimEnd('.')
            .lowercase()
        if (normalizedHost.isEmpty()) return false
        if (normalizedHost == "localhost" || normalizedHost.endsWith(".localhost")) {
            return true
        }
        val hostAddr = parseIpLiteralOrNull(normalizedHost)
        if (hostAddr != null && hostAddr.isLoopbackAddress) {
            return true
        }
        val entries = bypass
            .split(',', ';', '\n', '\r', ' ', '\t', '\\')
            .map { it.trim().trimStart('[').trimEnd(']').lowercase() }
            .filter { it.isNotEmpty() }
        return entries.any { rule ->
            when {
                rule == "*" -> true
                rule == normalizedHost -> true
                rule.startsWith("*.") -> {
                    val domain = rule.removePrefix("*.").trimEnd('.')
                    normalizedHost == domain || normalizedHost.endsWith(".$domain")
                }
                rule.startsWith(".") -> {
                    val domain = rule.removePrefix(".").trimEnd('.')
                    normalizedHost == domain || normalizedHost.endsWith(".$domain")
                }
                rule.endsWith("*") -> {
                    val prefix = rule.removeSuffix("*")
                    normalizedHost.startsWith(prefix)
                }
                '/' in rule -> {
                    val slashIdx = rule.indexOf('/')
                    val netAddr = parseIpLiteralOrNull(rule.substring(0, slashIdx))
                    val prefixLen = rule.substring(slashIdx + 1).toIntOrNull()
                    hostAddr != null && netAddr != null && prefixLen != null &&
                        ipInCidr(hostAddr, netAddr, prefixLen)
                }
                else -> {
                    val cleanRule = rule.trimEnd('.')
                    normalizedHost == cleanRule ||
                        (parseIpLiteralOrNull(cleanRule) == null && normalizedHost.endsWith(".$cleanRule"))
                }
            }
        }
    }

    private fun parseIpLiteralOrNull(raw: String): InetAddress? {
        if (raw.isEmpty()) return null
        val looksLikeIp = raw.all { it in '0'..'9' || it == '.' } || ':' in raw
        if (!looksLikeIp) return null
        return runCatching { InetAddress.getByName(raw) }.getOrNull()
    }

    private fun ipInCidr(ip: InetAddress, net: InetAddress, prefixLen: Int): Boolean {
        val ipBytes = ip.address
        val netBytes = net.address
        if (ipBytes.size != netBytes.size) return false
        val maxBits = ipBytes.size * 8
        if (prefixLen !in 0..maxBits) return false
        val fullBytes = prefixLen / 8
        for (i in 0 until fullBytes) {
            if (ipBytes[i] != netBytes[i]) return false
        }
        val remBits = prefixLen % 8
        if (remBits > 0) {
            val mask = (0xFF shl (8 - remBits)) and 0xFF
            if ((ipBytes[fullBytes].toInt() and mask) != (netBytes[fullBytes].toInt() and mask)) {
                return false
            }
        }
        return true
    }

    private fun hasValidHttpSchemeAndHost(raw: String?): String? {
        val trimmed = raw?.trim().orEmpty()
        if (trimmed.isEmpty()) return null
        if (trimmed.any { it.isWhitespace() || it.isISOControl() }) return null
        val sepIdx = trimmed.indexOf("://")
        if (sepIdx <= 0) return null
        val lowerScheme = trimmed.substring(0, sepIdx).lowercase()
        if (lowerScheme != "http" && lowerScheme != "https") return null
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
