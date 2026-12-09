package com.sona.android.adapters.android.llm

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.MutablePreferences
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.emptyPreferences
import androidx.datastore.preferences.core.stringPreferencesKey
import com.sona.android.adapters.android.credential.AndroidKeyStoreCredentialCipher
import com.sona.android.adapters.android.credential.AndroidKeyStoreCredentialPolicy
import com.sona.android.adapters.android.credential.CredentialCipher
import com.sona.android.adapters.android.credential.CredentialCipherException
import com.sona.android.adapters.android.credential.CredentialCipherFailureKind
import com.sona.android.adapters.android.credential.CredentialEnvelope
import com.sona.android.adapters.android.credential.CredentialEnvelopeState
import com.sona.android.adapters.android.credential.CredentialRecord
import com.sona.android.application.llm.LlmCredentialStorePort
import java.nio.ByteBuffer
import java.nio.charset.CodingErrorAction
import java.security.MessageDigest
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonPrimitive

/**
 * Hardware-backed Android Keystore credential store for multi-provider LLM secrets (`llm_provider::<id>`).
 * Single-slot DataStore LLM config has been discarded; non-secret settings live in UniFFI SQLite AppConfig.
 */
class AndroidLlmCredentialStore internal constructor(
    private val dataStore: DataStore<Preferences>,
    private val cipherForProvider: (String) -> CredentialCipher,
    private val lifecycleJob: Job? = null,
) : LlmCredentialStorePort {
    internal suspend fun closeAndAwait() {
        lifecycleJob?.cancelAndJoin()
    }
    private val operations = Mutex()
    private val credentialChangeCounter = MutableStateFlow(0L)

    override val credentialChanges: Flow<Long> = credentialChangeCounter

    override suspend fun loadApiKey(providerId: String): String? = operations.withLock {
        val normalizedId = providerId.trim()
        if (normalizedId.isEmpty()) return@withLock null
        val preferences = dataStore.data.first()
        decryptSlot(
            record = readProviderKeySlot(preferences, normalizedId),
            cipher = cipherForProvider(normalizedId),
            onPermanentFailure = {
                dataStore.edit { prefs -> removeProviderKeySlot(prefs, normalizedId) }
                cipherForProvider(normalizedId).deleteKey()
                credentialChangeCounter.value += 1
            },
        )
    }

    override suspend fun listConfiguredProviderIds(): Set<String> = operations.withLock {
        val preferences = dataStore.data.first()
        readConfiguredProviders(preferences)
    }

    override suspend fun saveProviderApiKey(providerId: String, apiKey: String) {
        val normalizedId = providerId.trim()
        require(normalizedId.isNotEmpty()) { "Provider ID must not be empty." }
        if (apiKey.isBlank()) {
            clearProviderApiKey(normalizedId)
            return
        }
        operations.withLock {
            val envelope = encryptApiKey(cipherForProvider(normalizedId), apiKey)
            dataStore.edit { preferences ->
                writeProviderKeySlot(preferences, normalizedId, envelope)
            }
            credentialChangeCounter.value += 1
        }
    }

    override suspend fun clearProviderApiKey(providerId: String) {
        val normalizedId = providerId.trim()
        if (normalizedId.isEmpty()) return
        operations.withLock {
            dataStore.edit { preferences ->
                removeProviderKeySlot(preferences, normalizedId)
            }
            cipherForProvider(normalizedId).deleteKey()
            credentialChangeCounter.value += 1
        }
    }

    override suspend fun clearAll() {
        operations.withLock {
            val preferences = dataStore.data.first()
            val providerIds = readConfiguredProviders(preferences)
            dataStore.edit { prefs ->
                providerIds.forEach { removeProviderKeySlot(prefs, it) }
                prefs.clear()
            }
            providerIds.forEach { cipherForProvider(it).deleteKey() }
            credentialChangeCounter.value += 1
        }
    }

    private suspend fun decryptSlot(
        record: CredentialRecord,
        cipher: CredentialCipher,
        onPermanentFailure: suspend () -> Unit,
    ): String? {
        val state = CredentialEnvelope.inspect(record)
        val envelope = when (state) {
            is CredentialEnvelopeState.Supported -> state.envelope
            CredentialEnvelopeState.Empty -> return null
            CredentialEnvelopeState.Malformed -> {
                onPermanentFailure()
                return null
            }
            is CredentialEnvelopeState.Unsupported -> return null
        }
        val plaintext = try {
            cipher.decrypt(envelope)
        } catch (error: CredentialCipherException) {
            if (error.kind == CredentialCipherFailureKind.PERMANENT) {
                onPermanentFailure()
                return null
            }
            throw error
        }
        return try {
            val decoder = Charsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
            decoder.decode(ByteBuffer.wrap(plaintext)).toString()
        } catch (_: CharacterCodingException) {
            onPermanentFailure()
            null
        } finally {
            plaintext.fill(0)
        }
    }

    private fun encryptApiKey(cipher: CredentialCipher, apiKey: String): CredentialRecord {
        val bytes = apiKey.encodeToByteArray()
        return try {
            try {
                cipher.encrypt(bytes)
            } catch (error: CredentialCipherException) {
                if (error.kind != CredentialCipherFailureKind.PERMANENT) throw error
                cipher.deleteKey()
                val retryBytes = apiKey.encodeToByteArray()
                try {
                    cipher.encrypt(retryBytes)
                } finally {
                    retryBytes.fill(0)
                }
            }.toRecord()
        } finally {
            bytes.fill(0)
        }
    }

    private fun writeProviderKeySlot(
        preferences: MutablePreferences,
        providerId: String,
        record: CredentialRecord,
    ) {
        val suffix = slotStorageId(providerId)
        preferences[keyFormatPref(suffix)] = record.formatVersion?.toString().orEmpty()
        preferences[keyIvPref(suffix)] = record.ivBase64.orEmpty()
        preferences[keyCiphertextPref(suffix)] = record.ciphertextBase64.orEmpty()
        val updatedIds = readConfiguredProviders(preferences) + providerId
        writeConfiguredProviders(preferences, updatedIds)
    }

    private fun removeProviderKeySlot(preferences: MutablePreferences, providerId: String) {
        val suffix = slotStorageId(providerId)
        preferences.remove(keyFormatPref(suffix))
        preferences.remove(keyIvPref(suffix))
        preferences.remove(keyCiphertextPref(suffix))
        val updatedIds = readConfiguredProviders(preferences) - providerId
        writeConfiguredProviders(preferences, updatedIds)
    }

    private fun readProviderKeySlot(preferences: Preferences, providerId: String): CredentialRecord {
        val suffix = slotStorageId(providerId)
        return CredentialRecord(
            formatVersion = preferences[keyFormatPref(suffix)]?.toIntOrNull(),
            ivBase64 = preferences[keyIvPref(suffix)],
            ciphertextBase64 = preferences[keyCiphertextPref(suffix)],
        )
    }

    private fun readConfiguredProviders(preferences: Preferences): Set<String> {
        val raw = preferences[CONFIGURED_PROVIDERS].orEmpty()
        if (raw.isBlank()) return emptySet()
        return runCatching {
            Json.parseToJsonElement(raw).jsonArray
                .mapNotNull { it.jsonPrimitive.contentOrNull?.trim()?.takeIf(String::isNotEmpty) }
                .toSet()
        }.getOrDefault(emptySet())
    }

    private fun writeConfiguredProviders(preferences: MutablePreferences, ids: Set<String>) {
        if (ids.isEmpty()) {
            preferences.remove(CONFIGURED_PROVIDERS)
            return
        }
        val array = buildJsonArray {
            ids.sorted().forEach { add(JsonPrimitive(it)) }
        }
        preferences[CONFIGURED_PROVIDERS] = array.toString()
    }

    companion object {
        private val CONFIGURED_PROVIDERS = stringPreferencesKey("llm_configured_providers")

        private fun keyFormatPref(suffix: String) = stringPreferencesKey("llm_provider_${suffix}_key_format")
        private fun keyIvPref(suffix: String) = stringPreferencesKey("llm_provider_${suffix}_key_iv")
        private fun keyCiphertextPref(suffix: String) = stringPreferencesKey("llm_provider_${suffix}_key_ciphertext")

        internal fun slotStorageId(providerId: String): String {
            val digest = MessageDigest.getInstance("SHA-256")
                .digest(providerId.trim().encodeToByteArray())
            return digest.take(16).joinToString("") { "%02x".format(it) }
        }

        fun create(context: Context): AndroidLlmCredentialStore {
            val appContext = context.applicationContext
            val job = SupervisorJob()
            val store = PreferenceDataStoreFactory.create(
                corruptionHandler = androidx.datastore.core.handlers.ReplaceFileCorruptionHandler { emptyPreferences() },
                scope = CoroutineScope(job + Dispatchers.IO),
                produceFile = { appContext.noBackupFilesDir.resolve("llm_configuration.preferences_pb") },
            )
            return AndroidLlmCredentialStore(
                dataStore = store,
                cipherForProvider = { providerId ->
                    AndroidKeyStoreCredentialCipher(
                        AndroidKeyStoreCredentialPolicy.llmProvider(slotStorageId(providerId)),
                    )
                },
                lifecycleJob = job,
            )
        }
    }
}
