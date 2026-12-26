package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.LanguageMode
import com.sona.android.application.recording.LocalAsrModelLabel
import com.sona.android.application.recording.LocalAsrTimestampHint
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.sona_uniffi_bind.FfiLanguageMode
import uniffi.sona_uniffi_bind.FfiModelArtifact
import uniffi.sona_uniffi_bind.FfiModelLabel
import uniffi.sona_uniffi_bind.FfiModelRatings
import uniffi.sona_uniffi_bind.FfiModelRules
import uniffi.sona_uniffi_bind.FfiPresetModel
import uniffi.sona_uniffi_bind.FfiTimestampSupportHint

class UniffiLocalAsrModelCatalogAdapterTest {
    @Test
    fun `parses catalog size labels to bytes`() {
        assertEquals(155L * 1_024 * 1_024, parseSizeBytes("~155 MB"))
        assertEquals((1.23 * 1_024 * 1_024 * 1_024).toLong(), parseSizeBytes("~1.23 GB"))
        assertEquals(629L * 1_024, parseSizeBytes("629KB"))
        assertEquals(0L, parseSizeBytes("unknown"))
    }

    @Test
    fun `core preset metadata takes precedence over stale android source json`() = runTest {
        val raw = """
            {
              "version": "1.0.0",
              "models": [
                {
                  "id": "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
                  "name": "SenseVoice",
                  "modelType": "sensevoice",
                  "quantization": "int8",
                  "size": "~240 MB",
                  "languages": ["zh", "en"],
                  "languageMode": "auto",
                  "modes": ["streaming", "batch"],
                  "isRecommended": true,
                  "description": "fallback"
                }
              ]
            }
        """.trimIndent()
        val preset = FfiPresetModel(
            id = "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
            name = "SenseVoice",
            description = "settings.descriptions.sensevoice",
            modelType = "sensevoice",
            modes = listOf("streaming", "batch"),
            languages = listOf("en", "ja", "ko", "yue", "zh"),
            languageMode = FfiLanguageMode.SELECTABLE,
            size = "~228 MB",
            artifacts = listOf(
                FfiModelArtifact("https://example.com/m.onnx", "model.int8.onnx", null, 239_233_841uL),
                FfiModelArtifact("https://example.com/t.txt", "tokens.txt", null, 315_894uL),
            ),
            isRecommended = false,
            isArchive = false,
            filename = null,
            engine = "sherpa-onnx",
            ratings = FfiModelRatings(accuracy = 3u, speed = 5u),
            labels = listOf(FfiModelLabel.ACCURATE, FfiModelLabel.LITE),
            rules = FfiModelRules(
                requiresVad = true,
                requiresPunctuation = false,
                timestampSupportHint = FfiTimestampSupportHint.TOKEN,
            ),
            groupId = "sensevoice",
            versionLabel = "Int8",
        )
        val adapter = UniffiLocalAsrModelCatalogAdapter(
            modelSources = AndroidModelSourceRepository { raw.byteInputStream() },
            presetModelsProvider = { listOf(preset) },
        )

        val model = adapter.loadModels().single()
        assertEquals("SenseVoice", model.displayName)
        assertEquals("~228 MB", model.sizeLabel)
        assertEquals(239_549_735L, model.exactSizeBytes)
        assertEquals(listOf("en", "ja", "ko", "yue", "zh"), model.languages)
        assertEquals(LanguageMode.SELECTABLE, model.languageMode)
        assertEquals("settings.descriptions.sensevoice", model.descriptionKey)
        assertEquals(3, model.ratings?.accuracy)
        assertEquals(5, model.ratings?.speed)
        assertEquals(setOf(LocalAsrModelLabel.ACCURATE, LocalAsrModelLabel.LITE), model.labels)
        assertTrue(model.rules.requiresVad)
        assertFalse(model.rules.requiresPunctuation)
        assertEquals(LocalAsrTimestampHint.TOKEN, model.rules.timestampSupportHint)
        assertTrue(model.isRecommended)
    }

    @Test
    fun `android model sources are strictly int8 small models`() {
        val repo = AndroidModelSourceRepository()
        val sources = repo.loadSources()
        assert(sources.isNotEmpty())
        for (source in sources) {
            assertEquals("int8", source.quantization.lowercase())
            assert(parseSizeBytes(source.size) > 0)
        }
        val recommended = sources.filter { it.isRecommended }
        assertEquals(1, recommended.size)
        assertEquals("sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17", recommended.first().id)
    }

    @Test
    fun `includes desktop streaming models selected for android`() {
        val models = AndroidModelSourceRepository().loadSources().associateBy { it.id }

        val xAsr = models["sherpa-onnx-x-asr-160ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05"]
        assertEquals("zipformer", xAsr?.modelType)
        assertEquals(setOf("streaming"), xAsr?.modes?.toSet())
        assertEquals("~128 MB", xAsr?.size)

        val omnilingual = models["sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-v2-int8-2026-02-05"]
        assertEquals("omnilingual", omnilingual?.modelType)
        assertEquals(setOf("streaming", "batch"), omnilingual?.modes?.toSet())
        assertEquals("~236 MB", omnilingual?.size)

        val canary180m = models["sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr-int8"]
        assertEquals("canary", canary180m?.modelType)
        assertEquals(setOf("streaming", "batch"), canary180m?.modes?.toSet())

        val fireredCtc = models["sherpa-onnx-fire-red-asr2-ctc-zh_en-int8-2026-02-25"]
        assertEquals("fire-red-asr-ctc", fireredCtc?.modelType)

        val rumble = models["sherpa-onnx-rumble-2-flash-int8-2026-12-04"]
        assertEquals("qwen3-asr", rumble?.modelType)

        val haasV15 = models["sherpa-onnx-nemo-haas-ja-v1.5-int8"]
        assertEquals("parakeet-tdt", haasV15?.modelType)
        assertEquals(listOf("ja"), haasV15?.languages)
        assertEquals("~866 MB", haasV15?.size)

        val haas = models["sherpa-onnx-nemo-haas-ja-v1.0-int8"]
        assertEquals("parakeet-tdt", haas?.modelType)
        assertEquals(listOf("ja"), haas?.languages)

        val parakeetUnified = models["sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-streaming-240ms"]
        assertEquals("parakeet-unified", parakeetUnified?.modelType)
        assertEquals(setOf("streaming"), parakeetUnified?.modes?.toSet())

        assertTrue("Expected Whisper Large Turbo on Android", models.containsKey("sherpa-onnx-whisper-turbo"))
        assertFalse(
            "Whisper Large Turbo intentionally remains non-recommended on Android mobile catalog",
            models["sherpa-onnx-whisper-turbo"]?.isRecommended ?: true,
        )
        assertTrue("Expected Moonshine Base JA on Android", models.containsKey("sherpa-onnx-moonshine-base-ja-quantized-2026-02-27"))
    }

    @Test
    fun `android model source display names and descriptions omit int8 labels`() {
        val sources = AndroidModelSourceRepository().loadSources() + AndroidModelSourceRepository.FALLBACK_SOURCES
        for (source in sources) {
            assertFalse("Name should not contain int8: ${source.name}", source.name.contains("int8", ignoreCase = true))
            assertFalse(
                "Description should not contain int8: ${source.description}",
                source.description?.contains("int8", ignoreCase = true) == true,
            )
        }
    }

    @Test
    fun `filters out non-int8 models if present in raw sources`() {
        val raw = """
            {
              "version": "1.0.0",
              "models": [
                { "id": "m1", "name": "M1", "modelType": "test", "quantization": "int8", "size": "100 MB" },
                { "id": "m2", "name": "M2", "modelType": "test", "quantization": "fp32", "size": "1 GB" },
                { "id": "m3", "name": "M3", "modelType": "test", "quantization": "fp16", "size": "500 MB" }
              ]
            }
        """.trimIndent()
        val repo = AndroidModelSourceRepository { raw.byteInputStream() }
        val sources = repo.loadSources()
        assertEquals(1, sources.size)
        assertEquals("m1", sources[0].id)
    }
}
