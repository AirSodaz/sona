package com.sona.android.adapters.uniffi.sync

import com.sona.android.application.sync.S3SyncProvider
import com.sona.android.application.sync.SyncActivityOutcome
import com.sona.android.application.sync.SyncActivityTrigger
import com.sona.android.application.sync.SyncContentionException
import com.sona.android.application.sync.SyncContentionKind
import com.sona.android.application.sync.SyncCredentialScopes
import com.sona.android.application.sync.SyncDevicePlatform
import com.sona.android.application.sync.SyncExecutionEvent
import com.sona.android.application.sync.SyncLifecycleState
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncScopeConfig
import com.sona.android.application.sync.WebDavSyncProvider
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.sona_uniffi_bind.FfiDiscoveredVaultSummaryV1
import uniffi.sona_uniffi_bind.FfiSyncActivityEntryV1
import uniffi.sona_uniffi_bind.FfiSyncActivityOutcomeV1
import uniffi.sona_uniffi_bind.FfiSyncActivityTriggerV1
import uniffi.sona_uniffi_bind.FfiSyncCredentialScopesV1
import uniffi.sona_uniffi_bind.FfiSyncDevicePlatformV1
import uniffi.sona_uniffi_bind.FfiSyncDeviceRecordV1
import uniffi.sona_uniffi_bind.FfiSyncErrorSnapshotV1
import uniffi.sona_uniffi_bind.FfiSyncLifecycleStateV1
import uniffi.sona_uniffi_bind.FfiSyncPairingInfoV1
import uniffi.sona_uniffi_bind.FfiSyncPresetV1
import uniffi.sona_uniffi_bind.FfiSyncRunResultV1
import uniffi.sona_uniffi_bind.FfiSyncScopeConfigV1
import uniffi.sona_uniffi_bind.FfiSyncStatusSnapshotV1
import uniffi.sona_uniffi_bind.SonaCoreBindingException

class UniffiSyncMappingTest {
    @Test
    fun `WebDAV provider accepts HTTPS and local HTTP and uses structured JSON`() {
        val ffi = WebDavSyncProvider(" HTTPS://dav.example ", " Sona ", " user ", "secret").toFfi()
        val json = Json.parseToJsonElement(ffi.configurationJson).jsonObject

        assertEquals("webdav", ffi.providerId)
        assertEquals("https://dav.example", json.getValue("serverUrl").jsonPrimitive.content.lowercase())
        assertEquals("Sona", json.getValue("remoteRoot").jsonPrimitive.content)
        assertEquals("user", json.getValue("username").jsonPrimitive.content)
        assertEquals("secret", json.getValue("password").jsonPrimitive.content)

        val httpFfi = WebDavSyncProvider("http://127.0.0.1:8080/dav", "Sona", "u", "p").toFfi()
        val httpJson = Json.parseToJsonElement(httpFfi.configurationJson).jsonObject
        assertEquals("http://127.0.0.1:8080/dav", httpJson.getValue("serverUrl").jsonPrimitive.content)

        assertThrows(IllegalArgumentException::class.java) {
            WebDavSyncProvider("ftp://dav.example", "Sona", "u", "p").toFfi()
        }
        assertThrows(IllegalArgumentException::class.java) {
            WebDavSyncProvider("http://dav.example.com/dav", "Sona", "u", "p").toFfi()
        }
    }

    @Test
    fun `S3 provider serializes canonical fields and enforces HTTPS or local HTTP`() {
        val ffi = S3SyncProvider(
            endpoint = " https://acct.r2.cloudflarestorage.com ",
            region = " auto ",
            bucket = " sona-sync ",
            remoteRoot = " sona ",
            accessKeyId = " ak-1 ",
            secretAccessKey = "sk-1",
            forcePathStyle = true,
        ).toFfi()
        val json = Json.parseToJsonElement(ffi.configurationJson).jsonObject

        assertEquals("s3", ffi.providerId)
        assertEquals("https://acct.r2.cloudflarestorage.com", json.getValue("endpoint").jsonPrimitive.content)
        assertEquals("auto", json.getValue("region").jsonPrimitive.content)
        assertEquals("sona-sync", json.getValue("bucket").jsonPrimitive.content)
        assertEquals("sona", json.getValue("remoteRoot").jsonPrimitive.content)
        assertEquals("ak-1", json.getValue("accessKeyId").jsonPrimitive.content)
        assertEquals("sk-1", json.getValue("secretAccessKey").jsonPrimitive.content)
        assertEquals(true, json.getValue("forcePathStyle").jsonPrimitive.boolean)

        val minio = S3SyncProvider("http://localhost:9000", "us-east-1", "sona", "sona", "ak", "sk", true).toFfi()
        assertEquals("s3", minio.providerId)

        assertThrows(IllegalArgumentException::class.java) {
            S3SyncProvider("http://s3.remote.example.com", "us-east-1", "sona", "sona", "ak", "sk").toFfi()
        }
    }

    @Test
    fun `maps structured sync status and retryability`() {
        val mapped = FfiSyncStatusSnapshotV1(
            state = FfiSyncLifecycleStateV1.ERROR,
            providerId = "webdav",
            vaultId = "vault-1",
            preset = FfiSyncPresetV1.STANDARD,
            scope = FfiSyncScopeConfigV1(
                projectsAndHistory = true,
                vocabularies = true,
                templatesAndPrompts = true,
                speakerProfiles = true,
                generalSettings = true,
                aiAndAsrConfigs = true,
                syncActiveEngineSelections = false,
                automationRules = false,
                mediaServers = false,
                credentials = FfiSyncCredentialScopesV1(
                    llmProviders = true,
                    asrProviders = true,
                    mediaServers = false,
                    httpApiServer = false,
                ),
            ),
            lastSuccessAtMs = 100uL,
            pendingOperationCount = 2uL,
            conflictCount = 3uL,
            nextRetryAtMs = 200uL,
            lastError = FfiSyncErrorSnapshotV1("timeout", "Timed out", true),
            protocolVersion = 4uL,
            upgradeAvailable = false,
            recommendedPollIntervalMs = 300_000uL,
        ).toApplication()

        assertEquals(SyncLifecycleState.ERROR, mapped.state)
        assertEquals(300_000L, mapped.recommendedPollIntervalMs)
        assertEquals(2, mapped.pendingOperationCount)
        assertTrue(mapped.lastError?.retryable == true)
        assertEquals(true, mapped.scope?.credentials?.llmProviders)
        assertEquals(SyncPreset.STANDARD, mapped.scope?.matchedPreset())
    }

    @Test
    fun `maps scope config round-trip`() {
        val scope = SyncScopeConfig(
            projectsAndHistory = true,
            vocabularies = false,
            templatesAndPrompts = true,
            speakerProfiles = false,
            generalSettings = true,
            aiAndAsrConfigs = true,
            syncActiveEngineSelections = false,
            automationRules = false,
            mediaServers = false,
            credentials = SyncCredentialScopes(
                llmProviders = true,
                asrProviders = false,
                mediaServers = false,
                httpApiServer = false,
            ),
        )
        val roundTripped = scope.toFfi().toApplication()
        assertEquals(scope, roundTripped)
        assertEquals(null, roundTripped.matchedPreset())
    }

    @Test
    fun `maps run counts and rejects overflow`() {
        val result = FfiSyncRunResultV1(1uL, 0uL, 2uL, 3uL, 4uL, 5uL, false).toApplication()
        assertEquals(5, result.conflictCount)
        assertThrows(IllegalArgumentException::class.java) {
            FfiSyncRunResultV1(ULong.MAX_VALUE, 0uL, 0uL, 0uL, 0uL, 0uL, false).toApplication()
        }
    }

    @Test
    fun `maps discovered vault summary`() {
        val mapped = FfiDiscoveredVaultSummaryV1("vault-abc", FfiSyncPresetV1.FULL, 2uL, true).toApplication()
        assertEquals("vault-abc", mapped.vaultId)
        assertEquals(SyncPreset.FULL, mapped.preset)
        assertEquals(2L, mapped.protocolVersion)
        assertEquals(true, mapped.needsUpgrade)
    }

    @Test
    fun `maps sync pairing info for webdav and s3`() {
        val webdav = FfiSyncPairingInfoV1(
            providerId = "webdav",
            vaultId = "vault-xyz",
            serverUrl = "https://dav.example.com",
            remoteRoot = "Sona",
            username = "alice",
            endpoint = null,
            region = null,
            bucket = null,
            accessKeyId = null,
            forcePathStyle = null,
        ).toApplication()

        assertEquals("webdav", webdav.providerId)
        assertEquals("vault-xyz", webdav.vaultId)
        assertEquals("https://dav.example.com", webdav.serverUrl)
        assertEquals("Sona", webdav.remoteRoot)
        assertEquals("alice", webdav.username)

        val s3 = FfiSyncPairingInfoV1(
            providerId = "s3",
            vaultId = "vault-s3",
            serverUrl = null,
            remoteRoot = "sona",
            username = null,
            endpoint = "https://acct.r2.cloudflarestorage.com",
            region = "auto",
            bucket = "sona-sync",
            accessKeyId = "ak-123",
            forcePathStyle = false,
        ).toApplication()

        assertEquals("s3", s3.providerId)
        assertEquals("https://acct.r2.cloudflarestorage.com", s3.endpoint)
        assertEquals("auto", s3.region)
        assertEquals("sona-sync", s3.bucket)
        assertEquals("ak-123", s3.accessKeyId)
        assertEquals(false, s3.forcePathStyle)
    }

    @Test
    fun `maps device records and activity log entries`() {
        val device = FfiSyncDeviceRecordV1(
            deviceId = "dev-1",
            displayName = "Pixel 9",
            platform = FfiSyncDevicePlatformV1.ANDROID,
            lastSyncedAtMs = 1_750_000_000_000uL,
            appVersion = "0.10.8",
            isCurrentDevice = true,
            revokedAtMs = null,
        ).toApplication()
        assertEquals("dev-1", device.deviceId)
        assertEquals("Pixel 9", device.displayName)
        assertEquals(SyncDevicePlatform.ANDROID, device.platform)
        assertTrue(device.isCurrentDevice)

        val log = FfiSyncActivityEntryV1(
            id = "log-1",
            timestampMs = 1_750_000_005_000uL,
            trigger = FfiSyncActivityTriggerV1.FOREGROUND,
            outcome = FfiSyncActivityOutcomeV1.PARTIAL,
            pulledCount = 3uL,
            pushedCount = 2uL,
            appliedCount = 4uL,
            publishedCount = 5uL,
            conflictCount = 1uL,
            durationMs = 420uL,
            errorCode = null,
            errorMessage = null,
        ).toApplication()
        assertEquals("log-1", log.id)
        assertEquals(SyncActivityTrigger.FOREGROUND, log.trigger)
        assertEquals(SyncActivityOutcome.PARTIAL, log.outcome)
        assertEquals(4L, log.appliedCount)
        assertEquals(1L, log.conflictCount)
        assertEquals(420L, log.durationMillis)
    }

    @Test
    fun `matchedPreset ignores retired generalSettings and syncActiveEngineSelections flags`() {
        val legacyStandard = SyncScopeConfig.fromPreset(SyncPreset.STANDARD).copy(
            generalSettings = true,
            syncActiveEngineSelections = true,
        )
        assertEquals(SyncPreset.STANDARD, legacyStandard.matchedPreset())
        assertEquals(
            SyncScopeConfig.fromPreset(SyncPreset.STANDARD),
            legacyStandard.normalizedForPresetMatch(),
        )

        val legacyFull = SyncScopeConfig.fromPreset(SyncPreset.FULL).copy(
            generalSettings = true,
            syncActiveEngineSelections = true,
        )
        assertEquals(SyncPreset.FULL, legacyFull.matchedPreset())
    }

    @Test
    fun `runWithTrigger always emits Started and Finished for no-op, remote apply, failure, and cancellation`() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)

        // 1. No-op run (0 applied, 0 conflicts): emits Started & Finished without firing heavy data reload
        val noOpEvents = mutableListOf<SyncExecutionEvent>()
        var noOpDataChanges = 0
        val noOpAdapter = UniffiSyncAdapter(
            appDataDir = "/tmp/sona-test",
            onSyncDataChanged = { noOpDataChanges += 1 },
            onSyncExecutionEvent = { noOpEvents += it },
            ioDispatcher = dispatcher,
            runSyncFfi = { _, _ -> FfiSyncRunResultV1(0uL, 0uL, 1uL, 0uL, 2uL, 0uL, false) },
        )
        val noOpResult = noOpAdapter.runWithTrigger(SyncActivityTrigger.AUTO)
        assertEquals(0, noOpDataChanges)
        assertEquals(
            listOf(
                SyncExecutionEvent.Started(SyncActivityTrigger.AUTO),
                SyncExecutionEvent.Finished(SyncActivityTrigger.AUTO, noOpResult, succeeded = true),
            ),
            noOpEvents,
        )

        // 2. Remote changes applied: emits Started & Finished AND notifies data changed
        val applyEvents = mutableListOf<SyncExecutionEvent>()
        var applyDataChanges = 0
        val applyAdapter = UniffiSyncAdapter(
            appDataDir = "/tmp/sona-test",
            onSyncDataChanged = { applyDataChanges += 1 },
            onSyncExecutionEvent = { applyEvents += it },
            ioDispatcher = dispatcher,
            runSyncFfi = { _, _ -> FfiSyncRunResultV1(1uL, 0uL, 0uL, 3uL, 0uL, 0uL, false) },
        )
        val applyResult = applyAdapter.runWithTrigger(SyncActivityTrigger.FOREGROUND)
        assertEquals(1, applyDataChanges)
        assertEquals(
            listOf(
                SyncExecutionEvent.Started(SyncActivityTrigger.FOREGROUND),
                SyncExecutionEvent.Finished(SyncActivityTrigger.FOREGROUND, applyResult, succeeded = true),
            ),
            applyEvents,
        )

        // 3. Failure: emits Started & Finished(succeeded = false) and notifies data changed
        val errEvents = mutableListOf<SyncExecutionEvent>()
        var errDataChanges = 0
        val errAdapter = UniffiSyncAdapter(
            appDataDir = "/tmp/sona-test",
            onSyncDataChanged = { errDataChanges += 1 },
            onSyncExecutionEvent = { errEvents += it },
            ioDispatcher = dispatcher,
            runSyncFfi = { _, _ -> throw IllegalStateException("network timeout") },
        )
        assertTrue(runCatching { errAdapter.runWithTrigger(SyncActivityTrigger.MANUAL) }.isFailure)
        assertEquals(1, errDataChanges)
        assertEquals(
            listOf(
                SyncExecutionEvent.Started(SyncActivityTrigger.MANUAL),
                SyncExecutionEvent.Finished(SyncActivityTrigger.MANUAL, null, succeeded = false),
            ),
            errEvents,
        )

        // 4. Cancellation: still emits Finished(succeeded = false) without triggering data reload
        val cancelEvents = mutableListOf<SyncExecutionEvent>()
        var cancelDataChanges = 0
        val cancelAdapter = UniffiSyncAdapter(
            appDataDir = "/tmp/sona-test",
            onSyncDataChanged = { cancelDataChanges += 1 },
            onSyncExecutionEvent = { cancelEvents += it },
            ioDispatcher = dispatcher,
            runSyncFfi = { _, _ -> throw CancellationException("worker stopped") },
        )
        val thrown = runCatching { cancelAdapter.runWithTrigger(SyncActivityTrigger.AUTO) }.exceptionOrNull()
        assertTrue(thrown is CancellationException)
        assertEquals(0, cancelDataChanges)
        assertEquals(
            listOf(
                SyncExecutionEvent.Started(SyncActivityTrigger.AUTO),
                SyncExecutionEvent.Finished(SyncActivityTrigger.AUTO, null, succeeded = false),
            ),
            cancelEvents,
        )

        // 5. Run contention (structured error code): maps to SyncContentionException without data reload
        val contentionEvents = mutableListOf<SyncExecutionEvent>()
        var contentionDataChanges = 0
        val contentionAdapter = UniffiSyncAdapter(
            appDataDir = "/tmp/sona-test",
            onSyncDataChanged = { contentionDataChanges += 1 },
            onSyncExecutionEvent = { contentionEvents += it },
            ioDispatcher = dispatcher,
            runSyncFfi = { _, _ ->
                throw SonaCoreBindingException.Sync(
                    code = "sync_run_in_progress",
                    reason = "A sync run is already in progress.",
                )
            },
        )
        val runContentionError =
            runCatching { contentionAdapter.runWithTrigger(SyncActivityTrigger.MANUAL) }.exceptionOrNull()
        assertTrue(runContentionError is SyncContentionException)
        assertEquals(SyncContentionKind.RUN_IN_PROGRESS, (runContentionError as SyncContentionException).kind)
        assertEquals(0, contentionDataChanges)
        assertEquals(
            listOf(
                SyncExecutionEvent.Started(SyncActivityTrigger.MANUAL),
                SyncExecutionEvent.Finished(SyncActivityTrigger.MANUAL, null, succeeded = false),
            ),
            contentionEvents,
        )

        // 6. Lifecycle contention (structured error code): maps to SyncContentionException without data reload
        val lifecycleEvents = mutableListOf<SyncExecutionEvent>()
        var lifecycleDataChanges = 0
        val lifecycleAdapter = UniffiSyncAdapter(
            appDataDir = "/tmp/sona-test",
            onSyncDataChanged = { lifecycleDataChanges += 1 },
            onSyncExecutionEvent = { lifecycleEvents += it },
            ioDispatcher = dispatcher,
            runSyncFfi = { _, _ ->
                throw SonaCoreBindingException.Sync(
                    code = "sync_lifecycle_in_progress",
                    reason = "Another sync lifecycle operation is in progress.",
                )
            },
        )
        val lifecycleContentionError =
            runCatching { lifecycleAdapter.runWithTrigger(SyncActivityTrigger.AUTO) }.exceptionOrNull()
        assertTrue(lifecycleContentionError is SyncContentionException)
        assertEquals(
            SyncContentionKind.LIFECYCLE_IN_PROGRESS,
            (lifecycleContentionError as SyncContentionException).kind,
        )
        assertEquals(0, lifecycleDataChanges)
        assertEquals(
            listOf(
                SyncExecutionEvent.Started(SyncActivityTrigger.AUTO),
                SyncExecutionEvent.Finished(SyncActivityTrigger.AUTO, null, succeeded = false),
            ),
            lifecycleEvents,
        )
    }
}
