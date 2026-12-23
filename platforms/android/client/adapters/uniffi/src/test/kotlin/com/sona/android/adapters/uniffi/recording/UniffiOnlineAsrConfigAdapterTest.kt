package com.sona.android.adapters.uniffi.recording

import com.sona.android.adapters.uniffi.config.DeviceConfigDto
import com.sona.android.adapters.uniffi.config.PortableConfigDto
import com.sona.android.adapters.uniffi.config.UniffiLayeredConfigBindings
import com.sona.android.adapters.uniffi.config.UniffiUnifiedConfigRepository
import com.sona.android.application.recording.OnlineAsrProviderConfig
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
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
                    override suspend fun saveConfigJson(appDataDir: String, configJson: String) {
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
                override suspend fun saveConfigJson(appDataDir: String, configJson: String) {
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

    @Test
    fun `updates unwrapped synced root config without wiping existing sections or wrapping in sona-config`() =
        runTest {
            var storedJson: String? = """
            {
              "language": "zh",
              "asr": {
                "selections": {
                  "live": { "engine": "local", "mode": "streaming", "modelId": null, "modelPath": "" },
                  "caption": { "engine": "local", "mode": "streaming", "modelId": null, "modelPath": "" },
                  "voiceTyping": { "engine": "local", "mode": "streaming", "modelId": null, "modelPath": "" },
                  "batch": { "engine": "local", "mode": "batch", "modelId": null, "modelPath": "" }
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

            val adapter = UniffiOnlineAsrConfigAdapter(
                appDataDir = "/data/app",
                onLocalChange = {},
                bindings = object : UniffiAppConfigBindings {
                    override fun loadConfigJson(appDataDir: String): String? = storedJson
                    override suspend fun saveConfigJson(appDataDir: String, configJson: String) {
                        storedJson = configJson
                    }
                },
            )

            adapter.updateProviderConfig("groq-whisper") { existing ->
                existing.copy(addedModels = listOf("whisper-large-v3-turbo"))
            }

            val savedRoot = recordingJson.parseToJsonElement(checkNotNull(storedJson)).jsonObject
            assertFalse(savedRoot.containsKey("sona-config"))
            assertEquals("zh", savedRoot.getValue("language").jsonPrimitive.content)
            val onlineMap = savedRoot
                .getValue("asr").jsonObject
                .getValue("providers").jsonObject
                .getValue("online").jsonObject
            assertTrue(onlineMap.containsKey("deepgram"))
            assertTrue(onlineMap.containsKey("groq-whisper"))
        }

    @Test
    fun `creates flat root config with top-level asr key when store is empty`() = runTest {
        var storedJson: String? = null
        val adapter = UniffiOnlineAsrConfigAdapter(
            appDataDir = "/data/app",
            onLocalChange = {},
            bindings = object : UniffiAppConfigBindings {
                override fun loadConfigJson(appDataDir: String): String? = storedJson
                override suspend fun saveConfigJson(appDataDir: String, configJson: String) {
                    storedJson = configJson
                }
            },
        )

        adapter.updateProviderConfig("deepgram") { existing ->
            existing.copy(addedModels = listOf("nova-3"))
        }

        val savedRoot = recordingJson.parseToJsonElement(checkNotNull(storedJson)).jsonObject
        assertFalse(savedRoot.containsKey("sona-config"))
        assertTrue(savedRoot.containsKey("asr"))
        val deepgram = savedRoot
            .getValue("asr").jsonObject
            .getValue("providers").jsonObject
            .getValue("online").jsonObject
            .getValue("deepgram").jsonObject
        assertEquals(
            listOf("nova-3"),
            deepgram.getValue("addedModels").jsonArray.map { it.jsonPrimitive.content },
        )
    }

    @Test
    fun `clearing an extra string field removes it while preserving non-string fields`() = runTest {
        var storedJson: String? = """
        {
          "asr": {
            "selections": {
              "live": { "engine": "local", "mode": "streaming", "modelId": null, "modelPath": "" },
              "caption": { "engine": "local", "mode": "streaming", "modelId": null, "modelPath": "" },
              "voiceTyping": { "engine": "local", "mode": "streaming", "modelId": null, "modelPath": "" },
              "batch": { "engine": "local", "mode": "batch", "modelId": null, "modelPath": "" }
            },
            "providers": {
              "online": {
                "deepgram": {
                  "region": "eu",
                  "speakerDiarization": true
                }
              }
            }
          }
        }
        """.trimIndent()
        val adapter = UniffiOnlineAsrConfigAdapter(
            appDataDir = "/data/app",
            onLocalChange = {},
            bindings = object : UniffiAppConfigBindings {
                override fun loadConfigJson(appDataDir: String): String? = storedJson
                override suspend fun saveConfigJson(appDataDir: String, configJson: String) {
                    storedJson = configJson
                }
            },
        )

        adapter.updateProviderConfig("deepgram") { existing ->
            existing.withFieldUpdated("region", "")
        }

        val deepgram = recordingJson.parseToJsonElement(checkNotNull(storedJson))
            .jsonObject
            .getValue("asr").jsonObject
            .getValue("providers").jsonObject
            .getValue("online").jsonObject
            .getValue("deepgram").jsonObject
        assertFalse(deepgram.containsKey("region"))
        assertEquals("true", deepgram.getValue("speakerDiarization").jsonPrimitive.content)
        assertFalse(deepgram.getValue("speakerDiarization").jsonPrimitive.isString)
        val overrides = recordingJson.parseToJsonElement(
            onlineProviderConfigOverridesJson(
                OnlineAsrProviderConfig(speakerDiarization = false),
            ),
        ).jsonObject
        assertEquals("false", overrides.getValue("speakerDiarization").jsonPrimitive.content)
        assertFalse(overrides.getValue("speakerDiarization").jsonPrimitive.isString)
    }

    @Test
    fun `clearing addedModels persists empty array and clearing extra field emits JsonNull for layered patches`() =
        runTest {
            var portableJson = PortableConfigDto(
                asrProviders = com.sona.android.adapters.uniffi.config.AsrProvidersPortableDto(
                    online = mapOf(
                        "deepgram" to recordingJson.parseToJsonElement(
                            """{"model":"nova-2","addedModels":["nova-2"],"region":"eu"}""",
                        ).jsonObject,
                    ),
                ),
            ).toJsonObject().toString()
            var deviceJson = DeviceConfigDto().toJsonObject().toString()
            val capturedPatches = mutableListOf<String>()

            val repo = UniffiUnifiedConfigRepository(
                appDataDir = "/data/test",
                onPortableLocalChange = {},
                legacySettingsSource = null,
                defaultLogLevel = com.sona.android.application.settings.AppLogLevel.INFO,
                bindings = object : UniffiLayeredConfigBindings {
                    override fun loadPortableJson(appDataDir: String) = portableJson
                    override fun savePortableJson(appDataDir: String, configJson: String): String {
                        portableJson = configJson
                        return portableJson
                    }
                    override fun patchPortableJson(appDataDir: String, patchJson: String): String {
                        capturedPatches += patchJson
                        val patchObj = recordingJson.parseToJsonElement(patchJson).jsonObject
                        val onlinePatch = patchObj["asrProviders"]!!.jsonObject["online"]!!.jsonObject
                        portableJson = PortableConfigDto(
                            asrProviders = com.sona.android.adapters.uniffi.config.AsrProvidersPortableDto(
                                online = onlinePatch.mapValues { (_, v) -> v.jsonObject },
                            ),
                        ).toJsonObject().toString()
                        return portableJson
                    }
                    override fun loadDeviceJson(appDataDir: String) = deviceJson
                    override fun saveDeviceJson(appDataDir: String, configJson: String): String {
                        deviceJson = configJson
                        return deviceJson
                    }
                    override fun patchDeviceJson(appDataDir: String, patchJson: String) = deviceJson
                },
            )
            val adapter = UniffiOnlineAsrConfigAdapter(repo)

            adapter.updateProviderConfig("deepgram") { existing ->
                existing.copy(addedModels = emptyList()).withFieldUpdated("region", "")
            }

            val patchDeepgram = recordingJson.parseToJsonElement(capturedPatches.single())
                .jsonObject
                .getValue("asrProviders").jsonObject
                .getValue("online").jsonObject
                .getValue("deepgram").jsonObject
            assertEquals(0, patchDeepgram.getValue("addedModels").jsonArray.size)
            assertEquals(JsonNull, patchDeepgram["region"])
        }
}
