package com.sona.android.application.llm

import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.vocabulary.TextReplacementSet
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.emptyFlow

data class LlmProvider(
    val id: String,
    val aliases: List<String> = emptyList(),
    val apiHost: String = "",
    val apiPath: String? = null,
    val apiVersion: String? = null,
    val strategy: String = "OPEN_AI_COMPATIBLE",
)

data class LlmConfig(
    val providerId: String = "open_ai_compatible",
    val strategy: String = "OPEN_AI_COMPATIBLE",
    val baseUrl: String = "https://api.openai.com",
    val model: String = "gpt-4o-mini",
    val apiPath: String? = null,
    val apiVersion: String? = null,
    val configured: Boolean = false,
    val appId: String? = null,
    val apiRegion: String? = null,
    val temperature: Float? = null,
    val reasoningEnabled: Boolean? = null,
    val reasoningLevel: String? = null,
    val timeoutSeconds: Long? = null,
) {
    fun requiresApiKey(): Boolean =
        providerId.lowercase() !in KEYLESS_PROVIDERS &&
            strategy.uppercase() !in KEYLESS_STRATEGIES

    fun requiresAppId(): Boolean =
        providerId.lowercase() in APP_ID_REQUIRED_PROVIDERS

    fun validate(apiKey: String?): Boolean {
        val effectiveModel = if (providerId.lowercase() in TRANSLATION_NO_MODEL_PROVIDERS) {
            model.ifBlank { providerId }
        } else {
            model
        }
        return providerId.isNotBlank() &&
            strategy.isNotBlank() &&
            isEndpointValid(providerId, strategy, baseUrl, apiRegion) &&
            effectiveModel.isNotBlank() &&
            (!requiresAppId() || !appId.isNullOrBlank()) &&
            (!requiresApiKey() || !apiKey.isNullOrBlank())
    }

    companion object {
        fun isEndpointValid(
            providerId: String,
            strategy: String,
            baseUrl: String,
            apiRegion: String? = null,
        ): Boolean {
            val trimmedBaseUrl = baseUrl.trim()
            val hasPlaceholderBraces = '{' in trimmedBaseUrl || '}' in trimmedBaseUrl
            if (hasPlaceholderBraces) return false
            if (trimmedBaseUrl.any { it.isWhitespace() || it.isISOControl() }) return false
            return if (providerId.equals("amazon_bedrock", ignoreCase = true) ||
                strategy.equals("AMAZON_BEDROCK", ignoreCase = true)
            ) {
                trimmedBaseUrl.isNotEmpty() || !apiRegion.isNullOrBlank()
            } else {
                val sepIdx = trimmedBaseUrl.indexOf("://")
                if (sepIdx <= 0) return false
                val scheme = trimmedBaseUrl.substring(0, sepIdx).lowercase()
                if (scheme != "http" && scheme != "https") return false
                val rest = trimmedBaseUrl.substring(sepIdx + 3)
                val authority = rest.substringBefore('/').substringBefore('\\')
                    .substringBefore('?').substringBefore('#')
                val hostPort = authority.substringAfterLast('@')
                if (hostPort.isEmpty()) return false
                if (hostPort.startsWith('[')) {
                    val closeIdx = hostPort.indexOf(']')
                    closeIdx > 1
                } else {
                    !hostPort.startsWith(':')
                }
            }
        }

        private val KEYLESS_PROVIDERS = setOf(
            "ollama",
            "local",
            "lm_studio",
            "llamafile",
            "vllm",
            "laya",
            "google_translate_free",
            "libre_translate",
            "deeplx",
        )
        val KEYLESS_STRATEGIES = setOf(
            "OLLAMA",
            "LOCAL",
            "LM_STUDIO",
            "LLAMAFILE",
            "VLLM",
            "LAYA",
            "GOOGLE_TRANSLATE_FREE",
            "LIBRE_TRANSLATE",
            "DEEPLX",
        )
        val TRANSLATION_NO_MODEL_PROVIDERS = LlmProviderCatalog.TRANSLATION_ONLY_DESCRIPTORS
            .mapTo(mutableSetOf()) { it.id }
        val APP_ID_REQUIRED_PROVIDERS = setOf("baidu_translate", "youdao_translate")
    }
}

data class LlmTaskProgress(val completedChunks: Long, val totalChunks: Long) {
    val percent: Int get() = if (totalChunks <= 0) 0 else (completedChunks * 100 / totalChunks).toInt().coerceIn(0, 100)
}

enum class LlmTaskKind { SUMMARY, TRANSLATE, POLISH }

sealed interface LlmTaskState {
    data object Idle : LlmTaskState
    data class Running(val kind: LlmTaskKind, val progress: LlmTaskProgress, val text: String = "") : LlmTaskState
    data class Succeeded(val kind: LlmTaskKind, val text: String = "") : LlmTaskState
    data class Failed(val kind: LlmTaskKind, val category: LlmFailureCategory) : LlmTaskState
}

enum class LlmFailureCategory { NOT_CONFIGURED, AUTHENTICATION, NETWORK, RATE_LIMITED, INVALID_RESPONSE, UNSUPPORTED, UNKNOWN }

class LlmTaskException(
    val category: LlmFailureCategory,
    cause: Throwable? = null,
) : Exception(category.name, cause)

data class LlmSummary(val templateId: String, val content: String, val generatedAt: String, val sourceFingerprint: String)

interface LlmCredentialStorePort {
    val credentialChanges: Flow<Long>
    suspend fun loadApiKey(providerId: String): String?
    suspend fun listConfiguredProviderIds(): Set<String>
    suspend fun saveProviderApiKey(providerId: String, apiKey: String)
    suspend fun clearProviderApiKey(providerId: String)
    suspend fun clearAll()
}

interface LlmConfigurationPort {
    val providers: Flow<List<LlmProvider>>
    val configuration: Flow<LlmConfig>
    val serviceSettings: Flow<LlmServiceSettings> get() = emptyFlow()
    val credentialChanges: Flow<Long> get() = emptyFlow()

    suspend fun save(config: LlmConfig, apiKey: String)
    suspend fun loadApiKey(): String?
    suspend fun loadApiKey(providerId: String): String?
    suspend fun listConfiguredProviderIds(): Set<String>
    suspend fun saveProviderApiKey(providerId: String, apiKey: String)
    suspend fun clearProviderApiKey(providerId: String)
    suspend fun clear()

    suspend fun currentServiceSettings(): LlmServiceSettings = LlmServiceSettings()
    suspend fun resolveConfigForFeature(slot: LlmFeatureSlot): LlmConfig? = null
    suspend fun saveProviderConfiguration(
        providerId: String,
        setting: LlmProviderSetting,
        apiKey: String? = null,
        clearApiKey: Boolean = false,
    ) {}

    suspend fun saveFeatureBinding(slot: LlmFeatureSlot, binding: LlmFeatureBinding) {}
    suspend fun setActiveProvider(providerId: String) {}
    suspend fun upsertProviderModels(providerId: String, entries: List<LlmModelEntry>) {}
    suspend fun removeModel(entryId: String) {}
    suspend fun addCustomProvider(
        name: String,
        strategy: LlmCustomProviderStrategy,
        setting: LlmProviderSetting = LlmProviderSetting(),
        apiKey: String? = null,
    ): LlmCustomProvider = LlmCustomProvider(id = "", name = name, strategy = strategy)

    suspend fun updateCustomProvider(
        id: String,
        name: String,
        strategy: LlmCustomProviderStrategy,
    ) {}

    suspend fun removeCustomProvider(id: String) {}
    suspend fun saveRequestTimeoutSeconds(timeoutSeconds: Int) {}
}

interface LlmRuntimeCatalogPort {
    suspend fun fetchProviderModels(
        providerId: String,
        setting: LlmProviderSetting,
        apiKey: String,
    ): List<LlmDiscoveredModel>

    suspend fun describeModel(
        providerId: String,
        setting: LlmProviderSetting,
        model: String,
        apiKey: String,
    ): LlmModelMetadata?

    suspend fun testProviderConnection(
        providerId: String,
        setting: LlmProviderSetting,
        model: String,
        apiKey: String,
    ): Long
}

interface LlmTaskPort {
    suspend fun summarize(
        historyId: String,
        segments: List<TranscriptSegment>,
        template: LlmSummaryTemplate,
        observer: LlmTaskObserver,
    ): LlmSummary

    suspend fun translate(
        historyId: String,
        segments: List<TranscriptSegment>,
        targetLanguage: String,
        targetLanguageName: String?,
        observer: LlmTaskObserver,
        sourceLanguage: String? = null,
        context: String? = null,
        keywords: String? = null,
        replacementSets: List<TextReplacementSet> = emptyList(),
    ): List<TranscriptSegment>

    suspend fun polish(
        historyId: String,
        segments: List<TranscriptSegment>,
        observer: LlmTaskObserver,
        context: String? = null,
        keywords: String? = null,
        mode: LlmPolishMode? = null,
    ): List<TranscriptSegment>
}

data class LlmSummaryTemplate(
    val id: String = "general",
    val name: String = "General",
    val instructions: String = "1. A short overview paragraph.\n" +
        "2. A concise list of key points.\n" +
        "3. Follow-up items or next steps only if they are supported by the transcript.",
)

fun interface LlmTaskObserver {
    fun onState(state: LlmTaskState)
}

interface LlmHistorySummaryPort {
    suspend fun summarySourceFingerprint(segments: List<TranscriptSegment>): String
    suspend fun isSummaryStale(fingerprint: String, segments: List<TranscriptSegment>): Boolean
    suspend fun loadSummary(historyId: String): LlmSummary?
    suspend fun saveSummary(historyId: String, summary: LlmSummary)
    /** Returns false if the source changed, is no longer eligible, or a summary exists. */
    suspend fun saveMissingSummary(historyId: String, summary: LlmSummary): Boolean
    suspend fun deleteSummary(historyId: String)
}

fun currentUtcIsoTimestamp(): String =
    java.text.SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", java.util.Locale.US).apply {
        timeZone = java.util.TimeZone.getTimeZone("UTC")
    }.format(java.util.Date())
