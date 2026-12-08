package com.sona.android.adapters.android.sync

import android.content.Context
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.Data
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.ListenableWorker
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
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
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.launchIn
import kotlinx.coroutines.flow.onEach

class AndroidSyncScheduler private constructor(
    private val workManager: Lazy<WorkManager>,
    policyPort: SyncPolicyPort? = null,
) : SyncSchedulerPort {
    @Volatile
    private var currentPolicy: SyncPolicy = SyncPolicy()

    @Volatile
    private var periodicScheduled: Boolean = false

    init {
        policyPort?.policy
            ?.onEach { policy ->
                val previous = currentPolicy
                val changed = previous != policy
                currentPolicy = policy
                if (changed) {
                    if (!policy.autoSyncEnabled) {
                        workManager.value.cancelUniqueWork(LOCAL_CHANGE_WORK)
                        workManager.value.cancelUniqueWork(AUTO_FOREGROUND_WORK)
                    } else if (previous.wifiOnly != policy.wifiOnly) {
                        // Drop queued work with stale network constraints so future syncs re-enqueue cleanly.
                        workManager.value.cancelUniqueWork(LOCAL_CHANGE_WORK)
                        workManager.value.cancelUniqueWork(AUTO_FOREGROUND_WORK)
                    }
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
                .setInputData(Data.Builder().putString(KEY_TRIGGER, SyncActivityTrigger.AUTO.name).build())
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
                .build(),
        )
    }

    override fun scheduleAfterLocalChange() = scheduleAfterLocalChange(currentPolicy)

    override fun scheduleAfterLocalChange(policy: SyncPolicy) {
        currentPolicy = policy
        if (!policy.autoSyncEnabled) {
            workManager.value.cancelUniqueWork(LOCAL_CHANGE_WORK)
            return
        }
        workManager.value.enqueueUniqueWork(
            LOCAL_CHANGE_WORK,
            ExistingWorkPolicy.REPLACE,
            OneTimeWorkRequestBuilder<SyncWorker>()
                .setInitialDelay(15, TimeUnit.SECONDS)
                .setConstraints(syncNetworkConstraints(policy.wifiOnly))
                .setInputData(Data.Builder().putString(KEY_TRIGGER, SyncActivityTrigger.LOCAL_CHANGE.name).build())
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
                .build(),
        )
    }

    override fun scheduleAutoForeground() = scheduleAutoForeground(currentPolicy)

    override fun scheduleAutoForeground(policy: SyncPolicy) {
        currentPolicy = policy
        if (!policy.autoSyncEnabled) {
            workManager.value.cancelUniqueWork(AUTO_FOREGROUND_WORK)
            return
        }
        workManager.value.enqueueUniqueWork(
            AUTO_FOREGROUND_WORK,
            ExistingWorkPolicy.KEEP,
            OneTimeWorkRequestBuilder<SyncWorker>()
                .setConstraints(syncNetworkConstraints(policy.wifiOnly))
                .setInputData(Data.Builder().putString(KEY_TRIGGER, SyncActivityTrigger.AUTO.name).build())
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
                .build(),
        )
    }

    override fun scheduleImmediate() = scheduleImmediate(currentPolicy)

    override fun scheduleImmediate(policy: SyncPolicy) {
        workManager.value.enqueueUniqueWork(
            MANUAL_WORK,
            ExistingWorkPolicy.REPLACE,
            OneTimeWorkRequestBuilder<SyncWorker>()
                .setConstraints(syncNetworkConstraints(wifiOnly = false))
                .setInputData(Data.Builder().putString(KEY_TRIGGER, SyncActivityTrigger.MANUAL.name).build())
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
                .build(),
        )
    }

    override fun cancelAll() {
        periodicScheduled = false
        workManager.value.cancelUniqueWork(PERIODIC_WORK)
        workManager.value.cancelUniqueWork(LOCAL_CHANGE_WORK)
        workManager.value.cancelUniqueWork(AUTO_FOREGROUND_WORK)
        workManager.value.cancelUniqueWork(MANUAL_WORK)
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
) : CoroutineWorker(appContext, params) {
    override suspend fun doWork(): Result {
        val triggerName = inputData.getString(KEY_TRIGGER)
        val trigger = triggerName?.let {
            runCatching { SyncActivityTrigger.valueOf(it) }.getOrNull()
        } ?: SyncActivityTrigger.AUTO
        return when (runSyncWork(sync, trigger)) {
            SyncWorkOutcome.SUCCESS -> Result.success()
            SyncWorkOutcome.RETRY -> if (runAttemptCount >= MAX_SYNC_RETRY_ATTEMPTS) Result.failure() else Result.retry()
            SyncWorkOutcome.FAILURE -> Result.failure()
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
            SyncLifecycleState.SYNCING,
        )
    ) return SyncWorkOutcome.SUCCESS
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
    } catch (_: Exception) {
        val refreshed = runCatching { sync.status() }.getOrNull()
        if (refreshed?.lastError?.retryable == true) SyncWorkOutcome.RETRY else SyncWorkOutcome.FAILURE
    }
}

class SyncWorkerFactory(private val sync: SyncPort) : WorkerFactory() {
    override fun createWorker(
        appContext: Context,
        workerClassName: String,
        workerParameters: WorkerParameters,
    ): ListenableWorker? = if (workerClassName == SyncWorker::class.java.name) {
        SyncWorker(appContext, workerParameters, sync)
    } else {
        null
    }
}

private const val PERIODIC_WORK = "sona-sync-periodic"
private const val LOCAL_CHANGE_WORK = "sona-sync-local-change"
private const val AUTO_FOREGROUND_WORK = "sona-sync-auto-foreground"
private const val MANUAL_WORK = "sona-sync-manual"
private const val KEY_TRIGGER = "sync_trigger"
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
