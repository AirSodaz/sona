package com.sona.android.adapters.android.settings

import com.sona.android.application.settings.AppApkAsset
import com.sona.android.application.settings.AppReleaseInfo
import com.sona.android.application.settings.AppUpdateChannel
import com.sona.android.application.settings.AppUpdateDownloadProgress
import com.sona.android.application.settings.AppUpdateDownloadStage
import com.sona.android.application.settings.AppUpdateErrorCategory
import com.sona.android.application.settings.AppUpdateException
import com.sona.android.application.settings.DownloadMirror
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.MirrorPreferences
import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.async
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class AndroidAppUpdateAdapterTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    @Test
    fun `stable and nightly use their fixed manifests and release pages`() = runTest {
        val requestedUrls = mutableListOf<String>()
        val connections = mutableListOf<FakeConnection>()
        val dispatcher = StandardTestDispatcher(testScheduler)
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = temporaryFolder.newFolder("updates"),
            connectionFactory = { url ->
                requestedUrls += url.toString()
                FakeConnection(
                    url = url,
                    response = manifest(
                        channel = if (requestedUrls.last().contains("nightly")) "nightly" else "stable",
                    ).toByteArray(),
                ).also(connections::add)
            },
            ioDispatcher = dispatcher,
        )

        val stable = adapter.latestRelease(
            AppUpdateChannel.STABLE,
            DownloadMirror.DIRECT.toMirrorPreferences(),
        )
        val nightly = adapter.latestRelease(
            AppUpdateChannel.NIGHTLY,
            DownloadMirror.DIRECT.toMirrorPreferences(),
        )

        assertEquals(
            "https://github.com/AirSodaz/sona/releases/latest/download/android-update.json",
            requestedUrls[0],
        )
        assertEquals(
            "https://github.com/AirSodaz/sona/releases/download/nightly/android-update.json",
            requestedUrls[1],
        )
        assertEquals("https://github.com/AirSodaz/sona/releases/latest", stable.releasePageUrl)
        assertEquals("https://github.com/AirSodaz/sona/releases/tag/nightly", nightly.releasePageUrl)
        connections.forEach { connection ->
            assertEquals(5_000, connection.connectTimeout)
            assertEquals(10_000, connection.readTimeout)
        }
    }

    @Test
    fun `manifest parser accepts additive assets, notes, signing, and pubDate`() {
        val sha = "a".repeat(64)
        val release = parseUpdateManifest(
            payload = manifest(
                pubDate = "2026-11-28T12:00:00Z",
                notes = "Fix audio sync",
                signing = "debug",
                armUrl = "https://github.com/AirSodaz/sona/releases/download/v1.2.4/app-arm64-v8a-debug.apk",
                armSha = sha,
                armSize = 4096L,
            ),
            expectedChannel = AppUpdateChannel.STABLE,
            releasePageUrl = "https://github.com/AirSodaz/sona/releases/latest",
        )

        assertEquals("1.2.4", release.versionName)
        assertEquals(42, release.versionCode)
        assertEquals("2026-11-28T12:00:00Z", release.pubDate)
        assertEquals("Fix audio sync", release.notes)
        assertEquals("debug", release.signing)
        val arm = release.assets["arm64-v8a"]
        assertNotNull(arm)
        assertEquals(sha, arm?.sha256)
        assertEquals(4096L, arm?.sizeBytes)
    }

    @Test
    fun `manifest parser skips blank abi asset keys instead of failing`() {
        val sha = "a".repeat(64)
        val payload = """
            {
              "schemaVersion": 1,
              "channel": "stable",
              "versionName": "1.2.4",
              "versionCode": 42,
              "assets": {
                " ": {
                  "url": "https://github.com/AirSodaz/sona/releases/download/v1.2.4/ignored.apk",
                  "sha256": "$sha",
                  "sizeBytes": 1024
                },
                "arm64-v8a": {
                  "url": "https://github.com/AirSodaz/sona/releases/download/v1.2.4/app-arm64-v8a-debug.apk",
                  "sha256": "$sha",
                  "sizeBytes": 4096
                }
              }
            }
        """.trimIndent()
        val release = parseUpdateManifest(
            payload = payload,
            expectedChannel = AppUpdateChannel.STABLE,
            releasePageUrl = "https://github.com/AirSodaz/sona/releases/latest",
        )
        assertEquals(setOf("arm64-v8a"), release.assets.keys)
    }

    @Test
    fun `manifest check falls back to mirror when direct connection fails`() = runTest {
        val requestedUrls = mutableListOf<String>()
        val dispatcher = StandardTestDispatcher(testScheduler)
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = temporaryFolder.newFolder("updates"),
            connectionFactory = { url ->
                requestedUrls += url.toString()
                if (!url.toString().startsWith("https://gh-proxy.org/")) {
                    FakeConnection(url, ByteArray(0), responseCodeValue = 503)
                } else {
                    FakeConnection(url, manifest().toByteArray())
                }
            },
            ioDispatcher = dispatcher,
        )

        val release = adapter.latestRelease(
            AppUpdateChannel.STABLE,
            MirrorPreferences(),
        )
        assertEquals("1.2.4", release.versionName)
        assertEquals(2, requestedUrls.size)
        assertTrue(requestedUrls[1].startsWith("https://gh-proxy.org/"))
    }

    @Test
    fun `apk download resumes partial file, verifies sha256, and caches final apk`() = runTest {
        val updatesDir = temporaryFolder.newFolder("updates")
        val payload = "sona-android-apk-bytes-0123456789".toByteArray()
        val sha = sha256Hex(payload)
        val partFile = File(updatesDir, "sona-update-42-arm64-v8a.apk.part")
        partFile.writeBytes(payload.copyOfRange(0, 10))
        val requestedRanges = mutableListOf<String?>()
        val progressEvents = mutableListOf<AppUpdateDownloadProgress>()
        val dispatcher = StandardTestDispatcher(testScheduler)

        val adapter = AndroidAppUpdateAdapter(
            updatesDir = updatesDir,
            connectionFactory = { url ->
                FakeConnection(
                    url = url,
                    response = payload.copyOfRange(10, payload.size),
                    responseCodeValue = HttpURLConnection.HTTP_PARTIAL,
                    contentLengthHeader = (payload.size - 10).toString(),
                    headersMap = mapOf("Content-Range" to "bytes 10-${payload.size - 1}/${payload.size}"),
                    onConnect = { headers -> requestedRanges += headers["Range"] },
                )
            },
            ioDispatcher = dispatcher,
        )

        val asset = AppApkAsset(
            abi = "arm64-v8a",
            url = "https://github.com/AirSodaz/sona/releases/download/v1.2.4/app-arm64-v8a-debug.apk",
            sha256 = sha,
            sizeBytes = payload.size.toLong(),
        )
        val path = adapter.downloadApk(
            asset,
            42,
            DownloadMirror.DIRECT.toMirrorPreferences(),
        ) { progressEvents += it }

        assertEquals("bytes=10-", requestedRanges.single())
        assertTrue(File(path).isFile)
        assertEquals(payload.toList(), File(path).readBytes().toList())
        assertFalse(partFile.exists())
        assertEquals(AppUpdateDownloadStage.READY, progressEvents.last().stage)

        val release = parseUpdateManifest(
            payload = manifest(
                armUrl = asset.url,
                armSha = sha,
                armSize = payload.size.toLong(),
            ),
            expectedChannel = AppUpdateChannel.STABLE,
            releasePageUrl = "https://github.com/AirSodaz/sona/releases/latest",
        )
        val cached = adapter.findCachedApk(release, listOf("arm64-v8a"))
        assertNotNull(cached)
        assertEquals(path, cached?.second)

        adapter.cleanupStaleUpdates(currentVersionCode = 42)
        assertNull(adapter.findCachedApk(release, listOf("arm64-v8a")))
    }

    @Test
    fun `apk download deletes corrupted payload on sha256 mismatch`() = runTest {
        val updatesDir = temporaryFolder.newFolder("updates")
        val payload = "corrupted-apk-bytes".toByteArray()
        val dispatcher = StandardTestDispatcher(testScheduler)
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = updatesDir,
            connectionFactory = { url ->
                FakeConnection(
                    url = url,
                    response = payload,
                    contentLengthHeader = payload.size.toString(),
                )
            },
            ioDispatcher = dispatcher,
        )
        val asset = AppApkAsset(
            abi = "arm64-v8a",
            url = "https://github.com/AirSodaz/sona/releases/download/v1.2.4/app-arm64-v8a-debug.apk",
            sha256 = "f".repeat(64),
            sizeBytes = payload.size.toLong(),
        )

        val error = runCatching {
            adapter.downloadApk(
                asset,
                42,
                DownloadMirror.DIRECT.toMirrorPreferences(),
            ) {}
        }.exceptionOrNull()

        assertTrue(error is AppUpdateException)
        assertEquals(
            AppUpdateErrorCategory.VERIFICATION_FAILED,
            (error as AppUpdateException).category,
        )
        assertTrue(updatesDir.listFiles().orEmpty().isEmpty())
    }

    @Test
    fun `manifest parser rejects malformed schema channel and version values`() {
        val invalidPayloads = listOf(
            "not json",
            manifest(schemaVersion = 2),
            manifest(channel = "nightly"),
            manifest(versionCode = 0),
            manifest(versionName = ""),
        )

        invalidPayloads.forEach { payload ->
            assertTrue(
                runCatching {
                    parseUpdateManifest(
                        payload = payload,
                        expectedChannel = AppUpdateChannel.STABLE,
                        releasePageUrl = "https://github.com/AirSodaz/sona/releases/latest",
                    )
                }.isFailure,
            )
        }
    }

    @Test(expected = IOException::class)
    fun `http failures are rejected`() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = temporaryFolder.newFolder("updates"),
            connectionFactory = { url -> FakeConnection(url, ByteArray(0), responseCodeValue = 503) },
            ioDispatcher = dispatcher,
        )

        adapter.latestRelease(
            AppUpdateChannel.STABLE,
            DownloadMirror.DIRECT.toMirrorPreferences(),
        )
    }

    @Test(expected = IOException::class)
    fun `oversized responses are rejected`() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = temporaryFolder.newFolder("updates"),
            connectionFactory = { url ->
                FakeConnection(
                    url,
                    "x".repeat(AndroidAppUpdateAdapter.MAX_RESPONSE_BYTES + 1).toByteArray(),
                )
            },
            ioDispatcher = dispatcher,
        )

        adapter.latestRelease(
            AppUpdateChannel.STABLE,
            DownloadMirror.DIRECT.toMirrorPreferences(),
        )
    }

    @Test
    fun `downloadApk deletes partial partFile before trying fallback candidate`() = runTest {
        val goodBytes = "valid-apk-payload".toByteArray()
        val sha = sha256Hex(goodBytes)
        val rangeHeaders = mutableListOf<String?>()
        val dispatcher = StandardTestDispatcher(testScheduler)
        val updatesDir = temporaryFolder.newFolder("updates-fallback-clean")
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = updatesDir,
            connectionFactory = { url ->
                if (url.toString().startsWith("https://gh-proxy.org/")) {
                    object : HttpURLConnection(url) {
                        override fun connect() = Unit
                        override fun disconnect() = Unit
                        override fun usingProxy() = false
                        override fun getResponseCode() = HTTP_OK
                        override fun getInputStream() = object : java.io.InputStream() {
                            private var sent = false
                            override fun read(): Int {
                                if (!sent) {
                                    sent = true
                                    return 'X'.code
                                }
                                throw IOException("simulated mid-stream drop")
                            }
                        }
                    }
                } else {
                    FakeConnection(
                        url = url,
                        response = goodBytes,
                        contentLengthHeader = goodBytes.size.toString(),
                        onConnect = { headers -> rangeHeaders += headers["Range"] },
                    )
                }
            },
            ioDispatcher = dispatcher,
        )

        val asset = AppApkAsset(
            abi = "arm64-v8a",
            url = "https://github.com/AirSodaz/sona/releases/download/v1.2.4/app.apk",
            sha256 = sha,
            sizeBytes = goodBytes.size.toLong(),
        )
        val downloadedPath = adapter.downloadApk(
            asset = asset,
            versionCode = 42,
            mirror = MirrorPreferences(githubMirror = GitHubMirrorStrategy.GH_PROXY),
            onProgress = {},
        )

        assertEquals(goodBytes.toList(), File(downloadedPath).readBytes().toList())
        assertNull(rangeHeaders.single())
    }

    @Test(expected = IOException::class)
    fun `manifest fetch rejects HTTPS to HTTP redirect downgrade`() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = temporaryFolder.newFolder("updates-redirect-downgrade"),
            connectionFactory = { url ->
                FakeConnection(
                    url = url,
                    response = ByteArray(0),
                    responseCodeValue = 302,
                    headersMap = mapOf("Location" to "http://insecure.example/android-update.json"),
                )
            },
            ioDispatcher = dispatcher,
        )

        adapter.latestRelease(
            channel = AppUpdateChannel.STABLE,
            mirror = DownloadMirror.DIRECT.toMirrorPreferences(),
        )
    }

    @Test
    fun `downloadApk retries same candidate from byte zero on HTTP 416`() = runTest {
        val goodBytes = "fresh-apk-payload".toByteArray()
        val sha = sha256Hex(goodBytes)
        val rangeHeaders = mutableListOf<String?>()
        val dispatcher = StandardTestDispatcher(testScheduler)
        val updatesDir = temporaryFolder.newFolder("updates-416-retry")
        File(updatesDir, "sona-update-42-arm64-v8a.apk.part").writeBytes("stale".toByteArray())

        var attempt = 0
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = updatesDir,
            connectionFactory = { url ->
                attempt += 1
                if (attempt == 1) {
                    FakeConnection(
                        url = url,
                        response = ByteArray(0),
                        responseCodeValue = 416,
                        onConnect = { headers -> rangeHeaders += headers["Range"] },
                    )
                } else {
                    FakeConnection(
                        url = url,
                        response = goodBytes,
                        contentLengthHeader = goodBytes.size.toString(),
                        onConnect = { headers -> rangeHeaders += headers["Range"] },
                    )
                }
            },
            ioDispatcher = dispatcher,
        )

        val downloadedPath = adapter.downloadApk(
            asset = AppApkAsset(
                abi = "arm64-v8a",
                url = "https://github.com/AirSodaz/sona/releases/download/v1.2.4/app.apk",
                sha256 = sha,
                sizeBytes = goodBytes.size.toLong(),
            ),
            versionCode = 42,
            mirror = MirrorPreferences(githubMirror = GitHubMirrorStrategy.DIRECT),
            onProgress = {},
        )

        assertEquals(goodBytes.toList(), File(downloadedPath).readBytes().toList())
        assertEquals(listOf("bytes=5-", null), rangeHeaders)
    }

    @Test
    fun `downloadApk with release writes staged metadata, supports offline readStagedUpdate, apply error, and cleanup`() = runTest {
        val updatesDir = temporaryFolder.newFolder("updates")
        val payload = "sona-staged-apk-payload".toByteArray()
        val sha = sha256Hex(payload)
        val asset = AppApkAsset(
            abi = "arm64-v8a",
            url = "https://github.com/AirSodaz/sona/releases/download/v1.2.4/app.apk",
            sha256 = sha,
            sizeBytes = payload.size.toLong(),
        )
        val release = AppReleaseInfo(
            versionName = "1.2.4",
            versionCode = 42,
            channel = AppUpdateChannel.STABLE,
            releasePageUrl = "https://github.com/AirSodaz/sona/releases/latest",
            pubDate = "2026-12-25T10:00:00Z",
            notes = "### Features\n- Offline staged recovery",
            signing = "release",
            assets = mapOf("arm64-v8a" to asset),
        )
        val dispatcher = StandardTestDispatcher(testScheduler)
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = updatesDir,
            connectionFactory = { url ->
                FakeConnection(
                    url = url,
                    response = payload,
                    contentLengthHeader = payload.size.toString(),
                )
            },
            ioDispatcher = dispatcher,
        )

        val apkPath = adapter.downloadApk(
            release = release,
            asset = asset,
            mirror = MirrorPreferences(githubMirror = GitHubMirrorStrategy.DIRECT),
            onProgress = {},
        )

        val metaFile = File(updatesDir, AndroidAppUpdateAdapter.STAGED_METADATA_FILE)
        assertTrue(metaFile.isFile)

        adapter.cleanupStaleUpdates(currentVersionCode = 41)
        assertTrue(metaFile.isFile)
        assertTrue(File(apkPath).isFile)

        adapter.recordApplyError(42, "Package conflict")
        val staged = adapter.readStagedUpdate(
            currentVersionCode = 41,
            expectedChannel = AppUpdateChannel.STABLE,
            supportedAbis = listOf("arm64-v8a"),
        )
        assertNotNull(staged)
        assertEquals("1.2.4", staged?.release?.versionName)
        assertEquals("Package conflict", staged?.lastApplyError)
        assertEquals(apkPath, staged?.apkPath)

        // Cross-channel staged update is rejected and cleaned up.
        assertNull(
            adapter.readStagedUpdate(
                currentVersionCode = 41,
                expectedChannel = AppUpdateChannel.NIGHTLY,
                supportedAbis = listOf("arm64-v8a"),
            ),
        )
        assertFalse(metaFile.exists())
        assertFalse(File(apkPath).exists())
    }

    @Test
    fun `downloading newer release prunes superseded apk and ensureStagedMetadata backfills cache hit`() = runTest {
        val updatesDir = temporaryFolder.newFolder("updates")
        val oldApk = File(updatesDir, "sona-update-41-arm64-v8a.apk").apply { writeBytes("old".toByteArray()) }
        val payload = "sona-v42-apk-bytes".toByteArray()
        val sha = sha256Hex(payload)
        val asset = AppApkAsset(
            abi = "arm64-v8a",
            url = "https://github.com/AirSodaz/sona/releases/download/v1.2.4/app.apk",
            sha256 = sha,
            sizeBytes = payload.size.toLong(),
        )
        val release = AppReleaseInfo(
            versionName = "1.2.4",
            versionCode = 42,
            channel = AppUpdateChannel.STABLE,
            releasePageUrl = "https://github.com/AirSodaz/sona/releases/latest",
            assets = mapOf("arm64-v8a" to asset),
        )
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = updatesDir,
            connectionFactory = { url ->
                FakeConnection(
                    url = url,
                    response = payload,
                    contentLengthHeader = payload.size.toString(),
                )
            },
            ioDispatcher = StandardTestDispatcher(testScheduler),
        )

        val apkPath = adapter.downloadApk(
            release = release,
            asset = asset,
            mirror = MirrorPreferences(githubMirror = GitHubMirrorStrategy.DIRECT),
            onProgress = {},
        )
        assertFalse(oldApk.exists())
        assertTrue(File(apkPath).isFile)

        // Delete metadata.json to simulate pre-metadata cached APK, then backfill via ensureStagedMetadata.
        val metaFile = File(updatesDir, AndroidAppUpdateAdapter.STAGED_METADATA_FILE)
        assertTrue(metaFile.delete())
        assertNull(
            adapter.readStagedUpdate(
                currentVersionCode = 41,
                expectedChannel = AppUpdateChannel.STABLE,
                supportedAbis = listOf("arm64-v8a"),
            ),
        )

        adapter.ensureStagedMetadata(release, asset, apkPath)
        val hydrated = adapter.readStagedUpdate(
            currentVersionCode = 41,
            expectedChannel = AppUpdateChannel.STABLE,
            supportedAbis = listOf("arm64-v8a"),
        )
        assertNotNull(hydrated)
        assertEquals(42, hydrated?.release?.versionCode)

        adapter.cleanupStaleUpdates(currentVersionCode = 42)
        assertFalse(metaFile.exists())
        assertFalse(File(apkPath).exists())
    }

    @Test
    fun `apk download aborts with verification failure when stream exceeds expected sizeBytes`() = runTest {
        val updatesDir = temporaryFolder.newFolder("updates")
        val oversizedPayload = ByteArray(128) { 0x5A }
        val asset = AppApkAsset(
            abi = "arm64-v8a",
            url = "https://github.com/AirSodaz/sona/releases/download/v1.2.4/app.apk",
            sha256 = "a".repeat(64),
            sizeBytes = 32L,
        )
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = updatesDir,
            connectionFactory = { url ->
                FakeConnection(
                    url = url,
                    response = oversizedPayload,
                    contentLengthHeader = "32",
                )
            },
            ioDispatcher = StandardTestDispatcher(testScheduler),
        )

        val error = try {
            adapter.downloadApk(
                asset = asset,
                versionCode = 42,
                mirror = MirrorPreferences(githubMirror = GitHubMirrorStrategy.DIRECT),
                onProgress = {},
            )
            null
        } catch (ex: AppUpdateException) {
            ex
        }
        assertNotNull(error)
        assertEquals(AppUpdateErrorCategory.VERIFICATION_FAILED, error?.category)
    }

    @Test
    fun `downloadApk classifies truncated EOF as NETWORK and preserves part file for resume`() = runTest {
        val updatesDir = temporaryFolder.newFolder("updates-truncated")
        val fullPayload = "sona-complete-apk-payload-0123456789".toByteArray()
        val sha = sha256Hex(fullPayload)
        val asset = AppApkAsset(
            abi = "arm64-v8a",
            url = "https://github.com/AirSodaz/sona/releases/download/v1.2.4/app.apk",
            sha256 = sha,
            sizeBytes = fullPayload.size.toLong(),
        )
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = updatesDir,
            connectionFactory = { url ->
                FakeConnection(
                    url = url,
                    response = fullPayload.copyOfRange(0, 12),
                    contentLengthHeader = fullPayload.size.toString(),
                )
            },
            ioDispatcher = StandardTestDispatcher(testScheduler),
        )

        val error = try {
            adapter.downloadApk(
                asset = asset,
                versionCode = 42,
                mirror = MirrorPreferences(githubMirror = GitHubMirrorStrategy.DIRECT),
                onProgress = {},
            )
            null
        } catch (ex: AppUpdateException) {
            ex
        }

        assertNotNull(error)
        assertEquals(AppUpdateErrorCategory.NETWORK, error?.category)
        val partFile = File(updatesDir, "sona-update-42-arm64-v8a.apk.part")
        assertTrue(partFile.isFile)
        assertEquals(12L, partFile.length())
    }

    @Test
    fun `downloadApk restarts from byte zero when HTTP 206 Content-Range mismatches offset`() = runTest {
        val updatesDir = temporaryFolder.newFolder("updates-bad-206")
        val payload = "sona-full-apk-payload-abcdef".toByteArray()
        val sha = sha256Hex(payload)
        File(updatesDir, "sona-update-42-arm64-v8a.apk.part").writeBytes(payload.copyOfRange(0, 8))
        val rangeHeaders = mutableListOf<String?>()
        var attempt = 0
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = updatesDir,
            connectionFactory = { url ->
                attempt += 1
                if (attempt == 1) {
                    FakeConnection(
                        url = url,
                        response = payload,
                        responseCodeValue = HttpURLConnection.HTTP_PARTIAL,
                        contentLengthHeader = payload.size.toString(),
                        headersMap = mapOf("Content-Range" to "bytes 0-${payload.size - 1}/${payload.size}"),
                        onConnect = { headers -> rangeHeaders += headers["Range"] },
                    )
                } else {
                    FakeConnection(
                        url = url,
                        response = payload,
                        responseCodeValue = HttpURLConnection.HTTP_OK,
                        contentLengthHeader = payload.size.toString(),
                        onConnect = { headers -> rangeHeaders += headers["Range"] },
                    )
                }
            },
            ioDispatcher = StandardTestDispatcher(testScheduler),
        )

        val path = adapter.downloadApk(
            asset = AppApkAsset(
                abi = "arm64-v8a",
                url = "https://github.com/AirSodaz/sona/releases/download/v1.2.4/app.apk",
                sha256 = sha,
                sizeBytes = payload.size.toLong(),
            ),
            versionCode = 42,
            mirror = MirrorPreferences(githubMirror = GitHubMirrorStrategy.DIRECT),
            onProgress = {},
        )

        assertEquals(listOf("bytes=8-", null), rangeHeaders)
        assertEquals(payload.toList(), File(path).readBytes().toList())
    }

    @Test
    fun `cleanupStaleUpdates preserves newer version part file, cleans orphan tmp, and clearCachedUpdates reports freed bytes`() = runTest {
        val updatesDir = temporaryFolder.newFolder("updates-cleanup-parts")
        val payload42 = "sona-v42-payload".toByteArray()
        val sha42 = sha256Hex(payload42)
        val asset42 = AppApkAsset(
            abi = "arm64-v8a",
            url = "https://github.com/AirSodaz/sona/releases/download/v1.2.4/app.apk",
            sha256 = sha42,
            sizeBytes = payload42.size.toLong(),
        )
        val release42 = AppReleaseInfo(
            versionName = "1.2.4",
            versionCode = 42,
            channel = AppUpdateChannel.STABLE,
            releasePageUrl = "https://github.com/AirSodaz/sona/releases/latest",
            assets = mapOf("arm64-v8a" to asset42),
        )
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = updatesDir,
            connectionFactory = { url ->
                FakeConnection(
                    url = url,
                    response = payload42,
                    contentLengthHeader = payload42.size.toString(),
                )
            },
            ioDispatcher = StandardTestDispatcher(testScheduler),
        )

        val apk42Path = adapter.downloadApk(
            release = release42,
            asset = asset42,
            mirror = MirrorPreferences(githubMirror = GitHubMirrorStrategy.DIRECT),
            onProgress = {},
        )
        val newerPart = File(updatesDir, "sona-update-43-arm64-v8a.apk.part").apply { writeBytes("partial".toByteArray()) }
        val stalePart = File(updatesDir, "sona-update-41-arm64-v8a.apk.part").apply { writeBytes("stale".toByteArray()) }
        val orphanTmp = File(updatesDir, "${AndroidAppUpdateAdapter.STAGED_METADATA_FILE}.tmp").apply { writeText("tmp") }

        adapter.cleanupStaleUpdates(currentVersionCode = 41)

        assertTrue(File(apk42Path).isFile)
        assertTrue(newerPart.isFile)
        assertFalse(stalePart.exists())
        assertFalse(orphanTmp.exists())

        val freed = adapter.clearCachedUpdates()
        assertTrue(freed > payload42.size.toLong())
        assertTrue(updatesDir.listFiles().orEmpty().isEmpty())
    }

    @Test
    fun `cleanupStaleUpdates skips active download part file`() = runTest {
        val updatesDir = temporaryFolder.newFolder("updates-active-part")
        val payload = "active-download-bytes".toByteArray()
        val sha = sha256Hex(payload)
        val streamStarted = CompletableDeferred<Unit>()
        val releaseStream = CompletableDeferred<Unit>()
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = updatesDir,
            connectionFactory = { url ->
                object : HttpURLConnection(url) {
                    override fun connect() = Unit
                    override fun disconnect() = Unit
                    override fun usingProxy() = false
                    override fun getResponseCode() = HTTP_OK
                    override fun getHeaderField(name: String?): String? =
                        if (name.equals("Content-Length", ignoreCase = true)) payload.size.toString() else null
                    override fun getInputStream() = object : java.io.InputStream() {
                        private var index = 0
                        override fun read(): Int {
                            if (index == 1) {
                                streamStarted.complete(Unit)
                                while (!releaseStream.isCompleted) {
                                    Thread.sleep(5)
                                }
                            }
                            return if (index < payload.size) payload[index++].toInt() and 0xFF else -1
                        }
                    }
                }
            },
            ioDispatcher = kotlinx.coroutines.Dispatchers.IO,
        )

        val asset = AppApkAsset(
            abi = "arm64-v8a",
            url = "https://github.com/AirSodaz/sona/releases/download/v1.2.5/app.apk",
            sha256 = sha,
            sizeBytes = payload.size.toLong(),
        )
        val downloadJob = async {
            adapter.downloadApk(
                asset = asset,
                versionCode = 43,
                mirror = MirrorPreferences(githubMirror = GitHubMirrorStrategy.DIRECT),
                onProgress = {},
            )
        }
        streamStarted.await()
        // Even if currentVersionCode >= 43, an in-flight active download file must not be deleted mid-write.
        adapter.cleanupStaleUpdates(currentVersionCode = 50)
        assertTrue(File(updatesDir, "sona-update-43-arm64-v8a.apk.part").isFile)

        releaseStream.complete(Unit)
        val finalPath = downloadJob.await()
        assertEquals(payload.toList(), File(finalPath).readBytes().toList())
    }

    private class FakeConnection(
        url: URL,
        private val response: ByteArray,
        private val responseCodeValue: Int = HTTP_OK,
        private val contentLengthHeader: String? = null,
        private val headersMap: Map<String, String> = emptyMap(),
        private val onConnect: ((Map<String, String>) -> Unit)? = null,
    ) : HttpURLConnection(url) {
        private val headers = mutableMapOf<String, String>()

        override fun setRequestProperty(key: String?, value: String?) {
            if (key != null && value != null) {
                headers[key] = value
            }
            super.setRequestProperty(key, value)
        }

        override fun connect() = Unit
        override fun disconnect() = Unit
        override fun usingProxy(): Boolean = false
        override fun getResponseCode(): Int {
            onConnect?.invoke(headers)
            return responseCodeValue
        }

        override fun getHeaderField(name: String?): String? {
            if (name == null) return null
            if (name.equals("Content-Length", ignoreCase = true)) return contentLengthHeader
            return headersMap.entries.firstOrNull { it.key.equals(name, ignoreCase = true) }?.value
        }

        override fun getInputStream() = ByteArrayInputStream(response)
    }

    companion object {
        private fun sha256Hex(bytes: ByteArray): String =
            MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

        private fun manifest(
            schemaVersion: Int = 1,
            channel: String = "stable",
            versionName: String = "1.2.4",
            versionCode: Int = 42,
            pubDate: String? = null,
            notes: String? = null,
            signing: String? = null,
            armUrl: String? = null,
            armSha: String? = null,
            armSize: Long? = null,
        ): String {
            val fields = mutableListOf(
                """"schemaVersion": $schemaVersion""",
                """"channel": "$channel"""",
                """"versionName": "$versionName"""",
                """"versionCode": $versionCode""",
            )
            pubDate?.let { fields += """"pubDate": "$it"""" }
            notes?.let { fields += """"notes": "$it"""" }
            signing?.let { fields += """"signing": "$it"""" }
            if (armUrl != null && armSha != null && armSize != null) {
                fields += """
                    "assets": {
                      "arm64-v8a": {
                        "url": "$armUrl",
                        "sha256": "$armSha",
                        "sizeBytes": $armSize
                      }
                    }
                """.trimIndent()
            }
            return "{\n${fields.joinToString(",\n")}\n}"
        }
    }
}
