package com.sona.android.app.feature.settings.localmodels

import com.sona.android.app.MainDispatcherRule
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.InterruptedLocalAsrDownload
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDeviceCapabilities
import com.sona.android.application.recording.LocalAsrDeviceCapabilitiesPort
import com.sona.android.application.recording.LocalAsrDeviceTier
import com.sona.android.application.recording.LocalAsrDownloadCancelHandle
import com.sona.android.application.recording.LocalAsrDownloadErrorKind
import com.sona.android.application.recording.LocalAsrDownloadException
import com.sona.android.application.recording.LocalAsrDownloadProgress
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalAsrDownloadStage
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrModelValidation
import com.sona.android.application.recording.LocalSherpaConfig
import com.sona.android.application.recording.RecognitionSettings
import com.sona.android.application.recording.RecognitionSettingsPort
import com.sona.android.application.settings.MirrorPreferences
import com.sona.android.application.speaker.InstalledSpeakerModel
import com.sona.android.application.speaker.SpeakerModelKind
import com.sona.android.application.speaker.SpeakerModelStoragePort
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
class ModelDownloadCoordinatorTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @Test
    fun `processes multi-model queue sequentially and toggles foreground service`() =
        runTest(mainDispatcherRule.dispatcher) {
            val gateA = CompletableDeferred<Unit>()
            val completedOrder = mutableListOf<String>()
            val serviceCalls = mutableListOf<String>()
            val port = QueueFakeRecognitionPort { model, _, progress ->
                if (model.id == "model-a") {
                    progress.onProgress(LocalAsrDownloadProgress("model-a", LocalAsrDownloadStage.DOWNLOADING, 50, 100))
                    gateA.await()
                }
                completedOrder += model.id
                installed(model.id)
            }
            val coordinatorScope = kotlinx.coroutines.CoroutineScope(
                kotlinx.coroutines.SupervisorJob() + mainDispatcherRule.dispatcher,
            )
            val coordinator = ModelDownloadCoordinator(
                settingsPort = port,
                scope = coordinatorScope,
                serviceController = object : ModelDownloadServiceController {
                    override fun ensureStarted() { serviceCalls += "start" }
                    override fun stopIfIdle() { serviceCalls += "stop" }
                },
            )

            coordinator.enqueue(catalog("model-a"))
            coordinator.enqueue(catalog("model-b"))
            advanceUntilIdle()

            assertEquals("state=${coordinator.state.value}", "model-a", coordinator.state.value.activeTask?.modelId)
            assertEquals(listOf("model-b"), coordinator.state.value.queuedModels.map { it.modelId })

            gateA.complete(Unit)
            advanceUntilIdle()

            assertEquals(listOf("model-a", "model-b"), completedOrder)
            assertNull(coordinator.state.value.activeTask)
            assertTrue(coordinator.state.value.queuedModels.isEmpty())
            assertEquals("start", serviceCalls.first())
            assertEquals("stop", serviceCalls.last())
            coordinatorScope.coroutineContext[kotlinx.coroutines.Job]?.cancel()
        }

    @Test
    fun `cooperative pause records interrupted progress and discard cleans it`() =
        runTest(mainDispatcherRule.dispatcher) {
            val cancelSignal = CompletableDeferred<Unit>()
            val port = QueueFakeRecognitionPort(
                onDownload = { model, cancelHandle, progress ->
                    progress.onProgress(LocalAsrDownloadProgress(model.id, LocalAsrDownloadStage.DOWNLOADING, 400, 1000))
                    cancelSignal.await()
                    throw LocalAsrDownloadException(LocalAsrDownloadErrorKind.CANCELLED, "Download cancelled")
                },
                onCreateCancel = {
                    LocalAsrDownloadCancelHandle { cancelSignal.complete(Unit) }
                },
            )
            port.interruptedById["model-a"] = InterruptedLocalAsrDownload("model-a", 400, 1000, 40)

            val coordinatorScope = kotlinx.coroutines.CoroutineScope(
                kotlinx.coroutines.SupervisorJob() + mainDispatcherRule.dispatcher,
            )
            val coordinator = ModelDownloadCoordinator(port, coordinatorScope)
            coordinator.enqueue(catalog("model-a"))
            advanceUntilIdle()

            coordinator.pause("model-a")
            advanceUntilIdle()

            assertNull(coordinator.state.value.activeTask)
            assertTrue(coordinator.state.value.failedByModelId.isEmpty())
            assertEquals("state=${coordinator.state.value}", 40, coordinator.state.value.pausedByModelId["model-a"]?.percentage)

            coordinator.discardPaused("model-a")
            advanceUntilIdle()

            assertFalse("model-a" in coordinator.state.value.pausedByModelId)
            assertEquals("model-a", port.lastDiscardedId)
            coordinatorScope.coroutineContext[kotlinx.coroutines.Job]?.cancel()
        }

    @Test
    fun `failure on first model records categorized error without blocking queued model`() =
        runTest(mainDispatcherRule.dispatcher) {
            val completed = mutableListOf<String>()
            val port = QueueFakeRecognitionPort { model, _, _ ->
                if (model.id == "model-a") {
                    throw LocalAsrDownloadException(LocalAsrDownloadErrorKind.INSUFFICIENT_STORAGE, "No space")
                }
                completed += model.id
                installed(model.id)
            }
            val coordinatorScope = kotlinx.coroutines.CoroutineScope(
                kotlinx.coroutines.SupervisorJob() + mainDispatcherRule.dispatcher,
            )
            val coordinator = ModelDownloadCoordinator(port, coordinatorScope)
            coordinator.enqueue(catalog("model-a"))
            coordinator.enqueue(catalog("model-b"))
            advanceUntilIdle()

            assertEquals("state=${coordinator.state.value}", listOf("model-b"), completed)
            val failure = coordinator.state.value.failedByModelId["model-a"]
            assertEquals(LocalAsrDownloadErrorKind.INSUFFICIENT_STORAGE, failure?.kind)
            assertTrue(failure?.canRetry == true)
            coordinatorScope.coroutineContext[kotlinx.coroutines.Job]?.cancel()
        }

    @Test
    fun `rate estimator computes speed and eta and classifies companions`() {
        var now = 1_000L
        val estimator = DownloadRateEstimator { now }

        val first = estimator.sample(
            LocalAsrDownloadProgress("m1", LocalAsrDownloadStage.DOWNLOADING, 1_000_000L, 10_000_000L),
        )
        assertNull(first.speedBytesPerSec)

        now = 2_000L
        val second = estimator.sample(
            LocalAsrDownloadProgress("m1", LocalAsrDownloadStage.DOWNLOADING, 3_000_000L, 10_000_000L),
        )
        assertEquals(2_000_000L, second.speedBytesPerSec)
        assertEquals(3L, second.etaSeconds)

        val verifying = estimator.sample(
            LocalAsrDownloadProgress("m1", LocalAsrDownloadStage.VERIFYING, 10_000_000L, 10_000_000L),
        )
        assertNull(verifying.speedBytesPerSec)

        assertEquals(
            DownloadComponentKind.VAD,
            classifyComponent(
                LocalAsrDownloadProgress("m1", LocalAsrDownloadStage.DOWNLOADING, 10, 20, "silero-v5-vad"),
            ),
        )
        assertEquals(
            DownloadComponentKind.VAD,
            classifyComponent(
                LocalAsrDownloadProgress("m1", LocalAsrDownloadStage.DOWNLOADING, 10, 20, "firered-vad"),
            ),
        )
        assertEquals(
            DownloadComponentKind.PUNCTUATION,
            classifyComponent(
                LocalAsrDownloadProgress(
                    "m1",
                    LocalAsrDownloadStage.DOWNLOADING,
                    10,
                    20,
                    "sherpa-onnx-punct-ct-transformer",
                ),
            ),
        )
        assertEquals(
            DownloadComponentKind.PUNCTUATION,
            classifyComponent(
                LocalAsrDownloadProgress(
                    "m1",
                    LocalAsrDownloadStage.DOWNLOADING,
                    10,
                    20,
                    "firered-punc-q8w",
                ),
            ),
        )
    }

    @Test
    fun `totalTaskCount deduplicates paused entries that also appear in failed map`() {
        val paused = InterruptedLocalAsrDownload(
            modelId = "m1",
            downloadedBytes = 100,
            totalBytes = 1_000,
        )
        val failed = ModelDownloadFailure(
            modelId = "m1",
            displayName = "M1",
            kind = LocalAsrDownloadErrorKind.NETWORK,
            message = "offline",
            canRetry = true,
        )
        val state = ModelDownloadManagerState(
            pausedByModelId = mapOf("m1" to paused, "m2" to paused.copy(modelId = "m2")),
            failedByModelId = mapOf("m1" to failed),
        )
        // m1 is counted once (failed), m2 once (paused)
        assertEquals(2, state.totalTaskCount)
    }

    @Test
    fun `refreshInterruptedDownloads preserves existing paused state when inspect fails`() =
        runTest(mainDispatcherRule.dispatcher) {
            val port = QueueFakeRecognitionPort(onDownload = { _, _, _ -> error("unused") })
            val paused = InterruptedLocalAsrDownload("m1", 512, 1_024)
            port.interruptedById["m1"] = paused
            val coordinator = ModelDownloadCoordinator(
                settingsPort = port,
                scope = backgroundScope,
            )

            coordinator.refreshInterruptedDownloads(listOf("m1"))
            runCurrent()
            assertEquals(setOf("m1"), coordinator.state.value.pausedByModelId.keys)

            port.throwOnInspect = true
            coordinator.refreshInterruptedDownloads(listOf("m1"))
            runCurrent()
            assertEquals(setOf("m1"), coordinator.state.value.pausedByModelId.keys)
        }

    @Test
    fun `speaker model pause uses speaker cancel handle and prechecks storage`() =
        runTest(mainDispatcherRule.dispatcher) {
            var asrCancelCalled = false
            var speakerCancelCalled = false
            val speakerCancelled = CompletableDeferred<Unit>()
            val asrPort = QueueFakeRecognitionPort(
                onCreateCancel = { LocalAsrDownloadCancelHandle { asrCancelCalled = true } },
                onDownload = { _, _, _ -> error("ASR download should not run for speaker model") },
            )
            val speakerPort = object : SpeakerModelStoragePort {
                override suspend fun listInstalledModels(): List<InstalledSpeakerModel> = emptyList()
                override fun createDownloadCancelHandle(): LocalAsrDownloadCancelHandle =
                    LocalAsrDownloadCancelHandle {
                        speakerCancelCalled = true
                        speakerCancelled.complete(Unit)
                    }

                override suspend fun downloadModel(
                    modelId: String,
                    mirrorPreferences: MirrorPreferences,
                    cancelHandle: LocalAsrDownloadCancelHandle?,
                    progress: LocalAsrDownloadProgressListener,
                ): InstalledSpeakerModel {
                    progress.onProgress(LocalAsrDownloadProgress(modelId, LocalAsrDownloadStage.DOWNLOADING, 100, 1000))
                    speakerCancelled.await()
                    throw LocalAsrDownloadException(LocalAsrDownloadErrorKind.CANCELLED, "Cancelled")
                }

                override suspend fun inspectInterruptedDownloads(
                    modelIds: List<String>,
                ): Map<String, InterruptedLocalAsrDownload> = emptyMap()

                override suspend fun discardInterruptedDownload(modelId: String): Boolean = false
                override suspend fun validateModel(modelId: String): Boolean = false
                override suspend fun deleteModel(modelId: String) = Unit
            }

            val coordinatorScope = kotlinx.coroutines.CoroutineScope(
                kotlinx.coroutines.SupervisorJob() + mainDispatcherRule.dispatcher,
            )
            val coordinator = ModelDownloadCoordinator(
                settingsPort = asrPort,
                scope = coordinatorScope,
                speakerModelStorage = speakerPort,
                deviceCapabilities = object : LocalAsrDeviceCapabilitiesPort {
                    override suspend fun detect(): LocalAsrDeviceCapabilities = LocalAsrDeviceCapabilities(
                        supported = true,
                        tier = LocalAsrDeviceTier.STANDARD,
                        cpuCores = 8,
                        totalMemoryBytes = 8L * 1_024 * 1_024 * 1_024,
                        availableStorageBytes = 10L * 1_024 * 1_024 * 1_024,
                        primaryAbi = "arm64-v8a",
                        recommendedThreads = 4,
                    )
                },
            )
            val speakerCatalog = LocalAsrCatalogModel(
                id = "sherpa-onnx-pyannote-segmentation-3-0",
                displayName = "Pyannote 3.0",
                modelType = SpeakerModelKind.SEGMENTATION.modelType,
                sizeLabel = "~6 MB",
                estimatedSizeBytes = 6L * 1_024 * 1_024,
                isRecommended = true,
            )

            coordinator.enqueue(speakerCatalog)
            advanceUntilIdle()
            coordinator.pause(speakerCatalog.id)
            advanceUntilIdle()

            assertFalse(asrCancelCalled)
            assertTrue(speakerCancelCalled)
            assertNull(coordinator.state.value.activeTask)
            assertTrue(speakerCatalog.id in coordinator.state.value.pausedByModelId)

            val lowStorageCoordinator = ModelDownloadCoordinator(
                settingsPort = asrPort,
                scope = coordinatorScope,
                speakerModelStorage = speakerPort,
                deviceCapabilities = object : LocalAsrDeviceCapabilitiesPort {
                    override suspend fun detect(): LocalAsrDeviceCapabilities = LocalAsrDeviceCapabilities(
                        supported = true,
                        tier = LocalAsrDeviceTier.STANDARD,
                        cpuCores = 8,
                        totalMemoryBytes = 8L * 1_024 * 1_024 * 1_024,
                        availableStorageBytes = 1_024L,
                        primaryAbi = "arm64-v8a",
                        recommendedThreads = 4,
                    )
                },
            )
            lowStorageCoordinator.enqueue(speakerCatalog)
            advanceUntilIdle()
            assertEquals(
                LocalAsrDownloadErrorKind.INSUFFICIENT_STORAGE,
                lowStorageCoordinator.state.value.failedByModelId[speakerCatalog.id]?.kind,
            )
            coordinatorScope.coroutineContext[kotlinx.coroutines.Job]?.cancel()
        }

    @Test
    fun `isDownloadingOrQueued includes active companion component and deduplicates resuming active task`() =
        runTest(mainDispatcherRule.dispatcher) {
            val finishFirst = CompletableDeferred<Unit>()
            val port = QueueFakeRecognitionPort(
                onDownload = { model, _, progress ->
                    progress.onProgress(
                        LocalAsrDownloadProgress(
                            modelId = model.id,
                            stage = LocalAsrDownloadStage.DOWNLOADING,
                            downloadedBytes = 100,
                            totalBytes = 1_000,
                            componentModelId = "firered-vad",
                        ),
                    )
                    finishFirst.await()
                    installed(model.id)
                },
            )
            val coordinator = ModelDownloadCoordinator(
                settingsPort = port,
                scope = backgroundScope,
            )
            val model = catalog("sensevoice")
            coordinator.enqueue(model)
            runCurrent()

            assertTrue(coordinator.state.value.isActive("sensevoice"))
            assertTrue(coordinator.state.value.isActiveComponent("firered-vad"))
            assertTrue(coordinator.state.value.isDownloadingOrQueued("firered-vad"))

            // Pause while active teardown is still pending, then immediately resume.
            coordinator.pause("sensevoice")
            runCurrent()
            coordinator.enqueue(model)
            runCurrent()

            // Active task must not be double-counted in queuedModels while still tearing down.
            assertEquals(1, coordinator.state.value.totalTaskCount)
            assertTrue(coordinator.state.value.queuedModels.none { it.modelId == "sensevoice" })

            finishFirst.complete(Unit)
            advanceUntilIdle()
        }

    @Test
    fun `discardPaused keeps entry and invokes onError when discard fails`() =
        runTest(mainDispatcherRule.dispatcher) {
            val port = QueueFakeRecognitionPort(onDownload = { _, _, _ -> error("unused") })
            port.interruptedById["m1"] = InterruptedLocalAsrDownload("m1", 100, 500)
            val companionPort = object : com.sona.android.application.recording.CompanionModelStoragePort {
                override suspend fun listInstalledModels() = emptyList<com.sona.android.application.recording.InstalledCompanionModel>()
                override suspend fun downloadModel(
                    modelId: String,
                    mirrorPreferences: MirrorPreferences,
                    cancelHandle: LocalAsrDownloadCancelHandle?,
                    progress: LocalAsrDownloadProgressListener,
                ) = error("unused")
                override suspend fun discardInterruptedDownload(modelId: String): Boolean {
                    throw java.io.IOException("disk error")
                }
                override suspend fun validateModel(modelId: String): Boolean = false
                override suspend fun deleteModel(modelId: String) = Unit
            }
            var errorReported = false
            val coordinator = ModelDownloadCoordinator(
                settingsPort = port,
                scope = backgroundScope,
                companionModelStorage = companionPort,
            )
            coordinator.refreshInterruptedDownloads(listOf("m1"))
            runCurrent()
            // Simulate companion interrupted entry whose discard throws
            port.interruptedById.remove("m1")
            coordinator.discardPaused("m1", onError = { errorReported = true })
            runCurrent()

            assertTrue(errorReported)
            assertTrue("m1" in coordinator.state.value.pausedByModelId)
        }

    private fun catalog(id: String) = LocalAsrCatalogModel(
        id = id,
        displayName = id.uppercase(),
        modelType = "sensevoice",
        sizeLabel = "~200 MB",
        estimatedSizeBytes = 200L * 1_024 * 1_024,
        isRecommended = false,
    )

    private fun installed(id: String) = LocalAsrModel(
        id = id,
        displayName = id.uppercase(),
        config = LocalSherpaConfig("/models/$id", 2, "sensevoice"),
    )
}

private class QueueFakeRecognitionPort(
    private val onCreateCancel: () -> LocalAsrDownloadCancelHandle = { LocalAsrDownloadCancelHandle {} },
    private val onDownload: suspend (
        LocalAsrCatalogModel,
        LocalAsrDownloadCancelHandle?,
        LocalAsrDownloadProgressListener,
    ) -> LocalAsrModel,
) : RecognitionSettingsPort {
    private val state = MutableStateFlow(RecognitionSettings())
    val interruptedById = mutableMapOf<String, InterruptedLocalAsrDownload>()
    var throwOnInspect: Boolean = false
    var lastDiscardedId: String? = null

    override val settings: Flow<RecognitionSettings> = state
    override suspend fun load(): RecognitionSettings = state.value
    override suspend fun selectModel(slot: AsrSelectionSlot, selection: AsrModelSelection?) = Unit
    override fun createDownloadCancelHandle(): LocalAsrDownloadCancelHandle = onCreateCancel()

    override suspend fun downloadLocalModel(
        model: LocalAsrCatalogModel,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = downloadLocalModel(model, null, progress)

    override suspend fun downloadLocalModel(
        model: LocalAsrCatalogModel,
        cancelHandle: LocalAsrDownloadCancelHandle?,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = onDownload(model, cancelHandle, progress)

    override suspend fun inspectInterruptedDownloads(
        modelIds: List<String>,
    ): Map<String, InterruptedLocalAsrDownload> {
        if (throwOnInspect) throw IllegalStateException("transient I/O error")
        return interruptedById.filterKeys { it in modelIds }
    }

    override suspend fun discardInterruptedDownload(modelId: String): Boolean {
        lastDiscardedId = modelId
        return interruptedById.remove(modelId) != null
    }

    override suspend fun validateLocalModel(modelId: String): LocalAsrModelValidation =
        LocalAsrModelValidation(modelId, true)

    override suspend fun deleteLocalModel(modelId: String) = Unit
}
