package com.sona.android.adapters.android.sync

import android.content.Context
import android.os.Build
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.Data
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.ListenableWorker
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequest
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.OutOfQuotaPolicy
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkInfo
import androidx.work.WorkManager
import androidx.work.WorkerFactory
import androidx.work.WorkerParameters
import com.sona.android.application.sync.SyncActivityTrigger
import com.sona.android.application.sync.SyncLifecycleState
import com.sona.android.application.sync.SyncPolicy
import com.sona.android.application.sync.SyncPolicyPort
import com.sona.android.application.sync.SyncPort
import com.sona.android.application.sync.SyncSchedulerPort
import com.sona.android.application.sync.SyncStatus
import java.util.UUID
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.launchIn
import kotlinx.coroutines.flow.onEach

internal data class QueuedSyncRequest(
    val trigger: SyncActivityTrigger,
    val delaySeconds: Long,
    val wifiOnly: Boolean,
)

internal enum class QueueEnqueueAction {
    NONE,
    ENQUEUE_REPLACE,
}

internal data class QueueEnqueueDecision(
    val action: QueueEnqueueAction,
    val request: QueuedSyncRequest? = null,
)

/**
 * Single-queue priority and coalescing state machine shared by [AndroidSyncScheduler] and [SyncWorker].
 *
 * Rules (aligned with Desktop `SyncRuntimeService`):
 * - Priority order: `INITIAL_JOIN > MANUAL > LOCAL_CHANGE > FOREGROUND > AUTO`.
 * - Never cancel an in-flight worker; requests arriving while running coalesce into at most one
 *   follow-up request retaining the highest priority, shortest delay, and loosest network constraint.
 * - While a delayed request is waiting (not yet running), a higher-priority or shorter-delay request
 *   preempts/upgrades it immediately, while lower-priority requests never downgrade or delay it.
 * - Repeated `LOCAL_CHANGE` requests while a `LOCAL_CHANGE` is waiting reset the debounce delay.
 */
internal class SyncQueueCoordinator {
    private val lock = Any()
    private var running: Boolean = false
    private var activeRunId: UUID? = null
    private var waiting: QueuedSyncRequest? = null
    private var pendingFollowUp: QueuedSyncRequest? = null

    fun isRunning(): Boolean = synchronized(lock) { running }

    fun hasWaitingWork(): Boolean = synchronized(lock) { waiting != null }

    fun enqueue(incoming: QueuedSyncRequest): QueueEnqueueDecision = synchronized(lock) {
        if (running) {
            pendingFollowUp = pendingFollowUp?.let { mergeRequests(it, incoming) } ?: incoming
            return QueueEnqueueDecision(QueueEnqueueAction.NONE)
        }
        val current = waiting
        if (current == null) {
            waiting = incoming
            return QueueEnqueueDecision(QueueEnqueueAction.ENQUEUE_REPLACE, incoming)
        }
        val merged = mergeRequests(current, incoming)
        val isLocalChangeDebounceReset =
            current.trigger == SyncActivityTrigger.LOCAL_CHANGE &&
                incoming.trigger == SyncActivityTrigger.LOCAL_CHANGE
        if (isLocalChangeDebounceReset || merged != current) {
            waiting = merged
            QueueEnqueueDecision(QueueEnqueueAction.ENQUEUE_REPLACE, merged)
        } else {
            QueueEnqueueDecision(QueueEnqueueAction.NONE)
        }
    }

    fun onWorkerStarted(runId: UUID) = synchronized(lock) {
        activeRunId = runId
        running = true
        waiting = null
    }

    fun onWorkerFinished(runId: UUID): QueuedSyncRequest? = synchronized(lock) {
        if (activeRunId != runId) {
            return@synchronized null
        }
        activeRunId = null
        running = false
        val followUp = pendingFollowUp
        pendingFollowUp = null
        waiting = followUp
        followUp
    }

    /**
     * Adjusts queued policy-governed work when [SyncPolicy] changes.
     * Returns `true` when an existing non-exempt waiting WorkManager job should be cancelled.
     */
    fun onPolicyChanged(previous: SyncPolicy, next: SyncPolicy): Boolean = synchronized(lock) {
        if (!running) {
            val current = waiting
            if (current != null && !isPolicyExempt(current.trigger)) {
                if (!next.autoSyncEnabled || previous.wifiOnly != next.wifiOnly) {
                    waiting = null
                    return true
                }
            }
            return false
        }
        val followUp = pendingFollowUp
        if (followUp != null && !isPolicyExempt(followUp.trigger)) {
            if (!next.autoSyncEnabled) {
                pendingFollowUp = null
            } else if (previous.wifiOnly != next.wifiOnly) {
                pendingFollowUp = followUp.copy(wifiOnly = next.wifiOnly)
            }
        }
        false
    }

    fun clearAll() = synchronized(lock) {
        waiting = null
        pendingFollowUp = null
    }

    companion object {
        internal fun isPolicyExempt(trigger: SyncActivityTrigger): Boolean =
            trigger == SyncActivityTrigger.MANUAL || trigger == SyncActivityTrigger.INITIAL_JOIN

        internal fun priorityOf(trigger: SyncActivityTrigger): Int = when (trigger) {
            SyncActivityTrigger.INITIAL_JOIN -> 5
            SyncActivityTrigger.MANUAL -> 4
            SyncActivityTrigger.LOCAL_CHANGE -> 3
            SyncActivityTrigger.FOREGROUND -> 2
            SyncActivityTrigger.AUTO -> 1
        }

        internal fun mergeRequests(
            existing: QueuedSyncRequest,
            incoming: QueuedSyncRequest,
        ): QueuedSyncRequest {
            val mergedTrigger =
                if (priorityOf(incoming.trigger) >= priorityOf(existing.trigger)) {
                    incoming.trigger
                } else {
                    existing.trigger
                }
            val mergedDelay =
                if (
                    existing.trigger == SyncActivityTrigger.LOCAL_CHANGE &&
                    incoming.trigger == SyncActivityTrigger.LOCAL_CHANGE
                ) {
                    incoming.delaySeconds
                } else {
                    minOf(existing.delaySeconds, incoming.delaySeconds)
                }
            val mergedWifiOnly = existing.wifiOnly && incoming.wifiOnly
            return QueuedSyncRequest(
                trigger = mergedTrigger,
                delaySeconds = mergedDelay,
                wifiOnly = mergedWifiOnly,
            )
        }
    }
}

class AndroidSyncScheduler private constructor(
    private val workManager: Lazy<WorkManager>,
    private val policyPort: SyncPolicyPort? = null,
    internal val coordinator: SyncQueueCoordinator = SyncQueueCoordinator(),
) : SyncSchedulerPort {
    @Volatile
    private var currentPolicy: SyncPolicy = SyncPolicy()

    private var lastObservedPolicy: SyncPolicy? = null

    @Volatile
    private var periodicScheduled: Boolean = false

    private val workEnqueueLock = Any()

    init {
        policyPort?.policy
            ?.onEach { policy ->
                val (previous, shouldInspectPersisted) = synchronized(workEnqueueLock) {
                    val prev = lastObservedPolicy
                    lastObservedPolicy = policy
                    currentPolicy = policy
                    if (prev == null) {
                        val inspect = !policy.autoSyncEnabled &&
                            !coordinator.isRunning() &&
                            !coordinator.hasWaitingWork()
                        null to inspect
                    } else if (prev != policy) {
                        val cancelWaiting = coordinator.onPolicyChanged(prev, policy)
                        if (cancelWaiting) {
                            workManager.value.cancelUniqueWork(SYNC_QUEUE_WORK)
                        }
                        val inspect = !cancelWaiting &&
                            !coordinator.isRunning() &&
                            !coordinator.hasWaitingWork() &&
                            (!policy.autoSyncEnabled || prev.wifiOnly != policy.wifiOnly)
                        prev to inspect
                    } else {
                        prev to false
                    }
                }
                if (shouldInspectPersisted) {
                    cancelPersistedNonExemptWorkIfIdle()
                }
                if (previous != null && previous != policy) {
                    cancelLegacyUniqueWorks()
                    if (periodicScheduled) {
                        schedulePeriodic(policy)
                    }
                }
            }
            ?.launchIn(CoroutineScope(SupervisorJob() + Dispatchers.IO))
    }

    override fun schedulePeriodic() = schedulePeriodic(currentPolicy)

    override fun schedulePeriodic(policy: SyncPolicy) {
        currentPolicy = policy
        periodicScheduled = true
        if (!policy.autoSyncEnabled) {
            workManager.value.cancelUniqueWork(PERIODIC_WORK)
            return
        }
        val hours = policy.periodicIntervalHours.coerceIn(1L, 24L)
        workManager.value.enqueueUniquePeriodicWork(
            PERIODIC_WORK,
            ExistingPeriodicWorkPolicy.UPDATE,
            PeriodicWorkRequestBuilder<SyncWorker>(hours, TimeUnit.HOURS)
                .setConstraints(syncNetworkConstraints(policy.wifiOnly))
                .setInputData(
                    Data.Builder()
                        .putString(KEY_TRIGGER, SyncActivityTrigger.AUTO.name)
                        .putBoolean(KEY_ENQUEUE_INTO_QUEUE, true)
                        .build(),
                )
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
                .build(),
        )
    }

    override fun scheduleAfterLocalChange() = scheduleAfterLocalChange(currentPolicy)

    override fun scheduleAfterLocalChange(policy: SyncPolicy) {
        currentPolicy = policy
        if (!policy.autoSyncEnabled) {
            return
        }
        enqueueIntoSingleQueue(
            QueuedSyncRequest(
                trigger = SyncActivityTrigger.LOCAL_CHANGE,
                delaySeconds = LOCAL_CHANGE_DELAY_SECONDS,
                wifiOnly = policy.wifiOnly,
            ),
        )
    }

    override fun scheduleAutoForeground() = scheduleAutoForeground(currentPolicy)

    override fun scheduleAutoForeground(policy: SyncPolicy) {
        currentPolicy = policy
        if (!policy.autoSyncEnabled) {
            return
        }
        enqueueIntoSingleQueue(
            QueuedSyncRequest(
                trigger = SyncActivityTrigger.AUTO,
                delaySeconds = 0L,
                wifiOnly = policy.wifiOnly,
            ),
        )
    }

    override fun scheduleForegroundPoll() = scheduleForegroundPoll(currentPolicy)

    override fun scheduleForegroundPoll(policy: SyncPolicy) {
        currentPolicy = policy
        if (!policy.autoSyncEnabled) {
            return
        }
        enqueueIntoSingleQueue(
            QueuedSyncRequest(
                trigger = SyncActivityTrigger.FOREGROUND,
                delaySeconds = 0L,
                wifiOnly = policy.wifiOnly,
            ),
        )
    }

    override fun scheduleImmediate() = scheduleImmediate(currentPolicy)

    override fun scheduleImmediate(policy: SyncPolicy) {
        enqueueIntoSingleQueue(
            QueuedSyncRequest(
                trigger = SyncActivityTrigger.MANUAL,
                delaySeconds = 0L,
                wifiOnly = false,
            ),
        )
    }

    internal suspend fun schedulePeriodicTick() {
        val policy = policyPort?.let { port ->
            try {
                port.load()
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                null
            }
        } ?: currentPolicy
        synchronized(workEnqueueLock) {
            currentPolicy = policy
        }
        if (!policy.autoSyncEnabled) {
            return
        }
        enqueueIntoSingleQueue(
            QueuedSyncRequest(
                trigger = SyncActivityTrigger.AUTO,
                delaySeconds = 0L,
                wifiOnly = policy.wifiOnly,
            ),
        )
    }

    internal fun onQueueWorkerStarted(runId: UUID) {
        synchronized(workEnqueueLock) {
            coordinator.onWorkerStarted(runId)
        }
    }

    /**
     * Marks the active queue worker finished and atomically appends any coalesced follow-up
     * into [SYNC_QUEUE_WORK]. Returns `true` when a follow-up item was appended.
     */
    internal fun onQueueWorkerFinished(runId: UUID): Boolean = synchronized(workEnqueueLock) {
        val followUp = coordinator.onWorkerFinished(runId) ?: return@synchronized false
        workManager.value.enqueueUniqueWork(
            SYNC_QUEUE_WORK,
            ExistingWorkPolicy.APPEND_OR_REPLACE,
            buildQueuedWorkRequest(followUp),
        )
        true
    }

    override fun cancelAll() {
        periodicScheduled = false
        synchronized(workEnqueueLock) {
            coordinator.clearAll()
            workManager.value.cancelUniqueWork(PERIODIC_WORK)
            workManager.value.cancelUniqueWork(SYNC_QUEUE_WORK)
            cancelLegacyUniqueWorks()
        }
    }

    /**
     * Emits whenever [SYNC_QUEUE_WORK] transitions from RUNNING to a non-running state,
     * acting as a safety net if the OS stops or cancels a worker before normal completion.
     */
    fun observeQueueTerminalEvents(): Flow<Unit> = flow {
        var wasRunning = false
        workManager.value.getWorkInfosForUniqueWorkFlow(SYNC_QUEUE_WORK).collect { infos ->
            val isRunning = infos.any { it.state == WorkInfo.State.RUNNING }
            if (wasRunning && !isRunning) {
                emit(Unit)
            }
            wasRunning = isRunning
        }
    }

    private fun enqueueIntoSingleQueue(request: QueuedSyncRequest) {
        synchronized(workEnqueueLock) {
            val decision = coordinator.enqueue(request)
            if (decision.action == QueueEnqueueAction.ENQUEUE_REPLACE && decision.request != null) {
                workManager.value.enqueueUniqueWork(
                    SYNC_QUEUE_WORK,
                    ExistingWorkPolicy.REPLACE,
                    buildQueuedWorkRequest(decision.request),
                )
            }
        }
    }

    private fun cancelPersistedNonExemptWorkIfIdle() {
        val infos = runCatching {
            workManager.value.getWorkInfosForUniqueWork(SYNC_QUEUE_WORK).get()
        }.getOrNull() ?: return
        val hasRunning = infos.any { it.state == WorkInfo.State.RUNNING }
        val hasNonExemptPending = infos.any {
            (it.state == WorkInfo.State.ENQUEUED || it.state == WorkInfo.State.BLOCKED) &&
                !it.tags.contains(TAG_POLICY_EXEMPT_WORK)
        }
        if (!hasRunning && hasNonExemptPending) {
            synchronized(workEnqueueLock) {
                if (!coordinator.isRunning() && !coordinator.hasWaitingWork()) {
                    workManager.value.cancelUniqueWork(SYNC_QUEUE_WORK)
                }
            }
        }
    }

    private fun cancelLegacyUniqueWorks() {
        workManager.value.cancelUniqueWork(LEGACY_LOCAL_CHANGE_WORK)
        workManager.value.cancelUniqueWork(LEGACY_AUTO_FOREGROUND_WORK)
        workManager.value.cancelUniqueWork(LEGACY_MANUAL_WORK)
    }

    companion object {
        fun create(context: Context, policyPort: SyncPolicyPort? = null): AndroidSyncScheduler =
            AndroidSyncScheduler(
                lazy { WorkManager.getInstance(context.applicationContext) },
                policyPort = policyPort,
            )
    }
}

class SyncWorker(
    appContext: Context,
    params: WorkerParameters,
    private val sync: SyncPort,
    private val scheduler: AndroidSyncScheduler? = null,
) : CoroutineWorker(appContext, params) {
    override suspend fun doWork(): Result {
        if (inputData.getBoolean(KEY_ENQUEUE_INTO_QUEUE, false)) {
            scheduler?.schedulePeriodicTick()
            return Result.success()
        }
        val triggerName = inputData.getString(KEY_TRIGGER)
        val trigger = triggerName?.let {
            runCatching { SyncActivityTrigger.valueOf(it) }.getOrNull()
        } ?: SyncActivityTrigger.AUTO

        val runId = id
        scheduler?.onQueueWorkerStarted(runId)
        var followUpAppended = false
        return try {
            val outcome = runSyncWork(sync, trigger)
            followUpAppended = scheduler?.onQueueWorkerFinished(runId) ?: false
            if (followUpAppended) {
                // Return success so WorkManager proceeds to the appended follow-up work item
                // immediately with a fresh retry budget rather than failing/cancelling the chain.
                Result.success()
            } else {
                when (outcome) {
                    SyncWorkOutcome.SUCCESS -> Result.success()
                    SyncWorkOutcome.RETRY ->
                        if (runAttemptCount >= MAX_SYNC_RETRY_ATTEMPTS) Result.failure() else Result.retry()
                    SyncWorkOutcome.FAILURE -> Result.failure()
                }
            }
        } catch (error: CancellationException) {
            if (!followUpAppended) {
                scheduler?.onQueueWorkerFinished(runId)
            }
            throw error
        } catch (error: Throwable) {
            if (!followUpAppended) {
                scheduler?.onQueueWorkerFinished(runId)
            }
            throw error
        }
    }
}

internal enum class SyncWorkOutcome { SUCCESS, RETRY, FAILURE }

internal suspend fun runSyncWork(
    sync: SyncPort,
    trigger: SyncActivityTrigger = SyncActivityTrigger.AUTO,
): SyncWorkOutcome {
    val status = try {
        sync.status()
    } catch (error: CancellationException) {
        throw error
    } catch (_: Exception) {
        return SyncWorkOutcome.RETRY
    }
    if (status.state in setOf(
            SyncLifecycleState.DISABLED,
            SyncLifecycleState.LOCKED,
            SyncLifecycleState.PAUSED,
        )
    ) return SyncWorkOutcome.SUCCESS
    if (status.state == SyncLifecycleState.SYNCING) {
        return if (trigger == SyncActivityTrigger.MANUAL || trigger == SyncActivityTrigger.LOCAL_CHANGE) {
            SyncWorkOutcome.RETRY
        } else {
            SyncWorkOutcome.SUCCESS
        }
    }
    if (status.state == SyncLifecycleState.ERROR &&
        trigger != SyncActivityTrigger.MANUAL &&
        status.lastError?.retryable == false
    ) {
        return SyncWorkOutcome.FAILURE
    }

    return try {
        sync.runWithTrigger(trigger)
        SyncWorkOutcome.SUCCESS
    } catch (error: CancellationException) {
        throw error
    } catch (error: Exception) {
        val message = error.message.orEmpty()
        if (message.contains("already in progress", ignoreCase = true)) {
            return if (trigger == SyncActivityTrigger.MANUAL || trigger == SyncActivityTrigger.LOCAL_CHANGE) {
                SyncWorkOutcome.RETRY
            } else {
                SyncWorkOutcome.SUCCESS
            }
        }
        val refreshed = runCatching { sync.status() }.getOrNull()
        if (refreshed?.lastError?.retryable == true) SyncWorkOutcome.RETRY else SyncWorkOutcome.FAILURE
    }
}

class SyncWorkerFactory(
    private val sync: SyncPort,
    private val scheduler: AndroidSyncScheduler? = null,
) : WorkerFactory() {
    override fun createWorker(
        appContext: Context,
        workerClassName: String,
        workerParameters: WorkerParameters,
    ): ListenableWorker? = if (workerClassName == SyncWorker::class.java.name) {
        SyncWorker(appContext, workerParameters, sync, scheduler)
    } else {
        null
    }
}

internal fun buildQueuedWorkRequest(
    request: QueuedSyncRequest,
    sdkInt: Int = Build.VERSION.SDK_INT,
): OneTimeWorkRequest {
    val builder = OneTimeWorkRequestBuilder<SyncWorker>()
        .setConstraints(syncNetworkConstraints(wifiOnly = request.wifiOnly))
        .setInputData(Data.Builder().putString(KEY_TRIGGER, request.trigger.name).build())
        .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
    if (SyncQueueCoordinator.isPolicyExempt(request.trigger)) {
        builder.addTag(TAG_POLICY_EXEMPT_WORK)
    }
    if (request.delaySeconds > 0L) {
        builder.setInitialDelay(request.delaySeconds, TimeUnit.SECONDS)
    }
    // Use expedited scheduling for immediate manual syncs on Android 12+ (API 31+),
    // where WorkManager uses expedited jobs without requiring a foreground-service notification.
    if (
        request.trigger == SyncActivityTrigger.MANUAL &&
        request.delaySeconds == 0L &&
        sdkInt >= Build.VERSION_CODES.S
    ) {
        builder.setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST)
    }
    return builder.build()
}

private const val PERIODIC_WORK = "sona-sync-periodic"
internal const val SYNC_QUEUE_WORK = "sona-sync-queue"
private const val LEGACY_LOCAL_CHANGE_WORK = "sona-sync-local-change"
private const val LEGACY_AUTO_FOREGROUND_WORK = "sona-sync-auto-foreground"
private const val LEGACY_MANUAL_WORK = "sona-sync-manual"
private const val KEY_TRIGGER = "sync_trigger"
private const val KEY_ENQUEUE_INTO_QUEUE = "sync_enqueue_into_queue"
internal const val TAG_POLICY_EXEMPT_WORK = "sona-sync-policy-exempt"
private const val LOCAL_CHANGE_DELAY_SECONDS = 15L
private const val MAX_SYNC_RETRY_ATTEMPTS = 5
internal const val FOREGROUND_RESUME_SYNC_DEBOUNCE_MS = 30_000L

fun shouldTriggerForegroundResumeSync(
    status: SyncStatus,
    policy: SyncPolicy,
    nowElapsedMs: Long,
    lastTriggeredElapsedMs: Long?,
    minIntervalMs: Long = FOREGROUND_RESUME_SYNC_DEBOUNCE_MS,
): Boolean {
    if (!policy.autoSyncEnabled) return false
    if (status.state in setOf(
            SyncLifecycleState.DISABLED,
            SyncLifecycleState.LOCKED,
            SyncLifecycleState.PAUSED,
            SyncLifecycleState.SYNCING,
        )
    ) {
        return false
    }
    if (status.state == SyncLifecycleState.ERROR && status.lastError?.retryable != true) {
        return false
    }
    return lastTriggeredElapsedMs == null || (nowElapsedMs - lastTriggeredElapsedMs) >= minIntervalMs
}

internal fun syncNetworkConstraints(wifiOnly: Boolean = false) = Constraints.Builder()
    .setRequiredNetworkType(if (wifiOnly) NetworkType.UNMETERED else NetworkType.CONNECTED)
    .build()
