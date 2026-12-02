package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.StreamingProviderProfile
import com.sona.android.application.recording.UnsupportedStreamingProviderException
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class UniffiStreamingProviderCatalogAdapterTest {
    @Test
    fun `loads the typed Volcengine profile from the UniFFI manifest defaults`() = runTest {
        val bindings = FakeProviderBindings()
        val adapter = UniffiStreamingProviderCatalogAdapter(bindings)

        val profile = adapter.loadStreamingProfile("volcengine-doubao")

        assertEquals(
            StreamingProviderProfile(
                providerId = "volcengine-doubao",
                profileId = "volcengine-doubao-default",
                streamingEndpoint = "wss://stream.example",
                streamingResourceId = "stream-resource",
            ),
            profile,
        )
        assertEquals(listOf("volcengine-doubao"), bindings.providerIds)
        assertEquals(listOf("{\"streamingEndpoint\":\"wss://stream\"}"), bindings.configJson)
    }

    @Test
    fun `loads generic non-volcengine streaming profile with defaults and model override`() = runTest {
        val bindings = FakeProviderBindings().apply {
            manifest = UniffiStreamingProviderManifest(
                providerId = "deepgram",
                profileId = "deepgram-default",
                defaultsJson = "{\"streamingEndpoint\":\"wss://api.deepgram.com/v1/listen\",\"model\":\"nova-3\"}",
                streamingSupported = true,
            )
        }
        val adapter = UniffiStreamingProviderCatalogAdapter(bindings)

        val profile = adapter.loadStreamingProfile("deepgram", modelId = "nova-2")

        assertEquals(
            StreamingProviderProfile(
                providerId = "deepgram",
                profileId = "deepgram-default",
                streamingEndpoint = "wss://api.deepgram.com/v1/listen",
                streamingResourceId = "",
                modelId = "nova-2",
            ),
            profile,
        )
    }

    @Test
    fun `missing or explicitly disabled providers are rejected`() {
        val missing = FakeProviderBindings().apply { manifest = null }
        assertThrows(IllegalStateException::class.java) {
            kotlinx.coroutines.test.runTest {
                UniffiStreamingProviderCatalogAdapter(missing)
                    .loadStreamingProfile("volcengine-doubao")
            }
        }

        val disabled = FakeProviderBindings().apply {
            manifest = manifest?.copy(streamingSupported = false)
        }
        assertThrows(UnsupportedStreamingProviderException::class.java) {
            kotlinx.coroutines.test.runTest {
                UniffiStreamingProviderCatalogAdapter(disabled)
                    .loadStreamingProfile("volcengine-doubao")
            }
        }
    }

    private class FakeProviderBindings : UniffiProviderBindings {
        val providerIds = mutableListOf<String>()
        val configJson = mutableListOf<String>()
        var manifest: UniffiStreamingProviderManifest? = UniffiStreamingProviderManifest(
            providerId = "volcengine-doubao",
            profileId = "volcengine-doubao-default",
            defaultsJson = "{\"streamingEndpoint\":\"wss://stream\"}",
            streamingSupported = true,
        )

        override fun findProvider(providerId: String): UniffiStreamingProviderManifest? {
            providerIds += providerId
            return manifest
        }

        override fun parseVolcengineConfig(configJson: String): UniffiVolcengineStreamingConfig {
            this.configJson += configJson
            return UniffiVolcengineStreamingConfig(
                streamingEndpoint = "wss://stream.example",
                streamingResourceId = "stream-resource",
            )
        }
    }
}
