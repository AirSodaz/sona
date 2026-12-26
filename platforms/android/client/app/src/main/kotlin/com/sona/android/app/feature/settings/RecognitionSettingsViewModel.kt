package com.sona.android.app.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.app.feature.settings.localmodels.ModelDownloadCoordinator
import com.sona.android.app.feature.settings.localmodels.ModelDownloadManagerState
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.CompanionModelCatalogItem
import com.sona.android.application.recording.CompanionModelCatalogPort
import com.sona.android.application.recording.CompanionModelKind
import com.sona.android.application.recording.CompanionModelStoragePort
import com.sona.android.application.recording.CompanionScenario
import com.sona.android.application.recording.CompanionSettingsPort
import com.sona.android.application.recording.InstalledCompanionModel
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDeviceCapabilities
import com.sona.android.application.recording.LocalAsrDeviceCapabilitiesPort
import com.sona.android.application.recording.LocalAsrDownloadProgress
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrModelCatalogPort
import com.sona.android.application.recording.LocalCompanionConfig
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.RecognitionSettingsPort
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.NetworkStatusPort
import com.sona.android.application.speaker.DEFAULT_SPEAKER_EMBEDDING_MODEL_ID
import com.sona.android.application.speaker.DEFAULT_SPEAKER_SEGMENTATION_MODEL_ID
import com.sona.android.application.speaker.InstalledSpeakerModel
import com.sona.android.application.speaker.LocalSpeakerConfig
import com.sona.android.application.speaker.SpeakerDiarizationSensitivity
import com.sona.android.application.speaker.SpeakerModelCatalogItem
import com.sona.android.application.speaker.SpeakerModelCatalogPort
import com.sona.android.application.speaker.SpeakerModelKind
import com.sona.android.application.speaker.SpeakerModelStoragePort
import com.sona.android.application.speaker.SpeakerProfilePort
import com.sona.android.application.speaker.SpeakerScenario
import com.sona.android.application.speaker.SpeakerSettingsPort
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class RecognitionSettingsUiState(
    val liveSelection: AsrModelSelection? = AsrModelSelection.Online(
        OnlineAsrProviderIds.VOLCENGINE_DOUBAO,
    ),
    val batchSelection: AsrModelSelection? = AsrModelSelection.Online(
        OnlineAsrProviderIds.VOLCENGINE_DOUBAO,
    ),
    val installedModels: List<LocalAsrModel> = emptyList(),
    val installedCompanionIds: Set<String> = emptySet(),
    val catalogModels: List<LocalAsrCatalogModel> = emptyList(),
    val deviceCapabilities: LocalAsrDeviceCapabilities? = null,
    val catalogLoading: Boolean = true,
    val operationModelId: String? = null,
    val validatingModelIds: Set<String> = emptySet(),
    val deletingModelIds: Set<String> = emptySet(),
    val downloadManager: ModelDownloadManagerState = ModelDownloadManagerState(),
    val downloadingModelId: String? = null,
    val downloadProgress: LocalAsrDownloadProgress? = null,
    val operationError: Boolean = false,
    val validationByModelId: Map<String, Boolean> = emptyMap(),
    val pendingMeteredDownloadModelId: String? = null,
    val meteredDownloadBlocked: Boolean = false,
    val speakerConfig: LocalSpeakerConfig = LocalSpeakerConfig(),
    val speakerCatalogModels: List<SpeakerModelCatalogItem> = emptyList(),
    val installedSpeakerModels: List<InstalledSpeakerModel> = emptyList(),
    val speakerProfileCount: Int = 0,
    val companionConfig: LocalCompanionConfig = LocalCompanionConfig(),
    val companionCatalogModels: List<CompanionModelCatalogItem> = emptyList(),
    val installedCompanionModels: List<InstalledCompanionModel> = emptyList(),
)

fun interface ModelDownloadNotificationPort {
    fun update(
        model: LocalAsrCatalogModel,
        progress: LocalAsrDownloadProgress?,
        stage: ModelDownloadNotificationStage,
    )
}

enum class ModelDownloadNotificationStage { STARTING, PROGRESS, COMPLETED, FAILED, CANCELLED }

class RecognitionSettingsViewModel(
    private val settingsPort: RecognitionSettingsPort,
    private val catalogPort: LocalAsrModelCatalogPort,
    private val deviceCapabilitiesPort: LocalAsrDeviceCapabilitiesPort,
    notificationPort: ModelDownloadNotificationPort? = null,
    private val generalSettings: GeneralSettingsPort? = null,
    private val networkStatus: NetworkStatusPort? = null,
    downloadCoordinator: ModelDownloadCoordinator? = null,
    private val speakerSettings: SpeakerSettingsPort? = null,
    private val speakerModelCatalog: SpeakerModelCatalogPort? = null,
    private val speakerModelStorage: SpeakerModelStoragePort? = null,
    private val speakerProfiles: SpeakerProfilePort? = null,
    private val companionSettings: CompanionSettingsPort? = null,
    private val companionModelCatalog: CompanionModelCatalogPort? = null,
    private val companionModelStorage: CompanionModelStoragePort? = null,
) : ViewModel() {
    private val coordinator: ModelDownloadCoordinator = downloadCoordinator ?: ModelDownloadCoordinator(
        settingsPort = settingsPort,
        scope = viewModelScope,
        notificationPort = notificationPort,
    )
    private val ownsCoordinator: Boolean = downloadCoordinator == null

    private val mutableUiState = MutableStateFlow(RecognitionSettingsUiState())
    val uiState: StateFlow<RecognitionSettingsUiState> = mutableUiState.asStateFlow()
    private var meteredPolicyCheckInFlight = false

    init {
        viewModelScope.launch {
            settingsPort.settings.collect { settings ->
                val installedIds = settings.installedModels.mapTo(mutableSetOf()) { it.id }
                coordinator.reconcileInstalledModels(installedIds)
                val installedCompanions = companionModelStorage?.let { storage ->
                    runCatching { storage.listInstalledModels() }.getOrNull()
                }
                val companions = installedCompanions?.mapTo(mutableSetOf()) { it.id }
                    ?: runCatching { settingsPort.listInstalledCompanionModelIds() }
                        .getOrDefault(mutableUiState.value.installedCompanionIds)
                mutableUiState.update {
                    it.copy(
                        liveSelection = settings.liveSelection,
                        batchSelection = settings.batchSelection,
                        installedModels = settings.installedModels,
                        installedCompanionIds = companions,
                        installedCompanionModels = installedCompanions ?: it.installedCompanionModels,
                    )
                }
            }
        }
        viewModelScope.launch {
            var previousActiveId: String? = null
            coordinator.state.collect { managerState ->
                val currentActiveId = managerState.activeTask?.modelId
                mutableUiState.update {
                    it.copy(
                        downloadManager = managerState,
                        downloadingModelId = currentActiveId,
                        downloadProgress = managerState.activeTask?.progress,
                    )
                }
                if (previousActiveId != null &&
                    previousActiveId != currentActiveId &&
                    speakerModelStorage != null &&
                    mutableUiState.value.speakerCatalogModels.any { it.id == previousActiveId }
                ) {
                    refreshInstalledSpeakerModels()
                }
                if (previousActiveId != null &&
                    previousActiveId != currentActiveId &&
                    companionModelStorage != null
                ) {
                    refreshInstalledCompanionModels()
                }
                previousActiveId = currentActiveId
            }
        }
        speakerSettings?.let { port ->
            viewModelScope.launch {
                port.settings.collect { config ->
                    mutableUiState.update { it.copy(speakerConfig = config) }
                }
            }
        }
        companionSettings?.let { port ->
            viewModelScope.launch {
                port.settings.collect { config ->
                    mutableUiState.update { it.copy(companionConfig = config) }
                }
            }
        }
        speakerProfiles?.let { port ->
            viewModelScope.launch {
                port.profiles.collect { profiles ->
                    mutableUiState.update { it.copy(speakerProfileCount = profiles.size) }
                }
            }
        }
        loadCatalogAndCapabilities()
    }

    fun selectModel(slot: AsrSelectionSlot, selection: AsrModelSelection?) {
        val opKey = "${slot.name}:${selection ?: "none"}"
        if (mutableUiState.value.operationModelId != null) return
        mutableUiState.update { it.copy(operationModelId = opKey, operationError = false) }
        viewModelScope.launch {
            try {
                settingsPort.selectModel(slot, selection)
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationError = true) }
            } finally {
                mutableUiState.update { it.copy(operationModelId = null) }
            }
        }
    }

    fun downloadLocalModel(modelId: String, allowMetered: Boolean = false) {
        val model = mutableUiState.value.catalogModels.firstOrNull { it.id == modelId }
            ?: mutableUiState.value.companionCatalogModels.firstOrNull { it.id == modelId }
                ?.toDownloadCatalogModel()
            ?: mutableUiState.value.speakerCatalogModels.firstOrNull { it.id == modelId }
                ?.toDownloadCatalogModel()
            ?: return
        if (mutableUiState.value.downloadManager.isDownloadingOrQueued(modelId)) return
        if (!allowMetered && networkStatus?.isActiveNetworkMetered() == true) {
            if (meteredPolicyCheckInFlight) return
            meteredPolicyCheckInFlight = true
            viewModelScope.launch {
                try {
                    val policy = runCatching { generalSettings?.load()?.meteredDownloadPolicy }
                        .getOrNull() ?: MeteredDownloadPolicy.ASK
                    when (policy) {
                        MeteredDownloadPolicy.BLOCK -> {
                            mutableUiState.update { it.copy(meteredDownloadBlocked = true) }
                        }
                        MeteredDownloadPolicy.ASK -> {
                            mutableUiState.update { it.copy(pendingMeteredDownloadModelId = modelId) }
                        }
                        MeteredDownloadPolicy.ALLOW -> coordinator.enqueue(model)
                    }
                } finally {
                    meteredPolicyCheckInFlight = false
                }
            }
            return
        }
        coordinator.enqueue(model)
    }

    fun confirmMeteredDownload() {
        val modelId = mutableUiState.value.pendingMeteredDownloadModelId ?: return
        mutableUiState.update { it.copy(pendingMeteredDownloadModelId = null) }
        downloadLocalModel(modelId, allowMetered = true)
    }

    fun dismissMeteredDownloadDialogs() {
        mutableUiState.update {
            it.copy(
                pendingMeteredDownloadModelId = null,
                meteredDownloadBlocked = false,
            )
        }
    }

    fun pauseDownload(modelId: String) {
        coordinator.pause(modelId)
    }

    fun pauseAllDownloads() {
        coordinator.pauseAll()
    }

    fun resumeDownload(modelId: String) {
        downloadLocalModel(modelId)
    }

    fun cancelQueuedDownload(modelId: String) {
        coordinator.cancelQueued(modelId)
    }

    fun discardPausedDownload(modelId: String) {
        coordinator.discardPaused(
            modelId = modelId,
            onError = { mutableUiState.update { it.copy(operationError = true) } },
        )
    }

    fun retryDownload(modelId: String) {
        downloadLocalModel(modelId)
    }

    fun clearDownloadError(modelId: String? = null) {
        coordinator.clearFailed(modelId)
    }

    fun cancelModelDownload() {
        val activeId = mutableUiState.value.downloadManager.activeTask?.modelId ?: return
        coordinator.pause(activeId)
    }

    fun validateLocalModel(modelId: String) {
        if (modelId in mutableUiState.value.validatingModelIds || modelId in mutableUiState.value.deletingModelIds) {
            return
        }
        mutableUiState.update {
            it.copy(
                validatingModelIds = it.validatingModelIds + modelId,
                operationError = false,
            )
        }
        viewModelScope.launch {
            try {
                val result = settingsPort.validateLocalModel(modelId)
                mutableUiState.update {
                    it.copy(validationByModelId = it.validationByModelId + (modelId to result.valid))
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationError = true) }
            } finally {
                mutableUiState.update { it.copy(validatingModelIds = it.validatingModelIds - modelId) }
            }
        }
    }

    fun deleteLocalModel(modelId: String) {
        if (modelId in mutableUiState.value.deletingModelIds || modelId in mutableUiState.value.validatingModelIds) {
            return
        }
        mutableUiState.update {
            it.copy(
                deletingModelIds = it.deletingModelIds + modelId,
                operationError = false,
            )
        }
        viewModelScope.launch {
            try {
                settingsPort.deleteLocalModel(modelId)
                val capabilities = runCatching { deviceCapabilitiesPort.detect() }.getOrNull()
                val companions = runCatching { settingsPort.listInstalledCompanionModelIds() }
                    .getOrDefault(mutableUiState.value.installedCompanionIds)
                mutableUiState.update {
                    it.copy(
                        validationByModelId = it.validationByModelId - modelId,
                        deviceCapabilities = capabilities ?: it.deviceCapabilities,
                        installedCompanionIds = companions,
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationError = true) }
            } finally {
                mutableUiState.update { it.copy(deletingModelIds = it.deletingModelIds - modelId) }
            }
        }
    }

    fun toggleSpeakerScenarioEnabled(scenario: SpeakerScenario, enabled: Boolean) {
        val port = speakerSettings ?: return
        mutableUiState.update { it.copy(operationError = false) }
        viewModelScope.launch {
            try {
                port.update { current ->
                    var next = current.withEnabled(scenario, enabled)
                    if (enabled) {
                        val installedIds = mutableUiState.value.installedSpeakerModels.mapTo(mutableSetOf()) { it.id }
                        if (next.embeddingModelId(scenario).isBlank() && DEFAULT_SPEAKER_EMBEDDING_MODEL_ID in installedIds) {
                            next = next.withEmbeddingModelId(scenario, DEFAULT_SPEAKER_EMBEDDING_MODEL_ID)
                        }
                        if (scenario == SpeakerScenario.BATCH &&
                            next.segmentationModelId(scenario).isBlank() &&
                            DEFAULT_SPEAKER_SEGMENTATION_MODEL_ID in installedIds
                        ) {
                            next = next.withSegmentationModelId(scenario, DEFAULT_SPEAKER_SEGMENTATION_MODEL_ID)
                        }
                    }
                    next
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationError = true) }
            }
        }
    }

    fun selectSpeakerModel(scenario: SpeakerScenario, kind: SpeakerModelKind, modelId: String) {
        val port = speakerSettings ?: return
        mutableUiState.update { it.copy(operationError = false) }
        viewModelScope.launch {
            try {
                port.update { current ->
                    when (kind) {
                        SpeakerModelKind.SEGMENTATION -> current.withSegmentationModelId(scenario, modelId)
                        SpeakerModelKind.EMBEDDING -> current.withEmbeddingModelId(scenario, modelId)
                    }
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationError = true) }
            }
        }
    }

    fun selectSpeakerSensitivity(sensitivity: SpeakerDiarizationSensitivity) {
        val port = speakerSettings ?: return
        mutableUiState.update { it.copy(operationError = false) }
        viewModelScope.launch {
            try {
                port.update { it.copy(sensitivity = sensitivity) }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationError = true) }
            }
        }
    }

    fun validateSpeakerModel(modelId: String) {
        val storage = speakerModelStorage ?: return
        if (modelId in mutableUiState.value.validatingModelIds || modelId in mutableUiState.value.deletingModelIds) {
            return
        }
        mutableUiState.update {
            it.copy(
                validatingModelIds = it.validatingModelIds + modelId,
                operationError = false,
            )
        }
        viewModelScope.launch {
            try {
                val valid = storage.validateModel(modelId)
                mutableUiState.update {
                    it.copy(validationByModelId = it.validationByModelId + (modelId to valid))
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationError = true) }
            } finally {
                mutableUiState.update { it.copy(validatingModelIds = it.validatingModelIds - modelId) }
            }
        }
    }

    fun deleteSpeakerModel(modelId: String) {
        val storage = speakerModelStorage ?: return
        if (modelId in mutableUiState.value.deletingModelIds || modelId in mutableUiState.value.validatingModelIds) {
            return
        }
        mutableUiState.update {
            it.copy(
                deletingModelIds = it.deletingModelIds + modelId,
                operationError = false,
            )
        }
        viewModelScope.launch {
            try {
                storage.deleteModel(modelId)
                val installed = try {
                    storage.listInstalledModels()
                } catch (error: CancellationException) {
                    throw error
                } catch (_: Exception) {
                    mutableUiState.value.installedSpeakerModels.filterNot { it.id == modelId }
                }
                coordinator.reconcileInstalledModels(installed.mapTo(mutableSetOf()) { it.id })
                mutableUiState.update {
                    it.copy(
                        installedSpeakerModels = installed,
                        validationByModelId = it.validationByModelId - modelId,
                    )
                }
                speakerSettings?.update { current ->
                    var next = current
                    if (next.liveSegmentationModelId == modelId) next = next.copy(liveSegmentationModelId = "")
                    if (next.liveEmbeddingModelId == modelId) next = next.copy(liveEmbeddingModelId = "")
                    if (next.batchSegmentationModelId == modelId) next = next.copy(batchSegmentationModelId = "")
                    if (next.batchEmbeddingModelId == modelId) next = next.copy(batchEmbeddingModelId = "")
                    next
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationError = true) }
            } finally {
                mutableUiState.update { it.copy(deletingModelIds = it.deletingModelIds - modelId) }
            }
        }
    }

    fun refreshInstalledSpeakerModels() {
        val storage = speakerModelStorage ?: return
        viewModelScope.launch {
            val installed = try {
                storage.listInstalledModels()
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                return@launch
            }
            coordinator.reconcileInstalledModels(installed.mapTo(mutableSetOf()) { it.id })
            mutableUiState.update { it.copy(installedSpeakerModels = installed) }
        }
    }

    fun selectCompanionModel(scenario: CompanionScenario, kind: CompanionModelKind, modelId: String) {
        val port = companionSettings ?: return
        mutableUiState.update { it.copy(operationError = false) }
        viewModelScope.launch {
            try {
                port.update { current ->
                    current.withModelRef(scenario, kind, modelId)
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationError = true) }
            }
        }
    }

    fun validateCompanionModel(modelId: String) {
        val storage = companionModelStorage ?: return
        if (
            modelId in mutableUiState.value.validatingModelIds ||
            modelId in mutableUiState.value.deletingModelIds ||
            coordinator.state.value.isDownloadingOrQueued(modelId)
        ) {
            return
        }
        mutableUiState.update {
            it.copy(
                validatingModelIds = it.validatingModelIds + modelId,
                operationError = false,
            )
        }
        viewModelScope.launch {
            try {
                val valid = storage.validateModel(modelId)
                mutableUiState.update {
                    it.copy(validationByModelId = it.validationByModelId + (modelId to valid))
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationError = true) }
            } finally {
                mutableUiState.update { it.copy(validatingModelIds = it.validatingModelIds - modelId) }
            }
        }
    }

    fun deleteCompanionModel(modelId: String) {
        val storage = companionModelStorage ?: return
        if (
            modelId in mutableUiState.value.deletingModelIds ||
            modelId in mutableUiState.value.validatingModelIds ||
            coordinator.state.value.isDownloadingOrQueued(modelId)
        ) {
            return
        }
        val deletingModel = mutableUiState.value.installedCompanionModels.firstOrNull { it.id == modelId }
        mutableUiState.update {
            it.copy(
                deletingModelIds = it.deletingModelIds + modelId,
                operationError = false,
            )
        }
        viewModelScope.launch {
            try {
                storage.deleteModel(modelId)
                val installed = try {
                    storage.listInstalledModels()
                } catch (error: CancellationException) {
                    throw error
                } catch (_: Exception) {
                    mutableUiState.value.installedCompanionModels.filterNot { it.id == modelId }
                }
                val installedIds = installed.mapTo(mutableSetOf()) { it.id }
                coordinator.reconcileInstalledModels(installedIds)
                val capabilities = runCatching { deviceCapabilitiesPort.detect() }.getOrNull()
                mutableUiState.update {
                    it.copy(
                        installedCompanionModels = installed,
                        installedCompanionIds = installedIds,
                        validationByModelId = it.validationByModelId - modelId,
                        deviceCapabilities = capabilities ?: it.deviceCapabilities,
                    )
                }
                companionSettings?.update { current ->
                    fun matchesDeleted(ref: String): Boolean {
                        if (ref.isBlank()) return false
                        if (deletingModel != null) return deletingModel.matchesRef(ref)
                        val trimmed = ref.trim()
                        val normalized = trimmed.replace('\\', '/').substringAfterLast('/')
                        val legacyBasenames = LEGACY_COMPANION_BASENAMES[modelId].orEmpty()
                        return trimmed == modelId || normalized == modelId || normalized in legacyBasenames
                    }
                    var next = current
                    if (matchesDeleted(next.liveVadModelPath)) next = next.copy(liveVadModelPath = "")
                    if (matchesDeleted(next.batchVadModelPath)) next = next.copy(batchVadModelPath = "")
                    if (matchesDeleted(next.livePunctuationModelPath)) next = next.copy(livePunctuationModelPath = "")
                    if (matchesDeleted(next.batchPunctuationModelPath)) next = next.copy(batchPunctuationModelPath = "")
                    next
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationError = true) }
            } finally {
                mutableUiState.update { it.copy(deletingModelIds = it.deletingModelIds - modelId) }
            }
        }
    }

    fun refreshInstalledCompanionModels() {
        val storage = companionModelStorage ?: return
        viewModelScope.launch {
            val installed = try {
                storage.listInstalledModels()
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                return@launch
            }
            val installedIds = installed.mapTo(mutableSetOf()) { it.id }
            coordinator.reconcileInstalledModels(installedIds)
            mutableUiState.update {
                it.copy(
                    installedCompanionModels = installed,
                    installedCompanionIds = installedIds,
                )
            }
        }
    }

    fun refreshCatalog() {
        if (mutableUiState.value.catalogLoading) return
        loadCatalogAndCapabilities()
    }

    private fun loadCatalogAndCapabilities() {
        mutableUiState.update { it.copy(catalogLoading = true, operationError = false) }
        viewModelScope.launch {
            try {
                val capabilities = deviceCapabilitiesPort.detect()
                val catalog = catalogPort.loadModels()
                val speakerCatalog = runCatching { speakerModelCatalog?.loadModels().orEmpty() }
                    .getOrDefault(emptyList())
                val installedSpeakers = runCatching { speakerModelStorage?.listInstalledModels().orEmpty() }
                    .getOrDefault(emptyList())
                val profileCount = runCatching { speakerProfiles?.load()?.size ?: 0 }.getOrDefault(0)
                val companionCatalog = runCatching { companionModelCatalog?.loadModels().orEmpty() }
                    .getOrDefault(emptyList())
                val installedCompanionModels = runCatching { companionModelStorage?.listInstalledModels().orEmpty() }
                    .getOrDefault(emptyList())
                val companions = if (companionModelStorage != null) {
                    installedCompanionModels.mapTo(mutableSetOf()) { it.id }
                } else {
                    runCatching { settingsPort.listInstalledCompanionModelIds() }
                        .getOrDefault(emptySet())
                }
                coordinator.refreshInterruptedDownloads(
                    modelIds = catalog.map { it.id },
                    speakerModelIds = speakerCatalog.map { it.id },
                    companionModelIds = companionCatalog.map { it.id },
                )
                mutableUiState.update {
                    it.copy(
                        catalogModels = catalog,
                        speakerCatalogModels = speakerCatalog,
                        installedSpeakerModels = installedSpeakers,
                        speakerProfileCount = profileCount,
                        companionCatalogModels = companionCatalog,
                        installedCompanionModels = installedCompanionModels,
                        deviceCapabilities = capabilities,
                        installedCompanionIds = companions,
                        catalogLoading = false,
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(catalogLoading = false, operationError = true) }
            }
        }
    }

    override fun onCleared() {
        if (ownsCoordinator) {
            coordinator.pauseAllImmediately()
        }
    }

    companion object {
        private val LEGACY_COMPANION_BASENAMES: Map<String, Set<String>> = mapOf(
            "silero-vad" to setOf("silero_vad.onnx"),
            "silero-v5-vad" to setOf("silero_vad_v5.onnx"),
            "silero-v6-vad" to setOf("silero_vad_v6.onnx"),
            "fsmn-vad" to setOf("fsmn_vad.onnx"),
        )
        fun factory(
            settingsPort: RecognitionSettingsPort,
            catalogPort: LocalAsrModelCatalogPort,
            deviceCapabilitiesPort: LocalAsrDeviceCapabilitiesPort,
            notificationPort: ModelDownloadNotificationPort? = null,
            generalSettings: GeneralSettingsPort? = null,
            networkStatus: NetworkStatusPort? = null,
            downloadCoordinator: ModelDownloadCoordinator? = null,
            speakerSettings: SpeakerSettingsPort? = null,
            speakerModelCatalog: SpeakerModelCatalogPort? = null,
            speakerModelStorage: SpeakerModelStoragePort? = null,
            speakerProfiles: SpeakerProfilePort? = null,
            companionSettings: CompanionSettingsPort? = null,
            companionModelCatalog: CompanionModelCatalogPort? = null,
            companionModelStorage: CompanionModelStoragePort? = null,
        ): ViewModelProvider.Factory = object : ViewModelProvider.Factory {
            @Suppress("UNCHECKED_CAST")
            override fun <T : ViewModel> create(modelClass: Class<T>): T {
                require(modelClass.isAssignableFrom(RecognitionSettingsViewModel::class.java))
                return RecognitionSettingsViewModel(
                    settingsPort = settingsPort,
                    catalogPort = catalogPort,
                    deviceCapabilitiesPort = deviceCapabilitiesPort,
                    notificationPort = notificationPort,
                    generalSettings = generalSettings,
                    networkStatus = networkStatus,
                    downloadCoordinator = downloadCoordinator,
                    speakerSettings = speakerSettings,
                    speakerModelCatalog = speakerModelCatalog,
                    speakerModelStorage = speakerModelStorage,
                    speakerProfiles = speakerProfiles,
                    companionSettings = companionSettings,
                    companionModelCatalog = companionModelCatalog,
                    companionModelStorage = companionModelStorage,
                ) as T
            }
        }
    }
}
