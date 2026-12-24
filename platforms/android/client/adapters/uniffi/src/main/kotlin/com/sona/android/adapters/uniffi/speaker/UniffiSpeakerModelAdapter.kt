package com.sona.android.adapters.uniffi.speaker

import com.sona.android.adapters.uniffi.recording.NativeDownloadCancelHandle
import com.sona.android.adapters.uniffi.recording.parseSizeBytes
import com.sona.android.adapters.uniffi.recording.toApplication
import com.sona.android.adapters.uniffi.recording.toDownloadException
import com.sona.android.adapters.uniffi.recording.toFfi
import com.sona.android.application.recording.InterruptedLocalAsrDownload
import com.sona.android.application.recording.LocalAsrDownloadCancelHandle
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.settings.MirrorPreferences
import com.sona.android.application.speaker.DEFAULT_SPEAKER_EMBEDDING_MODEL_ID
import com.sona.android.application.speaker.DEFAULT_SPEAKER_SEGMENTATION_MODEL_ID
import com.sona.android.application.speaker.InstalledSpeakerModel
import com.sona.android.application.speaker.SpeakerModelCatalogItem
import com.sona.android.application.speaker.SpeakerModelCatalogPort
import com.sona.android.application.speaker.SpeakerModelKind
import com.sona.android.application.speaker.SpeakerModelStoragePort
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.sona_uniffi_bind.FfiDownloadCancelHandle
import uniffi.sona_uniffi_bind.FfiInstalledSpeakerModel
import uniffi.sona_uniffi_bind.FfiInterruptedDownloadInfo
import uniffi.sona_uniffi_bind.FfiModelDownloadObserver
import uniffi.sona_uniffi_bind.FfiModelDownloadProgress
import uniffi.sona_uniffi_bind.FfiPresetModel
import uniffi.sona_uniffi_bind.SonaCoreBindingException
import uniffi.sona_uniffi_bind.deleteSpeakerModel
import uniffi.sona_uniffi_bind.discardInterruptedSpeakerDownload
import uniffi.sona_uniffi_bind.downloadSpeakerModelWithCancel
import uniffi.sona_uniffi_bind.inspectInterruptedSpeakerDownloads
import uniffi.sona_uniffi_bind.listInstalledSpeakerModels
import uniffi.sona_uniffi_bind.presetModels
import uniffi.sona_uniffi_bind.validateSpeakerModel

class UniffiSpeakerModelCatalogAdapter(
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val presetModelsProvider: () -> List<FfiPresetModel> = ::presetModels,
) : SpeakerModelCatalogPort {
    override suspend fun loadModels(): List<SpeakerModelCatalogItem> = withContext(ioDispatcher) {
        presetModelsProvider()
            .mapNotNull { preset ->
                val kind = SpeakerModelKind.fromModelType(preset.modelType) ?: return@mapNotNull null
                val exactBytes = preset.artifacts.mapNotNull { artifact ->
                    artifact.sizeBytes?.coerceAtMost(Long.MAX_VALUE.toULong())?.toLong()
                }.takeIf { it.isNotEmpty() }?.sum()
                val recommended = preset.id == DEFAULT_SPEAKER_SEGMENTATION_MODEL_ID ||
                    preset.id == DEFAULT_SPEAKER_EMBEDDING_MODEL_ID
                SpeakerModelCatalogItem(
                    id = preset.id,
                    name = preset.name,
                    kind = kind,
                    sizeLabel = preset.size,
                    estimatedSizeBytes = exactBytes ?: parseSizeBytes(preset.size),
                    accuracy = preset.ratings?.accuracy?.toInt(),
                    speed = preset.ratings?.speed?.toInt(),
                    isRecommended = recommended,
                )
            }
            .sortedWith(
                compareByDescending<SpeakerModelCatalogItem> { it.isRecommended }
                    .thenBy { it.estimatedSizeBytes },
            )
    }
}

internal interface UniffiSpeakerModelStorageBindings {
    fun list(modelsDir: String): List<FfiInstalledSpeakerModel>
    fun createCancelHandle(): LocalAsrDownloadCancelHandle = LocalAsrDownloadCancelHandle {}
    suspend fun download(
        modelId: String,
        modelsDir: String,
        mirrorPreferences: MirrorPreferences,
        cancelHandle: LocalAsrDownloadCancelHandle?,
        observer: FfiModelDownloadObserver,
    ): FfiInstalledSpeakerModel
    fun inspectInterrupted(modelsDir: String, modelIds: List<String>): List<FfiInterruptedDownloadInfo>
    fun discardInterrupted(modelId: String, modelsDir: String): Boolean
    suspend fun validate(modelId: String, modelsDir: String): Boolean
    fun delete(modelId: String, modelsDir: String)
}

private class SpeakerCancelHandleWrapper(
    override val native: FfiDownloadCancelHandle,
) : NativeDownloadCancelHandle {
    override fun cancel() = native.cancel()
}

internal object GeneratedUniffiSpeakerModelStorageBindings : UniffiSpeakerModelStorageBindings {
    override fun list(modelsDir: String): List<FfiInstalledSpeakerModel> =
        listInstalledSpeakerModels(modelsDir)

    override fun createCancelHandle(): LocalAsrDownloadCancelHandle =
        SpeakerCancelHandleWrapper(FfiDownloadCancelHandle())

    override suspend fun download(
        modelId: String,
        modelsDir: String,
        mirrorPreferences: MirrorPreferences,
        cancelHandle: LocalAsrDownloadCancelHandle?,
        observer: FfiModelDownloadObserver,
    ): FfiInstalledSpeakerModel {
        val native = (cancelHandle as? NativeDownloadCancelHandle)?.native ?: FfiDownloadCancelHandle()
        return downloadSpeakerModelWithCancel(
            modelId = modelId,
            modelsDir = modelsDir,
            mirrorPreferences = mirrorPreferences.toFfi(),
            cancelHandle = native,
            observer = observer,
        )
    }

    override fun inspectInterrupted(
        modelsDir: String,
        modelIds: List<String>,
    ): List<FfiInterruptedDownloadInfo> =
        inspectInterruptedSpeakerDownloads(modelsDir, modelIds)

    override fun discardInterrupted(modelId: String, modelsDir: String): Boolean =
        discardInterruptedSpeakerDownload(modelId, modelsDir)

    override suspend fun validate(modelId: String, modelsDir: String): Boolean =
        validateSpeakerModel(modelId, modelsDir)

    override fun delete(modelId: String, modelsDir: String) {
        deleteSpeakerModel(modelId, modelsDir)
    }
}

class UniffiSpeakerModelStorageAdapter internal constructor(
    private val modelsDir: String,
    private val bindings: UniffiSpeakerModelStorageBindings,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
) : SpeakerModelStoragePort {
    constructor(modelsDir: String) : this(
        modelsDir = modelsDir,
        bindings = GeneratedUniffiSpeakerModelStorageBindings,
    )

    init {
        require(modelsDir.isNotBlank()) { "Models directory must not be blank." }
    }

    override suspend fun listInstalledModels(): List<InstalledSpeakerModel> = withContext(ioDispatcher) {
        bindings.list(modelsDir).mapNotNull { model ->
            val kind = SpeakerModelKind.fromModelType(model.modelType) ?: return@mapNotNull null
            InstalledSpeakerModel(
                id = model.id,
                name = model.name,
                kind = kind,
                installPath = model.installPath,
                sizeBytes = model.sizeBytes.coerceAtMost(Long.MAX_VALUE.toULong()).toLong(),
            )
        }
    }

    override fun createDownloadCancelHandle(): LocalAsrDownloadCancelHandle =
        bindings.createCancelHandle()

    override suspend fun downloadModel(
        modelId: String,
        mirrorPreferences: MirrorPreferences,
        cancelHandle: LocalAsrDownloadCancelHandle?,
        progress: LocalAsrDownloadProgressListener,
    ): InstalledSpeakerModel = withContext(ioDispatcher) {
        try {
            val installed = bindings.download(
                modelId = modelId,
                modelsDir = modelsDir,
                mirrorPreferences = mirrorPreferences,
                cancelHandle = cancelHandle,
                observer = object : FfiModelDownloadObserver {
                    override fun onProgress(event: FfiModelDownloadProgress) {
                        progress.onProgress(event.toApplication())
                    }
                },
            )
            val kind = SpeakerModelKind.fromModelType(installed.modelType)
                ?: throw IllegalStateException("Unexpected speaker model type: ${installed.modelType}")
            InstalledSpeakerModel(
                id = installed.id,
                name = installed.name,
                kind = kind,
                installPath = installed.installPath,
                sizeBytes = installed.sizeBytes.coerceAtMost(Long.MAX_VALUE.toULong()).toLong(),
            )
        } catch (error: SonaCoreBindingException.ModelDownload) {
            throw error.toDownloadException()
        }
    }

    override suspend fun inspectInterruptedDownloads(
        modelIds: List<String>,
    ): Map<String, InterruptedLocalAsrDownload> = withContext(ioDispatcher) {
        if (modelIds.isEmpty()) return@withContext emptyMap()
        bindings.inspectInterrupted(modelsDir, modelIds)
            .associate { info -> info.modelId to info.toApplication() }
    }

    override suspend fun discardInterruptedDownload(modelId: String): Boolean =
        withContext(ioDispatcher) {
            bindings.discardInterrupted(modelId, modelsDir)
        }

    override suspend fun validateModel(modelId: String): Boolean = withContext(ioDispatcher) {
        bindings.validate(modelId, modelsDir)
    }

    override suspend fun deleteModel(modelId: String) {
        withContext(ioDispatcher) {
            bindings.delete(modelId, modelsDir)
        }
    }
}
