package com.sona.android.adapters.uniffi.settings

import com.sona.android.adapters.uniffi.recording.toFfi
import com.sona.android.application.settings.NetworkProxyConfig
import com.sona.android.application.settings.NetworkProxyTestPort
import com.sona.android.application.settings.ProxyTestResult
import uniffi.sona_uniffi_bind.setGlobalNetworkProxy
import uniffi.sona_uniffi_bind.testNetworkProxy

class UniffiNetworkProxyAdapter : NetworkProxyTestPort {
    override suspend fun testConnection(
        proxy: NetworkProxyConfig,
        targetUrl: String?,
    ): ProxyTestResult {
        val result = testNetworkProxy(proxy.toFfi(), targetUrl)
        return ProxyTestResult(
            ok = result.ok,
            latencyMs = result.latencyMs.toLong(),
            testedUrl = result.testedUrl,
            error = result.error,
        )
    }

    companion object {
        fun applyGlobalProxy(proxy: NetworkProxyConfig) {
            runCatching {
                setGlobalNetworkProxy(proxy.toFfi())
            }
        }
    }
}
