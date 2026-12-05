package com.sona.android.application.sync

import java.net.URI

enum class SyncPreset { CONTENT, STANDARD, FULL }
enum class SyncLifecycleState { DISABLED, LOCKED, IDLE, SYNCING, PAUSED, ERROR }
enum class SyncConflictResolution { KEEP_CURRENT, USE_CONFLICTING, KEEP_BOTH }
enum class SyncProtocolType { WEBDAV, S3 }

sealed interface SyncProviderConfig

data class WebDavSyncProvider(
    val serverUrl: String,
    val remoteRoot: String,
    val username: String,
    val password: String,
) : SyncProviderConfig

data class S3SyncProvider(
    val endpoint: String,
    val region: String,
    val bucket: String,
    val remoteRoot: String,
    val accessKeyId: String,
    val secretAccessKey: String,
    val forcePathStyle: Boolean = false,
) : SyncProviderConfig

data class SyncError(val code: String, val message: String, val retryable: Boolean)

enum class PairingSecretMode { PIN, MASTER_PASSWORD }

data class SyncCredentialScopes(
    val llmProviders: Boolean = true,
    val asrProviders: Boolean = true,
    val mediaServers: Boolean = false,
    val httpApiServer: Boolean = false,
) {
    companion object {
        fun fromPreset(preset: SyncPreset): SyncCredentialScopes = when (preset) {
            SyncPreset.CONTENT -> SyncCredentialScopes(
                llmProviders = false,
                asrProviders = false,
                mediaServers = false,
                httpApiServer = false,
            )
            SyncPreset.STANDARD -> SyncCredentialScopes(
                llmProviders = true,
                asrProviders = true,
                mediaServers = false,
                httpApiServer = false,
            )
            SyncPreset.FULL -> SyncCredentialScopes(
                llmProviders = true,
                asrProviders = true,
                mediaServers = true,
                httpApiServer = true,
            )
        }
    }
}

data class SyncScopeConfig(
    val projectsAndHistory: Boolean = true,
    val vocabularies: Boolean = true,
    val templatesAndPrompts: Boolean = true,
    val speakerProfiles: Boolean = true,
    val generalSettings: Boolean = true,
    val aiAndAsrConfigs: Boolean = true,
    val automationRules: Boolean = false,
    val mediaServers: Boolean = false,
    val credentials: SyncCredentialScopes = SyncCredentialScopes.fromPreset(SyncPreset.STANDARD),
) {
    fun matchedPreset(): SyncPreset? = when {
        this == fromPreset(SyncPreset.CONTENT) -> SyncPreset.CONTENT
        this == fromPreset(SyncPreset.STANDARD) -> SyncPreset.STANDARD
        this == fromPreset(SyncPreset.FULL) -> SyncPreset.FULL
        else -> null
    }

    companion object {
        fun fromPreset(preset: SyncPreset): SyncScopeConfig = when (preset) {
            SyncPreset.CONTENT -> SyncScopeConfig(
                projectsAndHistory = true,
                vocabularies = false,
                templatesAndPrompts = false,
                speakerProfiles = false,
                generalSettings = false,
                aiAndAsrConfigs = false,
                automationRules = false,
                mediaServers = false,
                credentials = SyncCredentialScopes.fromPreset(SyncPreset.CONTENT),
            )
            SyncPreset.STANDARD -> SyncScopeConfig(
                projectsAndHistory = true,
                vocabularies = true,
                templatesAndPrompts = true,
                speakerProfiles = true,
                generalSettings = true,
                aiAndAsrConfigs = true,
                automationRules = false,
                mediaServers = false,
                credentials = SyncCredentialScopes.fromPreset(SyncPreset.STANDARD),
            )
            SyncPreset.FULL -> SyncScopeConfig(
                projectsAndHistory = true,
                vocabularies = true,
                templatesAndPrompts = true,
                speakerProfiles = true,
                generalSettings = true,
                aiAndAsrConfigs = true,
                automationRules = true,
                mediaServers = true,
                credentials = SyncCredentialScopes.fromPreset(SyncPreset.FULL),
            )
        }

        fun privacyFirst(): SyncScopeConfig = fromPreset(SyncPreset.STANDARD).copy(
            credentials = SyncCredentialScopes.fromPreset(SyncPreset.CONTENT),
        )
    }
}

data class PairingBundle(
    val token: String,
    val pin: String?,
    val includesProviderSecret: Boolean,
    val includesVaultKey: Boolean,
    val vaultId: String,
    val providerId: String,
)

data class SyncStatus(
    val state: SyncLifecycleState,
    val providerId: String?,
    val vaultId: String?,
    val preset: SyncPreset?,
    val lastSuccessAtEpochMillis: Long?,
    val pendingOperationCount: Long,
    val conflictCount: Long,
    val nextRetryAtEpochMillis: Long?,
    val lastError: SyncError?,
    val scope: SyncScopeConfig? = null,
)

data class SyncCreateResult(
    val vaultId: String,
    val deviceId: String,
    val recoveryKey: String?,
    val status: SyncStatus,
)

data class DiscoveredVaultSummary(
    val vaultId: String,
    val preset: SyncPreset,
    val protocolVersion: Long = 3L,
    val needsUpgrade: Boolean = false,
)

data class SyncPairingInfo(
    val providerId: String,
    val vaultId: String,
    val serverUrl: String?,
    val remoteRoot: String?,
    val username: String?,
    val endpoint: String? = null,
    val region: String? = null,
    val bucket: String? = null,
    val accessKeyId: String? = null,
    val forcePathStyle: Boolean? = null,
)

sealed interface SyncPairingPayload {
    val v: Int
    val vaultId: String
    val remoteRoot: String

    data class WebDav(
        override val v: Int = 1,
        val serverUrl: String,
        override val remoteRoot: String,
        val username: String,
        override val vaultId: String,
        val providerPassword: String? = null,
    ) : SyncPairingPayload

    data class S3(
        override val v: Int = 2,
        val endpoint: String,
        val region: String,
        val bucket: String,
        override val remoteRoot: String,
        val accessKeyId: String,
        override val vaultId: String,
        val secretAccessKey: String? = null,
        val forcePathStyle: Boolean = false,
    ) : SyncPairingPayload
}

enum class WellKnownSyncProviderId {
    NUTSTORE,
    NEXTCLOUD,
    INFINICLOUD,
    SYNOLOGY,
    ALIST,
    CUSTOM,
}

data class SyncProviderPreset(
    val id: WellKnownSyncProviderId,
    val defaultName: String,
    val defaultServerUrl: String,
    val defaultRemoteRoot: String,
    val usernamePlaceholder: String,
    val helpText: String,
    val authDocUrl: String? = null,
)

val SYNC_PROVIDER_PRESETS: List<SyncProviderPreset> = listOf(
    SyncProviderPreset(
        id = WellKnownSyncProviderId.NUTSTORE,
        defaultName = "Nutstore",
        defaultServerUrl = "https://dav.jianguoyun.com/dav/",
        defaultRemoteRoot = "Sona",
        usernamePlaceholder = "account@example.com",
        helpText = "Generate an app password in Nutstore: Account Info -> Security -> Third-party apps.",
        authDocUrl = "https://help.jianguoyun.com/?p=2064",
    ),
    SyncProviderPreset(
        id = WellKnownSyncProviderId.NEXTCLOUD,
        defaultName = "Nextcloud / ownCloud",
        defaultServerUrl = "https://cloud.example.com/remote.php/dav/files/USERNAME/",
        defaultRemoteRoot = "Sona",
        usernamePlaceholder = "username",
        helpText = "Generate an app password in Nextcloud: Personal Settings -> Security -> Devices & sessions.",
        authDocUrl = "https://docs.nextcloud.com/server/latest/user_manual/en/session_management.html#device-passwords",
    ),
    SyncProviderPreset(
        id = WellKnownSyncProviderId.INFINICLOUD,
        defaultName = "InfiniCLOUD",
        defaultServerUrl = "https://teracloud.jp/dav/",
        defaultRemoteRoot = "Sona",
        usernamePlaceholder = "account-name",
        helpText = "Enable Apps Connection in InfiniCLOUD My Page to get an app password.",
        authDocUrl = "https://infinicloud.com/en/support.html",
    ),
    SyncProviderPreset(
        id = WellKnownSyncProviderId.SYNOLOGY,
        defaultName = "Synology NAS",
        defaultServerUrl = "https://nas.example.com:5006/home/",
        defaultRemoteRoot = "Sona",
        usernamePlaceholder = "dsm_username",
        helpText = "Ensure WebDAV Server is installed on DSM with HTTPS enabled (default port 5006).",
    ),
    SyncProviderPreset(
        id = WellKnownSyncProviderId.ALIST,
        defaultName = "Alist / OpenList",
        defaultServerUrl = "https://alist.example.com/dav/",
        defaultRemoteRoot = "Sona",
        usernamePlaceholder = "admin",
        helpText = "Verify WebDAV policy is enabled in Alist and connect with an authorized account.",
    ),
    SyncProviderPreset(
        id = WellKnownSyncProviderId.CUSTOM,
        defaultName = "Custom WebDAV",
        defaultServerUrl = "",
        defaultRemoteRoot = "Sona",
        usernamePlaceholder = "username",
        helpText = "Supports any RFC 4918 compliant WebDAV server (HTTPS or local/LAN HTTP).",
    ),
)

enum class WellKnownS3ProviderId {
    CLOUDFLARE_R2,
    AWS_S3,
    ALIYUN_OSS,
    TENCENT_COS,
    MINIO,
    S3_CUSTOM,
}

data class S3ProviderPreset(
    val id: WellKnownS3ProviderId,
    val defaultName: String,
    val defaultEndpoint: String,
    val defaultRegion: String,
    val defaultBucket: String,
    val defaultRemoteRoot: String,
    val defaultForcePathStyle: Boolean,
    val accessKeyPlaceholder: String,
    val helpText: String,
    val authDocUrl: String? = null,
)

val S3_PROVIDER_PRESETS: List<S3ProviderPreset> = listOf(
    S3ProviderPreset(
        id = WellKnownS3ProviderId.CLOUDFLARE_R2,
        defaultName = "Cloudflare R2",
        defaultEndpoint = "https://<account-id>.r2.cloudflarestorage.com",
        defaultRegion = "auto",
        defaultBucket = "sona-sync",
        defaultRemoteRoot = "sona",
        defaultForcePathStyle = false,
        accessKeyPlaceholder = "Cloudflare R2 Access Key ID",
        helpText = "In Cloudflare Dashboard -> R2 -> Manage R2 API Tokens, create a token with Object Read & Write permissions.",
        authDocUrl = "https://developers.cloudflare.com/r2/api/s3/tokens/",
    ),
    S3ProviderPreset(
        id = WellKnownS3ProviderId.AWS_S3,
        defaultName = "AWS S3",
        defaultEndpoint = "https://s3.us-east-1.amazonaws.com",
        defaultRegion = "us-east-1",
        defaultBucket = "sona-sync",
        defaultRemoteRoot = "sona",
        defaultForcePathStyle = false,
        accessKeyPlaceholder = "AKIA...",
        helpText = "Provide IAM Access Key with s3:GetObject, s3:PutObject, s3:DeleteObject, and s3:ListBucket permissions.",
        authDocUrl = "https://docs.aws.amazon.com/AmazonS3/latest/userguide/security-iam.html",
    ),
    S3ProviderPreset(
        id = WellKnownS3ProviderId.ALIYUN_OSS,
        defaultName = "Aliyun OSS / 阿里云",
        defaultEndpoint = "https://oss-cn-hangzhou.aliyuncs.com",
        defaultRegion = "oss-cn-hangzhou",
        defaultBucket = "sona-sync",
        defaultRemoteRoot = "sona",
        defaultForcePathStyle = false,
        accessKeyPlaceholder = "LTAI...",
        helpText = "Create AccessKey in Aliyun RAM console and ensure the user has AliyunOSSFullAccess or custom bucket permissions.",
    ),
    S3ProviderPreset(
        id = WellKnownS3ProviderId.TENCENT_COS,
        defaultName = "Tencent COS / 腾讯云",
        defaultEndpoint = "https://cos.ap-shanghai.myqcloud.com",
        defaultRegion = "ap-shanghai",
        defaultBucket = "sona-sync",
        defaultRemoteRoot = "sona",
        defaultForcePathStyle = false,
        accessKeyPlaceholder = "AKID...",
        helpText = "Obtain SecretId and SecretKey from Tencent Cloud CAM console with COS bucket read/write permissions.",
    ),
    S3ProviderPreset(
        id = WellKnownS3ProviderId.MINIO,
        defaultName = "MinIO",
        defaultEndpoint = "http://localhost:9000",
        defaultRegion = "us-east-1",
        defaultBucket = "sona-sync",
        defaultRemoteRoot = "sona",
        defaultForcePathStyle = true,
        accessKeyPlaceholder = "minioadmin",
        helpText = "Self-hosted MinIO instance. Path-style addressing is enabled by default for localhost and private IP addresses.",
    ),
    S3ProviderPreset(
        id = WellKnownS3ProviderId.S3_CUSTOM,
        defaultName = "Custom S3",
        defaultEndpoint = "https://s3.example.com",
        defaultRegion = "us-east-1",
        defaultBucket = "sona-sync",
        defaultRemoteRoot = "sona",
        defaultForcePathStyle = false,
        accessKeyPlaceholder = "Access Key ID",
        helpText = "Compatible with any S3 API provider (Backblaze B2, Wasabi, Supabase, Garage, etc.).",
    ),
)

private data class ParsedUrlComponents(
    val hostname: String,
    val port: String,
    val pathname: String,
)

private fun parseUrlComponents(input: String): ParsedUrlComponents {
    val trimmed = input.trim()
    if (trimmed.isEmpty()) return ParsedUrlComponents("", "", "")
    return try {
        val normalized = if ("://" in trimmed) trimmed else "https://$trimmed"
        val uri = URI(normalized)
        ParsedUrlComponents(
            hostname = (uri.host ?: "").lowercase(),
            port = if (uri.port > 0) uri.port.toString() else "",
            pathname = (uri.path ?: "").lowercase(),
        )
    } catch (_: Exception) {
        ParsedUrlComponents(trimmed.lowercase(), "", "")
    }
}

private fun matchesDomain(hostname: String, domain: String): Boolean =
    hostname == domain || hostname.endsWith(".$domain")

fun detectProviderPresetId(serverUrl: String): WellKnownSyncProviderId {
    val (hostname, port, pathname) = parseUrlComponents(serverUrl)
    return when {
        matchesDomain(hostname, "jianguoyun.com") -> WellKnownSyncProviderId.NUTSTORE
        matchesDomain(hostname, "teracloud.jp") || "infinicloud" in hostname -> WellKnownSyncProviderId.INFINICLOUD
        "remote.php/dav" in pathname || "nextcloud" in hostname || "owncloud" in hostname -> WellKnownSyncProviderId.NEXTCLOUD
        port == "5006" || "synology" in hostname -> WellKnownSyncProviderId.SYNOLOGY
        "/dav" in pathname && "alist" in hostname -> WellKnownSyncProviderId.ALIST
        else -> WellKnownSyncProviderId.CUSTOM
    }
}

fun detectS3ProviderPresetId(endpoint: String): WellKnownS3ProviderId {
    val (hostname, port, _) = parseUrlComponents(endpoint)
    return when {
        matchesDomain(hostname, "r2.cloudflarestorage.com") -> WellKnownS3ProviderId.CLOUDFLARE_R2
        matchesDomain(hostname, "amazonaws.com") -> WellKnownS3ProviderId.AWS_S3
        matchesDomain(hostname, "aliyuncs.com") -> WellKnownS3ProviderId.ALIYUN_OSS
        matchesDomain(hostname, "myqcloud.com") -> WellKnownS3ProviderId.TENCENT_COS
        port == "9000" || hostname == "minio" || "minio" in hostname -> WellKnownS3ProviderId.MINIO
        else -> WellKnownS3ProviderId.S3_CUSTOM
    }
}

enum class SyncUrlValidationError { INVALID_URL, UNSUPPORTED_SCHEME, HTTP_NOT_LOCAL }

data class SyncUrlValidationResult(
    val valid: Boolean,
    val error: SyncUrlValidationError? = null,
)

fun isLocalOrLanHost(host: String): Boolean {
    var hostname = host.trim().lowercase()
    if (hostname.isEmpty()) return false
    if (hostname.startsWith("[") && hostname.endsWith("]")) {
        hostname = hostname.substring(1, hostname.length - 1)
    }
    if ('%' in hostname) {
        hostname = hostname.substringBefore('%')
    }
    if (hostname.endsWith(".")) {
        hostname = hostname.dropLast(1)
    }
    if (hostname.isEmpty() || hostname.startsWith(".")) return false

    if (':' in hostname) {
        if (hostname == "::1" || hostname == "::") return true
        if (Regex("^[fF][cCdD][0-9a-fA-F]{2}:").containsMatchIn(hostname)) return true
        if (Regex("^[fF][eE][89aAbB][0-9a-fA-F]:").containsMatchIn(hostname)) return true
        if (hostname.startsWith("::ffff:")) {
            return isLocalOrLanHost(hostname.removePrefix("::ffff:"))
        }
        return false
    }

    val ipv4 = Regex("""^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$""").matchEntire(hostname)
    if (ipv4 != null) {
        val parts = ipv4.groupValues.drop(1).mapNotNull { it.toIntOrNull() }
        if (parts.size != 4 || parts.any { it > 255 }) return false
        val (a, b, c, d) = parts
        if (a == 127 || (a == 0 && b == 0 && c == 0 && d == 0) || (a == 255 && b == 255 && c == 255 && d == 255)) {
            return true
        }
        if (a == 10 || (a == 172 && b in 16..31) || (a == 192 && b == 168)) return true
        if (a == 169 && b == 254) return true
        if (a == 100 && b in 64..127) return true
        return false
    }

    return hostname == "localhost" ||
        hostname == "localhost.localdomain" ||
        hostname.endsWith(".localhost") ||
        hostname.endsWith(".local") ||
        hostname.endsWith(".localdomain") ||
        hostname.endsWith(".lan") ||
        hostname.endsWith(".home.arpa") ||
        hostname.endsWith(".internal") ||
        '.' !in hostname
}

fun validateSyncServerUrl(urlString: String): SyncUrlValidationResult {
    val trimmed = urlString.trim()
    if (trimmed.isEmpty()) return SyncUrlValidationResult(false, SyncUrlValidationError.INVALID_URL)
    val uri = try {
        URI(trimmed)
    } catch (_: Exception) {
        return SyncUrlValidationResult(false, SyncUrlValidationError.INVALID_URL)
    }
    val scheme = uri.scheme?.lowercase() ?: return SyncUrlValidationResult(false, SyncUrlValidationError.INVALID_URL)
    val host = uri.host?.takeIf { it.isNotBlank() } ?: return SyncUrlValidationResult(false, SyncUrlValidationError.INVALID_URL)
    return when (scheme) {
        "https" -> SyncUrlValidationResult(true)
        "http" -> if (isLocalOrLanHost(host)) {
            SyncUrlValidationResult(true)
        } else {
            SyncUrlValidationResult(false, SyncUrlValidationError.HTTP_NOT_LOCAL)
        }
        else -> SyncUrlValidationResult(false, SyncUrlValidationError.UNSUPPORTED_SCHEME)
    }
}

fun encodeSyncPairingToken(
    serverUrl: String,
    remoteRoot: String,
    username: String,
    vaultId: String,
    providerPassword: String? = null,
): String {
    val escapedServer = escapeJson(serverUrl.trim())
    val escapedRoot = escapeJson(remoteRoot.trim())
    val escapedUser = escapeJson(username.trim())
    val escapedVault = escapeJson(vaultId.trim())
    val passwordField = if (!providerPassword.isNullOrEmpty()) {
        ""","providerPassword":"${escapeJson(providerPassword)}""""
    } else ""
    val json = """{"v":1,"providerId":"webdav","serverUrl":"$escapedServer","remoteRoot":"$escapedRoot","username":"$escapedUser","vaultId":"$escapedVault"$passwordField}"""
    return encodeTokenJson(json, "v1")
}

fun encodeS3SyncPairingToken(
    endpoint: String,
    region: String,
    bucket: String,
    remoteRoot: String,
    accessKeyId: String,
    vaultId: String,
    secretAccessKey: String? = null,
    forcePathStyle: Boolean = false,
): String {
    val secretField = if (!secretAccessKey.isNullOrEmpty()) {
        ""","secretAccessKey":"${escapeJson(secretAccessKey)}""""
    } else ""
    val json = """{"v":2,"providerId":"s3","endpoint":"${escapeJson(endpoint.trim())}","region":"${escapeJson(region.trim())}","bucket":"${escapeJson(bucket.trim())}","remoteRoot":"${escapeJson(remoteRoot.trim())}","accessKeyId":"${escapeJson(accessKeyId.trim())}","vaultId":"${escapeJson(vaultId.trim())}","forcePathStyle":$forcePathStyle$secretField}"""
    return encodeTokenJson(json, "v2")
}

private fun encodeTokenJson(json: String, protocolVersion: String): String {
    val base64 = java.util.Base64.getEncoder().encodeToString(json.toByteArray(Charsets.UTF_8))
    val encodedData = java.net.URLEncoder.encode(base64, "UTF-8")
    return "sonasync://$protocolVersion?data=$encodedData"
}

fun isEncryptedPairingToken(token: String): Boolean =
    token.trim().startsWith("sonasync://v3", ignoreCase = true)

fun decodeSyncPairingToken(token: String): SyncPairingPayload? {
    val trimmed = token.trim()
    val base64 = if (trimmed.startsWith("sonasync://", ignoreCase = true)) {
        val queryStart = trimmed.indexOf('?')
        if (queryStart == -1) return null
        val query = trimmed.substring(queryStart + 1)
        val params = query.split('&')
        val dataParam = params.firstOrNull { it.startsWith("data=") } ?: return null
        val rawData = dataParam.substring(5)
        try {
            java.net.URLDecoder.decode(rawData, "UTF-8")
        } catch (_: Exception) {
            rawData
        }
    } else {
        trimmed
    }
    val json = try {
        val bytes = java.util.Base64.getDecoder().decode(base64)
        String(bytes, Charsets.UTF_8)
    } catch (_: Exception) {
        return null
    }

    val providerId = extractJsonString(json, "providerId")
    if (providerId == "s3") {
        val endpoint = extractJsonString(json, "endpoint") ?: return null
        val bucket = extractJsonString(json, "bucket") ?: return null
        val accessKeyId = extractJsonString(json, "accessKeyId") ?: return null
        val vaultId = extractJsonString(json, "vaultId") ?: return null
        val region = extractJsonString(json, "region") ?: "us-east-1"
        val remoteRoot = extractJsonString(json, "remoteRoot") ?: "sona"
        val secretAccessKey = extractJsonString(json, "secretAccessKey")?.takeIf { it.isNotEmpty() }
        val forcePathStyle = extractJsonBoolean(json, "forcePathStyle") ?: false
        return SyncPairingPayload.S3(
            v = 2,
            endpoint = endpoint,
            region = region,
            bucket = bucket,
            remoteRoot = remoteRoot,
            accessKeyId = accessKeyId,
            vaultId = vaultId,
            secretAccessKey = secretAccessKey,
            forcePathStyle = forcePathStyle,
        )
    }

    val v = extractJsonInt(json, "v") ?: 1
    if (v != 1 && v != 2) return null
    val serverUrl = extractJsonString(json, "serverUrl") ?: return null
    val remoteRoot = extractJsonString(json, "remoteRoot") ?: return null
    val username = extractJsonString(json, "username") ?: return null
    val vaultId = extractJsonString(json, "vaultId") ?: return null
    val providerPassword = extractJsonString(json, "providerPassword")?.takeIf { it.isNotEmpty() }

    return SyncPairingPayload.WebDav(
        v = v,
        serverUrl = serverUrl,
        remoteRoot = remoteRoot,
        username = username,
        vaultId = vaultId,
        providerPassword = providerPassword,
    )
}

private fun escapeJson(value: String): String {
    val sb = StringBuilder(value.length)
    for (ch in value) {
        when (ch) {
            '\\' -> sb.append("\\\\")
            '"' -> sb.append("\\\"")
            '\b' -> sb.append("\\b")
            '\u000C' -> sb.append("\\f")
            '\n' -> sb.append("\\n")
            '\r' -> sb.append("\\r")
            '\t' -> sb.append("\\t")
            else -> if (ch.code < 0x20) {
                sb.append(String.format("\\u%04x", ch.code))
            } else {
                sb.append(ch)
            }
        }
    }
    return sb.toString()
}

private fun extractJsonString(json: String, key: String): String? {
    val pattern = Regex(""""$key"\s*:\s*"((?:[^"\\]|\\.)*)"""")
    val match = pattern.find(json) ?: return null
    val raw = match.groupValues[1]
    val sb = StringBuilder(raw.length)
    var i = 0
    while (i < raw.length) {
        val ch = raw[i]
        if (ch == '\\' && i + 1 < raw.length) {
            i++
            when (val esc = raw[i]) {
                '"' -> sb.append('"')
                '\\' -> sb.append('\\')
                '/' -> sb.append('/')
                'b' -> sb.append('\b')
                'f' -> sb.append('\u000C')
                'n' -> sb.append('\n')
                'r' -> sb.append('\r')
                't' -> sb.append('\t')
                'u' -> {
                    if (i + 4 < raw.length) {
                        val hex = raw.substring(i + 1, i + 5)
                        hex.toIntOrNull(16)?.let { sb.append(it.toChar()) }
                        i += 4
                    }
                }
                else -> sb.append(esc)
            }
        } else {
            sb.append(ch)
        }
        i++
    }
    return sb.toString()
}

private fun extractJsonInt(json: String, key: String): Int? {
    val pattern = Regex(""""$key"\s*:\s*(-?\d+)""")
    val match = pattern.find(json) ?: return null
    return match.groupValues[1].toIntOrNull()
}

private fun extractJsonBoolean(json: String, key: String): Boolean? {
    val pattern = Regex(""""$key"\s*:\s*(true|false)""")
    val match = pattern.find(json) ?: return null
    return match.groupValues[1].toBooleanStrictOrNull()
}

data class SyncJoinPreview(
    val localOperationCount: Long,
    val remoteOperationCount: Long,
    val projectedConflictCount: Long,
)

data class SyncRunResult(
    val pulledSegmentCount: Long,
    val pushedSegmentCount: Long,
    val appliedOperationCount: Long,
    val publishedOperationCount: Long,
    val conflictCount: Long,
)

data class SyncConflict(
    val id: String,
    val kind: String,
    val entityKind: String,
    val entityId: String,
    val field: String?,
    val createdAtEpochMillis: Long,
    val entityTitle: String? = null,
)

data class SyncOperation(
    val id: String,
    val sourceDeviceId: String,
    val sourceSequence: Long,
    val entityKind: String,
    val entityId: String,
    val kind: String,
    val field: String? = null,
    val valueJson: String? = null,
    val versionTimestampEpochMillis: Long? = null,
)

data class SyncConflictDetail(
    val summary: SyncConflict,
    val current: SyncOperation,
    val conflicting: SyncOperation,
    val currentDeviceName: String? = null,
    val conflictingDeviceName: String? = null,
)

enum class SyncDevicePlatform {
    DESKTOP_WINDOWS,
    DESKTOP_MACOS,
    DESKTOP_LINUX,
    ANDROID,
    CLI,
    UNKNOWN,
}

data class SyncDeviceRecord(
    val deviceId: String,
    val displayName: String,
    val platform: SyncDevicePlatform,
    val lastSyncedAtEpochMillis: Long?,
    val appVersion: String?,
    val isCurrentDevice: Boolean,
    val revokedAtEpochMillis: Long?,
)

enum class SyncActivityTrigger {
    MANUAL,
    AUTO,
    LOCAL_CHANGE,
    FOREGROUND,
    INITIAL_JOIN,
}

enum class SyncActivityOutcome {
    SUCCESS,
    PARTIAL,
    ERROR,
}

data class SyncActivityEntry(
    val id: String,
    val timestampEpochMillis: Long,
    val trigger: SyncActivityTrigger,
    val outcome: SyncActivityOutcome,
    val pulledCount: Long,
    val pushedCount: Long,
    val appliedCount: Long,
    val publishedCount: Long,
    val conflictCount: Long,
    val durationMillis: Long,
    val errorCode: String?,
    val errorMessage: String?,
)

data class SyncPolicy(
    val autoSyncEnabled: Boolean = true,
    val periodicIntervalHours: Long = 6L,
    val wifiOnly: Boolean = false,
)

interface SyncPolicyPort {
    val policy: kotlinx.coroutines.flow.Flow<SyncPolicy>
    suspend fun load(): SyncPolicy
    suspend fun update(policy: SyncPolicy)
}

interface SyncPort {
    suspend fun testProvider(provider: SyncProviderConfig): String
    suspend fun status(): SyncStatus
    suspend fun discoverVaults(provider: SyncProviderConfig): List<DiscoveredVaultSummary>
    suspend fun getPairingInfo(): SyncPairingInfo?
    suspend fun createVault(
        provider: SyncProviderConfig,
        preset: SyncPreset,
        masterPassword: String,
        vaultId: String? = null,
        createRecoveryKey: Boolean = true,
    ): SyncCreateResult
    suspend fun createVault(
        provider: SyncProviderConfig,
        preset: SyncPreset,
        scope: SyncScopeConfig?,
        masterPassword: String,
        vaultId: String? = null,
        createRecoveryKey: Boolean = true,
    ): SyncCreateResult = createVault(provider, preset, masterPassword, vaultId, createRecoveryKey)
    suspend fun previewJoin(provider: SyncProviderConfig, vaultId: String, masterPassword: String): SyncJoinPreview
    suspend fun join(provider: SyncProviderConfig, vaultId: String, masterPassword: String): SyncRunResult
    suspend fun join(
        provider: SyncProviderConfig,
        vaultId: String,
        masterPassword: String,
        scope: SyncScopeConfig?,
    ): SyncRunResult = join(provider, vaultId, masterPassword)
    suspend fun hasSavedProviderCredential(): Boolean = false
    suspend fun unlock(providerPassword: String, masterPassword: String): SyncStatus
    suspend fun unlockWithRecovery(providerPassword: String, recoveryKey: String): SyncStatus
    suspend fun lock()
    suspend fun setPaused(paused: Boolean): SyncStatus
    suspend fun disconnect(): SyncStatus
    suspend fun runNow(): SyncRunResult
    suspend fun runWithTrigger(trigger: SyncActivityTrigger): SyncRunResult = runNow()
    suspend fun updateProviderConfig(provider: SyncProviderConfig): SyncPairingInfo =
        throw UnsupportedOperationException("Updating provider configuration is unavailable.")
    suspend fun changePreset(preset: SyncPreset, confirmShrink: Boolean): SyncStatus
    suspend fun updateScope(scope: SyncScopeConfig): SyncStatus =
        changePreset(scope.matchedPreset() ?: SyncPreset.STANDARD, confirmShrink = true)
    suspend fun upgradeRemoteVault(
        provider: SyncProviderConfig,
        vaultId: String,
        masterPassword: String,
        scope: SyncScopeConfig? = null,
    ): SyncPreset = throw UnsupportedOperationException("Vault protocol upgrade is unavailable.")
    suspend fun createPairingBundle(
        mode: PairingSecretMode,
        includeProviderSecret: Boolean,
        masterPassword: String? = null,
    ): PairingBundle = throw UnsupportedOperationException("Encrypted pairing bundle is unavailable.")
    suspend fun joinWithPairingToken(
        token: String,
        secret: String,
        providerPassword: String? = null,
        scope: SyncScopeConfig? = null,
    ): SyncRunResult = throw UnsupportedOperationException("Encrypted pairing join is unavailable.")
    suspend fun changeMasterPassword(currentPassword: String, nextPassword: String)
    suspend fun generateRecoveryKey(): String
    suspend fun listConflicts(): List<SyncConflict>
    suspend fun conflictDetail(conflictId: String): SyncConflictDetail?
    suspend fun resolveConflict(conflictId: String, resolution: SyncConflictResolution)
    suspend fun listDevices(): List<SyncDeviceRecord> = emptyList()
    suspend fun renameCurrentDevice(displayName: String): SyncDeviceRecord =
        throw UnsupportedOperationException("Renaming current device is unavailable.")
    suspend fun removeDevice(deviceId: String) = Unit
    suspend fun listActivityLogs(limit: Int = 50): List<SyncActivityEntry> = emptyList()
}

interface SyncSchedulerPort {
    fun schedulePeriodic()
    fun schedulePeriodic(policy: SyncPolicy) = schedulePeriodic()
    fun scheduleAfterLocalChange()
    fun scheduleAfterLocalChange(policy: SyncPolicy) = scheduleAfterLocalChange()
    fun scheduleImmediate()
    fun scheduleImmediate(policy: SyncPolicy) = scheduleImmediate()
    fun cancelAll()
}

data class AppCredentialRecord(
    val entityId: String,
    val category: String,
    val targetId: String,
    val fields: Map<String, String>,
    val updatedAtMs: Long,
)

interface AppCredentialBridgePort {
    suspend fun listLocalCredentials(): List<AppCredentialRecord>
    suspend fun upsertLocalCredential(record: AppCredentialRecord): Boolean
    suspend fun deleteLocalCredential(entityId: String)
}
