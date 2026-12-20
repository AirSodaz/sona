package com.sona.android.app.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.app.feature.settings.localmodels.ModelDownloadCoordinator
import com.sona.android.app.feature.settings.localmodels.ModelDownloadManagerState
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDeviceCapabilities
import com.sona.android.application.recording.LocalAsrDeviceCapabilitiesPort
import com.sona.android.application.recording.LocalAsrDownloadProgress
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrModelCatalogPort
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.RecognitionSettingsPort
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.NetworkStatusPort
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
                val companions = runCatching { settingsPort.listInstalledCompanionModelIds() }
                    .getOrDefault(mutableUiState.value.installedCompanionIds)
                mutableUiState.update {
                    it.copy(
                        liveSelection = settings.liveSelection,
                        batchSelection = settings.batchSelection,
                        installedModels = settings.installedModels,
                        installedCompanionIds = companions,
                    )
                }
            }
        }
        viewModelScope.launch {
            coordinator.state.collect { managerState ->
                mutableUiState.update {
                    it.copy(
                        downloadManager = managerState,
                        downloadingModelId = managerState.activeTask?.modelId,
                        downloadProgress = managerState.activeTask?.progress,
                    )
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
        val model = mutableUiState.value.catalogModels.firstOrNull { it.id == modelId } ?: return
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
        coordinator.discardPaused(modelId)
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
                val companions = runCatching { settingsPort.listInstalledCompanionModelIds() }
                    .getOrDefault(emptySet())
                coordinator.refreshInterruptedDownloads(catalog.map { it.id })
                mutableUiState.update {
                    it.copy(
                        catalogModels = catalog,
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
            coordinator.pauseAll()
        }
    }

    companion object {
        fun factory(
            settingsPort: RecognitionSettingsPort,
            catalogPort: LocalAsrModelCatalogPort,
            deviceCapabilitiesPort: LocalAsrDeviceCapabilitiesPort,
            notificationPort: ModelDownloadNotificationPort? = null,
            generalSettings: GeneralSettingsPort? = null,
            networkStatus: NetworkStatusPort? = null,
            downloadCoordinator: ModelDownloadCoordinator? = null,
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
                ) as T
            }
        }
    }
}
