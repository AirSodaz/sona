package com.sona.android.application.recording

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CompanionModelsTest {
    private val fireredVad = InstalledCompanionModel(
        id = "firered-vad",
        name = "FireRedVAD",
        kind = CompanionModelKind.VAD,
        installPath = "/data/models/firered-vad",
        sizeBytes = 2_200_000L,
    )
    private val sileroV5Vad = InstalledCompanionModel(
        id = "silero-v5-vad",
        name = "Silero VAD v5",
        kind = CompanionModelKind.VAD,
        installPath = "/data/models/silero_vad_v5.onnx",
        sizeBytes = 2_100_000L,
    )
    private val fireredPunct = InstalledCompanionModel(
        id = "firered-punc-q8w",
        name = "FireRedPunc",
        kind = CompanionModelKind.PUNCTUATION,
        installPath = "/data/models/firered-punc-q8w",
        sizeBytes = 155_000_000L,
    )
    private val pcsPunct = InstalledCompanionModel(
        id = "punct-pcs-47lang-int8",
        name = "PunctCapSeg 47-lang",
        kind = CompanionModelKind.PUNCTUATION,
        installPath = "/data/models/punct-pcs-47lang-int8",
        sizeBytes = 57_000_000L,
    )

    @Test
    fun `effectiveCompanionModel respects per-scenario ref and filename matching`() {
        val config = LocalCompanionConfig(
            liveVadModelPath = "silero_vad_v5.onnx",
            batchVadModelPath = "firered-vad",
            livePunctuationModelPath = "/custom/desktop/path/punct-pcs-47lang-int8",
            batchPunctuationModelPath = "",
        )
        val installed = listOf(fireredVad, sileroV5Vad, fireredPunct, pcsPunct)

        assertEquals(
            sileroV5Vad,
            effectiveCompanionModel(config, CompanionScenario.LIVE, CompanionModelKind.VAD, installed),
        )
        assertEquals(
            fireredVad,
            effectiveCompanionModel(config, CompanionScenario.BATCH, CompanionModelKind.VAD, installed),
        )
        assertEquals(
            pcsPunct,
            effectiveCompanionModel(config, CompanionScenario.LIVE, CompanionModelKind.PUNCTUATION, installed),
        )
        // Unset batch punctuation falls back to priority default (firered-punc-q8w)
        assertEquals(
            fireredPunct,
            effectiveCompanionModel(config, CompanionScenario.BATCH, CompanionModelKind.PUNCTUATION, installed),
        )
    }

    @Test
    fun `effectiveCompanionModel falls back to installed legacy companion when explicit ref was deleted`() {
        val config = LocalCompanionConfig(liveVadModelPath = "firered-vad")
        val installed = listOf(sileroV5Vad)

        assertEquals(
            sileroV5Vad,
            effectiveCompanionModel(config, CompanionScenario.LIVE, CompanionModelKind.VAD, installed),
        )
        assertNull(
            effectiveCompanionModel(config, CompanionScenario.LIVE, CompanionModelKind.PUNCTUATION, installed),
        )
    }

    @Test
    fun `resolveLocalAsrCompanions enforces model rules and ignores punctuation when not required`() {
        val noPunctModel = LocalAsrModel(
            id = "sensevoice",
            displayName = "SenseVoice",
            config = LocalSherpaConfig(modelPath = "/models/sensevoice", numThreads = 2, modelType = "sense_voice"),
            rules = LocalAsrModelRules(requiresVad = true, requiresPunctuation = false),
        )
        val withPunctModel = LocalAsrModel(
            id = "paraformer",
            displayName = "Paraformer",
            config = LocalSherpaConfig(modelPath = "/models/paraformer", numThreads = 2, modelType = "paraformer"),
            rules = LocalAsrModelRules(requiresVad = true, requiresPunctuation = true),
        )

        val config = LocalCompanionConfig(
            liveVadModelPath = "silero-v5-vad",
            livePunctuationModelPath = "punct-pcs-47lang-int8",
        )

        // When punctuation is not required, it is omitted even if installed & configured
        val noPunctResolved = resolveLocalAsrCompanions(
            model = noPunctModel,
            scenario = CompanionScenario.LIVE,
            config = config,
            installedCompanions = listOf(sileroV5Vad, pcsPunct),
        )
        assertEquals(
            ResolvedLocalAsrCompanions.Ready(
                vadModelPath = sileroV5Vad.installPath,
                punctuationModelPath = null,
            ),
            noPunctResolved,
        )

        // When punctuation is required and missing, Missing(missingVad=false, missingPunctuation=true)
        val missingPunct = resolveLocalAsrCompanions(
            model = withPunctModel,
            scenario = CompanionScenario.LIVE,
            config = config,
            installedCompanions = listOf(sileroV5Vad),
        )
        assertEquals(
            ResolvedLocalAsrCompanions.Missing(missingVad = false, missingPunctuation = true),
            missingPunct,
        )

        // When both VAD and punctuation are missing
        val missingBoth = resolveLocalAsrCompanions(
            model = withPunctModel,
            scenario = CompanionScenario.BATCH,
            config = LocalCompanionConfig(),
            installedCompanions = emptyList(),
        )
        assertEquals(
            ResolvedLocalAsrCompanions.Missing(missingVad = true, missingPunctuation = true),
            missingBoth,
        )
        assertTrue(formatMissingCompanionsMessage(missingVad = true, missingPunctuation = true).contains("VAD"))
    }
}
