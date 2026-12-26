package com.sona.android.adapters.uniffi.config

import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.LegacyAndroidSettingsSnapshot
import com.sona.android.application.settings.LegacyAndroidSettingsSource
import com.sona.android.application.settings.LegacyAppearanceSettingsPatch
import com.sona.android.application.settings.LegacyGeneralSettingsPatch
import com.sona.android.application.settings.ThemeMode
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import uniffi.sona_uniffi_bind.loadDeviceConfigJson
import uniffi.sona_uniffi_bind.loadPortableConfigJson
import uniffi.sona_uniffi_bind.patchDeviceConfigJson
import uniffi.sona_uniffi_bind.patchPortableConfigJson
import uniffi.sona_uniffi_bind.saveDeviceConfigJson
import uniffi.sona_uniffi_bind.savePortableConfigJson

internal interface UniffiLayeredConfigBindings {
    fun loadPortableJson(appDataDir: String): String
    fun savePortableJson(appDataDir: String, configJson: String): String
    fun patchPortableJson(appDataDir: String, patchJson: String): String
    fun loadDeviceJson(appDataDir: String): String
    fun saveDeviceJson(appDataDir: String, configJson: String): String
    fun patchDeviceJson(appDataDir: String, patchJson: String): String
}

internal object GeneratedUniffiLayeredConfigBindings : UniffiLayeredConfigBindings {
    override fun loadPortableJson(appDataDir: String): String = loadPortableConfigJson(appDataDir)
    override fun savePortableJson(appDataDir: String, configJson: String): String =
        savePortableConfigJson(appDataDir, configJson)
    override fun patchPortableJson(appDataDir: String, patchJson: String): String =
        patchPortableConfigJson(appDataDir, patchJson)
    override fun loadDeviceJson(appDataDir: String): String = loadDeviceConfigJson(appDataDir)
    override fun saveDeviceJson(appDataDir: String, configJson: String): String =
        saveDeviceConfigJson(appDataDir, configJson)
    override fun patchDeviceJson(appDataDir: String, patchJson: String): String =
        patchDeviceConfigJson(appDataDir, patchJson)
}

data class AsrProvidersPortableDto(
    val online: Map<String, JsonObject> = emptyMap(),
) {
    fun toJsonObject(): JsonObject = buildJsonObject {
        put(
            "online",
            buildJsonObject {
                online.forEach { (id, obj) -> put(id, obj) }
            },
        )
    }

    companion object {
        fun fromJsonObject(obj: JsonObject?): AsrProvidersPortableDto {
            val onlineObj = obj?.get("online") as? JsonObject ?: return AsrProvidersPortableDto()
            val mapped = buildMap {
                onlineObj.forEach { (id, element) ->
                    val entry = element as? JsonObject
                    if (entry != null) put(id, entry)
                }
            }
            return AsrProvidersPortableDto(online = mapped)
        }
    }
}

data class TextProcessingPortableDto(
    val summaryEnabled: Boolean = true,
    val summaryTemplateId: String = "general",
    val polishPresetId: String = "clean",
    val polishKeywords: String = "",
    val polishContext: String? = null,
    val polishScenario: String? = null,
) {
    fun toJsonObject(): JsonObject = buildJsonObject {
        put("summaryEnabled", summaryEnabled)
        put("summaryTemplateId", summaryTemplateId)
        put("polishPresetId", polishPresetId)
        put("polishKeywords", polishKeywords)
        polishContext?.let { put("polishContext", it) }
        polishScenario?.let { put("polishScenario", it) }
    }

    companion object {
        fun fromJsonObject(obj: JsonObject?): TextProcessingPortableDto {
            if (obj == null) return TextProcessingPortableDto()
            return TextProcessingPortableDto(
                summaryEnabled = obj["summaryEnabled"]?.jsonPrimitive?.booleanOrNull ?: true,
                summaryTemplateId = obj["summaryTemplateId"]?.jsonPrimitive?.contentOrNull ?: "general",
                polishPresetId = obj["polishPresetId"]?.jsonPrimitive?.contentOrNull ?: "clean",
                polishKeywords = obj["polishKeywords"]?.jsonPrimitive?.contentOrNull ?: "",
                polishContext = obj["polishContext"]?.let { if (it is JsonNull) null else it.jsonPrimitive.contentOrNull },
                polishScenario = obj["polishScenario"]?.let { if (it is JsonNull) null else it.jsonPrimitive.contentOrNull },
            )
        }
    }
}

data class PortableConfigDto(
    val asrProviders: AsrProvidersPortableDto = AsrProvidersPortableDto(),
    val llmCatalog: JsonObject = buildJsonObject {},
    val textProcessing: TextProcessingPortableDto = TextProcessingPortableDto(),
    val mediaServers: JsonObject = buildJsonObject {},
    val dictionaryContent: String = "",
) {
    fun toJsonObject(): JsonObject = buildJsonObject {
        put("asrProviders", asrProviders.toJsonObject())
        put("llmCatalog", llmCatalog)
        put("textProcessing", textProcessing.toJsonObject())
        put("mediaServers", mediaServers)
        put("dictionaryContent", dictionaryContent)
    }

    companion object {
        fun fromJsonObject(obj: JsonObject): PortableConfigDto = PortableConfigDto(
            asrProviders = AsrProvidersPortableDto.fromJsonObject(obj["asrProviders"] as? JsonObject),
            llmCatalog = (obj["llmCatalog"] as? JsonObject) ?: buildJsonObject {},
            textProcessing = TextProcessingPortableDto.fromJsonObject(obj["textProcessing"] as? JsonObject),
            mediaServers = (obj["mediaServers"] as? JsonObject) ?: buildJsonObject {},
            dictionaryContent = obj["dictionaryContent"]?.let {
                if (it is JsonNull) "" else it.jsonPrimitive.contentOrNull.orEmpty()
            }.orEmpty(),
        )
    }
}

data class GeneralDeviceDto(
    val appLanguage: String = "auto",
    val theme: String = "auto",
    val autoCheckUpdates: Boolean = true,
    val autoDownloadUpdates: Boolean = true,
    val logLevel: String = "info",
) {
    fun toJsonObject(): JsonObject = buildJsonObject {
        put("appLanguage", appLanguage)
        put("theme", theme)
        put("autoCheckUpdates", autoCheckUpdates)
        put("autoDownloadUpdates", autoDownloadUpdates)
        put("logLevel", logLevel)
    }

    companion object {
        fun fromJsonObject(obj: JsonObject?): GeneralDeviceDto {
            if (obj == null) return GeneralDeviceDto()
            return GeneralDeviceDto(
                appLanguage = obj["appLanguage"]?.jsonPrimitive?.contentOrNull ?: "auto",
                theme = obj["theme"]?.jsonPrimitive?.contentOrNull ?: "auto",
                autoCheckUpdates = obj["autoCheckUpdates"]?.jsonPrimitive?.booleanOrNull ?: true,
                autoDownloadUpdates = obj["autoDownloadUpdates"]?.jsonPrimitive?.booleanOrNull ?: true,
                logLevel = obj["logLevel"]?.jsonPrimitive?.contentOrNull ?: "info",
            )
        }
    }
}

data class NetworkDeviceDto(
    val networkProxy: JsonObject = buildJsonObject {},
    val githubMirror: String = "auto",
    val githubCustomMirrorUrl: String = "",
    val huggingfaceMirror: String = "auto",
    val huggingfaceCustomMirrorUrl: String = "",
    val meteredDownloadPolicy: String = "ask",
) {
    fun toJsonObject(): JsonObject = buildJsonObject {
        put("networkProxy", networkProxy)
        put("githubMirror", githubMirror)
        put("githubCustomMirrorUrl", githubCustomMirrorUrl)
        put("huggingfaceMirror", huggingfaceMirror)
        put("huggingfaceCustomMirrorUrl", huggingfaceCustomMirrorUrl)
        put("meteredDownloadPolicy", meteredDownloadPolicy)
    }

    companion object {
        fun fromJsonObject(obj: JsonObject?): NetworkDeviceDto {
            if (obj == null) return NetworkDeviceDto()
            return NetworkDeviceDto(
                networkProxy = (obj["networkProxy"] as? JsonObject) ?: buildJsonObject {},
                githubMirror = obj["githubMirror"]?.jsonPrimitive?.contentOrNull ?: "auto",
                githubCustomMirrorUrl = obj["githubCustomMirrorUrl"]?.jsonPrimitive?.contentOrNull ?: "",
                huggingfaceMirror = obj["huggingfaceMirror"]?.jsonPrimitive?.contentOrNull ?: "auto",
                huggingfaceCustomMirrorUrl = obj["huggingfaceCustomMirrorUrl"]?.jsonPrimitive?.contentOrNull ?: "",
                meteredDownloadPolicy = obj["meteredDownloadPolicy"]?.jsonPrimitive?.contentOrNull ?: "ask",
            )
        }
    }
}

data class TranscriptionDeviceDto(
    val language: String = "auto",
    val liveLanguage: String? = null,
    val batchLanguage: String = "auto",
    val enableTimeline: Boolean = false,
    val enableITN: Boolean = true,
    val batchVadEnabled: Boolean = true,
    val liveVadBufferSize: Double = 5.0,
    val batchVadBufferSize: Double = 5.0,
    val maxConcurrent: Long = 2,
    val translationLanguage: String = "zh",
    val llmRequestTimeoutSeconds: Double? = null,
) {
    fun toJsonObject(): JsonObject = buildJsonObject {
        put("language", language)
        liveLanguage?.let { put("liveLanguage", it) }
        put("batchLanguage", batchLanguage)
        put("enableTimeline", enableTimeline)
        put("enableITN", enableITN)
        put("batchVadEnabled", batchVadEnabled)
        put("liveVadBufferSize", liveVadBufferSize)
        put("batchVadBufferSize", batchVadBufferSize)
        put("maxConcurrent", maxConcurrent)
        put("translationLanguage", translationLanguage)
        llmRequestTimeoutSeconds?.let { put("llmRequestTimeoutSeconds", it) }
    }

    companion object {
        fun fromJsonObject(obj: JsonObject?): TranscriptionDeviceDto {
            if (obj == null) return TranscriptionDeviceDto()
            val itnElement = obj["enableITN"] ?: obj["enableItn"]
            return TranscriptionDeviceDto(
                language = obj["language"]?.jsonPrimitive?.contentOrNull ?: "auto",
                liveLanguage = obj["liveLanguage"]?.let { if (it is JsonNull) null else it.jsonPrimitive.contentOrNull },
                batchLanguage = obj["batchLanguage"]?.jsonPrimitive?.contentOrNull ?: "auto",
                enableTimeline = obj["enableTimeline"]?.jsonPrimitive?.booleanOrNull ?: false,
                enableITN = itnElement?.jsonPrimitive?.booleanOrNull ?: true,
                batchVadEnabled = obj["batchVadEnabled"]?.jsonPrimitive?.booleanOrNull ?: true,
                liveVadBufferSize = obj["liveVadBufferSize"]?.jsonPrimitive?.doubleOrNull ?: 5.0,
                batchVadBufferSize = obj["batchVadBufferSize"]?.jsonPrimitive?.doubleOrNull ?: 5.0,
                maxConcurrent = obj["maxConcurrent"]?.jsonPrimitive?.longOrNull ?: 2L,
                translationLanguage = obj["translationLanguage"]?.jsonPrimitive?.contentOrNull ?: "zh",
                llmRequestTimeoutSeconds = obj["llmRequestTimeoutSeconds"]?.let {
                    if (it is JsonNull) null else it.jsonPrimitive.doubleOrNull
                },
            )
        }
    }
}

data class AsrModelSelectionDto(
    val engine: String = "local",
    val mode: String = "streaming",
    val modelId: String? = null,
    val modelPath: String = "",
    val providerId: String? = null,
    val profileId: String? = null,
) {
    fun toJsonObject(): JsonObject = buildJsonObject {
        put("engine", engine)
        put("mode", mode)
        put("modelId", modelId?.let(::JsonPrimitive) ?: JsonNull)
        put("modelPath", modelPath)
        put("providerId", providerId?.let(::JsonPrimitive) ?: JsonNull)
        put("profileId", profileId?.let(::JsonPrimitive) ?: JsonNull)
    }

    companion object {
        fun fromJsonObject(
            obj: JsonObject?,
            defaultMode: String = "streaming",
        ): AsrModelSelectionDto {
            if (obj == null) return AsrModelSelectionDto(mode = defaultMode)
            return AsrModelSelectionDto(
                engine = obj["engine"]?.jsonPrimitive?.contentOrNull ?: "local",
                mode = obj["mode"]?.jsonPrimitive?.contentOrNull ?: defaultMode,
                modelId = obj["modelId"]?.let { if (it is JsonNull) null else it.jsonPrimitive.contentOrNull },
                modelPath = obj["modelPath"]?.let { if (it is JsonNull) "" else it.jsonPrimitive.contentOrNull.orEmpty() }.orEmpty(),
                providerId = obj["providerId"]?.let { if (it is JsonNull) null else it.jsonPrimitive.contentOrNull },
                profileId = obj["profileId"]?.let { if (it is JsonNull) null else it.jsonPrimitive.contentOrNull },
            )
        }
    }
}

data class AsrSelectionsDto(
    val live: AsrModelSelectionDto = AsrModelSelectionDto(engine = "local", mode = "streaming"),
    val caption: AsrModelSelectionDto = AsrModelSelectionDto(engine = "local", mode = "streaming"),
    val voiceTyping: AsrModelSelectionDto = AsrModelSelectionDto(engine = "local", mode = "streaming"),
    val batch: AsrModelSelectionDto = AsrModelSelectionDto(engine = "local", mode = "batch"),
) {
    fun toJsonObject(): JsonObject = buildJsonObject {
        put("live", live.toJsonObject())
        put("caption", caption.toJsonObject())
        put("voiceTyping", voiceTyping.toJsonObject())
        put("batch", batch.toJsonObject())
    }

    companion object {
        fun fromJsonObject(obj: JsonObject?): AsrSelectionsDto {
            if (obj == null) return AsrSelectionsDto()
            return AsrSelectionsDto(
                live = AsrModelSelectionDto.fromJsonObject(obj["live"] as? JsonObject, "streaming"),
                caption = AsrModelSelectionDto.fromJsonObject(obj["caption"] as? JsonObject, "streaming"),
                voiceTyping = AsrModelSelectionDto.fromJsonObject(obj["voiceTyping"] as? JsonObject, "streaming"),
                batch = AsrModelSelectionDto.fromJsonObject(obj["batch"] as? JsonObject, "batch"),
            )
        }
    }
}

data class EngineSelectionsDeviceDto(
    val asr: AsrSelectionsDto = AsrSelectionsDto(),
    val llmActiveProvider: String? = "google_translate_free",
    val llmSelections: JsonObject = buildJsonObject {},
) {
    fun toJsonObject(): JsonObject = buildJsonObject {
        put("asr", asr.toJsonObject())
        put("llmActiveProvider", llmActiveProvider?.let(::JsonPrimitive) ?: JsonNull)
        put("llmSelections", llmSelections)
    }

    companion object {
        fun fromJsonObject(obj: JsonObject?): EngineSelectionsDeviceDto {
            if (obj == null) return EngineSelectionsDeviceDto()
            return EngineSelectionsDeviceDto(
                asr = AsrSelectionsDto.fromJsonObject(obj["asr"] as? JsonObject),
                llmActiveProvider = if (obj.containsKey("llmActiveProvider")) {
                    obj["llmActiveProvider"]?.let {
                        if (it is JsonNull) null else it.jsonPrimitive.contentOrNull
                    }
                } else {
                    "google_translate_free"
                },
                llmSelections = (obj["llmSelections"] as? JsonObject) ?: buildJsonObject {},
            )
        }
    }
}

data class AndroidReadingPreferencesDto(
    val textSize: String = "standard",
    val lineSpacing: String = "comfortable",
    val showTimestamps: Boolean = true,
    val displayMode: String = "bilingual",
) {
    fun toJsonObject(): JsonObject = buildJsonObject {
        put("textSize", textSize)
        put("lineSpacing", lineSpacing)
        put("showTimestamps", showTimestamps)
        put("displayMode", displayMode)
    }

    companion object {
        fun fromJsonObject(obj: JsonObject?): AndroidReadingPreferencesDto {
            if (obj == null) return AndroidReadingPreferencesDto()
            return AndroidReadingPreferencesDto(
                textSize = obj["textSize"]?.jsonPrimitive?.contentOrNull ?: "standard",
                lineSpacing = obj["lineSpacing"]?.jsonPrimitive?.contentOrNull ?: "comfortable",
                showTimestamps = obj["showTimestamps"]?.jsonPrimitive?.booleanOrNull ?: true,
                displayMode = obj["displayMode"]?.jsonPrimitive?.contentOrNull ?: "bilingual",
            )
        }
    }
}

data class AndroidDeviceDto(
    val pureBlackDarkEnabled: Boolean = false,
    val colorSource: String = "preset",
    val palettePreset: String = "terracotta",
    val customSeedColorArgb: Int = 0xFF2B638B.toInt(),
    val paletteStyle: String = "tonal_spot",
    val contrastLevel: String = "standard",
    val readingPreferences: AndroidReadingPreferencesDto = AndroidReadingPreferencesDto(),
    val ignoredUpdateVersionCode: Int? = null,
    val historyAudioRetentionDays: Int? = null,
    val localModelRevision: Int = 0,
    val datastoreMigrationVersion: Int = 0,
) {
    fun toJsonObject(): JsonObject = buildJsonObject {
        put("pureBlackDarkEnabled", pureBlackDarkEnabled)
        put("colorSource", colorSource)
        put("palettePreset", palettePreset)
        put("customSeedColorArgb", customSeedColorArgb)
        put("paletteStyle", paletteStyle)
        put("contrastLevel", contrastLevel)
        put("readingPreferences", readingPreferences.toJsonObject())
        ignoredUpdateVersionCode?.let { put("ignoredUpdateVersionCode", it) }
        put("historyAudioRetentionDays", historyAudioRetentionDays?.let(::JsonPrimitive) ?: JsonNull)
        put("localModelRevision", localModelRevision)
        put("datastoreMigrationVersion", datastoreMigrationVersion)
    }

    companion object {
        fun fromJsonObject(obj: JsonObject?): AndroidDeviceDto {
            if (obj == null) return AndroidDeviceDto()
            return AndroidDeviceDto(
                pureBlackDarkEnabled = obj["pureBlackDarkEnabled"]?.jsonPrimitive?.booleanOrNull ?: false,
                colorSource = obj["colorSource"]?.jsonPrimitive?.contentOrNull ?: "preset",
                palettePreset = obj["palettePreset"]?.jsonPrimitive?.contentOrNull ?: "terracotta",
                customSeedColorArgb = obj["customSeedColorArgb"]?.jsonPrimitive?.intOrNull ?: 0xFF2B638B.toInt(),
                paletteStyle = obj["paletteStyle"]?.jsonPrimitive?.contentOrNull ?: "tonal_spot",
                contrastLevel = obj["contrastLevel"]?.jsonPrimitive?.contentOrNull ?: "standard",
                readingPreferences = AndroidReadingPreferencesDto.fromJsonObject(
                    obj["readingPreferences"] as? JsonObject,
                ),
                ignoredUpdateVersionCode = obj["ignoredUpdateVersionCode"]?.let {
                    if (it is JsonNull) null else it.jsonPrimitive.intOrNull
                },
                historyAudioRetentionDays = obj["historyAudioRetentionDays"]?.let {
                    if (it is JsonNull) null else it.jsonPrimitive.intOrNull
                },
                localModelRevision = obj["localModelRevision"]?.jsonPrimitive?.intOrNull ?: 0,
                datastoreMigrationVersion = obj["datastoreMigrationVersion"]?.jsonPrimitive?.intOrNull ?: 0,
            )
        }
    }
}

data class LocalModelsDeviceDto(
    val liveVadModelPath: String = "",
    val batchVadModelPath: String = "",
    val livePunctuationModelPath: String = "",
    val batchPunctuationModelPath: String = "",
    val liveSpeakerSegmentationModelPath: String = "",
    val liveSpeakerEmbeddingModelPath: String = "",
    val liveSpeakerDiarizationEnabled: Boolean = false,
    val batchSpeakerSegmentationModelPath: String = "",
    val batchSpeakerEmbeddingModelPath: String = "",
    val batchSpeakerDiarizationEnabled: Boolean = false,
    val speakerDiarizationSensitivity: String = "balanced",
) {
    fun toJsonObject(): JsonObject = buildJsonObject {
        put("liveVadModelPath", liveVadModelPath)
        put("batchVadModelPath", batchVadModelPath)
        put("livePunctuationModelPath", livePunctuationModelPath)
        put("batchPunctuationModelPath", batchPunctuationModelPath)
        put("liveSpeakerSegmentationModelPath", liveSpeakerSegmentationModelPath)
        put("liveSpeakerEmbeddingModelPath", liveSpeakerEmbeddingModelPath)
        put("liveSpeakerDiarizationEnabled", liveSpeakerDiarizationEnabled)
        put("batchSpeakerSegmentationModelPath", batchSpeakerSegmentationModelPath)
        put("batchSpeakerEmbeddingModelPath", batchSpeakerEmbeddingModelPath)
        put("batchSpeakerDiarizationEnabled", batchSpeakerDiarizationEnabled)
        put("speakerDiarizationSensitivity", speakerDiarizationSensitivity)
    }

    companion object {
        fun fromJsonObject(obj: JsonObject?): LocalModelsDeviceDto {
            if (obj == null) return LocalModelsDeviceDto()
            return LocalModelsDeviceDto(
                liveVadModelPath = obj["liveVadModelPath"]?.jsonPrimitive?.contentOrNull.orEmpty(),
                batchVadModelPath = obj["batchVadModelPath"]?.jsonPrimitive?.contentOrNull.orEmpty(),
                livePunctuationModelPath = obj["livePunctuationModelPath"]?.jsonPrimitive?.contentOrNull.orEmpty(),
                batchPunctuationModelPath = obj["batchPunctuationModelPath"]?.jsonPrimitive?.contentOrNull.orEmpty(),
                liveSpeakerSegmentationModelPath = obj["liveSpeakerSegmentationModelPath"]?.jsonPrimitive?.contentOrNull.orEmpty(),
                liveSpeakerEmbeddingModelPath = obj["liveSpeakerEmbeddingModelPath"]?.jsonPrimitive?.contentOrNull.orEmpty(),
                liveSpeakerDiarizationEnabled = obj["liveSpeakerDiarizationEnabled"]?.jsonPrimitive?.booleanOrNull ?: false,
                batchSpeakerSegmentationModelPath = obj["batchSpeakerSegmentationModelPath"]?.jsonPrimitive?.contentOrNull.orEmpty(),
                batchSpeakerEmbeddingModelPath = obj["batchSpeakerEmbeddingModelPath"]?.jsonPrimitive?.contentOrNull.orEmpty(),
                batchSpeakerDiarizationEnabled = obj["batchSpeakerDiarizationEnabled"]?.jsonPrimitive?.booleanOrNull ?: false,
                speakerDiarizationSensitivity = obj["speakerDiarizationSensitivity"]?.jsonPrimitive?.contentOrNull
                    ?.takeIf { it.isNotBlank() } ?: "balanced",
            )
        }
    }
}

data class DeviceConfigDto(
    val general: GeneralDeviceDto = GeneralDeviceDto(),
    val network: NetworkDeviceDto = NetworkDeviceDto(),
    val transcription: TranscriptionDeviceDto = TranscriptionDeviceDto(),
    val engineSelections: EngineSelectionsDeviceDto = EngineSelectionsDeviceDto(),
    val localModels: LocalModelsDeviceDto = LocalModelsDeviceDto(),
    val android: AndroidDeviceDto = AndroidDeviceDto(),
) {
    fun toJsonObject(): JsonObject = buildJsonObject {
        put("general", general.toJsonObject())
        put("network", network.toJsonObject())
        put("transcription", transcription.toJsonObject())
        put("engineSelections", engineSelections.toJsonObject())
        put("localModels", localModels.toJsonObject())
        put("android", android.toJsonObject())
    }

    companion object {
        fun fromJsonObject(obj: JsonObject): DeviceConfigDto = DeviceConfigDto(
            general = GeneralDeviceDto.fromJsonObject(obj["general"] as? JsonObject),
            network = NetworkDeviceDto.fromJsonObject(obj["network"] as? JsonObject),
            transcription = TranscriptionDeviceDto.fromJsonObject(obj["transcription"] as? JsonObject),
            engineSelections = EngineSelectionsDeviceDto.fromJsonObject(obj["engineSelections"] as? JsonObject),
            localModels = LocalModelsDeviceDto.fromJsonObject(obj["localModels"] as? JsonObject),
            android = AndroidDeviceDto.fromJsonObject(obj["android"] as? JsonObject),
        )
    }
}

/**
 * Strongly-typed layered configuration repository backed by UniFFI SQLite `config_portable`
 * and `config_device`, with one-time idempotent migration from legacy Android DataStores.
 */
class UniffiUnifiedConfigRepository internal constructor(
    private val appDataDir: String,
    private val onPortableLocalChange: () -> Unit,
    private val legacySettingsSource: LegacyAndroidSettingsSource?,
    private val defaultLogLevel: AppLogLevel,
    private val bindings: UniffiLayeredConfigBindings,
) {
    constructor(
        appDataDir: String,
        onPortableLocalChange: () -> Unit = {},
        legacySettingsSource: LegacyAndroidSettingsSource? = null,
        defaultLogLevel: AppLogLevel = AppLogLevel.INFO,
    ) : this(
        appDataDir = appDataDir,
        onPortableLocalChange = onPortableLocalChange,
        legacySettingsSource = legacySettingsSource,
        defaultLogLevel = defaultLogLevel,
        bindings = GeneratedUniffiLayeredConfigBindings,
    )

    private val mutex = Mutex()
    private val portableState = MutableStateFlow<PortableConfigDto?>(null)
    private val deviceState = MutableStateFlow<DeviceConfigDto?>(null)
    internal val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    val portableFlow: Flow<PortableConfigDto> = flow {
        ensurePortableLoaded()
        portableState.collect { value ->
            if (value != null) emit(value)
        }
    }

    val deviceFlow: Flow<DeviceConfigDto> = flow {
        ensureDeviceLoaded()
        deviceState.collect { value ->
            if (value != null) emit(value)
        }
    }

    suspend fun currentPortable(): PortableConfigDto = ensurePortableLoaded()

    suspend fun currentDevice(): DeviceConfigDto = ensureDeviceLoaded()

    suspend fun reload() {
        withContext(Dispatchers.IO) {
            mutex.withLock {
                reloadLocked()
            }
        }
    }

    internal suspend fun <T> withExclusiveAppConfigMutation(action: suspend () -> T): T =
        withContext(Dispatchers.IO) {
            mutex.withLock {
                action().also {
                    reloadLocked()
                }
            }
        }

    private suspend fun reloadLocked() {
        portableState.value = loadPortableFromBindingLocked()
        deviceState.value = loadAndMigrateDeviceLocked()
    }

    suspend fun patchPortable(patch: JsonObject): PortableConfigDto {
        val updated = withContext(Dispatchers.IO) {
            mutex.withLock {
                ensurePortableLoadedLocked()
                val raw = bindings.patchPortableJson(appDataDir, patch.toString())
                decodePortable(raw).also { portableState.value = it }
            }
        }
        onPortableLocalChange()
        return updated
    }

    suspend fun updatePortable(transform: (PortableConfigDto) -> JsonObject): PortableConfigDto {
        var didMutate = false
        val updated = withContext(Dispatchers.IO) {
            mutex.withLock {
                // Re-read portable and device: sync may have applied entries since the cache was filled,
                // and the transform patches whatever it sees.
                reloadLocked()
                val current = ensurePortableLoadedLocked()
                val patch = transform(current)
                if (patch.isEmpty()) {
                    return@withLock current
                }
                didMutate = true
                val raw = bindings.patchPortableJson(appDataDir, patch.toString())
                decodePortable(raw).also { portableState.value = it }
            }
        }
        if (didMutate) {
            onPortableLocalChange()
        }
        return updated
    }

    suspend fun updateLayered(
        transform: (PortableConfigDto, DeviceConfigDto) -> Pair<JsonObject?, JsonObject?>,
    ): Pair<PortableConfigDto, DeviceConfigDto> {
        var didMutatePortable = false
        val updated = withContext(Dispatchers.IO) {
            mutex.withLock {
                reloadLocked()
                val portable = ensurePortableLoadedLocked()
                val device = ensureDeviceLoadedLocked()
                val (portablePatch, devicePatch) = transform(portable, device)
                val nextDevice = if (devicePatch != null && !devicePatch.isEmpty()) {
                    val raw = bindings.patchDeviceJson(appDataDir, devicePatch.toString())
                    decodeDevice(raw).also { deviceState.value = it }
                } else {
                    device
                }
                val nextPortable = if (portablePatch != null && !portablePatch.isEmpty()) {
                    didMutatePortable = true
                    val raw = bindings.patchPortableJson(appDataDir, portablePatch.toString())
                    decodePortable(raw).also { portableState.value = it }
                } else {
                    portable
                }
                nextPortable to nextDevice
            }
        }
        if (didMutatePortable) {
            onPortableLocalChange()
        }
        return updated
    }

    suspend fun patchDevice(patch: JsonObject): DeviceConfigDto = withContext(Dispatchers.IO) {
        mutex.withLock {
            ensureDeviceLoadedLocked()
            val raw = bindings.patchDeviceJson(appDataDir, patch.toString())
            decodeDevice(raw).also { deviceState.value = it }
        }
    }

    suspend fun updateDevice(transform: (DeviceConfigDto) -> JsonObject): DeviceConfigDto =
        withContext(Dispatchers.IO) {
            mutex.withLock {
                reloadLocked()
                val current = ensureDeviceLoadedLocked()
                val patch = transform(current)
                if (patch.isEmpty()) {
                    return@withLock current
                }
                val raw = bindings.patchDeviceJson(appDataDir, patch.toString())
                decodeDevice(raw).also { deviceState.value = it }
            }
        }

    suspend fun updateDeviceAndroid(transform: (AndroidDeviceDto) -> AndroidDeviceDto): DeviceConfigDto =
        updateDevice { current ->
            val updatedAndroid = transform(current.android)
            if (updatedAndroid == current.android) {
                buildJsonObject {}
            } else {
                buildJsonObject {
                    put("android", updatedAndroid.toJsonObject())
                }
            }
        }

    private suspend fun ensurePortableLoaded(): PortableConfigDto {
        portableState.value?.let { return it }
        return withContext(Dispatchers.IO) {
            mutex.withLock {
                ensurePortableLoadedLocked()
            }
        }
    }

    private fun ensurePortableLoadedLocked(): PortableConfigDto {
        portableState.value?.let { return it }
        return loadPortableFromBindingLocked().also { portableState.value = it }
    }

    private suspend fun ensureDeviceLoaded(): DeviceConfigDto {
        deviceState.value?.let { return it }
        return withContext(Dispatchers.IO) {
            mutex.withLock {
                ensureDeviceLoadedLocked()
            }
        }
    }

    private suspend fun ensureDeviceLoadedLocked(): DeviceConfigDto {
        deviceState.value?.let { return it }
        return loadAndMigrateDeviceLocked().also { deviceState.value = it }
    }

    private fun loadPortableFromBindingLocked(): PortableConfigDto =
        decodePortable(bindings.loadPortableJson(appDataDir))

    private suspend fun loadAndMigrateDeviceLocked(): DeviceConfigDto {
        val loaded = decodeDevice(bindings.loadDeviceJson(appDataDir))
        if (loaded.android.datastoreMigrationVersion >= 1) {
            return loaded
        }
        val legacy = legacySettingsSource?.readIfPresent()
        val migrationPatch = buildLegacyMigrationPatch(loaded, legacy)
        val raw = bindings.patchDeviceJson(appDataDir, migrationPatch.toString())
        val migrated = decodeDevice(raw)
        if (migrated.android.datastoreMigrationVersion >= 1) {
            runCatching { legacySettingsSource?.cleanupLegacyFiles() }
        }
        return migrated
    }

    private fun buildLegacyMigrationPatch(
        current: DeviceConfigDto,
        legacy: LegacyAndroidSettingsSnapshot?,
    ): JsonObject {
        val appearance = legacy?.appearancePatch ?: legacy?.appearance?.let(LegacyAppearanceSettingsPatch::fromFull)
        val general = legacy?.generalPatch ?: legacy?.general?.let(LegacyGeneralSettingsPatch::fromFull)

        val currentReading = current.android.readingPreferences
        val nextReading = currentReading.copy(
            textSize = appearance?.readingTextSize?.wireValue ?: currentReading.textSize,
            lineSpacing = appearance?.readingLineSpacing?.wireValue ?: currentReading.lineSpacing,
            showTimestamps = appearance?.readingShowTimestamps ?: currentReading.showTimestamps,
            displayMode = appearance?.readingDisplayMode?.wireValue ?: currentReading.displayMode,
        )

        val nextAndroid = current.android.copy(
            pureBlackDarkEnabled = appearance?.pureBlackDarkEnabled ?: current.android.pureBlackDarkEnabled,
            colorSource = appearance?.colorSource?.wireValue ?: current.android.colorSource,
            palettePreset = appearance?.palettePreset?.wireValue ?: current.android.palettePreset,
            customSeedColorArgb = appearance?.customSeedColorArgb ?: current.android.customSeedColorArgb,
            paletteStyle = appearance?.paletteStyle?.wireValue ?: current.android.paletteStyle,
            contrastLevel = appearance?.contrastLevel?.wireValue ?: current.android.contrastLevel,
            readingPreferences = nextReading,
            ignoredUpdateVersionCode = general?.ignoredUpdateVersionCode ?: current.android.ignoredUpdateVersionCode,
            localModelRevision = if ((legacy?.localModelRevision ?: 0) > current.android.localModelRevision) {
                legacy?.localModelRevision ?: current.android.localModelRevision
            } else {
                current.android.localModelRevision
            },
            datastoreMigrationVersion = 1,
        )

        val generalPatch = buildJsonObject {
            appearance?.themeMode?.let { mode ->
                put(
                    "theme",
                    if (mode == ThemeMode.FOLLOW_SYSTEM) "auto" else mode.wireValue,
                )
            }
            general?.autoCheckUpdates?.let { put("autoCheckUpdates", it) }
            general?.autoDownloadUpdates?.let { put("autoDownloadUpdates", it) }
            val resolvedLogLevel = general?.logLevel?.wireValue
                ?: defaultLogLevel.takeIf { it != AppLogLevel.INFO && current.general.logLevel == "info" }?.wireValue
            if (resolvedLogLevel != null) {
                put("logLevel", resolvedLogLevel)
            }
        }

        val networkPatch = general?.let { gen ->
            buildJsonObject {
                gen.githubMirror?.let { put("githubMirror", it.wireValue) }
                gen.githubCustomMirrorUrl?.let { put("githubCustomMirrorUrl", it) }
                gen.huggingfaceMirror?.let { put("huggingfaceMirror", it.wireValue) }
                gen.huggingfaceCustomMirrorUrl?.let { put("huggingfaceCustomMirrorUrl", it) }
                gen.meteredDownloadPolicy?.let { put("meteredDownloadPolicy", it.wireValue) }
            }.takeIf { it.isNotEmpty() }
        }

        val fallbackBatchProviderId = legacy?.selectedOnlineBatchProviderId
            ?.let(OnlineAsrProviderIds::normalizeLegacyId)
        val hasLegacyAsr = legacy?.liveSelection != null ||
            legacy?.batchSelection != null ||
            fallbackBatchProviderId != null
        val enginePatch = if (hasLegacyAsr) {
            val migratedBatch = when {
                legacy?.batchSelection != null -> legacy.batchSelection.toDto(AsrMode.BATCH)
                fallbackBatchProviderId != null && current.engineSelections.asr.batch.providerId.isNullOrBlank() ->
                    current.engineSelections.asr.batch.copy(
                        engine = if (current.engineSelections.asr.batch.modelId.isNullOrBlank()) {
                            "online"
                        } else {
                            current.engineSelections.asr.batch.engine
                        },
                        providerId = fallbackBatchProviderId,
                    )
                else -> current.engineSelections.asr.batch
            }
            val nextAsr = current.engineSelections.asr.copy(
                live = legacy?.liveSelection?.toDto(AsrMode.STREAMING) ?: current.engineSelections.asr.live,
                batch = migratedBatch,
            )
            buildJsonObject {
                put("asr", nextAsr.toJsonObject())
            }
        } else {
            null
        }

        return buildJsonObject {
            if (generalPatch.isNotEmpty()) put("general", generalPatch)
            if (networkPatch != null) put("network", networkPatch)
            if (enginePatch != null) put("engineSelections", enginePatch)
            put("android", nextAndroid.toJsonObject())
        }
    }

    private fun decodePortable(raw: String): PortableConfigDto =
        PortableConfigDto.fromJsonObject(json.parseToJsonElement(raw).jsonObject)

    private fun decodeDevice(raw: String): DeviceConfigDto =
        DeviceConfigDto.fromJsonObject(json.parseToJsonElement(raw).jsonObject)

    companion object {
        fun AsrModelSelection?.toDto(mode: AsrMode): AsrModelSelectionDto {
            val modeWire = if (mode == AsrMode.STREAMING) "streaming" else "batch"
            return when (this) {
                null -> AsrModelSelectionDto(
                    engine = "local",
                    mode = modeWire,
                    modelId = null,
                    modelPath = "",
                    providerId = null,
                    profileId = null,
                )
                is AsrModelSelection.Local -> AsrModelSelectionDto(
                    engine = "local",
                    mode = modeWire,
                    modelId = modelId.trim().takeIf { it.isNotEmpty() },
                    modelPath = "",
                    providerId = null,
                    profileId = null,
                )
                is AsrModelSelection.Online -> AsrModelSelectionDto(
                    engine = "online",
                    mode = modeWire,
                    modelId = modelId?.trim()?.takeIf { it.isNotEmpty() },
                    modelPath = "",
                    providerId = OnlineAsrProviderIds.normalizeLegacyId(providerId) ?: providerId.trim(),
                    profileId = null,
                )
            }
        }

        fun AsrModelSelectionDto.toDomain(): AsrModelSelection? = when (engine.trim().lowercase()) {
            "online" -> OnlineAsrProviderIds.normalizeLegacyId(providerId)
                ?.let { normalizedProvider ->
                    AsrModelSelection.Online(
                        providerId = normalizedProvider,
                        modelId = modelId?.trim()?.takeIf { it.isNotEmpty() },
                    )
                }
            else -> modelId?.trim()?.takeIf { it.isNotEmpty() }?.let(AsrModelSelection::Local)
        }
    }
}
