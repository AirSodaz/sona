package com.sona.android.adapters.uniffi.speaker

import com.sona.android.adapters.uniffi.config.LocalModelsDeviceDto
import com.sona.android.adapters.uniffi.config.UniffiUnifiedConfigRepository
import com.sona.android.application.speaker.LocalSpeakerConfig
import com.sona.android.application.speaker.SpeakerDiarizationSensitivity
import com.sona.android.application.speaker.SpeakerSettingsPort
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * Persists desktop-aligned live/batch speaker diarization settings and sensitivity
 * inside SQLite `config_device.localModels` via [UniffiUnifiedConfigRepository].
 */
class UniffiSpeakerConfigAdapter(
    private val unifiedConfig: UniffiUnifiedConfigRepository,
) : SpeakerSettingsPort {
    override val settings: Flow<LocalSpeakerConfig> =
        unifiedConfig.deviceFlow
            .map { it.localModels.toDomain() }
            .distinctUntilChanged()

    override suspend fun load(): LocalSpeakerConfig =
        unifiedConfig.currentDevice().localModels.toDomain()

    override suspend fun update(
        transform: (LocalSpeakerConfig) -> LocalSpeakerConfig,
    ): LocalSpeakerConfig {
        val updated = unifiedConfig.updateDevice { current ->
            val currentDomain = current.localModels.toDomain()
            val next = transform(currentDomain)
            if (next == currentDomain) {
                return@updateDevice buildJsonObject {}
            }
            buildJsonObject {
                put(
                    "localModels",
                    buildJsonObject {
                        put("liveSpeakerDiarizationEnabled", next.liveEnabled)
                        put("liveSpeakerSegmentationModelPath", next.liveSegmentationModelId)
                        put("liveSpeakerEmbeddingModelPath", next.liveEmbeddingModelId)
                        put("batchSpeakerDiarizationEnabled", next.batchEnabled)
                        put("batchSpeakerSegmentationModelPath", next.batchSegmentationModelId)
                        put("batchSpeakerEmbeddingModelPath", next.batchEmbeddingModelId)
                        put("speakerDiarizationSensitivity", next.sensitivity.configValue)
                    },
                )
            }
        }
        return updated.localModels.toDomain()
    }

    override suspend fun refreshFromStore() {
        unifiedConfig.reload()
    }
}

private fun LocalModelsDeviceDto.toDomain(): LocalSpeakerConfig = LocalSpeakerConfig(
    liveEnabled = liveSpeakerDiarizationEnabled,
    liveSegmentationModelId = normalizeStoredModelRef(liveSpeakerSegmentationModelPath),
    liveEmbeddingModelId = normalizeStoredModelRef(liveSpeakerEmbeddingModelPath),
    batchEnabled = batchSpeakerDiarizationEnabled,
    batchSegmentationModelId = normalizeStoredModelRef(batchSpeakerSegmentationModelPath),
    batchEmbeddingModelId = normalizeStoredModelRef(batchSpeakerEmbeddingModelPath),
    sensitivity = SpeakerDiarizationSensitivity.fromConfigValue(speakerDiarizationSensitivity),
)

internal fun normalizeStoredModelRef(raw: String): String {
    val trimmed = raw.trim()
    if (trimmed.isEmpty()) return ""
    val normalized = trimmed.replace('\\', '/')
    val lastSegment = normalized.trimEnd('/').substringAfterLast('/')
    return lastSegment.ifEmpty { trimmed }
}
