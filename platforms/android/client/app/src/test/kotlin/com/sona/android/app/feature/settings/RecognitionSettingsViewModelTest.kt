package com.sona.android.app.feature.settings

import com.sona.android.app.MainDispatcherRule
import com.sona.android.application.recording.LanguageMode
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDeviceCapabilities
import com.sona.android.application.recording.LocalAsrDeviceCapabilitiesPort
import com.sona.android.application.recording.LocalAsrDeviceTier
import com.sona.android.application.recording.LocalAsrDownloadProgress
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalAsrDownloadStage
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrModelCatalogPort
import com.sona.android.application.recording.LocalAsrModelValidation
import com.sona.android.application.recording.LocalSherpaConfig
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.RecognitionSettings
import com.sona.android.application.recording.RecognitionSettingsPort
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.NetworkStatusPort
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

class RecognitionSettingsViewModelTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @Test
    fun `catalog and device capabilities load with settings`() =
        runTest(mainDispatcherRule.dispatcher) {
            val viewModel = createViewModel()

            advanceUntilIdle()

            assertEquals("sensevoice", viewModel.uiState.value.catalogModels.single().id)
            assertEquals(LocalAsrDeviceTier.STANDARD, viewModel.uiState.value.deviceCapabilities?.tier)
            assertEquals(false, viewModel.uiState.value.catalogLoading)
        }

    @Test
    fun `download publishes installed model without changing either selection`() =
        runTest(mainDispatcherRule.dispatcher) {
            val viewModel = createViewModel()
            advanceUntilIdle()

            viewModel.downloadLocalModel("sensevoice")
            advanceUntilIdle()

            assertEquals(
                AsrModelSelection.Online(OnlineAsrProviderIds.VOLCENGINE_DOUBAO),
                viewModel.uiState.value.liveSelection,
            )
            assertEquals(
                AsrModelSelection.Online(OnlineAsrProviderIds.VOLCENGINE_DOUBAO),
                viewModel.uiState.value.batchSelection,
            )
            assertEquals(1, viewModel.uiState.value.installedModels.size)
            assertEquals(null, viewModel.uiState.value.operationModelId)
        }

    @Test
    fun `download notifies notificationPort across lifecycle`() =
        runTest(mainDispatcherRule.dispatcher) {
            val stages = mutableListOf<ModelDownloadNotificationStage>()
            val notificationPort = ModelDownloadNotificationPort { _, _, stage ->
                stages.add(stage)
            }
            val port = FakeRecognitionSettingsPort()
            val viewModel = RecognitionSettingsViewModel(
                settingsPort = port,
                catalogPort = LocalAsrModelCatalogPort { listOf(catalogModel()) },
                deviceCapabilitiesPort = LocalAsrDeviceCapabilitiesPort { deviceCapabilities() },
                notificationPort = notificationPort,
            )
            advanceUntilIdle()

            viewModel.downloadLocalModel("sensevoice")
            advanceUntilIdle()

            assertEquals(
                listOf(
                    ModelDownloadNotificationStage.STARTING,
                    ModelDownloadNotificationStage.PROGRESS,
                    ModelDownloadNotificationStage.COMPLETED,
                ),
                stages,
            )
            assertEquals(null, viewModel.uiState.value.downloadingModelId)
        }

    @Test
    fun `validation and deletion update model directory state`() =
        runTest(mainDispatcherRule.dispatcher) {
            val port = FakeRecognitionSettingsPort().apply { installModel() }
            val viewModel = createViewModel(port)
            advanceUntilIdle()

            viewModel.validateLocalModel("sensevoice")
            advanceUntilIdle()
            assertEquals(true, viewModel.uiState.value.validationByModelId["sensevoice"])

            viewModel.deleteLocalModel("sensevoice")
            advanceUntilIdle()
            assertEquals(emptyList<LocalAsrModel>(), viewModel.uiState.value.installedModels)
            assertEquals(
                AsrModelSelection.Online(OnlineAsrProviderIds.VOLCENGINE_DOUBAO),
                viewModel.uiState.value.liveSelection,
            )
        }

    @Test
    fun `metered network enforces ask and block policies on local model downloads`() =
        runTest(mainDispatcherRule.dispatcher) {
            val port = FakeRecognitionSettingsPort()
            val askViewModel = createViewModel(
                port = port,
                generalSettings = FakeGeneralSettingsForRecognition(
                    GeneralSettings(meteredDownloadPolicy = MeteredDownloadPolicy.ASK),
                ),
                networkStatus = NetworkStatusPort { true },
            )
            advanceUntilIdle()

            askViewModel.downloadLocalModel("sensevoice")
            advanceUntilIdle()
            assertEquals("sensevoice", askViewModel.uiState.value.pendingMeteredDownloadModelId)
            assertEquals(0, askViewModel.uiState.value.installedModels.size)

            askViewModel.confirmMeteredDownload()
            advanceUntilIdle()
            assertEquals(null, askViewModel.uiState.value.pendingMeteredDownloadModelId)
            assertEquals(1, askViewModel.uiState.value.installedModels.size)

            val blockViewModel = createViewModel(
                port = FakeRecognitionSettingsPort(),
                generalSettings = FakeGeneralSettingsForRecognition(
                    GeneralSettings(meteredDownloadPolicy = MeteredDownloadPolicy.BLOCK),
                ),
                networkStatus = NetworkStatusPort { true },
            )
            advanceUntilIdle()

            blockViewModel.downloadLocalModel("sensevoice")
            advanceUntilIdle()
            assertEquals(true, blockViewModel.uiState.value.meteredDownloadBlocked)
            assertEquals(0, blockViewModel.uiState.value.installedModels.size)

            val allowViewModel = createViewModel(
                port = FakeRecognitionSettingsPort(),
                generalSettings = FakeGeneralSettingsForRecognition(
                    GeneralSettings(meteredDownloadPolicy = MeteredDownloadPolicy.ALLOW),
                ),
                networkStatus = NetworkStatusPort { true },
            )
            advanceUntilIdle()

            allowViewModel.downloadLocalModel("sensevoice")
            advanceUntilIdle()
            assertEquals(null, allowViewModel.uiState.value.pendingMeteredDownloadModelId)
            assertEquals(false, allowViewModel.uiState.value.meteredDownloadBlocked)
            assertEquals(1, allowViewModel.uiState.value.installedModels.size)
        }

    private fun createViewModel(
        port: FakeRecognitionSettingsPort = FakeRecognitionSettingsPort(),
        generalSettings: GeneralSettingsPort? = null,
        networkStatus: NetworkStatusPort? = null,
    ): RecognitionSettingsViewModel = RecognitionSettingsViewModel(
        settingsPort = port,
        catalogPort = LocalAsrModelCatalogPort { listOf(catalogModel()) },
        deviceCapabilitiesPort = LocalAsrDeviceCapabilitiesPort { deviceCapabilities() },
        generalSettings = generalSettings,
        networkStatus = networkStatus,
    )
}

private class FakeGeneralSettingsForRecognition(
    initial: GeneralSettings,
) : GeneralSettingsPort {
    private val mutable = MutableStateFlow(initial)
    override val settings: Flow<GeneralSettings> = mutable
    override suspend fun load(): GeneralSettings = mutable.value
    override suspend fun setAutoCheckUpdates(enabled: Boolean) = Unit
    override suspend fun setAutoDownloadUpdates(enabled: Boolean) = Unit
    override suspend fun setIgnoredUpdateVersionCode(versionCode: Int?) = Unit
    override suspend fun setGitHubMirror(strategy: GitHubMirrorStrategy) = Unit
    override suspend fun setGitHubCustomMirrorUrl(url: String?) = Unit
    override suspend fun setHuggingFaceMirror(strategy: HuggingFaceMirrorStrategy) = Unit
    override suspend fun setHuggingFaceCustomMirrorUrl(url: String?) = Unit
    override suspend fun setMeteredDownloadPolicy(policy: MeteredDownloadPolicy) = Unit
    override suspend fun setLogLevel(level: AppLogLevel) = Unit
    override suspend fun setHistoryAudioRetentionDays(days: Int?) = Unit
}

private class FakeRecognitionSettingsPort : RecognitionSettingsPort {
    private val mutableSettings = MutableStateFlow(RecognitionSettings())
    override val settings: Flow<RecognitionSettings> = mutableSettings

    override suspend fun load(): RecognitionSettings = mutableSettings.value

    override suspend fun selectModel(slot: AsrSelectionSlot, selection: AsrModelSelection?) {
        mutableSettings.value = when (slot) {
            AsrSelectionSlot.LIVE -> mutableSettings.value.copy(liveSelection = selection)
            AsrSelectionSlot.BATCH -> mutableSettings.value.copy(batchSelection = selection)
        }
    }

    override suspend fun downloadLocalModel(
        model: LocalAsrCatalogModel,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel {
        progress.onProgress(
            LocalAsrDownloadProgress(model.id, LocalAsrDownloadStage.DOWNLOADING, 5, 10),
        )
        return installModel()
    }

    override suspend fun validateLocalModel(modelId: String): LocalAsrModelValidation =
        LocalAsrModelValidation(modelId, valid = true)

    override suspend fun deleteLocalModel(modelId: String) {
        mutableSettings.value = RecognitionSettings()
    }

    fun installModel(): LocalAsrModel {
        val model = LocalAsrModel(
            id = "sensevoice",
            displayName = "SenseVoice",
            config = LocalSherpaConfig(
                modelPath = "/models/sensevoice",
                numThreads = 2,
                modelType = "sensevoice",
            ),
        )
        mutableSettings.value = mutableSettings.value.copy(installedModels = listOf(model))
        return model
    }
}

private fun catalogModel() = LocalAsrCatalogModel(
    id = "sensevoice",
    displayName = "SenseVoice",
    modelType = "sensevoice",
    languages = listOf("en", "ja", "ko", "yue", "zh"),
    languageMode = LanguageMode.SELECTABLE,
    sizeLabel = "155 MB",
    estimatedSizeBytes = 155L * 1_024 * 1_024,
    isRecommended = true,
)

private fun deviceCapabilities() = LocalAsrDeviceCapabilities(
    supported = true,
    tier = LocalAsrDeviceTier.STANDARD,
    cpuCores = 8,
    totalMemoryBytes = 8L * 1_024 * 1_024 * 1_024,
    availableStorageBytes = 4L * 1_024 * 1_024 * 1_024,
    primaryAbi = "arm64-v8a",
    recommendedThreads = 2,
)
