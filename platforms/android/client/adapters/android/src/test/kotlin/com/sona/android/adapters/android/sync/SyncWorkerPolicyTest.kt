package com.sona.android.adapters.android.sync

import androidx.work.NetworkType
import com.sona.android.application.sync.SyncConflict
import com.sona.android.application.sync.DiscoveredVaultSummary
import com.sona.android.application.sync.SyncPairingInfo
import com.sona.android.application.sync.SyncActivityTrigger
import com.sona.android.application.sync.SyncConflictResolution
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
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SyncWorkerPolicyTest {
    @Test
    fun `worker no-ops for non-runnable lifecycle states`() = runTest {
        listOf(
            SyncLifecycleState.DISABLED,
            SyncLifecycleState.LOCKED,
            SyncLifecycleState.PAUSED,
            SyncLifecycleState.SYNCING,
        ).forEach { state ->
            val sync = FakeSyncPort(status(state))
            assertEquals(SyncWorkOutcome.SUCCESS, runSyncWork(sync))
            assertEquals(0, sync.runCount)
        }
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
