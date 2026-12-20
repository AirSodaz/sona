package com.sona.android.adapters.android.settings

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.core.handlers.ReplaceFileCorruptionHandler
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.emptyPreferences
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStoreFile
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.InterruptedLocalAsrDownload
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDeviceCapabilitiesPort
import com.sona.android.application.recording.LocalAsrDownloadCancelHandle
import com.sona.android.application.recording.LocalAsrDownloadErrorKind
import com.sona.android.application.recording.LocalAsrDownloadException
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrModelStoragePort
import com.sona.android.application.recording.LocalAsrModelValidation
import com.sona.android.application.recording.OnlineAsrCatalogPort
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.RecognitionSettings
import com.sona.android.application.recording.RecognitionSettingsPort
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GeneralSettingsPort
import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

class AndroidRecognitionSettingsRepository internal constructor(
    private val dataStore: DataStore<Preferences>,
    private val storage: LocalAsrModelStoragePort,
    private val deviceCapabilities: LocalAsrDeviceCapabilitiesPort,
    private val generalSettings: GeneralSettingsPort? = null,
    private val onlineCatalog: OnlineAsrCatalogPort? = null,
) : RecognitionSettingsPort {
    private val modelOperationMutex = Mutex()

    override val settings: Flow<RecognitionSettings> = dataStore.data
        .catch { error ->
            if (error is IOException) emit(emptyPreferences()) else throw error
        }
        .map(::toSettings)
        .distinctUntilChanged()
        .flowOn(Dispatchers.IO)

    override suspend fun load(): RecognitionSettings = settings.first()

    override suspend fun selectModel(slot: AsrSelectionSlot, selection: AsrModelSelection?) {
        selection?.let { validateSelection(slot, it) }
        dataStore.edit { preferences -> writeSelection(preferences, slot, selection) }
    }

    override fun createDownloadCancelHandle(): LocalAsrDownloadCancelHandle =
        storage.createDownloadCancelHandle()

    override suspend fun downloadLocalModel(
        model: LocalAsrCatalogModel,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = downloadLocalModel(model, null, progress)

    override suspend fun downloadLocalModel(
        model: LocalAsrCatalogModel,
        cancelHandle: LocalAsrDownloadCancelHandle?,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = modelOperationMutex.withLock {
        val capabilities = deviceCapabilities.detect()
        if (!capabilities.supported) {
            throw LocalAsrDownloadException(
                kind = LocalAsrDownloadErrorKind.DEVICE_UNSUPPORTED,
                message = "This device does not support local recognition.",
            )
        }
        if (
            !hasLocalModelDownloadStorage(
                capabilities.availableStorageBytes,
                model.estimatedSizeBytes,
            )
        ) {
            throw LocalAsrDownloadException(
                kind = LocalAsrDownloadErrorKind.INSUFFICIENT_STORAGE,
                message = "Not enough storage for this model.",
            )
        }
        val settings = generalSettings?.load() ?: GeneralSettings()
        val installed = storage.downloadModel(
            modelId = model.id,
            numThreads = capabilities.recommendedThreads,
            mirrorPreferences = settings.mirrorPreferences,
            cancelHandle = cancelHandle,
            progress = progress,
        )
        bumpRevision()
        installed
    }

    override suspend fun inspectInterruptedDownloads(
        modelIds: List<String>,
    ): Map<String, InterruptedLocalAsrDownload> = storage.inspectInterruptedDownloads(modelIds)

    override suspend fun discardInterruptedDownload(modelId: String): Boolean =
        modelOperationMutex.withLock {
            storage.discardInterruptedDownload(modelId)
        }

    override suspend fun listInstalledCompanionModelIds(): Set<String> =
        storage.listInstalledCompanionModelIds()

    override suspend fun validateLocalModel(modelId: String): LocalAsrModelValidation =
        modelOperationMutex.withLock {
            LocalAsrModelValidation(modelId, storage.validateModel(modelId))
        }

    override suspend fun deleteLocalModel(modelId: String) {
        modelOperationMutex.withLock {
            storage.deleteModel(modelId)
            dataStore.edit { preferences ->
                preferences[MODEL_REVISION] = (preferences[MODEL_REVISION] ?: 0) + 1
                AsrSelectionSlot.entries.forEach { slot ->
                    val selection = readSelection(preferences, slot)
                    if (selection == AsrModelSelection.Local(modelId)) {
                        writeSelection(preferences, slot, null)
                    }
                }
            }
        }
    }

    private suspend fun validateSelection(slot: AsrSelectionSlot, selection: AsrModelSelection) {
        val mode = slot.mode
        when (selection) {
            is AsrModelSelection.Local -> {
                val model = withContext(Dispatchers.IO) { storage.listInstalledModels() }
                    .firstOrNull { it.id == selection.modelId }
                    ?: throw IllegalArgumentException("The selected local model is unavailable.")
                require(model.supports(mode)) {
                    "The selected local model is incompatible or invalid."
                }
            }
            is AsrModelSelection.Online -> {
                val catalog = onlineCatalog?.loadProviders()
                if (catalog != null) {
                    val provider = catalog.firstOrNull { it.id == selection.providerId }
                        ?: throw IllegalArgumentException("The selected online provider is unavailable.")
                    require(provider.supports(mode)) {
                        "The selected online provider is incompatible."
                    }
                    if (!selection.modelId.isNullOrBlank()) {
                        val model = provider.models.firstOrNull { it.id == selection.modelId }
                        if (model != null) {
                            require(model.supports(mode)) {
                                "The selected online model is incompatible."
                            }
                        }
                    }
                } else if (mode == AsrMode.STREAMING) {
                    require(selection.providerId in DEFAULT_STREAMING_PROVIDERS) {
                        "The selected online provider is incompatible."
                    }
                }
            }
        }
    }

    private fun toSettings(preferences: Preferences): RecognitionSettings {
        val installedModels = storage.listInstalledModels()
        return RecognitionSettings(
            liveSelection = readSelection(preferences, AsrSelectionSlot.LIVE),
            batchSelection = readSelection(preferences, AsrSelectionSlot.BATCH),
            installedModels = installedModels,
        )
    }

    private suspend fun bumpRevision() {
        dataStore.edit { it[MODEL_REVISION] = (it[MODEL_REVISION] ?: 0) + 1 }
    }

    companion object {
        private const val DATASTORE_NAME = "recognition_settings"
        private val MODEL_REVISION = intPreferencesKey("local_model_revision")

        fun create(
            context: Context,
            storage: LocalAsrModelStoragePort,
            deviceCapabilities: LocalAsrDeviceCapabilitiesPort,
            generalSettings: GeneralSettingsPort? = null,
            onlineCatalog: OnlineAsrCatalogPort? = null,
        ): AndroidRecognitionSettingsRepository {
            val appContext = context.applicationContext
            return AndroidRecognitionSettingsRepository(
                dataStore = androidx.datastore.preferences.core.PreferenceDataStoreFactory.create(
                    corruptionHandler = ReplaceFileCorruptionHandler { emptyPreferences() },
                    scope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
                    produceFile = { appContext.preferencesDataStoreFile(DATASTORE_NAME) },
                ),
                storage = storage,
                deviceCapabilities = deviceCapabilities,
                generalSettings = generalSettings,
                onlineCatalog = onlineCatalog,
            )
        }
    }
}

private val DEFAULT_STREAMING_PROVIDERS = setOf(
    OnlineAsrProviderIds.VOLCENGINE_DOUBAO,
    OnlineAsrProviderIds.MISTRAL_VOXTRAL,
    "deepgram",
    "assemblyai",
    "elevenlabs",
)

internal fun hasLocalModelDownloadStorage(availableBytes: Long, estimatedSizeBytes: Long): Boolean {
    if (estimatedSizeBytes <= 0) return true
    if (estimatedSizeBytes > (Long.MAX_VALUE - LOCAL_MODEL_STORAGE_MARGIN_BYTES) / 2) return false
    val requiredBytes = estimatedSizeBytes * 2 + LOCAL_MODEL_STORAGE_MARGIN_BYTES
    return availableBytes >= requiredBytes
}

private const val LOCAL_MODEL_STORAGE_MARGIN_BYTES = 128L * 1_024 * 1_024

private val AsrSelectionSlot.mode: AsrMode
    get() = if (this == AsrSelectionSlot.LIVE) AsrMode.STREAMING else AsrMode.BATCH

private fun selectionKindKey(slot: AsrSelectionSlot) =
    if (slot == AsrSelectionSlot.LIVE) LIVE_SELECTION_KIND else BATCH_SELECTION_KIND

private fun selectionValueKey(slot: AsrSelectionSlot) =
    if (slot == AsrSelectionSlot.LIVE) LIVE_SELECTION_VALUE else BATCH_SELECTION_VALUE

private fun selectionModelKey(slot: AsrSelectionSlot) =
    if (slot == AsrSelectionSlot.LIVE) LIVE_SELECTION_MODEL else BATCH_SELECTION_MODEL

private fun readSelection(preferences: Preferences, slot: AsrSelectionSlot): AsrModelSelection? =
    when (preferences[selectionKindKey(slot)]) {
        "LOCAL" -> preferences[selectionValueKey(slot)]?.let(AsrModelSelection::Local)
        "ONLINE" -> OnlineAsrProviderIds.normalizeLegacyId(preferences[selectionValueKey(slot)])
            ?.let { providerId ->
                AsrModelSelection.Online(
                    providerId = providerId,
                    modelId = preferences[selectionModelKey(slot)]?.takeIf { it.isNotBlank() },
                )
            }
        else -> null
    }

private fun writeSelection(
    preferences: androidx.datastore.preferences.core.MutablePreferences,
    slot: AsrSelectionSlot,
    selection: AsrModelSelection?,
) {
    val kindKey = selectionKindKey(slot)
    val valueKey = selectionValueKey(slot)
    val modelKey = selectionModelKey(slot)
    when (selection) {
        null -> {
            preferences.remove(kindKey)
            preferences.remove(valueKey)
            preferences.remove(modelKey)
        }
        is AsrModelSelection.Local -> {
            preferences[kindKey] = "LOCAL"
            preferences[valueKey] = selection.modelId
            preferences.remove(modelKey)
        }
        is AsrModelSelection.Online -> {
            preferences[kindKey] = "ONLINE"
            preferences[valueKey] = selection.providerId
            val modelId = selection.modelId?.takeIf { it.isNotBlank() }
            if (modelId != null) {
                preferences[modelKey] = modelId
            } else {
                preferences.remove(modelKey)
            }
        }
    }
}

private val LIVE_SELECTION_KIND = stringPreferencesKey("live_selection_kind")
private val LIVE_SELECTION_VALUE = stringPreferencesKey("live_selection_value")
private val LIVE_SELECTION_MODEL = stringPreferencesKey("live_selection_model")
private val BATCH_SELECTION_KIND = stringPreferencesKey("batch_selection_kind")
private val BATCH_SELECTION_VALUE = stringPreferencesKey("batch_selection_value")
private val BATCH_SELECTION_MODEL = stringPreferencesKey("batch_selection_model")
