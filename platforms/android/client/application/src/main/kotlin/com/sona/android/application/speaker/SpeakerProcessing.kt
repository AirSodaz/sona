package com.sona.android.application.speaker

import com.sona.android.application.recording.InterruptedLocalAsrDownload
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDownloadCancelHandle
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalAsrModelRules
import com.sona.android.application.settings.MirrorPreferences
import kotlinx.coroutines.flow.Flow

const val DEFAULT_SPEAKER_SEGMENTATION_MODEL_ID = "sherpa-onnx-pyannote-segmentation-3-0"
const val DEFAULT_SPEAKER_EMBEDDING_MODEL_ID =
    "3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx"

const val SPEAKER_PROFILE_SAMPLE_MIN_DURATION_SECONDS = 4.0f
const val SPEAKER_PROFILE_LIMITED_MIN_TOTAL_DURATION_SECONDS = 8.0f
const val SPEAKER_PROFILE_READY_MIN_TOTAL_DURATION_SECONDS = 20.0f
const val SPEAKER_PROFILE_READY_MIN_SAMPLE_COUNT = 2

enum class SpeakerDiarizationSensitivity(val configValue: String) {
    PERMISSIVE("permissive"),
    BALANCED("balanced"),
    STRICT("strict"),
    ;

    companion object {
        fun fromConfigValue(raw: String?): SpeakerDiarizationSensitivity = when (raw?.trim()?.lowercase()) {
            "permissive", "loose" -> PERMISSIVE
            "strict", "tight" -> STRICT
            else -> BALANCED
        }
    }
}

enum class SpeakerModelKind(val modelType: String) {
    SEGMENTATION("speaker-segmentation"),
    EMBEDDING("speaker-embedding"),
    ;

    companion object {
        fun fromModelType(raw: String): SpeakerModelKind? = when (raw.trim().lowercase()) {
            SEGMENTATION.modelType -> SEGMENTATION
            EMBEDDING.modelType -> EMBEDDING
            else -> null
        }
    }
}

enum class SpeakerScenario {
    LIVE,
    BATCH,
}

enum class SpeakerProfileReadiness {
    NOT_READY,
    LIMITED,
    READY,
}

data class SpeakerModelCatalogItem(
    val id: String,
    val name: String,
    val kind: SpeakerModelKind,
    val sizeLabel: String,
    val estimatedSizeBytes: Long,
    val accuracy: Int? = null,
    val speed: Int? = null,
    val isRecommended: Boolean = false,
) {
    fun toDownloadCatalogModel(): LocalAsrCatalogModel = LocalAsrCatalogModel(
        id = id,
        displayName = name,
        modelType = kind.modelType,
        sizeLabel = sizeLabel,
        estimatedSizeBytes = estimatedSizeBytes,
        isRecommended = isRecommended,
        supportedModes = emptySet(),
        rules = LocalAsrModelRules(requiresVad = false, requiresPunctuation = false),
    )
}

data class InstalledSpeakerModel(
    val id: String,
    val name: String,
    val kind: SpeakerModelKind,
    val installPath: String,
    val sizeBytes: Long,
)

data class LocalSpeakerConfig(
    val liveEnabled: Boolean = false,
    val liveSegmentationModelId: String = "",
    val liveEmbeddingModelId: String = "",
    val batchEnabled: Boolean = false,
    val batchSegmentationModelId: String = "",
    val batchEmbeddingModelId: String = "",
    val sensitivity: SpeakerDiarizationSensitivity = SpeakerDiarizationSensitivity.BALANCED,
) {
    fun isEnabled(scenario: SpeakerScenario): Boolean = when (scenario) {
        SpeakerScenario.LIVE -> liveEnabled
        SpeakerScenario.BATCH -> batchEnabled
    }

    fun segmentationModelId(scenario: SpeakerScenario): String = when (scenario) {
        SpeakerScenario.LIVE -> liveSegmentationModelId
        SpeakerScenario.BATCH -> batchSegmentationModelId
    }

    fun embeddingModelId(scenario: SpeakerScenario): String = when (scenario) {
        SpeakerScenario.LIVE -> liveEmbeddingModelId
        SpeakerScenario.BATCH -> batchEmbeddingModelId
    }

    fun withEnabled(scenario: SpeakerScenario, enabled: Boolean): LocalSpeakerConfig = when (scenario) {
        SpeakerScenario.LIVE -> copy(liveEnabled = enabled)
        SpeakerScenario.BATCH -> copy(batchEnabled = enabled)
    }

    fun withSegmentationModelId(scenario: SpeakerScenario, modelId: String): LocalSpeakerConfig = when (scenario) {
        SpeakerScenario.LIVE -> copy(liveSegmentationModelId = modelId)
        SpeakerScenario.BATCH -> copy(batchSegmentationModelId = modelId)
    }

    fun withEmbeddingModelId(scenario: SpeakerScenario, modelId: String): LocalSpeakerConfig = when (scenario) {
        SpeakerScenario.LIVE -> copy(liveEmbeddingModelId = modelId)
        SpeakerScenario.BATCH -> copy(batchEmbeddingModelId = modelId)
    }
}

data class SpeakerProcessingRequest(
    val segmentationModelPath: String? = null,
    val embeddingModelPath: String? = null,
    val sensitivity: SpeakerDiarizationSensitivity = SpeakerDiarizationSensitivity.BALANCED,
    val projectId: String? = null,
)

data class SpeakerProfileSample(
    val id: String,
    val filePath: String,
    val sourceName: String,
    val durationSeconds: Float,
)

data class SpeakerProfileRecord(
    val id: String,
    val name: String,
    val enabled: Boolean = true,
    val scope: String = "global",
    val projectIds: List<String> = emptyList(),
    val samples: List<SpeakerProfileSample> = emptyList(),
) {
    val usableSamples: List<SpeakerProfileSample>
        get() = samples.filter {
            it.filePath.isNotBlank() && it.durationSeconds >= SPEAKER_PROFILE_SAMPLE_MIN_DURATION_SECONDS
        }

    val usableDurationSeconds: Float
        get() = usableSamples.sumOf { it.durationSeconds.toDouble() }.toFloat()

    val readiness: SpeakerProfileReadiness
        get() {
            val usableCount = usableSamples.size
            val totalDuration = usableDurationSeconds
            return when {
                usableCount >= SPEAKER_PROFILE_READY_MIN_SAMPLE_COUNT &&
                    totalDuration >= SPEAKER_PROFILE_READY_MIN_TOTAL_DURATION_SECONDS -> SpeakerProfileReadiness.READY
                usableCount >= 1 &&
                    totalDuration >= SPEAKER_PROFILE_LIMITED_MIN_TOTAL_DURATION_SECONDS -> SpeakerProfileReadiness.LIMITED
                else -> SpeakerProfileReadiness.NOT_READY
            }
        }
}

interface SpeakerSettingsPort {
    val settings: Flow<LocalSpeakerConfig>

    suspend fun load(): LocalSpeakerConfig
    suspend fun update(transform: (LocalSpeakerConfig) -> LocalSpeakerConfig): LocalSpeakerConfig
    suspend fun refreshFromStore() {}
}

fun interface SpeakerModelCatalogPort {
    suspend fun loadModels(): List<SpeakerModelCatalogItem>
}

interface SpeakerModelStoragePort {
    suspend fun listInstalledModels(): List<InstalledSpeakerModel>

    fun createDownloadCancelHandle(): LocalAsrDownloadCancelHandle = LocalAsrDownloadCancelHandle {}

    suspend fun downloadModel(
        modelId: String,
        mirrorPreferences: MirrorPreferences = MirrorPreferences(),
        cancelHandle: LocalAsrDownloadCancelHandle? = null,
        progress: LocalAsrDownloadProgressListener,
    ): InstalledSpeakerModel

    suspend fun inspectInterruptedDownloads(
        modelIds: List<String>,
    ): Map<String, InterruptedLocalAsrDownload> = emptyMap()

    suspend fun discardInterruptedDownload(modelId: String): Boolean = false

    suspend fun validateModel(modelId: String): Boolean

    suspend fun deleteModel(modelId: String)
}

interface SpeakerProfilePort {
    val profiles: Flow<List<SpeakerProfileRecord>>

    suspend fun load(): List<SpeakerProfileRecord>
    suspend fun save(profiles: List<SpeakerProfileRecord>)
    suspend fun update(
        transform: suspend (List<SpeakerProfileRecord>) -> List<SpeakerProfileRecord>,
    ): List<SpeakerProfileRecord> {
        val next = transform(load())
        save(next)
        return next
    }
    suspend fun refreshFromStore() {}

    suspend fun importSample(
        profileId: String,
        sourceLocator: String,
        sourceName: String?,
    ): SpeakerProfileSample

    suspend fun enrollSampleFromRecording(
        profileId: String,
        sourceAudioPath: String,
        startSeconds: Double,
        endSeconds: Double,
        sourceName: String?,
    ): SpeakerProfileSample

    suspend fun deleteSampleFile(
        profileId: String,
        sampleId: String,
    )
}

fun effectiveSpeakerEmbeddingModelId(
    config: LocalSpeakerConfig,
    scenario: SpeakerScenario,
    installedModels: List<InstalledSpeakerModel>,
): String {
    val explicit = config.embeddingModelId(scenario).trim()
    if (explicit.isNotEmpty()) return explicit
    return if (installedModels.any { it.id == DEFAULT_SPEAKER_EMBEDDING_MODEL_ID && it.kind == SpeakerModelKind.EMBEDDING }) {
        DEFAULT_SPEAKER_EMBEDDING_MODEL_ID
    } else {
        ""
    }
}

fun effectiveSpeakerSegmentationModelId(
    config: LocalSpeakerConfig,
    scenario: SpeakerScenario,
    installedModels: List<InstalledSpeakerModel>,
): String {
    val explicit = config.segmentationModelId(scenario).trim()
    if (explicit.isNotEmpty()) return explicit
    return if (scenario == SpeakerScenario.BATCH &&
        installedModels.any { it.id == DEFAULT_SPEAKER_SEGMENTATION_MODEL_ID && it.kind == SpeakerModelKind.SEGMENTATION }
    ) {
        DEFAULT_SPEAKER_SEGMENTATION_MODEL_ID
    } else {
        ""
    }
}

fun resolveLocalBatchSpeakerRequest(
    config: LocalSpeakerConfig,
    installedModels: List<InstalledSpeakerModel>,
    overrideEnabled: Boolean?,
    projectId: String?,
): SpeakerProcessingRequest? {
    val shouldRun = overrideEnabled ?: config.batchEnabled
    if (!shouldRun) return null
    val segId = effectiveSpeakerSegmentationModelId(config, SpeakerScenario.BATCH, installedModels)
        .ifEmpty { return null }
    val embId = effectiveSpeakerEmbeddingModelId(config, SpeakerScenario.BATCH, installedModels)
        .ifEmpty { return null }
    val seg = installedModels.firstOrNull { it.id == segId && it.kind == SpeakerModelKind.SEGMENTATION }
        ?: return null
    val emb = installedModels.firstOrNull { it.id == embId && it.kind == SpeakerModelKind.EMBEDDING }
        ?: return null
    return SpeakerProcessingRequest(
        segmentationModelPath = seg.installPath,
        embeddingModelPath = emb.installPath,
        sensitivity = config.sensitivity,
        projectId = projectId,
    )
}

fun resolveCloudVoiceprintSpeakerRequest(
    config: LocalSpeakerConfig,
    installedModels: List<InstalledSpeakerModel>,
    projectId: String?,
): SpeakerProcessingRequest? {
    val embId = effectiveSpeakerEmbeddingModelId(config, SpeakerScenario.BATCH, installedModels)
        .ifEmpty { return null }
    val emb = installedModels.firstOrNull { it.id == embId && it.kind == SpeakerModelKind.EMBEDDING }
        ?: return null
    return SpeakerProcessingRequest(
        segmentationModelPath = null,
        embeddingModelPath = emb.installPath,
        sensitivity = config.sensitivity,
        projectId = projectId,
    )
}

fun resolveLiveSpeakerRequest(
    config: LocalSpeakerConfig,
    installedModels: List<InstalledSpeakerModel>,
    projectId: String?,
): SpeakerProcessingRequest? {
    if (!config.liveEnabled) return null
    val embId = effectiveSpeakerEmbeddingModelId(config, SpeakerScenario.LIVE, installedModels)
        .ifEmpty { return null }
    val emb = installedModels.firstOrNull { it.id == embId && it.kind == SpeakerModelKind.EMBEDDING }
        ?: return null
    val segId = effectiveSpeakerSegmentationModelId(config, SpeakerScenario.LIVE, installedModels)
    return SpeakerProcessingRequest(
        segmentationModelPath = segId.takeIf { it.isNotEmpty() }
            ?.let { id -> installedModels.firstOrNull { it.id == id && it.kind == SpeakerModelKind.SEGMENTATION }?.installPath },
        embeddingModelPath = emb.installPath,
        sensitivity = config.sensitivity,
        projectId = projectId,
    )
}

fun isLocalBatchSpeakerReady(
    config: LocalSpeakerConfig,
    installedModels: List<InstalledSpeakerModel>,
): Boolean = resolveLocalBatchSpeakerRequest(
    config = config,
    installedModels = installedModels,
    overrideEnabled = true,
    projectId = null,
) != null
