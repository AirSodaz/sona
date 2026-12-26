package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.LanguageMode
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrModelCatalogPort
import com.sona.android.application.recording.LocalAsrModelLabel
import com.sona.android.application.recording.LocalAsrModelRatings
import com.sona.android.application.recording.LocalAsrModelRules
import com.sona.android.application.recording.LocalAsrTimestampHint
import com.sona.android.application.recording.LocalSherpaConfig
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.sona_uniffi_bind.FfiLanguageMode
import uniffi.sona_uniffi_bind.FfiModelLabel
import uniffi.sona_uniffi_bind.FfiModelRatings
import uniffi.sona_uniffi_bind.FfiModelRules
import uniffi.sona_uniffi_bind.FfiPresetModel
import uniffi.sona_uniffi_bind.FfiTimestampSupportHint
import uniffi.sona_uniffi_bind.presetModels

class UniffiLocalAsrModelCatalogAdapter(
    private val modelSources: AndroidModelSourceRepository = AndroidModelSourceRepository(),
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val presetModelsProvider: () -> List<FfiPresetModel> = ::presetModels,
) : LocalAsrModelCatalogPort {
    override suspend fun loadModels(): List<LocalAsrCatalogModel> = withContext(ioDispatcher) {
        val presets = presetModelsProvider().associateBy { it.id }
        val sources = modelSources.loadSources()
        sources.mapNotNull { source ->
            val preset = presets[source.id]
            if (preset != null) {
                preset.toApplication(source)
            } else {
                source.toApplication()
            }
        }.filter { it.supportedModes.isNotEmpty() }
    }

    private fun FfiPresetModel.toApplication(source: AndroidModelSource? = null): LocalAsrCatalogModel {
        val resolvedSizeLabel = size.ifBlank { source?.size.orEmpty() }
        val exactBytes = if (artifacts.isNotEmpty() && artifacts.all { it.sizeBytes != null }) {
            artifacts.sumOf { artifact ->
                artifact.sizeBytes!!.coerceAtMost(Long.MAX_VALUE.toULong()).toLong()
            }
        } else {
            null
        }
        val resolvedLanguages = if (languages.isNotEmpty()) {
            languages
        } else {
            source?.languages.orEmpty()
        }
        val fallbackName = sanitizeLocalModelDisplayName(
            listOfNotNull(name, versionLabel).distinct().joinToString(" "),
        )
        return LocalAsrCatalogModel(
            id = id,
            displayName = source?.name?.ifBlank { null } ?: fallbackName.ifBlank { name },
            modelType = modelType,
            languages = resolvedLanguages,
            languageMode = languageMode.toApplication(),
            sizeLabel = resolvedSizeLabel,
            estimatedSizeBytes = exactBytes ?: parseSizeBytes(resolvedSizeLabel),
            isRecommended = source?.isRecommended ?: isRecommended,
            supportedModes = modes.mapNotNullTo(mutableSetOf()) {
                when (it) {
                    "streaming" -> AsrMode.STREAMING
                    "live" -> AsrMode.STREAMING
                    "batch" -> AsrMode.BATCH
                    else -> null
                }
            },
            config = LocalSherpaConfig(
                modelPath = "",
                numThreads = 2,
                modelType = modelType,
            ),
            versionLabel = versionLabel,
            groupId = groupId,
            familyName = name.ifBlank { null },
            engine = engine.ifBlank { "sherpa-onnx" },
            descriptionKey = description,
            fallbackDescription = source?.description,
            ratings = ratings?.toApplication(),
            labels = labels.mapTo(mutableSetOf()) { it.toApplication() },
            rules = rules.toApplication(),
            exactSizeBytes = exactBytes,
        )
    }

    private fun AndroidModelSource.toApplication(): LocalAsrCatalogModel =
        LocalAsrCatalogModel(
            id = id,
            displayName = name,
            modelType = modelType,
            languages = languages,
            languageMode = when (languageMode.lowercase()) {
                "selectable" -> LanguageMode.SELECTABLE
                "fixed" -> LanguageMode.FIXED
                "none" -> LanguageMode.NONE
                else -> LanguageMode.AUTO
            },
            sizeLabel = size,
            estimatedSizeBytes = parseSizeBytes(size),
            isRecommended = isRecommended,
            supportedModes = modes.mapNotNullTo(mutableSetOf()) {
                when (it) {
                    "streaming" -> AsrMode.STREAMING
                    "live" -> AsrMode.STREAMING
                    "batch" -> AsrMode.BATCH
                    else -> null
                }
            },
            config = LocalSherpaConfig(
                modelPath = "",
                numThreads = 2,
                modelType = modelType,
            ),
            fallbackDescription = description,
        )
}

internal fun parseSizeBytes(value: String): Long {
    val match = Regex("""~?\s*([0-9]+(?:\.[0-9]+)?)\s*(KB|MB|GB)""", RegexOption.IGNORE_CASE)
        .find(value) ?: return 0
    val amount = match.groupValues[1].toDoubleOrNull() ?: return 0
    val multiplier = when (match.groupValues[2].uppercase()) {
        "KB" -> 1_024.0
        "MB" -> 1_024.0 * 1_024.0
        "GB" -> 1_024.0 * 1_024.0 * 1_024.0
        else -> return 0
    }
    return (amount * multiplier).toLong()
}

private fun FfiLanguageMode.toApplication(): LanguageMode = when (this) {
    FfiLanguageMode.SELECTABLE -> LanguageMode.SELECTABLE
    FfiLanguageMode.AUTO -> LanguageMode.AUTO
    FfiLanguageMode.FIXED -> LanguageMode.FIXED
    FfiLanguageMode.NONE -> LanguageMode.NONE
}

private fun FfiModelRatings.toApplication(): LocalAsrModelRatings = LocalAsrModelRatings(
    accuracy = accuracy?.toInt(),
    speed = speed?.toInt(),
)

private fun FfiModelLabel.toApplication(): LocalAsrModelLabel = when (this) {
    FfiModelLabel.ACCURATE -> LocalAsrModelLabel.ACCURATE
    FfiModelLabel.LITE -> LocalAsrModelLabel.LITE
}

private fun FfiModelRules.toApplication(): LocalAsrModelRules = LocalAsrModelRules(
    requiresVad = requiresVad,
    requiresPunctuation = requiresPunctuation,
    timestampSupportHint = timestampSupportHint?.let {
        when (it) {
            FfiTimestampSupportHint.TOKEN -> LocalAsrTimestampHint.TOKEN
            FfiTimestampSupportHint.SEGMENT -> LocalAsrTimestampHint.SEGMENT
            FfiTimestampSupportHint.UNKNOWN -> LocalAsrTimestampHint.UNKNOWN
        }
    },
)
