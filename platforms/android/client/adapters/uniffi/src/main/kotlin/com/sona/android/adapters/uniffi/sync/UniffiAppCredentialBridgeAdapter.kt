package com.sona.android.adapters.uniffi.sync

import com.sona.android.application.sync.AppCredentialBridgePort
import com.sona.android.application.sync.AppCredentialRecord
import kotlinx.coroutines.CancellationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import uniffi.sona_uniffi_bind.FfiAppCredentialBridge
import uniffi.sona_uniffi_bind.SonaCoreBindingException
import uniffi.sona_uniffi_bind.registerAppCredentialBridgeForAppDataDir

internal class UniffiAppCredentialBridgeAdapter(
    private val delegate: AppCredentialBridgePort,
) : FfiAppCredentialBridge {
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    override suspend fun listLocalCredentialsJson(): String = mapFailure {
        val result = delegate.listLocalCredentialsLenient()
        val recordsArray = buildJsonArray {
            result.records.forEach { record ->
                add(
                    buildJsonObject {
                        put("entityId", record.entityId)
                        put(
                            "payload",
                            buildJsonObject {
                                put("category", record.category)
                                put("targetId", record.targetId)
                                put(
                                    "fields",
                                    buildJsonObject {
                                        record.fields.forEach { (k, v) -> put(k, v) }
                                    },
                                )
                                put("updatedAtMs", record.updatedAtMs)
                            },
                        )
                    },
                )
            }
        }
        if (result.failedEntityIds.isEmpty()) {
            recordsArray.toString()
        } else {
            buildJsonObject {
                put("records", recordsArray)
                put(
                    "failedEntityIds",
                    buildJsonArray {
                        result.failedEntityIds.forEach { add(kotlinx.serialization.json.JsonPrimitive(it)) }
                    },
                )
            }.toString()
        }
    }

    override suspend fun upsertLocalCredentialJson(recordJson: String): Boolean = mapFailure {
        val obj = json.parseToJsonElement(recordJson).jsonObject
        val entityId = obj["entityId"]?.jsonPrimitive?.contentOrNull.orEmpty()
        val payloadObj = (obj["payload"] as? JsonObject)
            ?: throw IllegalArgumentException("Missing credential payload.")
        val category = payloadObj["category"]?.jsonPrimitive?.contentOrNull.orEmpty()
        val targetId = payloadObj["targetId"]?.jsonPrimitive?.contentOrNull.orEmpty()
        val fieldsObj = (payloadObj["fields"] as? JsonObject) ?: buildJsonObject {}
        val fields = buildMap {
            fieldsObj.forEach { (k, v) ->
                val value = v.jsonPrimitive.contentOrNull
                if (value != null) put(k, value)
            }
        }
        val updatedAtMs = payloadObj["updatedAtMs"]?.jsonPrimitive?.longOrNull ?: 0L
        delegate.upsertLocalCredential(
            AppCredentialRecord(
                entityId = entityId,
                category = category,
                targetId = targetId,
                fields = fields,
                updatedAtMs = updatedAtMs,
            ),
        )
    }

    override suspend fun deleteLocalCredential(entityId: String) {
        mapFailure { delegate.deleteLocalCredential(entityId) }
    }

    private suspend fun <T> mapFailure(operation: suspend () -> T): T = try {
        operation()
    } catch (error: CancellationException) {
        throw error
    } catch (error: Exception) {
        throw SonaCoreBindingException.Sync(
            code = "app_credential_bridge_error",
            reason = error.message ?: "Android app credential bridge failed.",
        )
    }
}

class UniffiAppCredentialBridgeRegistrar internal constructor(
    private val registerBinding: (String, FfiAppCredentialBridge) -> Unit,
) {
    constructor() : this(::registerAppCredentialBridgeForAppDataDir)

    fun register(appDataDir: String, store: AppCredentialBridgePort) {
        registerBinding(appDataDir, UniffiAppCredentialBridgeAdapter(store))
    }
}
