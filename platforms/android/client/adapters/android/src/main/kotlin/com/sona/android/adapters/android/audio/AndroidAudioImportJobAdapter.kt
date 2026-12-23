package com.sona.android.adapters.android.audio

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.Data
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.ListenableWorker
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkInfo
import androidx.work.WorkManager
import androidx.work.WorkerFactory
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import com.sona.android.adapters.android.R
import com.sona.android.adapters.android.data.isFileWithinRoot
import com.sona.android.adapters.android.recovery.RecoveryCoordinator
import com.sona.android.application.recording.AudioImportEngine
import com.sona.android.application.recording.AudioImportFailure
import com.sona.android.application.recording.AudioImportJob
import com.sona.android.application.recording.AudioImportJobPort
import com.sona.android.application.recording.AudioImportJobState
import com.sona.android.application.recording.AudioImportProgressListener
import com.sona.android.application.recording.AudioImportQueueState
import com.sona.android.application.recording.AudioImportSource
import com.sona.android.application.recording.AudioImportStage
import com.sona.android.application.recording.AudioImportTarget
import com.sona.android.application.recording.AudioImportTask
import com.sona.android.application.recording.AudioImportTaskStatus
import com.sona.android.application.recording.AudioTranscriptionOptions
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.RunAudioImport
import com.sona.android.application.recording.RunAudioImportOutcome
import com.sona.android.application.recovery.RecoveryItem
import com.sona.android.application.recovery.RecoveryItemInput
import com.sona.android.application.recovery.RecoveryResolution
import com.sona.android.application.recovery.RecoverySource
import com.sona.android.application.recovery.RecoveryStage
import java.io.File
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.shareIn
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

class AndroidAudioImportJobAdapter private constructor(
    private val context: Context,
    private val workManager: Lazy<WorkManager>,
    private val recovery: RecoveryCoordinator,
) : AudioImportJobPort {
    private val mutex = Mutex()
    private val ioScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val refreshSignal = MutableSharedFlow<Unit>(extraBufferCapacity = 1)
    companion object {
        fun create(context: Context, recovery: RecoveryCoordinator): AndroidAudioImportJobAdapter = AndroidAudioImportJobAdapter(
            context = context.applicationContext,
            workManager = lazy { WorkManager.getInstance(context.applicationContext) },
            recovery = recovery,
        )
    }

    override val queueState: Flow<AudioImportQueueState> = flow {
        while (currentCoroutineContext().isActive) {
            val current = currentQueue()
            emit(current)
            val pollIntervalMs = if (current.activeCount > 0) 500L else 2_500L
            withTimeoutOrNull(pollIntervalMs) { refreshSignal.first() }
        }
    }.shareIn(
        scope = ioScope,
        started = SharingStarted.WhileSubscribed(stopTimeoutMillis = 1_000L),
        replay = 1,
    )

    override val state: Flow<AudioImportJobState> = queueState.map { it.toLegacyState() }

    override suspend fun enqueue(job: AudioImportJob) = withContext(Dispatchers.IO) {
        mutex.withLock {
            var persistedJob = job
            val displayName = when (val target = job.target) {
                is AudioImportTarget.NewImport -> {
                    val uri = Uri.parse(target.source.locator)
                    if (uri.scheme == "content") {
                        runCatching {
                            context.contentResolver.takePersistableUriPermission(
                                uri,
                                Intent.FLAG_GRANT_READ_URI_PERMISSION,
                            )
                        }
                        val name = target.displayName?.takeIf(String::isNotBlank)
                            ?: displayName(uri)
                            ?: "Imported audio"
                        val staged = stageRecoverySource(job.id, uri, name)
                        persistedJob = job.copy(
                            target = AudioImportTarget.NewImport(
                                source = AudioImportSource(staged.absolutePath),
                                displayName = name,
                            ),
                        )
                        name
                    } else {
                        val resolvedName = target.displayName?.takeIf(String::isNotBlank)
                            ?: File(target.source.locator).name.takeIf(String::isNotBlank)
                        if (target.displayName.isNullOrBlank() && resolvedName != null) {
                            persistedJob = job.copy(
                                target = target.copy(displayName = resolvedName),
                            )
                        }
                        resolvedName
                    }
                }
                is AudioImportTarget.ExistingRecording -> {
                    check(recovery.load().items.none { it.blocksRetranscription(target.historyId) }) {
                        "Recording already queued for transcription."
                    }
                    target.displayName
                }
            }
            recovery.upsert(persistedJob.toRecoveryInput(displayName, RecoveryStage.QUEUED, 0.0))
            reconcileAndScheduleLocked()
        }
        refreshSignal.tryEmit(Unit)
        Unit
    }

    override suspend fun currentQueue(): AudioImportQueueState = withContext(Dispatchers.IO) {
        mutex.withLock { buildQueueState() }
    }

    override suspend fun retryFailedImport(jobId: String): Boolean = withContext(Dispatchers.IO) {
        mutex.withLock {
            val item = recovery.load().items.firstOrNull { it.id == jobId } ?: return@withLock false
            val job = item.manualRetryJob(context.filesDir) ?: return@withLock false
            if (workManager.value.getWorkInfosByTag(jobId).get().any { !it.state.isFinished }) {
                return@withLock false
            }
            // Reuse the id, staged source, project and original engine. Never turn a stale
            // retranscription into a fresh write against a new transcript baseline.
            val queued = job.toRecoveryInput(item.filename)
            recovery.upsert(queued)
            try {
                reconcileAndScheduleLocked()
            } catch (error: Exception) {
                // An enqueue can succeed before another slot fails. Never overwrite worker progress.
                withContext(NonCancellable) {
                    if (workManager.value.getWorkInfosByTag(jobId).get().none { !it.state.isFinished } &&
                        recovery.load().items.any { it.id == jobId && it.resolution == RecoveryResolution.PENDING &&
                            it.lastError == null && it.stage == RecoveryStage.QUEUED }
                    ) {
                        recovery.upsert(queued.copy(lastError = item.lastError, attemptCount = item.attemptCount))
                    }
                }
                throw error
            } finally {
                refreshSignal.tryEmit(Unit)
            }
            true
        }
    }

    override suspend fun cancel(jobId: String) {
        mutex.withLock {
            withContext(Dispatchers.IO) {
                val isRunning = SLOT_WORK_NAMES
                    .flatMap { workManager.value.getWorkInfosForUniqueWork(it).get() }
                    .any { it.state == WorkInfo.State.RUNNING && it.jobId() == jobId }
                workManager.value.cancelAllWorkByTag(jobId).result.get()
                recovery.resolve(jobId).item?.filePath?.let { path ->
                    if (!isRunning) {
                        deleteRecoverySource(context, path)
                    }
                }
                workManager.value.pruneWork()
                reconcileAndScheduleLocked()
            }
        }
        refreshSignal.tryEmit(Unit)
    }

    suspend fun reconcileAndSchedule() {
        withContext(Dispatchers.IO) { mutex.withLock { reconcileAndScheduleLocked() } }
        refreshSignal.tryEmit(Unit)
    }

    fun onWorkerSlotFinished(finishedJobId: String) {
        ioScope.launch {
            runCatching {
                withTimeoutOrNull(5_000L) {
                    workManager.value.getWorkInfosByTagFlow(finishedJobId)
                        .first { infos -> infos.isEmpty() || infos.all { it.state.isFinished } }
                }
                reconcileAndSchedule()
            }
        }
    }

    private suspend fun reconcileAndScheduleLocked() {
        val snapshot = recovery.load()
        val active = SLOT_WORK_NAMES.flatMap { workManager.value.getWorkInfosForUniqueWork(it).get() }
            .filter { !it.state.isFinished }
        val activeJobIds = active.mapNotNull { it.jobId() }.toSet()
        snapshot.items
            .filter { it.source == RecoverySource.BATCH_IMPORT }
            .filter { it.resolution == RecoveryResolution.PENDING }
            .filter { it.id !in activeJobIds && (it.lastError == null || it.retryable) }
            .sortedBy { it.updatedAtEpochMillis }
            .asSequence()
            .mapNotNull { item -> item.matchingImportJob()?.let { item to it } }
            .take((SLOT_WORK_NAMES.size - active.size).coerceAtLeast(0))
            .forEach { (item, job) ->
                val slot = SLOT_WORK_NAMES.firstOrNull { name ->
                    workManager.value.getWorkInfosForUniqueWork(name).get().none { !it.state.isFinished }
                } ?: return@forEach
                enqueueInSlot(job, item.filename, slot)
            }
    }

    private suspend fun enqueueInSlot(job: AudioImportJob, displayName: String?, slot: String) {
        val constraints = Constraints.Builder().apply {
            if (job.engine is AudioImportEngine.Online) setRequiredNetworkType(NetworkType.CONNECTED)
        }.build()
        val request = OneTimeWorkRequestBuilder<AudioImportWorker>()
            .setInputData(job.toWorkData(displayName))
            .setConstraints(constraints)
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
            .addTag(job.id)
            .addTag("$ENQUEUED_AT_TAG_PREFIX${System.currentTimeMillis()}")
            .build()
        workManager.value.enqueueUniqueWork(slot, ExistingWorkPolicy.KEEP, request).result.get()
    }

    private suspend fun buildQueueState(): AudioImportQueueState {
        val snapshot = recovery.load()
        val infos = SLOT_WORK_NAMES.flatMap { workManager.value.getWorkInfosForUniqueWork(it).get() }
        val pending = snapshot.items.filter {
            it.source == RecoverySource.BATCH_IMPORT && it.resolution == RecoveryResolution.PENDING
        }.associateBy { it.id }
        // A completed WorkInfo may outlive dismissal or retry. Only active work and
        // successes come from WorkManager; the recovery record owns terminal failures.
        val workTasks = infos
            .filter { !it.state.isFinished || it.state == WorkInfo.State.SUCCEEDED }
            .sortedBy { it.state.isFinished }
            .map { info -> info.toAudioImportTask(pending[info.jobId()]) }
        val known = workTasks.map { it.jobId }.toSet()
        val recoveryTasks = pending.values.filter { it.id !in known }.map {
            it.toAudioImportTask().copy(canRetryManually = it.manualRetryJob(context.filesDir) != null)
        }
        return AudioImportQueueState((workTasks + recoveryTasks).distinctBy(AudioImportTask::jobId))
    }

    private fun displayName(uri: Uri): String? = context.contentResolver.query(
        uri,
        arrayOf(OpenableColumns.DISPLAY_NAME),
        null,
        null,
        null,
    )?.use { cursor ->
        val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
        if (index >= 0 && cursor.moveToFirst() && !cursor.isNull(index)) cursor.getString(index) else null
    }

    private suspend fun stageRecoverySource(jobId: String, uri: Uri, displayName: String): File =
        withContext(Dispatchers.IO) {
            require(jobId.matches(Regex("[A-Za-z0-9-]{1,64}"))) { "Audio import job ID is invalid." }
            val root = File(context.filesDir, "recovery/import-sources/$jobId")
            root.mkdirs()
            val extension = displayName.substringAfterLast('.', "")
                .takeIf { it.matches(Regex("[A-Za-z0-9]{1,8}")) }
                ?.let { ".$it" }
                .orEmpty()
            val destination = File(root, "source$extension")
            val partial = File(root, "source$extension.partial")
            try {
                context.contentResolver.openInputStream(uri)?.use { input ->
                    partial.outputStream().use(input::copyTo)
                } ?: throw IllegalArgumentException("Unable to open audio source.")
                require(partial.length() > 0) { "Audio source is empty." }
                if (!partial.renameTo(destination)) {
                    partial.copyTo(destination, overwrite = true)
                    partial.delete()
                }
                destination
            } catch (error: Throwable) {
                partial.delete()
                root.deleteRecursively()
                throw error
            }
        }
}

class AudioImportWorkerFactory(
    private val runAudioImport: RunAudioImport,
    private val recovery: RecoveryCoordinator,
    private val onSlotFinished: ((String) -> Unit)? = null,
) : WorkerFactory() {
    override fun createWorker(
        appContext: Context,
        workerClassName: String,
        workerParameters: WorkerParameters,
    ): ListenableWorker? = if (workerClassName == AudioImportWorker::class.java.name) {
        AudioImportWorker(appContext, workerParameters, runAudioImport, recovery, onSlotFinished)
    } else {
        null
    }
}

class AudioImportWorker internal constructor(
    appContext: Context,
    params: WorkerParameters,
    private val runAudioImport: RunAudioImport,
    private val recovery: RecoveryCoordinator,
    private val onSlotFinished: ((String) -> Unit)? = null,
) : CoroutineWorker(appContext, params) {
    override suspend fun doWork(): Result {
        val job = inputData.toAudioImportJob()
            ?: return Result.failure(failureData(AudioImportFailure.INVALID_SOURCE, null))
        trySetForeground(AudioImportStage.STAGING, null, job.id)
        val displayName = inputData.getString(KEY_DISPLAY_NAME)
            ?: (job.target as? AudioImportTarget.NewImport)?.displayName
        var lastStage: AudioImportStage? = null
        var lastPercent: Int? = null
        var lastEmitMillis = 0L
        val progress = AudioImportProgressListener { stage, percent ->
            val nowMillis = System.nanoTime() / 1_000_000L
            val stageChanged = stage != lastStage
            val boundaryPercent = percent == 0 || percent == 100
            val throttled = !stageChanged && (
                percent == lastPercent ||
                    (!boundaryPercent && (nowMillis - lastEmitMillis) < PROGRESS_EMIT_MIN_INTERVAL_MS)
                )
            if (!throttled) {
                lastStage = stage
                lastPercent = percent
                lastEmitMillis = nowMillis
                setProgress(progressData(job, displayName, stage, percent))
                trySetForeground(stage, percent, job.id)
                recovery.upsert(job.toRecoveryInput(displayName, stage.toRecoveryStage(), (percent ?: 0) / 100.0))
            }
        }
        return try {
            when (
                val outcome = runAudioImport(
                    job = job,
                    progress = progress,
                    allowTranscriptionWarning = runAttemptCount >= MAX_RETRY_ATTEMPTS - 1,
                )
            ) {
                is RunAudioImportOutcome.Completed -> {
                    recovery.resolve(job.id).item?.filePath?.let {
                        deleteRecoverySource(applicationContext, it)
                    }
                    showCompletionNotification(displayName, outcome.historyId, outcome.transcriptionWarning)
                    Result.success(workDataOf(
                        KEY_JOB_ID to job.id,
                        KEY_HISTORY_ID to outcome.historyId,
                        KEY_TRANSCRIPTION_WARNING to outcome.transcriptionWarning,
                    ))
                }
                is RunAudioImportOutcome.RetryableFailure -> {
                    recovery.upsert(
                        job.toRecoveryInput(
                            displayName,
                            AudioImportStage.TRANSCRIBING.toRecoveryStage(),
                            0.0,
                        ).copy(
                            attemptCount = runAttemptCount + 1,
                            lastError = outcome.reason,
                            retryable = runAttemptCount < MAX_RETRY_ATTEMPTS - 1,
                        ),
                    )
                    if (runAttemptCount < MAX_RETRY_ATTEMPTS - 1) {
                        Result.retry()
                    } else {
                        showFailureNotification(displayName, outcome.reason)
                        Result.failure(failureData(outcome.reason, job.id))
                    }
                }
                is RunAudioImportOutcome.TerminalFailure -> {
                    recovery.upsert(
                        job.toRecoveryInput(displayName).copy(
                            lastError = outcome.reason,
                            retryable = false,
                            attemptCount = runAttemptCount + 1,
                        ),
                    )
                    showFailureNotification(displayName, outcome.reason)
                    Result.failure(failureData(outcome.reason, job.id))
                }
            }
        } catch (error: CancellationException) {
            withContext(NonCancellable) {
                val stillPending = recovery.load().items.any {
                    it.id == job.id &&
                        it.resolution == RecoveryResolution.PENDING
                }
                if (!stillPending && job.id.matches(Regex("[A-Za-z0-9-]{1,64}"))) {
                    File(applicationContext.filesDir, "recovery/import-sources/${job.id}").deleteRecursively()
                }
            }
            throw error
        } finally {
            onSlotFinished?.invoke(job.id)
        }
    }

    override suspend fun getForegroundInfo(): ForegroundInfo =
        foregroundInfo(AudioImportStage.QUEUED, null, inputData.getString(KEY_JOB_ID))

    private suspend fun trySetForeground(stage: AudioImportStage, percent: Int?, jobId: String) {
        try {
            setForeground(foregroundInfo(stage, percent, jobId))
        } catch (_: IllegalStateException) {
            // Android 12+ may disallow starting a foreground service from background retries.
        } catch (_: SecurityException) {
            // Ignored if foreground notification/service permission is unavailable.
        }
    }

    private fun foregroundInfo(stage: AudioImportStage, percent: Int?, jobId: String?): ForegroundInfo {
        createNotificationChannel()
        val launchIntent = applicationContext.packageManager
            .getLaunchIntentForPackage(applicationContext.packageName)
        val pendingIntent = launchIntent?.let {
            PendingIntent.getActivity(
                applicationContext,
                0,
                it,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        }
        val title = applicationContext.applicationInfo.loadLabel(
            applicationContext.packageManager,
        ).toString()
        val notification = NotificationCompat.Builder(applicationContext, NOTIFICATION_CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_upload)
            .setContentTitle(title)
            .setContentText(applicationContext.getString(stage.notificationTextRes()))
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(pendingIntent)
            .apply {
                if (percent == null) setProgress(0, 0, true) else setProgress(100, percent, false)
            }
            .build()
        val notificationId = FOREGROUND_NOTIFICATION_ID_BASE + ((jobId?.hashCode() ?: 0) and 0x0fff)
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ForegroundInfo(
                notificationId,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC,
            )
        } else {
            ForegroundInfo(notificationId, notification)
        }
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = applicationContext.getSystemService(NotificationManager::class.java) ?: return
        if (manager.getNotificationChannel(NOTIFICATION_CHANNEL_ID) == null) {
            manager.createNotificationChannel(
                NotificationChannel(
                    NOTIFICATION_CHANNEL_ID,
                    applicationContext.getString(R.string.audio_import_notification_channel),
                    NotificationManager.IMPORTANCE_LOW,
                ).apply {
                    description = applicationContext.getString(
                        R.string.audio_import_notification_channel_description,
                    )
                    setShowBadge(false)
                },
            )
        }
    }

    private fun showCompletionNotification(displayName: String?, historyId: String, warning: Boolean) {
        if (!NotificationManagerCompat.from(applicationContext).areNotificationsEnabled()) return
        createNotificationChannel()
        val launchIntent = applicationContext.packageManager
            .getLaunchIntentForPackage(applicationContext.packageName)?.apply {
                flags = Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP
                putExtra(EXTRA_AUDIO_IMPORT_HISTORY_ID, historyId)
            }
        val pendingIntent = launchIntent?.let {
            PendingIntent.getActivity(
                applicationContext,
                historyId.hashCode(),
                it,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        }
        val appName = applicationContext.applicationInfo.loadLabel(applicationContext.packageManager).toString()
        val title = displayName?.takeIf(String::isNotBlank) ?: appName
        val notification = NotificationCompat.Builder(applicationContext, NOTIFICATION_CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_upload_done)
            .setContentTitle(title)
            .setContentText(applicationContext.getString(
                if (warning) R.string.audio_import_notification_audio_only else R.string.audio_import_notification_completed,
            ))
            .setAutoCancel(true)
            .setContentIntent(pendingIntent)
            .build()
        try {
            val notificationId = COMPLETION_NOTIFICATION_ID_BASE + (historyId.hashCode() and 0x7fff)
            NotificationManagerCompat.from(applicationContext).notify(notificationId, notification)
        } catch (_: SecurityException) {
            // Ignored if POST_NOTIFICATIONS was revoked
        }
    }

    private fun showFailureNotification(displayName: String?, reason: AudioImportFailure) {
        if (!NotificationManagerCompat.from(applicationContext).areNotificationsEnabled()) return
        createNotificationChannel()
        val launchIntent = applicationContext.packageManager
            .getLaunchIntentForPackage(applicationContext.packageName)?.apply {
                flags = Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP
            }
        val pendingIntent = launchIntent?.let {
            PendingIntent.getActivity(
                applicationContext,
                0,
                it,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        }
        val appName = applicationContext.applicationInfo.loadLabel(applicationContext.packageManager).toString()
        val title = displayName?.takeIf(String::isNotBlank) ?: appName
        val notification = NotificationCompat.Builder(applicationContext, NOTIFICATION_CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_notify_error)
            .setContentTitle(title)
            .setContentText(applicationContext.getString(R.string.audio_import_notification_failed))
            .setAutoCancel(true)
            .setContentIntent(pendingIntent)
            .build()
        try {
            val notificationId = FAILURE_NOTIFICATION_ID_BASE + ((displayName ?: "").hashCode() and 0x7fff)
            NotificationManagerCompat.from(applicationContext).notify(notificationId, notification)
        } catch (_: SecurityException) {
            // Ignored if POST_NOTIFICATIONS was revoked
        }
    }
}

internal fun AudioImportJob.toRecoveryInput(
    displayName: String?,
    stage: RecoveryStage = RecoveryStage.QUEUED,
    progress: Double = 0.0,
) = RecoveryItemInput(
    id = id,
    filename = displayName.orEmpty().ifBlank { "Imported audio" },
    filePath = when (val target = target) {
        is AudioImportTarget.NewImport -> target.source.locator
        is AudioImportTarget.ExistingRecording -> target.audioPath
    },
    historyId = (target as? AudioImportTarget.ExistingRecording)?.historyId,
    historyTitle = displayName,
    stage = stage,
    progress = progress.coerceIn(0.0, 1.0),
    payload = toRecoveryPayload(),
)

internal fun AudioImportJob.toRecoveryPayload(): String = buildJsonObject {
    put("androidAudioImportV1", buildJsonObject {
        put("id", this@toRecoveryPayload.id)
        this@toRecoveryPayload.projectId?.let { put("projectId", it) }
        this@toRecoveryPayload.projectName?.let { put("projectName", it) }
        when (val value = this@toRecoveryPayload.target) {
            is AudioImportTarget.NewImport -> {
                put("target", "new")
                put("source", value.source.locator)
                value.displayName?.takeIf(String::isNotBlank)?.let { put("displayName", it) }
            }
            is AudioImportTarget.ExistingRecording -> {
                put("target", "existing")
                put("historyId", value.historyId)
                put("audioPath", value.audioPath)
                put("displayName", value.displayName)
                put("durationMillis", value.durationMillis)
            }
        }
        when (val value = this@toRecoveryPayload.engine) {
            is AudioImportEngine.Local -> {
                put("engine", "local")
                put("modelId", value.modelId)
            }
            is AudioImportEngine.Online -> {
                put("engine", "online")
                put("provider", value.providerId)
                value.modelId?.let { put("modelId", it) }
            }
        }
        put("language", this@toRecoveryPayload.options.language)
        put("enableItn", this@toRecoveryPayload.options.enableItn)
        this@toRecoveryPayload.options.speakerDiarization?.let { put("speakerDiarization", it) }
    })
}.toString()

internal fun recoveryPayloadToJob(payload: String): AudioImportJob? = runCatching {
    val value = Json.parseToJsonElement(payload).jsonObject["androidAudioImportV1"]?.jsonObject
        ?: return@runCatching null
    val id = value.getValue("id").jsonPrimitive.content
    val target = when (value.getValue("target").jsonPrimitive.content) {
        "new" -> AudioImportTarget.NewImport(
            source = AudioImportSource(value.getValue("source").jsonPrimitive.content),
            displayName = value["displayName"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() },
        )
        "existing" -> AudioImportTarget.ExistingRecording(
            historyId = value.getValue("historyId").jsonPrimitive.content,
            audioPath = value.getValue("audioPath").jsonPrimitive.content,
            displayName = value["displayName"]?.jsonPrimitive?.contentOrNull.orEmpty(),
            durationMillis = value["durationMillis"]?.jsonPrimitive?.content?.toLongOrNull() ?: 0L,
        )
        else -> return@runCatching null
    }
    val engine = when (value.getValue("engine").jsonPrimitive.content) {
        "local" -> AudioImportEngine.Local(value.getValue("modelId").jsonPrimitive.content)
        "online" -> OnlineAsrProviderIds.normalizeLegacyId(
            value["provider"]?.jsonPrimitive?.contentOrNull,
        )?.let { providerId ->
            AudioImportEngine.Online(
                providerId = providerId,
                modelId = value["modelId"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() },
            )
        } ?: return@runCatching null
        else -> return@runCatching null
    }
    val projectId = value["projectId"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
    val projectName = value["projectName"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
    val language = value["language"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() } ?: "auto"
    val enableItn = value["enableItn"]?.jsonPrimitive?.contentOrNull?.toBooleanStrictOrNull() ?: true
    val speakerDiarization = value["speakerDiarization"]?.jsonPrimitive?.contentOrNull?.toBooleanStrictOrNull()
    AudioImportJob(
        id = id,
        target = target,
        engine = engine,
        projectId = projectId,
        projectName = projectName,
        options = AudioTranscriptionOptions(
            language = language,
            enableItn = enableItn,
            speakerDiarization = speakerDiarization,
        ),
    )
}.getOrNull()

private fun AudioImportStage.toRecoveryStage() = when (this) {
    AudioImportStage.QUEUED, AudioImportStage.STAGING -> RecoveryStage.QUEUED
    AudioImportStage.TRANSCODING -> RecoveryStage.TRANSCODING
    AudioImportStage.TRANSCRIBING -> RecoveryStage.TRANSCRIBING
    AudioImportStage.SAVING -> RecoveryStage.SAVING
}

private fun deleteRecoverySource(context: Context, path: String) {
    val file = File(path).canonicalFile
    val root = File(context.filesDir, "recovery/import-sources").canonicalFile
    if (isFileWithinRoot(file, root)) file.parentFile?.deleteRecursively()
}

internal fun AudioImportJob.toWorkData(displayName: String?): Data {
    val resolvedDisplayName = displayName ?: (target as? AudioImportTarget.NewImport)?.displayName
    val builder = Data.Builder()
        .putString(KEY_JOB_ID, id)
        .putString(KEY_DISPLAY_NAME, resolvedDisplayName)
        .putString(KEY_PROJECT_ID, projectId)
        .putString(KEY_PROJECT_NAME, projectName)
        .putString(KEY_LANGUAGE, options.language)
        .putBoolean(KEY_ENABLE_ITN, options.enableItn)
        .apply {
            options.speakerDiarization?.let { putBoolean(KEY_SPEAKER_DIARIZATION, it) }
        }
    when (val jobTarget = target) {
        is AudioImportTarget.NewImport -> builder
            .putString(KEY_TARGET, TARGET_NEW)
            .putString(KEY_SOURCE_LOCATOR, jobTarget.source.locator)
            .apply {
                jobTarget.displayName?.takeIf(String::isNotBlank)?.let {
                    putString(KEY_SOURCE_DISPLAY_NAME, it)
                }
            }
        is AudioImportTarget.ExistingRecording -> builder
            .putString(KEY_TARGET, TARGET_EXISTING)
            .putString(KEY_HISTORY_ID, jobTarget.historyId)
            .putString(KEY_AUDIO_PATH, jobTarget.audioPath)
            .putLong(KEY_DURATION_MILLIS, jobTarget.durationMillis)
    }
    when (val snapshot = engine) {
        is AudioImportEngine.Local -> builder
            .putString(KEY_ENGINE, ENGINE_LOCAL)
            .putString(KEY_MODEL_ID, snapshot.modelId)
        is AudioImportEngine.Online -> builder
            .putString(KEY_ENGINE, ENGINE_ONLINE)
            .putString(KEY_PROVIDER, snapshot.providerId)
            .apply {
                if (!snapshot.modelId.isNullOrBlank()) {
                    putString(KEY_MODEL_ID, snapshot.modelId)
                }
            }
    }
    return builder.build()
}

internal fun Data.toAudioImportJob(): AudioImportJob? {
    val jobId = getString(KEY_JOB_ID)?.takeIf { it.isNotBlank() } ?: return null
    val target = when (getString(KEY_TARGET)) {
        TARGET_NEW -> AudioImportTarget.NewImport(
            source = AudioImportSource(
                getString(KEY_SOURCE_LOCATOR)?.takeIf { it.isNotBlank() } ?: return null,
            ),
            displayName = getString(KEY_SOURCE_DISPLAY_NAME)?.takeIf { it.isNotBlank() },
        )
        TARGET_EXISTING -> AudioImportTarget.ExistingRecording(
            historyId = getString(KEY_HISTORY_ID)?.takeIf { it.isNotBlank() } ?: return null,
            audioPath = getString(KEY_AUDIO_PATH)?.takeIf { it.isNotBlank() } ?: return null,
            displayName = getString(KEY_DISPLAY_NAME).orEmpty(),
            durationMillis = getLong(KEY_DURATION_MILLIS, 0L),
        )
        else -> return null
    }
    val engine = when (getString(KEY_ENGINE)) {
        ENGINE_LOCAL -> AudioImportEngine.Local(
            getString(KEY_MODEL_ID)?.takeIf { it.isNotBlank() } ?: return null,
        )
        ENGINE_ONLINE -> OnlineAsrProviderIds.normalizeLegacyId(getString(KEY_PROVIDER))
            ?.let { providerId ->
                AudioImportEngine.Online(
                    providerId = providerId,
                    modelId = getString(KEY_MODEL_ID)?.takeIf { it.isNotBlank() },
                )
            } ?: return null
        else -> return null
    }
    val projectId = getString(KEY_PROJECT_ID)?.takeIf { it.isNotBlank() }
    val projectName = getString(KEY_PROJECT_NAME)?.takeIf { it.isNotBlank() }
    val language = getString(KEY_LANGUAGE)?.takeIf { it.isNotBlank() } ?: "auto"
    val enableItn = getBoolean(KEY_ENABLE_ITN, true)
    val speakerDiarization = if (keyValueMap.containsKey(KEY_SPEAKER_DIARIZATION)) {
        getBoolean(KEY_SPEAKER_DIARIZATION, false)
    } else {
        null
    }
    return AudioImportJob(
        id = jobId,
        target = target,
        engine = engine,
        projectId = projectId,
        projectName = projectName,
        options = AudioTranscriptionOptions(
            language = language,
            enableItn = enableItn,
            speakerDiarization = speakerDiarization,
        ),
    )
}

private fun progressData(
    job: AudioImportJob,
    displayName: String?,
    stage: AudioImportStage,
    percent: Int?,
): Data = workDataOf(
    KEY_JOB_ID to job.id,
    KEY_DISPLAY_NAME to displayName,
    KEY_STAGE to stage.name,
    KEY_PROGRESS_PERCENT to (percent ?: NO_PROGRESS),
)

private fun failureData(reason: AudioImportFailure, jobId: String?): Data = workDataOf(
    KEY_JOB_ID to jobId,
    KEY_FAILURE to reason.name,
)

private fun WorkInfo.toApplicationState(): AudioImportJobState {
    val jobId = progress.getString(KEY_JOB_ID)
        ?: outputData.getString(KEY_JOB_ID)
        ?: tags.firstOrNull { it.matches(Regex("[A-Za-z0-9-]{1,64}")) }
    return when (state) {
        WorkInfo.State.ENQUEUED, WorkInfo.State.BLOCKED -> AudioImportJobState.Running(
            jobId = jobId.orEmpty(),
            displayName = progress.getString(KEY_DISPLAY_NAME),
            stage = AudioImportStage.QUEUED,
            progressPercent = null,
        )
        WorkInfo.State.RUNNING -> AudioImportJobState.Running(
            jobId = jobId.orEmpty(),
            displayName = progress.getString(KEY_DISPLAY_NAME),
            stage = runCatching {
                AudioImportStage.valueOf(progress.getString(KEY_STAGE).orEmpty())
            }.getOrDefault(AudioImportStage.STAGING),
            progressPercent = progress.getInt(KEY_PROGRESS_PERCENT, NO_PROGRESS)
                .takeUnless { it == NO_PROGRESS },
        )
        WorkInfo.State.SUCCEEDED -> AudioImportJobState.Completed(
            jobId = jobId.orEmpty(),
            historyId = outputData.getString(KEY_HISTORY_ID).orEmpty(),
            transcriptionWarning = outputData.getBoolean(KEY_TRANSCRIPTION_WARNING, false),
        )
        WorkInfo.State.FAILED -> AudioImportJobState.Failed(
            jobId = jobId,
            reason = runCatching {
                AudioImportFailure.valueOf(outputData.getString(KEY_FAILURE).orEmpty())
            }.getOrDefault(AudioImportFailure.PERSISTENCE),
        )
        WorkInfo.State.CANCELLED -> AudioImportJobState.Idle
    }
}

private fun WorkInfo.jobId(): String? = progress.getString(KEY_JOB_ID)
    ?: outputData.getString(KEY_JOB_ID)
    ?: tags.firstOrNull { it.matches(Regex("[A-Za-z0-9-]{1,64}")) }

private fun WorkInfo.toAudioImportTask(recovery: com.sona.android.application.recovery.RecoveryItem?): AudioImportTask {
    val jobId = jobId().orEmpty()
    val failure = outputData.getString(KEY_FAILURE)?.let { runCatching { AudioImportFailure.valueOf(it) }.getOrNull() }
    val stage = runCatching { AudioImportStage.valueOf(progress.getString(KEY_STAGE).orEmpty()) }
        .getOrDefault(AudioImportStage.QUEUED)
    val status = when (state) {
        WorkInfo.State.SUCCEEDED -> AudioImportTaskStatus.SUCCEEDED
        WorkInfo.State.FAILED -> AudioImportTaskStatus.FAILED
        WorkInfo.State.CANCELLED -> AudioImportTaskStatus.CANCELLED
        WorkInfo.State.RUNNING -> AudioImportTaskStatus.RUNNING
        WorkInfo.State.ENQUEUED, WorkInfo.State.BLOCKED -> AudioImportTaskStatus.QUEUED
    }
    return AudioImportTask(
        jobId = jobId,
        displayName = progress.getString(KEY_DISPLAY_NAME) ?: recovery?.historyTitle ?: recovery?.filename,
        historyId = outputData.getString(KEY_HISTORY_ID) ?: recovery?.historyId,
        status = status,
        stage = stage,
        progressPercent = progress.getInt(KEY_PROGRESS_PERCENT, NO_PROGRESS).takeUnless { it == NO_PROGRESS },
        attemptCount = recovery?.attemptCount ?: runAttemptCount,
        failure = failure ?: recovery?.lastError,
        retryable = recovery?.retryable ?: (state == WorkInfo.State.FAILED),
        transcriptionWarning = outputData.getBoolean(KEY_TRANSCRIPTION_WARNING, false),
    )
}

internal fun RecoveryItem.blocksRetranscription(id: String): Boolean =
    source == RecoverySource.BATCH_IMPORT && resolution == RecoveryResolution.PENDING &&
        historyId == id && (lastError == null || retryable)

internal fun RecoveryItem.matchingImportJob(): AudioImportJob? {
    val job = payload?.let(::recoveryPayloadToJob)?.takeIf { it.id == id } ?: return null
    val matches = when (val target = job.target) {
        is AudioImportTarget.NewImport -> historyId == null && target.source.locator == filePath
        is AudioImportTarget.ExistingRecording -> target.historyId == historyId && target.audioPath == filePath
    }
    return job.takeIf { matches }
}

internal fun RecoveryItem.manualRetryJob(filesDir: File): AudioImportJob? {
    if (source != RecoverySource.BATCH_IMPORT || resolution != RecoveryResolution.PENDING ||
        historyId != null || retryable || lastError == null || !id.matches(Regex("[A-Za-z0-9-]{1,64}"))
    ) return null
    val job = matchingImportJob() ?: return null
    if (job.target !is AudioImportTarget.NewImport) return null
    val file = File(filePath)
    val root = File(filesDir, "recovery/import-sources/$id")
    return job.takeIf {
        runCatching { isFileWithinRoot(file, root) && file.isFile && file.length() > 0 }.getOrDefault(false)
    }
}

private fun RecoveryItem.toAudioImportTask() = AudioImportTask(
    jobId = id,
    displayName = historyTitle ?: filename,
    historyId = historyId,
    status = AudioImportTaskStatus.FAILED.takeIf { lastError != null && !retryable }
        ?: AudioImportTaskStatus.QUEUED,
    stage = when (stage) {
        RecoveryStage.QUEUED -> AudioImportStage.QUEUED
        RecoveryStage.TRANSCODING -> AudioImportStage.TRANSCODING
        RecoveryStage.TRANSCRIBING -> AudioImportStage.TRANSCRIBING
        RecoveryStage.SAVING -> AudioImportStage.SAVING
        RecoveryStage.EXPORTING -> AudioImportStage.SAVING
    },
    progressPercent = (progress * 100).toInt().coerceIn(0, 100),
    attemptCount = attemptCount,
    failure = lastError,
    retryable = retryable,
)

private fun AudioImportQueueState.toLegacyState(): AudioImportJobState = tasks
    .firstOrNull { it.status == AudioImportTaskStatus.RUNNING || it.status == AudioImportTaskStatus.QUEUED }
    ?.let { task -> AudioImportJobState.Running(task.jobId, task.displayName, task.stage, task.progressPercent) }
    ?: tasks.firstOrNull { it.status == AudioImportTaskStatus.FAILED }
        ?.let { task -> AudioImportJobState.Failed(task.jobId, task.failure ?: AudioImportFailure.PERSISTENCE) }
    ?: tasks.firstOrNull { it.status == AudioImportTaskStatus.SUCCEEDED }
        ?.let { task -> AudioImportJobState.Completed(task.jobId, task.historyId.orEmpty(), task.transcriptionWarning) }
    ?: AudioImportJobState.Idle

private fun List<WorkInfo>.relevantAudioImport(): WorkInfo? =
    firstOrNull { !it.state.isFinished } ?: maxByOrNull { workInfo ->
        workInfo.tags.firstNotNullOfOrNull { tag ->
            if (tag.startsWith(ENQUEUED_AT_TAG_PREFIX)) {
                tag.removePrefix(ENQUEUED_AT_TAG_PREFIX).toLongOrNull()
            } else {
                null
            }
        } ?: Long.MIN_VALUE
    }

private fun AudioImportStage.notificationTextRes(): Int = when (this) {
    AudioImportStage.QUEUED -> R.string.audio_import_stage_queued
    AudioImportStage.STAGING -> R.string.audio_import_stage_staging
    AudioImportStage.TRANSCODING -> R.string.audio_import_stage_transcoding
    AudioImportStage.TRANSCRIBING -> R.string.audio_import_stage_transcribing
    AudioImportStage.SAVING -> R.string.audio_import_stage_saving
}

private val SLOT_WORK_NAMES = listOf("sona-audio-import-slot-0", "sona-audio-import-slot-1")
private const val KEY_JOB_ID = "job_id"
private const val KEY_SOURCE_LOCATOR = "source_locator"
private const val KEY_SOURCE_DISPLAY_NAME = "source_display_name"
private const val KEY_TARGET = "target"
private const val KEY_DISPLAY_NAME = "display_name"
private const val KEY_ENGINE = "engine"
private const val KEY_MODEL_ID = "model_id"
private const val KEY_PROVIDER = "provider"
private const val KEY_AUDIO_PATH = "audio_path"
private const val KEY_DURATION_MILLIS = "duration_millis"
private const val KEY_STAGE = "stage"
private const val KEY_PROGRESS_PERCENT = "progress_percent"
private const val KEY_HISTORY_ID = "history_id"
private const val KEY_PROJECT_ID = "project_id"
private const val KEY_PROJECT_NAME = "project_name"
private const val KEY_LANGUAGE = "language"
private const val KEY_ENABLE_ITN = "enable_itn"
private const val KEY_SPEAKER_DIARIZATION = "speaker_diarization"
private const val KEY_TRANSCRIPTION_WARNING = "transcription_warning"
private const val KEY_FAILURE = "failure"
private const val ENGINE_LOCAL = "local"
private const val ENGINE_ONLINE = "online"
private const val TARGET_NEW = "new"
private const val TARGET_EXISTING = "existing"
private const val MAX_RETRY_ATTEMPTS = 3
private const val PROGRESS_EMIT_MIN_INTERVAL_MS = 250L
private const val NO_PROGRESS = -1
private const val NOTIFICATION_CHANNEL_ID = "audio_imports"
private const val FOREGROUND_NOTIFICATION_ID_BASE = 40_000
private const val ENQUEUED_AT_TAG_PREFIX = "sona-audio-import-enqueued-at:"
private const val COMPLETION_NOTIFICATION_ID_BASE = 50_000
private const val FAILURE_NOTIFICATION_ID_BASE = 60_000
const val EXTRA_AUDIO_IMPORT_HISTORY_ID = "historyId"
