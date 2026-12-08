package com.sona.android.adapters.uniffi.llm

import com.sona.android.application.llm.LlmConfig
import com.sona.android.application.llm.LlmConfigurationPort
import com.sona.android.application.llm.LlmDiscoveredModel
import com.sona.android.application.llm.LlmFailureCategory
import com.sona.android.application.llm.LlmModelMetadata
import com.sona.android.application.llm.LlmProviderCatalog
import com.sona.android.application.llm.LlmProviderSetting
import com.sona.android.application.llm.LlmReasoningMode
import com.sona.android.application.llm.LlmRuntimeCatalogPort
import com.sona.android.application.llm.LlmTaskException
import kotlin.system.measureTimeMillis
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import uniffi.sona_uniffi_bind.FfiLlmCapabilityPolicyV1
import uniffi.sona_uniffi_bind.FfiLlmCompletionOptionsV1
import uniffi.sona_uniffi_bind.FfiLlmCompletionRequestV1
import uniffi.sona_uniffi_bind.FfiLlmCompletionResponse
import uniffi.sona_uniffi_bind.FfiLlmConfig
import uniffi.sona_uniffi_bind.FfiLlmGenerateSourceV1
import uniffi.sona_uniffi_bind.FfiLlmModality
import uniffi.sona_uniffi_bind.FfiLlmModelSummary
import uniffi.sona_uniffi_bind.FfiLlmModelsRequestV1
import uniffi.sona_uniffi_bind.FfiLlmPromptCachePolicyV1
import uniffi.sona_uniffi_bind.FfiLlmReasoningMode
import uniffi.sona_uniffi_bind.FfiLlmResponseFormatV1
import uniffi.sona_uniffi_bind.FfiLlmThinkingLevel
import uniffi.sona_uniffi_bind.FfiSecret
import uniffi.sona_uniffi_bind.completeLlmV1
import uniffi.sona_uniffi_bind.describeLlmModelV1
import uniffi.sona_uniffi_bind.listLlmModelsV1

internal interface UniffiLlmRuntimeBindings {
    suspend fun listModels(request: FfiLlmModelsRequestV1): List<FfiLlmModelSummary>
    suspend fun describeModel(config: FfiLlmConfig): FfiLlmModelSummary?
    suspend fun complete(request: FfiLlmCompletionRequestV1): FfiLlmCompletionResponse
}

internal object GeneratedUniffiLlmRuntimeBindings : UniffiLlmRuntimeBindings {
    override suspend fun listModels(request: FfiLlmModelsRequestV1): List<FfiLlmModelSummary> =
        listLlmModelsV1(request)

    override suspend fun describeModel(config: FfiLlmConfig): FfiLlmModelSummary? =
        describeLlmModelV1(config)

    override suspend fun complete(request: FfiLlmCompletionRequestV1): FfiLlmCompletionResponse =
        completeLlmV1(request)
}

class UniffiLlmCatalogAdapter internal constructor(
    private val configurationPort: LlmConfigurationPort,
    private val bindings: UniffiLlmRuntimeBindings,
    private val secretFactory: (String) -> FfiSecret = { FfiSecret(it) },
) : LlmRuntimeCatalogPort {

    constructor(configurationPort: LlmConfigurationPort) : this(
        configurationPort = configurationPort,
        bindings = GeneratedUniffiLlmRuntimeBindings,
    )

    override suspend fun fetchProviderModels(
        providerId: String,
        setting: LlmProviderSetting,
        apiKey: String,
    ): List<LlmDiscoveredModel> = withContext(Dispatchers.IO) {
        val descriptor = resolveDescriptor(providerId)
        val baseUrl = effectiveBaseUrl(descriptor?.defaultApiHost, descriptor?.editableApiHost, setting.apiHost)
        val strategy = ffiStrategyFor(descriptor?.strategy ?: resolveLlmStrategy(providerId))
        runRuntimeCall {
            val request = FfiLlmModelsRequestV1(
                providerId = providerId,
                strategy = strategy,
                baseUrl = baseUrl,
                apiKey = secretFactory(apiKey),
            )
            try {
                bindings.listModels(request).map { summary ->
                    LlmDiscoveredModel(
                        model = summary.model,
                        metadata = summary.toMetadata(),
                    )
                }
            } finally {
                request.destroy()
            }
        }
    }

    override suspend fun describeModel(
        providerId: String,
        setting: LlmProviderSetting,
        model: String,
        apiKey: String,
    ): LlmModelMetadata? = withContext(Dispatchers.IO) {
        val ffiConfig = buildRuntimeConfig(providerId, setting, model, apiKey)
        runRuntimeCall {
            try {
                bindings.describeModel(ffiConfig)?.toMetadata()
            } finally {
                ffiConfig.destroy()
            }
        }
    }

    override suspend fun testProviderConnection(
        providerId: String,
        setting: LlmProviderSetting,
        model: String,
        apiKey: String,
    ): Long = withContext(Dispatchers.IO) {
        val trimmedModel = model.trim()
        if (trimmedModel.isEmpty()) {
            val descriptor = resolveDescriptor(providerId)
            if (descriptor?.supportsModelListing == true) {
                return@withContext measureTimeMillis {
                    fetchProviderModels(providerId, setting, apiKey)
                }
            }
            throw LlmTaskException(LlmFailureCategory.NOT_CONFIGURED)
        }
        val ffiConfig = buildRuntimeConfig(providerId, setting, trimmedModel, apiKey)
        val request = try {
            FfiLlmCompletionRequestV1(
                config = ffiConfig,
                systemPrompt = null,
                input = "Reply with OK.",
                options = FfiLlmCompletionOptionsV1(
                    temperature = 0.0f,
                    maxOutputTokens = 16uL,
                    reasoningEnabled = false,
                    reasoningLevel = null,
                    responseFormat = FfiLlmResponseFormatV1.Text,
                    promptCache = FfiLlmPromptCachePolicyV1.DISABLED,
                    capabilityPolicy = FfiLlmCapabilityPolicyV1.COMPATIBLE,
                ),
                source = FfiLlmGenerateSourceV1.CONNECTION_TEST,
            )
        } catch (error: Throwable) {
            ffiConfig.destroy()
            throw error
        }
        runRuntimeCall {
            try {
                measureTimeMillis {
                    bindings.complete(request)
                }
            } finally {
                request.destroy()
            }
        }
    }

    private suspend fun buildRuntimeConfig(
        providerId: String,
        setting: LlmProviderSetting,
        model: String,
        apiKey: String,
    ): FfiLlmConfig {
        val descriptor = resolveDescriptor(providerId)
        val settings = configurationPort.currentServiceSettings()
        val config = LlmConfig(
            providerId = providerId,
            strategy = descriptor?.strategy ?: resolveLlmStrategy(providerId),
            baseUrl = effectiveBaseUrl(descriptor?.defaultApiHost, descriptor?.editableApiHost, setting.apiHost),
            model = model,
            apiPath = setting.apiPath ?: descriptor?.defaultApiPath,
            apiVersion = setting.apiVersion ?: descriptor?.defaultApiVersion,
            configured = true,
            appId = setting.appId,
            apiRegion = setting.apiRegion,
            timeoutSeconds = settings.requestTimeoutSeconds.coerceIn(10, 600).toLong(),
        )
        return toFfiLlmConfig(config, apiKey, secretFactory)
    }

    private suspend fun resolveDescriptor(providerId: String) =
        LlmProviderCatalog.findDescriptor(
            providerId = providerId,
            builtinProviders = configurationPort.providers.first(),
            customProviders = configurationPort.currentServiceSettings().customProviders,
        )

    private fun effectiveBaseUrl(
        defaultHost: String?,
        editableHost: Boolean?,
        configuredHost: String,
    ): String = if (editableHost == false) {
        defaultHost.orEmpty()
    } else {
        configuredHost.trim().ifEmpty { defaultHost.orEmpty() }
    }

    private suspend fun <T> runRuntimeCall(block: suspend () -> T): T = try {
        block()
    } catch (error: CancellationException) {
        throw error
    } catch (error: LlmTaskException) {
        throw error
    } catch (error: Throwable) {
        throw LlmTaskException(mapLlmFailure(error), error)
    }
}

private fun FfiLlmModelSummary.toMetadata(): LlmModelMetadata = LlmModelMetadata(
    displayName = displayName,
    inputPrice = inputPrice,
    outputPrice = outputPrice,
    cacheReadPrice = cacheReadPrice,
    cacheWritePrice = cacheWritePrice,
    contextWindow = contextWindow?.toLong(),
    maxOutputTokens = maxOutputTokens?.toLong(),
    knowledgeCutoff = knowledgeCutoff,
    releaseDate = releaseDate,
    lastUpdated = lastUpdated,
    supportsMultimodal = supportsMultimodal,
    supportsTools = supportsTools,
    supportsReasoning = supportsReasoning,
    supportsStructuredOutput = supportsStructuredOutput,
    supportsPromptCaching = supportsPromptCaching,
    supportsTemperature = supportsTemperature,
    reasoningMode = reasoningMode?.toApplication(),
    tokenLimitKey = tokenLimitKey,
    supportedThinkingLevels = supportedThinkingLevels
        .mapNotNull { it.toEffortWireOrNull() }
        .takeIf { it.isNotEmpty() },
    inputModalities = inputModalities
        .map { it.toWireValue() }
        .takeIf { it.isNotEmpty() },
    outputModalities = outputModalities
        .map { it.toWireValue() }
        .takeIf { it.isNotEmpty() },
)

private fun FfiLlmModality.toWireValue(): String = when (this) {
    FfiLlmModality.TEXT -> "text"
    FfiLlmModality.IMAGE -> "image"
    FfiLlmModality.AUDIO -> "audio"
    FfiLlmModality.VIDEO -> "video"
    FfiLlmModality.PDF -> "pdf"
}

private fun FfiLlmThinkingLevel.toEffortWireOrNull(): String? = when (this) {
    FfiLlmThinkingLevel.Minimal -> "minimal"
    FfiLlmThinkingLevel.Low -> "low"
    FfiLlmThinkingLevel.Medium -> "medium"
    FfiLlmThinkingLevel.High -> "high"
    FfiLlmThinkingLevel.Xhigh -> "xhigh"
    FfiLlmThinkingLevel.Max -> "max"
    FfiLlmThinkingLevel.None,
    FfiLlmThinkingLevel.Auto,
    is FfiLlmThinkingLevel.Budget,
    -> null
}

private fun FfiLlmReasoningMode.toApplication(): LlmReasoningMode = when (this) {
    FfiLlmReasoningMode.None -> LlmReasoningMode(type = "none")
    is FfiLlmReasoningMode.Effort -> LlmReasoningMode(
        type = "effort",
        supportedLevels = supportedLevels.mapNotNull { it.toEffortWireOrNull() },
    )
    is FfiLlmReasoningMode.Budget -> LlmReasoningMode(
        type = "budget",
        defaultBudget = defaultBudget.toInt(),
        minBudget = minBudget.toInt(),
        maxBudget = maxBudget.toInt(),
    )
    is FfiLlmReasoningMode.Hybrid -> LlmReasoningMode(
        type = "hybrid",
        defaultBudget = defaultBudget.toInt(),
        supportedLevels = supportedLevels.mapNotNull { it.toEffortWireOrNull() },
    )
}
