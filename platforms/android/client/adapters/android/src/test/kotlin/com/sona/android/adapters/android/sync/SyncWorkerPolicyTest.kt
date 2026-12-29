package com.sona.android.adapters.android.sync

import androidx.work.NetworkType
import com.sona.android.application.sync.SyncConflict
import com.sona.android.application.sync.DiscoveredVaultSummary
import com.sona.android.application.sync.SyncPairingInfo
import com.sona.android.application.sync.SyncActivityTrigger
import com.sona.android.application.sync.SyncConflictResolution
import com.sona.android.application.sync.SyncContentionException
import com.sona.android.application.sync.SyncContentionKind
import com.sona.android.application.sync.SyncCreateResult
import com.sona.android.application.sync.SyncError
import com.sona.android.application.sync.SyncJoinPreview
import com.sona.android.application.sync.SyncLifecycleState
import com.sona.android.application.sync.SyncPolicy
import com.sona.android.application.sync.SyncPort
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncProviderConfig
import com.sona.android.application.sync.SyncRunResult
import com.sona.android.application.sync.SyncStatus
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SyncWorkerPolicyTest {
    @Test
    fun `worker no-ops for non-runnable lifecycle states and retries manual or local change on syncing`() = runTest {
        listOf(
            SyncLifecycleState.DISABLED,
            SyncLifecycleState.LOCKED,
            SyncLifecycleState.PAUSED,
        ).forEach { state ->
            val sync = FakeSyncPort(status(state))
            assertEquals(SyncWorkOutcome.SUCCESS, runSyncWork(sync, SyncActivityTrigger.MANUAL))
            assertEquals(0, sync.runCount)
        }

        val syncingAuto = FakeSyncPort(status(SyncLifecycleState.SYNCING))
        assertEquals(SyncWorkOutcome.SUCCESS, runSyncWork(syncingAuto, SyncActivityTrigger.AUTO))
        assertEquals(SyncWorkOutcome.SUCCESS, runSyncWork(syncingAuto, SyncActivityTrigger.FOREGROUND))
        assertEquals(0, syncingAuto.runCount)

        val syncingManual = FakeSyncPort(status(SyncLifecycleState.SYNCING))
        assertEquals(SyncWorkOutcome.RETRY, runSyncWork(syncingManual, SyncActivityTrigger.MANUAL))
        assertEquals(SyncWorkOutcome.RETRY, runSyncWork(syncingManual, SyncActivityTrigger.INITIAL_JOIN))
        assertEquals(SyncWorkOutcome.RETRY, runSyncWork(syncingManual, SyncActivityTrigger.LOCAL_CHANGE))
        assertEquals(0, syncingManual.runCount)

        val runContention = FakeSyncPort(
            current = status(SyncLifecycleState.IDLE),
            runFailure = SyncContentionException(
                SyncContentionKind.RUN_IN_PROGRESS,
                "A sync run is already in progress.",
            ),
        )
        assertEquals(SyncWorkOutcome.SUCCESS, runSyncWork(runContention, SyncActivityTrigger.AUTO))
        assertEquals(SyncWorkOutcome.RETRY, runSyncWork(runContention, SyncActivityTrigger.MANUAL))
        assertEquals(SyncWorkOutcome.RETRY, runSyncWork(runContention, SyncActivityTrigger.INITIAL_JOIN))

        val lifecycleContention = FakeSyncPort(
            current = status(SyncLifecycleState.IDLE),
            runFailure = SyncContentionException(
                SyncContentionKind.LIFECYCLE_IN_PROGRESS,
                "Another sync lifecycle operation is in progress.",
            ),
        )
        assertEquals(SyncWorkOutcome.SUCCESS, runSyncWork(lifecycleContention, SyncActivityTrigger.AUTO))
        assertEquals(SyncWorkOutcome.RETRY, runSyncWork(lifecycleContention, SyncActivityTrigger.LOCAL_CHANGE))
        assertEquals(SyncWorkOutcome.RETRY, runSyncWork(lifecycleContention, SyncActivityTrigger.INITIAL_JOIN))

        val nonRetryableError = FakeSyncPort(
            current = status(SyncLifecycleState.ERROR, retryable = false),
        )
        assertEquals(SyncWorkOutcome.FAILURE, runSyncWork(nonRetryableError, SyncActivityTrigger.AUTO))
        assertEquals(SyncWorkOutcome.SUCCESS, runSyncWork(nonRetryableError, SyncActivityTrigger.MANUAL))
        assertEquals(SyncWorkOutcome.SUCCESS, runSyncWork(nonRetryableError, SyncActivityTrigger.INITIAL_JOIN))
    }

    @Test
    fun `worker runs idle sync once`() = runTest {
        val sync = FakeSyncPort(status(SyncLifecycleState.IDLE))

        assertEquals(SyncWorkOutcome.SUCCESS, runSyncWork(sync))
        assertEquals(1, sync.runCount)
    }

    @Test
    fun `error state retries when retryable runs auto sync and allows manual override`() = runTest {
        val failingRetryable = FakeSyncPort(
            status(SyncLifecycleState.ERROR, retryable = true),
            failRun = true,
        )
        val recoveredRetryable = FakeSyncPort(status(SyncLifecycleState.ERROR, retryable = true))
        val terminalAuto = FakeSyncPort(status(SyncLifecycleState.ERROR, retryable = false))
        val terminalManual = FakeSyncPort(status(SyncLifecycleState.ERROR, retryable = false))

        assertEquals(SyncWorkOutcome.RETRY, runSyncWork(failingRetryable))
        assertEquals(1, failingRetryable.runCount)

        assertEquals(SyncWorkOutcome.SUCCESS, runSyncWork(recoveredRetryable))
        assertEquals(1, recoveredRetryable.runCount)

        assertEquals(SyncWorkOutcome.FAILURE, runSyncWork(terminalAuto))
        assertEquals(0, terminalAuto.runCount)

        assertEquals(SyncWorkOutcome.SUCCESS, runSyncWork(terminalManual, SyncActivityTrigger.MANUAL))
        assertEquals(1, terminalManual.runCount)
    }

    @Test
    fun `worker propagates CancellationException from status and runWithTrigger`() = runTest {
        val statusCancelled = FakeSyncPort(
            current = status(SyncLifecycleState.IDLE),
            statusFailure = CancellationException("status cancelled"),
        )
        val statusError = runCatching { runSyncWork(statusCancelled) }.exceptionOrNull()
        assertTrue(statusError is CancellationException)

        val runCancelled = FakeSyncPort(
            current = status(SyncLifecycleState.IDLE),
            runFailure = CancellationException("run cancelled"),
        )
        val runError = runCatching { runSyncWork(runCancelled) }.exceptionOrNull()
        assertTrue(runError is CancellationException)
    }

    @Test
    fun `sync work requires a connected network and supports wifi-only constraint`() {
        assertEquals(NetworkType.CONNECTED, syncNetworkConstraints().requiredNetworkType)
        assertEquals(NetworkType.CONNECTED, syncNetworkConstraints(wifiOnly = false).requiredNetworkType)
        assertEquals(NetworkType.UNMETERED, syncNetworkConstraints(wifiOnly = true).requiredNetworkType)
    }

    @Test
    fun `queue coordinator preempts delayed local change with manual and never downgrades waiting work`() {
        val coordinator = SyncQueueCoordinator()

        val first = coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.LOCAL_CHANGE, 15L, wifiOnly = true))
        assertEquals(QueueEnqueueAction.ENQUEUE_REPLACE, first.action)
        assertEquals(QueuedSyncRequest(SyncActivityTrigger.LOCAL_CHANGE, 15L, wifiOnly = true), first.request)

        // Repeated local change resets debounce
        val reset = coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.LOCAL_CHANGE, 15L, wifiOnly = true))
        assertEquals(QueueEnqueueAction.ENQUEUE_REPLACE, reset.action)

        // Manual preempts delayed local change immediately and relaxes wifiOnly
        val manual = coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.MANUAL, 0L, wifiOnly = false))
        assertEquals(QueueEnqueueAction.ENQUEUE_REPLACE, manual.action)
        assertEquals(QueuedSyncRequest(SyncActivityTrigger.MANUAL, 0L, wifiOnly = false), manual.request)

        // Lower-priority auto or delayed local change does NOT downgrade or delay waiting manual work
        val autoAfterManual = coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.AUTO, 0L, wifiOnly = true))
        assertEquals(QueueEnqueueAction.NONE, autoAfterManual.action)
        val localAfterManual = coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.LOCAL_CHANGE, 15L, wifiOnly = true))
        assertEquals(QueueEnqueueAction.NONE, localAfterManual.action)
    }

    @Test
    fun `queue coordinator never cancels running work and coalesces follow-ups into one highest-priority item`() {
        val coordinator = SyncQueueCoordinator()
        val run1 = UUID.randomUUID()
        val run2 = UUID.randomUUID()

        coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.AUTO, 0L, wifiOnly = true))
        coordinator.onWorkerStarted(run1)
        assertTrue(coordinator.isRunning())

        // Requests arriving during execution do not trigger ENQUEUE_REPLACE
        assertEquals(
            QueueEnqueueAction.NONE,
            coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.LOCAL_CHANGE, 15L, wifiOnly = true)).action,
        )
        assertEquals(
            QueueEnqueueAction.NONE,
            coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.AUTO, 0L, wifiOnly = true)).action,
        )
        assertEquals(
            QueueEnqueueAction.NONE,
            coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.MANUAL, 0L, wifiOnly = false)).action,
        )
        assertEquals(
            QueueEnqueueAction.NONE,
            coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.FOREGROUND, 0L, wifiOnly = true)).action,
        )

        val followUp = coordinator.onWorkerFinished(run1)
        assertFalse(coordinator.isRunning())
        assertEquals(
            QueueFinishAction.AppendFollowUp(
                QueuedSyncRequest(SyncActivityTrigger.MANUAL, 0L, wifiOnly = false),
            ),
            followUp,
        )

        // Next finish has no further follow-up
        coordinator.onWorkerStarted(run2)
        assertEquals(QueueFinishAction.None, coordinator.onWorkerFinished(run2))
    }

    @Test
    fun `queue coordinator ignores stale worker finish after a newer worker has started`() {
        val coordinator = SyncQueueCoordinator()
        val staleRun = UUID.randomUUID()
        val activeRun = UUID.randomUUID()

        coordinator.onWorkerStarted(staleRun)
        coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.MANUAL, 0L, wifiOnly = false))
        coordinator.onWorkerStarted(activeRun)

        // Stale worker unwinding after replacement must not clear activeRun or pop follow-ups
        assertEquals(QueueFinishAction.None, coordinator.onWorkerFinished(staleRun))
        assertTrue(coordinator.isRunning())

        coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.LOCAL_CHANGE, 15L, wifiOnly = true))
        val followUp = coordinator.onWorkerFinished(activeRun)
        assertFalse(coordinator.isRunning())
        assertEquals(
            QueueFinishAction.AppendFollowUp(
                QueuedSyncRequest(SyncActivityTrigger.MANUAL, 0L, wifiOnly = false),
            ),
            followUp,
        )
    }

    @Test
    fun `queue coordinator preserves retry priority and backoff when follow-up arrives during retryable failure`() {
        val coordinator = SyncQueueCoordinator()

        // 1. MANUAL fails retryably while AUTO arrives -> RetryCurrent preserves MANUAL, wifiOnly=false, backoff
        val manualRun = UUID.randomUUID()
        val manualReq = QueuedSyncRequest(SyncActivityTrigger.MANUAL, 0L, wifiOnly = false)
        coordinator.onWorkerStarted(manualRun)
        coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.AUTO, 0L, wifiOnly = true))
        assertEquals(
            QueueFinishAction.RetryCurrent,
            coordinator.onWorkerFinished(
                runId = manualRun,
                retryCurrent = true,
                activeRequest = manualReq,
                canRetryCurrent = true,
                runAttemptCount = 1,
            ),
        )
        assertTrue(coordinator.hasWaitingWork())
        // Follow-up AUTO arriving during MANUAL retry backoff must not replace/reset the retry
        assertEquals(
            QueueEnqueueAction.NONE,
            coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.AUTO, 0L, wifiOnly = true)).action,
        )

        // 2. AUTO fails retryably while MANUAL arrives -> MANUAL preempts immediately
        val autoRun = UUID.randomUUID()
        val autoReq = QueuedSyncRequest(SyncActivityTrigger.AUTO, 0L, wifiOnly = true)
        coordinator.onWorkerStarted(autoRun)
        coordinator.enqueue(manualReq)
        assertEquals(
            QueueFinishAction.AppendFollowUp(manualReq),
            coordinator.onWorkerFinished(
                runId = autoRun,
                retryCurrent = true,
                activeRequest = autoReq,
                canRetryCurrent = true,
                runAttemptCount = 0,
            ),
        )

        // 3. AUTO(wifiOnly=true) fails retryably while LOCAL_CHANGE(wifiOnly=false) arrives -> upgrades with backoff
        // and advances retryAttemptOffset to the next attempt index (1 + 1 = 2) since WorkManager resets runAttemptCount.
        val autoRun2 = UUID.randomUUID()
        coordinator.onWorkerStarted(autoRun2)
        coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.LOCAL_CHANGE, 15L, wifiOnly = false))
        assertEquals(
            QueueFinishAction.AppendFollowUp(
                QueuedSyncRequest(
                    SyncActivityTrigger.LOCAL_CHANGE,
                    60L,
                    wifiOnly = false,
                    retryAttemptOffset = 2,
                ),
            ),
            coordinator.onWorkerFinished(
                runId = autoRun2,
                retryCurrent = true,
                activeRequest = autoReq,
                canRetryCurrent = true,
                runAttemptCount = 1,
            ),
        )

        // 4. Exhausted AUTO retries with equal/lower non-exempt follow-up stops spinning
        val autoRun3 = UUID.randomUUID()
        coordinator.onWorkerStarted(autoRun3)
        coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.AUTO, 0L, wifiOnly = true))
        assertEquals(
            QueueFinishAction.None,
            coordinator.onWorkerFinished(
                runId = autoRun3,
                retryCurrent = true,
                activeRequest = autoReq,
                canRetryCurrent = false,
                runAttemptCount = 5,
            ),
        )

        // 5. Exhausted AUTO retries still honor an incoming MANUAL request
        val autoRun4 = UUID.randomUUID()
        coordinator.onWorkerStarted(autoRun4)
        coordinator.enqueue(manualReq)
        assertEquals(
            QueueFinishAction.AppendFollowUp(manualReq),
            coordinator.onWorkerFinished(
                runId = autoRun4,
                retryCurrent = true,
                activeRequest = autoReq,
                canRetryCurrent = false,
                runAttemptCount = 5,
            ),
        )
    }

    @Test
    fun `queue coordinator policy updates cancel on disable, re-enqueue on wifiOnly toggle, and preserve exempt work`() {
        val coordinator = SyncQueueCoordinator()
        val wifiPolicy = SyncPolicy(autoSyncEnabled = true, wifiOnly = true)
        val cellularPolicy = SyncPolicy(autoSyncEnabled = true, wifiOnly = false)
        val disabledPolicy = SyncPolicy(autoSyncEnabled = false, wifiOnly = true)

        coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.LOCAL_CHANGE, 15L, wifiOnly = true))
        assertEquals(
            PolicyQueueAction.ReplaceWaiting(
                QueuedSyncRequest(SyncActivityTrigger.LOCAL_CHANGE, 15L, wifiOnly = false),
            ),
            coordinator.onPolicyChanged(wifiPolicy, cellularPolicy),
        )
        assertEquals(
            PolicyQueueAction.CancelWaiting,
            coordinator.onPolicyChanged(cellularPolicy, disabledPolicy),
        )

        coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.MANUAL, 0L, wifiOnly = false))
        assertEquals(
            PolicyQueueAction.None,
            coordinator.onPolicyChanged(wifiPolicy, disabledPolicy),
        )

        coordinator.clearAll()
        coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.INITIAL_JOIN, 0L, wifiOnly = false))
        assertEquals(
            PolicyQueueAction.None,
            coordinator.onPolicyChanged(wifiPolicy, disabledPolicy),
        )
    }

    @Test
    fun `buildQueuedWorkRequest applies expedited flag only for immediate manual sync on API 31+`() {
        val manualApi31 = buildQueuedWorkRequest(
            QueuedSyncRequest(SyncActivityTrigger.MANUAL, 0L, wifiOnly = false),
            sdkInt = 31,
        )
        assertTrue(manualApi31.workSpec.expedited)
        assertTrue(manualApi31.tags.contains(TAG_POLICY_EXEMPT_WORK))
        assertEquals(NetworkType.CONNECTED, manualApi31.workSpec.constraints.requiredNetworkType)

        val manualApi30 = buildQueuedWorkRequest(
            QueuedSyncRequest(SyncActivityTrigger.MANUAL, 0L, wifiOnly = false),
            sdkInt = 30,
        )
        assertFalse(manualApi30.workSpec.expedited)
        assertTrue(manualApi30.tags.contains(TAG_POLICY_EXEMPT_WORK))

        val initialJoin = buildQueuedWorkRequest(
            QueuedSyncRequest(SyncActivityTrigger.INITIAL_JOIN, 0L, wifiOnly = false),
            sdkInt = 34,
        )
        assertTrue(initialJoin.tags.contains(TAG_POLICY_EXEMPT_WORK))

        val localWifi = buildQueuedWorkRequest(
            QueuedSyncRequest(SyncActivityTrigger.LOCAL_CHANGE, 15L, wifiOnly = true),
            sdkInt = 34,
        )
        assertFalse(localWifi.workSpec.expedited)
        assertFalse(localWifi.tags.contains(TAG_POLICY_EXEMPT_WORK))
        assertTrue(localWifi.tags.contains(triggerTag(SyncActivityTrigger.LOCAL_CHANGE)))
        assertEquals(SyncActivityTrigger.LOCAL_CHANGE, extractTriggerFromTags(localWifi.tags))
        assertEquals(SyncActivityTrigger.AUTO, extractTriggerFromTags(emptySet()))
        assertEquals(15_000L, localWifi.workSpec.initialDelay)
        assertEquals(NetworkType.UNMETERED, localWifi.workSpec.constraints.requiredNetworkType)
        assertTrue(localWifi.workSpec.input.getBoolean(KEY_WIFI_ONLY, false))
        assertFalse(manualApi31.workSpec.input.getBoolean(KEY_WIFI_ONLY, true))
    }

    @Test
    fun `queue coordinator preserves retry backoff against new triggers arriving during backoff wait`() {
        val coordinator = SyncQueueCoordinator()
        val autoReq = QueuedSyncRequest(SyncActivityTrigger.AUTO, 0L, wifiOnly = true)
        val localReq = QueuedSyncRequest(SyncActivityTrigger.LOCAL_CHANGE, 15L, wifiOnly = true)
        val manualReq = QueuedSyncRequest(SyncActivityTrigger.MANUAL, 0L, wifiOnly = false)
        val run1 = UUID.randomUUID()

        coordinator.onWorkerStarted(run1)
        assertEquals(
            QueueFinishAction.RetryCurrent,
            coordinator.onWorkerFinished(
                runId = run1,
                retryCurrent = true,
                activeRequest = autoReq,
                canRetryCurrent = true,
                runAttemptCount = 1,
            ),
        )

        // Same/lower priority AUTO during backoff wait does NOT reset backoff
        assertEquals(QueueEnqueueAction.NONE, coordinator.enqueue(autoReq).action)

        // Higher-priority LOCAL_CHANGE upgrades trigger while keeping 60s backoff and advancing offset to next attempt (2)
        val upgraded = coordinator.enqueue(localReq)
        assertEquals(QueueEnqueueAction.ENQUEUE_REPLACE, upgraded.action)
        assertEquals(
            QueuedSyncRequest(
                SyncActivityTrigger.LOCAL_CHANGE,
                60L,
                wifiOnly = true,
                retryAttemptOffset = 2,
            ),
            upgraded.request,
        )

        // Repeated LOCAL_CHANGE during retry backoff does NOT reset delay back to 15s
        assertEquals(QueueEnqueueAction.NONE, coordinator.enqueue(localReq).action)

        // Toggling wifiOnly preserves retry backoff delay and offset while relaxing constraints
        assertEquals(
            PolicyQueueAction.ReplaceWaiting(
                QueuedSyncRequest(
                    SyncActivityTrigger.LOCAL_CHANGE,
                    60L,
                    wifiOnly = false,
                    retryAttemptOffset = 2,
                ),
            ),
            coordinator.onPolicyChanged(
                SyncPolicy(autoSyncEnabled = true, wifiOnly = true),
                SyncPolicy(autoSyncEnabled = true, wifiOnly = false),
            ),
        )

        // MANUAL still preempts immediately with a clean retry budget
        val manual = coordinator.enqueue(manualReq)
        assertEquals(QueueEnqueueAction.ENQUEUE_REPLACE, manual.action)
        assertEquals(manualReq, manual.request)
    }

    @Test
    fun `onWorkerFinished enforces mid-run policy changes for retryable failures`() {
        val coordinator = SyncQueueCoordinator()
        val autoReq = QueuedSyncRequest(SyncActivityTrigger.AUTO, 0L, wifiOnly = false)

        // Disabling auto-sync mid-run suppresses non-exempt RetryCurrent
        val run1 = UUID.randomUUID()
        coordinator.onWorkerStarted(run1)
        assertEquals(
            QueueFinishAction.None,
            coordinator.onWorkerFinished(
                runId = run1,
                retryCurrent = true,
                activeRequest = autoReq,
                canRetryCurrent = true,
                runAttemptCount = 2,
                currentPolicy = SyncPolicy(autoSyncEnabled = false, wifiOnly = false),
            ),
        )
        assertFalse(coordinator.hasWaitingWork())

        // Enabling wifiOnly mid-run replaces RetryCurrent with updated constraint, backoff, and next offset (2 + 1 = 3)
        val run2 = UUID.randomUUID()
        coordinator.onWorkerStarted(run2)
        assertEquals(
            QueueFinishAction.AppendFollowUp(
                QueuedSyncRequest(
                    trigger = SyncActivityTrigger.AUTO,
                    delaySeconds = 120L,
                    wifiOnly = true,
                    retryAttemptOffset = 3,
                ),
            ),
            coordinator.onWorkerFinished(
                runId = run2,
                retryCurrent = true,
                activeRequest = autoReq,
                canRetryCurrent = true,
                runAttemptCount = 2,
                currentPolicy = SyncPolicy(autoSyncEnabled = true, wifiOnly = true),
            ),
        )

        // Policy-exempt MANUAL retry is unaffected by autoSyncEnabled=false
        val run3 = UUID.randomUUID()
        val manualReq = QueuedSyncRequest(SyncActivityTrigger.MANUAL, 0L, wifiOnly = false)
        coordinator.onWorkerStarted(run3)
        assertEquals(
            QueueFinishAction.RetryCurrent,
            coordinator.onWorkerFinished(
                runId = run3,
                retryCurrent = true,
                activeRequest = manualReq,
                canRetryCurrent = true,
                runAttemptCount = 1,
                currentPolicy = SyncPolicy(autoSyncEnabled = false, wifiOnly = true),
            ),
        )
    }

    @Test
    fun `planPersistedWorkReconciliation avoids churn on matching policy and preserves debounce and retry offset`() {
        val matching = listOf(
            PersistedPendingWork(SyncActivityTrigger.LOCAL_CHANGE, runAttemptCount = 0, wifiOnly = true),
        )
        assertEquals(
            PersistedReconciliationAction.None,
            planPersistedWorkReconciliation(SyncPolicy(autoSyncEnabled = true, wifiOnly = true), matching),
        )

        assertEquals(
            PersistedReconciliationAction.Cancel,
            planPersistedWorkReconciliation(SyncPolicy(autoSyncEnabled = false, wifiOnly = true), matching),
        )

        val mismatchedLocal = planPersistedWorkReconciliation(
            SyncPolicy(autoSyncEnabled = true, wifiOnly = false),
            matching,
        )
        assertEquals(
            PersistedReconciliationAction.Rebuild(
                request = QueuedSyncRequest(
                    trigger = SyncActivityTrigger.LOCAL_CHANGE,
                    delaySeconds = 15L,
                    wifiOnly = false,
                    retryAttemptOffset = 0,
                ),
                isRetry = false,
                retryAttemptCount = 0,
            ),
            mismatchedLocal,
        )

        val mismatchedRetry = planPersistedWorkReconciliation(
            SyncPolicy(autoSyncEnabled = true, wifiOnly = false),
            listOf(PersistedPendingWork(SyncActivityTrigger.AUTO, runAttemptCount = 2, wifiOnly = true)),
        )
        assertEquals(
            PersistedReconciliationAction.Rebuild(
                request = QueuedSyncRequest(
                    trigger = SyncActivityTrigger.AUTO,
                    delaySeconds = 60L,
                    wifiOnly = false,
                    retryAttemptOffset = 2,
                ),
                isRetry = true,
                retryAttemptCount = 2,
            ),
            mismatchedRetry,
        )

        val mismatchedFollowUpRetry = planPersistedWorkReconciliation(
            SyncPolicy(autoSyncEnabled = true, wifiOnly = false),
            listOf(
                PersistedPendingWork(
                    trigger = SyncActivityTrigger.LOCAL_CHANGE,
                    runAttemptCount = 0,
                    wifiOnly = true,
                    retryAttemptOffset = 3,
                ),
            ),
        )
        assertEquals(
            PersistedReconciliationAction.Rebuild(
                request = QueuedSyncRequest(
                    trigger = SyncActivityTrigger.LOCAL_CHANGE,
                    delaySeconds = 120L,
                    wifiOnly = false,
                    retryAttemptOffset = 3,
                ),
                isRetry = true,
                retryAttemptCount = 3,
            ),
            mismatchedFollowUpRetry,
        )

        val workWithOffset = buildQueuedWorkRequest(
            QueuedSyncRequest(SyncActivityTrigger.LOCAL_CHANGE, 60L, wifiOnly = true, retryAttemptOffset = 3),
            sdkInt = 34,
        )
        assertEquals(3, workWithOffset.workSpec.input.getInt(KEY_RETRY_ATTEMPT_OFFSET, 0))
        assertTrue(workWithOffset.tags.contains(retryOffsetTag(3)))
        assertEquals(3, extractRetryOffsetFromTags(workWithOffset.tags))
        assertEquals(0, extractRetryOffsetFromTags(emptySet()))
    }

    @Test
    fun `queue coordinator preserves retry backoff after policy disable and restoreWaiting`() {
        val coordinator = SyncQueueCoordinator()
        val localReq = QueuedSyncRequest(SyncActivityTrigger.LOCAL_CHANGE, 60L, wifiOnly = true)
        coordinator.restoreWaiting(localReq, isRetry = true, retryAttemptCount = 1)
        assertTrue(coordinator.hasWaitingWork())

        // Repeated LOCAL_CHANGE does not reset restored retry backoff
        assertEquals(
            QueueEnqueueAction.NONE,
            coordinator.enqueue(QueuedSyncRequest(SyncActivityTrigger.LOCAL_CHANGE, 15L, wifiOnly = true)).action,
        )

        // Disabling auto-sync cancels restored non-exempt retry
        assertEquals(
            PolicyQueueAction.CancelWaiting,
            coordinator.onPolicyChanged(
                SyncPolicy(autoSyncEnabled = true, wifiOnly = true),
                SyncPolicy(autoSyncEnabled = false, wifiOnly = true),
            ),
        )
        assertFalse(coordinator.hasWaitingWork())
    }

    @Test
    fun `foreground resume sync respects autoSyncEnabled, non-retryable errors, and debounce`() {
        val idle = status(SyncLifecycleState.IDLE)
        val nonRetryableError = status(SyncLifecycleState.ERROR, retryable = false)
        val retryableError = status(SyncLifecycleState.ERROR, retryable = true)

        assertFalse(
            shouldTriggerForegroundResumeSync(
                status = idle,
                policy = SyncPolicy(autoSyncEnabled = false),
                nowElapsedMs = 60_000L,
                lastTriggeredElapsedMs = null,
            ),
        )
        assertFalse(
            shouldTriggerForegroundResumeSync(
                status = nonRetryableError,
                policy = SyncPolicy(autoSyncEnabled = true),
                nowElapsedMs = 60_000L,
                lastTriggeredElapsedMs = null,
            ),
        )
        assertTrue(
            shouldTriggerForegroundResumeSync(
                status = retryableError,
                policy = SyncPolicy(autoSyncEnabled = true),
                nowElapsedMs = 60_000L,
                lastTriggeredElapsedMs = null,
            ),
        )
        assertFalse(
            shouldTriggerForegroundResumeSync(
                status = idle,
                policy = SyncPolicy(autoSyncEnabled = true),
                nowElapsedMs = 70_000L,
                lastTriggeredElapsedMs = 60_000L,
            ),
        )
        assertTrue(
            shouldTriggerForegroundResumeSync(
                status = idle,
                policy = SyncPolicy(autoSyncEnabled = true),
                nowElapsedMs = 95_000L,
                lastTriggeredElapsedMs = 60_000L,
            ),
        )
    }

    private fun status(state: SyncLifecycleState, retryable: Boolean = false) = SyncStatus(
        state = state,
        providerId = null,
        vaultId = null,
        preset = null,
        lastSuccessAtEpochMillis = null,
        pendingOperationCount = 0,
        conflictCount = 0,
        nextRetryAtEpochMillis = null,
        lastError = if (state == SyncLifecycleState.ERROR) SyncError("sync", "failed", retryable) else null,
    )

    private class FakeSyncPort(
        private var current: SyncStatus,
        private val failRun: Boolean = false,
        private val statusFailure: Throwable? = null,
        private val runFailure: Throwable? = null,
    ) : SyncPort {
        var runCount = 0
        override suspend fun status(): SyncStatus {
            statusFailure?.let { throw it }
            return current
        }
        override suspend fun runNow(): SyncRunResult {
            runCount += 1
            runFailure?.let { throw it }
            if (failRun) {
                throw IllegalStateException("transient error")
            }
            return SyncRunResult(0, 0, 0, 0, 0)
        }
        override suspend fun testProvider(provider: SyncProviderConfig) = "WebDAV"
        override suspend fun discoverVaults(provider: SyncProviderConfig): List<DiscoveredVaultSummary> = emptyList()
        override suspend fun getPairingInfo(): SyncPairingInfo? = null
        override suspend fun createVault(
            provider: SyncProviderConfig,
            preset: SyncPreset,
            masterPassword: String,
            vaultId: String?,
            createRecoveryKey: Boolean,
        ): SyncCreateResult = error("unused")
        override suspend fun previewJoin(provider: SyncProviderConfig, vaultId: String, masterPassword: String): SyncJoinPreview = error("unused")
        override suspend fun join(provider: SyncProviderConfig, vaultId: String, masterPassword: String): SyncRunResult = error("unused")
        override suspend fun unlock(providerPassword: String, masterPassword: String) = current
        override suspend fun unlockWithRecovery(providerPassword: String, recoveryKey: String) = current
        override suspend fun lock() = Unit
        override suspend fun setPaused(paused: Boolean) = current
        override suspend fun disconnect() = current
        override suspend fun changePreset(preset: SyncPreset, confirmShrink: Boolean) = current
        override suspend fun changeMasterPassword(currentPassword: String, nextPassword: String) = Unit
        override suspend fun generateRecoveryKey() = "key"
        override suspend fun listConflicts() = emptyList<SyncConflict>()
        override suspend fun conflictDetail(conflictId: String) = null
        override suspend fun resolveConflict(conflictId: String, resolution: SyncConflictResolution) = Unit
    }
}
