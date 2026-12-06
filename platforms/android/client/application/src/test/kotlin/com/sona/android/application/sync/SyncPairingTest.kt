package com.sona.android.application.sync

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SyncPairingTest {
    private fun makeLegacyToken(json: String, version: String): String {
        val base64 = java.util.Base64.getEncoder().encodeToString(json.toByteArray(Charsets.UTF_8))
        return "sonasync://$version?data=${java.net.URLEncoder.encode(base64, "UTF-8")}"
    }

    @Test
    fun `decodes valid legacy webdav pairing token`() {
        val token = makeLegacyToken(
            """{"v":1,"providerId":"webdav","serverUrl":"https://dav.jianguoyun.com/dav/","remoteRoot":"Sona","username":"user@example.com","vaultId":"vault-42","providerPassword":"app-password-123"}""",
            "v1",
        )

        val payload = decodeSyncPairingToken(token) as? SyncPairingPayload.WebDav
        assertNotNull(payload)
        assertEquals(1, payload?.v)
        assertEquals("https://dav.jianguoyun.com/dav/", payload?.serverUrl)
        assertEquals("Sona", payload?.remoteRoot)
        assertEquals("user@example.com", payload?.username)
        assertEquals("vault-42", payload?.vaultId)
        assertEquals("app-password-123", payload?.providerPassword)
    }

    @Test
    fun `decodes legacy webdav token without provider password`() {
        val token = makeLegacyToken(
            """{"v":1,"providerId":"webdav","serverUrl":"https://cloud.example.com/remote.php/dav/files/user/","remoteRoot":"SonaVault","username":"user","vaultId":"vault-99"}""",
            "v1",
        )

        val payload = decodeSyncPairingToken(token) as? SyncPairingPayload.WebDav
        assertNotNull(payload)
        assertEquals(1, payload?.v)
        assertEquals("https://cloud.example.com/remote.php/dav/files/user/", payload?.serverUrl)
        assertEquals("SonaVault", payload?.remoteRoot)
        assertEquals("user", payload?.username)
        assertEquals("vault-99", payload?.vaultId)
        assertNull(payload?.providerPassword)
    }

    @Test
    fun `decodes valid legacy s3 pairing token`() {
        val token = makeLegacyToken(
            """{"v":2,"providerId":"s3","endpoint":"https://acct.r2.cloudflarestorage.com","region":"auto","bucket":"sona-sync","remoteRoot":"sona","accessKeyId":"ak-123","vaultId":"vault-s3","secretAccessKey":"sk-456","forcePathStyle":true}""",
            "v2",
        )

        val payload = decodeSyncPairingToken(token) as? SyncPairingPayload.S3
        assertNotNull(payload)
        assertEquals(2, payload?.v)
        assertEquals("https://acct.r2.cloudflarestorage.com", payload?.endpoint)
        assertEquals("auto", payload?.region)
        assertEquals("sona-sync", payload?.bucket)
        assertEquals("sona", payload?.remoteRoot)
        assertEquals("ak-123", payload?.accessKeyId)
        assertEquals("vault-s3", payload?.vaultId)
        assertEquals("sk-456", payload?.secretAccessKey)
        assertEquals(true, payload?.forcePathStyle)
    }

    @Test
    fun `decodes raw base64 string directly`() {
        val json = """{"v":1,"serverUrl":"https://example.com","remoteRoot":"Root","username":"bob","vaultId":"v1"}"""
        val rawBase64 = java.util.Base64.getEncoder().encodeToString(json.toByteArray())

        val payload = decodeSyncPairingToken(rawBase64) as? SyncPairingPayload.WebDav
        assertNotNull(payload)
        assertEquals("https://example.com", payload?.serverUrl)
        assertEquals("Root", payload?.remoteRoot)
        assertEquals("bob", payload?.username)
        assertEquals("v1", payload?.vaultId)
    }

    @Test
    fun `rejects invalid or corrupted pairing tokens`() {
        assertNull(decodeSyncPairingToken("invalid-token"))
        assertNull(decodeSyncPairingToken("sonasync://v1"))
        assertNull(decodeSyncPairingToken("sonasync://v1?data="))
        assertNull(decodeSyncPairingToken("sonasync://v1?data=bm90LWpzb24=")) // "not-json"
        assertNull(decodeSyncPairingToken(""))
    }

    @Test
    fun `detects provider preset from server URL`() {
        assertEquals(WellKnownSyncProviderId.NUTSTORE, detectProviderPresetId("https://dav.jianguoyun.com/dav/"))
        assertEquals(WellKnownSyncProviderId.NEXTCLOUD, detectProviderPresetId("https://cloud.example.com/remote.php/dav/files/user/"))
        assertEquals(WellKnownSyncProviderId.INFINICLOUD, detectProviderPresetId("https://teracloud.jp/dav/"))
        assertEquals(WellKnownSyncProviderId.SYNOLOGY, detectProviderPresetId("https://nas.example.com:5006/home/"))
        assertEquals(WellKnownSyncProviderId.ALIST, detectProviderPresetId("https://alist.example.com/dav/"))
        assertEquals(WellKnownSyncProviderId.CUSTOM, detectProviderPresetId("https://webdav.myhost.com/files/"))
    }

    @Test
    fun `detects s3 provider preset from endpoint URL`() {
        assertEquals(WellKnownS3ProviderId.CLOUDFLARE_R2, detectS3ProviderPresetId("https://abc.r2.cloudflarestorage.com"))
        assertEquals(WellKnownS3ProviderId.AWS_S3, detectS3ProviderPresetId("https://s3.us-east-1.amazonaws.com"))
        assertEquals(WellKnownS3ProviderId.ALIYUN_OSS, detectS3ProviderPresetId("https://oss-cn-hangzhou.aliyuncs.com"))
        assertEquals(WellKnownS3ProviderId.TENCENT_COS, detectS3ProviderPresetId("https://cos.ap-shanghai.myqcloud.com"))
        assertEquals(WellKnownS3ProviderId.MINIO, detectS3ProviderPresetId("http://localhost:9000"))
        assertEquals(WellKnownS3ProviderId.S3_CUSTOM, detectS3ProviderPresetId("https://s3.custom.example.com"))
    }

    @Test
    fun `validates sync server urls against https and local lan policy`() {
        assertTrue(validateSyncServerUrl("https://dav.example.com").valid)
        assertTrue(validateSyncServerUrl("http://localhost:9000").valid)
        assertTrue(validateSyncServerUrl("http://192.168.1.50:8080/dav").valid)
        assertTrue(validateSyncServerUrl("http://10.0.0.1:9000").valid)
        assertTrue(validateSyncServerUrl("http://100.64.1.2:9000").valid)
        assertTrue(validateSyncServerUrl("http://nas.local:5005/").valid)

        val remoteHttp = validateSyncServerUrl("http://s3.example.com")
        assertFalse(remoteHttp.valid)
        assertEquals(SyncUrlValidationError.HTTP_NOT_LOCAL, remoteHttp.error)

        val ftp = validateSyncServerUrl("ftp://dav.example.com")
        assertFalse(ftp.valid)
        assertEquals(SyncUrlValidationError.UNSUPPORTED_SCHEME, ftp.error)
    }

    @Test
    fun `detects encrypted v3 pairing tokens without decoding plaintext`() {
        assertTrue(isEncryptedPairingToken("sonasync://v3?data=abc123"))
        assertTrue(isEncryptedPairingToken("  SONASYNC://V3?data=xyz  "))
        assertFalse(isEncryptedPairingToken("sonasync://v2?data=abc"))
        assertNull(decodeSyncPairingToken("sonasync://v3?data=abc123"))
    }
}
