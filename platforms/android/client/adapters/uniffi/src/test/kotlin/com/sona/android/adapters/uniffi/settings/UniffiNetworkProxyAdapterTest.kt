package com.sona.android.adapters.uniffi.settings

import com.sona.android.application.settings.DEFAULT_PROXY_BYPASS
import com.sona.android.application.settings.NetworkProxyConfig
import com.sona.android.application.settings.NetworkProxyMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class UniffiNetworkProxyAdapterTest {
    @Test
    fun `resolveSystemProxy maps Android ProxyInfo and exclusions into custom proxy`() {
        val resolved = UniffiNetworkProxyAdapter.resolveSystemProxy(
            fallbackBypass = DEFAULT_PROXY_BYPASS,
            proxyInfoHost = "192.168.10.2",
            proxyInfoPort = 7890,
            proxyInfoExclusionList = listOf("corp.internal", "10.0.0.0/8"),
            propertyLookup = { null },
        )

        assertEquals(NetworkProxyMode.CUSTOM, resolved.mode)
        assertEquals("http://192.168.10.2:7890", resolved.url)
        assertTrue(resolved.bypass.contains("corp.internal"))
        assertTrue(resolved.bypass.contains("10.0.0.0/8"))
    }

    @Test
    fun `resolveSystemProxy falls back to JVM proxy properties and Direct when absent`() {
        val fromProps = UniffiNetworkProxyAdapter.resolveSystemProxy(
            fallbackBypass = DEFAULT_PROXY_BYPASS,
            propertyLookup = { key ->
                when (key) {
                    "https.proxyHost" -> "::1"
                    "https.proxyPort" -> "8443"
                    "http.nonProxyHosts" -> "localhost|*.corp.example"
                    else -> null
                }
            },
        )
        assertEquals(NetworkProxyMode.CUSTOM, fromProps.mode)
        assertEquals("https://[::1]:8443", fromProps.url)
        assertTrue(fromProps.bypass.contains("*.corp.example"))

        val direct = UniffiNetworkProxyAdapter.resolveSystemProxy(
            fallbackBypass = DEFAULT_PROXY_BYPASS,
            propertyLookup = { null },
        )
        assertEquals(NetworkProxyMode.DIRECT, direct.mode)
        assertEquals(DEFAULT_PROXY_BYPASS, direct.bypass)
    }

    @Test
    fun `resolveEffectiveProxy normalizes custom proxy URLs and leaves Direct unchanged`() {
        val custom = UniffiNetworkProxyAdapter.resolveEffectiveProxy(
            NetworkProxyConfig(
                mode = NetworkProxyMode.CUSTOM,
                url = "http://user:pass@127.0.0.1:7890/",
                bypass = "",
            ),
        )
        assertEquals(NetworkProxyMode.CUSTOM, custom.mode)
        assertEquals("http://127.0.0.1:7890", custom.url)
        assertEquals("user", custom.username)
        assertEquals("pass", custom.password)
        assertEquals(DEFAULT_PROXY_BYPASS, custom.bypass)

        val direct = UniffiNetworkProxyAdapter.resolveEffectiveProxy(
            NetworkProxyConfig(mode = NetworkProxyMode.DIRECT, bypass = "example.com"),
        )
        assertEquals(NetworkProxyMode.DIRECT, direct.mode)
        assertEquals("example.com", direct.bypass)
    }
}
