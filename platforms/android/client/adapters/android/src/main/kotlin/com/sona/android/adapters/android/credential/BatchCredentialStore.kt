package com.sona.android.adapters.android.credential

import com.sona.android.application.recording.OnlineAsrProviderIds
import kotlinx.coroutines.flow.Flow

internal fun normalizeBatchProviderStorageId(storageId: String?): String? =
    OnlineAsrProviderIds.normalizeLegacyId(storageId)

/**
 * One encrypted slot per provider plus the non-secret active provider marker.
 */
internal data class BatchCredentialRecords(
    val selectedProviderStorageId: String? = null,
    val slots: Map<String, CredentialRecord> = emptyMap(),
) {
    fun slotFor(storageId: String): CredentialRecord = slots[storageId] ?: CredentialRecord()

    override fun toString(): String =
        "BatchCredentialRecords(selectedProviderStorageId=$selectedProviderStorageId, " +
            "slots=<redacted>)"
}

internal interface BatchCredentialStore {
    val records: Flow<BatchCredentialRecords>

    suspend fun read(): BatchCredentialRecords

    suspend fun writeSlot(storageId: String, record: CredentialRecord)

    suspend fun clearSlot(storageId: String)

    suspend fun writeSelectedProvider(storageId: String)
}
