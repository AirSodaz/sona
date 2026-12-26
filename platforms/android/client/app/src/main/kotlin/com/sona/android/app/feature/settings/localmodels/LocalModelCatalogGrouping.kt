package com.sona.android.app.feature.settings.localmodels

import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrModelLabel
import com.sona.android.application.recording.LocalAsrModelRatings
import java.util.Locale

internal const val DEFAULT_COLLAPSED_VARIANT_LIMIT = 3

internal data class LocalModelFamilyGroup(
    val key: String,
    val familyName: String,
    val models: List<LocalAsrCatalogModel>,
    val installedSiblingCount: Int = 0,
) {
    val leadModel: LocalAsrCatalogModel
        get() = models.first()

    val isMultiVariant: Boolean
        get() = models.size > 1

    val isRecommended: Boolean
        get() = models.any { it.isRecommended }

    val supportedModes: Set<AsrMode>
        get() = models.flatMapTo(linkedSetOf()) { it.supportedModes }

    val languages: List<String>
        get() = models.flatMapTo(linkedSetOf()) { it.languages }.toList()

    val labels: Set<LocalAsrModelLabel>
        get() = models.flatMapTo(linkedSetOf()) { it.labels }

    val ratings: LocalAsrModelRatings?
        get() = leadModel.ratings ?: models.firstNotNullOfOrNull { it.ratings }

    val hasDistinctVariantLanguages: Boolean
        get() = models.map { it.languages.toSet() }.distinct().size > 1

    val hasDistinctVariantModes: Boolean
        get() = models.map { it.supportedModes }.distinct().size > 1

    val hasDistinctVariantRatings: Boolean
        get() = models.map { it.ratings }.distinct().size > 1

    val canCollapse: Boolean
        get() = models.size > DEFAULT_COLLAPSED_VARIANT_LIMIT

    fun visibleModels(
        expanded: Boolean,
        pinnedIds: Set<String> = emptySet(),
    ): List<LocalAsrCatalogModel> {
        if (!canCollapse || expanded) return models
        val head = models.take(DEFAULT_COLLAPSED_VARIANT_LIMIT)
        if (pinnedIds.isEmpty()) return head
        val headIds = head.mapTo(hashSetOf()) { it.id }
        val pinnedTail = models.filter { it.id !in headIds && it.id in pinnedIds }
        return if (pinnedTail.isEmpty()) head else head + pinnedTail
    }
}

internal fun groupLocalCatalogModels(
    availableModels: List<LocalAsrCatalogModel>,
    installedModels: List<LocalAsrModel> = emptyList(),
    catalogById: Map<String, LocalAsrCatalogModel> = emptyMap(),
): List<LocalModelFamilyGroup> {
    if (availableModels.isEmpty()) return emptyList()

    val installedCountByGroup = mutableMapOf<String, Int>()
    for (installed in installedModels) {
        val groupKey = catalogById[installed.id]?.groupId?.takeIf { it.isNotBlank() } ?: continue
        installedCountByGroup[groupKey] = (installedCountByGroup[groupKey] ?: 0) + 1
    }

    val grouped = linkedMapOf<String, MutableList<LocalAsrCatalogModel>>()
    for (model in availableModels) {
        val key = model.groupId?.takeIf { it.isNotBlank() } ?: model.id
        grouped.getOrPut(key) { mutableListOf() }.add(model)
    }

    return grouped.map { (key, models) ->
        val sortedModels = models.sortedByDescending { it.isRecommended }
        val first = sortedModels.first()
        val familyName = resolveFamilyDisplayName(first, sortedModels)
        LocalModelFamilyGroup(
            key = key,
            familyName = familyName,
            models = sortedModels,
            installedSiblingCount = installedCountByGroup[key] ?: 0,
        )
    }.sortedByDescending { it.isRecommended }
}

internal fun formatVariantRowLabel(
    model: LocalAsrCatalogModel,
    familyName: String,
): String {
    val cleanedVersion = model.versionLabel
        ?.let(::cleanMobileVariantLabel)
        ?.takeIf { it.isNotBlank() }
    if (cleanedVersion != null) return cleanedVersion

    val trimmed = model.displayName.trim()
    val strippedPrefix = if (
        familyName.isNotBlank() &&
        trimmed.startsWith(familyName, ignoreCase = true)
    ) {
        trimmed.drop(familyName.length).trim().trimStart('-', '·', ' ')
    } else {
        trimmed
    }
    return strippedPrefix.ifBlank { trimmed }
}

private fun resolveFamilyDisplayName(
    lead: LocalAsrCatalogModel,
    models: List<LocalAsrCatalogModel>,
): String {
    lead.familyName?.takeIf { it.isNotBlank() }?.let { return it }
    if (models.size == 1) return lead.displayName
    val groupId = lead.groupId?.takeIf { it.isNotBlank() } ?: return lead.displayName
    return groupId
        .split('-', '_')
        .filter { it.isNotBlank() }
        .joinToString(" ") { part ->
            part.replaceFirstChar { ch ->
                if (ch.isLowerCase()) ch.titlecase(Locale.ROOT) else ch.toString()
            }
        }
}

private fun cleanMobileVariantLabel(raw: String): String = raw
    .replace(Regex("""\b(int8|quantized)\b""", RegexOption.IGNORE_CASE), "")
    .replace(Regex("""\s{2,}"""), " ")
    .trim()
