package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.LocalAsrDownloadCancelHandle
import com.sona.android.application.recording.LocalAsrDownloadErrorKind
import com.sona.android.application.recording.LocalAsrDownloadException
import com.sona.android.application.recording.LocalAsrDownloadProgress
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalAsrDownloadStage
import com.sona.android.application.settings.DownloadMirror
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.MirrorPreferences
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.sona_uniffi_bind.FfiInstalledLocalAsrModel
import uniffi.sona_uniffi_bind.FfiInterruptedDownloadInfo
import uniffi.sona_uniffi_bind.FfiModelDownloadObserver
import uniffi.sona_uniffi_bind.FfiModelDownloadProgress
import uniffi.sona_uniffi_bind.FfiModelDownloadStage
import uniffi.sona_uniffi_bind.FfiModelFileConfig
import uniffi.sona_uniffi_bind.FfiModelRules
import uniffi.sona_uniffi_bind.SonaCoreBindingException

class UniffiLocalAsrModelStorageAdapterTest {
    @Test
    fun `maps installed model and download progress from generated bindings`() = runTest {
        val bindings = FakeBindings()
        val adapter = UniffiLocalAsrModelStorageAdapter("/data/models", bindings)
        val progress = mutableListOf<LocalAsrDownloadProgress>()

        val listed = adapter.listInstalledModels(4).single()
        val downloaded = adapter.downloadModel(
            "sensevoice",
            4,
            DownloadMirror.GH_NET,
            LocalAsrDownloadProgressListener(progress::add),
        )

        assertEquals("sensevoice", listed.id)
        assertEquals(GitHubMirrorStrategy.GH_NET, bindings.lastMirrorPreferences?.githubMirror)
        assertEquals("SenseVoice", listed.displayName)
        assertEquals("/data/models/sensevoice", listed.config.modelPath)
        assertEquals("model.int8.onnx", listed.config.fileConfig?.model)
        assertEquals("/data/models/silero_vad.onnx", listed.config.vadModel)
        assertEquals(setOf(AsrMode.STREAMING, AsrMode.BATCH), listed.supportedModes)
        assertEquals(listed, downloaded)
        assertEquals(LocalAsrDownloadStage.VERIFYING, progress.single().stage)
        assertEquals(12L, progress.single().downloadedBytes)
        assertEquals("silero-vad", progress.single().componentModelId)
        assertTrue(progress.single().isCompanionComponent)
        assertTrue(adapter.validateModel("sensevoice"))

        adapter.deleteModel("sensevoice")
        assertEquals("sensevoice", bindings.deletedModelId)
        assertEquals("/data/models", bindings.deletedModelsDir)
    }

    @Test
    fun `inspects and discards interrupted downloads and lists companions`() = runTest {
        val bindings = FakeBindings(
            interrupted = listOf(
                FfiInterruptedDownloadInfo(
                    modelId = "sensevoice",
                    downloadedBytes = 1024uL,
                    totalBytes = 4096uL,
                    percentage = 25u,
                ),
            ),
            companions = listOf("silero-v5-vad"),
        )
        val adapter = UniffiLocalAsrModelStorageAdapter("/data/models", bindings)

        val interrupted = adapter.inspectInterruptedDownloads(listOf("sensevoice"))
        assertEquals(1, interrupted.size)
        assertEquals(1024L, interrupted["sensevoice"]?.downloadedBytes)
        assertEquals(25, interrupted["sensevoice"]?.percentage)

        assertTrue(adapter.discardInterruptedDownload("sensevoice"))
        assertEquals("sensevoice", bindings.discardedModelId)
        assertEquals(setOf("silero-v5-vad"), adapter.listInstalledCompanionModelIds())
    }

    @Test
    fun `maps UniFFI ModelDownload exception codes to typed download errors`() = runTest {
        val bindings = FakeBindings(
            downloadError = SonaCoreBindingException.ModelDownload(
                code = "hash_mismatch",
                reason = "checksum mismatch",
            ),
        )
        val adapter = UniffiLocalAsrModelStorageAdapter("/data/models", bindings)

        val error = runCatching {
            adapter.downloadModel("sensevoice", 2, MirrorPreferences(), null) {}
        }.exceptionOrNull() as LocalAsrDownloadException

        assertEquals(LocalAsrDownloadErrorKind.HASH_MISMATCH, error.kind)
        assertEquals("checksum mismatch", error.message)
    }

    @Test
    fun `installed catalog models resolve clean display names without int8`() {
        val adapter = UniffiLocalAsrModelStorageAdapter(
            "/data/models",
            FakeBindings(
                customModels = listOf(
                    installedModel(
                        numThreads = 2u,
                        id = "sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25",
                        displayName = "Qwen3 ASR 0.6B Int8",
                    ),
                    installedModel(
                        numThreads = 2u,
                        id = "sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27",
                        displayName = "Moonshine Tiny En Quantized",
                    ),
                ),
            ),
        )

        val models = adapter.listInstalledModels(2)
        assertEquals(listOf("Qwen3 ASR 0.6B", "Moonshine Tiny EN"), models.map { it.displayName })
    }
}

private class FakeBindings(
    private val customModels: List<FfiInstalledLocalAsrModel>? = null,
    private val interrupted: List<FfiInterruptedDownloadInfo> = emptyList(),
    private val companions: List<String> = emptyList(),
    private val downloadError: Throwable? = null,
) : UniffiLocalAsrModelStorageBindings {
    var deletedModelId: String? = null
    var deletedModelsDir: String? = null
    var discardedModelId: String? = null
    var lastMirrorPreferences: MirrorPreferences? = null

    override fun list(modelsDir: String, numThreads: UInt): List<FfiInstalledLocalAsrModel> =
        customModels ?: listOf(installedModel(numThreads))

    override suspend fun download(
        modelId: String,
        modelsDir: String,
        numThreads: UInt,
        mirrorPreferences: MirrorPreferences,
        cancelHandle: LocalAsrDownloadCancelHandle?,
        observer: FfiModelDownloadObserver,
    ): FfiInstalledLocalAsrModel {
        lastMirrorPreferences = mirrorPreferences
        downloadError?.let { throw it }
        observer.onProgress(
            FfiModelDownloadProgress(
                modelId = modelId,
                componentModelId = "silero-vad",
                stage = FfiModelDownloadStage.VERIFYING,
                downloadedBytes = 12uL,
                totalBytes = 20uL,
            ),
        )
        return installedModel(numThreads)
    }

    override fun inspectInterrupted(
        modelsDir: String,
        modelIds: List<String>,
    ): List<FfiInterruptedDownloadInfo> = interrupted

    override fun discardInterrupted(modelId: String, modelsDir: String): Boolean {
        discardedModelId = modelId
        return true
    }

    override fun listInstalledCompanions(modelsDir: String): List<String> = companions

    override suspend fun validate(modelId: String, modelsDir: String): Boolean = true

    override fun delete(modelId: String, modelsDir: String) {
        deletedModelId = modelId
        deletedModelsDir = modelsDir
    }
}

private fun installedModel(
    numThreads: UInt,
    id: String = "sensevoice",
    displayName: String = "SenseVoice Int8",
) = FfiInstalledLocalAsrModel(
    id = id,
    displayName = displayName,
    modelPath = "/data/models/sensevoice",
    modelType = "sensevoice",
    modes = listOf("streaming", "batch"),
    sizeBytes = 42uL,
    numThreads = numThreads,
    vadModelPath = "/data/models/silero_vad.onnx",
    punctuationModelPath = null,
    files = FfiModelFileConfig(
        encoder = null,
        decoder = null,
        model = "model.int8.onnx",
        joiner = null,
        tokens = "tokens.txt",
        convFrontend = null,
        encoderAdaptor = null,
        llm = null,
        embedding = null,
        tokenizer = null,
        mmproj = null,
        preprocessor = null,
        uncachedDecoder = null,
        cachedDecoder = null,
        mergedDecoder = null,
    ),
    rules = FfiModelRules(
        requiresVad = true,
        requiresPunctuation = false,
        timestampSupportHint = null,
    ),
)
