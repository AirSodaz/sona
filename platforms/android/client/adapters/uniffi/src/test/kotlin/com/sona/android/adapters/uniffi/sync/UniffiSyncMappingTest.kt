package com.sona.android.adapters.uniffi.sync

import com.sona.android.application.sync.S3SyncProvider
import com.sona.android.application.sync.SyncLifecycleState
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.WebDavSyncProvider
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.sona_uniffi_bind.FfiDiscoveredVaultSummaryV1
import uniffi.sona_uniffi_bind.FfiSyncErrorSnapshotV1
import uniffi.sona_uniffi_bind.FfiSyncLifecycleStateV1
import uniffi.sona_uniffi_bind.FfiSyncPairingInfoV1
import uniffi.sona_uniffi_bind.FfiSyncPresetV1
import uniffi.sona_uniffi_bind.FfiSyncRunResultV1
import uniffi.sona_uniffi_bind.FfiSyncStatusSnapshotV1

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
            FfiSyncLifecycleStateV1.ERROR,
            "webdav",
            "vault-1",
            FfiSyncPresetV1.STANDARD,
            100uL,
            2uL,
            3uL,
            200uL,
            FfiSyncErrorSnapshotV1("timeout", "Timed out", true),
        ).toApplication()

        assertEquals(SyncLifecycleState.ERROR, mapped.state)
        assertEquals(2, mapped.pendingOperationCount)
        assertTrue(mapped.lastError?.retryable == true)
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
        val mapped = FfiDiscoveredVaultSummaryV1("vault-abc", FfiSyncPresetV1.FULL).toApplication()
        assertEquals("vault-abc", mapped.vaultId)
        assertEquals(SyncPreset.FULL, mapped.preset)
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
}
