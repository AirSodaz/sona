package com.sona.android.application.llm

enum class LlmProviderCategory {
    LLM,
    TRANSLATION,
}

enum class LlmCustomProviderStrategy(val wireValue: String) {
    OPENAI_COMPATIBLE("openai_compatible"),
    OPENAI_RESPONSES("openai_responses"),
    ANTHROPIC("anthropic"),
    GEMINI("gemini");

    companion object {
        fun fromWire(value: String?): LlmCustomProviderStrategy = when (value?.trim()?.lowercase()) {
            "openai_responses", "open_ai_responses" -> OPENAI_RESPONSES
            "anthropic" -> ANTHROPIC
            "gemini" -> GEMINI
            else -> OPENAI_COMPATIBLE
        }
    }
}

enum class LlmFeatureSlot(val selectionKey: String) {
    POLISH("polishModelId"),
    TRANSLATION("translationModelId"),
    SUMMARY("summaryModelId"),
}

enum class LlmReasoningLevel(val wireValue: String) {
    MINIMAL("minimal"),
    LOW("low"),
    MEDIUM("medium"),
    HIGH("high"),
    XHIGH("xhigh"),
    MAX("max");

    companion object {
        fun fromWire(value: String?): LlmReasoningLevel? {
            val normalized = value?.trim()?.lowercase() ?: return null
            return entries.firstOrNull { it.wireValue == normalized }
        }
    }
}

enum class LlmPolishMode {
    CLEAN,
    VERBATIM,
    FORMAL,
}

data class LlmProviderDescriptor(
    val id: String,
    val aliases: List<String> = emptyList(),
    val category: LlmProviderCategory = LlmProviderCategory.LLM,
    val displayName: String = id,
    val strategy: String = "open_ai_compatible",
    val defaultApiHost: String = "",
    val defaultApiPath: String? = null,
    val defaultApiVersion: String? = null,
    val apiHostPlaceholder: String = defaultApiHost,
    val supportsModelListing: Boolean = true,
    val requiresApiKey: Boolean = true,
    val editableApiHost: Boolean = true,
    val supportsRegion: Boolean = false,
    val requiresAppId: Boolean = false,
    val isCustom: Boolean = false,
) {
    fun supportsFeature(slot: LlmFeatureSlot): Boolean =
        category == LlmProviderCategory.LLM || slot == LlmFeatureSlot.TRANSLATION
}

data class LlmProviderSetting(
    val apiHost: String = "",
    val apiPath: String? = null,
    val apiVersion: String? = null,
    val appId: String? = null,
    val apiRegion: String? = null,
)

data class LlmCustomProvider(
    val id: String,
    val name: String,
    val strategy: LlmCustomProviderStrategy = LlmCustomProviderStrategy.OPENAI_COMPATIBLE,
    val createdAt: String = "",
)

data class LlmReasoningMode(
    val type: String,
    val defaultLevel: String? = null,
    val defaultBudget: Int? = null,
    val minBudget: Int? = null,
    val maxBudget: Int? = null,
    val supportedLevels: List<String>? = null,
)

data class LlmModelMetadata(
    val displayName: String? = null,
    val inputPrice: Double? = null,
    val outputPrice: Double? = null,
    val cacheReadPrice: Double? = null,
    val cacheWritePrice: Double? = null,
    val contextWindow: Long? = null,
    val maxOutputTokens: Long? = null,
    val knowledgeCutoff: String? = null,
    val releaseDate: String? = null,
    val lastUpdated: String? = null,
    val supportsMultimodal: Boolean? = null,
    val supportsTools: Boolean? = null,
    val supportsReasoning: Boolean? = null,
    val supportsStructuredOutput: Boolean? = null,
    val supportsPromptCaching: Boolean? = null,
    val supportsTemperature: Boolean? = null,
    val reasoningMode: LlmReasoningMode? = null,
    val tokenLimitKey: String? = null,
    val supportedThinkingLevels: List<String>? = null,
    val inputModalities: List<String>? = null,
    val outputModalities: List<String>? = null,
) {
    /**
     * Merges newly discovered metadata with previously persisted/synced metadata so
     * partial refreshes never erase Desktop-synced fields such as `reasoningMode` or
     * `supportsTemperature`.
     */
    fun mergeWith(fallback: LlmModelMetadata?): LlmModelMetadata {
        if (fallback == null) return this
        return LlmModelMetadata(
            displayName = displayName ?: fallback.displayName,
            inputPrice = inputPrice ?: fallback.inputPrice,
            outputPrice = outputPrice ?: fallback.outputPrice,
            cacheReadPrice = cacheReadPrice ?: fallback.cacheReadPrice,
            cacheWritePrice = cacheWritePrice ?: fallback.cacheWritePrice,
            contextWindow = contextWindow ?: fallback.contextWindow,
            maxOutputTokens = maxOutputTokens ?: fallback.maxOutputTokens,
            knowledgeCutoff = knowledgeCutoff ?: fallback.knowledgeCutoff,
            releaseDate = releaseDate ?: fallback.releaseDate,
            lastUpdated = lastUpdated ?: fallback.lastUpdated,
            supportsMultimodal = supportsMultimodal ?: fallback.supportsMultimodal,
            supportsTools = supportsTools ?: fallback.supportsTools,
            supportsReasoning = supportsReasoning ?: fallback.supportsReasoning,
            supportsStructuredOutput = supportsStructuredOutput ?: fallback.supportsStructuredOutput,
            supportsPromptCaching = supportsPromptCaching ?: fallback.supportsPromptCaching,
            supportsTemperature = supportsTemperature ?: fallback.supportsTemperature,
            reasoningMode = reasoningMode ?: fallback.reasoningMode,
            tokenLimitKey = tokenLimitKey ?: fallback.tokenLimitKey,
            supportedThinkingLevels = supportedThinkingLevels?.takeIf { it.isNotEmpty() }
                ?: fallback.supportedThinkingLevels,
            inputModalities = inputModalities?.takeIf { it.isNotEmpty() }
                ?: fallback.inputModalities,
            outputModalities = outputModalities?.takeIf { it.isNotEmpty() }
                ?: fallback.outputModalities,
        )
    }
}

data class LlmDiscoveredModel(
    val model: String,
    val metadata: LlmModelMetadata? = null,
)

data class LlmModelEntry(
    val id: String,
    val provider: String,
    val model: String,
    val source: String = "manual",
    val metadata: LlmModelMetadata? = null,
)

data class LlmFeatureBinding(
    val modelId: String? = null,
    val temperature: Float? = null,
    val reasoningEnabled: Boolean? = null,
    val reasoningLevel: String? = null,
    val reasoningBudget: Int? = null,
)

data class LlmFeatureSelections(
    val polish: LlmFeatureBinding = LlmFeatureBinding(),
    val translation: LlmFeatureBinding = LlmFeatureBinding(),
    val summary: LlmFeatureBinding = LlmFeatureBinding(),
) {
    fun bindingFor(slot: LlmFeatureSlot): LlmFeatureBinding = when (slot) {
        LlmFeatureSlot.POLISH -> polish
        LlmFeatureSlot.TRANSLATION -> translation
        LlmFeatureSlot.SUMMARY -> summary
    }

    fun withBinding(slot: LlmFeatureSlot, binding: LlmFeatureBinding): LlmFeatureSelections =
        when (slot) {
            LlmFeatureSlot.POLISH -> copy(polish = binding)
            LlmFeatureSlot.TRANSLATION -> copy(translation = binding)
            LlmFeatureSlot.SUMMARY -> copy(summary = binding)
        }
}

data class LlmServiceSettings(
    val activeProvider: String = DEFAULT_LLM_PROVIDER_ID,
    val providers: Map<String, LlmProviderSetting> = emptyMap(),
    val customProviders: Map<String, LlmCustomProvider> = emptyMap(),
    val models: Map<String, LlmModelEntry> = emptyMap(),
    val modelOrder: List<String> = emptyList(),
    val selections: LlmFeatureSelections = LlmFeatureSelections(),
    val requestTimeoutSeconds: Int = DEFAULT_LLM_TIMEOUT_SECONDS,
    val summaryEnabled: Boolean = true,
) {
    fun orderedModels(): List<LlmModelEntry> {
        val seen = LinkedHashSet<String>()
        val result = mutableListOf<LlmModelEntry>()
        modelOrder.forEach { id ->
            models[id]?.let { entry ->
                seen += id
                result += entry
            }
        }
        models.values.forEach { entry ->
            if (seen.add(entry.id)) {
                result += entry
            }
        }
        return result
    }

    fun modelsForProvider(providerId: String): List<LlmModelEntry> =
        orderedModels().filter { it.provider == providerId }
}

const val DEFAULT_LLM_PROVIDER_ID = "google_translate_free"
const val DEFAULT_LLM_TIMEOUT_SECONDS = 180
const val DEFAULT_LLM_TEMPERATURE = 0.7f

object LlmProviderCatalog {
    val TRANSLATION_ONLY_DESCRIPTORS: List<LlmProviderDescriptor> = listOf(
        LlmProviderDescriptor(
            id = "google_translate_free",
            category = LlmProviderCategory.TRANSLATION,
            displayName = "Google Translate (Free)",
            strategy = "google_translate_free",
            defaultApiHost = "https://translate.googleapis.com/translate_a/single",
            supportsModelListing = false,
            requiresApiKey = false,
            editableApiHost = false,
        ),
        LlmProviderDescriptor(
            id = "google_translate",
            category = LlmProviderCategory.TRANSLATION,
            displayName = "Google Translate (API)",
            strategy = "google_translate",
            defaultApiHost = "https://translation.googleapis.com/language/translate/v2",
            supportsModelListing = false,
            requiresApiKey = true,
            editableApiHost = false,
        ),
        LlmProviderDescriptor(
            id = "deepl",
            category = LlmProviderCategory.TRANSLATION,
            displayName = "DeepL",
            strategy = "deepl",
            defaultApiHost = "https://api-free.deepl.com",
            apiHostPlaceholder = "https://api-free.deepl.com",
            supportsModelListing = false,
            requiresApiKey = true,
            editableApiHost = true,
        ),
        LlmProviderDescriptor(
            id = "microsoft_translator",
            category = LlmProviderCategory.TRANSLATION,
            displayName = "Microsoft Translator",
            strategy = "microsoft_translator",
            defaultApiHost = "https://api.cognitive.microsofttranslator.com",
            apiHostPlaceholder = "https://api.cognitive.microsofttranslator.com",
            supportsModelListing = false,
            requiresApiKey = true,
            editableApiHost = true,
            supportsRegion = true,
        ),
        LlmProviderDescriptor(
            id = "libre_translate",
            category = LlmProviderCategory.TRANSLATION,
            displayName = "LibreTranslate",
            strategy = "libre_translate",
            defaultApiHost = "",
            apiHostPlaceholder = "http://127.0.0.1:5000",
            supportsModelListing = false,
            requiresApiKey = false,
            editableApiHost = true,
        ),
        LlmProviderDescriptor(
            id = "deeplx",
            category = LlmProviderCategory.TRANSLATION,
            displayName = "DeepLX",
            strategy = "deeplx",
            defaultApiHost = "",
            apiHostPlaceholder = "http://127.0.0.1:1188/translate",
            supportsModelListing = false,
            requiresApiKey = false,
            editableApiHost = true,
        ),
        LlmProviderDescriptor(
            id = "baidu_translate",
            category = LlmProviderCategory.TRANSLATION,
            displayName = "Baidu Translate",
            strategy = "baidu_translate",
            defaultApiHost = "https://fanyi-api.baidu.com/api/trans/vip/translate",
            apiHostPlaceholder = "https://fanyi-api.baidu.com/api/trans/vip/translate",
            supportsModelListing = false,
            requiresApiKey = true,
            editableApiHost = true,
            requiresAppId = true,
        ),
        LlmProviderDescriptor(
            id = "youdao_translate",
            category = LlmProviderCategory.TRANSLATION,
            displayName = "Youdao Translate",
            strategy = "youdao_translate",
            defaultApiHost = "https://openapi.youdao.com/api",
            apiHostPlaceholder = "https://openapi.youdao.com/api",
            supportsModelListing = false,
            requiresApiKey = true,
            editableApiHost = true,
            requiresAppId = true,
        ),
    )

    private val NO_MODEL_LISTING_IDS = setOf(
        "azure_openai",
        "anthropic",
        "perplexity",
        "volcengine",
        "copilot",
        "amazon_bedrock",
    )

    private val KEYLESS_LLM_IDS = setOf(
        "local",
        "ollama",
        "lm_studio",
        "llamafile",
        "vllm",
        "laya",
    )

    private val NON_EDITABLE_HOST_IDS = setOf("perplexity")
    private val REGION_LLM_IDS = setOf("amazon_bedrock")

    private val DISPLAY_NAMES: Map<String, String> = mapOf(
        "open_ai" to "OpenAI",
        "open_ai_responses" to "OpenAI Responses",
        "azure_openai" to "Azure OpenAI",
        "anthropic" to "Claude",
        "gemini" to "Gemini",
        "ollama" to "Ollama",
        "deep_seek" to "DeepSeek",
        "moonshot_ai" to "Moonshot AI",
        "moonshot_cn" to "Moonshot CN",
        "xiaomi" to "Xiaomi",
        "silicon_flow" to "SiliconFlow",
        "qwen" to "Qwen",
        "qwen_portal" to "Qwen Portal",
        "minimax_global" to "MiniMax Global",
        "minimax_cn" to "MiniMax CN",
        "openrouter" to "OpenRouter",
        "lm_studio" to "LM Studio",
        "groq" to "Groq",
        "x_ai" to "xAI",
        "mistral_ai" to "Mistral AI",
        "perplexity" to "Perplexity",
        "volcengine" to "VolcEngine",
        "chatglm" to "ChatGLM",
        "copilot" to "GitHub Copilot",
        "cohere" to "Cohere",
        "together" to "Together AI",
        "venice" to "Venice AI",
        "hyperbolic" to "Hyperbolic",
        "llamafile" to "Llamafile",
        "baidu" to "Baidu (文心一言 / 千帆)",
        "tencent" to "Tencent Hunyuan (腾讯混元)",
        "stepfun" to "StepFun (阶跃星辰)",
        "lingyiwanwu" to "01.AI (零一万物)",
        "cerebras" to "Cerebras",
        "amazon_bedrock" to "Amazon Bedrock",
        "cloudflare_workers_ai" to "Cloudflare Workers AI",
        "huggingface" to "Hugging Face",
        "nvidia_nim" to "NVIDIA NIM",
        "fireworks" to "Fireworks AI",
        "deepinfra" to "DeepInfra",
        "novita" to "Novita AI",
        "anyscale" to "Anyscale",
        "baseten" to "Baseten",
        "databricks" to "Databricks",
        "friendliai" to "FriendliAI",
        "vllm" to "vLLM",
        "laya" to "Laya",
        "open_ai_compatible" to "OpenAI Compatible",
    )

    fun descriptorForBuiltinLlm(provider: LlmProvider): LlmProviderDescriptor =
        LlmProviderDescriptor(
            id = provider.id,
            aliases = provider.aliases,
            category = LlmProviderCategory.LLM,
            displayName = DISPLAY_NAMES[provider.id] ?: provider.id,
            strategy = provider.strategy,
            defaultApiHost = provider.apiHost,
            defaultApiPath = provider.apiPath,
            defaultApiVersion = provider.apiVersion,
            apiHostPlaceholder = provider.apiHost,
            supportsModelListing = provider.id !in NO_MODEL_LISTING_IDS,
            requiresApiKey = provider.id !in KEYLESS_LLM_IDS,
            editableApiHost = provider.id !in NON_EDITABLE_HOST_IDS,
            supportsRegion = provider.id in REGION_LLM_IDS,
            requiresAppId = false,
            isCustom = false,
        )

    fun descriptorForCustom(custom: LlmCustomProvider): LlmProviderDescriptor {
        val strategy = custom.strategy
        return LlmProviderDescriptor(
            id = custom.id,
            category = LlmProviderCategory.LLM,
            displayName = custom.name,
            strategy = strategy.wireValue,
            defaultApiHost = "",
            defaultApiPath = when (strategy) {
                LlmCustomProviderStrategy.OPENAI_RESPONSES -> "/v1/responses"
                LlmCustomProviderStrategy.OPENAI_COMPATIBLE -> "/v1/chat/completions"
                else -> null
            },
            supportsModelListing = strategy != LlmCustomProviderStrategy.ANTHROPIC,
            requiresApiKey = true,
            editableApiHost = true,
            isCustom = true,
        )
    }

    fun buildCatalog(
        builtinProviders: List<LlmProvider>,
        customProviders: Map<String, LlmCustomProvider> = emptyMap(),
    ): List<LlmProviderDescriptor> {
        val remoteLlm = builtinProviders
            .filterNot { it.id.equals("local", ignoreCase = true) }
            .map(::descriptorForBuiltinLlm)
        val custom = customProviders.values
            .sortedBy { it.createdAt }
            .map(::descriptorForCustom)
        return remoteLlm + TRANSLATION_ONLY_DESCRIPTORS + custom
    }

    fun findDescriptor(
        providerId: String,
        builtinProviders: List<LlmProvider>,
        customProviders: Map<String, LlmCustomProvider> = emptyMap(),
    ): LlmProviderDescriptor? {
        val normalized = providerId.trim()
        if (normalized.isEmpty()) return null
        TRANSLATION_ONLY_DESCRIPTORS.firstOrNull { it.id == normalized }?.let { return it }
        customProviders[normalized]?.let { return descriptorForCustom(it) }
        builtinProviders
            .filterNot { it.id.equals("local", ignoreCase = true) }
            .firstOrNull {
                it.id == normalized || normalized in it.aliases
            }?.let { return descriptorForBuiltinLlm(it) }
        return null
    }

    fun isTranslationOnlyProvider(providerId: String): Boolean =
        TRANSLATION_ONLY_DESCRIPTORS.any { it.id == providerId }

    fun createDefaultProviderSetting(descriptor: LlmProviderDescriptor): LlmProviderSetting =
        LlmProviderSetting(
            apiHost = descriptor.defaultApiHost,
            apiPath = descriptor.defaultApiPath,
            apiVersion = descriptor.defaultApiVersion,
            appId = if (descriptor.requiresAppId) "" else null,
            apiRegion = if (descriptor.supportsRegion) "" else null,
        )

    fun defaultModelForProvider(providerId: String, settings: LlmServiceSettings): String {
        settings.modelsForProvider(providerId).firstOrNull()?.model?.takeIf { it.isNotBlank() }?.let {
            return it
        }
        return if (isTranslationOnlyProvider(providerId)) {
            providerId
        } else {
            ""
        }
    }
}

object LlmModelCapabilities {
    private fun coreModelName(model: String): String {
        val lower = model.trim().lowercase()
        return lower.substringAfterLast('/').replace('.', '-')
    }

    fun supportsReasoning(entry: LlmModelEntry?): Boolean {
        if (entry == null) return false
        val modelName = entry.model.trim()
        if (modelName.isEmpty()) return false
        entry.metadata?.supportsReasoning?.let { return it }
        if (LlmProviderCatalog.isTranslationOnlyProvider(entry.provider)) return false
        val core = coreModelName(modelName)
        return core.startsWith("o1") ||
            core.startsWith("o3") ||
            core.startsWith("o4") ||
            core.startsWith("gpt-5") ||
            core.startsWith("gpt-6") ||
            core.contains("deepseek-reasoner") ||
            core.contains("deepseek-r1") ||
            core.contains("claude-3-7") ||
            core.contains("claude-opus-5") ||
            core.contains("claude-5") ||
            core.contains("claude-sonnet-5") ||
            core.contains("claude-fable-5") ||
            core.contains("claude-sonnet-4") ||
            core.contains("claude-opus-4") ||
            core.contains("claude-4") ||
            core.contains("gemini-2-5") ||
            core.contains("gemini-3") ||
            core.contains("gemma-4") ||
            core.contains("qwq") ||
            core.contains("qwen3") ||
            core.contains("qwen-3") ||
            core.contains("thinking") ||
            core.contains("reasoner")
    }

    fun supportsTemperature(entry: LlmModelEntry?): Boolean {
        if (entry == null) return false
        val modelName = entry.model.trim()
        if (modelName.isEmpty()) return false
        entry.metadata?.supportsTemperature?.let { return it }
        if (LlmProviderCatalog.isTranslationOnlyProvider(entry.provider)) return false
        val core = coreModelName(modelName)
        return !(
            core.startsWith("o1") ||
                core.startsWith("o3") ||
                core.startsWith("o4") ||
                core.startsWith("gpt-5") ||
                core.startsWith("gpt-6") ||
                core.contains("deepseek-reasoner") ||
                core.contains("deepseek-r1") ||
                core.contains("claude-opus-5") ||
                core.contains("claude-5") ||
                core.contains("claude-sonnet-5") ||
                core.contains("claude-fable-5") ||
                core.contains("claude-sonnet-4-6") ||
                core.contains("claude-opus-4-6") ||
                core.contains("claude-3-7") ||
                core.contains("claude-4-5") ||
                core.contains("qwq") ||
                core.contains("reasoner")
            )
    }

    fun supportedReasoningLevels(entry: LlmModelEntry?): List<LlmReasoningLevel> {
        val mode = entry?.metadata?.reasoningMode
        val modeLevels = mode?.supportedLevels
            ?.takeIf { mode.type == "effort" || mode.type == "hybrid" }
            ?.mapNotNull { LlmReasoningLevel.fromWire(it) }
            .orEmpty()
        if (modeLevels.isNotEmpty()) return modeLevels

        val metaLevels = entry?.metadata?.supportedThinkingLevels
            ?.mapNotNull { LlmReasoningLevel.fromWire(it) }
            .orEmpty()
        if (metaLevels.isNotEmpty()) return metaLevels

        val core = coreModelName(entry?.model.orEmpty())
        return when {
            core.contains("claude-opus-5") ||
                core.contains("claude-5") ||
                core.contains("claude-sonnet-5") ||
                core.contains("claude-fable-5") ||
                core.contains("claude-sonnet-4-6") ||
                core.contains("claude-opus-4-6") ||
                core.contains("qwen3") ||
                core.contains("qwen-3") -> listOf(
                LlmReasoningLevel.LOW,
                LlmReasoningLevel.MEDIUM,
                LlmReasoningLevel.HIGH,
                LlmReasoningLevel.XHIGH,
                LlmReasoningLevel.MAX,
            )
            core.contains("claude-3-7") ||
                core.contains("claude-sonnet-4-5") ||
                core.contains("claude-opus-4-5") ||
                core.contains("gemini-2-5") ||
                core.contains("gemini-3") -> listOf(
                LlmReasoningLevel.MINIMAL,
                LlmReasoningLevel.LOW,
                LlmReasoningLevel.MEDIUM,
                LlmReasoningLevel.HIGH,
                LlmReasoningLevel.XHIGH,
                LlmReasoningLevel.MAX,
            )
            core.startsWith("o1") || core.startsWith("o3") || core.startsWith("o4") -> listOf(
                LlmReasoningLevel.LOW,
                LlmReasoningLevel.MEDIUM,
                LlmReasoningLevel.HIGH,
            )
            else -> listOf(
                LlmReasoningLevel.LOW,
                LlmReasoningLevel.MEDIUM,
                LlmReasoningLevel.HIGH,
                LlmReasoningLevel.XHIGH,
                LlmReasoningLevel.MAX,
            )
        }
    }

    fun defaultReasoningLevel(entry: LlmModelEntry?): String {
        val modeDefault = LlmReasoningLevel.fromWire(entry?.metadata?.reasoningMode?.defaultLevel)?.wireValue
        val supported = supportedReasoningLevels(entry)
        if (modeDefault != null && supported.any { it.wireValue == modeDefault }) {
            return modeDefault
        }
        return (supported.firstOrNull { it == LlmReasoningLevel.MEDIUM }
            ?: supported.getOrNull(1)
            ?: supported.firstOrNull()
            ?: LlmReasoningLevel.MEDIUM).wireValue
    }
}
