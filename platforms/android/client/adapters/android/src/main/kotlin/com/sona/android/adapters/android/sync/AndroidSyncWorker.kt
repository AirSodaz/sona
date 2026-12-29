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
import com.sona.android.application.sync.SyncContentionException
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
    val retryAttemptOffset: Int = 0,
)

internal data class PersistedPendingWork(
    val trigger: SyncActivityTrigger,
    val runAttemptCount: Int,
    val wifiOnly: Boolean,
    val retryAttemptOffset: Int = 0,
)

internal sealed interface PersistedReconciliationAction {
    data object None : PersistedReconciliationAction
    data object Cancel : PersistedReconciliationAction
    data class Rebuild(
        val request: QueuedSyncRequest,
        val isRetry: Boolean,
        val retryAttemptCount: Int,
    ) : PersistedReconciliationAction
}

internal enum class QueueEnqueueAction {
    NONE,
    ENQUEUE_REPLACE,
}

internal data class QueueEnqueueDecision(
    val action: QueueEnqueueAction,
    val request: QueuedSyncRequest? = null,
)

internal sealed interface QueueFinishAction {
    data object None : QueueFinishAction
    data object RetryCurrent : QueueFinishAction
    data class AppendFollowUp(val request: QueuedSyncRequest) : QueueFinishAction
}

internal sealed interface PolicyQueueAction {
    data object None : PolicyQueueAction
    data object CancelWaiting : PolicyQueueAction
    data class ReplaceWaiting(val request: QueuedSyncRequest) : PolicyQueueAction
}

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
    internal data class WaitingSnapshot(
        val waiting: QueuedSyncRequest?,
        val waitingIsRetry: Boolean,
        val waitingRetryAttemptCount: Int,
    )

    private var waiting: QueuedSyncRequest? = null
    private var waitingIsRetry: Boolean = false
    // Stores the next 0-based attempt index to execute (i.e. failedAttemptCount + 1).
    private var waitingRetryAttemptCount: Int = 0
    private var pendingFollowUp: QueuedSyncRequest? = null

    fun isRunning(): Boolean = synchronized(lock) { running }

    fun hasWaitingWork(): Boolean = synchronized(lock) { waiting != null }

    fun captureWaiting(): WaitingSnapshot = synchronized(lock) {
        WaitingSnapshot(waiting, waitingIsRetry, waitingRetryAttemptCount)
    }

    fun restoreWaitingSnapshot(snapshot: WaitingSnapshot) = synchronized(lock) {
        if (!running) {
            waiting = snapshot.waiting
            waitingIsRetry = snapshot.waitingIsRetry
            waitingRetryAttemptCount = snapshot.waitingRetryAttemptCount
        }
    }

    fun clearWaiting() = synchronized(lock) {
        waiting = null
        waitingIsRetry = false
        waitingRetryAttemptCount = 0
    }

    fun enqueue(incoming: QueuedSyncRequest): QueueEnqueueDecision = synchronized(lock) {
        if (running) {
            pendingFollowUp = pendingFollowUp?.let { mergeRequests(it, incoming) } ?: incoming
            return QueueEnqueueDecision(QueueEnqueueAction.NONE)
        }
        val current = waiting
        if (current == null) {
            waiting = incoming
            waitingIsRetry = false
            waitingRetryAttemptCount = 0
            return QueueEnqueueDecision(QueueEnqueueAction.ENQUEUE_REPLACE, incoming)
        }
        if (waitingIsRetry) {
            // Preserve WorkManager's exponential backoff and retry budget during the wait window
            // between retry attempts, matching onWorkerFinished's follow-up rules.
            val isExemptPreemption =
                isPolicyExempt(incoming.trigger) && priorityOf(incoming.trigger) > priorityOf(current.trigger)
            if (isExemptPreemption) {
                val fresh = incoming.copy(retryAttemptOffset = 0)
                waiting = fresh
                waitingIsRetry = false
                waitingRetryAttemptCount = 0
                return QueueEnqueueDecision(QueueEnqueueAction.ENQUEUE_REPLACE, fresh)
            }
            val isUpgrading =
                priorityOf(incoming.trigger) > priorityOf(current.trigger) ||
                    (current.wifiOnly && !incoming.wifiOnly)
            if (!isUpgrading) {
                return QueueEnqueueDecision(QueueEnqueueAction.NONE)
            }
            val backoffSeconds = retryBackoffSeconds((waitingRetryAttemptCount - 1).coerceAtLeast(0))
            val merged = mergeRequests(current, incoming).copy(
                delaySeconds = maxOf(incoming.delaySeconds, backoffSeconds),
                retryAttemptOffset = waitingRetryAttemptCount,
            )
            waiting = merged
            waitingIsRetry = true
            return QueueEnqueueDecision(QueueEnqueueAction.ENQUEUE_REPLACE, merged)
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

    fun restoreWaiting(
        request: QueuedSyncRequest,
        isRetry: Boolean = false,
        retryAttemptCount: Int = 0,
    ) = synchronized(lock) {
        if (!running && waiting == null) {
            waiting = request
            waitingIsRetry = isRetry
            waitingRetryAttemptCount = retryAttemptCount.coerceAtLeast(0)
        }
    }

    fun onWorkerStarted(runId: UUID) = synchronized(lock) {
        activeRunId = runId
        running = true
        waiting = null
        waitingIsRetry = false
        waitingRetryAttemptCount = 0
    }

    fun onWorkerFinished(
        runId: UUID,
        retryCurrent: Boolean = false,
        activeRequest: QueuedSyncRequest? = null,
        canRetryCurrent: Boolean = false,
        runAttemptCount: Int = 0,
        currentPolicy: SyncPolicy? = null,
    ): QueueFinishAction = synchronized(lock) {
        if (activeRunId != runId) {
            return@synchronized QueueFinishAction.None
        }
        activeRunId = null
        running = false
        val followUp = pendingFollowUp
        pendingFollowUp = null
        if (followUp == null) {
            return@synchronized if (retryCurrent && canRetryCurrent) {
                resolveActiveRetryAction(
                    activeRequest = activeRequest,
                    currentPolicy = currentPolicy,
                    runAttemptCount = runAttemptCount,
                )
            } else {
                waiting = null
                waitingIsRetry = false
                waitingRetryAttemptCount = 0
                QueueFinishAction.None
            }
        }
        if (!retryCurrent) {
            val fresh = followUp.copy(retryAttemptOffset = 0)
            waiting = fresh
            waitingIsRetry = false
            waitingRetryAttemptCount = 0
            return@synchronized QueueFinishAction.AppendFollowUp(fresh)
        }

        // Preserve manual/initial-join preemption when the incoming request is policy-exempt
        // and strictly higher priority (or the active run exhausted its retry budget).
        val isExemptPreemption = isPolicyExempt(followUp.trigger) && (
            activeRequest == null ||
                priorityOf(followUp.trigger) > priorityOf(activeRequest.trigger) ||
                !canRetryCurrent
            )
        if (isExemptPreemption) {
            val fresh = followUp.copy(retryAttemptOffset = 0)
            waiting = fresh
            waitingIsRetry = false
            waitingRetryAttemptCount = 0
            return@synchronized QueueFinishAction.AppendFollowUp(fresh)
        }

        val isUpgradingRetry = activeRequest != null && (
            priorityOf(followUp.trigger) > priorityOf(activeRequest.trigger) ||
                (activeRequest.wifiOnly && !followUp.wifiOnly)
            )
        if (!canRetryCurrent) {
            return@synchronized if (isUpgradingRetry) {
                if (currentPolicy != null && !isPolicyExempt(followUp.trigger) && !currentPolicy.autoSyncEnabled) {
                    waiting = null
                    waitingIsRetry = false
                    waitingRetryAttemptCount = 0
                    QueueFinishAction.None
                } else {
                    val fresh = followUp.copy(
                        wifiOnly = when {
                            isPolicyExempt(followUp.trigger) -> false
                            currentPolicy != null -> currentPolicy.wifiOnly
                            else -> followUp.wifiOnly
                        },
                        retryAttemptOffset = 0,
                    )
                    waiting = fresh
                    waitingIsRetry = false
                    waitingRetryAttemptCount = 0
                    QueueFinishAction.AppendFollowUp(fresh)
                }
            } else {
                waiting = null
                waitingIsRetry = false
                waitingRetryAttemptCount = 0
                QueueFinishAction.None
            }
        }

        if (isUpgradingRetry) {
            if (currentPolicy != null && !isPolicyExempt(followUp.trigger) && !currentPolicy.autoSyncEnabled) {
                waiting = null
                waitingIsRetry = false
                waitingRetryAttemptCount = 0
                return@synchronized QueueFinishAction.None
            }
            val normalizedAttemptCount = runAttemptCount.coerceAtLeast(0)
            // Replacing Result.retry() with a fresh OneTimeWorkRequest resets WorkManager's
            // runAttemptCount to 0, so advance the offset to the next attempt index (+1).
            val nextAttemptCount = normalizedAttemptCount + 1
            val backoffSeconds = retryBackoffSeconds(normalizedAttemptCount)
            val merged = mergeRequests(activeRequest, followUp).copy(
                delaySeconds = maxOf(followUp.delaySeconds, backoffSeconds),
                wifiOnly = when {
                    isPolicyExempt(followUp.trigger) -> false
                    currentPolicy != null -> currentPolicy.wifiOnly
                    else -> activeRequest.wifiOnly && followUp.wifiOnly
                },
                retryAttemptOffset = nextAttemptCount,
            )
            waiting = merged
            waitingIsRetry = true
            waitingRetryAttemptCount = nextAttemptCount
            QueueFinishAction.AppendFollowUp(merged)
        } else {
            // Keep the active worker's higher priority, looser network constraint,
            // retry budget, and exponential backoff; the follow-up is covered by the retry.
            resolveActiveRetryAction(
                activeRequest = activeRequest,
                currentPolicy = currentPolicy,
                runAttemptCount = runAttemptCount,
            )
        }
    }

    private fun resolveActiveRetryAction(
        activeRequest: QueuedSyncRequest?,
        currentPolicy: SyncPolicy?,
        runAttemptCount: Int,
    ): QueueFinishAction {
        val normalizedAttemptCount = runAttemptCount.coerceAtLeast(0)
        val nextAttemptCount = normalizedAttemptCount + 1
        if (currentPolicy != null && activeRequest != null && !isPolicyExempt(activeRequest.trigger)) {
            if (!currentPolicy.autoSyncEnabled) {
                waiting = null
                waitingIsRetry = false
                waitingRetryAttemptCount = 0
                return QueueFinishAction.None
            }
            if (activeRequest.wifiOnly != currentPolicy.wifiOnly) {
                val updated = activeRequest.copy(
                    delaySeconds = retryBackoffSeconds(normalizedAttemptCount),
                    wifiOnly = currentPolicy.wifiOnly,
                    retryAttemptOffset = nextAttemptCount,
                )
                waiting = updated
                waitingIsRetry = true
                waitingRetryAttemptCount = nextAttemptCount
                return QueueFinishAction.AppendFollowUp(updated)
            }
        }
        waiting = activeRequest
        waitingIsRetry = activeRequest != null
        waitingRetryAttemptCount = nextAttemptCount
        return QueueFinishAction.RetryCurrent
    }

    /**
     * Adjusts queued policy-governed work when [SyncPolicy] changes.
     */
    fun onPolicyChanged(previous: SyncPolicy, next: SyncPolicy): PolicyQueueAction = synchronized(lock) {
        if (!running) {
            val current = waiting
            if (current != null && !isPolicyExempt(current.trigger)) {
                if (!next.autoSyncEnabled) {
                    waiting = null
                    waitingIsRetry = false
                    waitingRetryAttemptCount = 0
                    return PolicyQueueAction.CancelWaiting
                }
                if (previous.wifiOnly != next.wifiOnly) {
                    val delay = if (waitingIsRetry) {
                        maxOf(
                            current.delaySeconds,
                            retryBackoffSeconds((waitingRetryAttemptCount - 1).coerceAtLeast(0)),
                        )
                    } else {
                        current.delaySeconds
                    }
                    val updated = current.copy(
                        wifiOnly = next.wifiOnly,
                        delaySeconds = delay,
                        retryAttemptOffset = if (waitingIsRetry) waitingRetryAttemptCount else 0,
                    )
                    waiting = updated
                    return PolicyQueueAction.ReplaceWaiting(updated)
                }
            }
            return PolicyQueueAction.None
        }
        val followUp = pendingFollowUp
        if (followUp != null && !isPolicyExempt(followUp.trigger)) {
            if (!next.autoSyncEnabled) {
                pendingFollowUp = null
            } else if (previous.wifiOnly != next.wifiOnly) {
                pendingFollowUp = followUp.copy(wifiOnly = next.wifiOnly)
            }
        }
        PolicyQueueAction.None
    }

    fun clearAll() = synchronized(lock) {
        waiting = null
        waitingIsRetry = false
        waitingRetryAttemptCount = 0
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

        internal fun retryBackoffSeconds(runAttemptCount: Int): Long {
            val shift = runAttemptCount.coerceIn(0, 4)
            return (30L shl shift).coerceAtMost(300L)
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

    private var scheduleVersion: Long = 0L

    private val workEnqueueLock = Any()

    init {
        policyPort?.policy
            ?.onEach { policy ->
                val (previous, shouldInspectPersisted, expectedVersion) = synchronized(workEnqueueLock) {
                    val prev = lastObservedPolicy
                    lastObservedPolicy = policy
                    currentPolicy = policy
                    val nextVersion = ++scheduleVersion
                    if (prev == null) {
                        cancelLegacyUniqueWorks()
                        val inspect = !coordinator.isRunning() && !coordinator.hasWaitingWork()
                        Triple(null, inspect, nextVersion)
                    } else if (prev != policy) {
                        cancelLegacyUniqueWorks()
                        val previousWaiting = coordinator.captureWaiting()
                        val action = coordinator.onPolicyChanged(prev, policy)
                        try {
                            when (action) {
                                PolicyQueueAction.CancelWaiting ->
                                    workManager.value.cancelUniqueWork(SYNC_QUEUE_WORK)
                                is PolicyQueueAction.ReplaceWaiting ->
                                    workManager.value.enqueueUniqueWork(
                                        SYNC_QUEUE_WORK,
                                        ExistingWorkPolicy.REPLACE,
                                        buildQueuedWorkRequest(action.request),
                                    )
                                PolicyQueueAction.None -> Unit
                            }
                        } catch (error: Throwable) {
                            if (action is PolicyQueueAction.ReplaceWaiting) {
                                coordinator.restoreWaitingSnapshot(previousWaiting)
                            }
                            throw error
                        }
                        if (periodicScheduled) {
                            applyPeriodicScheduleLocked(policy)
                        }
                        val inspect = action == PolicyQueueAction.None &&
                            !coordinator.isRunning() &&
                            !coordinator.hasWaitingWork() &&
                            (!policy.autoSyncEnabled || prev.wifiOnly != policy.wifiOnly)
                        Triple(prev, inspect, nextVersion)
                    } else {
                        Triple(prev, false, null)
                    }
                }
                if (shouldInspectPersisted) {
                    reconcilePersistedNonExemptWorkIfIdle(
                        policy = policy,
                        expectedVersion = expectedVersion,
                    )
                }
            }
            ?.launchIn(CoroutineScope(SupervisorJob() + Dispatchers.IO))
    }

    override fun schedulePeriodic() = schedulePeriodic(readCurrentPolicy())

    override fun schedulePeriodic(policy: SyncPolicy) {
        synchronized(workEnqueueLock) {
            if (lastObservedPolicy == null) {
                currentPolicy = policy
            }
            scheduleVersion += 1
            periodicScheduled = true
            applyPeriodicScheduleLocked(policy)
        }
    }

    private fun applyPeriodicScheduleLocked(policy: SyncPolicy) {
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

    override fun scheduleAfterLocalChange() = scheduleAfterLocalChange(readCurrentPolicy())

    override fun scheduleAfterLocalChange(policy: SyncPolicy) {
        seedPolicyIfUnobserved(policy)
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

    override fun scheduleAutoForeground() = scheduleAutoForeground(readCurrentPolicy())

    override fun scheduleAutoForeground(policy: SyncPolicy) {
        seedPolicyIfUnobserved(policy)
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

    override fun scheduleForegroundPoll() = scheduleForegroundPoll(readCurrentPolicy())

    override fun scheduleForegroundPoll(policy: SyncPolicy) {
        seedPolicyIfUnobserved(policy)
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

    override fun scheduleImmediate() = scheduleImmediate(readCurrentPolicy())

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
        val loadedPolicy = policyPort?.let { port ->
            try {
                port.load()
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                null
            }
        }
        val policy = synchronized(workEnqueueLock) {
            if (lastObservedPolicy == null && loadedPolicy != null) {
                currentPolicy = loadedPolicy
                loadedPolicy
            } else {
                currentPolicy
            }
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

    private fun readCurrentPolicy(): SyncPolicy = synchronized(workEnqueueLock) { currentPolicy }

    private fun seedPolicyIfUnobserved(policy: SyncPolicy) {
        synchronized(workEnqueueLock) {
            if (lastObservedPolicy == null) {
                currentPolicy = policy
            }
        }
    }

    internal fun onQueueWorkerStarted(runId: UUID) {
        synchronized(workEnqueueLock) {
            scheduleVersion += 1
            coordinator.onWorkerStarted(runId)
        }
    }

    /**
     * Marks the active queue worker finished and atomically decides whether to retry in place
     * or append a coalesced/upgraded follow-up into [SYNC_QUEUE_WORK].
     */
    internal fun onQueueWorkerFinished(
        runId: UUID,
        retryCurrent: Boolean = false,
        activeRequest: QueuedSyncRequest? = null,
        canRetryCurrent: Boolean = false,
        runAttemptCount: Int = 0,
    ): QueueFinishAction = synchronized(workEnqueueLock) {
        scheduleVersion += 1
        val action = coordinator.onWorkerFinished(
            runId = runId,
            retryCurrent = retryCurrent,
            activeRequest = activeRequest,
            canRetryCurrent = canRetryCurrent,
            runAttemptCount = runAttemptCount,
            currentPolicy = currentPolicy,
        )
        if (action is QueueFinishAction.AppendFollowUp) {
            try {
                workManager.value.enqueueUniqueWork(
                    SYNC_QUEUE_WORK,
                    ExistingWorkPolicy.APPEND_OR_REPLACE,
                    buildQueuedWorkRequest(action.request),
                )
            } catch (error: Throwable) {
                coordinator.clearWaiting()
                throw error
            }
        }
        action
    }

    override fun cancelAll() {
        synchronized(workEnqueueLock) {
            scheduleVersion += 1
            periodicScheduled = false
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
            scheduleVersion += 1
            val previousWaiting = coordinator.captureWaiting()
            val decision = coordinator.enqueue(request)
            if (decision.action == QueueEnqueueAction.ENQUEUE_REPLACE && decision.request != null) {
                try {
                    workManager.value.enqueueUniqueWork(
                        SYNC_QUEUE_WORK,
                        ExistingWorkPolicy.REPLACE,
                        buildQueuedWorkRequest(decision.request),
                    )
                } catch (error: Throwable) {
                    coordinator.restoreWaitingSnapshot(previousWaiting)
                    throw error
                }
            }
        }
    }

    private fun reconcilePersistedNonExemptWorkIfIdle(
        policy: SyncPolicy,
        expectedVersion: Long?,
    ) {
        val infos = runCatching {
            workManager.value.getWorkInfosForUniqueWork(SYNC_QUEUE_WORK).get()
        }.getOrNull() ?: return
        val hasRunning = infos.any { it.state == WorkInfo.State.RUNNING }
        val pendingInfos = infos.filter {
            it.state == WorkInfo.State.ENQUEUED || it.state == WorkInfo.State.BLOCKED
        }
        val nonExemptPending = pendingInfos.filterNot { it.tags.contains(TAG_POLICY_EXEMPT_WORK) }
        val hasExemptPending = pendingInfos.any { it.tags.contains(TAG_POLICY_EXEMPT_WORK) }
        if (hasRunning || nonExemptPending.isEmpty() || hasExemptPending) {
            return
        }
        val action = planPersistedWorkReconciliation(
            policy = policy,
            pendingItems = nonExemptPending.map { info ->
                PersistedPendingWork(
                    trigger = extractTriggerFromTags(info.tags),
                    runAttemptCount = info.runAttemptCount,
                    wifiOnly = info.constraints.requiredNetworkType == NetworkType.UNMETERED,
                    retryAttemptOffset = extractRetryOffsetFromTags(info.tags),
                )
            },
        )
        if (action == PersistedReconciliationAction.None) {
            return
        }
        synchronized(workEnqueueLock) {
            if (expectedVersion != null && scheduleVersion != expectedVersion) {
                return
            }
            if (coordinator.isRunning() || coordinator.hasWaitingWork()) {
                return
            }
            when (action) {
                PersistedReconciliationAction.None -> Unit
                PersistedReconciliationAction.Cancel -> {
                    workManager.value.cancelUniqueWork(SYNC_QUEUE_WORK)
                }
                is PersistedReconciliationAction.Rebuild -> {
                    val previousWaiting = coordinator.captureWaiting()
                    coordinator.restoreWaiting(
                        request = action.request,
                        isRetry = action.isRetry,
                        retryAttemptCount = action.retryAttemptCount,
                    )
                    try {
                        workManager.value.enqueueUniqueWork(
                            SYNC_QUEUE_WORK,
                            ExistingWorkPolicy.REPLACE,
                            buildQueuedWorkRequest(action.request),
                        )
                    } catch (error: Throwable) {
                        coordinator.restoreWaitingSnapshot(previousWaiting)
                        throw error
                    }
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
        val retryAttemptOffset = inputData.getInt(KEY_RETRY_ATTEMPT_OFFSET, 0).coerceAtLeast(0)
        val effectiveAttemptCount = runAttemptCount + retryAttemptOffset
        val activeRequest = QueuedSyncRequest(
            trigger = trigger,
            delaySeconds = 0L,
            wifiOnly = inputData.getBoolean(
                KEY_WIFI_ONLY,
                !SyncQueueCoordinator.isPolicyExempt(trigger),
            ),
            retryAttemptOffset = retryAttemptOffset,
        )
        scheduler?.onQueueWorkerStarted(runId)
        var finishedNotified = false
        return try {
            val outcome = runSyncWork(sync, trigger)
            val canRetryCurrent = effectiveAttemptCount < MAX_SYNC_RETRY_ATTEMPTS
            val finishAction = if (scheduler != null) {
                finishedNotified = true
                scheduler.onQueueWorkerFinished(
                    runId = runId,
                    retryCurrent = outcome == SyncWorkOutcome.RETRY,
                    activeRequest = activeRequest,
                    canRetryCurrent = canRetryCurrent,
                    runAttemptCount = effectiveAttemptCount,
                )
            } else {
                null
            }
            when (finishAction) {
                is QueueFinishAction.AppendFollowUp -> Result.success()
                QueueFinishAction.RetryCurrent -> Result.retry()
                QueueFinishAction.None -> when (outcome) {
                    SyncWorkOutcome.SUCCESS -> Result.success()
                    SyncWorkOutcome.RETRY, SyncWorkOutcome.FAILURE -> Result.failure()
                }
                null -> when (outcome) {
                    SyncWorkOutcome.SUCCESS -> Result.success()
                    SyncWorkOutcome.RETRY -> if (canRetryCurrent) Result.retry() else Result.failure()
                    SyncWorkOutcome.FAILURE -> Result.failure()
                }
            }
        } catch (error: CancellationException) {
            if (!finishedNotified) {
                scheduler?.onQueueWorkerFinished(runId)
            }
            throw error
        } catch (error: Throwable) {
            if (!finishedNotified) {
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
        return if (
            SyncQueueCoordinator.isPolicyExempt(trigger) ||
            trigger == SyncActivityTrigger.LOCAL_CHANGE
        ) {
            SyncWorkOutcome.RETRY
        } else {
            SyncWorkOutcome.SUCCESS
        }
    }
    if (status.state == SyncLifecycleState.ERROR &&
        !SyncQueueCoordinator.isPolicyExempt(trigger) &&
        status.lastError?.retryable == false
    ) {
        return SyncWorkOutcome.FAILURE
    }

    return try {
        sync.runWithTrigger(trigger)
        SyncWorkOutcome.SUCCESS
    } catch (error: CancellationException) {
        throw error
    } catch (error: SyncContentionException) {
        return if (
            SyncQueueCoordinator.isPolicyExempt(trigger) ||
            trigger == SyncActivityTrigger.LOCAL_CHANGE
        ) {
            SyncWorkOutcome.RETRY
        } else {
            SyncWorkOutcome.SUCCESS
        }
    } catch (_: Exception) {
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

internal fun planPersistedWorkReconciliation(
    policy: SyncPolicy,
    pendingItems: List<PersistedPendingWork>,
): PersistedReconciliationAction {
    if (pendingItems.isEmpty()) {
        return PersistedReconciliationAction.None
    }
    if (!policy.autoSyncEnabled) {
        return PersistedReconciliationAction.Cancel
    }
    if (pendingItems.all { it.wifiOnly == policy.wifiOnly }) {
        return PersistedReconciliationAction.None
    }
    val restoredTrigger = pendingItems
        .map { it.trigger }
        .maxByOrNull { SyncQueueCoordinator.priorityOf(it) }
        ?: SyncActivityTrigger.AUTO
    val maxNextAttempt = pendingItems.maxOfOrNull {
        it.runAttemptCount.coerceAtLeast(0) + it.retryAttemptOffset.coerceAtLeast(0)
    } ?: 0
    val isRetry = maxNextAttempt > 0
    val backoffAttemptIndex = (maxNextAttempt - 1).coerceAtLeast(0)
    val delaySeconds = when {
        isRetry -> SyncQueueCoordinator.retryBackoffSeconds(backoffAttemptIndex)
        restoredTrigger == SyncActivityTrigger.LOCAL_CHANGE -> LOCAL_CHANGE_DELAY_SECONDS
        else -> 0L
    }
    val rebuilt = QueuedSyncRequest(
        trigger = restoredTrigger,
        delaySeconds = delaySeconds,
        wifiOnly = policy.wifiOnly,
        retryAttemptOffset = if (isRetry) maxNextAttempt else 0,
    )
    return PersistedReconciliationAction.Rebuild(
        request = rebuilt,
        isRetry = isRetry,
        retryAttemptCount = maxNextAttempt,
    )
}

internal fun buildQueuedWorkRequest(
    request: QueuedSyncRequest,
    sdkInt: Int = Build.VERSION.SDK_INT,
): OneTimeWorkRequest {
    val builder = OneTimeWorkRequestBuilder<SyncWorker>()
        .setConstraints(syncNetworkConstraints(wifiOnly = request.wifiOnly))
        .setInputData(
            Data.Builder()
                .putString(KEY_TRIGGER, request.trigger.name)
                .putBoolean(KEY_WIFI_ONLY, request.wifiOnly)
                .putInt(KEY_RETRY_ATTEMPT_OFFSET, request.retryAttemptOffset.coerceAtLeast(0))
                .build(),
        )
        .addTag(triggerTag(request.trigger))
        .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
    if (request.retryAttemptOffset > 0) {
        builder.addTag(retryOffsetTag(request.retryAttemptOffset))
    }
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

internal fun triggerTag(trigger: SyncActivityTrigger): String = "$TAG_TRIGGER_PREFIX${trigger.name}"

internal fun retryOffsetTag(offset: Int): String = "$TAG_RETRY_OFFSET_PREFIX${offset.coerceAtLeast(0)}"

internal fun extractTriggerFromTags(tags: Set<String>): SyncActivityTrigger =
    tags.firstOrNull { it.startsWith(TAG_TRIGGER_PREFIX) }
        ?.removePrefix(TAG_TRIGGER_PREFIX)
        ?.let { name -> runCatching { SyncActivityTrigger.valueOf(name) }.getOrNull() }
        ?: SyncActivityTrigger.AUTO

internal fun extractRetryOffsetFromTags(tags: Set<String>): Int =
    tags.firstOrNull { it.startsWith(TAG_RETRY_OFFSET_PREFIX) }
        ?.removePrefix(TAG_RETRY_OFFSET_PREFIX)
        ?.toIntOrNull()
        ?.coerceAtLeast(0)
        ?: 0

private const val PERIODIC_WORK = "sona-sync-periodic"
internal const val SYNC_QUEUE_WORK = "sona-sync-queue"
private const val LEGACY_LOCAL_CHANGE_WORK = "sona-sync-local-change"
private const val LEGACY_AUTO_FOREGROUND_WORK = "sona-sync-auto-foreground"
private const val LEGACY_MANUAL_WORK = "sona-sync-manual"
private const val KEY_TRIGGER = "sync_trigger"
internal const val KEY_WIFI_ONLY = "sync_wifi_only"
internal const val KEY_RETRY_ATTEMPT_OFFSET = "sync_retry_attempt_offset"
private const val KEY_ENQUEUE_INTO_QUEUE = "sync_enqueue_into_queue"
internal const val TAG_POLICY_EXEMPT_WORK = "sona-sync-policy-exempt"
internal const val TAG_TRIGGER_PREFIX = "sona-sync-trigger:"
internal const val TAG_RETRY_OFFSET_PREFIX = "sona-sync-retry-offset:"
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
