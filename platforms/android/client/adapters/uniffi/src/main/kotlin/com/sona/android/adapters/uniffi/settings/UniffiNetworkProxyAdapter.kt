package com.sona.android.adapters.uniffi.settings

import android.content.Context
import android.net.ConnectivityManager
import android.util.Log
import com.sona.android.adapters.uniffi.recording.toFfi
import com.sona.android.application.settings.NetworkProxyConfig
import com.sona.android.application.settings.NetworkProxyMode
import com.sona.android.application.settings.NetworkProxyTestPort
import com.sona.android.application.settings.ProxyTestResult
import uniffi.sona_uniffi_bind.setGlobalNetworkProxy
import uniffi.sona_uniffi_bind.testNetworkProxy

class UniffiNetworkProxyAdapter(
    context: Context? = null,
) : NetworkProxyTestPort {
    private val appContext = context?.applicationContext

    override suspend fun testConnection(
        proxy: NetworkProxyConfig,
        targetUrl: String?,
    ): ProxyTestResult {
        val effective = resolveEffectiveProxy(proxy, appContext)
        val result = testNetworkProxy(effective.toFfi(), targetUrl)
        return ProxyTestResult(
            ok = result.ok,
            latencyMs = result.latencyMs.toLong(),
            testedUrl = result.testedUrl,
            error = result.error,
        )
    }

    companion object {
        private const val TAG = "UniffiNetworkProxy"

        fun applyGlobalProxy(proxy: NetworkProxyConfig, context: Context? = null) {
            if (proxy.mode == NetworkProxyMode.CUSTOM && proxy.url.isBlank()) {
                Log.w(TAG, "Skipping global proxy update: custom proxy mode has empty URL")
                return
            }
            val effective = resolveEffectiveProxy(proxy, context)
            runCatching {
                setGlobalNetworkProxy(effective.toFfi())
            }.onFailure { error ->
                Log.w(TAG, "Failed to apply global network proxy: ${error.message}")
            }
        }

        internal fun resolveEffectiveProxy(
            proxy: NetworkProxyConfig,
            context: Context? = null,
        ): NetworkProxyConfig {
            if (proxy.mode != NetworkProxyMode.SYSTEM) {
                return proxy.normalizedForStorage()
            }
            val proxyInfo = runCatching {
                context?.applicationContext
                    ?.getSystemService(ConnectivityManager::class.java)
                    ?.defaultProxy
            }.getOrNull()
            return resolveSystemProxy(
                proxyInfoHost = proxyInfo?.host,
                proxyInfoPort = proxyInfo?.port ?: -1,
            )
        }

        internal fun resolveSystemProxy(
            proxyInfoHost: String? = null,
            proxyInfoPort: Int = -1,
            propertyLookup: (String) -> String? = System::getProperty,
        ): NetworkProxyConfig {
            val candidates = buildList {
                if (!proxyInfoHost.isNullOrBlank() && proxyInfoPort in 1..65535) {
                    add(Triple("http", proxyInfoHost.trim(), proxyInfoPort))
                }
                propertyProxyCandidate("https", "https.proxyHost", "https.proxyPort", propertyLookup)
                    ?.let(::add)
                propertyProxyCandidate("http", "http.proxyHost", "http.proxyPort", propertyLookup)
                    ?.let(::add)
                propertyProxyCandidate("socks5", "socksProxyHost", "socksProxyPort", propertyLookup)
                    ?.let(::add)
            }
            val selected = candidates.firstOrNull { (_, host, _) ->
                !host.any { it.isWhitespace() || it.isISOControl() }
            } ?: return NetworkProxyConfig(mode = NetworkProxyMode.DIRECT)

            val (scheme, rawHost, port) = selected
            val cleanHost = rawHost.trim().trimStart('[').trimEnd(']')
            val formattedHost = if (':' in cleanHost) "[$cleanHost]" else cleanHost
            return NetworkProxyConfig(
                mode = NetworkProxyMode.CUSTOM,
                url = "$scheme://$formattedHost:$port",
            )
        }

        private fun propertyProxyCandidate(
            scheme: String,
            hostProperty: String,
            portProperty: String,
            propertyLookup: (String) -> String?,
        ): Triple<String, String, Int>? {
            val host = propertyLookup(hostProperty)?.trim()?.takeIf { it.isNotEmpty() } ?: return null
            val port = propertyLookup(portProperty)?.trim()?.toIntOrNull()
                ?: when (scheme) {
                    "https" -> 443
                    "socks5" -> 1080
                    else -> 8080
                }
            if (port !in 1..65535) return null
            return Triple(scheme, host, port)
        }
    }
}
