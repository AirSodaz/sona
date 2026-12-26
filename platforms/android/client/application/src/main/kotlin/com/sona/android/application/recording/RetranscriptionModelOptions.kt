package com.sona.android.application.recording

data class AudioTranscriptionOptions(
    val language: String = "auto",
    val enableItn: Boolean = true,
    val speakerDiarization: Boolean? = null,
)

enum class SpeakerDiarizationUnavailableReason {
    LOCAL_MODELS_MISSING,
    STATUS_UNAVAILABLE,
}

data class RetranscriptionModelOption(
    val key: String,
    val engine: AudioImportEngine,
    val displayName: String,
    val providerLabel: String? = null,
    val isOnline: Boolean,
    val isDefault: Boolean,
    val languages: List<String> = emptyList(),
    val languageMode: LanguageMode = LanguageMode.AUTO,
    val supportsItn: Boolean = true,
    val supportsSpeakerDiarization: Boolean = false,
    val defaultSpeakerDiarization: Boolean = false,
    val speakerDiarizationUnavailableReason: SpeakerDiarizationUnavailableReason? = null,
)

private val DIARIZATION_SUPPORTED_PROVIDERS = setOf(
    "volcengine-doubao",
    "deepgram",
    "assemblyai",
    "elevenlabs",
    "openai-whisper",
    "azure-speech",
    "gladia",
    "revai",
)

fun providerSupportsSpeakerDiarization(providerId: String): Boolean =
    (OnlineAsrProviderIds.normalizeLegacyId(providerId) ?: providerId) in DIARIZATION_SUPPORTED_PROVIDERS

fun buildRetranscriptionModelOptions(
    settings: RecognitionSettings,
    credentials: BatchCredentialConfiguration,
    providers: List<OnlineAsrProviderDescriptor>,
    configsByProvider: Map<String, OnlineAsrProviderConfig>,
    localModelLanguageInfo: (String) -> Pair<List<String>, LanguageMode> = { emptyList<String>() to LanguageMode.AUTO },
    localSpeakerReady: Boolean = false,
    defaultLocalSpeakerEnabled: Boolean = false,
    localSpeakerStatusUnavailable: Boolean = false,
    localModelReady: (String) -> Boolean = { true },
): List<RetranscriptionModelOption> {
    val defaultSelection = settings.batchSelection
    val options = mutableListOf<RetranscriptionModelOption>()

    for (model in settings.installedModels) {
        if (!model.supports(AsrMode.BATCH)) continue
        if (!localModelReady(model.id)) continue
        val isDefault = defaultSelection is AsrModelSelection.Local && defaultSelection.modelId == model.id
        val (languages, languageMode) = localModelLanguageInfo(model.id)
        options += RetranscriptionModelOption(
            key = "local::${model.id}",
            engine = AudioImportEngine.Local(model.id),
            displayName = model.displayName,
            isOnline = false,
            isDefault = isDefault,
            languages = languages,
            languageMode = languageMode,
            supportsItn = true,
            supportsSpeakerDiarization = localSpeakerReady,
            defaultSpeakerDiarization = localSpeakerReady && defaultLocalSpeakerEnabled,
            speakerDiarizationUnavailableReason = when {
                localSpeakerReady -> null
                localSpeakerStatusUnavailable -> SpeakerDiarizationUnavailableReason.STATUS_UNAVAILABLE
                else -> SpeakerDiarizationUnavailableReason.LOCAL_MODELS_MISSING
            },
        )
    }

    for (provider in providers) {
        if (!provider.supports(AsrMode.BATCH)) continue
        val hasApiKey = credentials.statusFor(provider.id) == CredentialStatus.CONFIGURED
        if (!hasApiKey) continue
        val config = configsByProvider[provider.id] ?: OnlineAsrProviderConfig()
        val addedModelIds = config.resolvedAddedModels(provider, hasApiKey = true)
        val batchModels = provider.models.filter { it.supports(AsrMode.BATCH) }
        val activeModels = batchModels.filter { model ->
            model.id in addedModelIds ||
                (defaultSelection is AsrModelSelection.Online &&
                    defaultSelection.providerId == provider.id &&
                    (defaultSelection.modelId == model.id ||
                        (defaultSelection.modelId == null && model.isDefault)))
        }
        val supportsDiarization = providerSupportsSpeakerDiarization(provider.id) ||
            provider.fields.any { it.name == "speakerDiarization" }
        val defaultDiarization = supportsDiarization &&
            (config.speakerDiarization ?: provider.defaultSpeakerDiarization ?: true)

        if (activeModels.isEmpty()) {
            val isDefault = defaultSelection is AsrModelSelection.Online &&
                defaultSelection.providerId == provider.id &&
                defaultSelection.modelId == null
            options += RetranscriptionModelOption(
                key = "online::${provider.id}",
                engine = AudioImportEngine.Online(provider.id, null),
                displayName = provider.modelName,
                providerLabel = provider.id,
                isOnline = true,
                isDefault = isDefault,
                languages = provider.languages,
                languageMode = provider.languageMode,
                supportsItn = true,
                supportsSpeakerDiarization = supportsDiarization,
                defaultSpeakerDiarization = defaultDiarization,
            )
        } else {
            for (model in activeModels) {
                val isDefault = defaultSelection is AsrModelSelection.Online &&
                    defaultSelection.providerId == provider.id &&
                    (defaultSelection.modelId == model.id ||
                        (defaultSelection.modelId == null && model.isDefault))
                val resolvedModelId = model.id
                options += RetranscriptionModelOption(
                    key = "online::${provider.id}::$resolvedModelId",
                    engine = AudioImportEngine.Online(provider.id, resolvedModelId),
                    displayName = model.name,
                    providerLabel = provider.id,
                    isOnline = true,
                    isDefault = isDefault,
                    languages = provider.languages,
                    languageMode = provider.languageMode,
                    supportsItn = true,
                    supportsSpeakerDiarization = supportsDiarization,
                    defaultSpeakerDiarization = defaultDiarization,
                )
            }
        }
    }

    return options
}

fun coerceRetranscriptionLanguage(option: RetranscriptionModelOption?, current: String): String {
    if (option == null) return "auto"
    return when (option.languageMode) {
        LanguageMode.FIXED -> option.languages.firstOrNull() ?: "auto"
        LanguageMode.AUTO, LanguageMode.NONE -> "auto"
        LanguageMode.SELECTABLE -> {
            val normalized = current.trim()
            if (normalized.isEmpty() || normalized.equals("auto", ignoreCase = true)) {
                "auto"
            } else {
                option.languages.firstOrNull { it.equals(normalized, ignoreCase = true) } ?: "auto"
            }
        }
    }
}
