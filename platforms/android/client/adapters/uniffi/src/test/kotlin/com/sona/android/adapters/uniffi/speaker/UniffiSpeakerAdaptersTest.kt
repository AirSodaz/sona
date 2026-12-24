package com.sona.android.adapters.uniffi.speaker

import com.sona.android.application.recording.AudioImportProgressListener
import com.sona.android.application.recording.AudioImportSource
import com.sona.android.application.recording.AudioTranscoderPort
import com.sona.android.application.recording.PreparedImportedAudio
import com.sona.android.application.speaker.DEFAULT_SPEAKER_EMBEDDING_MODEL_ID
import com.sona.android.application.speaker.DEFAULT_SPEAKER_SEGMENTATION_MODEL_ID
import com.sona.android.application.speaker.SpeakerModelKind
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.sona_uniffi_bind.FfiLanguageMode
import uniffi.sona_uniffi_bind.FfiModelRules
import uniffi.sona_uniffi_bind.FfiPresetModel
import uniffi.sona_uniffi_bind.FfiSpeakerProfileSampleV1
import uniffi.sona_uniffi_bind.FfiSpeakerProfileV1

class UniffiSpeakerAdaptersTest {
    @Test
    fun `normalizeStoredModelRef extracts trailing id from desktop paths`() {
        assertEquals(
            DEFAULT_SPEAKER_EMBEDDING_MODEL_ID,
            normalizeStoredModelRef("C:\\models\\$DEFAULT_SPEAKER_EMBEDDING_MODEL_ID"),
        )
        assertEquals(
            DEFAULT_SPEAKER_SEGMENTATION_MODEL_ID,
            normalizeStoredModelRef("/data/models/$DEFAULT_SPEAKER_SEGMENTATION_MODEL_ID/"),
        )
        assertEquals("", normalizeStoredModelRef("   "))
    }

    @Test
    fun `catalog adapter filters speaker models and marks recommended defaults`() = runTest {
        val adapter = UniffiSpeakerModelCatalogAdapter(
            presetModelsProvider = {
                listOf(
                    preset("asr-1", "SenseVoice", "sensevoice", "~240 MB"),
                    preset(DEFAULT_SPEAKER_SEGMENTATION_MODEL_ID, "Pyannote 3.0", "speaker-segmentation", "~6.0 MB"),
                    preset("sherpa-onnx-reverb-diarization-v2", "Reverb V2", "speaker-segmentation", "~393 MB"),
                    preset(DEFAULT_SPEAKER_EMBEDDING_MODEL_ID, "CAMPPlus", "speaker-embedding", "~28 MB"),
                )
            },
        )
        val models = adapter.loadModels()
        assertEquals(3, models.size)
        assertTrue(models.first().isRecommended)
        assertEquals(SpeakerModelKind.SEGMENTATION, models.first().kind)
    }

    @Test
    fun `profile adapter transcodes saf source and cleans temp job on failure`() = runTest {
        val cleaned = mutableListOf<String>()
        val transcoder = object : AudioTranscoderPort {
            override suspend fun prepare(
                jobId: String,
                source: AudioImportSource,
                progress: AudioImportProgressListener,
            ): PreparedImportedAudio = PreparedImportedAudio(
                sourcePath = source.locator,
                normalizedWavPath = "/cache/$jobId.wav",
                displayName = "voice.m4a",
                durationMillis = 8_000L,
            )

            override suspend fun cleanup(jobId: String) {
                cleaned += jobId
            }
        }
        var capturedSourcePath = ""
        val bindings = object : UniffiSpeakerProfileBindings {
            override suspend fun list(appDataDir: String): List<FfiSpeakerProfileV1> = emptyList()
            override suspend fun save(appDataDir: String, profiles: List<FfiSpeakerProfileV1>) = Unit
            override suspend fun importSample(
                appDataDir: String,
                profileId: String,
                sourcePath: String,
                sourceName: String?,
            ): FfiSpeakerProfileSampleV1 {
                capturedSourcePath = sourcePath
                return FfiSpeakerProfileSampleV1("s1", "/data/s1.wav", sourceName.orEmpty(), 8.0f)
            }

            override suspend fun enrollFromAudio(
                appDataDir: String,
                profileId: String,
                sourceAudioPath: String,
                startSeconds: Double,
                endSeconds: Double,
                sourceName: String?,
            ): FfiSpeakerProfileSampleV1 = error("unused")

            override suspend fun deleteSampleFile(appDataDir: String, profileId: String, sampleId: String) = Unit
        }
        val adapter = UniffiSpeakerProfileAdapter("/data", transcoder, bindings)
        val sample = adapter.importSample("p1", "content://media/1", null)
        assertEquals("voice.m4a", sample.sourceName)
        assertTrue(capturedSourcePath.endsWith(".wav"))
        assertEquals(1, cleaned.size)
    }

    private fun preset(id: String, name: String, type: String, size: String) = FfiPresetModel(
        id = id,
        name = name,
        description = "",
        modelType = type,
        modes = emptyList(),
        languages = emptyList(),
        languageMode = FfiLanguageMode.NONE,
        size = size,
        artifacts = emptyList(),
        isRecommended = false,
        isArchive = false,
        filename = null,
        engine = "sherpa-onnx",
        ratings = null,
        labels = emptyList(),
        rules = FfiModelRules(requiresVad = false, requiresPunctuation = false, timestampSupportHint = null),
        groupId = null,
        versionLabel = null,
    )
}
