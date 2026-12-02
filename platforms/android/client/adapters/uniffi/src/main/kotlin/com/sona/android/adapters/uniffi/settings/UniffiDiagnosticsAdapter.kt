package com.sona.android.adapters.uniffi.settings

import com.sona.android.adapters.uniffi.recording.parseJsonObject
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.BatchCredentialSettingsPort
import com.sona.android.application.recording.LocalAsrDeviceCapabilitiesPort
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.RecognitionSettingsPort
import com.sona.android.application.settings.AppLogPort
import com.sona.android.application.settings.DiagnosticsModelCheck
import com.sona.android.application.settings.DiagnosticsPort
import com.sona.android.application.settings.DiagnosticsSummary
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import uniffi.sona_uniffi_bind.loadDiagnosticsSnapshotJson

internal fun interface UniffiDiagnosticsBindings {
    suspend fun loadSnapshotJson(appDataDir: String, inputJson: String): String
}

internal object GeneratedUniffiDiagnosticsBindings : UniffiDiagnosticsBindings {
    override suspend fun loadSnapshotJson(appDataDir: String, inputJson: String): String =
        loadDiagnosticsSnapshotJson(appDataDir, inputJson)
}

class UniffiDiagnosticsAdapter internal constructor(
    private val appDataDir: String,
    private val logDirPath: String,
    private val recognitionSettings: RecognitionSettingsPort,
    private val batchCredentials: BatchCredentialSettingsPort,
    private val deviceCapabilities: LocalAsrDeviceCapabilitiesPort,
    private val appLogs: AppLogPort,
    private val bindings: UniffiDiagnosticsBindings,
) : DiagnosticsPort {
    constructor(
        appDataDir: String,
        logDirPath: String,
        recognitionSettings: RecognitionSettingsPort,
        batchCredentials: BatchCredentialSettingsPort,
        deviceCapabilities: LocalAsrDeviceCapabilitiesPort,
        appLogs: AppLogPort,
    ) : this(
        appDataDir = appDataDir,
        logDirPath = logDirPath,
        recognitionSettings = recognitionSettings,
        batchCredentials = batchCredentials,
        deviceCapabilities = deviceCapabilities,
        appLogs = appLogs,
        bindings = GeneratedUniffiDiagnosticsBindings,
    )

    override suspend fun loadSummary(
        microphonePermissionGranted: Boolean,
        notificationPermissionGranted: Boolean,
    ): DiagnosticsSummary = withContext(Dispatchers.IO) {
        val recognition = recognitionSettings.load()
        val capabilities = deviceCapabilities.detect()
        val installedById = recognition.installedModels.associateBy { it.id }

        val liveModel = (recognition.liveSelection as? AsrModelSelection.Local)?.modelId?.let(installedById::get)
        val batchModel = (recognition.batchSelection as? AsrModelSelection.Local)?.modelId?.let(installedById::get)
        val gpuAcceleration = (liveModel?.config?.gpuAcceleration ?: batchModel?.config?.gpuAcceleration)
            ?.trim()
            ?.ifEmpty { null }
            ?: "auto"

        val inputJson = buildJsonObject {
            put(
                "config",
                buildJsonObject {
                    put("streamingModelPath", liveModel?.config?.modelPath.orEmpty())
                    put("batchModelPath", batchModel?.config?.modelPath.orEmpty())
                    put("vadModelPath", (liveModel?.config?.vadModel ?: batchModel?.config?.vadModel).orEmpty())
                    put(
                        "punctuationModelPath",
                        (liveModel?.config?.punctuationModel ?: batchModel?.config?.punctuationModel).orEmpty(),
                    )
                    put("microphoneId", "mobile-default")
                    put("ffmpegEnabled", false)
                    put("ffmpegPath", "")
                    put("gpuAcceleration", gpuAcceleration)
                },
            )
            put(
                "selectedModels",
                buildJsonObject {
                    putModelSummary("live", liveModel)
                    putModelSummary("batch", batchModel)
                },
            )
            put("permissionState", if (microphonePermissionGranted) "granted" else "denied")
            put(
                "microphoneProbe",
                buildJsonObject {
                    put("options", buildJsonArray {})
                    put("available", microphonePermissionGranted)
                    putOptionalString(
                        "errorMessage",
                        if (microphonePermissionGranted) null else "microphone_permission_denied",
                    )
                },
            )
            put(
                "systemAudioProbe",
                buildJsonObject {
                    put("options", buildJsonArray {})
                    put("available", false)
                    put("errorMessage", "unsupported")
                },
            )
            put(
                "voiceTypingReadiness",
                buildJsonObject {
                    put("state", if (microphonePermissionGranted) "ready" else "off")
                    put("lastErrorMessage", JsonNull)
                },
            )
            put(
                "runtimeEnvironment",
                buildJsonObject {
                    put("ffmpegPath", "mobile://ffmpeg")
                    put("ffmpegExists", false)
                    put("logDirPath", logDirPath)
                },
            )
            put("onboardingReady", true)
            put("punctuationRequired", false)
        }.toString()

        val snapshot = parseJsonObject(bindings.loadSnapshotJson(appDataDir, inputJson), "Diagnostics snapshot")
        val pathStatuses = snapshot["pathStatuses"] as? JsonObject
        val scannedAt = snapshot["scannedAt"]?.jsonPrimitive?.contentOrNull.orEmpty()
        val configuredProviders = batchCredentials.configuration.first().configuredProviderIds
        val liveCheck = checkSlot(
            "live",
            recognition.liveSelection,
            installedById,
            configuredProviders,
            pathStatuses?.get("liveModel").isPresent(),
        )
        val batchCheck = checkSlot(
            "batch",
            recognition.batchSelection,
            installedById,
            configuredProviders,
            pathStatuses?.get("batchModel").isPresent(),
        )

        val overallStatus = if (microphonePermissionGranted && liveCheck.ready && batchCheck.ready) {
            "ready"
        } else {
            "attention"
        }

        DiagnosticsSummary(
            overallStatus = overallStatus,
            deviceAbi = capabilities.primaryAbi,
            deviceTier = capabilities.tier.name.lowercase(),
            cpuCores = capabilities.cpuCores,
            totalMemoryBytes = capabilities.totalMemoryBytes,
            availableStorageBytes = capabilities.availableStorageBytes,
            microphonePermissionGranted = microphonePermissionGranted,
            notificationPermissionGranted = notificationPermissionGranted,
            liveModelCheck = liveCheck,
            batchModelCheck = batchCheck,
            logFileSizeBytes = appLogs.logSizeBytes(),
            scannedAt = scannedAt,
        )
    }

    private fun JsonElement?.isPresent(): Boolean? {
        val obj = (this as? JsonObject) ?: return null
        val kind = obj["kind"]?.jsonPrimitive?.contentOrNull
        val error = obj["error"]?.takeUnless { it is JsonNull }?.jsonPrimitive?.contentOrNull
        return (kind == "file" || kind == "directory") && error == null
    }

    private fun checkSlot(
        slotName: String,
        selection: AsrModelSelection?,
        installedById: Map<String, LocalAsrModel>,
        configuredProviders: Set<String>,
        pathExists: Boolean?,
    ): DiagnosticsModelCheck = when (selection) {
        null -> DiagnosticsModelCheck(slotName, "None", false, "not_selected")
        is AsrModelSelection.Online -> {
            val hasKey = selection.providerId in configuredProviders
            val label = listOfNotNull(
                selection.providerId,
                selection.modelId?.takeIf { it.isNotBlank() },
            ).joinToString(" · ")
            DiagnosticsModelCheck(
                slotName = slotName,
                label = label,
                ready = hasKey,
                detail = if (hasKey) "credential_configured" else "credential_missing",
            )
        }
        is AsrModelSelection.Local -> {
            val model = installedById[selection.modelId]
            val ready = model != null && (pathExists != false)
            DiagnosticsModelCheck(
                slotName = slotName,
                label = model?.displayName ?: selection.modelId,
                ready = ready,
                detail = if (ready) "installed" else "model_missing",
            )
        }
    }
}

private fun kotlinx.serialization.json.JsonObjectBuilder.putModelSummary(
    key: String,
    model: LocalAsrModel?,
) {
    if (model == null) {
        put(key, JsonNull)
    } else {
        put(
            key,
            buildJsonObject {
                put("id", model.id)
                put("name", model.displayName)
            },
        )
    }
}

private fun kotlinx.serialization.json.JsonObjectBuilder.putOptionalString(
    key: String,
    value: String?,
) {
    if (value == null) {
        put(key, JsonNull)
    } else {
        put(key, value)
    }
}
