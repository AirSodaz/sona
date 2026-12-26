package com.sona.android.adapters.uniffi.settings

import com.sona.android.adapters.uniffi.config.AndroidDeviceDto
import com.sona.android.adapters.uniffi.config.AsrSelectionsDto
import com.sona.android.adapters.uniffi.config.DeviceConfigDto
import com.sona.android.adapters.uniffi.config.UniffiUnifiedConfigRepository
import com.sona.android.adapters.uniffi.config.UniffiUnifiedConfigRepository.Companion.toDomain
import com.sona.android.adapters.uniffi.config.UniffiUnifiedConfigRepository.Companion.toDto
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.COMPATIBLE_PUNCTUATION_MODEL_IDS
import com.sona.android.application.recording.COMPATIBLE_VAD_MODEL_IDS
import com.sona.android.application.recording.InterruptedLocalAsrDownload
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDeviceCapabilitiesPort
import com.sona.android.application.recording.LocalAsrDownloadCancelHandle
import com.sona.android.application.recording.LocalAsrDownloadErrorKind
import com.sona.android.application.recording.LocalAsrDownloadException
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrModelStoragePort
import com.sona.android.application.recording.LocalAsrModelValidation
import com.sona.android.application.recording.OnlineAsrCatalogPort
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.RecognitionSettings
import com.sona.android.application.recording.RecognitionSettingsPort
import com.sona.android.adapters.uniffi.recording.ModelFileMutexRegistry
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GeneralSettingsPort
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.buildJsonObject

class UniffiRecognitionSettingsAdapter(
    private val unifiedConfig: UniffiUnifiedConfigRepository,
    private val storage: LocalAsrModelStoragePort,
    private val deviceCapabilities: LocalAsrDeviceCapabilitiesPort,
    private val generalSettings: GeneralSettingsPort? = null,
    private val onlineCatalog: OnlineAsrCatalogPort? = null,
) : RecognitionSettingsPort {
    private fun mutexFor(modelId: String): Mutex =
        ModelFileMutexRegistry.mutexFor(modelId)

    override val settings: Flow<RecognitionSettings> = unifiedConfig.deviceFlow
        .map(::toSettings)
        .distinctUntilChanged()
        .flowOn(Dispatchers.IO)

    override suspend fun load(): RecognitionSettings = settings.first()

    override suspend fun selectModel(slot: AsrSelectionSlot, selection: AsrModelSelection?) {
        selection?.let { validateSelection(slot, it) }
        unifiedConfig.updateDevice { device ->
            val updatedAsr = when (slot) {
                AsrSelectionSlot.LIVE -> device.engineSelections.asr.copy(
                    live = selection.toDto(AsrMode.STREAMING),
                )
                AsrSelectionSlot.BATCH -> device.engineSelections.asr.copy(
                    batch = selection.toDto(AsrMode.BATCH),
                )
            }
            buildJsonObject {
                put(
                    "engineSelections",
                    buildJsonObject {
                        put("asr", updatedAsr.toJsonObject())
                    },
                )
            }
        }
    }

    override fun createDownloadCancelHandle(): LocalAsrDownloadCancelHandle =
        storage.createDownloadCancelHandle()

    override suspend fun downloadLocalModel(
        model: LocalAsrCatalogModel,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = downloadLocalModel(model, null, progress)

    override suspend fun downloadLocalModel(
        model: LocalAsrCatalogModel,
        cancelHandle: LocalAsrDownloadCancelHandle?,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = mutexFor(model.id).withLock {
        val capabilities = deviceCapabilities.detect()
        if (!capabilities.supported) {
            throw LocalAsrDownloadException(
                kind = LocalAsrDownloadErrorKind.DEVICE_UNSUPPORTED,
                message = "This device does not support local recognition.",
            )
        }
        val installedCompanions = runCatching { storage.listInstalledCompanionModelIds() }
            .getOrDefault(emptySet())
        val wasPrimaryInstalled = runCatching {
            storage.listInstalledModels(capabilities.recommendedThreads).any { it.id == model.id }
        }.getOrDefault(false)
        val extraCompanionBytes = estimateMissingCompanionBytes(model, installedCompanions)
        val primaryBytes = if (wasPrimaryInstalled) 0L else model.estimatedSizeBytes.coerceAtLeast(0L)
        val totalEstimatedBytes = primaryBytes + extraCompanionBytes
        if (
            !hasLocalModelDownloadStorage(
                capabilities.availableStorageBytes,
                totalEstimatedBytes,
            )
        ) {
            throw LocalAsrDownloadException(
                kind = LocalAsrDownloadErrorKind.INSUFFICIENT_STORAGE,
                message = "Not enough storage for this model.",
            )
        }
        val settings = generalSettings?.load() ?: GeneralSettings()
        var succeeded = false
        try {
            val installed = storage.downloadModel(
                modelId = model.id,
                numThreads = capabilities.recommendedThreads,
                mirrorPreferences = settings.mirrorPreferences,
                cancelHandle = cancelHandle,
                progress = progress,
            )
            succeeded = true
            unifiedConfig.updateDeviceAndroid { it.copy(localModelRevision = it.localModelRevision + 1) }
            installed
        } finally {
            if (!succeeded) {
                withContext(NonCancellable) {
                    val nowPrimaryInstalled = if (!wasPrimaryInstalled) {
                        runCatching {
                            storage.listInstalledModels(capabilities.recommendedThreads).any { it.id == model.id }
                        }.getOrDefault(false)
                    } else {
                        false
                    }
                    val companionsChanged = runCatching {
                        storage.listInstalledCompanionModelIds() != installedCompanions
                    }.getOrDefault(false)
                    if (nowPrimaryInstalled || companionsChanged) {
                        runCatching {
                            unifiedConfig.updateDeviceAndroid { it.copy(localModelRevision = it.localModelRevision + 1) }
                        }
                    }
                }
            }
        }
    }

    override suspend fun inspectInterruptedDownloads(
        modelIds: List<String>,
    ): Map<String, InterruptedLocalAsrDownload> = storage.inspectInterruptedDownloads(modelIds)

    override suspend fun discardInterruptedDownload(modelId: String): Boolean =
        mutexFor(modelId).withLock {
            storage.discardInterruptedDownload(modelId)
        }

    override suspend fun listInstalledCompanionModelIds(): Set<String> =
        storage.listInstalledCompanionModelIds()

    override suspend fun validateLocalModel(modelId: String): LocalAsrModelValidation =
        mutexFor(modelId).withLock {
            LocalAsrModelValidation(modelId, storage.validateModel(modelId))
        }

    override suspend fun deleteLocalModel(modelId: String) {
        mutexFor(modelId).withLock {
            storage.deleteModel(modelId)
            unifiedConfig.updateDevice { device ->
                val target = AsrModelSelection.Local(modelId)
                val currentAsr = device.engineSelections.asr
                val nextLive = if (currentAsr.live.toDomain() == target) {
                    null.toDto(AsrMode.STREAMING)
                } else {
                    currentAsr.live
                }
                val nextBatch = if (currentAsr.batch.toDomain() == target) {
                    null.toDto(AsrMode.BATCH)
                } else {
                    currentAsr.batch
                }
                val updatedAsr = currentAsr.copy(live = nextLive, batch = nextBatch)
                val updatedAndroid = device.android.copy(
                    localModelRevision = device.android.localModelRevision + 1,
                )
                buildJsonObject {
                    if (updatedAsr != currentAsr) {
                        put(
                            "engineSelections",
                            buildJsonObject {
                                put("asr", updatedAsr.toJsonObject())
                            },
                        )
                    }
                    put("android", updatedAndroid.toJsonObject())
                }
            }
        }
    }

    private suspend fun validateSelection(slot: AsrSelectionSlot, selection: AsrModelSelection) {
        val mode = if (slot == AsrSelectionSlot.LIVE) AsrMode.STREAMING else AsrMode.BATCH
        when (selection) {
            is AsrModelSelection.Local -> {
                val model = withContext(Dispatchers.IO) { storage.listInstalledModels() }
                    .firstOrNull { it.id == selection.modelId }
                    ?: throw IllegalArgumentException("The selected local model is unavailable.")
                require(model.supports(mode)) {
                    "The selected local model is incompatible or invalid."
                }
            }
            is AsrModelSelection.Online -> {
                val catalog = onlineCatalog?.loadProviders()
                if (catalog != null) {
                    val provider = catalog.firstOrNull { it.id == selection.providerId }
                        ?: throw IllegalArgumentException("The selected online provider is unavailable.")
                    require(provider.supports(mode)) {
                        "The selected online provider is incompatible."
                    }
                    if (!selection.modelId.isNullOrBlank()) {
                        val model = provider.models.firstOrNull { it.id == selection.modelId }
                        if (model != null) {
                            require(model.supports(mode)) {
                                "The selected online model is incompatible."
                            }
                        }
                    }
                } else if (mode == AsrMode.STREAMING) {
                    require(selection.providerId in DEFAULT_STREAMING_PROVIDERS) {
                        "The selected online provider is incompatible."
                    }
                }
            }
        }
    }

    private fun toSettings(device: DeviceConfigDto): RecognitionSettings {
        val installedModels = storage.listInstalledModels()
        return RecognitionSettings(
            liveSelection = device.engineSelections.asr.live.toDomain(),
            batchSelection = device.engineSelections.asr.batch.toDomain(),
            installedModels = installedModels,
        )
    }

    companion object {
        private const val LOCAL_MODEL_STORAGE_MARGIN_BYTES = 128L * 1_024 * 1_024
        private const val DEFAULT_VAD_ESTIMATED_BYTES = 3L * 1_024 * 1_024
        private const val DEFAULT_PUNCTUATION_ESTIMATED_BYTES = 156L * 1_024 * 1_024

        private val DEFAULT_STREAMING_PROVIDERS = setOf(
            OnlineAsrProviderIds.VOLCENGINE_DOUBAO,
            OnlineAsrProviderIds.MISTRAL_VOXTRAL,
            "deepgram",
            "assemblyai",
            "elevenlabs",
        )

        internal fun estimateMissingCompanionBytes(
            model: LocalAsrCatalogModel,
            installedCompanionIds: Set<String>,
        ): Long {
            var extra = 0L
            if (model.rules.requiresVad && COMPATIBLE_VAD_MODEL_IDS.none { it in installedCompanionIds }) {
                extra += DEFAULT_VAD_ESTIMATED_BYTES
            }
            if (
                model.rules.requiresPunctuation &&
                COMPATIBLE_PUNCTUATION_MODEL_IDS.none { it in installedCompanionIds }
            ) {
                extra += DEFAULT_PUNCTUATION_ESTIMATED_BYTES
            }
            return extra
        }

        internal fun hasLocalModelDownloadStorage(availableBytes: Long, estimatedSizeBytes: Long): Boolean {
            if (estimatedSizeBytes <= 0) return true
            if (estimatedSizeBytes > (Long.MAX_VALUE - LOCAL_MODEL_STORAGE_MARGIN_BYTES) / 2) return false
            val requiredBytes = estimatedSizeBytes * 2 + LOCAL_MODEL_STORAGE_MARGIN_BYTES
            return availableBytes >= requiredBytes
        }
    }
}
