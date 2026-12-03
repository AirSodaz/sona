package com.sona.android.adapters.android.settings

import com.sona.android.application.settings.AppApkAsset
import com.sona.android.application.settings.AppUpdateChannel
import com.sona.android.application.settings.AppUpdateDownloadProgress
import com.sona.android.application.settings.AppUpdateDownloadStage
import com.sona.android.application.settings.AppUpdateErrorCategory
import com.sona.android.application.settings.AppUpdateException
import com.sona.android.application.settings.DownloadMirror
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.MirrorPreferences
import com.sona.android.application.settings.NetworkProxyConfig
import com.sona.android.application.settings.NetworkProxyMode
import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.URL
import java.security.MessageDigest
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
            NetworkProxyConfig(),
        )
        val nightly = adapter.latestRelease(
            AppUpdateChannel.NIGHTLY,
            DownloadMirror.DIRECT.toMirrorPreferences(),
            NetworkProxyConfig(),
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
                if (!url.toString().startsWith("https://ghproxy.net/")) {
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
            NetworkProxyConfig(),
        )
        assertEquals("1.2.4", release.versionName)
        assertEquals(2, requestedUrls.size)
        assertTrue(requestedUrls[1].startsWith("https://ghproxy.net/"))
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
            NetworkProxyConfig(),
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
                NetworkProxyConfig(),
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
            NetworkProxyConfig(),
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
            NetworkProxyConfig(),
        )
    }

    @Test
    fun `resolveJavaNetProxy handles system, direct, SOCKS5, HTTP, and built-in bypass rules`() {
        val githubUrl = URL("https://github.com/AirSodaz/sona/releases/latest/download/android-update.json")
        val localhostUrl = URL("https://localhost/android-update.json")
        val lanUrl = URL("https://192.168.1.20/android-update.json")
        val localMdnsUrl = URL("https://nas.local/android-update.json")

        assertNull(resolveJavaNetProxy(githubUrl, NetworkProxyConfig(mode = NetworkProxyMode.SYSTEM)))
        assertEquals(
            Proxy.NO_PROXY,
            resolveJavaNetProxy(githubUrl, NetworkProxyConfig(mode = NetworkProxyMode.DIRECT)),
        )

        val unbypassedSocks = resolveJavaNetProxy(
            githubUrl,
            NetworkProxyConfig(mode = NetworkProxyMode.CUSTOM, url = "socks5://127.0.0.1:1080"),
        )
        assertEquals(Proxy.Type.SOCKS, unbypassedSocks?.type())
        assertEquals(InetSocketAddress("127.0.0.1", 1080), unbypassedSocks?.address())
        assertEquals(
            Proxy.NO_PROXY,
            resolveJavaNetProxy(
                localhostUrl,
                NetworkProxyConfig(mode = NetworkProxyMode.CUSTOM, url = "http://127.0.0.1:7890"),
            ),
        )
        assertEquals(
            Proxy.NO_PROXY,
            resolveJavaNetProxy(
                lanUrl,
                NetworkProxyConfig(mode = NetworkProxyMode.CUSTOM, url = "http://127.0.0.1:7890"),
            ),
        )
        assertEquals(
            Proxy.NO_PROXY,
            resolveJavaNetProxy(
                localMdnsUrl,
                NetworkProxyConfig(mode = NetworkProxyMode.CUSTOM, url = "http://127.0.0.1:7890"),
            ),
        )
    }

    @Test
    fun `manifest fetch omits Proxy-Authorization header when host matches built-in LAN bypass`() = runTest {
        val capturedHeaders = mutableListOf<Map<String, String>>()
        val dispatcher = StandardTestDispatcher(testScheduler)
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = temporaryFolder.newFolder("updates-bypass-auth"),
            connectionFactory = { url, _ ->
                FakeConnection(
                    url = url,
                    response = manifest().toByteArray(),
                    onConnect = { headers -> capturedHeaders += headers.toMap() },
                )
            },
            ioDispatcher = dispatcher,
        )

        val method = AndroidAppUpdateAdapter::class.java.getDeclaredMethod(
            "fetchManifestUtf8",
            String::class.java,
            NetworkProxyConfig::class.java,
        )
        method.isAccessible = true
        method.invoke(
            adapter,
            "https://nas.local/android-update.json",
            NetworkProxyConfig(
                mode = NetworkProxyMode.CUSTOM,
                url = "http://127.0.0.1:7890",
                username = "alice",
                password = "secret",
            ),
        )

        assertFalse(capturedHeaders.single().containsKey("Proxy-Authorization"))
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
            connectionFactory = { url, _ ->
                if (url.toString().startsWith("https://mirror.ghproxy.com/")) {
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
            proxy = NetworkProxyConfig(),
            onProgress = {},
        )

        assertEquals(goodBytes.toList(), File(downloadedPath).readBytes().toList())
        assertNull(rangeHeaders.single())
    }

    @Test
    fun `manifest fetch disables auto redirects and re-evaluates bypass per redirect hop`() = runTest {
        val capturedByHost = mutableListOf<Triple<String, Boolean, Boolean>>()
        val dispatcher = StandardTestDispatcher(testScheduler)
        val adapter = AndroidAppUpdateAdapter(
            updatesDir = temporaryFolder.newFolder("updates-redirect-bypass"),
            connectionFactory = { url ->
                if (url.host == "github.com") {
                    FakeConnection(
                        url = url,
                        response = ByteArray(0),
                        responseCodeValue = 302,
                        headersMap = mapOf("Location" to "https://cdn.internal.local/android-update.json"),
                        onConnect = { headers ->
                            capturedByHost += Triple(
                                url.host,
                                headers.containsKey("Proxy-Authorization"),
                                false,
                            )
                        },
                    )
                } else {
                    FakeConnection(
                        url = url,
                        response = manifest().toByteArray(),
                        onConnect = { headers ->
                            val resolved = resolveJavaNetProxy(
                                url,
                                NetworkProxyConfig(
                                    mode = NetworkProxyMode.CUSTOM,
                                    url = "http://127.0.0.1:7890",
                                ),
                            )
                            capturedByHost += Triple(
                                url.host,
                                headers.containsKey("Proxy-Authorization"),
                                resolved == Proxy.NO_PROXY,
                            )
                        },
                    )
                }
            },
            ioDispatcher = dispatcher,
        )

        adapter.latestRelease(
            channel = AppUpdateChannel.STABLE,
            mirror = DownloadMirror.DIRECT.toMirrorPreferences(),
            proxy = NetworkProxyConfig(
                mode = NetworkProxyMode.CUSTOM,
                url = "http://alice:secret@127.0.0.1:7890",
            ),
        )

        assertEquals(2, capturedByHost.size)
        assertTrue(capturedByHost[0].second)
        assertFalse(capturedByHost[1].second)
        assertTrue(capturedByHost[1].third)
    }

    @Test
    fun `buildProxyAuthContext extracts URL credentials and ScopedProxyAuthenticator scopes by host and port`() {
        val targetUrl = URL("https://github.com/AirSodaz/sona")
        val httpAuth = buildProxyAuthContext(
            targetUrl,
            NetworkProxyConfig(
                mode = NetworkProxyMode.CUSTOM,
                url = "http://alice:sec%40ret@127.0.0.1:7890",
            ),
        )
        assertNotNull(httpAuth)
        assertEquals("alice", httpAuth?.username)
        assertEquals("sec@ret", String(httpAuth!!.password))
        assertFalse(httpAuth.isSocks)

        val socksAuth = buildProxyAuthContext(
            targetUrl,
            NetworkProxyConfig(
                mode = NetworkProxyMode.CUSTOM,
                url = "socks5://bob:pw@127.0.0.1:1080",
            ),
        )
        assertNotNull(socksAuth)
        assertTrue(socksAuth!!.isSocks)

        assertNull(
            buildProxyAuthContext(
                URL("https://192.168.1.10/manifest.json"),
                NetworkProxyConfig(
                    mode = NetworkProxyMode.CUSTOM,
                    url = "http://alice:secret@127.0.0.1:7890",
                ),
            ),
        )

        val matched = ScopedProxyAuthenticator.withProxyAuth(httpAuth, installDefault = false) {
            ScopedProxyAuthenticator.requestPasswordAuthenticationForTest(
                host = "127.0.0.1",
                port = 7890,
                protocol = "http",
                requestorType = java.net.Authenticator.RequestorType.PROXY,
            )
        }
        assertEquals("alice", matched?.userName)

        val wrongHost = ScopedProxyAuthenticator.withProxyAuth(httpAuth, installDefault = false) {
            ScopedProxyAuthenticator.requestPasswordAuthenticationForTest(
                host = "evil.example",
                port = 7890,
                protocol = "http",
                requestorType = java.net.Authenticator.RequestorType.PROXY,
            )
        }
        assertNull(wrongHost)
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
