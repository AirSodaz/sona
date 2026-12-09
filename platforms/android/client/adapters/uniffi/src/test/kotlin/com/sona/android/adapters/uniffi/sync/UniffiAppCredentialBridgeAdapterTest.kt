package com.sona.android.adapters.uniffi.sync

import com.sona.android.application.sync.AppCredentialBridgePort
import com.sona.android.application.sync.AppCredentialRecord
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class UniffiAppCredentialBridgeAdapterTest {

    @Test
    fun `serializes and deserializes multi-field credential records without kotlinx serialization plugin`() =
        runBlocking {
            val stored = linkedMapOf<String, AppCredentialRecord>()
            val port = object : AppCredentialBridgePort {
                override suspend fun listLocalCredentials() = stored.values.toList()
                override suspend fun upsertLocalCredential(record: AppCredentialRecord): Boolean {
                    stored[record.entityId] = record
                    return true
                }
                override suspend fun deleteLocalCredential(entityId: String) {
                    stored.remove(entityId)
                }
            }
            val adapter = UniffiAppCredentialBridgeAdapter(port)

            val wireJson = """
                {
                  "entityId": "asr_online::volcengine-doubao",
                  "payload": {
                    "category": "asr_online",
                    "targetId": "volcengine-doubao",
                    "fields": {
                      "apiKey": "volc-key",
                      "appKey": "volc-app",
                      "accessKey": "volc-access"
                    },
                    "updatedAtMs": 1733700000000
                  }
                }
            """.trimIndent()

            assertTrue(adapter.upsertLocalCredentialJson(wireJson))
            val saved = stored.getValue("asr_online::volcengine-doubao")
            assertEquals("asr_online", saved.category)
            assertEquals("volcengine-doubao", saved.targetId)
            assertEquals(
                mapOf("apiKey" to "volc-key", "appKey" to "volc-app", "accessKey" to "volc-access"),
                saved.fields,
            )
            assertEquals(1733700000000L, saved.updatedAtMs)

            val listed = Json.parseToJsonElement(adapter.listLocalCredentialsJson()).jsonArray
            assertEquals(1, listed.size)
            val first = listed[0].jsonObject
            assertEquals("asr_online::volcengine-doubao", first.getValue("entityId").jsonPrimitive.content)
            val payload = first.getValue("payload").jsonObject
            assertEquals("asr_online", payload.getValue("category").jsonPrimitive.content)
            assertEquals("volcengine-doubao", payload.getValue("targetId").jsonPrimitive.content)
            assertEquals(1733700000000L, payload.getValue("updatedAtMs").jsonPrimitive.long)
            assertEquals(
                "volc-access",
                payload.getValue("fields").jsonObject.getValue("accessKey").jsonPrimitive.content,
            )
        }
}
