package com.sona.android.application.settings

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class GeneralSettingsTest {
    @Test
    fun `mirror resolution orders GitHub candidates according to strategy`() {
        val url = "https://github.com/AirSodaz/sona/releases/latest/download/android-update.json"

        assertEquals(
            listOf(
                url,
                "https://ghproxy.net/$url",
                "https://mirror.ghproxy.com/$url",
            ),
            DownloadUrlResolver.candidatesForGitHubUrl(url, DownloadMirror.AUTO),
        )
        assertEquals(
            listOf(url),
            DownloadUrlResolver.candidatesForGitHubUrl(url, DownloadMirror.DIRECT),
        )
        assertEquals(
            listOf(
                "https://mirror.ghproxy.com/$url",
                url,
                "https://ghproxy.net/$url",
            ),
            DownloadUrlResolver.candidatesForGitHubUrl(url, DownloadMirror.GH_PROXY),
        )
        assertEquals(
            listOf(
                "https://ghproxy.net/$url",
                url,
                "https://mirror.ghproxy.com/$url",
            ),
            DownloadUrlResolver.candidatesForGitHubUrl(url, DownloadMirror.GH_NET),
        )
    }

    @Test
    fun `split GitHub and Hugging Face strategies support custom mirror URLs cleanly`() {
        val ghUrl = "https://github.com/AirSodaz/sona/releases/download/v1.0.0/model.onnx"
        val hfUrl = "https://huggingface.co/ggml-org/model/resolve/main/model.gguf?download=true"

        val prefs = MirrorPreferences(
            githubMirror = GitHubMirrorStrategy.CUSTOM,
            githubCustomMirrorUrl = "https://gh.example.com",
            huggingfaceMirror = HuggingFaceMirrorStrategy.CUSTOM,
            huggingfaceCustomMirrorUrl = "https://hf.example.com/",
        )

        assertEquals(
            listOf(
                "https://gh.example.com/$ghUrl",
                ghUrl,
                "https://ghproxy.net/$ghUrl",
            ),
            DownloadUrlResolver.candidatesForUrl(ghUrl, prefs),
        )
        assertEquals(
            listOf(
                "https://hf.example.com/ggml-org/model/resolve/main/model.gguf?download=true",
                hfUrl,
                "https://hf-mirror.com/ggml-org/model/resolve/main/model.gguf?download=true",
            ),
            DownloadUrlResolver.candidatesForUrl(hfUrl, prefs),
        )
    }

    @Test
    fun `proxy URL validation and bypass matching handle schemes, loopback, and wildcards`() {
        val http = DownloadUrlResolver.parseProxyUrl("127.0.0.1:7890")
        assertNotNull(http)
        assertEquals("http://127.0.0.1:7890", http?.normalizedUrl)

        val socks = DownloadUrlResolver.parseProxyUrl("socks5://[::1]:1080")
        assertNotNull(socks)
        assertEquals("socks5", socks?.scheme)
        assertEquals("::1", socks?.host)
        assertEquals(1080, socks?.port)

        assertNull(DownloadUrlResolver.parseProxyUrl("ftp://127.0.0.1:21"))
        assertFalse(DownloadUrlResolver.isValidProxyUrl("127.0.0.1"))

        assertTrue(DownloadUrlResolver.shouldBypassHost("localhost", ""))
        assertTrue(DownloadUrlResolver.shouldBypassHost("sub.localhost", ""))
        assertTrue(DownloadUrlResolver.shouldBypassHost("127.0.0.1", ""))
        assertTrue(DownloadUrlResolver.shouldBypassHost("api.internal.example", "*.internal.example"))
        assertTrue(DownloadUrlResolver.shouldBypassHost("192.168.1.42", "192.168.0.0/16"))
        assertTrue(DownloadUrlResolver.shouldBypassHost("10.20.30.40", "10.*"))
        assertTrue(DownloadUrlResolver.shouldBypassHost("api.corp.local", "corp.local"))
        assertFalse(DownloadUrlResolver.shouldBypassHost("github.com", "*.internal.example,192.168.0.0/16"))
        assertEquals(
            "https://hf.example.com",
            DownloadUrlResolver.normalizeCustomHuggingFaceMirrorOrigin("HTTPS://hf.example.com/"),
        )
    }

    @Test
    fun `log level priority filtering enforces threshold`() {
        assertTrue(AppLogLevel.INFO.allows(AppLogLevel.INFO))
        assertTrue(AppLogLevel.INFO.allows(AppLogLevel.ERROR))
        assertFalse(AppLogLevel.INFO.allows(AppLogLevel.DEBUG))
        assertTrue(AppLogLevel.TRACE.allows(AppLogLevel.DEBUG))
    }

    @Test
    fun `wire values parse safely with fallback`() {
        assertEquals(DownloadMirror.GH_NET, DownloadMirror.fromWireValue("ghnet"))
        assertEquals(DownloadMirror.AUTO, DownloadMirror.fromWireValue("unknown"))
        assertEquals(GitHubMirrorStrategy.CUSTOM, GitHubMirrorStrategy.fromWireValue("custom"))
        assertEquals(HuggingFaceMirrorStrategy.HF_MIRROR, HuggingFaceMirrorStrategy.fromWireValue("hf-mirror"))
        assertEquals(NetworkProxyMode.CUSTOM, NetworkProxyMode.fromWireValue("custom"))
        assertEquals(MeteredDownloadPolicy.BLOCK, MeteredDownloadPolicy.fromWireValue("block"))
        assertEquals(MeteredDownloadPolicy.ASK, MeteredDownloadPolicy.fromWireValue("unknown"))
        assertEquals(AppLogLevel.WARN, AppLogLevel.fromWireValue("WARN"))
        assertEquals(AppLogLevel.INFO, AppLogLevel.fromWireValue("invalid"))
    }

    @Test
    fun `proxy URL parsing rejects unbracketed IPv6, whitespace, and extracts embedded credentials`() {
        assertNull(DownloadUrlResolver.parseProxyUrl("http://2001:db8::1:7890"))
        assertNull(DownloadUrlResolver.parseProxyUrl("http://[localhost]:7890"))
        assertNull(DownloadUrlResolver.parseProxyUrl("http://127.0.0.1:7890/bad path"))
        assertNull(DownloadUrlResolver.parseProxyUrl("http://127.0.0.1:7890\u0007"))

        val parsed = DownloadUrlResolver.parseProxyUrl("http://alice%2B1:sec%40ret@127.0.0.1:7890")
        assertNotNull(parsed)
        assertEquals("http://127.0.0.1:7890", parsed?.normalizedUrl)
        assertEquals("alice+1", parsed?.username)
        assertEquals("sec@ret", parsed?.password)

        val stored = NetworkProxyConfig(
            mode = NetworkProxyMode.CUSTOM,
            url = "http://alice:secret@[::1]:7890/",
            bypass = "",
        ).normalizedForStorage()
        assertEquals("http://[::1]:7890", stored.url)
        assertEquals("alice", stored.username)
        assertEquals("secret", stored.password)
        assertEquals(DEFAULT_PROXY_BYPASS, stored.bypass)
    }

    @Test
    fun `default proxy bypass covers private LAN ranges and local domains`() {
        assertTrue(DownloadUrlResolver.shouldBypassHost("10.0.0.5", DEFAULT_PROXY_BYPASS))
        assertTrue(DownloadUrlResolver.shouldBypassHost("172.16.4.2", DEFAULT_PROXY_BYPASS))
        assertTrue(DownloadUrlResolver.shouldBypassHost("192.168.1.100", DEFAULT_PROXY_BYPASS))
        assertTrue(DownloadUrlResolver.shouldBypassHost("169.254.1.9", DEFAULT_PROXY_BYPASS))
        assertTrue(DownloadUrlResolver.shouldBypassHost("nas.local", DEFAULT_PROXY_BYPASS))
        assertFalse(DownloadUrlResolver.shouldBypassHost("api.github.com", DEFAULT_PROXY_BYPASS))
    }
}
