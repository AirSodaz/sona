package com.sona.android.application.recording

import kotlinx.coroutines.flow.Flow

enum class CredentialStatus {
    NOT_CONFIGURED,
    CONFIGURED,
}

/**
 * The provider that cloud batch transcription runs against, together with the
 * secret it needs. Resolved only when a transcription actually starts.
 */
data class ActiveBatchCredential(
    val providerId: String,
    val credential: OnlineBatchCredential,
)

/**
 * Everything the settings surface may know about stored batch credentials:
 * which provider is active and which providers hold a key. Never the keys.
 */
data class BatchCredentialConfiguration(
    val selectedProviderId: String = OnlineAsrProviderIds.VOLCENGINE_DOUBAO,
    val configuredProviderIds: Set<String> = emptySet(),
) {
    val selectedStatus: CredentialStatus
        get() = statusFor(selectedProviderId)

    fun statusFor(providerId: String): CredentialStatus =
        if (providerId in configuredProviderIds) {
            CredentialStatus.CONFIGURED
        } else {
            CredentialStatus.NOT_CONFIGURED
        }
}

interface BatchCredentialSettingsPort {
    val configuration: Flow<BatchCredentialConfiguration>

    suspend fun selectProvider(providerId: String)

    suspend fun save(providerId: String, credential: OnlineBatchCredential)

    suspend fun clear(providerId: String)
}

fun interface BatchCredentialResolverPort {
    suspend fun loadActive(): ActiveBatchCredential?

    suspend fun load(providerId: String): OnlineBatchCredential? =
        loadActive()?.takeIf { it.providerId == providerId }?.credential
}
