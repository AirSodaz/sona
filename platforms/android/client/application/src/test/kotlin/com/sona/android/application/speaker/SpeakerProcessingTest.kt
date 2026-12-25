package com.sona.android.application.speaker

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SpeakerProcessingTest {
    private val segModel = InstalledSpeakerModel(
        id = DEFAULT_SPEAKER_SEGMENTATION_MODEL_ID,
        name = "Pyannote 3.0",
        kind = SpeakerModelKind.SEGMENTATION,
        installPath = "/models/seg",
        sizeBytes = 6_000_000L,
    )
    private val embModel = InstalledSpeakerModel(
        id = DEFAULT_SPEAKER_EMBEDDING_MODEL_ID,
        name = "CAMPPlus",
        kind = SpeakerModelKind.EMBEDDING,
        installPath = "/models/emb.onnx",
        sizeBytes = 28_000_000L,
    )

    @Test
    fun `profile readiness matches desktop duration and count rules`() {
        val shortOnly = SpeakerProfileRecord(
            id = "p1",
            name = "A",
            samples = listOf(SpeakerProfileSample("s1", "/a.wav", "a", 3.9f)),
        )
        assertEquals(SpeakerProfileReadiness.NOT_READY, shortOnly.readiness)

        val limited = SpeakerProfileRecord(
            id = "p2",
            name = "B",
            samples = listOf(SpeakerProfileSample("s1", "/b.wav", "b", 10.0f)),
        )
        assertEquals(SpeakerProfileReadiness.LIMITED, limited.readiness)

        val ready = SpeakerProfileRecord(
            id = "p3",
            name = "C",
            samples = listOf(
                SpeakerProfileSample("s1", "/c1.wav", "c1", 10.0f),
                SpeakerProfileSample("s2", "/c2.wav", "c2", 12.0f),
            ),
        )
        assertEquals(SpeakerProfileReadiness.READY, ready.readiness)

        val pendingDownload = SpeakerProfileRecord(
            id = "p4",
            name = "D",
            samples = listOf(
                SpeakerProfileSample("s1", "/d1.wav", "d1", 10.0f),
                SpeakerProfileSample("s2", "", "d2", 12.0f),
            ),
        )
        assertEquals(1, pendingDownload.usableSamples.size)
        assertEquals(10.0f, pendingDownload.usableDurationSeconds, 0.001f)
        assertEquals(SpeakerProfileReadiness.LIMITED, pendingDownload.readiness)
    }

    @Test
    fun `batch speaker resolution respects override and installed models`() {
        val config = LocalSpeakerConfig(batchEnabled = false, sensitivity = SpeakerDiarizationSensitivity.STRICT)
        assertNull(resolveLocalBatchSpeakerRequest(config, listOf(segModel, embModel), overrideEnabled = null, projectId = null))
        assertTrue(isLocalBatchSpeakerReady(config, listOf(segModel, embModel)))

        val forced = resolveLocalBatchSpeakerRequest(config, listOf(segModel, embModel), overrideEnabled = true, projectId = "proj-1")
        assertNotNull(forced)
        assertEquals("/models/seg", forced!!.segmentationModelPath)
        assertEquals("/models/emb.onnx", forced.embeddingModelPath)
        assertEquals(SpeakerDiarizationSensitivity.STRICT, forced.sensitivity)
        assertEquals("proj-1", forced.projectId)

        assertFalse(isLocalBatchSpeakerReady(config, listOf(segModel)))
        assertNull(resolveLocalBatchSpeakerRequest(config.copy(batchEnabled = true), listOf(segModel), overrideEnabled = null, projectId = null))
    }

    @Test
    fun `live and cloud voiceprint requests require embedding model only`() {
        val liveConfig = LocalSpeakerConfig(liveEnabled = true, batchEnabled = false)
        val live = resolveLiveSpeakerRequest(liveConfig, listOf(embModel), projectId = null)
        assertNotNull(live)
        assertNull(live!!.segmentationModelPath)
        assertEquals("/models/emb.onnx", live.embeddingModelPath)

        val cloudConfig = LocalSpeakerConfig(batchEmbeddingModelId = DEFAULT_SPEAKER_EMBEDDING_MODEL_ID)
        val cloud = resolveCloudVoiceprintSpeakerRequest(cloudConfig, listOf(embModel), projectId = "p1")
        assertNotNull(cloud)
        assertEquals("/models/emb.onnx", cloud!!.embeddingModelPath)
        val defaultCloud = resolveCloudVoiceprintSpeakerRequest(LocalSpeakerConfig(), listOf(embModel), projectId = null)
        assertNotNull(defaultCloud)
        assertEquals("/models/emb.onnx", defaultCloud!!.embeddingModelPath)
        assertNull(resolveCloudVoiceprintSpeakerRequest(LocalSpeakerConfig(), emptyList(), projectId = null))

        assertEquals(
            DEFAULT_SPEAKER_EMBEDDING_MODEL_ID,
            effectiveSpeakerEmbeddingModelId(LocalSpeakerConfig(), SpeakerScenario.BATCH, listOf(embModel)),
        )
        assertEquals(
            "",
            effectiveSpeakerEmbeddingModelId(LocalSpeakerConfig(), SpeakerScenario.BATCH, emptyList()),
        )
        assertEquals(
            DEFAULT_SPEAKER_SEGMENTATION_MODEL_ID,
            effectiveSpeakerSegmentationModelId(LocalSpeakerConfig(), SpeakerScenario.BATCH, listOf(segModel)),
        )
        assertEquals(
            "",
            effectiveSpeakerSegmentationModelId(LocalSpeakerConfig(), SpeakerScenario.LIVE, listOf(segModel)),
        )
    }
}
