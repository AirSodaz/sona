package com.sona.android.adapters.android.credential

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.core.handlers.ReplaceFileCorruptionHandler
import androidx.datastore.preferences.core.MutablePreferences
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.emptyPreferences
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import com.sona.android.adapters.android.llm.AndroidLlmCredentialStore
import com.sona.android.application.llm.LlmCredentialStorePort
import com.sona.android.application.recording.ActiveBatchCredential
import com.sona.android.application.recording.BatchCredentialConfiguration
import com.sona.android.application.recording.BatchCredentialResolverPort
import com.sona.android.application.recording.BatchCredentialSettingsPort
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.OnlineBatchCredential
import com.sona.android.application.sync.AppCredentialBridgePort
import com.sona.android.application.sync.AppCredentialListingResult
import com.sona.android.application.sync.AppCredentialRecord
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.charset.CodingErrorAction
import java.security.MessageDigest
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

internal data class LegacyBatchMigrationSource(
    val settings: BatchCredentialSettingsPort,
    val resolver: BatchCredentialResolverPort,
    val close: suspend () -> Unit = {},
)

/**
 * Hardware-backed unified Android Keystore credential store supporting all 7 `CredentialCategory`
 * values (`llm_provider`, `llm_model`, `asr_online`, `asr_batch`, `asr_streaming`, `media_server`,
 * `http_api_server`) with multi-field `Map<String, String>` payloads and idempotent migration from
 * legacy `AndroidLlmCredentialStore` and `AndroidBatchCredentialRepository`.
 */
class AndroidKeyStoreCredentialStore internal constructor(
    private val dataStore: DataStore<Preferences>,
    private val cipherForSlot: (String) -> CredentialCipher,
    private val onLocalChange: () -> Unit = {},
    private val clockMillis: () -> Long = System::currentTimeMillis,
    private val legacyLlmFactory: () -> LlmCredentialStorePort? = { null },
    private val legacyBatchFactory: () -> LegacyBatchMigrationSource? = { null },
) : AppCredentialBridgePort {
    private val operations = Mutex()
    private val changeCounter = MutableStateFlow(0L)
    @Volatile
    private var legacyMigrationCompleted = false

    val credentialChanges: Flow<Long> = changeCounter

    suspend fun getFields(category: String, targetId: String): Map<String, String>? {
        val canonical = canonicalEntity(category, targetId) ?: return null
        ensureMigrated()
        return operations.withLock {
            loadRecordLocked(canonical.entityId)?.fields
        }
    }

    suspend fun listCategoryTargetIds(category: String): Set<String> {
        val normalizedCategory = normalizeCategory(category) ?: return emptySet()
        ensureMigrated()
        return operations.withLock {
            val prefs = dataStore.data.first()
            readConfiguredEntities(prefs)
                .mapNotNull { entityId ->
                    parseEntityId(entityId)?.takeIf { it.category == normalizedCategory }?.targetId
                }
                .toSet()
        }
    }

    private suspend fun setFieldsLocked(
        canonical: CanonicalEntity,
        cleaned: Map<String, String>,
        updatedAtMs: Long,
    ): Boolean {
        val existing = loadRecordLocked(canonical.entityId)
        if (existing != null && existing.fields == cleaned) {
            return false
        }
        val wire = encodePayloadJson(
            category = canonical.category,
            targetId = canonical.targetId,
            fields = cleaned,
            updatedAtMs = updatedAtMs,
        )
        val plaintext = wire.encodeToByteArray()
        val slotId = slotStorageId(canonical.entityId)
        val envelopeRecord = try {
            encryptPayload(cipherForSlot(slotId), plaintext)
        } finally {
            plaintext.fill(0)
        }
        dataStore.edit { prefs ->
            writeEntitySlot(prefs, canonical.entityId, slotId, envelopeRecord)
        }
        return true
    }

    suspend fun setFields(
        category: String,
        targetId: String,
        fields: Map<String, String>,
        updatedAtMs: Long = clockMillis(),
        notifyLocalChange: Boolean = true,
    ): Boolean {
        val canonical = canonicalEntity(category, targetId) ?: return false
        val cleaned = cleanFields(fields)
        if (cleaned.isEmpty()) {
            deleteEntity(canonical.entityId, notifyLocalChange = notifyLocalChange)
            return false
        }
        ensureMigrated()
        val changed = operations.withLock {
            setFieldsLocked(canonical, cleaned, updatedAtMs)
        }
        if (changed) {
            changeCounter.value += 1
            if (notifyLocalChange) {
                onLocalChange()
            }
        }
        return changed
    }

    suspend fun deleteEntity(entityId: String, notifyLocalChange: Boolean = true) {
        val parsed = parseEntityId(entityId) ?: return
        ensureMigrated()
        val deleted = operations.withLock {
            val prefs = dataStore.data.first()
            val slotId = slotStorageId(parsed.entityId)
            val existed = parsed.entityId in readConfiguredEntities(prefs) ||
                CredentialEnvelope.inspect(readEntitySlot(prefs, slotId)) != CredentialEnvelopeState.Empty
            dataStore.edit { mutablePrefs ->
                removeEntitySlot(mutablePrefs, parsed.entityId, slotId)
            }
            try {
                cipherForSlot(slotId).deleteKey()
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                // Best-effort Keystore alias cleanup; the encrypted slot is already removed.
            }
            existed
        }
        if (deleted) {
            changeCounter.value += 1
            if (notifyLocalChange) {
                onLocalChange()
            }
        }
    }

    override suspend fun listLocalCredentials(): List<AppCredentialRecord> {
        ensureMigrated()
        return operations.withLock {
            val prefs = dataStore.data.first()
            val entities = readConfiguredEntities(prefs).sorted()
            entities.mapNotNull { entityId ->
                loadRecordLocked(entityId)
            }
        }
    }

    override suspend fun listLocalCredentialsLenient(): AppCredentialListingResult {
        ensureMigrated()
        return operations.withLock {
            val prefs = dataStore.data.first()
            val entities = readConfiguredEntities(prefs).sorted()
            val records = mutableListOf<AppCredentialRecord>()
            val failedEntityIds = mutableListOf<String>()
            for (entityId in entities) {
                when (val outcome = loadRecordLenientLocked(entityId)) {
                    is LenientRecordOutcome.Found -> records += outcome.record
                    LenientRecordOutcome.Empty -> Unit
                    is LenientRecordOutcome.Failed -> failedEntityIds += outcome.entityId
                }
            }
            AppCredentialListingResult(
                records = records,
                failedEntityIds = failedEntityIds,
            )
        }
    }

    override suspend fun upsertLocalCredential(record: AppCredentialRecord): Boolean {
        val parsed = parseEntityId(record.entityId)
        val rawCategory = record.category.trim().lowercase().takeIf { it in SUPPORTED_CATEGORIES }
            ?: parsed?.category
            ?: return false
        val rawTarget = record.targetId.trim().takeIf { it.isNotEmpty() }
            ?: parsed?.targetId
            ?: return false
        val canonical = canonicalEntity(rawCategory, rawTarget) ?: return false
        val cleaned = cleanFields(record.fields)
        if (cleaned.isEmpty()) {
            deleteEntity(canonical.entityId, notifyLocalChange = false)
            return false
        }
        setFields(
            category = rawCategory,
            targetId = rawTarget,
            fields = cleaned,
            updatedAtMs = record.updatedAtMs,
            notifyLocalChange = false,
        )
        // SyncCredentialStorePort contract requires true whenever the record is reflected
        // locally (even when matching fields mean no rewrite was needed).
        return true
    }

    override suspend fun deleteLocalCredential(entityId: String) {
        deleteEntity(entityId, notifyLocalChange = false)
    }

    fun asLlmCredentialStore(): LlmCredentialStorePort = UnifiedLlmCredentialAdapter()

    fun asBatchCredentialRepository(): UnifiedBatchCredentialAdapter = UnifiedBatchCredentialAdapter()

    private inner class UnifiedLlmCredentialAdapter : LlmCredentialStorePort {
        override val credentialChanges: Flow<Long> = this@AndroidKeyStoreCredentialStore.credentialChanges

        override suspend fun loadApiKey(providerId: String): String? {
            val normalizedId = providerId.trim()
            if (normalizedId.isEmpty()) return null
            val fields = getFields(CATEGORY_LLM_PROVIDER, normalizedId) ?: return null
            return extractPrimaryApiKey(fields)
        }

        override suspend fun listConfiguredProviderIds(): Set<String> =
            listCategoryTargetIds(CATEGORY_LLM_PROVIDER)

        override suspend fun saveProviderApiKey(providerId: String, apiKey: String) {
            val normalizedId = providerId.trim()
            require(normalizedId.isNotEmpty()) { "Provider ID must not be empty." }
            if (apiKey.isBlank()) {
                clearProviderApiKey(normalizedId)
                return
            }
            val canonical = canonicalEntity(CATEGORY_LLM_PROVIDER, normalizedId) ?: return
            ensureMigrated()
            val changed = operations.withLock {
                val existing = loadRecordLocked(canonical.entityId)?.fields.orEmpty()
                val merged = cleanFields(
                    existing.toMutableMap().apply {
                        put("apiKey", apiKey)
                    },
                )
                setFieldsLocked(canonical, merged, clockMillis())
            }
            if (changed) {
                changeCounter.value += 1
                onLocalChange()
            }
        }

        override suspend fun clearProviderApiKey(providerId: String) {
            val normalizedId = providerId.trim()
            if (normalizedId.isEmpty()) return
            deleteEntity(buildEntityId(CATEGORY_LLM_PROVIDER, normalizedId), notifyLocalChange = true)
        }

        override suspend fun clearAll() {
            ensureMigrated()
            val deletedAny = operations.withLock {
                val prefs = dataStore.data.first()
                val targets = readConfiguredEntities(prefs)
                    .mapNotNull { entityId ->
                        parseEntityId(entityId)
                            ?.takeIf { it.category == CATEGORY_LLM_PROVIDER }
                            ?.let { it to slotStorageId(it.entityId) }
                    }
                if (targets.isEmpty()) return@withLock false
                dataStore.edit { mutablePrefs ->
                    targets.forEach { (parsed, slotId) ->
                        removeEntitySlot(mutablePrefs, parsed.entityId, slotId)
                    }
                }
                targets.forEach { (_, slotId) ->
                    try {
                        cipherForSlot(slotId).deleteKey()
                    } catch (error: CancellationException) {
                        throw error
                    } catch (_: Exception) {
                        // Best-effort Keystore alias cleanup; slots are already removed.
                    }
                }
                true
            }
            if (deletedAny) {
                changeCounter.value += 1
                onLocalChange()
            }
        }
    }

    inner class UnifiedBatchCredentialAdapter internal constructor() :
        BatchCredentialSettingsPort,
        BatchCredentialResolverPort {
        override val configuration: Flow<BatchCredentialConfiguration> = flow {
            try {
                ensureMigrated()
            } catch (error: CancellationException) {
                throw error
            } catch (_: BatchCredentialPersistenceException) {
                // Keep settings usable; runtime load retries migration.
            } catch (_: CredentialCipherException) {
                // Keep settings usable; runtime load retries migration.
            } catch (_: IOException) {
                // Keep settings usable; runtime load retries migration.
            }
            emitAll(
                dataStore.data.map { prefs ->
                    val selected = normalizeBatchProviderStorageId(prefs[SELECTED_BATCH_PROVIDER_KEY])
                        ?: OnlineAsrProviderIds.VOLCENGINE_DOUBAO
                    val configuredIds = readConfiguredEntities(prefs)
                        .mapNotNull { entityId ->
                            parseEntityId(entityId)
                                ?.takeIf { it.category == CATEGORY_ASR_ONLINE }
                                ?.let { normalizeBatchProviderStorageId(it.targetId) }
                        }
                        .toSet()
                    BatchCredentialConfiguration(
                        selectedProviderId = selected,
                        configuredProviderIds = configuredIds,
                    )
                },
            )
        }
            .distinctUntilChanged()
            .let { upstream ->
                kotlinx.coroutines.flow.flow {
                    try {
                        upstream.collect { emit(it) }
                    } catch (error: CancellationException) {
                        throw error
                    } catch (error: BatchCredentialPersistenceException) {
                        throw error
                    } catch (_: Exception) {
                        throw BatchCredentialPersistenceException(CredentialErrorCode.STORAGE_UNAVAILABLE)
                    }
                }
            }

        override suspend fun selectProvider(providerId: String) {
            val normalizedId = requireValidBatchProviderId(providerId)
            mapBatchPersistenceErrors {
                ensureMigrated()
                operations.withLock {
                    dataStore.edit { prefs ->
                        prefs[SELECTED_BATCH_PROVIDER_KEY] = normalizedId
                    }
                }
            }
        }

        override suspend fun save(providerId: String, credential: OnlineBatchCredential) {
            val normalizedId = requireValidBatchProviderId(providerId)
            val plaintext = credential.apiKey.encodeToByteArray()
            try {
                if (credential.apiKey.isBlank() || plaintext.size > MAX_API_KEY_UTF8_BYTES) {
                    throw BatchCredentialPersistenceException(CredentialErrorCode.INVALID_CREDENTIAL)
                }
            } finally {
                plaintext.fill(0)
            }
            val canonical = CanonicalEntity(
                category = CATEGORY_ASR_ONLINE,
                targetId = normalizedId,
                entityId = buildEntityId(CATEGORY_ASR_ONLINE, normalizedId),
            )
            val changed = mapBatchPersistenceErrors {
                ensureMigrated()
                operations.withLock {
                    val slotId = slotStorageId(canonical.entityId)
                    val prefs = dataStore.data.first()
                    if (CredentialEnvelope.inspect(readEntitySlot(prefs, slotId)) is CredentialEnvelopeState.Unsupported) {
                        throw BatchCredentialPersistenceException(CredentialErrorCode.UNSUPPORTED_FORMAT)
                    }
                    val existing = loadRecordLocked(canonical.entityId, failOnUnsupported = true)?.fields.orEmpty()
                    val merged = cleanFields(
                        existing.toMutableMap().apply {
                            put("apiKey", credential.apiKey)
                        },
                    )
                    setFieldsLocked(canonical, merged, clockMillis())
                }
            }
            if (changed) {
                changeCounter.value += 1
                onLocalChange()
            }
        }

        override suspend fun clear(providerId: String) {
            val normalizedId = requireValidBatchProviderId(providerId)
            mapBatchPersistenceErrors {
                deleteEntity(buildEntityId(CATEGORY_ASR_ONLINE, normalizedId), notifyLocalChange = true)
            }
        }

        override suspend fun loadActive(): ActiveBatchCredential? = mapBatchPersistenceErrors {
            ensureMigrated()
            operations.withLock {
                val prefs = dataStore.data.first()
                val selectedId = normalizeBatchProviderStorageId(prefs[SELECTED_BATCH_PROVIDER_KEY])
                    ?: OnlineAsrProviderIds.VOLCENGINE_DOUBAO
                loadBatchCredentialLocked(selectedId)?.let { cred ->
                    ActiveBatchCredential(providerId = selectedId, credential = cred)
                }
            }
        }

        override suspend fun load(providerId: String): OnlineBatchCredential? {
            val normalizedId = requireValidBatchProviderId(providerId)
            return mapBatchPersistenceErrors {
                ensureMigrated()
                operations.withLock {
                    loadBatchCredentialLocked(normalizedId)
                }
            }
        }

        private suspend fun loadBatchCredentialLocked(normalizedId: String): OnlineBatchCredential? {
            val entityId = buildEntityId(CATEGORY_ASR_ONLINE, normalizedId)
            val fields = loadRecordLocked(entityId, failOnUnsupported = true)?.fields ?: return null
            val apiKey = extractPrimaryApiKey(fields) ?: return null
            val bytes = apiKey.encodeToByteArray()
            val tooLarge = bytes.size > MAX_API_KEY_UTF8_BYTES
            bytes.fill(0)
            if (tooLarge) {
                val slotId = slotStorageId(entityId)
                dataStore.edit { removeEntitySlot(it, entityId, slotId) }
                cipherForSlot(slotId).deleteKey()
                changeCounter.value += 1
                return null
            }
            return OnlineBatchCredential(apiKey)
        }

        private suspend fun <T> mapBatchPersistenceErrors(block: suspend () -> T): T =
            try {
                block()
            } catch (error: CancellationException) {
                throw error
            } catch (error: BatchCredentialPersistenceException) {
                throw error
            } catch (_: CredentialCipherException) {
                throw BatchCredentialPersistenceException(CredentialErrorCode.STORAGE_UNAVAILABLE)
            } catch (_: IOException) {
                throw BatchCredentialPersistenceException(CredentialErrorCode.STORAGE_UNAVAILABLE)
            } catch (_: Exception) {
                throw BatchCredentialPersistenceException(CredentialErrorCode.STORAGE_UNAVAILABLE)
            }

        private fun requireValidBatchProviderId(providerId: String): String {
            val normalized = normalizeBatchProviderStorageId(providerId)
            if (normalized == null || !normalized.matches(SAFE_BATCH_PROVIDER_ID)) {
                throw BatchCredentialPersistenceException(CredentialErrorCode.INVALID_CREDENTIAL)
            }
            return normalized
        }
    }

    private suspend fun ensureMigrated() {
        if (legacyMigrationCompleted) return
        operations.withLock {
            if (legacyMigrationCompleted) return@withLock
            val prefs = dataStore.data.first()
            if ((prefs[LEGACY_MIGRATION_VERSION_KEY] ?: 0) >= 1) {
                legacyMigrationCompleted = true
                return@withLock
            }

            val existingEntities = readConfiguredEntities(prefs)
            val stagedEntries = linkedMapOf<String, AppCredentialRecord>()

            val llmLegacy = legacyLlmFactory()
            try {
                if (llmLegacy != null) {
                    val now = clockMillis()
                    for (providerId in llmLegacy.listConfiguredProviderIds()) {
                        val trimmed = providerId.trim()
                        if (trimmed.isEmpty()) continue
                        val entityId = buildEntityId(CATEGORY_LLM_PROVIDER, trimmed)
                        if (entityId in existingEntities) continue
                        val apiKey = llmLegacy.loadApiKey(trimmed)?.takeIf { it.isNotBlank() } ?: continue
                        stagedEntries[entityId] = AppCredentialRecord(
                            entityId = entityId,
                            category = CATEGORY_LLM_PROVIDER,
                            targetId = trimmed,
                            fields = mapOf("apiKey" to apiKey),
                            updatedAtMs = now,
                        )
                    }
                }

                var migratedSelectedBatchProvider: String? = null
                val migratedBatchProviderIds = mutableListOf<String>()
                LegacyBatchDataStoreLock.mutex.withLock {
                    val batchLegacy = legacyBatchFactory()
                    try {
                        if (batchLegacy != null) {
                            val now = clockMillis()
                            val batchConfig = batchLegacy.settings.configuration.first()
                            migratedSelectedBatchProvider = normalizeBatchProviderStorageId(batchConfig.selectedProviderId)
                            for (providerId in batchConfig.configuredProviderIds) {
                                migratedBatchProviderIds += providerId
                                val canonicalId = OnlineAsrProviderIds.normalizeLegacyId(providerId) ?: continue
                                val entityId = buildEntityId(CATEGORY_ASR_ONLINE, canonicalId)
                                if (entityId in existingEntities) continue
                                val apiKey = batchLegacy.resolver.load(providerId)?.apiKey?.takeIf { it.isNotBlank() }
                                    ?: continue
                                stagedEntries[entityId] = AppCredentialRecord(
                                    entityId = entityId,
                                    category = CATEGORY_ASR_ONLINE,
                                    targetId = canonicalId,
                                    fields = mapOf("apiKey" to apiKey),
                                    updatedAtMs = now,
                                )
                            }
                        }
                    } finally {
                        batchLegacy?.close?.invoke()
                    }
                }

                val encryptedEntries = stagedEntries.values.map { record ->
                    val slotId = slotStorageId(record.entityId)
                    val plaintext = encodePayloadJson(
                        category = record.category,
                        targetId = record.targetId,
                        fields = record.fields,
                        updatedAtMs = record.updatedAtMs,
                    ).encodeToByteArray()
                    val encrypted = try {
                        encryptPayload(cipherForSlot(slotId), plaintext)
                    } finally {
                        plaintext.fill(0)
                    }
                    Triple(record.entityId, slotId, encrypted)
                }

                dataStore.edit { mutablePrefs ->
                    encryptedEntries.forEach { (entityId, slotId, record) ->
                        writeEntitySlot(mutablePrefs, entityId, slotId, record)
                    }
                    if (mutablePrefs[SELECTED_BATCH_PROVIDER_KEY] == null && migratedSelectedBatchProvider != null) {
                        mutablePrefs[SELECTED_BATCH_PROVIDER_KEY] = migratedSelectedBatchProvider
                    }
                    mutablePrefs[LEGACY_MIGRATION_VERSION_KEY] = 1
                }

                if (encryptedEntries.isNotEmpty()) {
                    changeCounter.value += 1
                }
                legacyMigrationCompleted = true

                // Clean up migrated legacy secret files only after the unified store and version flag commit.
                if (llmLegacy != null) {
                    try {
                        llmLegacy.clearAll()
                    } catch (error: CancellationException) {
                        throw error
                    } catch (_: Exception) {
                        // Best-effort legacy cleanup; unified entries remain authoritative.
                    }
                }
                if (migratedBatchProviderIds.isNotEmpty()) {
                    LegacyBatchDataStoreLock.mutex.withLock {
                        val cleanupBatch = try {
                            legacyBatchFactory()
                        } catch (error: CancellationException) {
                            throw error
                        } catch (_: Exception) {
                            null
                        }
                        try {
                            if (cleanupBatch != null) {
                                for (providerId in migratedBatchProviderIds) {
                                    try {
                                        cleanupBatch.settings.clear(providerId)
                                    } catch (error: CancellationException) {
                                        throw error
                                    } catch (_: Exception) {
                                        // Best-effort legacy cleanup per provider.
                                    }
                                }
                            }
                        } finally {
                            cleanupBatch?.close?.invoke()
                        }
                    }
                }
            } finally {
                (llmLegacy as? AndroidLlmCredentialStore)?.closeAndAwait()
            }
        }
    }

    private sealed interface LenientRecordOutcome {
        data class Found(val record: AppCredentialRecord) : LenientRecordOutcome
        data object Empty : LenientRecordOutcome
        data class Failed(val entityId: String) : LenientRecordOutcome
    }

    private suspend fun loadRecordLenientLocked(entityId: String): LenientRecordOutcome {
        val parsedId = parseEntityId(entityId) ?: return LenientRecordOutcome.Empty
        val prefs = dataStore.data.first()
        val slotId = slotStorageId(parsedId.entityId)
        val slotRecord = readEntitySlot(prefs, slotId)
        val state = CredentialEnvelope.inspect(slotRecord)
        val envelope = when (state) {
            is CredentialEnvelopeState.Supported -> state.envelope
            CredentialEnvelopeState.Empty -> return LenientRecordOutcome.Empty
            CredentialEnvelopeState.Malformed,
            is CredentialEnvelopeState.Unsupported,
            -> return LenientRecordOutcome.Failed(parsedId.entityId)
        }

        val plaintext = try {
            cipherForSlot(slotId).decrypt(envelope)
        } catch (error: CancellationException) {
            throw error
        } catch (_: CredentialCipherException) {
            return LenientRecordOutcome.Failed(parsedId.entityId)
        }

        val jsonText = try {
            Charsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .decode(ByteBuffer.wrap(plaintext))
                .toString()
        } catch (_: CharacterCodingException) {
            return LenientRecordOutcome.Failed(parsedId.entityId)
        } finally {
            plaintext.fill(0)
        }

        val decoded = decodePayloadJson(parsedId, jsonText)
            ?: return LenientRecordOutcome.Failed(parsedId.entityId)
        return LenientRecordOutcome.Found(decoded)
    }

    private suspend fun loadRecordLocked(
        entityId: String,
        failOnUnsupported: Boolean = false,
    ): AppCredentialRecord? {
        val prefs = dataStore.data.first()
        val slotId = slotStorageId(entityId)
        val slotRecord = readEntitySlot(prefs, slotId)
        val parsedId = parseEntityId(entityId) ?: return null
        val state = CredentialEnvelope.inspect(slotRecord)
        val envelope = when (state) {
            is CredentialEnvelopeState.Supported -> state.envelope
            CredentialEnvelopeState.Empty -> return null
            CredentialEnvelopeState.Malformed -> {
                dataStore.edit { removeEntitySlot(it, parsedId.entityId, slotId) }
                cipherForSlot(slotId).deleteKey()
                changeCounter.value += 1
                return null
            }
            is CredentialEnvelopeState.Unsupported -> {
                if (failOnUnsupported) {
                    throw BatchCredentialPersistenceException(CredentialErrorCode.UNSUPPORTED_FORMAT)
                }
                return null
            }
        }

        val plaintext = try {
            cipherForSlot(slotId).decrypt(envelope)
        } catch (error: CredentialCipherException) {
            if (error.kind == CredentialCipherFailureKind.PERMANENT) {
                dataStore.edit { removeEntitySlot(it, parsedId.entityId, slotId) }
                cipherForSlot(slotId).deleteKey()
                changeCounter.value += 1
                return null
            }
            throw error
        }

        val jsonText = try {
            Charsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .decode(ByteBuffer.wrap(plaintext))
                .toString()
        } catch (_: CharacterCodingException) {
            dataStore.edit { removeEntitySlot(it, parsedId.entityId, slotId) }
            cipherForSlot(slotId).deleteKey()
            changeCounter.value += 1
            return null
        } finally {
            plaintext.fill(0)
        }

        val decoded = decodePayloadJson(parsedId, jsonText)
        if (decoded == null) {
            dataStore.edit { removeEntitySlot(it, parsedId.entityId, slotId) }
            cipherForSlot(slotId).deleteKey()
            changeCounter.value += 1
            return null
        }
        return decoded
    }

    private fun encryptPayload(cipher: CredentialCipher, plaintext: ByteArray): CredentialRecord {
        val copy = plaintext.copyOf()
        return try {
            try {
                cipher.encrypt(copy)
            } catch (error: CredentialCipherException) {
                if (error.kind != CredentialCipherFailureKind.PERMANENT) throw error
                cipher.deleteKey()
                val retryCopy = plaintext.copyOf()
                try {
                    cipher.encrypt(retryCopy)
                } finally {
                    retryCopy.fill(0)
                }
            }.toRecord()
        } finally {
            copy.fill(0)
        }
    }

    private fun encodePayloadJson(
        category: String,
        targetId: String,
        fields: Map<String, String>,
        updatedAtMs: Long,
    ): String = buildJsonObject {
        put("category", category)
        put("targetId", targetId)
        put(
            "fields",
            buildJsonObject {
                fields.toSortedMap().forEach { (key, value) ->
                    put(key, value)
                }
            },
        )
        put("updatedAtMs", updatedAtMs)
    }.toString()

    private fun decodePayloadJson(
        parsedId: CanonicalEntity,
        rawJson: String,
    ): AppCredentialRecord? = runCatching {
        val obj = Json.parseToJsonElement(rawJson).jsonObject
        val category = obj["category"]?.jsonPrimitive?.contentOrNull?.trim()?.lowercase()
            ?.takeIf { it in SUPPORTED_CATEGORIES } ?: parsedId.category
        val targetId = obj["targetId"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotEmpty() }
            ?: parsedId.targetId
        val fieldsObj = (obj["fields"] as? JsonObject) ?: return null
        val fields = linkedMapOf<String, String>()
        fieldsObj.forEach { (k, v) ->
            val key = k.trim()
            val value = v.jsonPrimitive.contentOrNull
            if (key.isNotEmpty() && !value.isNullOrBlank()) {
                fields[key] = value
            }
        }
        if (fields.isEmpty()) return null
        val updatedAtMs = obj["updatedAtMs"]?.jsonPrimitive?.longOrNull ?: 0L
        AppCredentialRecord(
            entityId = buildEntityId(category, targetId),
            category = category,
            targetId = targetId,
            fields = fields,
            updatedAtMs = updatedAtMs,
        )
    }.getOrNull()

    private fun writeEntitySlot(
        prefs: MutablePreferences,
        entityId: String,
        slotId: String,
        record: CredentialRecord,
    ) {
        prefs[slotFormatKey(slotId)] = record.formatVersion?.toString().orEmpty()
        prefs[slotIvKey(slotId)] = record.ivBase64.orEmpty()
        prefs[slotCiphertextKey(slotId)] = record.ciphertextBase64.orEmpty()
        writeConfiguredEntities(prefs, readConfiguredEntities(prefs) + entityId)
    }

    private fun removeEntitySlot(
        prefs: MutablePreferences,
        entityId: String,
        slotId: String,
    ) {
        prefs.remove(slotFormatKey(slotId))
        prefs.remove(slotIvKey(slotId))
        prefs.remove(slotCiphertextKey(slotId))
        writeConfiguredEntities(prefs, readConfiguredEntities(prefs) - entityId)
    }

    private fun readEntitySlot(prefs: Preferences, slotId: String): CredentialRecord =
        CredentialRecord(
            formatVersion = prefs[slotFormatKey(slotId)]?.toIntOrNull(),
            ivBase64 = prefs[slotIvKey(slotId)],
            ciphertextBase64 = prefs[slotCiphertextKey(slotId)],
        )

    private fun readConfiguredEntities(prefs: Preferences): Set<String> {
        val raw = prefs[CONFIGURED_ENTITIES_KEY].orEmpty()
        if (raw.isBlank()) return emptySet()
        return runCatching {
            Json.parseToJsonElement(raw).jsonArray
                .mapNotNull { it.jsonPrimitive.contentOrNull?.trim()?.takeIf(String::isNotEmpty) }
                .toSet()
        }.getOrDefault(emptySet())
    }

    private fun writeConfiguredEntities(prefs: MutablePreferences, ids: Set<String>) {
        if (ids.isEmpty()) {
            prefs.remove(CONFIGURED_ENTITIES_KEY)
            return
        }
        prefs[CONFIGURED_ENTITIES_KEY] = buildJsonArray {
            ids.sorted().forEach { add(JsonPrimitive(it)) }
        }.toString()
    }

    private fun cleanFields(fields: Map<String, String>): Map<String, String> = buildMap {
        fields.forEach { (rawKey, rawValue) ->
            val key = rawKey.trim()
            if (key.isNotEmpty() && rawValue.isNotBlank()) {
                put(key, rawValue)
            }
        }
    }

    private fun extractPrimaryApiKey(fields: Map<String, String>): String? =
        (fields["apiKey"]
            ?: fields["api_key"]
            ?: fields["accessKey"]
            ?: fields["access_key"]
            ?: fields["accessToken"]
            ?: fields["token"])
            ?.trim()
            ?.takeIf { it.isNotEmpty() }

    private data class CanonicalEntity(
        val category: String,
        val targetId: String,
        val entityId: String,
    )

    private fun normalizeCategory(raw: String): String? =
        raw.trim().lowercase().takeIf { it in SUPPORTED_CATEGORIES }

    private fun canonicalEntity(category: String, targetId: String): CanonicalEntity? {
        val normalizedCategory = normalizeCategory(category) ?: return null
        val trimmedTarget = targetId.trim().takeIf { it.isNotEmpty() } ?: return null
        val normalizedTarget = if (normalizedCategory == CATEGORY_ASR_ONLINE) {
            OnlineAsrProviderIds.normalizeLegacyId(trimmedTarget) ?: trimmedTarget
        } else {
            trimmedTarget
        }
        return CanonicalEntity(
            category = normalizedCategory,
            targetId = normalizedTarget,
            entityId = buildEntityId(normalizedCategory, normalizedTarget),
        )
    }

    private fun parseEntityId(entityId: String): CanonicalEntity? {
        val idx = entityId.indexOf("::")
        if (idx <= 0) return null
        val category = entityId.substring(0, idx)
        val targetId = entityId.substring(idx + 2)
        return canonicalEntity(category, targetId)
    }

    companion object {
        const val CATEGORY_LLM_PROVIDER = "llm_provider"
        const val CATEGORY_LLM_MODEL = "llm_model"
        const val CATEGORY_ASR_ONLINE = "asr_online"
        const val CATEGORY_ASR_BATCH = "asr_batch"
        const val CATEGORY_ASR_STREAMING = "asr_streaming"
        const val CATEGORY_MEDIA_SERVER = "media_server"
        const val CATEGORY_HTTP_API_SERVER = "http_api_server"

        val SUPPORTED_CATEGORIES = setOf(
            CATEGORY_LLM_PROVIDER,
            CATEGORY_LLM_MODEL,
            CATEGORY_ASR_ONLINE,
            CATEGORY_ASR_BATCH,
            CATEGORY_ASR_STREAMING,
            CATEGORY_MEDIA_SERVER,
            CATEGORY_HTTP_API_SERVER,
        )

        private const val DATASTORE_FILE_NAME = "unified_credentials.preferences_pb"
        private const val LEGACY_LLM_FILE_NAME = "llm_configuration.preferences_pb"
        private const val MAX_API_KEY_UTF8_BYTES = 16_384
        private val SAFE_BATCH_PROVIDER_ID = Regex("[a-z0-9]+(?:-[a-z0-9]+)*")

        private val CONFIGURED_ENTITIES_KEY = stringPreferencesKey("configured_entities")
        private val SELECTED_BATCH_PROVIDER_KEY = stringPreferencesKey("selected_batch_provider")
        private val LEGACY_MIGRATION_VERSION_KEY = intPreferencesKey("legacy_migration_version")

        private fun slotFormatKey(slotId: String) =
            stringPreferencesKey("cred_${slotId}_format")

        private fun slotIvKey(slotId: String) =
            stringPreferencesKey("cred_${slotId}_iv")

        private fun slotCiphertextKey(slotId: String) =
            stringPreferencesKey("cred_${slotId}_ciphertext")

        internal fun buildEntityId(category: String, targetId: String): String = "$category::$targetId"

        internal fun slotStorageId(entityId: String): String {
            val digest = MessageDigest.getInstance("SHA-256")
                .digest(entityId.trim().encodeToByteArray())
            return digest.take(16).joinToString("") { "%02x".format(it) }
        }

        fun create(
            context: Context,
            onLocalChange: () -> Unit = {},
        ): AndroidKeyStoreCredentialStore {
            val appContext = context.applicationContext
            val store = PreferenceDataStoreFactory.create(
                corruptionHandler = ReplaceFileCorruptionHandler { emptyPreferences() },
                scope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
                produceFile = { appContext.noBackupFilesDir.resolve(DATASTORE_FILE_NAME) },
            )
            return AndroidKeyStoreCredentialStore(
                dataStore = store,
                cipherForSlot = { slotId ->
                    AndroidKeyStoreCredentialCipher(AndroidKeyStoreCredentialPolicy.unified(slotId))
                },
                onLocalChange = onLocalChange,
                legacyLlmFactory = {
                    val file = appContext.noBackupFilesDir.resolve(LEGACY_LLM_FILE_NAME)
                    if (!file.exists()) {
                        null
                    } else {
                        AndroidLlmCredentialStore.create(appContext)
                    }
                },
                legacyBatchFactory = {
                    val hasBatch = BatchCredentialDataStore.defaultFile(appContext).exists()
                    val hasStreaming = CredentialDataStore.defaultFile(appContext).exists()
                    if (!hasBatch && !hasStreaming) {
                        null
                    } else {
                        val repo = AndroidBatchCredentialRepository.create(appContext)
                        LegacyBatchMigrationSource(
                            settings = repo,
                            resolver = repo,
                            close = repo::closeAndAwait,
                        )
                    }
                },
            )
        }
    }
}
