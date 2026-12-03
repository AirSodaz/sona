package com.sona.android.adapters.uniffi.settings

import com.sona.android.application.settings.NetworkProxyConfig
import com.sona.android.application.settings.NetworkProxyMode
import org.junit.Assert.assertEquals
import org.junit.Test

class UniffiNetworkProxyAdapterTest {
    @Test
    fun `resolveSystemProxy maps Android ProxyInfo into custom proxy`() {
        val resolved = UniffiNetworkProxyAdapter.resolveSystemProxy(
            proxyInfoHost = "192.168.10.2",
            proxyInfoPort = 7890,
            propertyLookup = { null },
        )

        assertEquals(NetworkProxyMode.CUSTOM, resolved.mode)
        assertEquals("http://192.168.10.2:7890", resolved.url)
    }

    @Test
    fun `resolveSystemProxy falls back to JVM proxy properties and Direct when absent`() {
        val fromProps = UniffiNetworkProxyAdapter.resolveSystemProxy(
            propertyLookup = { key ->
                when (key) {
                    "https.proxyHost" -> "::1"
                    "https.proxyPort" -> "8443"
                    else -> null
                }
            },
        )
        assertEquals(NetworkProxyMode.CUSTOM, fromProps.mode)
        assertEquals("https://[::1]:8443", fromProps.url)

        val direct = UniffiNetworkProxyAdapter.resolveSystemProxy(
            propertyLookup = { null },
        )
        assertEquals(NetworkProxyMode.DIRECT, direct.mode)
    }

    @Test
    fun `resolveEffectiveProxy normalizes custom proxy URLs and leaves Direct unchanged`() {
        val custom = UniffiNetworkProxyAdapter.resolveEffectiveProxy(
            NetworkProxyConfig(
                mode = NetworkProxyMode.CUSTOM,
                url = "http://user:pass@127.0.0.1:7890/",
            ),
        )
        assertEquals(NetworkProxyMode.CUSTOM, custom.mode)
        assertEquals("http://127.0.0.1:7890", custom.url)
        assertEquals("user", custom.username)
        assertEquals("pass", custom.password)

        val direct = UniffiNetworkProxyAdapter.resolveEffectiveProxy(
            NetworkProxyConfig(mode = NetworkProxyMode.DIRECT),
        )
        assertEquals(NetworkProxyMode.DIRECT, direct.mode)
    }
}
