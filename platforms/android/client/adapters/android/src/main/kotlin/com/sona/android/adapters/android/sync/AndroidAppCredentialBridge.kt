package com.sona.android.adapters.android.sync

import com.sona.android.adapters.android.credential.AndroidKeyStoreCredentialStore
import com.sona.android.application.llm.LlmConfigurationPort
import com.sona.android.application.recording.BatchCredentialResolverPort
import com.sona.android.application.recording.BatchCredentialSettingsPort
import com.sona.android.application.sync.AppCredentialBridgePort
import com.sona.android.application.sync.AppCredentialListingResult
import com.sona.android.application.sync.AppCredentialRecord
import kotlinx.coroutines.flow.first

/**
 * Bridges Core/UniFFI `CredentialProfile` sync records with Android Keystore
 * encrypted credential storage (`AndroidKeyStoreCredentialStore`) across all
 * 7 credential categories and full multi-field `Map<String, String>` payloads.
 *
 * Plaintext secrets never cross into SQLite; they are read/written exclusively
 * through AndroidKeyStore-backed encrypted storage during active sync cycles.
 */
class AndroidAppCredentialBridge private constructor(
    private val delegate: AppCredentialBridgePort,
) : AppCredentialBridgePort {
    constructor(store: AndroidKeyStoreCredentialStore) : this(delegate = store)

    constructor(
        llmConfiguration: LlmConfigurationPort,
        batchCredentialSettings: BatchCredentialSettingsPort,
        batchCredentialResolver: BatchCredentialResolverPort,
        clockMillis: () -> Long = System::currentTimeMillis,
    ) : this(
        delegate = LegacySplitCredentialBridge(
            llmConfiguration = llmConfiguration,
            batchCredentialSettings = batchCredentialSettings,
            batchCredentialResolver = batchCredentialResolver,
            clockMillis = clockMillis,
        ),
    )

    override suspend fun listLocalCredentials(): List<AppCredentialRecord> =
        delegate.listLocalCredentials()

    override suspend fun listLocalCredentialsLenient(): AppCredentialListingResult =
        delegate.listLocalCredentialsLenient()

    override suspend fun upsertLocalCredential(record: AppCredentialRecord): Boolean =
        delegate.upsertLocalCredential(record)

    override suspend fun deleteLocalCredential(entityId: String) {
        delegate.deleteLocalCredential(entityId)
    }

    private class LegacySplitCredentialBridge(
        private val llmConfiguration: LlmConfigurationPort,
        private val batchCredentialSettings: BatchCredentialSettingsPort,
        private val batchCredentialResolver: BatchCredentialResolverPort,
        private val clockMillis: () -> Long,
    ) : AppCredentialBridgePort {
        override suspend fun listLocalCredentials(): List<AppCredentialRecord> {
            val now = clockMillis()
            val records = mutableListOf<AppCredentialRecord>()
            for (providerId in llmConfiguration.listConfiguredProviderIds()) {
                val llmKey = llmConfiguration.loadApiKey(providerId)?.takeIf { it.isNotBlank() } ?: continue
                records += AppCredentialRecord(
                    entityId = "llm_provider::$providerId",
                    category = CATEGORY_LLM_PROVIDER,
                    targetId = providerId,
                    fields = mapOf("apiKey" to llmKey),
                    updatedAtMs = now,
                )
            }
            val batchConfig = batchCredentialSettings.configuration.first()
            for (providerId in batchConfig.configuredProviderIds) {
                val cred = batchCredentialResolver.load(providerId) ?: continue
                val apiKey = cred.apiKey.takeIf { it.isNotBlank() } ?: continue
                val canonicalId = com.sona.android.application.recording.OnlineAsrProviderIds.normalizeLegacyId(providerId)
                    ?: providerId
                records += AppCredentialRecord(
                    entityId = "asr_online::$canonicalId",
                    category = CATEGORY_ASR_ONLINE,
                    targetId = canonicalId,
                    fields = mapOf("apiKey" to apiKey),
                    updatedAtMs = now,
                )
            }
            return records
        }

        override suspend fun upsertLocalCredential(record: AppCredentialRecord): Boolean {
            val apiKey = (record.fields["apiKey"] ?: record.fields["api_key"] ?: record.fields["accessToken"])
                ?.trim()?.takeIf { it.isNotEmpty() } ?: return false
            return when (record.category) {
                CATEGORY_LLM_PROVIDER -> {
                    val targetId = record.targetId.trim().takeIf { it.isNotEmpty() } ?: return false
                    llmConfiguration.saveProviderApiKey(targetId, apiKey)
                    true
                }
                CATEGORY_ASR_ONLINE -> {
                    val canonicalId = com.sona.android.application.recording.OnlineAsrProviderIds
                        .normalizeLegacyId(record.targetId) ?: return false
                    batchCredentialSettings.save(canonicalId, com.sona.android.application.recording.OnlineBatchCredential(apiKey))
                    true
                }
                else -> false
            }
        }

        override suspend fun deleteLocalCredential(entityId: String) {
            val idx = entityId.indexOf("::")
            if (idx <= 0) return
            val category = entityId.substring(0, idx)
            val targetId = entityId.substring(idx + 2)
            when (category) {
                CATEGORY_LLM_PROVIDER -> llmConfiguration.clearProviderApiKey(targetId)
                CATEGORY_ASR_ONLINE -> {
                    val canonicalId = com.sona.android.application.recording.OnlineAsrProviderIds
                        .normalizeLegacyId(targetId) ?: return
                    batchCredentialSettings.clear(canonicalId)
                }
            }
        }
    }

    companion object {
        const val CATEGORY_LLM_PROVIDER = AndroidKeyStoreCredentialStore.CATEGORY_LLM_PROVIDER
        const val CATEGORY_LLM_MODEL = AndroidKeyStoreCredentialStore.CATEGORY_LLM_MODEL
        const val CATEGORY_ASR_ONLINE = AndroidKeyStoreCredentialStore.CATEGORY_ASR_ONLINE
        const val CATEGORY_ASR_BATCH = AndroidKeyStoreCredentialStore.CATEGORY_ASR_BATCH
        const val CATEGORY_ASR_STREAMING = AndroidKeyStoreCredentialStore.CATEGORY_ASR_STREAMING
        const val CATEGORY_MEDIA_SERVER = AndroidKeyStoreCredentialStore.CATEGORY_MEDIA_SERVER
        const val CATEGORY_HTTP_API_SERVER = AndroidKeyStoreCredentialStore.CATEGORY_HTTP_API_SERVER
    }
}
