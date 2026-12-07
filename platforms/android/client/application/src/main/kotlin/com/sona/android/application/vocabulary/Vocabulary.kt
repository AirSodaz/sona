package com.sona.android.application.vocabulary

import com.sona.android.application.llm.LlmPolishMode
import com.sona.android.application.llm.LlmSummaryTemplate
import com.sona.android.application.recording.TranscriptSegment
import kotlinx.coroutines.flow.Flow

const val VOICE_TYPING_SCOPE_ID = "voice-typing"
const val VOICE_TYPING_SCOPE_NAME = "Voice Typing"
const val DEFAULT_POLISH_PRESET_ID = "clean"
const val DEFAULT_SUMMARY_TEMPLATE_ID = "general"
const val DEFAULT_TRANSLATION_LANGUAGE = "zh"

enum class VocabularyScopeKind {
    GLOBAL,
    VOICE_TYPING,
    PROJECT,
}

sealed interface DictionaryScopeTarget {
    data object Global : DictionaryScopeTarget
    data object VoiceTyping : DictionaryScopeTarget
    data class Project(val id: String, val name: String) : DictionaryScopeTarget
}

data class KnownProjectRef(
    val id: String,
    val name: String,
    val customTerms: List<String> = emptyList(),
)

data class DictionaryTerm(
    val raw: String,
    val text: String = "",
    val from: String? = null,
    val to: String? = null,
    val isReplacement: Boolean = false,
    val line: Int = 0,
)

data class DictionaryProjectSection(
    val projectId: String? = null,
    val projectName: String = "",
    val line: Int = 0,
    val terms: List<DictionaryTerm> = emptyList(),
)

data class ParsedYamlDictionary(
    val globalTerms: List<DictionaryTerm> = emptyList(),
    val projects: List<DictionaryProjectSection> = emptyList(),
)

enum class DictionaryDiagnosticSeverity {
    ERROR,
    WARNING,
    INFO,
}

data class DictionaryDiagnostic(
    val line: Int,
    val message: String,
    val severity: DictionaryDiagnosticSeverity,
)

data class DictionaryTermInput(
    val text: String = "",
    val from: String = "",
    val to: String = "",
    val isReplacement: Boolean = false,
    val weight: Double? = null,
)

data class DictionaryTermTarget(
    val text: String = "",
    val from: String? = null,
    val to: String? = null,
    val isReplacement: Boolean = false,
    val line: Int? = null,
    val raw: String? = null,
)

data class HotwordRule(
    val id: String = "",
    val text: String,
)

data class HotwordRuleSet(
    val id: String,
    val name: String,
    val enabled: Boolean = true,
    val rules: List<HotwordRule> = emptyList(),
)

data class TextReplacementRule(
    val id: String = "",
    val from: String,
    val to: String,
)

data class TextReplacementSet(
    val id: String,
    val name: String,
    val enabled: Boolean = true,
    val ignoreCase: Boolean = false,
    val rules: List<TextReplacementRule> = emptyList(),
)

data class PolishCustomPreset(
    val id: String,
    val name: String,
    val context: String,
)

data class PolishKeywordSet(
    val id: String,
    val name: String,
    val keywords: String,
    val enabled: Boolean = true,
)

data class SummaryCustomTemplate(
    val id: String,
    val name: String,
    val instructions: String,
)

data class BuiltinPolishPreset(
    val id: String,
    val defaultName: String,
    val mode: LlmPolishMode,
    val context: String = "",
)

data class BuiltinSummaryTemplate(
    val id: String,
    val defaultName: String,
    val instructions: String,
)

data class ResolvedPolishPreset(
    val id: String,
    val name: String,
    val context: String,
    val mode: LlmPolishMode,
    val builtIn: Boolean,
)

data class ResolvedSummaryTemplate(
    val id: String,
    val name: String,
    val instructions: String,
    val builtIn: Boolean,
) {
    fun toLlmSummaryTemplate(): LlmSummaryTemplate = LlmSummaryTemplate(
        id = id,
        name = name,
        instructions = instructions,
    )
}

data class TranslationLanguageOption(
    val code: String,
    val englishName: String,
)

val BUILTIN_POLISH_PRESETS: List<BuiltinPolishPreset> = listOf(
    BuiltinPolishPreset(id = "clean", defaultName = "Clean Spoken", mode = LlmPolishMode.CLEAN),
    BuiltinPolishPreset(id = "verbatim", defaultName = "Verbatim", mode = LlmPolishMode.VERBATIM),
    BuiltinPolishPreset(id = "formal", defaultName = "Formal Written", mode = LlmPolishMode.FORMAL),
)

val BUILTIN_SUMMARY_TEMPLATES: List<BuiltinSummaryTemplate> = listOf(
    BuiltinSummaryTemplate(
        id = "general",
        defaultName = "General",
        instructions = "1. A short overview paragraph.\n" +
            "2. A concise list of key points.\n" +
            "3. Follow-up items or next steps only if they are supported by the transcript.",
    ),
    BuiltinSummaryTemplate(
        id = "meeting",
        defaultName = "Meeting",
        instructions = "1. Meeting overview.\n" +
            "2. Decisions made.\n" +
            "3. Action items with owners when the transcript names them.\n" +
            "4. Open questions, blockers, or risks.",
    ),
    BuiltinSummaryTemplate(
        id = "lecture",
        defaultName = "Lecture",
        instructions = "1. Lecture overview.\n" +
            "2. Core concepts or arguments.\n" +
            "3. Important examples, evidence, or explanations.\n" +
            "4. Review points or next steps for study.",
    ),
)

val TRANSLATION_LANGUAGES: List<TranslationLanguageOption> = listOf(
    TranslationLanguageOption("af", "Afrikaans"),
    TranslationLanguageOption("sq", "Albanian"),
    TranslationLanguageOption("am", "Amharic"),
    TranslationLanguageOption("ar", "Arabic"),
    TranslationLanguageOption("hy", "Armenian"),
    TranslationLanguageOption("as", "Assamese"),
    TranslationLanguageOption("ay", "Aymara"),
    TranslationLanguageOption("az", "Azerbaijani"),
    TranslationLanguageOption("bm", "Bambara"),
    TranslationLanguageOption("eu", "Basque"),
    TranslationLanguageOption("be", "Belarusian"),
    TranslationLanguageOption("bn", "Bengali"),
    TranslationLanguageOption("bho", "Bhojpuri"),
    TranslationLanguageOption("bs", "Bosnian"),
    TranslationLanguageOption("bg", "Bulgarian"),
    TranslationLanguageOption("ca", "Catalan"),
    TranslationLanguageOption("ceb", "Cebuano"),
    TranslationLanguageOption("ny", "Chichewa"),
    TranslationLanguageOption("zh", "Chinese (Simplified)"),
    TranslationLanguageOption("zh-TW", "Chinese (Traditional)"),
    TranslationLanguageOption("co", "Corsican"),
    TranslationLanguageOption("hr", "Croatian"),
    TranslationLanguageOption("cs", "Czech"),
    TranslationLanguageOption("da", "Danish"),
    TranslationLanguageOption("dv", "Dhivehi"),
    TranslationLanguageOption("doi", "Dogri"),
    TranslationLanguageOption("nl", "Dutch"),
    TranslationLanguageOption("en", "English"),
    TranslationLanguageOption("eo", "Esperanto"),
    TranslationLanguageOption("et", "Estonian"),
    TranslationLanguageOption("ee", "Ewe"),
    TranslationLanguageOption("tl", "Filipino"),
    TranslationLanguageOption("fi", "Finnish"),
    TranslationLanguageOption("fr", "French"),
    TranslationLanguageOption("fy", "Frisian"),
    TranslationLanguageOption("gl", "Galician"),
    TranslationLanguageOption("ka", "Georgian"),
    TranslationLanguageOption("de", "German"),
    TranslationLanguageOption("el", "Greek"),
    TranslationLanguageOption("gn", "Guarani"),
    TranslationLanguageOption("gu", "Gujarati"),
    TranslationLanguageOption("ht", "Haitian Creole"),
    TranslationLanguageOption("ha", "Hausa"),
    TranslationLanguageOption("haw", "Hawaiian"),
    TranslationLanguageOption("he", "Hebrew"),
    TranslationLanguageOption("hi", "Hindi"),
    TranslationLanguageOption("hmn", "Hmong"),
    TranslationLanguageOption("hu", "Hungarian"),
    TranslationLanguageOption("is", "Icelandic"),
    TranslationLanguageOption("ig", "Igbo"),
    TranslationLanguageOption("ilo", "Ilocano"),
    TranslationLanguageOption("id", "Indonesian"),
    TranslationLanguageOption("ga", "Irish"),
    TranslationLanguageOption("it", "Italian"),
    TranslationLanguageOption("ja", "Japanese"),
    TranslationLanguageOption("jv", "Javanese"),
    TranslationLanguageOption("kn", "Kannada"),
    TranslationLanguageOption("kk", "Kazakh"),
    TranslationLanguageOption("km", "Khmer"),
    TranslationLanguageOption("rw", "Kinyarwanda"),
    TranslationLanguageOption("gom", "Konkani"),
    TranslationLanguageOption("ko", "Korean"),
    TranslationLanguageOption("kri", "Krio"),
    TranslationLanguageOption("ku", "Kurdish (Kurmanji)"),
    TranslationLanguageOption("ckb", "Kurdish (Sorani)"),
    TranslationLanguageOption("ky", "Kyrgyz"),
    TranslationLanguageOption("lo", "Lao"),
    TranslationLanguageOption("la", "Latin"),
    TranslationLanguageOption("lv", "Latvian"),
    TranslationLanguageOption("ln", "Lingala"),
    TranslationLanguageOption("lt", "Lithuanian"),
    TranslationLanguageOption("lg", "Luganda"),
    TranslationLanguageOption("lb", "Luxembourgish"),
    TranslationLanguageOption("mk", "Macedonian"),
    TranslationLanguageOption("mai", "Maithili"),
    TranslationLanguageOption("mg", "Malagasy"),
    TranslationLanguageOption("ms", "Malay"),
    TranslationLanguageOption("ml", "Malayalam"),
    TranslationLanguageOption("mt", "Maltese"),
    TranslationLanguageOption("mi", "Maori"),
    TranslationLanguageOption("mr", "Marathi"),
    TranslationLanguageOption("mni-Mtei", "Meiteilon (Manipuri)"),
    TranslationLanguageOption("lus", "Mizo"),
    TranslationLanguageOption("mn", "Mongolian"),
    TranslationLanguageOption("my", "Myanmar (Burmese)"),
    TranslationLanguageOption("ne", "Nepali"),
    TranslationLanguageOption("no", "Norwegian"),
    TranslationLanguageOption("or", "Odia (Oriya)"),
    TranslationLanguageOption("om", "Oromo"),
    TranslationLanguageOption("ps", "Pashto"),
    TranslationLanguageOption("fa", "Persian"),
    TranslationLanguageOption("pl", "Polish"),
    TranslationLanguageOption("pt", "Portuguese"),
    TranslationLanguageOption("pa", "Punjabi"),
    TranslationLanguageOption("qu", "Quechua"),
    TranslationLanguageOption("ro", "Romanian"),
    TranslationLanguageOption("ru", "Russian"),
    TranslationLanguageOption("sm", "Samoan"),
    TranslationLanguageOption("sa", "Sanskrit"),
    TranslationLanguageOption("gd", "Scots Gaelic"),
    TranslationLanguageOption("nso", "Sepedi"),
    TranslationLanguageOption("sr", "Serbian"),
    TranslationLanguageOption("st", "Sesotho"),
    TranslationLanguageOption("sn", "Shona"),
    TranslationLanguageOption("sd", "Sindhi"),
    TranslationLanguageOption("si", "Sinhala"),
    TranslationLanguageOption("sk", "Slovak"),
    TranslationLanguageOption("sl", "Slovenian"),
    TranslationLanguageOption("so", "Somali"),
    TranslationLanguageOption("es", "Spanish"),
    TranslationLanguageOption("su", "Sundanese"),
    TranslationLanguageOption("sw", "Swahili"),
    TranslationLanguageOption("sv", "Swedish"),
    TranslationLanguageOption("tg", "Tajik"),
    TranslationLanguageOption("ta", "Tamil"),
    TranslationLanguageOption("tt", "Tatar"),
    TranslationLanguageOption("te", "Telugu"),
    TranslationLanguageOption("th", "Thai"),
    TranslationLanguageOption("ti", "Tigrinya"),
    TranslationLanguageOption("ts", "Tsonga"),
    TranslationLanguageOption("tr", "Turkish"),
    TranslationLanguageOption("tk", "Turkmen"),
    TranslationLanguageOption("ak", "Twi (Akan)"),
    TranslationLanguageOption("uk", "Ukrainian"),
    TranslationLanguageOption("ur", "Urdu"),
    TranslationLanguageOption("ug", "Uyghur"),
    TranslationLanguageOption("uz", "Uzbek"),
    TranslationLanguageOption("vi", "Vietnamese"),
    TranslationLanguageOption("cy", "Welsh"),
    TranslationLanguageOption("xh", "Xhosa"),
    TranslationLanguageOption("yi", "Yiddish"),
    TranslationLanguageOption("yo", "Yoruba"),
    TranslationLanguageOption("zu", "Zulu"),
)

fun findTranslationLanguage(code: String?): TranslationLanguageOption? {
    val trimmed = code?.trim().orEmpty()
    if (trimmed.isEmpty()) return null
    return TRANSLATION_LANGUAGES.firstOrNull { it.code.equals(trimmed, ignoreCase = true) }
}

data class VocabularySettingsSnapshot(
    val dictionaryContent: String = "",
    val hotwordSets: List<HotwordRuleSet> = emptyList(),
    val textReplacementSets: List<TextReplacementSet> = emptyList(),
    val polishPresetId: String = DEFAULT_POLISH_PRESET_ID,
    val polishCustomPresets: List<PolishCustomPreset> = emptyList(),
    val polishKeywords: String = "",
    val polishKeywordSets: List<PolishKeywordSet> = emptyList(),
    val translationLanguage: String = DEFAULT_TRANSLATION_LANGUAGE,
    val summaryEnabled: Boolean = true,
    val summaryTemplateId: String = DEFAULT_SUMMARY_TEMPLATE_ID,
    val summaryCustomTemplates: List<SummaryCustomTemplate> = emptyList(),
) {
    fun resolvePolishPreset(presetId: String? = polishPresetId): ResolvedPolishPreset {
        val targetId = presetId?.trim().takeUnless { it.isNullOrEmpty() } ?: polishPresetId
        BUILTIN_POLISH_PRESETS.firstOrNull { it.id == targetId }?.let { builtIn ->
            return ResolvedPolishPreset(
                id = builtIn.id,
                name = builtIn.defaultName,
                context = builtIn.context,
                mode = builtIn.mode,
                builtIn = true,
            )
        }
        polishCustomPresets.firstOrNull { it.id == targetId }?.let { custom ->
            return ResolvedPolishPreset(
                id = custom.id,
                name = custom.name,
                context = custom.context,
                mode = LlmPolishMode.CLEAN,
                builtIn = false,
            )
        }
        val fallback = BUILTIN_POLISH_PRESETS.first()
        return ResolvedPolishPreset(
            id = fallback.id,
            name = fallback.defaultName,
            context = fallback.context,
            mode = fallback.mode,
            builtIn = true,
        )
    }

    fun resolveSummaryTemplate(templateId: String? = summaryTemplateId): ResolvedSummaryTemplate {
        val targetId = templateId?.trim().takeUnless { it.isNullOrEmpty() } ?: summaryTemplateId
        BUILTIN_SUMMARY_TEMPLATES.firstOrNull { it.id == targetId }?.let { builtIn ->
            return ResolvedSummaryTemplate(
                id = builtIn.id,
                name = builtIn.defaultName,
                instructions = builtIn.instructions,
                builtIn = true,
            )
        }
        summaryCustomTemplates.firstOrNull { it.id == targetId }?.let { custom ->
            return ResolvedSummaryTemplate(
                id = custom.id,
                name = custom.name,
                instructions = custom.instructions,
                builtIn = false,
            )
        }
        val fallback = BUILTIN_SUMMARY_TEMPLATES.first()
        return ResolvedSummaryTemplate(
            id = fallback.id,
            name = fallback.defaultName,
            instructions = fallback.instructions,
            builtIn = true,
        )
    }

    fun combinedPolishKeywords(extraKeywords: String? = null): String? {
        val combined = buildList {
            polishKeywords.trim().takeIf { it.isNotEmpty() }?.let(::add)
            polishKeywordSets.forEach { set ->
                if (set.enabled) {
                    set.keywords.trim().takeIf { it.isNotEmpty() }?.let(::add)
                }
            }
            extraKeywords?.trim()?.takeIf { it.isNotEmpty() }?.let(::add)
        }.distinct()
        return combined.joinToString("\n").takeIf { it.isNotEmpty() }
    }
}

data class ResolvedVocabularyTerms(
    val hotwords: List<String> = emptyList(),
    val hotwordsText: String? = null,
    val replacementRuleSets: List<TextReplacementSet> = emptyList(),
)

interface VocabularyConfigPort {
    val settings: Flow<VocabularySettingsSnapshot>
    suspend fun currentSettings(): VocabularySettingsSnapshot
    suspend fun updateDictionaryContent(
        content: String,
        knownProjects: List<KnownProjectRef> = emptyList(),
    )

    suspend fun addDictionaryTerm(
        input: DictionaryTermInput,
        scope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef> = emptyList(),
    )

    suspend fun updateDictionaryTerm(
        oldTarget: DictionaryTermTarget,
        newInput: DictionaryTermInput,
        scope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef> = emptyList(),
    )

    suspend fun moveDictionaryTerm(
        oldTarget: DictionaryTermTarget,
        oldScope: DictionaryScopeTarget,
        newInput: DictionaryTermInput,
        newScope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef> = emptyList(),
    ) {
        if (oldScope == newScope) {
            updateDictionaryTerm(oldTarget, newInput, newScope, knownProjects)
        } else {
            val currentContent = currentSettings().dictionaryContent
            val removed = YamlDictionaryCodec.removeTerm(currentContent, oldTarget, oldScope, knownProjects)
            val updated = YamlDictionaryCodec.addTerm(removed, newInput, newScope, knownProjects)
            updateDictionaryContent(updated, knownProjects)
        }
    }

    suspend fun removeDictionaryTerm(
        target: DictionaryTermTarget,
        scope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef> = emptyList(),
    )

    suspend fun savePolishPresetId(presetId: String)
    suspend fun upsertPolishCustomPreset(preset: PolishCustomPreset)
    suspend fun deletePolishCustomPreset(id: String)
    suspend fun upsertPolishKeywordSet(keywordSet: PolishKeywordSet)
    suspend fun deletePolishKeywordSet(id: String)
    suspend fun saveTranslationLanguage(languageCode: String)
    suspend fun saveSummaryEnabled(enabled: Boolean)
    suspend fun saveSummaryTemplateId(templateId: String)
    suspend fun upsertSummaryCustomTemplate(template: SummaryCustomTemplate)
    suspend fun deleteSummaryCustomTemplate(id: String)

    suspend fun resolveTermsForProject(
        projectId: String? = null,
        projectName: String? = null,
    ): ResolvedVocabularyTerms

    suspend fun testTextReplacements(
        text: String,
        projectId: String? = null,
        projectName: String? = null,
    ): String

    suspend fun applyTextReplacementsToSegments(
        segments: List<TranscriptSegment>,
        projectId: String? = null,
        projectName: String? = null,
    ): List<TranscriptSegment>
}
