package com.sona.android.adapters.uniffi.settings

import android.util.Log
import com.sona.android.adapters.uniffi.recording.toFfi
import com.sona.android.application.settings.NetworkProxyConfig
import com.sona.android.application.settings.NetworkProxyMode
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
        private const val TAG = "UniffiNetworkProxy"

        fun applyGlobalProxy(proxy: NetworkProxyConfig) {
            if (proxy.mode == NetworkProxyMode.CUSTOM && proxy.url.isBlank()) {
                Log.w(TAG, "Skipping global proxy update: custom proxy mode has empty URL")
                return
            }
            runCatching {
                setGlobalNetworkProxy(proxy.toFfi())
            }.onFailure { error ->
                Log.w(TAG, "Failed to apply global network proxy: ${error.message}")
            }
        }
    }
}
