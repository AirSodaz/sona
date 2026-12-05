package com.sona.android.adapters.android.sync

import com.sona.android.application.llm.LlmConfigurationPort
import com.sona.android.application.recording.BatchCredentialResolverPort
import com.sona.android.application.recording.BatchCredentialSettingsPort
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.OnlineBatchCredential
import com.sona.android.application.sync.AppCredentialBridgePort
import com.sona.android.application.sync.AppCredentialRecord
import kotlinx.coroutines.flow.first

/**
 * Bridges Core/UniFFI `CredentialProfile` sync records with Android Keystore
 * credential repositories (`LlmConfigurationPort` + `BatchCredentialSettingsPort`).
 *
 * Plaintext secrets never cross into SQLite; they are read/written exclusively
 * through AndroidKeyStore-backed repositories during active sync cycles.
 */
class AndroidAppCredentialBridge(
    private val llmConfiguration: LlmConfigurationPort,
    private val batchCredentialSettings: BatchCredentialSettingsPort,
    private val batchCredentialResolver: BatchCredentialResolverPort,
    private val clockMillis: () -> Long = System::currentTimeMillis,
) : AppCredentialBridgePort {
    override suspend fun listLocalCredentials(): List<AppCredentialRecord> {
        val now = clockMillis()
        val records = mutableListOf<AppCredentialRecord>()

        val llmConfig = llmConfiguration.configuration.first()
        val llmKey = llmConfiguration.loadApiKey()?.takeIf { it.isNotBlank() }
        if (llmConfig.configured && llmKey != null) {
            records += AppCredentialRecord(
                entityId = "llm_provider::${llmConfig.providerId}",
                category = CATEGORY_LLM_PROVIDER,
                targetId = llmConfig.providerId,
                fields = mapOf("apiKey" to llmKey),
                updatedAtMs = now,
            )
        }

        val batchConfig = batchCredentialSettings.configuration.first()
        for (providerId in batchConfig.configuredProviderIds) {
            val cred = batchCredentialResolver.load(providerId) ?: continue
            val apiKey = cred.apiKey.takeIf { it.isNotBlank() } ?: continue
            val canonicalId = OnlineAsrProviderIds.normalizeLegacyId(providerId) ?: providerId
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
        val apiKey = extractApiKey(record.fields) ?: return false
        return when (record.category) {
            CATEGORY_LLM_PROVIDER -> {
                val targetId = record.targetId.trim().takeIf { it.isNotEmpty() } ?: return false
                val current = llmConfiguration.configuration.first()
                if (!current.configured || current.providerId == targetId) {
                    val nextConfig = if (current.providerId == targetId) {
                        current.copy(configured = true)
                    } else {
                        val providerMeta = llmConfiguration.providers.first()
                            .firstOrNull { it.id == targetId || targetId in it.aliases }
                        current.copy(
                            providerId = targetId,
                            strategy = providerMeta?.strategy ?: current.strategy,
                            baseUrl = providerMeta?.apiHost?.takeIf { it.isNotBlank() } ?: current.baseUrl,
                            apiPath = providerMeta?.apiPath ?: current.apiPath,
                            apiVersion = providerMeta?.apiVersion ?: current.apiVersion,
                            configured = true,
                        )
                    }
                    if (nextConfig.validate(apiKey)) {
                        llmConfiguration.save(nextConfig, apiKey)
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            }

            CATEGORY_ASR_ONLINE,
            CATEGORY_ASR_BATCH,
            CATEGORY_ASR_STREAMING,
            -> {
                val canonicalId = OnlineAsrProviderIds.normalizeLegacyId(record.targetId) ?: return false
                batchCredentialSettings.save(canonicalId, OnlineBatchCredential(apiKey))
                true
            }

            else -> false // `media_server`, `http_api_server`, `llm_model` are Desktop-only or not stored locally.
        }
    }

    override suspend fun deleteLocalCredential(entityId: String) {
        val separator = "::"
        val idx = entityId.indexOf(separator)
        if (idx <= 0) return
        val category = entityId.substring(0, idx)
        val targetId = entityId.substring(idx + separator.length)
        when (category) {
            CATEGORY_LLM_PROVIDER -> {
                val current = llmConfiguration.configuration.first()
                if (current.providerId == targetId) {
                    llmConfiguration.clear()
                }
            }

            CATEGORY_ASR_ONLINE,
            CATEGORY_ASR_BATCH,
            CATEGORY_ASR_STREAMING,
            -> {
                val canonicalId = OnlineAsrProviderIds.normalizeLegacyId(targetId) ?: return
                batchCredentialSettings.clear(canonicalId)
            }

            else -> Unit
        }
    }

    private fun extractApiKey(fields: Map<String, String>): String? =
        (fields["apiKey"] ?: fields["api_key"] ?: fields["accessToken"])
            ?.trim()
            ?.takeIf { it.isNotEmpty() }

    companion object {
        const val CATEGORY_LLM_PROVIDER = "llm_provider"
        const val CATEGORY_ASR_ONLINE = "asr_online"
        const val CATEGORY_ASR_BATCH = "asr_batch"
        const val CATEGORY_ASR_STREAMING = "asr_streaming"
    }
}
