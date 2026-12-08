package com.sona.android.app.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDeviceCapabilities
import com.sona.android.application.recording.LocalAsrDeviceCapabilitiesPort
import com.sona.android.application.recording.LocalAsrDownloadProgress
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrModelCatalogPort
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.RecognitionSettingsPort
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.NetworkStatusPort
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collect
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
    val catalogModels: List<LocalAsrCatalogModel> = emptyList(),
    val deviceCapabilities: LocalAsrDeviceCapabilities? = null,
    val catalogLoading: Boolean = true,
    val operationModelId: String? = null,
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
    private val notificationPort: ModelDownloadNotificationPort? = null,
    private val generalSettings: GeneralSettingsPort? = null,
    private val networkStatus: NetworkStatusPort? = null,
) : ViewModel() {
    private val mutableUiState = MutableStateFlow(RecognitionSettingsUiState())
    val uiState: StateFlow<RecognitionSettingsUiState> = mutableUiState.asStateFlow()
    private var activeOperationJob: Job? = null
    private var meteredPolicyCheckInFlight = false

    init {
        viewModelScope.launch {
            settingsPort.settings.collect { settings ->
                mutableUiState.update {
                    it.copy(
                        liveSelection = settings.liveSelection,
                        batchSelection = settings.batchSelection,
                        installedModels = settings.installedModels,
                    )
                }
            }
        }
        loadCatalogAndCapabilities()
    }

    fun selectModel(slot: AsrSelectionSlot, selection: AsrModelSelection?) =
        runOperation("${slot.name}:${selection ?: "none"}") {
            settingsPort.selectModel(slot, selection)
    }

    fun downloadLocalModel(modelId: String, allowMetered: Boolean = false) {
        val model = mutableUiState.value.catalogModels.firstOrNull { it.id == modelId } ?: return
        if (!allowMetered && networkStatus?.isActiveNetworkMetered() == true) {
            if (mutableUiState.value.operationModelId != null || meteredPolicyCheckInFlight) return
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
                        MeteredDownloadPolicy.ALLOW -> startModelDownload(model)
                    }
                } finally {
                    meteredPolicyCheckInFlight = false
                }
            }
            return
        }
        startModelDownload(model)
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

    private fun startModelDownload(model: LocalAsrCatalogModel) {
        val modelId = model.id
        runOperation(modelId, isDownload = true, clearProgress = true) {
            notificationPort?.update(model, null, ModelDownloadNotificationStage.STARTING)
            try {
                settingsPort.downloadLocalModel(
                    model,
                    LocalAsrDownloadProgressListener { progress ->
                        mutableUiState.update { it.copy(downloadProgress = progress) }
                        notificationPort?.update(model, progress, ModelDownloadNotificationStage.PROGRESS)
                    },
                )
                notificationPort?.update(model, null, ModelDownloadNotificationStage.COMPLETED)
            } catch (error: Exception) {
                if (error !is CancellationException) {
                    notificationPort?.update(model, null, ModelDownloadNotificationStage.FAILED)
                } else {
                    notificationPort?.update(model, null, ModelDownloadNotificationStage.CANCELLED)
                }
                throw error
            }
        }
    }

    fun validateLocalModel(modelId: String) = runOperation(modelId) {
        val result = settingsPort.validateLocalModel(modelId)
        mutableUiState.update {
            it.copy(validationByModelId = it.validationByModelId + (modelId to result.valid))
        }
    }

    fun deleteLocalModel(modelId: String) = runOperation(modelId) {
        settingsPort.deleteLocalModel(modelId)
        mutableUiState.update {
            it.copy(validationByModelId = it.validationByModelId - modelId)
        }
    }

    fun refreshCatalog() {
        if (mutableUiState.value.operationModelId != null) return
        loadCatalogAndCapabilities()
    }

    private fun loadCatalogAndCapabilities() {
        mutableUiState.update { it.copy(catalogLoading = true, operationError = false) }
        viewModelScope.launch {
            try {
                val capabilities = deviceCapabilitiesPort.detect()
                val catalog = catalogPort.loadModels()
                mutableUiState.update {
                    it.copy(
                        catalogModels = catalog,
                        deviceCapabilities = capabilities,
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

    private fun runOperation(
        modelId: String?,
        isDownload: Boolean = false,
        clearProgress: Boolean = true,
        operation: suspend () -> Unit,
    ) {
        if (mutableUiState.value.operationModelId != null) return
        mutableUiState.update {
            it.copy(
                operationModelId = modelId ?: ENGINE_OPERATION_ID,
                downloadingModelId = if (isDownload) modelId else null,
                downloadProgress = if (clearProgress) null else it.downloadProgress,
                operationError = false,
            )
        }
        activeOperationJob = viewModelScope.launch {
            try {
                operation()
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableUiState.update { it.copy(operationError = true) }
            } finally {
                activeOperationJob = null
                mutableUiState.update {
                    it.copy(
                        operationModelId = null,
                        downloadingModelId = null,
                        downloadProgress = null,
                    )
                }
            }
        }
    }

    fun cancelModelDownload() {
        val downloadingId = mutableUiState.value.downloadingModelId ?: return
        activeOperationJob?.cancel()
        activeOperationJob = null
        val model = mutableUiState.value.catalogModels.firstOrNull { it.id == downloadingId }
        if (model != null) {
            notificationPort?.update(model, null, ModelDownloadNotificationStage.CANCELLED)
        }
        mutableUiState.update {
            it.copy(
                operationModelId = null,
                downloadingModelId = null,
                downloadProgress = null,
            )
        }
    }

    override fun onCleared() {
        val downloadingId = mutableUiState.value.downloadingModelId
        activeOperationJob?.cancel()
        activeOperationJob = null
        if (downloadingId != null) {
            val model = mutableUiState.value.catalogModels.firstOrNull { it.id == downloadingId }
            if (model != null) {
                notificationPort?.update(model, null, ModelDownloadNotificationStage.CANCELLED)
            }
        }
    }

    companion object {
        private const val ENGINE_OPERATION_ID = "__engine__"

        fun factory(
            settingsPort: RecognitionSettingsPort,
            catalogPort: LocalAsrModelCatalogPort,
            deviceCapabilitiesPort: LocalAsrDeviceCapabilitiesPort,
            notificationPort: ModelDownloadNotificationPort? = null,
            generalSettings: GeneralSettingsPort? = null,
            networkStatus: NetworkStatusPort? = null,
        ): ViewModelProvider.Factory = object : ViewModelProvider.Factory {
            @Suppress("UNCHECKED_CAST")
            override fun <T : ViewModel> create(modelClass: Class<T>): T {
                require(modelClass.isAssignableFrom(RecognitionSettingsViewModel::class.java))
                return RecognitionSettingsViewModel(
                    settingsPort,
                    catalogPort,
                    deviceCapabilitiesPort,
                    notificationPort,
                    generalSettings,
                    networkStatus,
                ) as T
            }
        }
    }
}
