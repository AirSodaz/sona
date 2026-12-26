package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.CompanionModelKind
import com.sona.android.application.recording.DEFAULT_PUNCTUATION_MODEL_ID
import com.sona.android.application.recording.DEFAULT_VAD_MODEL_ID
import com.sona.android.application.recording.LocalAsrDownloadCancelHandle
import com.sona.android.application.recording.LocalAsrDownloadProgress
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalAsrDownloadStage
import com.sona.android.application.settings.MirrorPreferences
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.sona_uniffi_bind.FfiInstalledCompanionModel
import uniffi.sona_uniffi_bind.FfiInterruptedDownloadInfo
import uniffi.sona_uniffi_bind.FfiLanguageMode
import uniffi.sona_uniffi_bind.FfiModelDownloadObserver
import uniffi.sona_uniffi_bind.FfiModelDownloadProgress
import uniffi.sona_uniffi_bind.FfiModelDownloadStage
import uniffi.sona_uniffi_bind.FfiModelRules
import uniffi.sona_uniffi_bind.FfiPresetModel

class UniffiCompanionModelAdapterTest {
    @Test
    fun `catalog adapter filters vad and punctuation presets and sorts recommended first`() = runTest {
        val adapter = UniffiCompanionModelCatalogAdapter(
            presetModelsProvider = {
                listOf(
                    preset("sensevoice", "SenseVoice", "sensevoice", "~240 MB"),
                    preset("silero-v5-vad", "Silero VAD v5", "vad", "~2.2 MB"),
                    preset(DEFAULT_VAD_MODEL_ID, "FireRedVAD", "vad", "~2.2 MB", engine = "ort"),
                    preset("punct-pcs-47lang-int8", "PunctCapSeg", "punctuation", "~57 MB", engine = "ort", versionLabel = "Lite Int8"),
                    preset(DEFAULT_PUNCTUATION_MODEL_ID, "FireRedPunc", "punctuation", "~155 MB", engine = "ort"),
                )
            },
        )

        val models = adapter.loadModels()
        assertEquals(4, models.size)
        assertTrue(models.take(2).all { it.isRecommended })
        assertEquals(DEFAULT_VAD_MODEL_ID, models[0].id)
        assertEquals(CompanionModelKind.VAD, models[0].kind)
        assertEquals("ort", models[0].engine)
        val pcs = models.first { it.id == "punct-pcs-47lang-int8" }
        assertEquals("PunctCapSeg · Lite Int8", pcs.displayLabel)
    }

    @Test
    fun `storage adapter lists downloads validates and deletes companions`() = runTest {
        var deletedId: String? = null
        var discardedId: String? = null
        val bindings = object : UniffiCompanionModelStorageBindings {
            override fun list(modelsDir: String): List<FfiInstalledCompanionModel> = listOf(
                FfiInstalledCompanionModel(
                    id = "silero-v5-vad",
                    name = "Silero VAD v5",
                    modelType = "vad",
                    installPath = "$modelsDir/silero_vad_v5.onnx",
                    sizeBytes = 2048uL,
                ),
            )

            override suspend fun download(
                modelId: String,
                modelsDir: String,
                mirrorPreferences: MirrorPreferences,
                cancelHandle: LocalAsrDownloadCancelHandle?,
                observer: FfiModelDownloadObserver,
            ): FfiInstalledCompanionModel {
                observer.onProgress(
                    FfiModelDownloadProgress(
                        modelId = modelId,
                        componentModelId = modelId,
                        stage = FfiModelDownloadStage.DOWNLOADING,
                        downloadedBytes = 512uL,
                        totalBytes = 1024uL,
                    ),
                )
                return FfiInstalledCompanionModel(
                    id = modelId,
                    name = "FireRedVAD",
                    modelType = "vad",
                    installPath = "$modelsDir/$modelId",
                    sizeBytes = 1024uL,
                )
            }

            override fun inspectInterrupted(
                modelsDir: String,
                modelIds: List<String>,
            ): List<FfiInterruptedDownloadInfo> = listOf(
                FfiInterruptedDownloadInfo(
                    modelId = "firered-punc-q8w",
                    downloadedBytes = 4096uL,
                    totalBytes = 8192uL,
                    percentage = 50u,
                ),
            )

            override fun discardInterrupted(modelId: String, modelsDir: String): Boolean {
                discardedId = modelId
                return true
            }

            override suspend fun validate(modelId: String, modelsDir: String): Boolean = true

            override fun delete(modelId: String, modelsDir: String) {
                deletedId = modelId
            }
        }

        val adapter = UniffiCompanionModelStorageAdapter("/data/models", bindings)
        val listed = adapter.listInstalledModels().single()
        assertEquals("silero-v5-vad", listed.id)
        assertEquals(CompanionModelKind.VAD, listed.kind)

        val progressEvents = mutableListOf<LocalAsrDownloadProgress>()
        val downloaded = adapter.downloadModel(
            modelId = DEFAULT_VAD_MODEL_ID,
            progress = LocalAsrDownloadProgressListener(progressEvents::add),
        )
        assertEquals(DEFAULT_VAD_MODEL_ID, downloaded.id)
        assertEquals(LocalAsrDownloadStage.DOWNLOADING, progressEvents.single().stage)

        val interrupted = adapter.inspectInterruptedDownloads(listOf("firered-punc-q8w"))
        assertEquals(50, interrupted["firered-punc-q8w"]?.percentage)
        assertTrue(adapter.discardInterruptedDownload("firered-punc-q8w"))
        assertEquals("firered-punc-q8w", discardedId)
        assertTrue(adapter.validateModel(DEFAULT_VAD_MODEL_ID))

        adapter.deleteModel(DEFAULT_VAD_MODEL_ID)
        assertEquals(DEFAULT_VAD_MODEL_ID, deletedId)
    }

    private fun preset(
        id: String,
        name: String,
        type: String,
        size: String,
        engine: String = "sherpa-onnx",
        versionLabel: String? = null,
    ) = FfiPresetModel(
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
        engine = engine,
        ratings = null,
        labels = emptyList(),
        rules = FfiModelRules(requiresVad = false, requiresPunctuation = false, timestampSupportHint = null),
        groupId = null,
        versionLabel = versionLabel,
    )
}
