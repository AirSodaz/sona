package com.sona.android.application.settings

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class GeneralSettingsTest {
    @Test
    fun `mirror resolution orders GitHub candidates according to strategy`() {
        val url = "https://github.com/AirSodaz/sona/releases/latest/download/android-update.json"

        assertEquals(
            listOf(
                url,
                "https://gh-proxy.org/$url",
                "https://ghproxy.net/$url",
            ),
            DownloadUrlResolver.candidatesForGitHubUrl(url, DownloadMirror.AUTO),
        )
        assertEquals(
            listOf(url),
            DownloadUrlResolver.candidatesForGitHubUrl(url, DownloadMirror.DIRECT),
        )
        assertEquals(
            listOf(
                "https://gh-proxy.org/$url",
                url,
                "https://ghproxy.net/$url",
            ),
            DownloadUrlResolver.candidatesForGitHubUrl(url, DownloadMirror.GH_PROXY),
        )
        assertEquals(
            listOf(
                "https://ghproxy.net/$url",
                url,
                "https://gh-proxy.org/$url",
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
                "https://gh-proxy.org/$ghUrl",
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
    fun `custom mirror URL normalization accepts valid http and https origins`() {
        assertEquals(
            "https://hf.example.com",
            DownloadUrlResolver.normalizeCustomHuggingFaceMirrorOrigin("HTTPS://hf.example.com/"),
        )
        assertEquals(
            "https://gh.example.com/",
            DownloadUrlResolver.normalizeCustomGitHubMirrorPrefix("HTTPS://gh.example.com"),
        )
        assertEquals(
            null,
            DownloadUrlResolver.normalizeCustomGitHubMirrorPrefix("http://gh.example.com"),
        )
        assertEquals(
            null,
            DownloadUrlResolver.normalizeCustomHuggingFaceMirrorOrigin("http://hf.example.com"),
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
        assertEquals(MeteredDownloadPolicy.BLOCK, MeteredDownloadPolicy.fromWireValue("block"))
        assertEquals(MeteredDownloadPolicy.ASK, MeteredDownloadPolicy.fromWireValue("unknown"))
        assertEquals(AppLogLevel.WARN, AppLogLevel.fromWireValue("WARN"))
        assertEquals(AppLogLevel.INFO, AppLogLevel.fromWireValue("invalid"))
    }
}
