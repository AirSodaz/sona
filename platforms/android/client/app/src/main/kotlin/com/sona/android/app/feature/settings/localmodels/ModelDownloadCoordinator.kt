package com.sona.android.app.feature.settings.localmodels

import com.sona.android.app.feature.settings.ModelDownloadNotificationPort
import com.sona.android.app.feature.settings.ModelDownloadNotificationStage
import com.sona.android.application.recording.CompanionModelKind
import com.sona.android.application.recording.CompanionModelStoragePort
import com.sona.android.application.recording.InterruptedLocalAsrDownload
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDeviceCapabilitiesPort
import com.sona.android.application.recording.LocalAsrDownloadCancelHandle
import com.sona.android.application.recording.LocalAsrDownloadErrorKind
import com.sona.android.application.recording.LocalAsrDownloadException
import com.sona.android.application.recording.LocalAsrDownloadProgress
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalAsrDownloadStage
import com.sona.android.application.recording.NoOpLocalAsrDownloadCancelHandle
import com.sona.android.application.recording.RecognitionSettingsPort
import com.sona.android.application.settings.GeneralSettings
import com.sona.android.application.settings.GeneralSettingsPort
import com.sona.android.application.speaker.SpeakerModelKind
import com.sona.android.application.speaker.SpeakerModelStoragePort
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

enum class DownloadComponentKind {
    MAIN,
    VAD,
    PUNCTUATION,
}

data class ActiveModelDownload(
    val modelId: String,
    val displayName: String,
    val progress: LocalAsrDownloadProgress? = null,
    val speedBytesPerSec: Long? = null,
    val etaSeconds: Long? = null,
    val componentKind: DownloadComponentKind = DownloadComponentKind.MAIN,
)

data class QueuedModelDownload(
    val modelId: String,
    val displayName: String,
    val sizeLabel: String,
)

data class ModelDownloadFailure(
    val modelId: String,
    val displayName: String,
    val kind: LocalAsrDownloadErrorKind,
    val message: String,
    val canRetry: Boolean = kind != LocalAsrDownloadErrorKind.DEVICE_UNSUPPORTED,
)

data class ModelDownloadManagerState(
    val activeTask: ActiveModelDownload? = null,
    val queuedModels: List<QueuedModelDownload> = emptyList(),
    val pausedByModelId: Map<String, InterruptedLocalAsrDownload> = emptyMap(),
    val failedByModelId: Map<String, ModelDownloadFailure> = emptyMap(),
) {
    val hasAnyTasks: Boolean
        get() = activeTask != null ||
            queuedModels.isNotEmpty() ||
            pausedByModelId.isNotEmpty() ||
            failedByModelId.isNotEmpty()

    val totalTaskCount: Int
        get() {
            val activeId = activeTask?.modelId
            val queuedIds = queuedModels.mapTo(mutableSetOf()) { it.modelId }
            val pausedOnlyCount = pausedByModelId.keys.count {
                it != activeId && it !in queuedIds && it !in failedByModelId
            }
            val failedOnlyCount = failedByModelId.keys.count {
                it != activeId && it !in queuedIds
            }
            return (if (activeId != null) 1 else 0) +
                queuedModels.size +
                pausedOnlyCount +
                failedOnlyCount
        }

    fun isActive(modelId: String): Boolean = activeTask?.modelId == modelId

    fun isActiveComponent(modelId: String): Boolean =
        activeTask?.progress?.componentModelId == modelId

    fun isQueued(modelId: String): Boolean = queuedModels.any { it.modelId == modelId }

    fun isDownloadingOrQueued(modelId: String): Boolean =
        isActive(modelId) || isActiveComponent(modelId) || isQueued(modelId)
}

interface ModelDownloadServiceController {
    fun ensureStarted()
    fun stopIfIdle()
}

object NoOpModelDownloadServiceController : ModelDownloadServiceController {
    override fun ensureStarted() = Unit
    override fun stopIfIdle() = Unit
}

class ModelDownloadCoordinator(
    private val settingsPort: RecognitionSettingsPort,
    private val scope: CoroutineScope,
    private val notificationPort: ModelDownloadNotificationPort? = null,
    private val serviceController: ModelDownloadServiceController = NoOpModelDownloadServiceController,
    private val clockMs: () -> Long = System::currentTimeMillis,
    private val speakerModelStorage: SpeakerModelStoragePort? = null,
    private val companionModelStorage: CompanionModelStoragePort? = null,
    private val generalSettings: GeneralSettingsPort? = null,
    private val deviceCapabilities: LocalAsrDeviceCapabilitiesPort? = null,
) {
    private val lock = Mutex()
    private val pendingQueue = ArrayDeque<LocalAsrCatalogModel>()
    private val mutableState = MutableStateFlow(ModelDownloadManagerState())
    val state: StateFlow<ModelDownloadManagerState> = mutableState.asStateFlow()

    @Volatile
    private var activeJob: Job? = null
    private var activeModel: LocalAsrCatalogModel? = null
    @Volatile
    private var activeCancelHandle: LocalAsrDownloadCancelHandle? = null
    private var pausingModelId: String? = null

    private fun visibleQueuedModelsLocked(): List<QueuedModelDownload> {
        val activeId = activeModel?.id
        return pendingQueue
            .filter { it.id != activeId }
            .map { it.toQueued() }
    }

    private fun requiresJobCancel(handle: LocalAsrDownloadCancelHandle?): Boolean =
        handle == null || handle === NoOpLocalAsrDownloadCancelHandle

    fun enqueue(model: LocalAsrCatalogModel) {
        scope.launch {
            lock.withLock {
                val isActiveAndNotPausing = activeModel?.id == model.id && pausingModelId != model.id
                if (isActiveAndNotPausing || pendingQueue.any { it.id == model.id }) {
                    return@withLock
                }
                pendingQueue.addLast(model)
                mutableState.update { current ->
                    current.copy(
                        queuedModels = visibleQueuedModelsLocked(),
                        failedByModelId = current.failedByModelId - model.id,
                    )
                }
                startNextIfIdleLocked()
            }
        }
    }

    fun pause(modelId: String) {
        scope.launch {
            val handleToCancel: LocalAsrDownloadCancelHandle?
            val jobToCancel: Job?
            lock.withLock {
                if (activeModel?.id == modelId) {
                    pausingModelId = modelId
                    handleToCancel = activeCancelHandle
                    jobToCancel = activeJob
                } else {
                    pendingQueue.removeAll { it.id == modelId }
                    mutableState.update { it.copy(queuedModels = visibleQueuedModelsLocked()) }
                    handleToCancel = null
                    jobToCancel = null
                }
            }
            handleToCancel?.cancel()
            // Do not hard-cancel activeJob immediately if cooperative cancel handle is present,
            // so Rust can flush partial bytes and exit cleanly; fallback if handle is absent/no-op.
            if (requiresJobCancel(handleToCancel)) {
                jobToCancel?.cancel()
            }
        }
    }

    fun cancelActiveImmediately() {
        val handle = activeCancelHandle
        handle?.cancel()
        if (requiresJobCancel(handle)) {
            activeJob?.cancel()
        }
    }

    fun pauseAllImmediately() {
        val handle = activeCancelHandle
        handle?.cancel()
        if (requiresJobCancel(handle)) {
            activeJob?.cancel()
        }
        mutableState.update { it.copy(queuedModels = emptyList()) }
    }

    fun pauseAll() {
        cancelActiveImmediately()
        scope.launch {
            val handleToCancel: LocalAsrDownloadCancelHandle?
            val jobToCancel: Job?
            lock.withLock {
                pendingQueue.clear()
                mutableState.update { it.copy(queuedModels = emptyList()) }
                val activeId = activeModel?.id
                if (activeId != null) {
                    pausingModelId = activeId
                    handleToCancel = activeCancelHandle
                    jobToCancel = activeJob
                } else {
                    handleToCancel = null
                    jobToCancel = null
                }
            }
            handleToCancel?.cancel()
            if (requiresJobCancel(handleToCancel)) {
                jobToCancel?.cancel()
            }
        }
    }

    fun cancelQueued(modelId: String) {
        scope.launch {
            lock.withLock {
                pendingQueue.removeAll { it.id == modelId }
                mutableState.update { it.copy(queuedModels = visibleQueuedModelsLocked()) }
            }
        }
    }

    fun discardPaused(modelId: String, onError: (() -> Unit)? = null) {
        scope.launch {
            val isBusy = lock.withLock {
                activeModel?.id == modelId || pendingQueue.any { it.id == modelId }
            }
            if (isBusy) return@launch
            var hadError = false
            val discarded = runCatching { settingsPort.discardInterruptedDownload(modelId) }
                .onFailure {
                    if (it is CancellationException) throw it
                    hadError = true
                }
                .getOrDefault(false)
            val discardedSpeaker = if (!discarded && speakerModelStorage != null) {
                runCatching { speakerModelStorage.discardInterruptedDownload(modelId) }
                    .onFailure {
                        if (it is CancellationException) throw it
                        hadError = true
                    }
                    .getOrDefault(false)
            } else {
                false
            }
            val discardedCompanion = if (!discarded && !discardedSpeaker && companionModelStorage != null) {
                runCatching { companionModelStorage.discardInterruptedDownload(modelId) }
                    .onFailure {
                        if (it is CancellationException) throw it
                        hadError = true
                    }
                    .getOrDefault(false)
            } else {
                false
            }
            if (!discarded && !discardedSpeaker && !discardedCompanion && hadError) {
                onError?.invoke()
                return@launch
            }
            lock.withLock {
                if (activeModel?.id == modelId || pendingQueue.any { it.id == modelId }) {
                    return@withLock
                }
                mutableState.update { current ->
                    current.copy(
                        pausedByModelId = current.pausedByModelId - modelId,
                        failedByModelId = current.failedByModelId - modelId,
                    )
                }
            }
        }
    }

    fun clearFailed(modelId: String? = null) {
        mutableState.update { current ->
            val nextFailed = if (modelId == null) emptyMap() else current.failedByModelId - modelId
            current.copy(failedByModelId = nextFailed)
        }
    }

    fun refreshInterruptedDownloads(
        modelIds: List<String>,
        speakerModelIds: List<String> = emptyList(),
        companionModelIds: List<String> = emptyList(),
    ) {
        if (modelIds.isEmpty() && speakerModelIds.isEmpty() && companionModelIds.isEmpty()) return
        scope.launch {
            val asrResult = if (modelIds.isNotEmpty()) {
                runCatching { settingsPort.inspectInterruptedDownloads(modelIds) }
            } else {
                Result.success(emptyMap())
            }
            val speakerResult = if (speakerModelIds.isNotEmpty() && speakerModelStorage != null) {
                runCatching { speakerModelStorage.inspectInterruptedDownloads(speakerModelIds) }
            } else {
                Result.success(emptyMap())
            }
            val companionResult = if (companionModelIds.isNotEmpty() && companionModelStorage != null) {
                runCatching { companionModelStorage.inspectInterruptedDownloads(companionModelIds) }
            } else {
                Result.success(emptyMap())
            }
            val asrScope = modelIds.toSet()
            val speakerScope = speakerModelIds.toSet()
            val companionScope = companionModelIds.toSet()
            lock.withLock {
                val activeId = activeModel?.id
                val queuedIds = pendingQueue.mapTo(mutableSetOf()) { it.id }
                mutableState.update { current ->
                    val next = current.pausedByModelId.toMutableMap()
                    asrResult.onSuccess { inspectedAsr ->
                        asrScope.forEach { next.remove(it) }
                        inspectedAsr.forEach { (id, info) ->
                            if (id != activeId && id !in queuedIds) {
                                next[id] = info
                            }
                        }
                    }
                    speakerResult.onSuccess { inspectedSpeaker ->
                        speakerScope.forEach { next.remove(it) }
                        inspectedSpeaker.forEach { (id, info) ->
                            if (id != activeId && id !in queuedIds) {
                                next[id] = info
                            }
                        }
                    }
                    companionResult.onSuccess { inspectedCompanion ->
                        companionScope.forEach { next.remove(it) }
                        inspectedCompanion.forEach { (id, info) ->
                            if (id != activeId && id !in queuedIds) {
                                next[id] = info
                            }
                        }
                    }
                    if (activeId != null) next.remove(activeId)
                    queuedIds.forEach { next.remove(it) }
                    current.copy(pausedByModelId = next)
                }
            }
        }
    }

    fun reconcileInstalledModels(installedIds: Set<String>) {
        if (installedIds.isEmpty()) return
        mutableState.update { current ->
            current.copy(
                pausedByModelId = current.pausedByModelId.filterKeys { it !in installedIds },
                failedByModelId = current.failedByModelId.filterKeys { it !in installedIds },
            )
        }
    }

    private fun startNextIfIdleLocked() {
        if (activeJob != null) return
        val next = pendingQueue.removeFirstOrNull()
        if (next == null) {
            serviceController.stopIfIdle()
            return
        }
        val isSpeakerModel = SpeakerModelKind.fromModelType(next.modelType) != null
        val isCompanionModel = CompanionModelKind.fromModelType(next.modelType) != null
        val cancelHandle = when {
            isSpeakerModel && speakerModelStorage != null ->
                speakerModelStorage.createDownloadCancelHandle()
            isCompanionModel && companionModelStorage != null ->
                companionModelStorage.createDownloadCancelHandle()
            else ->
                settingsPort.createDownloadCancelHandle()
        }
        activeModel = next
        activeCancelHandle = cancelHandle
        pausingModelId = null

        val previousPaused = mutableState.value.pausedByModelId[next.id]
        val initialProgress = previousPaused?.let {
            LocalAsrDownloadProgress(
                modelId = next.id,
                stage = LocalAsrDownloadStage.DOWNLOADING,
                downloadedBytes = it.downloadedBytes,
                totalBytes = it.totalBytes ?: next.estimatedSizeBytes,
            )
        }

        mutableState.update { current ->
            current.copy(
                activeTask = ActiveModelDownload(
                    modelId = next.id,
                    displayName = next.displayName,
                    progress = initialProgress,
                ),
                queuedModels = visibleQueuedModelsLocked(),
                pausedByModelId = current.pausedByModelId - next.id,
                failedByModelId = current.failedByModelId - next.id,
            )
        }
        serviceController.ensureStarted()

        activeJob = scope.launch {
            runActiveDownload(next, cancelHandle)
        }
    }

    private suspend fun runActiveDownload(
        model: LocalAsrCatalogModel,
        cancelHandle: LocalAsrDownloadCancelHandle,
    ) {
        val estimator = DownloadRateEstimator(clockMs)
        notificationPort?.update(model, null, ModelDownloadNotificationStage.STARTING)
        var outcomePaused = false
        var failure: ModelDownloadFailure? = null

        val isSpeakerModel = SpeakerModelKind.fromModelType(model.modelType) != null
        val isCompanionModel = CompanionModelKind.fromModelType(model.modelType) != null
        try {
            val progressListener = LocalAsrDownloadProgressListener { progress ->
                val componentKind = classifyComponent(progress)
                val metrics = estimator.sample(progress)
                mutableState.update { current ->
                    if (current.activeTask?.modelId != model.id) {
                        current
                    } else {
                        current.copy(
                            activeTask = current.activeTask.copy(
                                progress = progress,
                                speedBytesPerSec = metrics.speedBytesPerSec,
                                etaSeconds = metrics.etaSeconds,
                                componentKind = componentKind,
                            ),
                        )
                    }
                }
                notificationPort?.update(model, progress, ModelDownloadNotificationStage.PROGRESS)
            }
            when {
                isSpeakerModel && speakerModelStorage != null -> {
                    deviceCapabilities?.detect()?.let { capabilities ->
                        if (!capabilities.supported) {
                            throw LocalAsrDownloadException(
                                kind = LocalAsrDownloadErrorKind.DEVICE_UNSUPPORTED,
                                message = "This device does not support local recognition.",
                            )
                        }
                        if (!hasSpeakerDownloadStorage(capabilities.availableStorageBytes, model.estimatedSizeBytes)) {
                            throw LocalAsrDownloadException(
                                kind = LocalAsrDownloadErrorKind.INSUFFICIENT_STORAGE,
                                message = "Not enough storage for this model.",
                            )
                        }
                    }
                    val mirrorPreferences = (generalSettings?.load() ?: GeneralSettings()).mirrorPreferences
                    speakerModelStorage.downloadModel(
                        modelId = model.id,
                        mirrorPreferences = mirrorPreferences,
                        cancelHandle = cancelHandle,
                        progress = progressListener,
                    )
                }
                isCompanionModel && companionModelStorage != null -> {
                    deviceCapabilities?.detect()?.let { capabilities ->
                        if (!capabilities.supported) {
                            throw LocalAsrDownloadException(
                                kind = LocalAsrDownloadErrorKind.DEVICE_UNSUPPORTED,
                                message = "This device does not support local recognition.",
                            )
                        }
                        if (!hasSpeakerDownloadStorage(capabilities.availableStorageBytes, model.estimatedSizeBytes)) {
                            throw LocalAsrDownloadException(
                                kind = LocalAsrDownloadErrorKind.INSUFFICIENT_STORAGE,
                                message = "Not enough storage for this model.",
                            )
                        }
                    }
                    val mirrorPreferences = (generalSettings?.load() ?: GeneralSettings()).mirrorPreferences
                    companionModelStorage.downloadModel(
                        modelId = model.id,
                        mirrorPreferences = mirrorPreferences,
                        cancelHandle = cancelHandle,
                        progress = progressListener,
                    )
                }
                else -> {
                    settingsPort.downloadLocalModel(
                        model = model,
                        cancelHandle = cancelHandle,
                        progress = progressListener,
                    )
                }
            }
            notificationPort?.update(model, null, ModelDownloadNotificationStage.COMPLETED)
        } catch (error: CancellationException) {
            outcomePaused = true
            notificationPort?.update(model, null, ModelDownloadNotificationStage.CANCELLED)
        } catch (error: LocalAsrDownloadException) {
            if (error.kind == LocalAsrDownloadErrorKind.CANCELLED) {
                outcomePaused = true
                notificationPort?.update(model, null, ModelDownloadNotificationStage.CANCELLED)
            } else {
                failure = ModelDownloadFailure(
                    modelId = model.id,
                    displayName = model.displayName,
                    kind = error.kind,
                    message = error.message.orEmpty(),
                )
                notificationPort?.update(model, null, ModelDownloadNotificationStage.FAILED)
            }
        } catch (error: Exception) {
            val wasPausing = lock.withLock { pausingModelId == model.id }
            if (wasPausing) {
                outcomePaused = true
                notificationPort?.update(model, null, ModelDownloadNotificationStage.CANCELLED)
            } else {
                val kind = classifyGenericException(error)
                failure = ModelDownloadFailure(
                    modelId = model.id,
                    displayName = model.displayName,
                    kind = kind,
                    message = error.message.orEmpty(),
                )
                notificationPort?.update(model, null, ModelDownloadNotificationStage.FAILED)
            }
        } finally {
            withContext(NonCancellable) {
                val interruptedInfo = if (outcomePaused || failure != null) {
                    runCatching {
                        when {
                            isSpeakerModel && speakerModelStorage != null ->
                                speakerModelStorage.inspectInterruptedDownloads(listOf(model.id))[model.id]
                            isCompanionModel && companionModelStorage != null ->
                                companionModelStorage.inspectInterruptedDownloads(listOf(model.id))[model.id]
                            else ->
                                settingsPort.inspectInterruptedDownloads(listOf(model.id))[model.id]
                        }
                    }
                        .getOrNull()
                        ?: if (outcomePaused) {
                            val lastProgress = mutableState.value.activeTask
                                ?.takeIf { it.modelId == model.id }
                                ?.progress
                            lastProgress?.takeIf { it.downloadedBytes > 0L }?.let { prog ->
                                val pct = if (prog.totalBytes > 0L) {
                                    ((prog.downloadedBytes * 100) / prog.totalBytes).toInt().coerceIn(0, 99)
                                } else {
                                    null
                                }
                                InterruptedLocalAsrDownload(
                                    modelId = model.id,
                                    downloadedBytes = prog.downloadedBytes,
                                    totalBytes = prog.totalBytes.takeIf { it > 0L },
                                    percentage = pct,
                                )
                            }
                        } else {
                            null
                        }
                } else {
                    null
                }

                lock.withLock {
                    activeJob = null
                    activeModel = null
                    activeCancelHandle = null
                    if (pausingModelId == model.id) {
                        pausingModelId = null
                    }
                    mutableState.update { current ->
                        val nextPaused = when {
                            interruptedInfo != null -> current.pausedByModelId + (model.id to interruptedInfo)
                            else -> current.pausedByModelId - model.id
                        }
                        val nextFailed = when {
                            failure != null -> current.failedByModelId + (model.id to failure)
                            else -> current.failedByModelId - model.id
                        }
                        current.copy(
                            activeTask = null,
                            pausedByModelId = nextPaused,
                            failedByModelId = nextFailed,
                        )
                    }
                    startNextIfIdleLocked()
                }
            }
        }
    }

    private fun LocalAsrCatalogModel.toQueued() = QueuedModelDownload(
        modelId = id,
        displayName = displayName,
        sizeLabel = sizeLabel,
    )
}

internal data class DownloadRateMetrics(
    val speedBytesPerSec: Long? = null,
    val etaSeconds: Long? = null,
)

internal class DownloadRateEstimator(
    private val clockMs: () -> Long,
) {
    private var lastComponentId: String? = null
    private var lastSampleMs: Long? = null
    private var lastSampleBytes: Long = 0L
    private var smoothedSpeedBps: Double? = null

    fun sample(progress: LocalAsrDownloadProgress): DownloadRateMetrics {
        if (progress.stage != LocalAsrDownloadStage.DOWNLOADING) {
            reset()
            return DownloadRateMetrics()
        }
        val now = clockMs()
        if (lastComponentId != progress.componentModelId || progress.downloadedBytes < lastSampleBytes) {
            lastComponentId = progress.componentModelId
            lastSampleMs = now
            lastSampleBytes = progress.downloadedBytes
            smoothedSpeedBps = null
            return DownloadRateMetrics()
        }
        val prevMs = lastSampleMs
        if (prevMs == null) {
            lastSampleMs = now
            lastSampleBytes = progress.downloadedBytes
            return DownloadRateMetrics()
        }
        val deltaMs = now - prevMs
        if (deltaMs >= MIN_SAMPLE_WINDOW_MS) {
            val deltaBytes = (progress.downloadedBytes - lastSampleBytes).coerceAtLeast(0L)
            val instantBps = (deltaBytes * 1_000.0) / deltaMs.toDouble()
            smoothedSpeedBps = smoothedSpeedBps?.let { prev ->
                EMA_ALPHA * instantBps + (1.0 - EMA_ALPHA) * prev
            } ?: instantBps
            lastSampleMs = now
            lastSampleBytes = progress.downloadedBytes
        }

        val speed = smoothedSpeedBps?.toLong()?.takeIf { it > 0L }
        val eta = if (speed != null && progress.totalBytes > progress.downloadedBytes) {
            ((progress.totalBytes - progress.downloadedBytes) / speed).coerceAtLeast(1L)
        } else {
            null
        }
        return DownloadRateMetrics(speedBytesPerSec = speed, etaSeconds = eta)
    }

    private fun reset() {
        lastComponentId = null
        lastSampleMs = null
        lastSampleBytes = 0L
        smoothedSpeedBps = null
    }

    companion object {
        private const val MIN_SAMPLE_WINDOW_MS = 450L
        private const val EMA_ALPHA = 0.35
    }
}

internal fun classifyComponent(progress: LocalAsrDownloadProgress): DownloadComponentKind {
    if (!progress.isCompanionComponent) return DownloadComponentKind.MAIN
    val id = progress.componentModelId.lowercase()
    return when {
        id.contains("vad") -> DownloadComponentKind.VAD
        id.contains("punc") -> DownloadComponentKind.PUNCTUATION
        else -> DownloadComponentKind.MAIN
    }
}

private fun classifyGenericException(error: Throwable): LocalAsrDownloadErrorKind {
    if (error is IOException) return LocalAsrDownloadErrorKind.NETWORK
    val msg = error.message.orEmpty().lowercase()
    return when {
        msg.contains("not enough storage") || msg.contains("no space") ->
            LocalAsrDownloadErrorKind.INSUFFICIENT_STORAGE
        msg.contains("does not support local recognition") ->
            LocalAsrDownloadErrorKind.DEVICE_UNSUPPORTED
        msg.contains("hash") || msg.contains("checksum") ->
            LocalAsrDownloadErrorKind.HASH_MISMATCH
        msg.contains("metered") ->
            LocalAsrDownloadErrorKind.METERED_BLOCKED
        msg.contains("network") || msg.contains("timeout") || msg.contains("connect") ->
            LocalAsrDownloadErrorKind.NETWORK
        else -> LocalAsrDownloadErrorKind.UNKNOWN
    }
}

private const val SPEAKER_MODEL_STORAGE_MARGIN_BYTES = 128L * 1024L * 1024L

private fun hasSpeakerDownloadStorage(availableBytes: Long, estimatedSizeBytes: Long): Boolean {
    if (estimatedSizeBytes <= 0) return true
    if (estimatedSizeBytes > (Long.MAX_VALUE - SPEAKER_MODEL_STORAGE_MARGIN_BYTES) / 2) return false
    val requiredBytes = estimatedSizeBytes * 2 + SPEAKER_MODEL_STORAGE_MARGIN_BYTES
    return availableBytes >= requiredBytes
}
