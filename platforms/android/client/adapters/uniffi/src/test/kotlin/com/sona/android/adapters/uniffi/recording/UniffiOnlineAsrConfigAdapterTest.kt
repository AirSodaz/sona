package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.OnlineAsrProviderConfig
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class UniffiOnlineAsrConfigAdapterTest {
    @Test
    fun `loads and updates asr online provider configs while preserving unrelated app config sections`() =
        runTest {
            var storedJson: String? = """
            {
              "sona-config": {
                "configVersion": 7,
                "appearance": { "theme": "dark" },
                "asr": {
                  "selections": {
                    "live": { "mode": "online", "providerId": "volcengine-doubao" },
                    "caption": { "mode": "local" },
                    "voiceTyping": { "mode": "local" },
                    "batch": { "mode": "online", "providerId": "groq-whisper" }
                  },
                  "providers": {
                    "online": {
                      "groq-whisper": {
                        "model": "whisper-large-v3",
                        "addedModels": ["whisper-large-v3"]
                      }
                    }
                  }
                }
              }
            }
            """.trimIndent()
            var localChanges = 0

            val adapter = UniffiOnlineAsrConfigAdapter(
                appDataDir = "/data/app",
                onLocalChange = { localChanges += 1 },
                bindings = object : UniffiAppConfigBindings {
                    override fun loadConfigJson(appDataDir: String): String? = storedJson
                    override fun saveConfigJson(appDataDir: String, configJson: String) {
                        storedJson = configJson
                    }
                },
            )

            val initial = adapter.configsByProvider.first()
            assertEquals("whisper-large-v3", initial["groq-whisper"]?.model)
            assertEquals(listOf("whisper-large-v3"), initial["groq-whisper"]?.addedModels)

            adapter.updateProviderConfig("openai-whisper") { existing ->
                existing.copy(
                    model = "whisper-1",
                    batchEndpoint = "https://proxy.example/audio/transcriptions",
                    addedModels = listOf("whisper-1"),
                    extraFields = mapOf("apiKey" to "must-never-persist"),
                )
            }

            assertEquals(1, localChanges)
            val savedConfig = recordingJson.parseToJsonElement(checkNotNull(storedJson))
                .jsonObject
                .getValue("sona-config")
                .jsonObject
            assertEquals("dark", savedConfig.getValue("appearance").jsonObject.getValue("theme").jsonPrimitive.content)
            val onlineMap = savedConfig
                .getValue("asr").jsonObject
                .getValue("providers").jsonObject
                .getValue("online").jsonObject
            assertTrue(onlineMap.containsKey("groq-whisper"))
            val openAi = onlineMap.getValue("openai-whisper").jsonObject
            assertEquals("whisper-1", openAi.getValue("model").jsonPrimitive.content)
            assertEquals(
                listOf("whisper-1"),
                openAi.getValue("addedModels").jsonArray.map { it.jsonPrimitive.content },
            )
            assertFalse(openAi.containsKey("apiKey"))
        }

    @Test
    fun `refreshFromStore publishes configs synced from another device`() = runTest {
        var storedJson: String? = null
        val adapter = UniffiOnlineAsrConfigAdapter(
            appDataDir = "/data/app",
            onLocalChange = {},
            bindings = object : UniffiAppConfigBindings {
                override fun loadConfigJson(appDataDir: String): String? = storedJson
                override fun saveConfigJson(appDataDir: String, configJson: String) {
                    storedJson = configJson
                }
            },
        )

        assertEquals(emptyMap<String, OnlineAsrProviderConfig>(), adapter.loadAll())

        storedJson = """
        {
          "asr": {
            "selections": {
              "live": { "mode": "local" },
              "caption": { "mode": "local" },
              "voiceTyping": { "mode": "local" },
              "batch": { "mode": "local" }
            },
            "providers": {
              "online": {
                "deepgram": {
                  "model": "nova-3",
                  "addedModels": ["nova-3"]
                }
              }
            }
          }
        }
        """.trimIndent()
        adapter.refreshFromStore()

        val refreshed = adapter.configsByProvider.first()
        assertEquals("nova-3", refreshed["deepgram"]?.model)
        assertEquals(listOf("nova-3"), refreshed["deepgram"]?.addedModels)
    }
}
