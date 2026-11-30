package com.sona.android.adapters.uniffi.settings

import com.sona.android.adapters.uniffi.recording.parseJsonObject
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.BatchCredentialConfiguration
import com.sona.android.application.recording.BatchCredentialSettingsPort
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDeviceCapabilities
import com.sona.android.application.recording.LocalAsrDeviceCapabilitiesPort
import com.sona.android.application.recording.LocalAsrDeviceTier
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrModelValidation
import com.sona.android.application.recording.LocalSherpaConfig
import com.sona.android.application.recording.OnlineAsrProvider
import com.sona.android.application.recording.OnlineBatchCredential
import com.sona.android.application.recording.RecognitionSettings
import com.sona.android.application.recording.RecognitionSettingsPort
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.AppLogPort
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class UniffiDiagnosticsAdapterTest {
    @Test
    fun `loadSummary serializes gpuAcceleration and parses snapshot json`() = runTest {
        var capturedDir: String? = null
        var capturedInputJson: String? = null

        val liveModel = LocalAsrModel(
            id = "live-model",
            displayName = "Live Model",
            config = LocalSherpaConfig(
                modelPath = "/data/models/live",
                numThreads = 4,
                modelType = "paraformer",
                vadModel = "/data/models/vad.onnx",
                gpuAcceleration = "cpu",
            ),
        )
        val batchModel = LocalAsrModel(
            id = "batch-model",
            displayName = "Batch Model",
            config = LocalSherpaConfig(
                modelPath = "/data/models/batch",
                numThreads = 4,
                modelType = "sensevoice",
            ),
        )

        val adapter = UniffiDiagnosticsAdapter(
            appDataDir = "/data/user/0/com.sona/files",
            logDirPath = "/data/user/0/com.sona/logs",
            recognitionSettings = FakeRecognitionSettingsPort(
                RecognitionSettings(
                    liveSelection = AsrModelSelection.Local("live-model"),
                    batchSelection = AsrModelSelection.Local("batch-model"),
                    installedModels = listOf(liveModel, batchModel),
                ),
            ),
            batchCredentials = FakeBatchCredentialSettingsPort(),
            deviceCapabilities = LocalAsrDeviceCapabilitiesPort {
                LocalAsrDeviceCapabilities(
                    supported = true,
                    tier = LocalAsrDeviceTier.HIGH,
                    cpuCores = 8,
                    totalMemoryBytes = 8_000_000_000L,
                    availableStorageBytes = 16_000_000_000L,
                    primaryAbi = "arm64-v8a",
                    recommendedThreads = 4,
                )
            },
            appLogs = FakeAppLogPort(),
            bindings = UniffiDiagnosticsBindings { appDataDir, inputJson ->
                capturedDir = appDataDir
                capturedInputJson = inputJson
                """
                {
                  "scannedAt": "2026-11-30T07:45:00Z",
                  "pathStatuses": {
                    "liveModel": { "path": "/data/models/live", "kind": "directory", "error": null },
                    "batchModel": { "path": "/data/models/batch", "kind": "missing", "error": "missing" }
                  }
                }
                """.trimIndent()
            },
        )

        val summary = adapter.loadSummary(
            microphonePermissionGranted = true,
            notificationPermissionGranted = true,
        )

        assertEquals("/data/user/0/com.sona/files", capturedDir)
        val request = parseJsonObject(checkNotNull(capturedInputJson), "request")
        val config = request.getValue("config").jsonObject
        assertEquals("cpu", config.getValue("gpuAcceleration").jsonPrimitive.content)
        assertEquals("/data/models/live", config.getValue("streamingModelPath").jsonPrimitive.content)
        assertEquals("/data/models/batch", config.getValue("batchModelPath").jsonPrimitive.content)
        assertEquals("granted", request.getValue("permissionState").jsonPrimitive.content)
        assertEquals(
            "ready",
            request.getValue("voiceTypingReadiness").jsonObject.getValue("state").jsonPrimitive.content,
        )

        assertEquals("2026-11-30T07:45:00Z", summary.scannedAt)
        assertEquals("attention", summary.overallStatus)
        assertTrue(summary.liveModelCheck.ready)
        assertFalse(summary.batchModelCheck.ready)
        assertEquals("model_missing", summary.batchModelCheck.detail)
    }

    @Test
    fun `loadSummary serializes valid voiceTypingReadiness state when microphone permission is denied`() = runTest {
        var capturedInputJson: String? = null
        val adapter = UniffiDiagnosticsAdapter(
            appDataDir = "/data/user/0/com.sona/files",
            logDirPath = "/data/user/0/com.sona/logs",
            recognitionSettings = FakeRecognitionSettingsPort(RecognitionSettings()),
            batchCredentials = FakeBatchCredentialSettingsPort(),
            deviceCapabilities = LocalAsrDeviceCapabilitiesPort {
                LocalAsrDeviceCapabilities(
                    supported = true,
                    tier = LocalAsrDeviceTier.HIGH,
                    cpuCores = 8,
                    totalMemoryBytes = 8_000_000_000L,
                    availableStorageBytes = 16_000_000_000L,
                    primaryAbi = "arm64-v8a",
                    recommendedThreads = 4,
                )
            },
            appLogs = FakeAppLogPort(),
            bindings = UniffiDiagnosticsBindings { _, inputJson ->
                capturedInputJson = inputJson
                """
                {
                  "scannedAt": "2026-11-30T07:45:00Z",
                  "pathStatuses": {}
                }
                """.trimIndent()
            },
        )

        val summary = adapter.loadSummary(
            microphonePermissionGranted = false,
            notificationPermissionGranted = true,
        )

        val request = parseJsonObject(checkNotNull(capturedInputJson), "request")
        assertEquals("denied", request.getValue("permissionState").jsonPrimitive.content)
        assertEquals(
            "off",
            request.getValue("voiceTypingReadiness").jsonObject.getValue("state").jsonPrimitive.content,
        )
        assertEquals("attention", summary.overallStatus)
    }

    private class FakeRecognitionSettingsPort(
        private val initial: RecognitionSettings,
    ) : RecognitionSettingsPort {
        override val settings: Flow<RecognitionSettings> = MutableStateFlow(initial)
        override suspend fun load(): RecognitionSettings = initial
        override suspend fun selectModel(slot: AsrSelectionSlot, selection: AsrModelSelection?) = Unit
        override suspend fun downloadLocalModel(
            model: LocalAsrCatalogModel,
            progress: LocalAsrDownloadProgressListener,
        ): LocalAsrModel = error("unused")
        override suspend fun validateLocalModel(modelId: String): LocalAsrModelValidation = error("unused")
        override suspend fun deleteLocalModel(modelId: String) = Unit
    }

    private class FakeBatchCredentialSettingsPort : BatchCredentialSettingsPort {
        override val configuration: Flow<BatchCredentialConfiguration> =
            MutableStateFlow(BatchCredentialConfiguration())
        override suspend fun selectProvider(provider: OnlineAsrProvider) = Unit
        override suspend fun save(provider: OnlineAsrProvider, credential: OnlineBatchCredential) = Unit
        override suspend fun clear(provider: OnlineAsrProvider) = Unit
    }

    private class FakeAppLogPort : AppLogPort {
        override fun currentLogLevel(): AppLogLevel = AppLogLevel.INFO
        override fun applyLogLevel(level: AppLogLevel) = Unit
        override suspend fun logSizeBytes(): Long = 1024L
        override suspend fun readRecentLogs(maxBytes: Int): String = ""
        override suspend fun clearLogs() = Unit
    }
}
