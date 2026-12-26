package com.sona.android.application.recording

import com.sona.android.application.settings.MirrorPreferences
import kotlinx.coroutines.flow.Flow

const val DEFAULT_VAD_MODEL_ID = "firered-vad"
const val DEFAULT_PUNCTUATION_MODEL_ID = "firered-punc-q8w"

val COMPATIBLE_VAD_MODEL_IDS = listOf(
    DEFAULT_VAD_MODEL_ID,
    "silero-v5-vad",
    "silero-v6-vad",
    "fsmn-vad",
    "silero-vad",
)

val COMPATIBLE_PUNCTUATION_MODEL_IDS = listOf(
    DEFAULT_PUNCTUATION_MODEL_ID,
    "punct-pcs-47lang-int8",
    "punct-xlm-roberta-47lang-int8",
    "sherpa-onnx-punct-ct-transformer-zh-en-vocab272727-2024-04-12",
)

enum class CompanionModelKind(val modelType: String) {
    VAD("vad"),
    PUNCTUATION("punctuation"),
    ;

    companion object {
        fun fromModelType(raw: String): CompanionModelKind? = when (raw.trim().lowercase()) {
            VAD.modelType -> VAD
            PUNCTUATION.modelType -> PUNCTUATION
            else -> null
        }
    }
}

enum class CompanionScenario {
    LIVE,
    BATCH,
}

data class CompanionModelCatalogItem(
    val id: String,
    val name: String,
    val versionLabel: String? = null,
    val kind: CompanionModelKind,
    val engine: String = "sherpa-onnx",
    val languages: List<String> = emptyList(),
    val sizeLabel: String,
    val estimatedSizeBytes: Long,
    val accuracy: Int? = null,
    val speed: Int? = null,
    val isRecommended: Boolean = false,
) {
    val displayLabel: String
        get() = versionLabel
            ?.trim()
            ?.takeIf { it.isNotEmpty() && !name.contains(it, ignoreCase = true) }
            ?.let { "$name · $it" }
            ?: name

    fun toDownloadCatalogModel(): LocalAsrCatalogModel = LocalAsrCatalogModel(
        id = id,
        displayName = displayLabel,
        modelType = kind.modelType,
        languages = languages,
        languageMode = if (languages.isEmpty()) LanguageMode.NONE else LanguageMode.AUTO,
        sizeLabel = sizeLabel,
        estimatedSizeBytes = estimatedSizeBytes,
        isRecommended = isRecommended,
        supportedModes = emptySet(),
        versionLabel = versionLabel,
        engine = engine,
        ratings = if (accuracy != null || speed != null) {
            LocalAsrModelRatings(accuracy = accuracy, speed = speed)
        } else {
            null
        },
        rules = LocalAsrModelRules(requiresVad = false, requiresPunctuation = false),
    )
}

data class InstalledCompanionModel(
    val id: String,
    val name: String,
    val kind: CompanionModelKind,
    val installPath: String,
    val sizeBytes: Long,
) {
    fun matchesRef(rawRef: String): Boolean {
        val trimmed = rawRef.trim()
        if (trimmed.isEmpty()) return false
        if (id == trimmed || installPath == trimmed) return true
        val normalizedRef = normalizeCompanionModelRef(trimmed)
        if (normalizedRef.isEmpty()) return false
        return id == normalizedRef || normalizeCompanionModelRef(installPath) == normalizedRef
    }
}

data class LocalCompanionConfig(
    val liveVadModelPath: String = "",
    val batchVadModelPath: String = "",
    val livePunctuationModelPath: String = "",
    val batchPunctuationModelPath: String = "",
) {
    fun modelRef(scenario: CompanionScenario, kind: CompanionModelKind): String = when (scenario) {
        CompanionScenario.LIVE -> when (kind) {
            CompanionModelKind.VAD -> liveVadModelPath
            CompanionModelKind.PUNCTUATION -> livePunctuationModelPath
        }
        CompanionScenario.BATCH -> when (kind) {
            CompanionModelKind.VAD -> batchVadModelPath
            CompanionModelKind.PUNCTUATION -> batchPunctuationModelPath
        }
    }

    fun withModelRef(
        scenario: CompanionScenario,
        kind: CompanionModelKind,
        value: String,
    ): LocalCompanionConfig = when (scenario) {
        CompanionScenario.LIVE -> when (kind) {
            CompanionModelKind.VAD -> copy(liveVadModelPath = value)
            CompanionModelKind.PUNCTUATION -> copy(livePunctuationModelPath = value)
        }
        CompanionScenario.BATCH -> when (kind) {
            CompanionModelKind.VAD -> copy(batchVadModelPath = value)
            CompanionModelKind.PUNCTUATION -> copy(batchPunctuationModelPath = value)
        }
    }
}

fun interface CompanionModelCatalogPort {
    suspend fun loadModels(): List<CompanionModelCatalogItem>
}

object NoOpLocalAsrDownloadCancelHandle : LocalAsrDownloadCancelHandle {
    override fun cancel() = Unit
}

interface CompanionModelStoragePort {
    suspend fun listInstalledModels(): List<InstalledCompanionModel>

    fun createDownloadCancelHandle(): LocalAsrDownloadCancelHandle = NoOpLocalAsrDownloadCancelHandle

    suspend fun downloadModel(
        modelId: String,
        mirrorPreferences: MirrorPreferences = MirrorPreferences(),
        cancelHandle: LocalAsrDownloadCancelHandle? = null,
        progress: LocalAsrDownloadProgressListener,
    ): InstalledCompanionModel

    suspend fun inspectInterruptedDownloads(
        modelIds: List<String>,
    ): Map<String, InterruptedLocalAsrDownload> = emptyMap()

    suspend fun discardInterruptedDownload(modelId: String): Boolean = false

    suspend fun validateModel(modelId: String): Boolean

    suspend fun deleteModel(modelId: String)
}

interface CompanionSettingsPort {
    val settings: Flow<LocalCompanionConfig>

    suspend fun load(): LocalCompanionConfig
    suspend fun update(transform: (LocalCompanionConfig) -> LocalCompanionConfig): LocalCompanionConfig
    suspend fun refreshFromStore() {}
}

sealed interface ResolvedLocalAsrCompanions {
    data class Ready(
        val vadModelPath: String?,
        val punctuationModelPath: String?,
    ) : ResolvedLocalAsrCompanions

    data class Missing(
        val missingVad: Boolean,
        val missingPunctuation: Boolean,
    ) : ResolvedLocalAsrCompanions
}

fun normalizeCompanionModelRef(raw: String): String {
    val trimmed = raw.trim()
    if (trimmed.isEmpty()) return ""
    val normalized = trimmed.replace('\\', '/')
    val lastSegment = normalized.trimEnd('/').substringAfterLast('/')
    return lastSegment.ifEmpty { trimmed }
}

fun effectiveCompanionModel(
    config: LocalCompanionConfig,
    scenario: CompanionScenario,
    kind: CompanionModelKind,
    installedModels: List<InstalledCompanionModel>,
): InstalledCompanionModel? {
    val candidates = installedModels.filter { it.kind == kind }
    if (candidates.isEmpty()) return null

    val explicitRef = config.modelRef(scenario, kind)
    if (explicitRef.isNotBlank()) {
        candidates.firstOrNull { it.matchesRef(explicitRef) }?.let { return it }
    }

    val priorityIds = when (kind) {
        CompanionModelKind.VAD -> COMPATIBLE_VAD_MODEL_IDS
        CompanionModelKind.PUNCTUATION -> COMPATIBLE_PUNCTUATION_MODEL_IDS
    }
    for (candidateId in priorityIds) {
        candidates.firstOrNull { it.id == candidateId }?.let { return it }
    }
    return candidates.firstOrNull()
}

fun resolveLocalAsrCompanions(
    model: LocalAsrModel,
    scenario: CompanionScenario,
    config: LocalCompanionConfig,
    installedCompanions: List<InstalledCompanionModel>,
): ResolvedLocalAsrCompanions {
    val vad = if (model.rules.requiresVad) {
        effectiveCompanionModel(config, scenario, CompanionModelKind.VAD, installedCompanions)
    } else {
        null
    }
    val punctuation = if (model.rules.requiresPunctuation) {
        effectiveCompanionModel(config, scenario, CompanionModelKind.PUNCTUATION, installedCompanions)
    } else {
        null
    }
    val missingVad = model.rules.requiresVad && vad == null
    val missingPunctuation = model.rules.requiresPunctuation && punctuation == null
    return if (missingVad || missingPunctuation) {
        ResolvedLocalAsrCompanions.Missing(
            missingVad = missingVad,
            missingPunctuation = missingPunctuation,
        )
    } else {
        ResolvedLocalAsrCompanions.Ready(
            vadModelPath = vad?.installPath,
            punctuationModelPath = punctuation?.installPath,
        )
    }
}

fun formatMissingCompanionsMessage(missingVad: Boolean, missingPunctuation: Boolean): String =
    when {
        missingVad && missingPunctuation ->
            "Required VAD and punctuation models are not installed. Download them in Local Models settings."
        missingVad ->
            "A required VAD model is not installed. Download one in Local Models settings."
        missingPunctuation ->
            "A required punctuation model is not installed. Download one in Local Models settings."
        else ->
            "Required companion models are not installed."
    }
