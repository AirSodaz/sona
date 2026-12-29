package com.sona.android.app.feature.settings

import com.sona.android.app.MainDispatcherRule
import com.sona.android.app.feature.settings.sync.prefillEndpointForPreset
import com.sona.android.application.data.FileTransferPort
import com.sona.android.application.sync.DiscoveredVaultSummary
import com.sona.android.application.sync.PairingBundle
import com.sona.android.application.sync.PairingSecretMode
import com.sona.android.application.sync.S3SyncProvider
import com.sona.android.application.sync.SyncActivityEntry
import com.sona.android.application.sync.SyncActivityOutcome
import com.sona.android.application.sync.SyncActivityTrigger
import com.sona.android.application.sync.SyncConflict
import com.sona.android.application.sync.SyncConflictResolution
import com.sona.android.application.sync.SyncCreateResult
import com.sona.android.application.sync.SyncCredentialScopes
import com.sona.android.application.sync.SyncDevicePlatform
import com.sona.android.application.sync.SyncDeviceRecord
import com.sona.android.application.sync.SyncExecutionEvent
import com.sona.android.application.sync.SyncJoinPreview
import com.sona.android.application.sync.SyncLifecycleState
import com.sona.android.application.sync.SyncPairingInfo
import com.sona.android.application.sync.SyncPairingPayload
import com.sona.android.application.sync.SyncPolicy
import com.sona.android.application.sync.SyncPolicyPort
import com.sona.android.application.sync.SyncPort
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncProviderConfig
import com.sona.android.application.sync.SyncRunResult
import com.sona.android.application.sync.SyncSchedulerPort
import com.sona.android.application.sync.SyncScopeConfig
import com.sona.android.application.sync.SyncStatus
import com.sona.android.application.sync.WebDavSyncProvider
import com.sona.android.application.sync.decodeSyncPairingToken
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

class SyncSettingsViewModelTest {
    @get:Rule val dispatcherRule = MainDispatcherRule()

    @Test
    fun `manual sync is scheduled through unique work`() = runTest {
        val sync = FakeSyncPort()
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)

        viewModel.runNow()
        advanceUntilIdle()

        assertEquals(1, scheduler.immediate)
        assertEquals(0, sync.runCalls)
    }

    @Test
    fun `create schedules periodic work and exposes recovery key once`() = runTest {
        val sync = FakeSyncPort()
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)

        viewModel.create(WebDavSyncProvider("https://dav.example", "Sona", "u", "p"), SyncPreset.STANDARD, "master")
        advanceUntilIdle()

        assertEquals(1, scheduler.periodic)
        assertEquals("recovery-key", viewModel.state.value.recoveryKey)
        viewModel.consumeRecoveryKey()
        assertNull(viewModel.state.value.recoveryKey)
    }

    @Test
    fun `create works with s3 provider config`() = runTest {
        val sync = FakeSyncPort()
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)
        val s3 = S3SyncProvider(
            endpoint = "https://acct.r2.cloudflarestorage.com",
            region = "auto",
            bucket = "sona-sync",
            remoteRoot = "sona",
            accessKeyId = "ak",
            secretAccessKey = "sk",
            forcePathStyle = false,
        )

        viewModel.create(s3, SyncPreset.STANDARD, "master")
        advanceUntilIdle()

        assertEquals(1, sync.createCalls)
        assertEquals(s3, sync.lastProvider)
        assertEquals(1, scheduler.periodic)
    }

    @Test
    fun `testProvider records inline success and failure without leaking secrets`() = runTest {
        val sync = FakeSyncPort()
        val viewModel = SyncSettingsViewModel(sync, FakeScheduler(), FakeFiles)
        val s3 = S3SyncProvider("https://acct.r2.cloudflarestorage.com", "auto", "sona-sync", "sona", "ak", "secret-key")

        viewModel.testProvider(s3)
        advanceUntilIdle()
        assertEquals("S3 Storage", viewModel.state.value.testSuccessProviderName)
        assertFalse(viewModel.state.value.testFailed)

        viewModel.clearTestStatus()
        assertNull(viewModel.state.value.testSuccessProviderName)

        sync.failure = IllegalStateException("secret-key failed")
        viewModel.testProvider(s3)
        advanceUntilIdle()
        assertNull(viewModel.state.value.testSuccessProviderName)
        assertTrue(viewModel.state.value.testFailed)
        assertFalse(viewModel.state.value.toString().contains("secret-key"))
    }

    @Test
    fun `pause cancels work and resume registers the safety net`() = runTest {
        val sync = FakeSyncPort()
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)

        viewModel.setPaused(true)
        advanceUntilIdle()
        viewModel.setPaused(false)
        advanceUntilIdle()

        assertEquals(1, scheduler.cancelled)
        assertEquals(1, scheduler.periodic)
    }

    @Test
    fun `operation errors do not expose provider secrets`() = runTest {
        val sync = FakeSyncPort().apply { failure = IllegalStateException("https://dav.example bearer-secret") }
        val viewModel = SyncSettingsViewModel(sync, FakeScheduler(), FakeFiles)

        viewModel.refresh()
        advanceUntilIdle()

        assertEquals("Sync operation failed.", viewModel.state.value.error)
        assertEquals(SyncUiError.OPERATION_FAILED, viewModel.state.value.errorCategory)
        assertFalse(viewModel.state.value.toString().contains("bearer-secret"))
    }

    @Test
    fun `discoverVaults updates discoveredVaults in UI state`() = runTest {
        val sync = FakeSyncPort().apply {
            discovered = listOf(DiscoveredVaultSummary("vault-1", SyncPreset.STANDARD))
        }
        val viewModel = SyncSettingsViewModel(sync, FakeScheduler(), FakeFiles)

        viewModel.discoverVaults(WebDavSyncProvider("https://dav.example", "Sona", "u", "p"))
        advanceUntilIdle()

        assertEquals(1, viewModel.state.value.discoveredVaults?.size)
        assertEquals("vault-1", viewModel.state.value.discoveredVaults?.first()?.vaultId)
    }

    @Test
    fun `discoverVaults callback runs after busy resets so create and join succeed`() = runTest {
        val sync = FakeSyncPort()
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)
        val provider = WebDavSyncProvider("https://dav.example", "Sona", "u", "p")

        viewModel.discoverVaults(provider) { vaults ->
            if (vaults.isEmpty()) {
                viewModel.create(provider, SyncPreset.STANDARD, "master", "default", true)
            }
        }
        advanceUntilIdle()

        assertEquals(1, sync.createCalls)
        assertEquals(1, scheduler.periodic)

        sync.discovered = listOf(DiscoveredVaultSummary("vault-1", SyncPreset.STANDARD))
        viewModel.discoverVaults(provider) { vaults ->
            if (vaults.size == 1) {
                viewModel.join(provider, vaults[0].vaultId, "master")
            }
        }
        advanceUntilIdle()

        assertEquals(1, sync.joinCalls)
        assertEquals(2, scheduler.periodic)
    }

    private fun legacyToken(json: String, version: String): String {
        val base64 = java.util.Base64.getEncoder().encodeToString(json.toByteArray(Charsets.UTF_8))
        return "sonasync://$version?data=${java.net.URLEncoder.encode(base64, "UTF-8")}"
    }

    @Test
    fun `applyPairingToken decodes webdav and s3 tokens`() = runTest {
        val viewModel = SyncSettingsViewModel(FakeSyncPort(), FakeScheduler(), FakeFiles)
        val webdavToken = legacyToken(
            """{"v":1,"providerId":"webdav","serverUrl":"https://dav.example","remoteRoot":"Sona","username":"alice","vaultId":"vault-9"}""",
            "v1",
        )

        val webdavPayload = viewModel.applyPairingToken(webdavToken) as? SyncPairingPayload.WebDav
        assertNotNull(webdavPayload)
        assertEquals("https://dav.example", webdavPayload?.serverUrl)
        assertEquals("vault-9", webdavPayload?.vaultId)
        assertEquals("vault-9", viewModel.state.value.pairingImportedVaultId)
        assertNotNull(viewModel.state.value.pairingSuccessNotice)

        val s3Token = legacyToken(
            """{"v":2,"providerId":"s3","endpoint":"https://acct.r2.cloudflarestorage.com","region":"auto","bucket":"sona-sync","remoteRoot":"sona","accessKeyId":"ak-1","vaultId":"vault-s3","forcePathStyle":true}""",
            "v2",
        )
        val s3Payload = viewModel.applyPairingToken(s3Token) as? SyncPairingPayload.S3
        assertNotNull(s3Payload)
        assertEquals("https://acct.r2.cloudflarestorage.com", s3Payload?.endpoint)
        assertEquals("sona-sync", s3Payload?.bucket)
        assertEquals("vault-s3", s3Payload?.vaultId)
        assertEquals(true, s3Payload?.forcePathStyle)
    }

    @Test
    fun `join and disconnect clear pairing notice, discovered vaults, and test status`() = runTest {
        val sync = FakeSyncPort().apply {
            discovered = listOf(DiscoveredVaultSummary("vault-1", SyncPreset.STANDARD))
        }
        val viewModel = SyncSettingsViewModel(sync, FakeScheduler(), FakeFiles)
        val provider = WebDavSyncProvider("https://dav.example", "Sona", "alice", "secret")

        viewModel.applyPairingToken(
            legacyToken(
                """{"v":1,"providerId":"webdav","serverUrl":"https://dav.example","remoteRoot":"Sona","username":"alice","vaultId":"vault-1"}""",
                "v1",
            ),
        )
        viewModel.testProvider(provider)
        advanceUntilIdle()
        viewModel.discoverVaults(provider)
        advanceUntilIdle()

        assertNotNull(viewModel.state.value.pairingSuccessNotice)
        assertNotNull(viewModel.state.value.pairingImportedVaultId)
        assertNotNull(viewModel.state.value.testSuccessProviderName)
        assertNotNull(viewModel.state.value.discoveredVaults)

        viewModel.join(provider, "vault-1", "master")
        advanceUntilIdle()

        assertNull(viewModel.state.value.pairingSuccessNotice)
        assertNull(viewModel.state.value.pairingImportedVaultId)
        assertNull(viewModel.state.value.testSuccessProviderName)
        assertFalse(viewModel.state.value.testFailed)
        assertNull(viewModel.state.value.discoveredVaults)

        viewModel.applyPairingToken(
            legacyToken(
                """{"v":1,"providerId":"webdav","serverUrl":"https://dav.example","remoteRoot":"Sona","username":"alice","vaultId":"vault-2"}""",
                "v1",
            ),
        )
        viewModel.disconnect()
        advanceUntilIdle()

        assertNull(viewModel.state.value.pairingSuccessNotice)
        assertNull(viewModel.state.value.pairingImportedVaultId)
        assertNull(viewModel.state.value.pairingInfo)
    }

    @Test
    fun `prefillEndpointForPreset omits template placeholder endpoints`() {
        assertEquals("", prefillEndpointForPreset("https://<account-id>.r2.cloudflarestorage.com"))
        assertEquals("https://s3.us-east-1.amazonaws.com", prefillEndpointForPreset("https://s3.us-east-1.amazonaws.com"))
        assertEquals("http://localhost:9000", prefillEndpointForPreset("http://localhost:9000"))
    }

    @Test
    fun `tracks saved provider credential state across refresh and unlock`() = runTest {
        val sync = FakeSyncPort().apply {
            current = status(SyncLifecycleState.LOCKED)
            savedCred = true
        }
        val viewModel = SyncSettingsViewModel(sync, FakeScheduler(), FakeFiles)
        viewModel.refresh()
        advanceUntilIdle()
        assertTrue(viewModel.state.value.hasSavedProviderCredential)

        sync.current = status(SyncLifecycleState.IDLE)
        viewModel.unlock("", "master-pw")
        advanceUntilIdle()
        assertEquals(SyncLifecycleState.IDLE, viewModel.state.value.status.state)
        assertTrue(viewModel.state.value.hasSavedProviderCredential)
    }

    @Test
    fun `updates granular scope without triggering shrink warning`() = runTest {
        val sync = FakeSyncPort()
        val viewModel = SyncSettingsViewModel(sync, FakeScheduler(), FakeFiles)
        val custom = SyncScopeConfig.fromPreset(SyncPreset.STANDARD).copy(
            credentials = SyncCredentialScopes(
                llmProviders = false,
                asrProviders = true,
                mediaServers = false,
                httpApiServer = false,
            ),
        )

        viewModel.updateScope(custom)
        advanceUntilIdle()

        assertEquals(custom, viewModel.state.value.status.scope)
    }

    @Test
    fun `generates encrypted v3 pairing bundle and joins with PIN token`() = runTest {
        val sync = FakeSyncPort()
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)

        viewModel.generatePairingBundle(PairingSecretMode.PIN, includeProviderSecret = true)
        advanceUntilIdle()
        assertEquals("sonasync://v3?data=encrypted", viewModel.state.value.pairingBundle?.token)
        assertEquals("123456", viewModel.state.value.pairingBundle?.pin)

        viewModel.consumePairingBundle()
        assertNull(viewModel.state.value.pairingBundle)

        viewModel.joinWithPairingToken("sonasync://v3?data=encrypted", "123456", scope = SyncScopeConfig.privacyFirst())
        advanceUntilIdle()
        assertEquals(1, sync.joinWithTokenCalls)
        assertEquals(1, scheduler.periodic)
    }

    @Test
    fun `surfaces v2 upgrade prompt and upgrades vault cleanly`() = runTest {
        val sync = FakeSyncPort().apply {
            joinFailure = IllegalStateException("VaultUpgradeRequired: vault uses protocol v2")
        }
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)
        val provider = WebDavSyncProvider("https://dav.example", "Sona", "alice", "secret")

        viewModel.join(provider, "legacy-vault", "master-pw")
        advanceUntilIdle()

        assertEquals("legacy-vault", viewModel.state.value.upgradeRequiredVaultId)
        assertNull(viewModel.state.value.error)

        sync.joinFailure = null
        viewModel.upgradeRemoteVault(provider, "legacy-vault", "master-pw", SyncScopeConfig.fromPreset(SyncPreset.STANDARD))
        advanceUntilIdle()

        assertEquals(1, sync.upgradeCalls)
        assertEquals(1, sync.joinCalls)
        assertNull(viewModel.state.value.upgradeRequiredVaultId)
        assertTrue(viewModel.state.value.vaultUpgradedNotice)
        assertEquals(1, scheduler.periodic)
    }

    @Test
    fun `surfaces v2 upgrade prompt from previewJoin and full protocol version 2 error`() = runTest {
        val sync = FakeSyncPort().apply {
            previewJoinFailure = IllegalStateException(
                "Sync vault legacy-vault uses legacy protocol version 2 and must be upgraded to version 3 before resuming sync."
            )
        }
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)
        val provider = WebDavSyncProvider("https://dav.example", "Sona", "alice", "secret")

        viewModel.previewJoin(provider, "legacy-vault", "master-pw")
        advanceUntilIdle()

        assertEquals("legacy-vault", viewModel.state.value.upgradeRequiredVaultId)
        assertNull(viewModel.state.value.error)
    }

    @Test
    fun `updates provider config, sync policy, devices, recovery ack, and batch conflicts`() = runTest {
        val sync = FakeSyncPort().apply {
            conflictsToReturn = listOf(
                SyncConflict("c1", "CONCURRENT_WRITE", "PROJECT", "p1", "title", 10L, "Alpha"),
                SyncConflict("c2", "CONCURRENT_WRITE", "HISTORY_ITEM", "h1", "notes", 20L, "Meeting"),
            )
            devicesToReturn = mutableListOf(
                SyncDeviceRecord("d1", "Phone", SyncDevicePlatform.ANDROID, 100L, "0.10.8", true, null),
                SyncDeviceRecord("d2", "Laptop", SyncDevicePlatform.DESKTOP_WINDOWS, 90L, "0.10.8", false, null),
            )
            logsToReturn = listOf(
                SyncActivityEntry("l1", 100L, SyncActivityTrigger.MANUAL, SyncActivityOutcome.SUCCESS, 1L, 1L, 1L, 1L, 0L, 50L, null, null),
            )
        }
        val scheduler = FakeScheduler()
        val policyPort = FakePolicyPort()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles, policyPort)

        viewModel.create(WebDavSyncProvider("https://dav.example", "Sona", "u", "p"), SyncPreset.STANDARD, "master")
        advanceUntilIdle()
        assertTrue(viewModel.state.value.requireRecoveryBackupConfirm)
        viewModel.acknowledgeRecoveryBackup()
        assertFalse(viewModel.state.value.requireRecoveryBackupConfirm)

        val nextPolicy = SyncPolicy(autoSyncEnabled = true, periodicIntervalHours = 12L, wifiOnly = true)
        viewModel.updateSyncPolicy(nextPolicy)
        advanceUntilIdle()
        assertEquals(nextPolicy, viewModel.state.value.syncPolicy)
        assertEquals(nextPolicy, policyPort.current)

        val updatedProvider = WebDavSyncProvider("https://next.example/dav", "Sona", "bob", "newpw")
        viewModel.updateProviderConfig(updatedProvider)
        advanceUntilIdle()
        assertTrue(viewModel.state.value.providerUpdatedNotice)
        assertEquals("https://next.example/dav", viewModel.state.value.pairingInfo?.serverUrl)

        viewModel.renameCurrentDevice("Pixel Pro")
        advanceUntilIdle()
        assertEquals("Pixel Pro", viewModel.state.value.devices.first { it.isCurrentDevice }.displayName)

        viewModel.removeDevice("d2")
        advanceUntilIdle()
        assertFalse(viewModel.state.value.devices.any { it.deviceId == "d2" })

        viewModel.resolveAllConflicts(SyncConflictResolution.KEEP_CURRENT)
        advanceUntilIdle()
        assertEquals(listOf("c1", "c2"), sync.resolvedConflicts)
        assertEquals(1, scheduler.immediate)
    }

    @Test
    fun `foreground polling enqueues through unified scheduler and never calls listDevices eagerly`() = runTest {
        val sync = FakeSyncPort().apply {
            current = status(SyncLifecycleState.IDLE)
            devicesToReturn = mutableListOf(
                SyncDeviceRecord("d1", "Phone", SyncDevicePlatform.ANDROID, 100L, null, true, null),
            )
        }
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)
        viewModel.refresh()
        advanceUntilIdle()
        assertEquals(SyncLifecycleState.IDLE, viewModel.state.value.status.state)
        assertEquals(0, sync.listDevicesCalls)

        // Recording/editing active -> foreground poll skipped completely
        viewModel.pollForegroundIfIdle(canPoll = false)
        advanceUntilIdle()
        assertEquals(0, scheduler.foregroundPoll)
        assertEquals(0, sync.runCalls)

        // Idle poll delegates to unified scheduler instead of bypassing queue
        viewModel.pollForegroundIfIdle(canPoll = true)
        advanceUntilIdle()
        assertEquals(1, scheduler.foregroundPoll)
        assertEquals(0, sync.runCalls)
        assertEquals(0, sync.listDevicesCalls)

        // Expanding Devices & Activity explicitly triggers listDevices
        viewModel.refreshDevices()
        advanceUntilIdle()
        assertEquals(1, sync.listDevicesCalls)
        assertEquals(1, viewModel.state.value.devices.size)
    }

    @Test
    fun `sync execution events transition syncing immediately and clear spinner even on no-op completion`() = runTest {
        val sync = FakeSyncPort().apply {
            current = status(SyncLifecycleState.IDLE)
        }
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)
        viewModel.refresh()
        advanceUntilIdle()
        assertEquals(SyncLifecycleState.IDLE, viewModel.state.value.status.state)

        // Any trigger (including auto/foreground) enters SYNCING immediately
        viewModel.onSyncExecutionEvent(SyncExecutionEvent.Started(SyncActivityTrigger.AUTO))
        assertEquals(SyncLifecycleState.SYNCING, viewModel.state.value.status.state)

        // Finishing with 0 applied ops and 0 conflicts still refreshes status and exits SYNCING
        val noOpResult = SyncRunResult(0, 0, 0, 0, 0)
        sync.current = status(SyncLifecycleState.IDLE).copy(lastSuccessAtEpochMillis = 1234L)
        viewModel.onSyncExecutionEvent(
            SyncExecutionEvent.Finished(
                trigger = SyncActivityTrigger.AUTO,
                result = noOpResult,
                succeeded = true,
            ),
        )
        advanceUntilIdle()

        assertEquals(SyncLifecycleState.IDLE, viewModel.state.value.status.state)
        assertEquals(1234L, viewModel.state.value.status.lastSuccessAtEpochMillis)
        assertEquals(noOpResult, viewModel.state.value.lastRunResult)
    }

    @Test
    fun `silent refresh queued during busy action drains once action completes instead of being dropped`() = runTest {
        val sync = FakeSyncPort().apply {
            current = status(SyncLifecycleState.SYNCING)
        }
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)

        var finishTriggered = false
        sync.onStatusRead = {
            if (!finishTriggered) {
                finishTriggered = true
                // Simulate background worker finishing while refresh() is still busy
                sync.current = status(SyncLifecycleState.IDLE).copy(lastSuccessAtEpochMillis = 5678L)
                viewModel.onSyncExecutionEvent(
                    SyncExecutionEvent.Finished(
                        trigger = SyncActivityTrigger.AUTO,
                        result = SyncRunResult(0, 0, 0, 0, 0),
                        succeeded = true,
                    ),
                )
            }
        }

        viewModel.refresh()
        advanceUntilIdle()

        // Pending silent refresh must have drained after refresh() finished so UI is NOT stuck in SYNCING
        assertEquals(SyncLifecycleState.IDLE, viewModel.state.value.status.state)
        assertEquals(5678L, viewModel.state.value.status.lastSuccessAtEpochMillis)
    }

    @Test
    fun `foreground polling self-heals stale syncing state`() = runTest {
        val sync = FakeSyncPort().apply {
            current = status(SyncLifecycleState.SYNCING)
        }
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)
        viewModel.refresh()
        advanceUntilIdle()
        assertEquals(SyncLifecycleState.SYNCING, viewModel.state.value.status.state)

        // Rust already settled to IDLE; foreground tick reconciles stale UI state
        sync.current = status(SyncLifecycleState.IDLE).copy(lastSuccessAtEpochMillis = 777L)
        viewModel.pollForegroundIfIdle(canPoll = true)
        advanceUntilIdle()

        assertEquals(SyncLifecycleState.IDLE, viewModel.state.value.status.state)
        assertEquals(777L, viewModel.state.value.status.lastSuccessAtEpochMillis)
        assertEquals(0, scheduler.foregroundPoll)
    }

    @Test
    fun `stale silent refresh cannot overwrite newer syncing event or newer silent refresh`() = runTest {
        val sync = FakeSyncPort().apply {
            current = status(SyncLifecycleState.SYNCING)
        }
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)
        viewModel.refresh()
        advanceUntilIdle()

        val staleGate = CompletableDeferred<Unit>()
        var callCount = 0
        sync.onStatusReadSuspend = {
            callCount += 1
            if (callCount == 1) {
                // First silent refresh stalls after reading stale SYNCING snapshot
                staleGate.await()
            }
        }

        // First silent refresh reads SYNCING and stalls
        viewModel.refreshStatusSilently()
        testScheduler.runCurrent()

        // Second silent refresh reads IDLE and completes immediately
        sync.current = status(SyncLifecycleState.IDLE).copy(lastSuccessAtEpochMillis = 900L)
        viewModel.refreshStatusSilently()
        advanceUntilIdle()
        assertEquals(SyncLifecycleState.IDLE, viewModel.state.value.status.state)
        assertEquals(900L, viewModel.state.value.status.lastSuccessAtEpochMillis)

        // Unblocking stale refresh must NOT overwrite state back to SYNCING
        staleGate.complete(Unit)
        advanceUntilIdle()
        assertEquals(SyncLifecycleState.IDLE, viewModel.state.value.status.state)
        assertEquals(900L, viewModel.state.value.status.lastSuccessAtEpochMillis)

        // Started event also invalidates an in-flight silent refresh
        val preStartGate = CompletableDeferred<Unit>()
        sync.onStatusReadSuspend = { preStartGate.await() }
        sync.current = status(SyncLifecycleState.IDLE)
        viewModel.refreshStatusSilently()
        testScheduler.runCurrent()
        viewModel.onSyncExecutionEvent(SyncExecutionEvent.Started(SyncActivityTrigger.AUTO))
        assertEquals(SyncLifecycleState.SYNCING, viewModel.state.value.status.state)
        preStartGate.complete(Unit)
        advanceUntilIdle()
        assertEquals(SyncLifecycleState.SYNCING, viewModel.state.value.status.state)
    }

    @Test
    fun `disconnect and pause invalidate an in-flight silent refresh`() = runTest {
        val sync = FakeSyncPort().apply {
            current = status(SyncLifecycleState.IDLE)
        }
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)
        viewModel.refresh()
        advanceUntilIdle()

        val pauseGate = CompletableDeferred<Unit>()
        sync.onStatusReadSuspend = { pauseGate.await() }
        viewModel.refreshStatusSilently()
        testScheduler.runCurrent()

        sync.onStatusReadSuspend = null
        viewModel.setPaused(true)
        advanceUntilIdle()
        assertEquals(SyncLifecycleState.PAUSED, viewModel.state.value.status.state)
        pauseGate.complete(Unit)
        advanceUntilIdle()
        assertEquals(SyncLifecycleState.PAUSED, viewModel.state.value.status.state)

        val disconnectGate = CompletableDeferred<Unit>()
        sync.onStatusReadSuspend = { disconnectGate.await() }
        viewModel.refreshStatusSilently()
        testScheduler.runCurrent()

        sync.onStatusReadSuspend = null
        viewModel.disconnect()
        advanceUntilIdle()
        assertEquals(SyncLifecycleState.DISABLED, viewModel.state.value.status.state)
        disconnectGate.complete(Unit)
        advanceUntilIdle()
        assertEquals(SyncLifecycleState.DISABLED, viewModel.state.value.status.state)

        // Late Finished event after disconnect must not repopulate lastRunResult
        viewModel.onSyncExecutionEvent(
            SyncExecutionEvent.Finished(
                trigger = SyncActivityTrigger.AUTO,
                result = SyncRunResult(1, 0, 1, 0, 0),
                succeeded = true,
            ),
        )
        assertEquals(null, viewModel.state.value.lastRunResult)
    }

    @Test
    fun `onSyncQueueTerminated skips duplicate refresh when Finished refresh is active and recovers stale syncing`() = runTest {
        val gate = CompletableDeferred<Unit>()
        var statusReads = 0
        val sync = FakeSyncPort().apply {
            current = status(SyncLifecycleState.IDLE)
        }
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)
        viewModel.refresh()
        advanceUntilIdle()

        sync.onStatusReadSuspend = {
            statusReads += 1
            gate.await()
        }

        // Started enters SYNCING; Finished starts a silent refresh held at gate
        viewModel.onSyncExecutionEvent(SyncExecutionEvent.Started(SyncActivityTrigger.AUTO))
        assertEquals(SyncLifecycleState.SYNCING, viewModel.state.value.status.state)
        viewModel.onSyncExecutionEvent(
            SyncExecutionEvent.Finished(SyncActivityTrigger.AUTO, result = null, succeeded = true),
        )
        testScheduler.runCurrent()
        assertEquals(1, statusReads)

        // Terminal signal arriving while Finished's refresh is already active must not duplicate status reads
        viewModel.onSyncQueueTerminated()
        testScheduler.runCurrent()
        assertEquals(1, statusReads)

        gate.complete(Unit)
        advanceUntilIdle()
        assertEquals(SyncLifecycleState.IDLE, viewModel.state.value.status.state)

        // If Finished never arrived (OS kill) while stuck in SYNCING, terminal signal recovers state
        sync.onStatusReadSuspend = { statusReads += 1 }
        viewModel.onSyncExecutionEvent(SyncExecutionEvent.Started(SyncActivityTrigger.AUTO))
        assertEquals(SyncLifecycleState.SYNCING, viewModel.state.value.status.state)
        viewModel.onSyncQueueTerminated()
        advanceUntilIdle()
        assertEquals(SyncLifecycleState.IDLE, viewModel.state.value.status.state)
        assertEquals(2, statusReads)
    }

    @Test
    fun `explicit refresh does not regress SYNCING back to stale IDLE when Started arrives mid-refresh`() = runTest {
        val gate = CompletableDeferred<Unit>()
        val sync = FakeSyncPort().apply {
            current = status(SyncLifecycleState.IDLE)
        }
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)
        viewModel.refresh()
        advanceUntilIdle()
        assertEquals(SyncLifecycleState.IDLE, viewModel.state.value.status.state)

        sync.onPairingInfoReadSuspend = { gate.await() }
        viewModel.refresh()
        testScheduler.runCurrent()

        // Started arrives after refresh() already read IDLE and is awaiting getPairingInfo()
        viewModel.onSyncExecutionEvent(SyncExecutionEvent.Started(SyncActivityTrigger.AUTO))
        assertEquals(SyncLifecycleState.SYNCING, viewModel.state.value.status.state)

        gate.complete(Unit)
        advanceUntilIdle()
        assertEquals(SyncLifecycleState.SYNCING, viewModel.state.value.status.state)
    }

    @Test
    fun `upgradeLockedVault upgrades vault in place with optional provider credential`() = runTest {
        val sync = FakeSyncPort().apply {
            current = status(SyncLifecycleState.LOCKED).copy(
                protocolVersion = 3,
                upgradeAvailable = true,
            )
        }
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)
        advanceUntilIdle()

        viewModel.upgradeLockedVault("provider-pass", "  master pass  ")
        advanceUntilIdle()

        assertEquals("provider-pass" to "  master pass  ", sync.lastLockedUpgradeArgs)
        assertEquals(SyncLifecycleState.IDLE, viewModel.state.value.status.state)
        assertTrue(viewModel.state.value.vaultUpgradedNotice)
    }

    @Test
    fun `foreground completion event refreshes state after local push with zero remote ops`() = runTest {
        val sync = FakeSyncPort().apply {
            current = status(SyncLifecycleState.IDLE).copy(pendingOperationCount = 2)
        }
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles)
        viewModel.refresh()
        advanceUntilIdle()
        assertEquals(2L, viewModel.state.value.status.pendingOperationCount)

        val pushResult = SyncRunResult(
            pulledSegmentCount = 0,
            pushedSegmentCount = 1,
            appliedOperationCount = 0,
            publishedOperationCount = 2,
            conflictCount = 0,
        )
        sync.current = status(SyncLifecycleState.IDLE).copy(pendingOperationCount = 0, lastSuccessAtEpochMillis = 999L)
        viewModel.onSyncExecutionEvent(
            SyncExecutionEvent.Finished(
                trigger = SyncActivityTrigger.FOREGROUND,
                result = pushResult,
                succeeded = true,
            ),
        )
        advanceUntilIdle()

        assertEquals(0L, viewModel.state.value.status.pendingOperationCount)
        assertEquals(999L, viewModel.state.value.status.lastSuccessAtEpochMillis)
        assertEquals(pushResult, viewModel.state.value.lastRunResult)
    }

    @Test
    fun `setPaused resume and upgradeRemoteVault pass syncPolicy to periodic scheduler`() = runTest {
        val customPolicy = SyncPolicy(autoSyncEnabled = true, periodicIntervalHours = 12L, wifiOnly = true)
        val policyPort = FakePolicyPort().apply { update(customPolicy) }
        val sync = FakeSyncPort().apply { current = status(SyncLifecycleState.PAUSED) }
        val scheduler = FakeScheduler()
        val viewModel = SyncSettingsViewModel(sync, scheduler, FakeFiles, policyPort)
        advanceUntilIdle()

        sync.current = status(SyncLifecycleState.IDLE)
        viewModel.setPaused(false)
        advanceUntilIdle()

        assertEquals(customPolicy, scheduler.lastPeriodicPolicy)
        assertEquals(1, scheduler.periodic)

        viewModel.runNow()
        advanceUntilIdle()
        assertEquals(customPolicy, scheduler.lastImmediatePolicy)

        viewModel.upgradeRemoteVault(
            provider = WebDavSyncProvider("https://dav.example.com", "sona", "user", "pw"),
            vaultId = "v1",
            password = "master-pw",
            scope = null,
        )
        advanceUntilIdle()
        assertEquals(customPolicy, scheduler.lastPeriodicPolicy)
        assertEquals(2, scheduler.periodic)
    }

    @Test
    fun `joinWithPairingToken refreshes state when post-persist failure occurs`() = runTest {
        val sync = FakeSyncPort().apply {
            current = status(SyncLifecycleState.DISABLED)
            joinWithTokenHook = {
                current = status(SyncLifecycleState.IDLE).copy(vaultId = "vault-joined", providerId = "webdav")
                throw IllegalStateException("post-join failure")
            }
        }
        val viewModel = SyncSettingsViewModel(sync, FakeScheduler(), FakeFiles)

        viewModel.joinWithPairingToken("sonasync://v3?data=encrypted", "123456")
        advanceUntilIdle()

        assertEquals(SyncLifecycleState.IDLE, viewModel.state.value.status.state)
        assertEquals("vault-joined", viewModel.state.value.status.vaultId)
        assertEquals(SyncUiError.OPERATION_FAILED, viewModel.state.value.errorCategory)
    }

    private class FakePolicyPort : SyncPolicyPort {
        private val flow = MutableStateFlow(SyncPolicy())
        val current: SyncPolicy get() = flow.value
        override val policy: Flow<SyncPolicy> = flow
        override suspend fun load() = flow.value
        override suspend fun update(policy: SyncPolicy) {
            flow.value = policy
        }
    }

    private class FakeScheduler : SyncSchedulerPort {
        var periodic = 0
        var immediate = 0
        var foregroundPoll = 0
        var cancelled = 0
        var lastPeriodicPolicy: SyncPolicy? = null
        var lastImmediatePolicy: SyncPolicy? = null
        var lastForegroundPollPolicy: SyncPolicy? = null
        override fun schedulePeriodic() { periodic += 1 }
        override fun schedulePeriodic(policy: SyncPolicy) {
            lastPeriodicPolicy = policy
            periodic += 1
        }
        override fun scheduleAfterLocalChange() = Unit
        override fun scheduleForegroundPoll() { foregroundPoll += 1 }
        override fun scheduleForegroundPoll(policy: SyncPolicy) {
            lastForegroundPollPolicy = policy
            foregroundPoll += 1
        }
        override fun scheduleImmediate() { immediate += 1 }
        override fun scheduleImmediate(policy: SyncPolicy) {
            lastImmediatePolicy = policy
            immediate += 1
        }
        override fun cancelAll() { cancelled += 1 }
    }

    private class FakeSyncPort : SyncPort {
        var current = status(SyncLifecycleState.IDLE)
        var nextRunResult = SyncRunResult(0, 0, 0, 0, 0)
        var savedCred = false
        var runCalls = 0
        var createCalls = 0
        var joinCalls = 0
        var joinWithTokenCalls = 0
        var upgradeCalls = 0
        var lastProvider: SyncProviderConfig? = null
        var failure: Exception? = null
        var previewJoinFailure: Exception? = null
        var joinFailure: Exception? = null
        var joinWithTokenHook: (() -> Unit)? = null
        var conflictsToReturn: List<SyncConflict> = emptyList()
        val resolvedConflicts = mutableListOf<String>()
        var devicesToReturn = mutableListOf<SyncDeviceRecord>()
        var listDevicesCalls = 0
        var lastLockedUpgradeArgs: Pair<String, String>? = null
        var logsToReturn: List<SyncActivityEntry> = emptyList()
        var onStatusRead: (() -> Unit)? = null
        var onStatusReadSuspend: (suspend () -> Unit)? = null
        override suspend fun status(): SyncStatus {
            val snapshot = failure?.let { throw it } ?: current
            onStatusRead?.invoke()
            onStatusReadSuspend?.invoke()
            return snapshot
        }
        override suspend fun hasSavedProviderCredential(): Boolean = savedCred
        var discovered = emptyList<DiscoveredVaultSummary>()
        var pairingInfo: SyncPairingInfo? = SyncPairingInfo("webdav", "vault", "https://dav.example", "Sona", "alice")
        var onPairingInfoReadSuspend: (suspend () -> Unit)? = null
        override suspend fun discoverVaults(provider: SyncProviderConfig) = discovered
        override suspend fun getPairingInfo(): SyncPairingInfo? {
            onPairingInfoReadSuspend?.invoke()
            return pairingInfo
        }
        override suspend fun createVault(
            provider: SyncProviderConfig,
            preset: SyncPreset,
            masterPassword: String,
            vaultId: String?,
            createRecoveryKey: Boolean,
        ): SyncCreateResult {
            createCalls += 1
            lastProvider = provider
            return SyncCreateResult(vaultId ?: "vault", "device", if (createRecoveryKey) "recovery-key" else null, current)
        }
        override suspend fun setPaused(paused: Boolean): SyncStatus = status(
            if (paused) SyncLifecycleState.PAUSED else SyncLifecycleState.IDLE,
        ).also { current = it }
        override suspend fun runNow(): SyncRunResult {
            runCalls += 1
            return nextRunResult
        }
        override suspend fun testProvider(provider: SyncProviderConfig): String {
            failure?.let { throw it }
            return if (provider is S3SyncProvider) "S3 Storage" else "WebDAV"
        }
        override suspend fun previewJoin(provider: SyncProviderConfig, vaultId: String, masterPassword: String): SyncJoinPreview {
            previewJoinFailure?.let { throw it }
            return SyncJoinPreview(0, 0, 0)
        }
        override suspend fun join(provider: SyncProviderConfig, vaultId: String, masterPassword: String): SyncRunResult {
            joinFailure?.let { throw it }
            joinCalls += 1
            lastProvider = provider
            return SyncRunResult(0, 0, 0, 0, 0)
        }
        override suspend fun join(
            provider: SyncProviderConfig,
            vaultId: String,
            masterPassword: String,
            scope: SyncScopeConfig?,
        ): SyncRunResult = join(provider, vaultId, masterPassword)
        override suspend fun updateScope(scope: SyncScopeConfig): SyncStatus =
            current.copy(scope = scope, preset = scope.matchedPreset()).also { current = it }
        override suspend fun upgradeRemoteVault(
            provider: SyncProviderConfig,
            vaultId: String,
            masterPassword: String,
            scope: SyncScopeConfig?,
        ): SyncPreset {
            upgradeCalls += 1
            return SyncPreset.STANDARD
        }
        override suspend fun createPairingBundle(
            mode: PairingSecretMode,
            includeProviderSecret: Boolean,
            masterPassword: String?,
        ) = PairingBundle(
            token = "sonasync://v3?data=encrypted",
            pin = if (mode == PairingSecretMode.PIN) "123456" else null,
            includesProviderSecret = includeProviderSecret,
            includesVaultKey = true,
            vaultId = "vault",
            providerId = "webdav",
        )
        override suspend fun joinWithPairingToken(
            token: String,
            secret: String,
            providerPassword: String?,
            scope: SyncScopeConfig?,
        ): SyncRunResult {
            joinWithTokenCalls += 1
            joinWithTokenHook?.invoke()
            return SyncRunResult(0, 0, 0, 0, 0)
        }
        override suspend fun unlock(providerPassword: String, masterPassword: String) = current
        override suspend fun unlockWithRecovery(providerPassword: String, recoveryKey: String) = current
        override suspend fun lock() = Unit
        override suspend fun disconnect() = status(SyncLifecycleState.DISABLED)
        override suspend fun changePreset(preset: SyncPreset, confirmShrink: Boolean) = current
        override suspend fun changeMasterPassword(currentPassword: String, nextPassword: String) = Unit
        override suspend fun generateRecoveryKey() = "recovery-key"
        override suspend fun listConflicts() = conflictsToReturn
        override suspend fun conflictDetail(conflictId: String) = null
        override suspend fun resolveConflict(conflictId: String, resolution: SyncConflictResolution) {
            resolvedConflicts.add(conflictId)
        }
        override suspend fun updateProviderConfig(provider: SyncProviderConfig): SyncPairingInfo {
            val webdav = provider as WebDavSyncProvider
            val next = SyncPairingInfo("webdav", "vault", webdav.serverUrl, webdav.remoteRoot, webdav.username)
            pairingInfo = next
            return next
        }
        override suspend fun upgradeCurrentVault(
            providerPassword: String,
            masterPasswordOrRecoveryKey: String,
        ): SyncStatus {
            lastLockedUpgradeArgs = providerPassword to masterPasswordOrRecoveryKey
            current = status(SyncLifecycleState.IDLE).copy(protocolVersion = 4, upgradeAvailable = false)
            return current
        }

        override suspend fun listDevices(): List<SyncDeviceRecord> {
            listDevicesCalls += 1
            return devicesToReturn.toList()
        }
        override suspend fun renameCurrentDevice(displayName: String): SyncDeviceRecord {
            val idx = devicesToReturn.indexOfFirst { it.isCurrentDevice }
            val updated = if (idx >= 0) devicesToReturn[idx].copy(displayName = displayName) else SyncDeviceRecord("d1", displayName, SyncDevicePlatform.ANDROID, 100L, null, true, null)
            if (idx >= 0) devicesToReturn[idx] = updated else devicesToReturn.add(updated)
            return updated
        }
        override suspend fun removeDevice(deviceId: String) {
            devicesToReturn.removeAll { it.deviceId == deviceId }
        }
        override suspend fun listActivityLogs(limit: Int) = logsToReturn
    }

    private object FakeFiles : FileTransferPort {
        override suspend fun stageImport(sourceUri: String) = error("unused")
        override suspend fun publishExport(stagedPath: String, destinationUri: String) = Unit
        override suspend fun createExportStagingPath(fileName: String) = error("unused")
        override suspend fun cleanup(path: String) = Unit
        override suspend fun publishText(text: String, destinationUri: String) = Unit
    }

    companion object {
        private fun status(state: SyncLifecycleState) = SyncStatus(state, null, null, null, null, 0, 0, null, null)
    }
}
