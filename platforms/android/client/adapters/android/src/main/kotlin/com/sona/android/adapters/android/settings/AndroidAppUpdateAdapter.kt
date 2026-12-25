package com.sona.android.adapters.android.settings

import android.content.Context
import com.sona.android.application.settings.AppApkAsset
import com.sona.android.application.settings.AppReleaseInfo
import com.sona.android.application.settings.AppUpdateChannel
import com.sona.android.application.settings.AppUpdateDownloadPort
import com.sona.android.application.settings.AppUpdateDownloadProgress
import com.sona.android.application.settings.AppUpdateDownloadStage
import com.sona.android.application.settings.AppUpdateErrorCategory
import com.sona.android.application.settings.AppUpdateException
import com.sona.android.application.settings.AppUpdatePort
import com.sona.android.application.settings.DownloadUrlResolver
import com.sona.android.application.settings.MAXIMUM_ANDROID_VERSION_CODE
import com.sona.android.application.settings.MirrorPreferences
import com.sona.android.application.settings.StagedAppUpdate
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import kotlin.coroutines.coroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

class AndroidAppUpdateAdapter internal constructor(
    private val updatesDir: File,
    private val connectionFactory: (URL) -> HttpURLConnection,
    private val ioDispatcher: CoroutineDispatcher,
) : AppUpdatePort, AppUpdateDownloadPort {
    constructor(context: Context) : this(
        updatesDir = File(context.applicationContext.cacheDir, "updates"),
        connectionFactory = { url -> url.openConnection() as HttpURLConnection },
        ioDispatcher = Dispatchers.IO,
    )

    private val updatesMutex = Mutex()
    private val activeDownloadFiles = mutableSetOf<String>()

    override suspend fun latestRelease(
        channel: AppUpdateChannel,
        mirror: MirrorPreferences,
    ): AppReleaseInfo = withContext(ioDispatcher) {
        val endpoint = endpointFor(channel)
        val candidates = DownloadUrlResolver.candidatesForGitHubUrl(endpoint.manifestUrl, mirror)
        var lastError: Throwable? = null
        for (candidateUrl in candidates) {
            coroutineContext.ensureActive()
            try {
                val payload = fetchManifestUtf8(candidateUrl)
                return@withContext parseUpdateManifest(
                    payload = payload,
                    expectedChannel = channel,
                    releasePageUrl = endpoint.releasePageUrl,
                )
            } catch (error: Throwable) {
                if (error is kotlinx.coroutines.CancellationException) throw error
                lastError = error
            }
        }
        throw (lastError ?: IOException("Failed to fetch update manifest"))
    }

    private suspend fun fetchManifestUtf8(manifestUrl: String): String {
        return withConnectionFollowingRedirects(
            initialUrl = URL(manifestUrl),
            configure = { connection ->
                connection.requestMethod = "GET"
                connection.connectTimeout = CONNECT_TIMEOUT_MILLIS
                connection.readTimeout = READ_TIMEOUT_MILLIS
                connection.useCaches = false
                connection.setRequestProperty("Accept", "application/json")
                connection.setRequestProperty("User-Agent", "Sona-Android-Update")
            },
            consume = { connection, responseCode ->
                if (responseCode !in 200..299) {
                    throw IOException("Unexpected update response ($responseCode)")
                }
                connection.inputStream.use(::readLimitedUtf8)
            },
        )
    }

    override suspend fun downloadApk(
        release: AppReleaseInfo,
        asset: AppApkAsset,
        mirror: MirrorPreferences,
        onProgress: (AppUpdateDownloadProgress) -> Unit,
    ): String = withContext(ioDispatcher) {
        val path = downloadApk(
            asset = asset,
            versionCode = release.versionCode,
            mirror = mirror,
            onProgress = onProgress,
        )
        updatesMutex.withLock {
            val apkName = File(path).name
            runCatching {
                writeStagedMetadataLocked(
                    StagedMetadataRecord(
                        release = release,
                        asset = asset,
                        apkFileName = apkName,
                        lastApplyError = null,
                    ),
                )
            }
            pruneSupersededApksLocked(keepFileName = apkName)
        }
        path
    }

    override suspend fun downloadApk(
        asset: AppApkAsset,
        versionCode: Int,
        mirror: MirrorPreferences,
        onProgress: (AppUpdateDownloadProgress) -> Unit,
    ): String = withContext(ioDispatcher) {
        updatesDir.mkdirs()
        val finalFile = apkFile(versionCode, asset.abi)
        val partFile = File(updatesDir, "${finalFile.name}.part")
        updatesMutex.withLock {
            activeDownloadFiles.add(finalFile.name)
            activeDownloadFiles.add(partFile.name)
        }
        try {
            if (finalFile.isFile && verifyFileSha256(finalFile, asset.sha256)) {
                onProgress(
                    AppUpdateDownloadProgress(
                        downloadedBytes = finalFile.length(),
                        totalBytes = asset.sizeBytes,
                        stage = AppUpdateDownloadStage.READY,
                    ),
                )
                return@withContext finalFile.absolutePath
            }
            if (finalFile.exists()) {
                finalFile.delete()
            }

            val candidates = DownloadUrlResolver.candidatesForGitHubUrl(asset.url, mirror)
            var lastError: Throwable? = null
            candidates.forEachIndexed { candidateIndex, candidateUrl ->
                coroutineContext.ensureActive()
                if (candidateIndex > 0 && partFile.exists()) {
                    partFile.delete()
                }
                try {
                    downloadSingleCandidate(
                        candidateUrl = candidateUrl,
                        asset = asset,
                        partFile = partFile,
                        finalFile = finalFile,
                        onProgress = onProgress,
                    )
                    return@withContext finalFile.absolutePath
                } catch (error: AppUpdateException) {
                    if (error.category == AppUpdateErrorCategory.VERIFICATION_FAILED) {
                        partFile.delete()
                    }
                    lastError = error
                } catch (error: Throwable) {
                    if (error is kotlinx.coroutines.CancellationException) throw error
                    lastError = error
                }
            }

            val exception = lastError
            if (exception is AppUpdateException) throw exception
            throw AppUpdateException(
                AppUpdateErrorCategory.NETWORK,
                exception?.message ?: "Failed to download update package",
                exception,
            )
        } finally {
            withContext(NonCancellable) {
                updatesMutex.withLock {
                    activeDownloadFiles.remove(finalFile.name)
                    activeDownloadFiles.remove(partFile.name)
                }
            }
        }
    }

    private suspend fun downloadSingleCandidate(
        candidateUrl: String,
        asset: AppApkAsset,
        partFile: File,
        finalFile: File,
        onProgress: (AppUpdateDownloadProgress) -> Unit,
    ) {
        val activeContext = coroutineContext
        var downloadedResult = 0L
        var restartedAfter416 = false
        while (true) {
            val existingBytes = if (partFile.isFile) partFile.length() else 0L
            val shouldResume = existingBytes in 1L until asset.sizeBytes
            var retryFromStart = false
            downloadedResult = withConnectionFollowingRedirects(
                initialUrl = URL(candidateUrl),
                configure = { connection ->
                    connection.requestMethod = "GET"
                    connection.connectTimeout = CONNECT_TIMEOUT_MILLIS
                    connection.readTimeout = DOWNLOAD_READ_TIMEOUT_MILLIS
                    connection.useCaches = false
                    connection.setRequestProperty("User-Agent", "Sona-Android-Update")
                    if (shouldResume) {
                        connection.setRequestProperty("Range", "bytes=$existingBytes-")
                    }
                },
                consume = { connection, responseCode ->
                    if (responseCode == HTTP_RANGE_NOT_SATISFIABLE) {
                        partFile.delete()
                        if (shouldResume && !restartedAfter416) {
                            retryFromStart = true
                            return@withConnectionFollowingRedirects 0L
                        }
                        throw IOException("Range not satisfiable; restarting download")
                    }
                    if (responseCode !in 200..299) {
                        throw IOException("Unexpected APK download status ($responseCode)")
                    }

                    val append = shouldResume && responseCode == HttpURLConnection.HTTP_PARTIAL
                    if (append) {
                        val rangeStart = parseContentRangeStart(connection.getHeaderField("Content-Range"))
                        if (rangeStart != existingBytes) {
                            partFile.delete()
                            if (!restartedAfter416) {
                                retryFromStart = true
                                return@withConnectionFollowingRedirects 0L
                            }
                            throw IOException("Unexpected Content-Range header for resumed APK download")
                        }
                    } else if (responseCode == HttpURLConnection.HTTP_PARTIAL) {
                        val rangeStart = parseContentRangeStart(connection.getHeaderField("Content-Range"))
                        if (rangeStart != null && rangeStart != 0L) {
                            throw IOException("Unexpected partial APK response offset ($rangeStart)")
                        }
                    }
                    val startingBytes = if (append) existingBytes else 0L
                    val contentLength = connection.contentLengthLongCompat()
                    val expectedTotal = when {
                        append && contentLength > 0L -> startingBytes + contentLength
                        !append && contentLength > 0L -> contentLength
                        else -> asset.sizeBytes
                    }

                    var downloaded = startingBytes
                    var lastReportMs = 0L
                    var speedWindowStartMs = System.currentTimeMillis()
                    var speedWindowStartBytes = startingBytes
                    var currentSpeedBytesPerSec: Long? = null

                    onProgress(
                        AppUpdateDownloadProgress(
                            downloadedBytes = downloaded,
                            totalBytes = expectedTotal,
                            stage = AppUpdateDownloadStage.DOWNLOADING,
                        ),
                    )

                    connection.inputStream.use { input ->
                        FileOutputStream(partFile, append).use { output ->
                            val buffer = ByteArray(DOWNLOAD_BUFFER_BYTES)
                            while (true) {
                                activeContext.ensureActive()
                                val read = input.read(buffer)
                                if (read < 0) break
                                downloaded += read
                                if (downloaded > asset.sizeBytes) {
                                    throw AppUpdateException(
                                        AppUpdateErrorCategory.VERIFICATION_FAILED,
                                        "Downloaded APK exceeded expected size",
                                    )
                                }
                                output.write(buffer, 0, read)
                                val now = System.currentTimeMillis()
                                val elapsedMs = now - speedWindowStartMs
                                if (elapsedMs >= SPEED_WINDOW_MIN_MS) {
                                    val deltaBytes = (downloaded - speedWindowStartBytes).coerceAtLeast(0L)
                                    currentSpeedBytesPerSec = (deltaBytes * 1_000L) / elapsedMs
                                    if (elapsedMs >= SPEED_WINDOW_RESET_MS) {
                                        speedWindowStartMs = now
                                        speedWindowStartBytes = downloaded
                                    }
                                }
                                if (now - lastReportMs >= PROGRESS_TIME_STEP_MS) {
                                    lastReportMs = now
                                    onProgress(
                                        AppUpdateDownloadProgress(
                                            downloadedBytes = downloaded,
                                            totalBytes = expectedTotal,
                                            stage = AppUpdateDownloadStage.DOWNLOADING,
                                            speedBytesPerSec = currentSpeedBytesPerSec,
                                        ),
                                    )
                                }
                            }
                            output.flush()
                        }
                    }
                    if (downloaded < asset.sizeBytes) {
                        throw IOException("Incomplete APK download ($downloaded/${asset.sizeBytes} bytes)")
                    }
                    expectedTotal
                },
            )
            if (retryFromStart) {
                restartedAfter416 = true
                continue
            }
            break
        }

        onProgress(
            AppUpdateDownloadProgress(
                downloadedBytes = partFile.length(),
                totalBytes = downloadedResult,
                stage = AppUpdateDownloadStage.VERIFYING,
            ),
        )

        if (!verifyFileSha256(partFile, asset.sha256)) {
            partFile.delete()
            throw AppUpdateException(
                AppUpdateErrorCategory.VERIFICATION_FAILED,
                "Downloaded APK checksum verification failed",
            )
        }

        if (!partFile.renameTo(finalFile)) {
            if (finalFile.exists() && !finalFile.delete()) {
                throw IOException("Unable to replace existing cached APK")
            }
            if (!partFile.renameTo(finalFile)) {
                partFile.copyTo(finalFile, overwrite = true)
                partFile.delete()
            }
        }

        onProgress(
            AppUpdateDownloadProgress(
                downloadedBytes = finalFile.length(),
                totalBytes = asset.sizeBytes,
                stage = AppUpdateDownloadStage.READY,
            ),
        )
    }

    private suspend fun <T> withConnectionFollowingRedirects(
        initialUrl: URL,
        configure: (HttpURLConnection) -> Unit,
        consume: (HttpURLConnection, Int) -> T,
    ): T {
        var currentUrl = initialUrl
        for (redirectCount in 0..MAX_REDIRECTS) {
            val scheme = currentUrl.protocol.lowercase()
            if (scheme != "https") {
                throw IOException("Unsupported URL scheme for update request")
            }
            val connection = connectionFactory(currentUrl)
            val cancelHandle = coroutineContext[Job]?.invokeOnCompletion { cause ->
                if (cause != null) {
                    runCatching { connection.disconnect() }
                }
            }
            var nextUrl: URL? = null
            try {
                connection.instanceFollowRedirects = false
                configure(connection)
                val responseCode = connection.responseCode
                if (responseCode in REDIRECT_STATUS_CODES) {
                    val location = connection.getHeaderField("Location")
                        ?.trim()
                        ?.takeIf { it.isNotEmpty() }
                        ?: throw IOException("Redirect response missing Location header ($responseCode)")
                    if (redirectCount == MAX_REDIRECTS) {
                        throw IOException("Too many redirects while contacting update server")
                    }
                    nextUrl = URL(currentUrl, location)
                    if (currentUrl.protocol.equals("https", ignoreCase = true) &&
                        !nextUrl.protocol.equals("https", ignoreCase = true)
                    ) {
                        throw IOException("Update redirect cannot downgrade HTTPS")
                    }
                } else {
                    return consume(connection, responseCode)
                }
            } finally {
                cancelHandle?.dispose()
                connection.disconnect()
            }
            currentUrl = nextUrl
        }
        throw IOException("Too many redirects while contacting update server")
    }

    override suspend fun findCachedApk(
        release: AppReleaseInfo,
        supportedAbis: List<String>,
    ): Pair<AppApkAsset, String>? = withContext(ioDispatcher) {
        val asset = release.selectAssetForAbis(supportedAbis) ?: return@withContext null
        val file = apkFile(release.versionCode, asset.abi)
        if (!file.isFile) return@withContext null
        if (verifyFileSha256(file, asset.sha256)) {
            asset to file.absolutePath
        } else {
            file.delete()
            null
        }
    }

    override suspend fun ensureStagedMetadata(
        release: AppReleaseInfo,
        asset: AppApkAsset,
        apkPath: String,
    ) {
        withContext(ioDispatcher) {
            updatesMutex.withLock {
                val apkFileObj = File(apkPath)
                if (!apkFileObj.isFile) return@withLock
                val expectedName = apkFile(release.versionCode, asset.abi).name
                if (apkFileObj.name != expectedName) return@withLock
                val existing = readStagedMetadataLocked()
                if (existing != null &&
                    existing.release.versionCode == release.versionCode &&
                    existing.release.channel == release.channel &&
                    existing.apkFileName == expectedName &&
                    existing.asset == asset
                ) {
                    return@withLock
                }
                runCatching {
                    writeStagedMetadataLocked(
                        StagedMetadataRecord(
                            release = release,
                            asset = asset,
                            apkFileName = expectedName,
                            lastApplyError = if (existing?.release?.versionCode == release.versionCode) {
                                existing.lastApplyError
                            } else {
                                null
                            },
                        ),
                    )
                }
                pruneSupersededApksLocked(keepFileName = expectedName)
            }
        }
    }

    override suspend fun readStagedUpdate(
        currentVersionCode: Int,
        expectedChannel: AppUpdateChannel,
        supportedAbis: List<String>,
    ): StagedAppUpdate? = withContext(ioDispatcher) {
        updatesMutex.withLock {
            val metaFile = metadataFile()
            if (!metaFile.isFile) return@withLock null
            val record = readStagedMetadataLocked() ?: run {
                metaFile.delete()
                return@withLock null
            }
            val expectedFile = apkFile(record.release.versionCode, record.asset.abi)
            if (record.release.channel != expectedChannel ||
                record.release.versionCode <= currentVersionCode ||
                record.apkFileName != expectedFile.name
            ) {
                metaFile.delete()
                expectedFile.delete()
                return@withLock null
            }
            if (record.asset.abi !in supportedAbis) {
                return@withLock null
            }
            val file = File(updatesDir, record.apkFileName)
            val isContained = runCatching {
                file.canonicalFile.parentFile == updatesDir.canonicalFile
            }.getOrDefault(false)
            if (!file.isFile || !isContained) {
                metaFile.delete()
                return@withLock null
            }
            if (!verifyFileSha256(file, record.asset.sha256)) {
                file.delete()
                metaFile.delete()
                return@withLock null
            }
            StagedAppUpdate(
                release = record.release,
                asset = record.asset,
                apkPath = file.absolutePath,
                lastApplyError = record.lastApplyError,
            )
        }
    }

    override suspend fun recordApplyError(versionCode: Int, errorMessage: String?) {
        withContext(ioDispatcher) {
            updatesMutex.withLock {
                val record = readStagedMetadataLocked() ?: return@withLock
                if (record.release.versionCode != versionCode) return@withLock
                val normalized = errorMessage?.trim()?.takeIf { it.isNotEmpty() }
                if (record.lastApplyError == normalized) return@withLock
                runCatching {
                    writeStagedMetadataLocked(record.copy(lastApplyError = normalized))
                }
            }
        }
    }

    override suspend fun cleanupStaleUpdates(currentVersionCode: Int) {
        withContext(ioDispatcher) {
            updatesMutex.withLock {
                if (!updatesDir.isDirectory) return@withLock
                val validRecord = readStagedMetadataLocked()
                    ?.takeIf { it.release.versionCode > currentVersionCode }
                val keepApkName = validRecord?.apkFileName
                val stagedVersionCode = validRecord?.release?.versionCode ?: currentVersionCode
                updatesDir.listFiles()?.forEach { file ->
                    if (file.name in activeDownloadFiles) {
                        return@forEach
                    }
                    if (file.name == "$STAGED_METADATA_FILE.tmp") {
                        file.delete()
                        return@forEach
                    }
                    if (file.name == STAGED_METADATA_FILE) {
                        if (validRecord == null) {
                            file.delete()
                        }
                        return@forEach
                    }
                    if (keepApkName != null && file.name == keepApkName) {
                        return@forEach
                    }
                    val match = VERSION_FILE_REGEX.matchEntire(file.name)
                    if (match == null) {
                        file.delete()
                    } else {
                        val fileVersionCode = match.groupValues[1].toIntOrNull() ?: 0
                        val isPart = file.name.endsWith(".part")
                        val shouldDelete = if (isPart) {
                            fileVersionCode <= currentVersionCode || fileVersionCode <= stagedVersionCode
                        } else {
                            fileVersionCode <= currentVersionCode || keepApkName != null
                        }
                        if (shouldDelete) {
                            file.delete()
                        }
                    }
                }
            }
        }
    }

    override suspend fun clearCachedUpdates(): Long = withContext(ioDispatcher) {
        updatesMutex.withLock {
            if (!updatesDir.isDirectory) return@withLock 0L
            var freed = 0L
            updatesDir.listFiles()?.forEach { file ->
                if (file.isFile && file.name !in activeDownloadFiles) {
                    val len = file.length()
                    if (file.delete()) {
                        freed += len
                    }
                }
            }
            freed
        }
    }

    private fun pruneSupersededApksLocked(keepFileName: String) {
        if (!updatesDir.isDirectory) return
        updatesDir.listFiles()?.forEach { file ->
            if (file.name == STAGED_METADATA_FILE ||
                file.name == "$STAGED_METADATA_FILE.tmp" ||
                file.name == keepFileName ||
                file.name in activeDownloadFiles
            ) {
                return@forEach
            }
            if (VERSION_FILE_REGEX.matches(file.name)) {
                file.delete()
            }
        }
    }

    private fun apkFile(versionCode: Int, abi: String): File =
        File(updatesDir, "sona-update-$versionCode-$abi.apk")

    private fun metadataFile(): File = File(updatesDir, STAGED_METADATA_FILE)

    private fun readStagedMetadataLocked(): StagedMetadataRecord? = runCatching {
        val raw = metadataFile().takeIf { it.isFile }?.readText(Charsets.UTF_8) ?: return null
        val obj = Json.parseToJsonElement(raw).jsonObject
        if (obj["schemaVersion"]?.jsonPrimitive?.intOrNull != 1) return null
        val channel = obj["channel"]?.jsonPrimitive?.contentOrNull?.let(AppUpdateChannel::fromWireValue)
            ?: return null
        val versionName = obj["versionName"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
            ?: return null
        val versionCode = obj["versionCode"]?.jsonPrimitive?.intOrNull
            ?.takeIf { it in 1..MAXIMUM_ANDROID_VERSION_CODE }
            ?: return null
        val releasePageUrl = obj["releasePageUrl"]?.jsonPrimitive?.contentOrNull?.trim()
            ?.takeIf { it.startsWith("https://") }
            ?: return null
        val pubDate = obj["pubDate"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
        val notes = obj["notes"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
        val signing = obj["signing"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
        val apkFileName = obj["apkFileName"]?.jsonPrimitive?.contentOrNull?.trim()
            ?.takeIf { it.isNotEmpty() && !it.contains('/') && !it.contains('\\') }
            ?: return null
        val abi = obj["abi"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.matches(ABI_REGEX) }
            ?: return null
        val assetUrl = obj["assetUrl"]?.jsonPrimitive?.contentOrNull?.trim()
            ?.takeIf { it.startsWith("https://") }
            ?: return null
        val sha256 = obj["sha256"]?.jsonPrimitive?.contentOrNull?.trim()?.lowercase()
            ?.takeIf { it.matches(Regex("[0-9a-f]{64}")) }
            ?: return null
        val sizeBytes = obj["sizeBytes"]?.jsonPrimitive?.longOrNull?.takeIf { it > 0L }
            ?: return null
        val lastApplyError = obj["lastApplyError"]?.jsonPrimitive?.contentOrNull?.trim()
            ?.takeIf { it.isNotEmpty() }
        val asset = AppApkAsset(
            abi = abi,
            url = assetUrl,
            sha256 = sha256,
            sizeBytes = sizeBytes,
        )
        val release = AppReleaseInfo(
            versionName = versionName,
            versionCode = versionCode,
            channel = channel,
            releasePageUrl = releasePageUrl,
            pubDate = pubDate,
            notes = notes,
            signing = signing,
            assets = mapOf(abi to asset),
        )
        StagedMetadataRecord(
            release = release,
            asset = asset,
            apkFileName = apkFileName,
            lastApplyError = lastApplyError,
        )
    }.getOrNull()

    private fun writeStagedMetadataLocked(record: StagedMetadataRecord) {
        updatesDir.mkdirs()
        val payload = buildJsonObject {
            put("schemaVersion", 1)
            put("channel", record.release.channel.wireValue)
            put("versionName", record.release.versionName)
            put("versionCode", record.release.versionCode)
            put("releasePageUrl", record.release.releasePageUrl)
            record.release.pubDate?.let { put("pubDate", it) }
            record.release.notes?.let { put("notes", it) }
            record.release.signing?.let { put("signing", it) }
            put("apkFileName", record.apkFileName)
            put("abi", record.asset.abi)
            put("assetUrl", record.asset.url)
            put("sha256", record.asset.sha256)
            put("sizeBytes", record.asset.sizeBytes)
            record.lastApplyError?.let { put("lastApplyError", it) }
        }.toString()

        val target = metadataFile()
        val tmp = File(updatesDir, "$STAGED_METADATA_FILE.tmp")
        try {
            FileOutputStream(tmp).use { out ->
                out.write(payload.toByteArray(Charsets.UTF_8))
                out.flush()
                runCatching { out.fd.sync() }
            }
            if (!tmp.renameTo(target)) {
                if (target.exists()) {
                    target.delete()
                }
                if (!tmp.renameTo(target)) {
                    tmp.copyTo(target, overwrite = true)
                    tmp.delete()
                }
            }
        } catch (error: Throwable) {
            tmp.delete()
            throw error
        }
    }

    private data class StagedMetadataRecord(
        val release: AppReleaseInfo,
        val asset: AppApkAsset,
        val apkFileName: String,
        val lastApplyError: String?,
    )

    private fun readLimitedUtf8(input: java.io.InputStream): String {
        val output = ByteArrayOutputStream()
        val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
        var total = 0
        while (true) {
            val read = input.read(buffer)
            if (read < 0) break
            total += read
            if (total > MAX_RESPONSE_BYTES) {
                throw IOException("Update response is too large")
            }
            output.write(buffer, 0, read)
        }
        return output.toString(Charsets.UTF_8.name())
    }

    private fun verifyFileSha256(file: File, expectedHex: String): Boolean = runCatching {
        val digest = MessageDigest.getInstance("SHA-256")
        val buffer = ByteArray(DOWNLOAD_BUFFER_BYTES)
        file.inputStream().use { input ->
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                digest.update(buffer, 0, read)
            }
        }
        val actualHex = digest.digest().joinToString("") { "%02x".format(it) }
        actualHex.equals(expectedHex, ignoreCase = true)
    }.getOrDefault(false)

    private fun parseContentRangeStart(headerValue: String?): Long? {
        val raw = headerValue?.trim() ?: return null
        val match = CONTENT_RANGE_REGEX.matchEntire(raw) ?: return null
        return match.groupValues[1].toLongOrNull()
    }

    private fun HttpURLConnection.contentLengthLongCompat(): Long =
        getHeaderField("Content-Length")?.trim()?.toLongOrNull() ?: -1L

    companion object {
        private const val CONNECT_TIMEOUT_MILLIS = 5_000
        private const val READ_TIMEOUT_MILLIS = 10_000
        private const val DOWNLOAD_READ_TIMEOUT_MILLIS = 20_000
        private const val DOWNLOAD_BUFFER_BYTES = 16 * 1024
        private const val PROGRESS_TIME_STEP_MS = 150L
        private const val SPEED_WINDOW_MIN_MS = 350L
        private const val SPEED_WINDOW_RESET_MS = 3_000L
        private const val HTTP_RANGE_NOT_SATISFIABLE = 416
        private const val MAX_REDIRECTS = 5
        private val REDIRECT_STATUS_CODES = setOf(301, 302, 303, 307, 308)
        internal const val MAX_RESPONSE_BYTES = 64 * 1024
        internal const val STAGED_METADATA_FILE = "metadata.json"
        private val VERSION_FILE_REGEX = Regex("""sona-update-(\d+)-[^.]+\.apk(?:\.part)?""")
        private val CONTENT_RANGE_REGEX = Regex("""^bytes\s+(\d+)-(\d+)/(\d+|\*)$""", RegexOption.IGNORE_CASE)
    }
}

private data class UpdateEndpoint(
    val manifestUrl: String,
    val releasePageUrl: String,
)

private fun endpointFor(channel: AppUpdateChannel): UpdateEndpoint = when (channel) {
    AppUpdateChannel.STABLE -> UpdateEndpoint(
        manifestUrl = "https://github.com/AirSodaz/sona/releases/latest/download/android-update.json",
        releasePageUrl = "https://github.com/AirSodaz/sona/releases/latest",
    )
    AppUpdateChannel.NIGHTLY -> UpdateEndpoint(
        manifestUrl = "https://github.com/AirSodaz/sona/releases/download/nightly/android-update.json",
        releasePageUrl = "https://github.com/AirSodaz/sona/releases/tag/nightly",
    )
    AppUpdateChannel.CI,
    AppUpdateChannel.DEV -> throw IllegalArgumentException("Auto-update is not supported for ${channel.wireValue} channel")
}

internal fun parseUpdateManifest(
    payload: String,
    expectedChannel: AppUpdateChannel,
    releasePageUrl: String,
): AppReleaseInfo {
    val manifest = Json.parseToJsonElement(payload).jsonObject
    require(manifest["schemaVersion"]?.jsonPrimitive?.intOrNull == 1) {
        "Unsupported update manifest schema"
    }
    val channelValue = manifest["channel"]?.jsonPrimitive?.contentOrNull
        ?: throw IllegalArgumentException("Missing update channel")
    val channel = AppUpdateChannel.fromWireValue(channelValue)
    require(channel == expectedChannel) { "Unexpected update channel" }
    val versionName = manifest["versionName"]?.jsonPrimitive?.contentOrNull
        ?.trim()
        ?.takeIf(String::isNotEmpty)
        ?: throw IllegalArgumentException("Missing update version name")
    require(versionName.length <= 100) { "Update version name is too long" }
    val versionCode = manifest["versionCode"]?.jsonPrimitive?.intOrNull
        ?: throw IllegalArgumentException("Missing update version code")
    require(versionCode in 1..MAXIMUM_ANDROID_VERSION_CODE) {
        "Invalid update version code"
    }

    val pubDate = manifest["pubDate"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf(String::isNotEmpty)
    val notes = manifest["notes"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf(String::isNotEmpty)
    val signing = manifest["signing"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf(String::isNotEmpty)
    val assets = (manifest["assets"] as? JsonObject)?.let(::parseAssets).orEmpty()

    return AppReleaseInfo(
        versionName = versionName,
        versionCode = versionCode,
        channel = channel,
        releasePageUrl = releasePageUrl,
        pubDate = pubDate,
        notes = notes,
        signing = signing,
        assets = assets,
    )
}

private val ABI_REGEX = Regex("[A-Za-z0-9_-]{1,32}")

private fun parseAssets(assetsObj: JsonObject): Map<String, AppApkAsset> {
    val result = linkedMapOf<String, AppApkAsset>()
    for ((abi, element) in assetsObj) {
        val obj = element as? JsonObject ?: continue
        val url = obj["url"]?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
        val sha256 = obj["sha256"]?.jsonPrimitive?.contentOrNull?.trim()?.lowercase().orEmpty()
        val sizeBytes = obj["sizeBytes"]?.jsonPrimitive?.longOrNull ?: 0L
        if (abi.matches(ABI_REGEX) &&
            url.startsWith("https://") &&
            sha256.matches(Regex("[0-9a-f]{64}")) &&
            sizeBytes > 0L
        ) {
            result[abi] = AppApkAsset(
                abi = abi,
                url = url,
                sha256 = sha256,
                sizeBytes = sizeBytes,
            )
        }
    }
    return result
}
