package com.sona.android.adapters.uniffi.llm

import com.sona.android.adapters.uniffi.recording.toApplication
import com.sona.android.adapters.uniffi.recording.toFfi
import com.sona.android.adapters.uniffi.vocabulary.UniffiVocabularyConfigAdapter
import com.sona.android.application.llm.DEFAULT_LLM_TIMEOUT_SECONDS
import com.sona.android.application.llm.LlmConfig
import com.sona.android.application.llm.LlmFailureCategory
import com.sona.android.application.llm.LlmFeatureSlot
import com.sona.android.application.llm.LlmPolishMode
import com.sona.android.application.llm.LlmProvider
import com.sona.android.application.llm.LlmSummary
import com.sona.android.application.llm.LlmSummaryTemplate
import com.sona.android.application.llm.LlmTaskException
import com.sona.android.application.llm.LlmTaskObserver
import com.sona.android.application.llm.LlmTaskPort
import com.sona.android.application.llm.currentUtcIsoTimestamp
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.vocabulary.TextReplacementSet
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import uniffi.sona_uniffi_bind.FfiLlmConfig
import uniffi.sona_uniffi_bind.FfiLlmProviderStrategy
import uniffi.sona_uniffi_bind.FfiLlmSegmentInput
import uniffi.sona_uniffi_bind.FfiLlmTaskChunk
import uniffi.sona_uniffi_bind.FfiLlmTaskFinal
import uniffi.sona_uniffi_bind.FfiLlmTaskObserver
import uniffi.sona_uniffi_bind.FfiLlmTaskProgress
import uniffi.sona_uniffi_bind.FfiLlmTaskText
import uniffi.sona_uniffi_bind.FfiLlmTaskType
import uniffi.sona_uniffi_bind.FfiPolishMode
import uniffi.sona_uniffi_bind.FfiPolishSegmentsRequest
import uniffi.sona_uniffi_bind.FfiPolishedSegment
import uniffi.sona_uniffi_bind.FfiSecret
import uniffi.sona_uniffi_bind.FfiSummarizeTranscriptRequest
import uniffi.sona_uniffi_bind.FfiSummarySegmentInput
import uniffi.sona_uniffi_bind.FfiSummaryTemplateConfig
import uniffi.sona_uniffi_bind.FfiTranscriptSegment
import uniffi.sona_uniffi_bind.FfiTranslateSegmentsRequest
import uniffi.sona_uniffi_bind.FfiTranslatedSegment
import uniffi.sona_uniffi_bind.SonaCoreBindingException
import uniffi.sona_uniffi_bind.llmProviders
import uniffi.sona_uniffi_bind.llmSegmentInputsFromTranscriptV1
import uniffi.sona_uniffi_bind.mergePolishedItemsIntoTranscriptV1
import uniffi.sona_uniffi_bind.mergeTranslatedItemsIntoTranscriptV1
import uniffi.sona_uniffi_bind.runLlmPolishV1
import uniffi.sona_uniffi_bind.runLlmSummaryV1
import uniffi.sona_uniffi_bind.runLlmTranslateV1
import uniffi.sona_uniffi_bind.summarySegmentInputsFromTranscriptV1
import uniffi.sona_uniffi_bind.summarySourceFingerprintFromTranscriptV1

internal data class SummarySource(val inputs: List<FfiSummarySegmentInput>, val fingerprint: String)

internal interface UniffiLlmBindings {
    fun segmentInputs(segments: List<TranscriptSegment>): List<FfiLlmSegmentInput>
    fun mergeTranslation(segments: List<TranscriptSegment>, items: List<FfiTranslatedSegment>): List<TranscriptSegment>
    fun mergePolish(segments: List<TranscriptSegment>, items: List<FfiPolishedSegment>): List<TranscriptSegment>
    fun summarySource(segments: List<TranscriptSegment>): SummarySource

    suspend fun runSummary(
        request: FfiSummarizeTranscriptRequest,
        observer: FfiLlmTaskObserver,
    ): FfiLlmTaskFinal

    suspend fun runTranslate(
        request: FfiTranslateSegmentsRequest,
        observer: FfiLlmTaskObserver,
    ): FfiLlmTaskFinal

    suspend fun runPolish(
        request: FfiPolishSegmentsRequest,
        observer: FfiLlmTaskObserver,
    ): FfiLlmTaskFinal
}

internal object GeneratedUniffiLlmBindings : UniffiLlmBindings {
    override fun segmentInputs(segments: List<TranscriptSegment>) =
        llmSegmentInputsFromTranscriptV1(segments.map(TranscriptSegment::toFfi))

    override fun mergeTranslation(segments: List<TranscriptSegment>, items: List<FfiTranslatedSegment>) =
        mergeTranslatedItemsIntoTranscriptV1(segments.map(TranscriptSegment::toFfi), items)
            .map(FfiTranscriptSegment::toApplication)

    override fun mergePolish(segments: List<TranscriptSegment>, items: List<FfiPolishedSegment>) =
        mergePolishedItemsIntoTranscriptV1(segments.map(TranscriptSegment::toFfi), items)
            .map(FfiTranscriptSegment::toApplication)

    override fun summarySource(segments: List<TranscriptSegment>): SummarySource {
        val source = segments.map(TranscriptSegment::toFfi)
        return SummarySource(summarySegmentInputsFromTranscriptV1(source), summarySourceFingerprintFromTranscriptV1(source))
    }

    override suspend fun runSummary(
        request: FfiSummarizeTranscriptRequest,
        observer: FfiLlmTaskObserver,
    ): FfiLlmTaskFinal = runLlmSummaryV1(request, observer)

    override suspend fun runTranslate(
        request: FfiTranslateSegmentsRequest,
        observer: FfiLlmTaskObserver,
    ): FfiLlmTaskFinal = runLlmTranslateV1(request, observer)

    override suspend fun runPolish(
        request: FfiPolishSegmentsRequest,
        observer: FfiLlmTaskObserver,
    ): FfiLlmTaskFinal = runLlmPolishV1(request, observer)
}

class UniffiLlmAdapter internal constructor(
    private val configResolver: suspend (LlmFeatureSlot) -> Pair<LlmConfig, String>,
    private val bindings: UniffiLlmBindings,
    private val secretFactory: (String) -> FfiSecret = { FfiSecret(it) },
) : LlmTaskPort {

    internal constructor(
        configuration: LlmConfig,
        apiKey: String,
        bindings: UniffiLlmBindings,
        secretFactory: (String) -> FfiSecret = { FfiSecret(it) },
    ) : this(
        configResolver = { configuration to apiKey },
        bindings = bindings,
        secretFactory = secretFactory,
    )

    constructor(
        configuration: LlmConfig,
        apiKey: String,
    ) : this(configuration, apiKey, GeneratedUniffiLlmBindings)

    constructor(
        configResolver: suspend (LlmFeatureSlot) -> Pair<LlmConfig, String>,
    ) : this(configResolver, GeneratedUniffiLlmBindings)

    override suspend fun summarize(
        historyId: String,
        segments: List<TranscriptSegment>,
        template: LlmSummaryTemplate,
        observer: LlmTaskObserver,
    ): LlmSummary {
        val taskId = "android-summary-$historyId"
        return try {
            val source = callLlm { withContext(Dispatchers.Default) { bindings.summarySource(segments) } }
            val ffiConfig = resolveFfiConfig(LlmFeatureSlot.SUMMARY)
            val request = try {
                FfiSummarizeTranscriptRequest(
                    taskId = taskId,
                    config = ffiConfig,
                    template = FfiSummaryTemplateConfig(template.id, template.name, template.instructions),
                    segments = source.inputs,
                    chunkCharBudget = 1200uL,
                )
            } catch (error: Throwable) {
                ffiConfig.destroy()
                throw error
            }
            val final = try {
                callLlm { bindings.runSummary(request, observer(observer)) }
            } finally {
                request.destroy()
            }
            parseJsonOrThrowInvalidResponse {
                val payload = json.parseToJsonElement(final.resultJson).jsonObject
                val content = payload["content"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                    ?: throw LlmTaskException(LlmFailureCategory.INVALID_RESPONSE)
                val generatedAt = payload["generatedAt"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                    ?: currentUtcIsoTimestamp()
                LlmSummary(template.id, content, generatedAt, source.fingerprint)
            }
        } catch (error: LlmTaskException) {
            observer.onState(com.sona.android.application.llm.LlmTaskState.Failed(com.sona.android.application.llm.LlmTaskKind.SUMMARY, error.category))
            throw error
        }
    }

    override suspend fun translate(
        historyId: String,
        segments: List<TranscriptSegment>,
        targetLanguage: String,
        targetLanguageName: String?,
        observer: LlmTaskObserver,
        sourceLanguage: String?,
        context: String?,
        keywords: String?,
        replacementSets: List<TextReplacementSet>,
    ): List<TranscriptSegment> {
        val taskId = "android-translate-$historyId"
        return try {
            val inputs = callLlm { withContext(Dispatchers.Default) { bindings.segmentInputs(segments) } }
            val ffiConfig = resolveFfiConfig(LlmFeatureSlot.TRANSLATION)
            val replacementsJson = try {
                replacementSets
                    .takeIf { it.isNotEmpty() }
                    ?.let { UniffiVocabularyConfigAdapter.serializeReplacementSets(it).toString() }
            } catch (error: Throwable) {
                ffiConfig.destroy()
                throw error
            }
            val request = try {
                FfiTranslateSegmentsRequest(
                    taskId = taskId,
                    config = ffiConfig,
                    segments = inputs,
                    chunkSize = 80uL,
                    targetLanguage = targetLanguage,
                    targetLanguageName = targetLanguageName,
                    context = context?.trim()?.takeIf { it.isNotEmpty() },
                    keywords = keywords?.trim()?.takeIf { it.isNotEmpty() },
                    sourceLanguage = sourceLanguage?.trim()?.takeIf { it.isNotEmpty() },
                    postProcessReplacementsJson = replacementsJson,
                )
            } catch (error: Throwable) {
                ffiConfig.destroy()
                throw error
            }
            val final = try {
                callLlm { bindings.runTranslate(request, observer(observer)) }
            } finally {
                request.destroy()
            }
            withContext(Dispatchers.Default) {
                val items = parseItems(final.resultJson, inputs, "translation", ::FfiTranslatedSegment)
                callLlm { bindings.mergeTranslation(segments, items) }
            }
        } catch (error: LlmTaskException) {
            observer.onState(com.sona.android.application.llm.LlmTaskState.Failed(com.sona.android.application.llm.LlmTaskKind.TRANSLATE, error.category))
            throw error
        }
    }

    override suspend fun polish(
        historyId: String,
        segments: List<TranscriptSegment>,
        observer: LlmTaskObserver,
        context: String?,
        keywords: String?,
        mode: LlmPolishMode?,
    ): List<TranscriptSegment> {
        val taskId = "android-polish-$historyId"
        return try {
            val inputs = callLlm { withContext(Dispatchers.Default) { bindings.segmentInputs(segments) } }
            val ffiConfig = resolveFfiConfig(LlmFeatureSlot.POLISH)
            val request = try {
                FfiPolishSegmentsRequest(
                    taskId = taskId,
                    config = ffiConfig,
                    segments = inputs,
                    chunkSize = 80uL,
                    context = context?.trim()?.takeIf { it.isNotEmpty() },
                    keywords = keywords?.trim()?.takeIf { it.isNotEmpty() },
                    mode = mode?.toFfi(),
                )
            } catch (error: Throwable) {
                ffiConfig.destroy()
                throw error
            }
            val final = try {
                callLlm { bindings.runPolish(request, observer(observer)) }
            } finally {
                request.destroy()
            }
            withContext(Dispatchers.Default) {
                val items = parseItems(final.resultJson, inputs, "text", ::FfiPolishedSegment)
                callLlm { bindings.mergePolish(segments, items) }
            }
        } catch (error: LlmTaskException) {
            observer.onState(com.sona.android.application.llm.LlmTaskState.Failed(com.sona.android.application.llm.LlmTaskKind.POLISH, error.category))
            throw error
        }
    }

    // Core also supports partial merges. A completed whole-transcript task must cover every
    // input exactly once, even when the original already contained text or a translation.
    private fun <T> parseItems(
        result: String,
        inputs: List<FfiLlmSegmentInput>,
        field: String,
        create: (String, String) -> T,
    ): List<T> = parseJsonOrThrowInvalidResponse {
        val remaining = inputs.mapTo(mutableSetOf()) { it.id }
        require(remaining.isNotEmpty() && remaining.size == inputs.size)
        json.parseToJsonElement(result).jsonArray.map { element ->
            val item = element.jsonObject
            val id = item.getValue("id").jsonPrimitive
            val value = item.getValue(field).jsonPrimitive
            require(id.isString && remaining.remove(id.content) && value.isString && value.content.isNotBlank())
            create(id.content, value.content)
        }.also { require(remaining.isEmpty()) }
    }

    private suspend fun resolveFfiConfig(slot: LlmFeatureSlot): FfiLlmConfig {
        val (configuration, apiKey) = configResolver(slot)
        if (!configuration.validate(apiKey)) {
            throw LlmTaskException(LlmFailureCategory.NOT_CONFIGURED)
        }
        return toFfiLlmConfig(configuration, apiKey, secretFactory)
    }

    private suspend fun <T> callLlm(block: suspend () -> T): T = try {
        block()
    } catch (error: CancellationException) {
        throw error
    } catch (error: LlmTaskException) {
        throw error
    } catch (error: Throwable) {
        throw LlmTaskException(mapLlmFailure(error), error)
    }

    private inline fun <T> parseJsonOrThrowInvalidResponse(block: () -> T): T = try {
        block()
    } catch (error: LlmTaskException) {
        throw error
    } catch (error: Throwable) {
        throw LlmTaskException(LlmFailureCategory.INVALID_RESPONSE, error)
    }

    private fun observer(delegate: LlmTaskObserver) = object : FfiLlmTaskObserver {
        override fun onProgress(event: FfiLlmTaskProgress) = delegate.onState(
            com.sona.android.application.llm.LlmTaskState.Running(
                event.taskType.toKind(),
                com.sona.android.application.llm.LlmTaskProgress(event.completedChunks.toLong(), event.totalChunks.toLong()),
            ),
        )

        override fun onChunk(event: FfiLlmTaskChunk) = when (event) {
            is FfiLlmTaskChunk.Items -> delegate.onState(
                com.sona.android.application.llm.LlmTaskState.Running(
                    event.taskType.toKind(),
                    com.sona.android.application.llm.LlmTaskProgress(event.chunkIndex.toLong() + 1, event.totalChunks.toLong()),
                    event.itemsJson,
                ),
            )
            is FfiLlmTaskChunk.Text -> delegate.onState(
                com.sona.android.application.llm.LlmTaskState.Running(
                    event.taskType.toKind(),
                    com.sona.android.application.llm.LlmTaskProgress(event.chunkIndex.toLong() + 1, event.totalChunks.toLong()),
                    event.text,
                ),
            )
        }

        override fun onText(event: FfiLlmTaskText) = delegate.onState(
            com.sona.android.application.llm.LlmTaskState.Running(
                event.taskType.toKind(),
                com.sona.android.application.llm.LlmTaskProgress(0, 0),
                event.text,
            ),
        )

        override fun onFinal(event: FfiLlmTaskFinal) = delegate.onState(
            com.sona.android.application.llm.LlmTaskState.Succeeded(event.taskType.toKind()),
        )
    }

    private companion object {
        val json = Json { ignoreUnknownKeys = true }

        fun LlmPolishMode.toFfi(): FfiPolishMode = when (this) {
            LlmPolishMode.CLEAN -> FfiPolishMode.CLEAN
            LlmPolishMode.VERBATIM -> FfiPolishMode.VERBATIM
            LlmPolishMode.FORMAL -> FfiPolishMode.FORMAL
        }

        fun FfiLlmTaskType.toKind() = when (this) {
            FfiLlmTaskType.POLISH -> com.sona.android.application.llm.LlmTaskKind.POLISH
            FfiLlmTaskType.TRANSLATE -> com.sona.android.application.llm.LlmTaskKind.TRANSLATE
            FfiLlmTaskType.SUMMARY -> com.sona.android.application.llm.LlmTaskKind.SUMMARY
        }

    }
}

internal fun toFfiLlmConfig(
    configuration: LlmConfig,
    apiKey: String,
    secretFactory: (String) -> FfiSecret = { FfiSecret(it) },
): FfiLlmConfig = FfiLlmConfig(
    providerId = configuration.providerId,
    strategy = ffiStrategyFor(configuration.strategy),
    baseUrl = configuration.baseUrl,
    apiKey = secretFactory(apiKey),
    model = configuration.model,
    apiPath = configuration.apiPath,
    apiVersion = configuration.apiVersion,
    appId = configuration.appId,
    apiRegion = configuration.apiRegion,
    temperature = configuration.temperature,
    reasoningEnabled = configuration.reasoningEnabled,
    reasoningLevel = configuration.reasoningLevel,
    timeoutSeconds = (configuration.timeoutSeconds ?: DEFAULT_LLM_TIMEOUT_SECONDS.toLong()).toULong(),
)

internal fun ffiStrategyFor(value: String): FfiLlmProviderStrategy {
    val normalized = value.trim().uppercase().replace('-', '_')
    return when (normalized) {
        "OPEN_AI", "OPENAI" -> FfiLlmProviderStrategy.OPEN_AI
        "OPEN_AI_RESPONSES", "OPENAI_RESPONSES" -> FfiLlmProviderStrategy.OPEN_AI_RESPONSES
        "AZURE_OPEN_AI", "AZURE_OPENAI" -> FfiLlmProviderStrategy.AZURE_OPEN_AI
        "DEEPSEEK", "DEEP_SEEK" -> FfiLlmProviderStrategy.DEEP_SEEK
        "MOONSHOT", "MOONSHOT_AI" -> FfiLlmProviderStrategy.MOONSHOT_AI
        "SILICONFLOW", "SILICON_FLOW" -> FfiLlmProviderStrategy.SILICON_FLOW
        "MINIMAX", "MINIMAX_GLOBAL" -> FfiLlmProviderStrategy.MINIMAX_GLOBAL
        "OPENROUTER", "OPEN_ROUTER" -> FfiLlmProviderStrategy.OPEN_ROUTER
        "XAI", "X_AI" -> FfiLlmProviderStrategy.X_AI
        "MISTRAL", "MISTRAL_AI" -> FfiLlmProviderStrategy.MISTRAL_AI
        "ZHIPU", "GLM", "CHATGLM" -> FfiLlmProviderStrategy.CHATGLM
        "GITHUB_COPILOT", "COPILOT" -> FfiLlmProviderStrategy.COPILOT
        "TOGETHER_AI", "TOGETHER" -> FfiLlmProviderStrategy.TOGETHER
        "01AI", "YI", "LINGYIWANWU" -> FfiLlmProviderStrategy.LINGYIWANWU
        "BEDROCK", "AMAZON_BEDROCK" -> FfiLlmProviderStrategy.AMAZON_BEDROCK
        "CLOUDFLARE", "CLOUDFLARE_WORKERS", "CLOUDFLARE_WORKERS_AI" -> FfiLlmProviderStrategy.CLOUDFLARE_WORKERS_AI
        "HUGGINGFACE", "HUGGING_FACE" -> FfiLlmProviderStrategy.HUGGING_FACE
        "NVIDIA", "NVIDIA_NIM" -> FfiLlmProviderStrategy.NVIDIA_NIM
        "FIREWORKS_AI", "FIREWORKS" -> FfiLlmProviderStrategy.FIREWORKS
        "DEEPINFRA", "DEEP_INFRA" -> FfiLlmProviderStrategy.DEEP_INFRA
        "NOVITA_AI", "NOVITA" -> FfiLlmProviderStrategy.NOVITA
        "FRIENDLI", "FRIENDLIAI", "FRIENDLI_AI" -> FfiLlmProviderStrategy.FRIENDLI_AI
        "OPEN_AI_COMPATIBLE", "OPENAI_COMPATIBLE" -> FfiLlmProviderStrategy.OPEN_AI_COMPATIBLE
        "OPEN_AI_COMPATIBLE_CUSTOM_PATH", "OPENAI_COMPATIBLE_CUSTOM_PATH" -> FfiLlmProviderStrategy.OPEN_AI_COMPATIBLE_CUSTOM_PATH
        else -> runCatching { FfiLlmProviderStrategy.valueOf(normalized) }
            .getOrElse { FfiLlmProviderStrategy.OPEN_AI_COMPATIBLE }
    }
}

fun resolveLlmStrategy(providerId: String): String = when (providerId.trim().lowercase()) {
    "open_ai", "openai" -> "OPEN_AI"
    "anthropic" -> "ANTHROPIC"
    "ollama" -> "OLLAMA"
    "gemini" -> "GEMINI"
    "deep_seek", "deepseek" -> "DEEP_SEEK"
    "moonshot_ai", "moonshot" -> "MOONSHOT_AI"
    "moonshot_cn" -> "MOONSHOT_CN"
    "silicon_flow", "siliconflow" -> "SILICON_FLOW"
    "minimax_global", "minimax" -> "MINIMAX_GLOBAL"
    "azure_openai", "azure_open_ai" -> "AZURE_OPEN_AI"
    "open_ai_responses", "openai_responses" -> "OPEN_AI_RESPONSES"
    "openrouter", "open_router" -> "OPEN_ROUTER"
    "x_ai", "xai" -> "X_AI"
    "mistral_ai", "mistral" -> "MISTRAL_AI"
    "chatglm", "zhipu", "glm" -> "CHATGLM"
    "together", "together_ai" -> "TOGETHER"
    "lingyiwanwu", "01ai", "yi" -> "LINGYIWANWU"
    "amazon_bedrock", "bedrock" -> "AMAZON_BEDROCK"
    "cloudflare_workers_ai", "cloudflare", "cloudflare_workers" -> "CLOUDFLARE_WORKERS_AI"
    "huggingface", "hugging_face" -> "HUGGING_FACE"
    "nvidia_nim", "nvidia" -> "NVIDIA_NIM"
    "fireworks", "fireworks_ai" -> "FIREWORKS"
    "deepinfra", "deep_infra" -> "DEEP_INFRA"
    "novita", "novita_ai" -> "NOVITA"
    "friendliai", "friendli_ai", "friendli" -> "FRIENDLI_AI"
    "perplexity" -> "PERPLEXITY"
    "copilot", "github_copilot" -> "COPILOT"
    "google_translate" -> "GOOGLE_TRANSLATE"
    "google_translate_free" -> "GOOGLE_TRANSLATE_FREE"
    "deepl" -> "DEEPL"
    "microsoft_translator" -> "MICROSOFT_TRANSLATOR"
    "libre_translate" -> "LIBRE_TRANSLATE"
    "deeplx" -> "DEEPLX"
    "baidu_translate" -> "BAIDU_TRANSLATE"
    "youdao_translate" -> "YOUDAO_TRANSLATE"
    "open_ai_compatible_custom_path", "openai_compatible_custom_path" -> "OPEN_AI_COMPATIBLE_CUSTOM_PATH"
    else -> {
        val candidate = providerId.trim().uppercase().replace('-', '_')
        if (runCatching { FfiLlmProviderStrategy.valueOf(candidate) }.isSuccess) {
            candidate
        } else {
            "OPEN_AI_COMPATIBLE"
        }
    }
}

fun loadLlmProviders(): List<LlmProvider> = llmProviders().map {
    LlmProvider(
        id = it.id,
        aliases = it.aliases,
        apiHost = it.defaults.apiHost,
        apiPath = it.defaults.apiPath,
        apiVersion = it.defaults.apiVersion,
        strategy = resolveLlmStrategy(it.id),
    )
}

fun mapLlmFailure(error: Throwable): LlmFailureCategory {
    if (error is SonaCoreBindingException.LlmRuntime) {
        return when (error.code.lowercase()) {
            "authentication", "unauthorized", "invalid_api_key", "permission" -> LlmFailureCategory.AUTHENTICATION
            "rate_limited", "rate_limit" -> LlmFailureCategory.RATE_LIMITED
            "network", "timeout", "provider_unavailable", "unavailable" -> LlmFailureCategory.NETWORK
            "invalid_response", "incomplete", "protocol" -> LlmFailureCategory.INVALID_RESPONSE
            "unsupported", "unsupported_capability" -> LlmFailureCategory.UNSUPPORTED
            "not_configured" -> LlmFailureCategory.NOT_CONFIGURED
            "invalid_request" -> LlmFailureCategory.INVALID_RESPONSE
            else -> LlmFailureCategory.UNKNOWN
        }
    }
    val message = error.message?.lowercase().orEmpty()
    return when {
        "authentication" in message || "unauthorized" in message || "api key" in message -> LlmFailureCategory.AUTHENTICATION
        "rate_limited" in message || "rate limited" in message || "429" in message -> LlmFailureCategory.RATE_LIMITED
        "network" in message || "timeout" in message || "unavailable" in message -> LlmFailureCategory.NETWORK
        "unsupported" in message -> LlmFailureCategory.UNSUPPORTED
        "invalid_response" in message || "incomplete" in message || "json" in message -> LlmFailureCategory.INVALID_RESPONSE
        else -> LlmFailureCategory.UNKNOWN
    }
}
