package com.sona.android.adapters.uniffi.sync

import com.sona.android.application.sync.AppCredentialBridgePort
import com.sona.android.application.sync.AppCredentialRecord
import kotlinx.coroutines.CancellationException
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import uniffi.sona_uniffi_bind.FfiAppCredentialBridge
import uniffi.sona_uniffi_bind.SonaCoreBindingException
import uniffi.sona_uniffi_bind.registerAppCredentialBridgeForAppDataDir

@Serializable
internal data class WireCredentialPayload(
    val category: String,
    val targetId: String,
    val fields: Map<String, String>,
    val updatedAtMs: Long,
)

@Serializable
internal data class WireLocalCredentialRecord(
    val entityId: String,
    val payload: WireCredentialPayload,
)

internal class UniffiAppCredentialBridgeAdapter(
    private val delegate: AppCredentialBridgePort,
) : FfiAppCredentialBridge {
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    override suspend fun listLocalCredentialsJson(): String = mapFailure {
        val records = delegate.listLocalCredentials().map { record ->
            WireLocalCredentialRecord(
                entityId = record.entityId,
                payload = WireCredentialPayload(
                    category = record.category,
                    targetId = record.targetId,
                    fields = record.fields,
                    updatedAtMs = record.updatedAtMs,
                ),
            )
        }
        json.encodeToString(records)
    }

    override suspend fun upsertLocalCredentialJson(recordJson: String): Boolean {
        return mapFailure {
            val wire = json.decodeFromString<WireLocalCredentialRecord>(recordJson)
            delegate.upsertLocalCredential(
                AppCredentialRecord(
                    entityId = wire.entityId,
                    category = wire.payload.category,
                    targetId = wire.payload.targetId,
                    fields = wire.payload.fields,
                    updatedAtMs = wire.payload.updatedAtMs,
                ),
            )
        }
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
            error.message ?: "Android app credential bridge failed.",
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
