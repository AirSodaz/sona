package com.sona.android.adapters.uniffi.vocabulary

import com.sona.android.adapters.uniffi.config.DeviceConfigDto
import com.sona.android.adapters.uniffi.config.PortableConfigDto
import com.sona.android.adapters.uniffi.config.UniffiAppConfigStore
import com.sona.android.adapters.uniffi.config.UniffiUnifiedConfigRepository
import com.sona.android.adapters.uniffi.recording.toApplication
import com.sona.android.adapters.uniffi.recording.toFfi
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.vocabulary.DEFAULT_POLISH_PRESET_ID
import com.sona.android.application.vocabulary.DEFAULT_SUMMARY_TEMPLATE_ID
import com.sona.android.application.vocabulary.DEFAULT_TRANSLATION_LANGUAGE
import com.sona.android.application.vocabulary.DictionaryScopeTarget
import com.sona.android.application.vocabulary.DictionaryTermInput
import com.sona.android.application.vocabulary.DictionaryTermTarget
import com.sona.android.application.vocabulary.HotwordRule
import com.sona.android.application.vocabulary.HotwordRuleSet
import com.sona.android.application.vocabulary.KnownProjectRef
import com.sona.android.application.vocabulary.PolishCustomPreset
import com.sona.android.application.vocabulary.PolishKeywordSet
import com.sona.android.application.vocabulary.ResolvedVocabularyTerms
import com.sona.android.application.vocabulary.SummaryCustomTemplate
import com.sona.android.application.vocabulary.TextReplacementRule
import com.sona.android.application.vocabulary.TextReplacementSet
import com.sona.android.application.vocabulary.VocabularyConfigPort
import com.sona.android.application.vocabulary.VocabularySettingsSnapshot
import com.sona.android.application.vocabulary.YamlDictionaryCodec
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.put
import uniffi.sona_uniffi_bind.FfiTranscriptSegment
import uniffi.sona_uniffi_bind.applyTextReplacementsToSegmentsV1
import uniffi.sona_uniffi_bind.applyTextReplacementsV1

internal interface UniffiVocabularyBindings {
    fun applyTextReplacements(text: String, ruleSetsJson: String): String
    fun applyTextReplacementsToSegments(
        segments: List<FfiTranscriptSegment>,
        ruleSetsJson: String,
    ): List<FfiTranscriptSegment>
}

internal object GeneratedUniffiVocabularyBindings : UniffiVocabularyBindings {
    override fun applyTextReplacements(text: String, ruleSetsJson: String): String =
        applyTextReplacementsV1(text, ruleSetsJson)

    override fun applyTextReplacementsToSegments(
        segments: List<FfiTranscriptSegment>,
        ruleSetsJson: String,
    ): List<FfiTranscriptSegment> = applyTextReplacementsToSegmentsV1(segments, ruleSetsJson)
}

class UniffiVocabularyConfigAdapter internal constructor(
    private val appConfigStore: UniffiAppConfigStore,
    private val unifiedConfig: UniffiUnifiedConfigRepository?,
    private val bindings: UniffiVocabularyBindings,
) : VocabularyConfigPort {

    internal constructor(
        appConfigStore: UniffiAppConfigStore,
        bindings: UniffiVocabularyBindings,
    ) : this(
        appConfigStore = appConfigStore,
        unifiedConfig = null,
        bindings = bindings,
    )

    constructor(appConfigStore: UniffiAppConfigStore) : this(
        appConfigStore = appConfigStore,
        unifiedConfig = null,
        bindings = GeneratedUniffiVocabularyBindings,
    )

    constructor(
        appConfigStore: UniffiAppConfigStore,
        unifiedConfig: UniffiUnifiedConfigRepository,
    ) : this(
        appConfigStore = appConfigStore,
        unifiedConfig = unifiedConfig,
        bindings = GeneratedUniffiVocabularyBindings,
    )

    override val settings: Flow<VocabularySettingsSnapshot> =
        if (unifiedConfig != null) {
            combine(
                appConfigStore.configFlow,
                unifiedConfig.portableFlow,
                unifiedConfig.deviceFlow,
            ) { root, portable, device ->
                mergeLayeredVocabularySettings(parseVocabularySettings(root), portable, device)
            }
        } else {
            appConfigStore.configFlow.map(::parseVocabularySettings)
        }

    suspend fun refreshFromStore() {
        appConfigStore.reload()
        unifiedConfig?.reload()
    }

    suspend fun reconcileAfterSync() {
        appConfigStore.updateLocalOnly { root ->
            if ("hotwordSets" !in root && "textReplacementSets" !in root) {
                return@updateLocalOnly root
            }
            val hotwordSets = parseHotwordSets(root["hotwordSets"] as? JsonArray)
            val replacementSets = parseReplacementSets(root["textReplacementSets"] as? JsonArray)
            val rawContent = root["dictionaryContent"].asStringOrEmpty()
            val unifiedHotwords = hotwordSets.firstOrNull { it.id == UNIFIED_HOTWORDS_ID }
            val unifiedReplacements = replacementSets.firstOrNull { it.id == UNIFIED_REPLACEMENTS_ID }
            if (unifiedHotwords == null && unifiedReplacements == null) {
                return@updateLocalOnly root
            }
            val parsed = YamlDictionaryCodec.parse(rawContent)
            val currentGlobalWords = parsed.globalTerms
                .filter { !it.isReplacement && it.text.isNotBlank() }
                .map { it.text.trim() }
            val currentGlobalReplacements = parsed.globalTerms.mapNotNull { term ->
                val from = term.from?.trim().orEmpty()
                val to = term.to?.trim().orEmpty()
                if (term.isReplacement && from.isNotEmpty() && to.isNotEmpty()) from to to else null
            }
            val targetHotwordSets = if (unifiedHotwords != null) {
                listOfNotNull(unifiedHotwords.takeIf { it.enabled })
            } else {
                YamlDictionaryCodec.toHotwordSets(parsed)
            }
            val targetReplacementSets = if (unifiedReplacements != null) {
                listOfNotNull(unifiedReplacements.takeIf { it.enabled })
            } else {
                YamlDictionaryCodec.toTextReplacementSets(parsed)
            }
            val syncedWords = targetHotwordSets
                .flatMap { it.rules }
                .mapNotNull { it.text.trim().takeIf(String::isNotEmpty) }
            val syncedReplacements = targetReplacementSets
                .flatMap { it.rules }
                .mapNotNull { rule ->
                    val from = rule.from.trim()
                    val to = rule.to.trim()
                    if (from.isNotEmpty() && to.isNotEmpty()) from to to else null
                }
            if (currentGlobalWords == syncedWords && currentGlobalReplacements == syncedReplacements) {
                return@updateLocalOnly root
            }
            val nextContent = YamlDictionaryCodec.syncGlobalTerms(
                existingContent = rawContent,
                hotwordSets = targetHotwordSets,
                textReplacementSets = targetReplacementSets,
            )
            buildJsonObject {
                root.forEach { (key, value) ->
                    if (key != "dictionaryContent") put(key, value)
                }
                put("dictionaryContent", nextContent)
            }
        }
    }

    override suspend fun currentSettings(): VocabularySettingsSnapshot {
        val base = parseVocabularySettings(appConfigStore.current())
        val repo = unifiedConfig ?: return base
        return mergeLayeredVocabularySettings(
            base = base,
            portable = repo.currentPortable(),
            device = repo.currentDevice(),
        )
    }

    override suspend fun updateDictionaryContent(
        content: String,
        knownProjects: List<KnownProjectRef>,
    ) {
        updateDictionaryWithTransform(knownProjects) { content }
    }

    override suspend fun addDictionaryTerm(
        input: DictionaryTermInput,
        scope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef>,
    ) {
        updateDictionaryWithTransform(knownProjects) { currentContent ->
            YamlDictionaryCodec.addTerm(
                content = currentContent,
                input = input,
                scope = scope,
                knownProjects = knownProjects,
            )
        }
    }

    override suspend fun updateDictionaryTerm(
        oldTarget: DictionaryTermTarget,
        newInput: DictionaryTermInput,
        scope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef>,
    ) {
        updateDictionaryWithTransform(knownProjects) { currentContent ->
            YamlDictionaryCodec.updateTerm(
                content = currentContent,
                oldTarget = oldTarget,
                newInput = newInput,
                scope = scope,
                knownProjects = knownProjects,
            )
        }
    }

    override suspend fun moveDictionaryTerm(
        oldTarget: DictionaryTermTarget,
        oldScope: DictionaryScopeTarget,
        newInput: DictionaryTermInput,
        newScope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef>,
    ) {
        updateDictionaryWithTransform(knownProjects) { currentContent ->
            if (oldScope == newScope) {
                YamlDictionaryCodec.updateTerm(
                    content = currentContent,
                    oldTarget = oldTarget,
                    newInput = newInput,
                    scope = newScope,
                    knownProjects = knownProjects,
                )
            } else {
                val removed = YamlDictionaryCodec.removeTerm(
                    content = currentContent,
                    target = oldTarget,
                    scope = oldScope,
                    knownProjects = knownProjects,
                )
                YamlDictionaryCodec.addTerm(
                    content = removed,
                    input = newInput,
                    scope = newScope,
                    knownProjects = knownProjects,
                )
            }
        }
    }

    override suspend fun removeDictionaryTerm(
        target: DictionaryTermTarget,
        scope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef>,
    ) {
        updateDictionaryWithTransform(knownProjects) { currentContent ->
            YamlDictionaryCodec.removeTerm(
                content = currentContent,
                target = target,
                scope = scope,
                knownProjects = knownProjects,
            )
        }
    }

    override suspend fun savePolishPresetId(presetId: String) {
        val normalized = presetId.trim().ifEmpty { DEFAULT_POLISH_PRESET_ID }
        if (unifiedConfig != null) {
            unifiedConfig.patchPortable(
                buildJsonObject {
                    put("textProcessing", buildJsonObject { put("polishPresetId", normalized) })
                },
            )
            return
        }
        updateRootKeys("polishPresetId" to JsonPrimitiveString(normalized))
    }

    override suspend fun upsertPolishCustomPreset(preset: PolishCustomPreset) {
        val trimmedId = preset.id.trim().ifEmpty { "custom-${System.currentTimeMillis()}" }
        val normalized = preset.copy(
            id = trimmedId,
            name = preset.name.trim(),
            context = preset.context.trim(),
        )
        mutateWithSnapshot { snapshot ->
            val next = snapshot.polishCustomPresets.filterNot { it.id == trimmedId } + normalized
            listOf("polishCustomPresets" to serializePolishPresets(next))
        }
    }

    override suspend fun deletePolishCustomPreset(id: String) {
        mutateWithSnapshot { snapshot ->
            val next = snapshot.polishCustomPresets.filterNot { it.id == id }
            val nextPresetId = if (snapshot.polishPresetId == id) {
                DEFAULT_POLISH_PRESET_ID
            } else {
                snapshot.polishPresetId
            }
            listOf(
                "polishCustomPresets" to serializePolishPresets(next),
                "polishPresetId" to JsonPrimitiveString(nextPresetId),
            )
        }
    }

    override suspend fun upsertPolishKeywordSet(keywordSet: PolishKeywordSet) {
        val trimmedId = keywordSet.id.trim().ifEmpty { "kw-${System.currentTimeMillis()}" }
        val normalized = keywordSet.copy(
            id = trimmedId,
            name = keywordSet.name.trim(),
            keywords = keywordSet.keywords.trim(),
        )
        mutateWithSnapshot { snapshot ->
            val next = snapshot.polishKeywordSets.filterNot { it.id == trimmedId } + normalized
            listOf("polishKeywordSets" to serializePolishKeywordSets(next))
        }
    }

    override suspend fun deletePolishKeywordSet(id: String) {
        mutateWithSnapshot { snapshot ->
            val next = snapshot.polishKeywordSets.filterNot { it.id == id }
            listOf("polishKeywordSets" to serializePolishKeywordSets(next))
        }
    }

    override suspend fun saveTranslationLanguage(languageCode: String) {
        val normalized = languageCode.trim().ifEmpty { DEFAULT_TRANSLATION_LANGUAGE }
        if (unifiedConfig != null) {
            unifiedConfig.patchDevice(
                buildJsonObject {
                    put("transcription", buildJsonObject { put("translationLanguage", normalized) })
                },
            )
            return
        }
        updateRootKeys("translationLanguage" to JsonPrimitiveString(normalized))
    }

    override suspend fun saveSummaryEnabled(enabled: Boolean) {
        if (unifiedConfig != null) {
            unifiedConfig.patchPortable(
                buildJsonObject {
                    put("textProcessing", buildJsonObject { put("summaryEnabled", enabled) })
                },
            )
            return
        }
        appConfigStore.update { root ->
            buildJsonObject {
                root.forEach { (key, value) ->
                    if (key != "summaryEnabled") put(key, value)
                }
                put("summaryEnabled", enabled)
            }
        }
    }

    override suspend fun saveSummaryTemplateId(templateId: String) {
        val normalized = templateId.trim().ifEmpty { DEFAULT_SUMMARY_TEMPLATE_ID }
        if (unifiedConfig != null) {
            unifiedConfig.patchPortable(
                buildJsonObject {
                    put("textProcessing", buildJsonObject { put("summaryTemplateId", normalized) })
                },
            )
            return
        }
        updateRootKeys("summaryTemplateId" to JsonPrimitiveString(normalized))
    }

    override suspend fun upsertSummaryCustomTemplate(template: SummaryCustomTemplate) {
        val trimmedId = template.id.trim().ifEmpty { "tpl-${System.currentTimeMillis()}" }
        val normalized = template.copy(
            id = trimmedId,
            name = template.name.trim(),
            instructions = template.instructions.trim(),
        )
        mutateWithSnapshot { snapshot ->
            val next = snapshot.summaryCustomTemplates.filterNot { it.id == trimmedId } + normalized
            listOf("summaryCustomTemplates" to serializeSummaryTemplates(next))
        }
    }

    override suspend fun deleteSummaryCustomTemplate(id: String) {
        mutateWithSnapshot { snapshot ->
            val next = snapshot.summaryCustomTemplates.filterNot { it.id == id }
            val nextTemplateId = if (snapshot.summaryTemplateId == id) {
                DEFAULT_SUMMARY_TEMPLATE_ID
            } else {
                snapshot.summaryTemplateId
            }
            listOf(
                "summaryCustomTemplates" to serializeSummaryTemplates(next),
                "summaryTemplateId" to JsonPrimitiveString(nextTemplateId),
            )
        }
    }

    override suspend fun resolveTermsForProject(
        projectId: String?,
        projectName: String?,
    ): ResolvedVocabularyTerms {
        val snapshot = currentSettings()
        val extraSets = snapshot.textReplacementSets.filter {
            it.enabled && it.id != UNIFIED_REPLACEMENTS_ID && it.rules.isNotEmpty()
        }
        if (snapshot.dictionaryContent.isNotBlank()) {
            val parsed = YamlDictionaryCodec.parse(snapshot.dictionaryContent)
            val yamlResolved = YamlDictionaryCodec.getTermsForProject(parsed, projectId, projectName)
            val extraHotwords = snapshot.hotwordSets
                .filter { it.enabled && it.id != UNIFIED_HOTWORDS_ID }
                .flatMap { set -> set.rules.mapNotNull { it.text.trim().takeIf(String::isNotEmpty) } }
            val mergedHotwords = (yamlResolved.hotwords + extraHotwords).distinct()
            return ResolvedVocabularyTerms(
                hotwords = mergedHotwords,
                hotwordsText = mergedHotwords.joinToString("\n").takeIf { it.isNotBlank() },
                replacementRuleSets = yamlResolved.replacementRuleSets + extraSets,
            )
        }
        val hotwords = snapshot.hotwordSets
            .filter { it.enabled }
            .flatMap { set -> set.rules.mapNotNull { it.text.trim().takeIf(String::isNotEmpty) } }
            .distinct()
        val replacements = snapshot.textReplacementSets.filter { it.enabled && it.rules.isNotEmpty() }
        return ResolvedVocabularyTerms(
            hotwords = hotwords,
            hotwordsText = hotwords.joinToString("\n").takeIf { it.isNotBlank() },
            replacementRuleSets = replacements,
        )
    }

    override suspend fun testTextReplacements(
        text: String,
        projectId: String?,
        projectName: String?,
    ): String = withContext(Dispatchers.IO) {
        val resolved = resolveTermsForProject(projectId, projectName)
        if (resolved.replacementRuleSets.isEmpty() || text.isEmpty()) {
            return@withContext text
        }
        val ruleSetsJson = serializeReplacementSets(resolved.replacementRuleSets).toString()
        bindings.applyTextReplacements(text, ruleSetsJson)
    }

    override suspend fun applyTextReplacementsToSegments(
        segments: List<TranscriptSegment>,
        projectId: String?,
        projectName: String?,
    ): List<TranscriptSegment> = withContext(Dispatchers.IO) {
        if (segments.isEmpty()) return@withContext segments
        val resolved = resolveTermsForProject(projectId, projectName)
        if (resolved.replacementRuleSets.isEmpty()) {
            return@withContext segments
        }
        val ruleSetsJson = serializeReplacementSets(resolved.replacementRuleSets).toString()
        bindings.applyTextReplacementsToSegments(segments.map { it.toFfi() }, ruleSetsJson)
            .map { it.toApplication() }
    }

    private suspend fun updateDictionaryWithTransform(
        knownProjects: List<KnownProjectRef>,
        transform: (String) -> String,
    ) {
        mutateWithSnapshot { snapshot ->
            val updatedContent = transform(snapshot.dictionaryContent)
            val parsed = YamlDictionaryCodec.parse(updatedContent, knownProjects)
            val syncedHotwords = YamlDictionaryCodec.toHotwordSets(parsed) +
                snapshot.hotwordSets.filterNot { it.id == UNIFIED_HOTWORDS_ID }
            val syncedReplacements = YamlDictionaryCodec.toTextReplacementSets(parsed) +
                snapshot.textReplacementSets.filterNot { it.id == UNIFIED_REPLACEMENTS_ID }
            listOf(
                "dictionaryContent" to JsonPrimitiveString(updatedContent),
                "hotwordSets" to serializeHotwordSets(syncedHotwords),
                "textReplacementSets" to serializeReplacementSets(syncedReplacements),
            )
        }
    }

    private suspend fun mutateWithSnapshot(
        transform: (VocabularySettingsSnapshot) -> List<Pair<String, kotlinx.serialization.json.JsonElement>>,
    ) {
        appConfigStore.update { root ->
            val snapshot = parseVocabularySettings(root)
            val updates = transform(snapshot)
            val keys = updates.map { it.first }.toSet()
            buildJsonObject {
                root.forEach { (key, value) ->
                    if (key !in keys) put(key, value)
                }
                updates.forEach { (key, value) ->
                    put(key, value)
                }
            }
        }
        unifiedConfig?.reload()
    }

    private fun mergeLayeredVocabularySettings(
        base: VocabularySettingsSnapshot,
        portable: PortableConfigDto,
        device: DeviceConfigDto,
    ): VocabularySettingsSnapshot {
        val layeredContent = portable.dictionaryContent.ifBlank { base.dictionaryContent }
        return base.copy(
            dictionaryContent = layeredContent,
            polishPresetId = portable.textProcessing.polishPresetId.trim().ifEmpty { base.polishPresetId },
            polishKeywords = portable.textProcessing.polishKeywords,
            translationLanguage = device.transcription.translationLanguage.trim()
                .ifEmpty { base.translationLanguage },
            summaryEnabled = portable.textProcessing.summaryEnabled,
            summaryTemplateId = portable.textProcessing.summaryTemplateId.trim()
                .ifEmpty { base.summaryTemplateId },
        )
    }

    private suspend fun updateRootKeys(vararg pairs: Pair<String, kotlinx.serialization.json.JsonElement>) {
        val keys = pairs.map { it.first }.toSet()
        appConfigStore.update { root ->
            buildJsonObject {
                root.forEach { (key, value) ->
                    if (key !in keys) put(key, value)
                }
                pairs.forEach { (key, value) ->
                    put(key, value)
                }
            }
        }
    }

    private fun JsonPrimitiveString(value: String) = kotlinx.serialization.json.JsonPrimitive(value)

    private fun parseVocabularySettings(root: JsonObject): VocabularySettingsSnapshot {
        val hotwordSets = parseHotwordSets(root["hotwordSets"] as? JsonArray)
        val replacementSets = parseReplacementSets(root["textReplacementSets"] as? JsonArray)
        val rawContent = root["dictionaryContent"].asStringOrEmpty()
        val unifiedHotwords = hotwordSets.filter { it.id == UNIFIED_HOTWORDS_ID && it.enabled && it.rules.isNotEmpty() }
        val unifiedReplacements = replacementSets.filter { it.id == UNIFIED_REPLACEMENTS_ID && it.enabled && it.rules.isNotEmpty() }
        val effectiveContent = if (rawContent.isBlank() &&
            (unifiedHotwords.isNotEmpty() || unifiedReplacements.isNotEmpty())
        ) {
            YamlDictionaryCodec.serialize(unifiedHotwords, unifiedReplacements)
        } else {
            rawContent
        }
        return VocabularySettingsSnapshot(
            dictionaryContent = effectiveContent,
            hotwordSets = hotwordSets,
            textReplacementSets = replacementSets,
            polishPresetId = extractLegacyId(root["polishPresetId"]) ?: DEFAULT_POLISH_PRESET_ID,
            polishCustomPresets = parsePolishPresets(root["polishCustomPresets"] as? JsonArray),
            polishKeywords = root["polishKeywords"].asStringOrEmpty(),
            polishKeywordSets = parsePolishKeywordSets(root["polishKeywordSets"] as? JsonArray),
            translationLanguage = root["translationLanguage"].asStringOrNull()
                ?.trim()?.takeIf { it.isNotEmpty() } ?: DEFAULT_TRANSLATION_LANGUAGE,
            summaryEnabled = root["summaryEnabled"].asBooleanOrNull() ?: true,
            summaryTemplateId = extractLegacyId(root["summaryTemplateId"]) ?: DEFAULT_SUMMARY_TEMPLATE_ID,
            summaryCustomTemplates = parseSummaryTemplates(root["summaryCustomTemplates"] as? JsonArray),
        )
    }

    private fun parseHotwordSets(array: JsonArray?): List<HotwordRuleSet> =
        array.orEmpty().mapNotNull { element ->
            val obj = element as? JsonObject ?: return@mapNotNull null
            val id = obj["id"].asStringOrNull()?.trim()?.ifEmpty { null } ?: return@mapNotNull null
            val name = obj["name"].asStringOrNull() ?: id
            val enabled = obj["enabled"].asBooleanOrNull() ?: true
            val rules = (obj["rules"] as? JsonArray).orEmpty().mapIndexedNotNull { idx, item ->
                val ruleObj = item as? JsonObject ?: return@mapIndexedNotNull null
                val text = ruleObj["text"].asStringOrNull()?.trim()?.takeIf(String::isNotEmpty)
                    ?: return@mapIndexedNotNull null
                val ruleId = ruleObj["id"].asStringOrNull() ?: "hw_$idx"
                HotwordRule(id = ruleId, text = text)
            }
            HotwordRuleSet(id = id, name = name, enabled = enabled, rules = rules)
        }

    private fun parseReplacementSets(array: JsonArray?): List<TextReplacementSet> =
        array.orEmpty().mapNotNull { element ->
            val obj = element as? JsonObject ?: return@mapNotNull null
            val id = obj["id"].asStringOrNull()?.trim()?.ifEmpty { null } ?: return@mapNotNull null
            val name = obj["name"].asStringOrNull() ?: id
            val enabled = obj["enabled"].asBooleanOrNull() ?: true
            val ignoreCase = obj["ignoreCase"].asBooleanOrNull() ?: false
            val rules = (obj["rules"] as? JsonArray).orEmpty().mapIndexedNotNull { idx, item ->
                val ruleObj = item as? JsonObject ?: return@mapIndexedNotNull null
                val from = ruleObj["from"].asStringOrNull()?.trim()?.takeIf(String::isNotEmpty)
                    ?: return@mapIndexedNotNull null
                val to = ruleObj["to"].asStringOrEmpty().trim()
                val ruleId = ruleObj["id"].asStringOrNull() ?: "rep_$idx"
                TextReplacementRule(id = ruleId, from = from, to = to)
            }
            TextReplacementSet(id = id, name = name, enabled = enabled, ignoreCase = ignoreCase, rules = rules)
        }

    private fun parsePolishPresets(array: JsonArray?): List<PolishCustomPreset> =
        array.orEmpty().mapNotNull { element ->
            val obj = element as? JsonObject ?: return@mapNotNull null
            val id = obj["id"].asStringOrNull()?.trim()?.takeIf(String::isNotEmpty) ?: return@mapNotNull null
            val context = obj["context"].asStringOrEmpty().trim()
            val name = obj["name"].asStringOrNull()?.trim()?.ifEmpty { null } ?: id
            PolishCustomPreset(id = id, name = name, context = context)
        }

    private fun parsePolishKeywordSets(array: JsonArray?): List<PolishKeywordSet> =
        array.orEmpty().mapNotNull { element ->
            val obj = element as? JsonObject ?: return@mapNotNull null
            val id = obj["id"].asStringOrNull()?.trim()?.takeIf(String::isNotEmpty) ?: return@mapNotNull null
            val name = obj["name"].asStringOrNull()?.trim()?.ifEmpty { null } ?: id
            val enabled = obj["enabled"].asBooleanOrNull() ?: true
            val keywords = obj["keywords"].asStringOrEmpty().trim()
            PolishKeywordSet(id = id, name = name, keywords = keywords, enabled = enabled)
        }

    private fun parseSummaryTemplates(array: JsonArray?): List<SummaryCustomTemplate> =
        array.orEmpty().mapNotNull { element ->
            val obj = element as? JsonObject ?: return@mapNotNull null
            val id = obj["id"].asStringOrNull()?.trim()?.takeIf(String::isNotEmpty) ?: return@mapNotNull null
            val instructions = obj["instructions"].asStringOrEmpty().trim()
            val name = obj["name"].asStringOrNull()?.trim()?.ifEmpty { null } ?: id
            SummaryCustomTemplate(id = id, name = name, instructions = instructions)
        }

    private fun extractLegacyId(element: JsonElement?): String? {
        element.asStringOrNull()?.trim()?.takeIf(String::isNotEmpty)?.let { return it }
        val obj = element as? JsonObject ?: return null
        val candidate = obj["Builtin"].asStringOrNull() ?: obj["Custom"].asStringOrNull()
        return candidate?.trim()?.takeIf(String::isNotEmpty)
    }

    private fun JsonElement?.asStringOrNull(): String? =
        (this as? JsonPrimitive)?.contentOrNull

    private fun JsonElement?.asStringOrEmpty(): String =
        asStringOrNull().orEmpty()

    private fun JsonElement?.asBooleanOrNull(): Boolean? =
        (this as? JsonPrimitive)?.booleanOrNull

    companion object {
        private const val UNIFIED_HOTWORDS_ID = "unified-hotwords"
        private const val UNIFIED_REPLACEMENTS_ID = "unified-replacements"

        internal fun serializeHotwordSets(sets: List<HotwordRuleSet>): JsonArray = buildJsonArray {
            sets.forEach { set ->
                add(
                    buildJsonObject {
                        put("id", set.id)
                        put("name", set.name)
                        put("enabled", set.enabled)
                        put(
                            "rules",
                            buildJsonArray {
                                set.rules.forEach { rule ->
                                    add(
                                        buildJsonObject {
                                            if (rule.id.isNotBlank()) put("id", rule.id)
                                            put("text", rule.text)
                                        },
                                    )
                                }
                            },
                        )
                    },
                )
            }
        }

        internal fun serializeReplacementSets(sets: List<TextReplacementSet>): JsonArray = buildJsonArray {
            sets.forEach { set ->
                add(
                    buildJsonObject {
                        put("id", set.id)
                        put("name", set.name)
                        put("enabled", set.enabled)
                        put("ignoreCase", set.ignoreCase)
                        put(
                            "rules",
                            buildJsonArray {
                                set.rules.forEach { rule ->
                                    add(
                                        buildJsonObject {
                                            if (rule.id.isNotBlank()) put("id", rule.id)
                                            put("from", rule.from)
                                            put("to", rule.to)
                                        },
                                    )
                                }
                            },
                        )
                    },
                )
            }
        }

        private fun serializePolishPresets(presets: List<PolishCustomPreset>): JsonArray = buildJsonArray {
            presets.forEach { preset ->
                add(
                    buildJsonObject {
                        put("id", preset.id)
                        put("name", preset.name)
                        put("context", preset.context)
                    },
                )
            }
        }

        private fun serializePolishKeywordSets(sets: List<PolishKeywordSet>): JsonArray = buildJsonArray {
            sets.forEach { set ->
                add(
                    buildJsonObject {
                        put("id", set.id)
                        put("name", set.name)
                        put("enabled", set.enabled)
                        put("keywords", set.keywords)
                    },
                )
            }
        }

        private fun serializeSummaryTemplates(templates: List<SummaryCustomTemplate>): JsonArray = buildJsonArray {
            templates.forEach { template ->
                add(
                    buildJsonObject {
                        put("id", template.id)
                        put("name", template.name)
                        put("instructions", template.instructions)
                    },
                )
            }
        }
    }
}
