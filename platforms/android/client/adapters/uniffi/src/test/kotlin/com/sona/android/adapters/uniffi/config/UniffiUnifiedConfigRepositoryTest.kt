package com.sona.android.adapters.uniffi.config

import com.sona.android.adapters.uniffi.llm.UniffiLlmConfigAdapter
import com.sona.android.adapters.uniffi.llm.UniffiLlmProviderCatalogLoader
import com.sona.android.adapters.uniffi.recording.UniffiOnlineAsrConfigAdapter
import com.sona.android.adapters.uniffi.settings.UniffiAppearanceSettingsAdapter
import com.sona.android.adapters.uniffi.settings.UniffiGeneralSettingsAdapter
import com.sona.android.adapters.uniffi.settings.UniffiRecognitionSettingsAdapter
import com.sona.android.adapters.uniffi.vocabulary.UniffiVocabularyBindings
import com.sona.android.adapters.uniffi.vocabulary.UniffiVocabularyConfigAdapter
import com.sona.android.application.llm.LlmConfig
import com.sona.android.application.llm.LlmCredentialStorePort
import com.sona.android.application.llm.LlmFeatureBinding
import com.sona.android.application.llm.LlmFeatureSlot
import com.sona.android.application.llm.LlmModelEntry
import com.sona.android.application.llm.LlmProvider
import com.sona.android.application.llm.LlmProviderSetting
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.LocalAsrDeviceCapabilitiesPort
import com.sona.android.application.recording.LocalAsrDeviceTier
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrModelStoragePort
import com.sona.android.application.recording.LocalSherpaConfig
import com.sona.android.application.recording.OnlineAsrProviderConfig
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.AppearanceSettings
import com.sona.android.application.settings.ColorPalettePreset
import com.sona.android.application.settings.ColorSource
import com.sona.android.application.settings.ContrastLevel
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.LegacyAndroidSettingsSnapshot
import com.sona.android.application.settings.LegacyAndroidSettingsSource
import com.sona.android.application.settings.LegacyAppearanceSettingsPatch
import com.sona.android.application.settings.LegacyGeneralSettingsPatch
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.PaletteStyle
import com.sona.android.application.settings.ReadingLineSpacing
import com.sona.android.application.settings.ReadingPreferences
import com.sona.android.application.settings.ReadingTextSize
import com.sona.android.application.settings.ThemeMode
import com.sona.android.application.settings.TranscriptDisplayMode
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.sona_uniffi_bind.FfiTranscriptSegment

class UniffiUnifiedConfigRepositoryTest {

    @Test
    fun `appearance adapter maps auto theme and android styling without triggering sync`() = runBlocking {
        var syncChanges = 0
        val bindings = FakeLayeredConfigBindings()
        val repo = UniffiUnifiedConfigRepository(
            appDataDir = "/data/test",
            onPortableLocalChange = { syncChanges += 1 },
            legacySettingsSource = null,
            defaultLogLevel = AppLogLevel.INFO,
            bindings = bindings,
        )
        val adapter = UniffiAppearanceSettingsAdapter(repo)

        adapter.setThemeMode(ThemeMode.DARK)
        adapter.setPureBlackDarkEnabled(true)
        adapter.selectPalettePreset(ColorPalettePreset.SAGE_FOREST)
        adapter.setCustomSeedColor(0x123456)
        adapter.setPaletteStyle(PaletteStyle.VIBRANT)
        adapter.setContrastLevel(ContrastLevel.HIGH)
        adapter.setReadingPreferences(
            ReadingPreferences(
                textSize = ReadingTextSize.LARGE,
                lineSpacing = ReadingLineSpacing.RELAXED,
                showTimestamps = false,
                displayMode = TranscriptDisplayMode.TRANSLATION,
            ),
        )
        adapter.setThemeMode(ThemeMode.FOLLOW_SYSTEM)

        val settings = adapter.settings.first()
        assertEquals(ThemeMode.FOLLOW_SYSTEM, settings.themeMode)
        assertTrue(settings.pureBlackDarkEnabled)
        assertEquals(ColorSource.CUSTOM, settings.colorSource)
        assertEquals(ColorPalettePreset.SAGE_FOREST, settings.palettePreset)
        assertEquals(0xFF123456.toInt(), settings.customSeedColorArgb)
        assertEquals(PaletteStyle.VIBRANT, settings.paletteStyle)
        assertEquals(ContrastLevel.HIGH, settings.contrastLevel)
        assertEquals(ReadingTextSize.LARGE, settings.readingPreferences.textSize)
        assertEquals(ReadingLineSpacing.RELAXED, settings.readingPreferences.lineSpacing)
        assertFalse(settings.readingPreferences.showTimestamps)
        assertEquals(TranscriptDisplayMode.TRANSLATION, settings.readingPreferences.displayMode)
        assertEquals("auto", repo.currentDevice().general.theme)
        assertEquals(0, syncChanges)
    }

    @Test
    fun `general settings adapter manages mirrors log level and ignored update without sync`() = runBlocking {
        var syncChanges = 0
        val bindings = FakeLayeredConfigBindings()
        val repo = UniffiUnifiedConfigRepository(
            appDataDir = "/data/test",
            onPortableLocalChange = { syncChanges += 1 },
            legacySettingsSource = null,
            defaultLogLevel = AppLogLevel.DEBUG,
            bindings = bindings,
        )
        val adapter = UniffiGeneralSettingsAdapter(repo, AppLogLevel.DEBUG)

        // Fresh debug build receives DEBUG default log level during migration init
        assertEquals(AppLogLevel.DEBUG, adapter.load().logLevel)

        adapter.setAutoCheckUpdates(false)
        adapter.setAutoDownloadUpdates(false)
        adapter.setIgnoredUpdateVersionCode(202612)
        adapter.setGitHubMirror(GitHubMirrorStrategy.CUSTOM)
        adapter.setGitHubCustomMirrorUrl("https://gh.example/")
        adapter.setHuggingFaceMirror(HuggingFaceMirrorStrategy.CUSTOM)
        adapter.setHuggingFaceCustomMirrorUrl("https://hf.example")
        adapter.setMeteredDownloadPolicy(MeteredDownloadPolicy.BLOCK)
        adapter.setLogLevel(AppLogLevel.WARN)
        adapter.setHistoryAudioRetentionDays(0)

        val updated = adapter.load()
        assertFalse(updated.autoCheckUpdates)
        assertFalse(updated.autoDownloadUpdates)
        assertEquals(202612, updated.ignoredUpdateVersionCode)
        assertEquals(GitHubMirrorStrategy.CUSTOM, updated.githubMirror)
        assertEquals("https://gh.example/", updated.githubCustomMirrorUrl)
        assertEquals(HuggingFaceMirrorStrategy.CUSTOM, updated.huggingfaceMirror)
        assertEquals("https://hf.example", updated.huggingfaceCustomMirrorUrl)
        assertEquals(MeteredDownloadPolicy.BLOCK, updated.meteredDownloadPolicy)
        assertEquals(AppLogLevel.WARN, updated.logLevel)
        assertEquals(0, updated.historyAudioRetentionDays)

        adapter.setIgnoredUpdateVersionCode(null)
        adapter.setGitHubCustomMirrorUrl(null)
        adapter.setHuggingFaceCustomMirrorUrl("")
        adapter.setHistoryAudioRetentionDays(null)
        val cleared = adapter.load()
        assertNull(cleared.ignoredUpdateVersionCode)
        assertNull(cleared.githubCustomMirrorUrl)
        assertNull(cleared.huggingfaceCustomMirrorUrl)
        assertNull(cleared.historyAudioRetentionDays)
        assertEquals(0, syncChanges)
    }

    @Test
    fun `recognition settings adapter stores selections and clears deleted local model without sync`() =
        runBlocking {
            var syncChanges = 0
            val bindings = FakeLayeredConfigBindings()
            val repo = UniffiUnifiedConfigRepository(
                appDataDir = "/data/test",
                onPortableLocalChange = { syncChanges += 1 },
                legacySettingsSource = null,
                defaultLogLevel = AppLogLevel.INFO,
                bindings = bindings,
            )
            val storage = FakeLocalAsrStorage(
                mutableListOf(
                    LocalAsrModel(
                        id = "sensevoice-streaming",
                        displayName = "SenseVoice",
                        config = LocalSherpaConfig(
                            modelPath = "/models/sv",
                            numThreads = 2,
                            modelType = "sensevoice",
                        ),
                        supportedModes = setOf(AsrMode.STREAMING, AsrMode.BATCH),
                    ),
                ),
            )
            val adapter = UniffiRecognitionSettingsAdapter(
                unifiedConfig = repo,
                storage = storage,
                deviceCapabilities = FakeDeviceCapabilities(),
            )

            adapter.selectModel(AsrSelectionSlot.LIVE, AsrModelSelection.Local("sensevoice-streaming"))
            adapter.selectModel(
                AsrSelectionSlot.BATCH,
                AsrModelSelection.Online("volcengine-doubao", "bigmodel"),
            )

            val loaded = adapter.load()
            assertEquals(AsrModelSelection.Local("sensevoice-streaming"), loaded.liveSelection)
            assertEquals(AsrModelSelection.Online("volcengine-doubao", "bigmodel"), loaded.batchSelection)

            adapter.deleteLocalModel("sensevoice-streaming")
            val afterDelete = adapter.load()
            assertNull(afterDelete.liveSelection)
            assertEquals(
                AsrModelSelection.Online("volcengine-doubao", "bigmodel"),
                afterDelete.batchSelection,
            )
            assertEquals(1, repo.currentDevice().android.localModelRevision)
            assertEquals(0, syncChanges)
        }

    @Test
    fun `migrates legacy datastore settings once and does not overwrite newer sqlite values`() =
        runBlocking {
            val bindings = FakeLayeredConfigBindings()
            var legacyReads = 0
            val legacySource = LegacyAndroidSettingsSource {
                legacyReads += 1
                LegacyAndroidSettingsSnapshot(
                    appearance = AppearanceSettings(
                        themeMode = ThemeMode.DARK,
                        pureBlackDarkEnabled = true,
                        colorSource = ColorSource.SYSTEM_DYNAMIC,
                        palettePreset = ColorPalettePreset.OCEAN_SLATE,
                    ),
                    general = GeneralSettings(
                        autoCheckUpdates = false,
                        autoDownloadUpdates = false,
                        ignoredUpdateVersionCode = 42,
                        githubMirror = GitHubMirrorStrategy.GH_PROXY,
                        meteredDownloadPolicy = MeteredDownloadPolicy.BLOCK,
                        logLevel = AppLogLevel.WARN,
                    ),
                    liveSelection = AsrModelSelection.Online("deepgram", "nova-3"),
                    batchSelection = AsrModelSelection.Local("whisper-small"),
                    localModelRevision = 5,
                )
            }

            val repo1 = UniffiUnifiedConfigRepository(
                appDataDir = "/data/test",
                onPortableLocalChange = {},
                legacySettingsSource = legacySource,
                defaultLogLevel = AppLogLevel.INFO,
                bindings = bindings,
            )
            val migrated = repo1.currentDevice()
            assertEquals(1, legacyReads)
            assertEquals(1, migrated.android.datastoreMigrationVersion)
            assertEquals("dark", migrated.general.theme)
            assertEquals(false, migrated.general.autoCheckUpdates)
            assertEquals(false, migrated.general.autoDownloadUpdates)
            assertTrue(migrated.android.pureBlackDarkEnabled)
            assertEquals("system_dynamic", migrated.android.colorSource)
            assertEquals("ocean_slate", migrated.android.palettePreset)
            assertEquals(42, migrated.android.ignoredUpdateVersionCode)
            assertEquals(5, migrated.android.localModelRevision)
            assertEquals("ghproxy", migrated.network.githubMirror)
            assertEquals("block", migrated.network.meteredDownloadPolicy)
            assertEquals("warn", migrated.general.logLevel)
            assertEquals("deepgram", migrated.engineSelections.asr.live.providerId)
            assertEquals("whisper-small", migrated.engineSelections.asr.batch.modelId)

            // Update SQLite afterward; reloading in a new repository instance must skip legacy migration.
            UniffiAppearanceSettingsAdapter(repo1).setThemeMode(ThemeMode.LIGHT)
            val repo2 = UniffiUnifiedConfigRepository(
                appDataDir = "/data/test",
                onPortableLocalChange = {},
                legacySettingsSource = legacySource,
                defaultLogLevel = AppLogLevel.INFO,
                bindings = bindings,
            )
            assertEquals("light", repo2.currentDevice().general.theme)
            assertEquals(1, legacyReads)
        }

    @Test
    fun `layered llm online asr and vocabulary adapters route portable vs device writes properly`() =
        runBlocking {
            var syncChanges = 0
            val bindings = FakeLayeredConfigBindings()
            val unifiedRepo = UniffiUnifiedConfigRepository(
                appDataDir = "/data/test",
                onPortableLocalChange = { syncChanges += 1 },
                legacySettingsSource = null,
                defaultLogLevel = AppLogLevel.INFO,
                bindings = bindings,
            )
            var legacyStoreJson: String? = null
            val legacyAppStore = UniffiAppConfigStore(
                appDataDir = "/data/test",
                onLocalChange = { syncChanges += 1 },
                bindings = object : UniffiAppConfigBindings {
                    override fun loadConfigJson(appDataDir: String): String? = legacyStoreJson
                    override suspend fun saveConfigJson(appDataDir: String, configJson: String) {
                        legacyStoreJson = configJson
                    }
                },
            )

            // 1. Online ASR writes to PortableConfig -> triggers sync
            val asrAdapter = UniffiOnlineAsrConfigAdapter(unifiedRepo)
            asrAdapter.updateProviderConfig("deepgram") { it.copy(model = "nova-3") }
            assertEquals("nova-3", asrAdapter.loadAll()["deepgram"]?.model)
            assertEquals(1, syncChanges)

            // 2. LLM catalog changes trigger sync, while activeProvider / feature binding / timeout do NOT
            val credStore = FakeLlmCredentialStore()
            val llmAdapter = UniffiLlmConfigAdapter(
                unifiedConfig = unifiedRepo,
                credentialStore = credStore,
                catalogLoader = UniffiLlmProviderCatalogLoader {
                    listOf(
                        LlmProvider(id = "open_ai", apiHost = "https://api.openai.com", strategy = "OPENAI"),
                        LlmProvider(id = "deep_seek", apiHost = "https://api.deepseek.com", strategy = "OPENAI"),
                    )
                },
            )
            llmAdapter.save(
                LlmConfig(
                    providerId = "open_ai",
                    baseUrl = "https://api.openai.com",
                    model = "gpt-4o",
                    configured = true,
                ),
                "sk-llm",
            )
            llmAdapter.upsertProviderModels(
                "deep_seek",
                listOf(LlmModelEntry(id = "deep_seek::deepseek-chat", provider = "deep_seek", model = "deepseek-chat")),
            )
            val syncAfterCatalog = syncChanges
            assertTrue(syncAfterCatalog > 1)

            llmAdapter.setActiveProvider("deep_seek")
            llmAdapter.saveFeatureBinding(
                LlmFeatureSlot.SUMMARY,
                LlmFeatureBinding(modelId = "deep_seek::deepseek-chat", temperature = 0.2f),
            )
            llmAdapter.saveRequestTimeoutSeconds(120)
            // Device-local LLM switches & timeout must NOT enqueue sync changes
            assertEquals(syncAfterCatalog, syncChanges)
            assertEquals("deep_seek", llmAdapter.currentServiceSettings().activeProvider)
            assertEquals(120, llmAdapter.currentServiceSettings().requestTimeoutSeconds)
            assertEquals("deep_seek::deepseek-chat", unifiedRepo.currentDevice().let {
                llmAdapter.currentServiceSettings().selections.summary.modelId
            })

            // 3. Vocabulary translationLanguage writes DeviceConfig (no sync), summary settings write PortableConfig (sync)
            val vocabAdapter = UniffiVocabularyConfigAdapter(
                appConfigStore = legacyAppStore,
                unifiedConfig = unifiedRepo,
                bindings = object : UniffiVocabularyBindings {
                    override fun applyTextReplacements(text: String, ruleSetsJson: String) = text
                    override fun applyTextReplacementsToSegments(
                        segments: List<FfiTranscriptSegment>,
                        ruleSetsJson: String,
                    ) = segments
                },
            )
            vocabAdapter.saveTranslationLanguage("ja")
            assertEquals(syncAfterCatalog, syncChanges)
            assertEquals("ja", vocabAdapter.currentSettings().translationLanguage)

            vocabAdapter.saveSummaryEnabled(false)
            vocabAdapter.savePolishPresetId("concise")
            assertEquals(syncAfterCatalog + 2, syncChanges)
            assertFalse(vocabAdapter.currentSettings().summaryEnabled)
            assertEquals("concise", vocabAdapter.currentSettings().polishPresetId)
        }

    @Test
    fun `updatePortable and updateLayered serialize read-modify-write under mutex without losing concurrent provider updates`() =
        runBlocking {
            val bindings = FakeLayeredConfigBindings()
            val repo = UniffiUnifiedConfigRepository(
                appDataDir = "/data/test",
                onPortableLocalChange = {},
                legacySettingsSource = null,
                defaultLogLevel = AppLogLevel.INFO,
                bindings = bindings,
            )
            val onlineAsr = UniffiOnlineAsrConfigAdapter(unifiedConfig = repo)

            coroutineScope {
                val first = async {
                    onlineAsr.updateProviderConfig("volcengine-doubao") {
                        it.copy(streamingResourceId = "volc-res")
                    }
                }
                val second = async {
                    onlineAsr.updateProviderConfig("openai-whisper") {
                        it.copy(model = "whisper-1")
                    }
                }
                first.await()
                second.await()
            }

            val portal = repo.currentPortable().asrProviders.online
            assertEquals("volc-res", portal["volcengine-doubao"]!!.jsonObject["streamingResourceId"]!!.toString().trim('"'))
            assertEquals("whisper-1", portal["openai-whisper"]!!.jsonObject["model"]!!.toString().trim('"'))
        }

    @Test
    fun `aligns polishPresetId and llmActiveProvider defaults and preserves config_device defaults on partial legacy migration`() =
        runBlocking {
            assertEquals("clean", TextProcessingPortableDto().polishPresetId)
            assertEquals("google_translate_free", EngineSelectionsDeviceDto().llmActiveProvider)
            assertEquals(
                "clean",
                TextProcessingPortableDto.fromJsonObject(buildJsonObject {}).polishPresetId,
            )
            assertEquals(
                "google_translate_free",
                EngineSelectionsDeviceDto.fromJsonObject(buildJsonObject {}).llmActiveProvider,
            )

            val bindings = FakeLayeredConfigBindings()
            bindings.patchDeviceJson(
                "/data/test",
                """{"general":{"theme":"dark","autoCheckUpdates":false,"autoDownloadUpdates":false},"network":{"githubMirror":"ghproxy"}}""",
            )
            var cleanupCalls = 0
            val partialLegacySource = object : LegacyAndroidSettingsSource {
                override suspend fun readIfPresent() = LegacyAndroidSettingsSnapshot(
                    appearancePatch = LegacyAppearanceSettingsPatch(pureBlackDarkEnabled = true),
                    generalPatch = LegacyGeneralSettingsPatch(logLevel = AppLogLevel.WARN),
                    selectedOnlineBatchProviderId = "deepgram",
                )

                override suspend fun cleanupLegacyFiles() {
                    cleanupCalls += 1
                }
            }

            val repo = UniffiUnifiedConfigRepository(
                appDataDir = "/data/test",
                onPortableLocalChange = {},
                legacySettingsSource = partialLegacySource,
                defaultLogLevel = AppLogLevel.INFO,
                bindings = bindings,
            )
            val migrated = repo.currentDevice()

            assertEquals(1, cleanupCalls)
            assertEquals("dark", migrated.general.theme)
            assertEquals(false, migrated.general.autoCheckUpdates)
            assertEquals(false, migrated.general.autoDownloadUpdates)
            assertEquals("warn", migrated.general.logLevel)
            assertEquals("ghproxy", migrated.network.githubMirror)
            assertTrue(migrated.android.pureBlackDarkEnabled)
            assertEquals("online", migrated.engineSelections.asr.batch.engine)
            assertEquals("deepgram", migrated.engineSelections.asr.batch.providerId)
        }

    @Test
    fun `UniffiAppConfigStore does not fire onLocalChange on no-op update`() = runBlocking {
        val raw = """{"theme":"dark"}"""
        var changes = 0
        val store = UniffiAppConfigStore(
            appDataDir = "/data/test",
            onLocalChange = { changes += 1 },
            bindings = object : UniffiAppConfigBindings {
                override fun loadConfigJson(appDataDir: String) = raw
                override suspend fun saveConfigJson(appDataDir: String, configJson: String) {
                    error("should not write on no-op update")
                }
            },
        )

        store.update { current -> current }
        assertEquals(0, changes)
    }

    @Test
    fun `updatePortable patches the freshest portable snapshot`() = runBlocking {
        val json = Json {
            ignoreUnknownKeys = true
            encodeDefaults = true
        }
        val snapshotA = PortableConfigDto(
            asrProviders = AsrProvidersPortableDto(
                online = mapOf("deepgram" to buildJsonObject { put("model", "nova-2") }),
            ),
        ).toJsonObject().toString()
        val snapshotB = PortableConfigDto(
            asrProviders = AsrProvidersPortableDto(
                online = mapOf(
                    "deepgram" to buildJsonObject { put("model", "nova-2") },
                    "groq" to buildJsonObject { put("model", "whisper-large-v3") },
                ),
            ),
        ).toJsonObject().toString()

        var portableLoads = 0
        var patched: JsonObject? = null
        val bindings = object : UniffiLayeredConfigBindings {
            override fun loadPortableJson(appDataDir: String): String =
                if (portableLoads++ == 0) snapshotA else snapshotB

            override fun savePortableJson(appDataDir: String, configJson: String): String = configJson

            override fun patchPortableJson(appDataDir: String, patchJson: String): String {
                patched = json.parseToJsonElement(patchJson).jsonObject
                return snapshotB
            }

            override fun loadDeviceJson(appDataDir: String): String =
                DeviceConfigDto().toJsonObject().toString()

            override fun saveDeviceJson(appDataDir: String, configJson: String): String = configJson

            override fun patchDeviceJson(appDataDir: String, patchJson: String): String = patchJson
        }

        val repo = UniffiUnifiedConfigRepository(
            appDataDir = "/data/test",
            onPortableLocalChange = {},
            legacySettingsSource = null,
            defaultLogLevel = AppLogLevel.INFO,
            bindings = bindings,
        )

        // Prime the cached snapshot with A; sync then applies B before this update runs.
        repo.currentPortable()
        repo.updatePortable { current ->
            buildJsonObject { put("asrProviders", current.asrProviders.toJsonObject()) }
        }

        val online = patched!!["asrProviders"]!!.jsonObject["online"]!!.jsonObject
        assertTrue("patch must carry the sync-applied provider", online.containsKey("groq"))
        assertTrue(online.containsKey("deepgram"))
    }

    private class FakeLayeredConfigBindings : UniffiLayeredConfigBindings {
        private val json = Json {
            ignoreUnknownKeys = true
            encodeDefaults = true
        }
        private var portable: JsonObject = PortableConfigDto().toJsonObject()
        private var device: JsonObject = DeviceConfigDto().toJsonObject()

        override fun loadPortableJson(appDataDir: String): String = portable.toString()

        override fun savePortableJson(appDataDir: String, configJson: String): String {
            portable = json.parseToJsonElement(configJson).jsonObject
            return portable.toString()
        }

        override fun patchPortableJson(appDataDir: String, patchJson: String): String {
            val patch = json.parseToJsonElement(patchJson).jsonObject
            portable = applyObjectPatch(portable, patch, wholeObjectKeys = setOf("asrProviders", "llmCatalog"))
            return portable.toString()
        }

        override fun loadDeviceJson(appDataDir: String): String = device.toString()

        override fun saveDeviceJson(appDataDir: String, configJson: String): String {
            device = json.parseToJsonElement(configJson).jsonObject
            return device.toString()
        }

        override fun patchDeviceJson(appDataDir: String, patchJson: String): String {
            val patch = json.parseToJsonElement(patchJson).jsonObject
            device = applyObjectPatch(device, patch, wholeObjectKeys = setOf("android"))
            return device.toString()
        }

        private fun applyObjectPatch(
            base: JsonObject,
            patch: JsonObject,
            wholeObjectKeys: Set<String> = emptySet(),
        ): JsonObject = buildJsonObject {
            base.forEach { (k, v) ->
                if (k !in patch) put(k, v)
            }
            patch.forEach { (k, v) ->
                when {
                    v is JsonNull -> Unit
                    k !in wholeObjectKeys && v is JsonObject && base[k] is JsonObject ->
                        put(k, applyObjectPatch(base[k]!!.jsonObject, v))
                    else -> put(k, v)
                }
            }
        }
    }

    private class FakeLocalAsrStorage(
        private val models: MutableList<LocalAsrModel>,
    ) : LocalAsrModelStoragePort {
        override fun listInstalledModels(numThreads: Int): List<LocalAsrModel> = models.toList()
        override suspend fun downloadModel(
            modelId: String,
            numThreads: Int,
            progress: LocalAsrDownloadProgressListener,
        ): LocalAsrModel = error("Unused")
        override suspend fun validateModel(modelId: String): Boolean = models.any { it.id == modelId }
        override suspend fun deleteModel(modelId: String) {
            models.removeAll { it.id == modelId }
        }
    }

    private class FakeDeviceCapabilities : LocalAsrDeviceCapabilitiesPort {
        override suspend fun detect() = com.sona.android.application.recording.LocalAsrDeviceCapabilities(
            supported = true,
            tier = LocalAsrDeviceTier.HIGH,
            cpuCores = 8,
            totalMemoryBytes = 8L * 1024 * 1024 * 1024,
            availableStorageBytes = 16L * 1024 * 1024 * 1024,
            primaryAbi = "arm64-v8a",
            recommendedThreads = 4,
        )
    }

    private class FakeLlmCredentialStore : LlmCredentialStorePort {
        private val keys = mutableMapOf<String, String>()
        override val credentialChanges = MutableStateFlow(0L)
        override suspend fun loadApiKey(providerId: String) = keys[providerId]
        override suspend fun listConfiguredProviderIds() = keys.keys.toSet()
        override suspend fun saveProviderApiKey(providerId: String, apiKey: String) {
            keys[providerId] = apiKey
            credentialChanges.value += 1
        }
        override suspend fun clearProviderApiKey(providerId: String) {
            keys.remove(providerId)
            credentialChanges.value += 1
        }
        override suspend fun clearAll() {
            keys.clear()
            credentialChanges.value += 1
        }
    }
}
