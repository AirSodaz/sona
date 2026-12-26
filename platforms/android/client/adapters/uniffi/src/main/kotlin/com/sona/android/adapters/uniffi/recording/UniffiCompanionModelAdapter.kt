package com.sona.android.adapters.uniffi.recording

import com.sona.android.adapters.uniffi.config.LocalModelsDeviceDto
import com.sona.android.adapters.uniffi.config.UniffiUnifiedConfigRepository
import com.sona.android.application.recording.CompanionModelCatalogItem
import com.sona.android.application.recording.CompanionModelCatalogPort
import com.sona.android.application.recording.CompanionModelKind
import com.sona.android.application.recording.CompanionModelStoragePort
import com.sona.android.application.recording.CompanionSettingsPort
import com.sona.android.application.recording.DEFAULT_PUNCTUATION_MODEL_ID
import com.sona.android.application.recording.DEFAULT_VAD_MODEL_ID
import com.sona.android.application.recording.InstalledCompanionModel
import com.sona.android.application.recording.InterruptedLocalAsrDownload
import com.sona.android.application.recording.LocalAsrDownloadCancelHandle
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalCompanionConfig
import com.sona.android.application.recording.normalizeCompanionModelRef
import com.sona.android.application.settings.MirrorPreferences
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.util.concurrent.ConcurrentHashMap
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import uniffi.sona_uniffi_bind.FfiDownloadCancelHandle
import uniffi.sona_uniffi_bind.FfiInstalledCompanionModel
import uniffi.sona_uniffi_bind.FfiInterruptedDownloadInfo
import uniffi.sona_uniffi_bind.FfiModelDownloadObserver
import uniffi.sona_uniffi_bind.FfiModelDownloadProgress
import uniffi.sona_uniffi_bind.FfiPresetModel
import uniffi.sona_uniffi_bind.SonaCoreBindingException
import uniffi.sona_uniffi_bind.deleteCompanionModel
import uniffi.sona_uniffi_bind.discardInterruptedCompanionDownload
import uniffi.sona_uniffi_bind.downloadCompanionModelWithCancel
import uniffi.sona_uniffi_bind.inspectInterruptedCompanionDownloads
import uniffi.sona_uniffi_bind.listInstalledCompanionModels
import uniffi.sona_uniffi_bind.presetModels
import uniffi.sona_uniffi_bind.validateCompanionModel

class UniffiCompanionModelCatalogAdapter(
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val presetModelsProvider: () -> List<FfiPresetModel> = ::presetModels,
) : CompanionModelCatalogPort {
    override suspend fun loadModels(): List<CompanionModelCatalogItem> = withContext(ioDispatcher) {
        presetModelsProvider()
            .mapNotNull { preset ->
                val kind = CompanionModelKind.fromModelType(preset.modelType) ?: return@mapNotNull null
                val exactBytes = if (preset.artifacts.isNotEmpty() && preset.artifacts.all { it.sizeBytes != null }) {
                    preset.artifacts.sumOf { artifact ->
                        artifact.sizeBytes!!.coerceAtMost(Long.MAX_VALUE.toULong()).toLong()
                    }
                } else {
                    null
                }
                val recommended = preset.isRecommended ||
                    preset.id == DEFAULT_VAD_MODEL_ID ||
                    preset.id == DEFAULT_PUNCTUATION_MODEL_ID
                CompanionModelCatalogItem(
                    id = preset.id,
                    name = preset.name,
                    versionLabel = preset.versionLabel?.takeIf { it.isNotBlank() },
                    kind = kind,
                    engine = preset.engine.ifBlank { "sherpa-onnx" },
                    languages = preset.languages,
                    sizeLabel = preset.size,
                    estimatedSizeBytes = exactBytes ?: parseSizeBytes(preset.size),
                    accuracy = preset.ratings?.accuracy?.toInt(),
                    speed = preset.ratings?.speed?.toInt(),
                    isRecommended = recommended,
                )
            }
            .sortedWith(
                compareByDescending<CompanionModelCatalogItem> { it.isRecommended }
                    .thenBy { it.estimatedSizeBytes },
            )
    }
}

internal interface UniffiCompanionModelStorageBindings {
    fun list(modelsDir: String): List<FfiInstalledCompanionModel>
    fun createCancelHandle(): LocalAsrDownloadCancelHandle = LocalAsrDownloadCancelHandle {}
    suspend fun download(
        modelId: String,
        modelsDir: String,
        mirrorPreferences: MirrorPreferences,
        cancelHandle: LocalAsrDownloadCancelHandle?,
        observer: FfiModelDownloadObserver,
    ): FfiInstalledCompanionModel
    fun inspectInterrupted(modelsDir: String, modelIds: List<String>): List<FfiInterruptedDownloadInfo>
    fun discardInterrupted(modelId: String, modelsDir: String): Boolean
    suspend fun validate(modelId: String, modelsDir: String): Boolean
    fun delete(modelId: String, modelsDir: String)
}

private class CompanionCancelHandleWrapper(
    override val native: FfiDownloadCancelHandle,
) : NativeDownloadCancelHandle {
    override fun cancel() = native.cancel()
}

internal object GeneratedUniffiCompanionModelStorageBindings : UniffiCompanionModelStorageBindings {
    override fun list(modelsDir: String): List<FfiInstalledCompanionModel> =
        listInstalledCompanionModels(modelsDir)

    override fun createCancelHandle(): LocalAsrDownloadCancelHandle =
        CompanionCancelHandleWrapper(FfiDownloadCancelHandle())

    override suspend fun download(
        modelId: String,
        modelsDir: String,
        mirrorPreferences: MirrorPreferences,
        cancelHandle: LocalAsrDownloadCancelHandle?,
        observer: FfiModelDownloadObserver,
    ): FfiInstalledCompanionModel {
        val native = (cancelHandle as? NativeDownloadCancelHandle)?.native ?: FfiDownloadCancelHandle()
        return downloadCompanionModelWithCancel(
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
        inspectInterruptedCompanionDownloads(modelsDir, modelIds)

    override fun discardInterrupted(modelId: String, modelsDir: String): Boolean =
        discardInterruptedCompanionDownload(modelId, modelsDir)

    override suspend fun validate(modelId: String, modelsDir: String): Boolean =
        validateCompanionModel(modelId, modelsDir)

    override fun delete(modelId: String, modelsDir: String) {
        deleteCompanionModel(modelId, modelsDir)
    }
}

class UniffiCompanionModelStorageAdapter internal constructor(
    private val modelsDir: String,
    private val bindings: UniffiCompanionModelStorageBindings,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
) : CompanionModelStoragePort {
    constructor(modelsDir: String) : this(
        modelsDir = modelsDir,
        bindings = GeneratedUniffiCompanionModelStorageBindings,
    )

    private val modelMutexById = ConcurrentHashMap<String, Mutex>()

    private fun mutexFor(modelId: String): Mutex = modelMutexById.getOrPut(modelId) { Mutex() }

    init {
        require(modelsDir.isNotBlank()) { "Models directory must not be blank." }
    }

    override suspend fun listInstalledModels(): List<InstalledCompanionModel> = withContext(ioDispatcher) {
        bindings.list(modelsDir).mapNotNull { model ->
            val kind = CompanionModelKind.fromModelType(model.modelType) ?: return@mapNotNull null
            InstalledCompanionModel(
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
    ): InstalledCompanionModel = mutexFor(modelId).withLock {
        withContext(ioDispatcher) {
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
                val kind = CompanionModelKind.fromModelType(installed.modelType)
                    ?: throw IllegalStateException("Unexpected companion model type: ${installed.modelType}")
                InstalledCompanionModel(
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
    }

    override suspend fun inspectInterruptedDownloads(
        modelIds: List<String>,
    ): Map<String, InterruptedLocalAsrDownload> = withContext(ioDispatcher) {
        if (modelIds.isEmpty()) return@withContext emptyMap()
        bindings.inspectInterrupted(modelsDir, modelIds)
            .associate { info -> info.modelId to info.toApplication() }
    }

    override suspend fun discardInterruptedDownload(modelId: String): Boolean =
        mutexFor(modelId).withLock {
            withContext(ioDispatcher) {
                bindings.discardInterrupted(modelId, modelsDir)
            }
        }

    override suspend fun validateModel(modelId: String): Boolean = mutexFor(modelId).withLock {
        withContext(ioDispatcher) {
            bindings.validate(modelId, modelsDir)
        }
    }

    override suspend fun deleteModel(modelId: String) {
        mutexFor(modelId).withLock {
            withContext(ioDispatcher) {
                bindings.delete(modelId, modelsDir)
            }
        }
    }
}

/**
 * Persists desktop-aligned live/batch VAD and punctuation model selections inside
 * SQLite `config_device.localModels` via [UniffiUnifiedConfigRepository].
 */
class UniffiCompanionSettingsAdapter(
    private val unifiedConfig: UniffiUnifiedConfigRepository,
) : CompanionSettingsPort {
    override val settings: Flow<LocalCompanionConfig> =
        unifiedConfig.deviceFlow
            .map { it.localModels.toCompanionDomain() }
            .distinctUntilChanged()

    override suspend fun load(): LocalCompanionConfig =
        unifiedConfig.currentDevice().localModels.toCompanionDomain()

    override suspend fun update(
        transform: (LocalCompanionConfig) -> LocalCompanionConfig,
    ): LocalCompanionConfig {
        val updated = unifiedConfig.updateDevice { current ->
            val currentDomain = current.localModels.toCompanionDomain()
            val next = transform(currentDomain)
            if (next == currentDomain) {
                return@updateDevice buildJsonObject {}
            }
            buildJsonObject {
                put(
                    "localModels",
                    buildJsonObject {
                        put("liveVadModelPath", next.liveVadModelPath)
                        put("batchVadModelPath", next.batchVadModelPath)
                        put("livePunctuationModelPath", next.livePunctuationModelPath)
                        put("batchPunctuationModelPath", next.batchPunctuationModelPath)
                    },
                )
            }
        }
        return updated.localModels.toCompanionDomain()
    }

    override suspend fun refreshFromStore() {
        unifiedConfig.reload()
    }
}

private fun LocalModelsDeviceDto.toCompanionDomain(): LocalCompanionConfig = LocalCompanionConfig(
    liveVadModelPath = normalizeCompanionModelRef(liveVadModelPath),
    batchVadModelPath = normalizeCompanionModelRef(batchVadModelPath),
    livePunctuationModelPath = normalizeCompanionModelRef(livePunctuationModelPath),
    batchPunctuationModelPath = normalizeCompanionModelRef(batchPunctuationModelPath),
)
