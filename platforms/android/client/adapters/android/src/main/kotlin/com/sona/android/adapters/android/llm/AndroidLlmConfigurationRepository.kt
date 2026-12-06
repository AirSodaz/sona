package com.sona.android.adapters.android.llm

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.MutablePreferences
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.emptyPreferences
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStoreFile
import com.sona.android.adapters.android.credential.AndroidKeyStoreCredentialCipher
import com.sona.android.adapters.android.credential.AndroidKeyStoreCredentialPolicy
import com.sona.android.adapters.android.credential.CredentialCipher
import com.sona.android.adapters.android.credential.CredentialCipherException
import com.sona.android.adapters.android.credential.CredentialCipherFailureKind
import com.sona.android.adapters.android.credential.CredentialEnvelope
import com.sona.android.adapters.android.credential.CredentialEnvelopeState
import com.sona.android.adapters.android.credential.CredentialRecord
import com.sona.android.application.llm.LlmConfig
import com.sona.android.application.llm.LlmConfigurationPort
import com.sona.android.application.llm.LlmProvider
import java.nio.ByteBuffer
import java.nio.charset.CodingErrorAction
import java.security.MessageDigest
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonPrimitive

class AndroidLlmConfigurationRepository internal constructor(
    private val dataStore: DataStore<Preferences>,
    private val legacyCipher: CredentialCipher,
    private val cipherForProvider: (String) -> CredentialCipher,
    private val providerLoader: () -> List<LlmProvider>,
) : LlmConfigurationPort {
    private val operations = Mutex()
    private val credentialChangeCounter = MutableStateFlow(0L)
    override val providers: Flow<List<LlmProvider>> = kotlinx.coroutines.flow.flow { emit(providerLoader()) }
    override val credentialChanges: Flow<Long> = credentialChangeCounter
    override val configuration: Flow<LlmConfig> = dataStore.data.map { preferences ->
        LlmConfig(
            providerId = preferences[PROVIDER] ?: DEFAULT_PROVIDER,
            strategy = preferences[STRATEGY] ?: DEFAULT_STRATEGY,
            baseUrl = preferences[BASE_URL] ?: "https://api.openai.com",
            model = preferences[MODEL] ?: "gpt-4o-mini",
            apiPath = preferences[API_PATH],
            apiVersion = preferences[API_VERSION],
            configured = preferences[CONFIGURED] == "true",
        )
    }.distinctUntilChanged()

    override suspend fun save(config: LlmConfig, apiKey: String) {
        val normalizedConfig = config.copy(
            providerId = config.providerId.trim(),
            baseUrl = config.baseUrl.trim(),
            model = config.model.trim(),
        )
        require(normalizedConfig.validate(apiKey))
        operations.withLock {
            if (apiKey.isNotBlank()) {
                val envelope = encryptApiKey(cipherForProvider(normalizedConfig.providerId), apiKey)
                dataStore.edit { preferences ->
                    writeCommonFields(preferences, normalizedConfig)
                    writeProviderKeySlot(preferences, normalizedConfig.providerId, envelope)
                    if (preferences[PROVIDER] == normalizedConfig.providerId) {
                        clearLegacyKeySlot(preferences)
                    }
                }
                legacyCipher.deleteKey()
            } else {
                dataStore.edit { preferences ->
                    writeCommonFields(preferences, normalizedConfig)
                    removeProviderKeySlot(preferences, normalizedConfig.providerId)
                    clearLegacyKeySlot(preferences)
                }
                cipherForProvider(normalizedConfig.providerId).deleteKey()
                legacyCipher.deleteKey()
            }
            credentialChangeCounter.value += 1
        }
    }

    override suspend fun loadApiKey(): String? = operations.withLock {
        val preferences = dataStore.data.first()
        val activeProviderId = preferences[PROVIDER] ?: DEFAULT_PROVIDER
        loadProviderKeyLocked(preferences, activeProviderId)
    }

    override suspend fun loadApiKey(providerId: String): String? = operations.withLock {
        val normalizedId = providerId.trim()
        if (normalizedId.isEmpty()) return@withLock null
        val preferences = dataStore.data.first()
        loadProviderKeyLocked(preferences, normalizedId)
    }

    override suspend fun listConfiguredProviderIds(): Set<String> = operations.withLock {
        val preferences = dataStore.data.first()
        migrateLegacySlotIfPresentLocked(preferences)
        val updated = dataStore.data.first()
        readConfiguredProviders(updated)
    }

    override suspend fun saveProviderApiKey(providerId: String, apiKey: String) {
        val normalizedId = providerId.trim()
        require(normalizedId.isNotEmpty()) { "LLM provider ID is required." }
        if (apiKey.isBlank()) {
            clearProviderApiKey(normalizedId)
            return
        }
        operations.withLock {
            val envelope = encryptApiKey(cipherForProvider(normalizedId), apiKey)
            dataStore.edit { preferences ->
                writeProviderKeySlot(preferences, normalizedId, envelope)
                if (preferences[PROVIDER] == normalizedId) {
                    clearLegacyKeySlot(preferences)
                }
            }
            if ((dataStore.data.first()[PROVIDER] ?: DEFAULT_PROVIDER) == normalizedId) {
                legacyCipher.deleteKey()
            }
            credentialChangeCounter.value += 1
        }
    }

    override suspend fun clearProviderApiKey(providerId: String) {
        val normalizedId = providerId.trim()
        if (normalizedId.isEmpty()) return
        operations.withLock {
            val activeProviderId = dataStore.data.first()[PROVIDER] ?: DEFAULT_PROVIDER
            dataStore.edit { preferences ->
                removeProviderKeySlot(preferences, normalizedId)
                if (activeProviderId == normalizedId) {
                    clearLegacyKeySlot(preferences)
                    preferences.remove(CONFIGURED)
                }
            }
            cipherForProvider(normalizedId).deleteKey()
            if (activeProviderId == normalizedId) {
                legacyCipher.deleteKey()
            }
            credentialChangeCounter.value += 1
        }
    }

    override suspend fun clear() {
        operations.withLock {
            val preferences = dataStore.data.first()
            val activeProviderId = preferences[PROVIDER] ?: DEFAULT_PROVIDER
            val providerIds = readConfiguredProviders(preferences) + activeProviderId
            dataStore.edit { prefs ->
                prefs.remove(PROVIDER)
                prefs.remove(STRATEGY)
                prefs.remove(BASE_URL)
                prefs.remove(MODEL)
                prefs.remove(API_PATH)
                prefs.remove(API_VERSION)
                prefs.remove(CONFIGURED)
                clearLegacyKeySlot(prefs)
                providerIds.forEach { removeProviderKeySlot(prefs, it) }
            }
            providerIds.forEach { cipherForProvider(it).deleteKey() }
            legacyCipher.deleteKey()
            credentialChangeCounter.value += 1
        }
    }

    private suspend fun loadProviderKeyLocked(
        preferences: Preferences,
        providerId: String,
    ): String? {
        val slotKey = decryptSlot(
            record = readProviderKeySlot(preferences, providerId),
            cipher = cipherForProvider(providerId),
            onPermanentFailure = {
                dataStore.edit { prefs -> removeProviderKeySlot(prefs, providerId) }
                cipherForProvider(providerId).deleteKey()
                credentialChangeCounter.value += 1
            },
        )
        if (slotKey != null) return slotKey

        val activeProviderId = preferences[PROVIDER] ?: DEFAULT_PROVIDER
        if (providerId != activeProviderId) return null

        val legacyKey = decryptSlot(
            record = readLegacyKeySlot(preferences),
            cipher = legacyCipher,
            onPermanentFailure = { cleanupLegacyKeySlot() },
        ) ?: return null

        // Transparently migrate legacy single-slot key to per-provider storage.
        val envelope = encryptApiKey(cipherForProvider(providerId), legacyKey)
        dataStore.edit { prefs ->
            writeProviderKeySlot(prefs, providerId, envelope)
            clearLegacyKeySlot(prefs)
        }
        legacyCipher.deleteKey()
        return legacyKey
    }

    private suspend fun migrateLegacySlotIfPresentLocked(preferences: Preferences) {
        val activeProviderId = preferences[PROVIDER]?.trim().orEmpty()
        if (activeProviderId.isEmpty()) return
        if (readProviderKeySlot(preferences, activeProviderId).ciphertextBase64 != null) return
        val legacyRecord = readLegacyKeySlot(preferences)
        if (legacyRecord.ciphertextBase64 == null) return
        val legacyKey = decryptSlot(
            record = legacyRecord,
            cipher = legacyCipher,
            onPermanentFailure = { cleanupLegacyKeySlot() },
        ) ?: return
        val envelope = encryptApiKey(cipherForProvider(activeProviderId), legacyKey)
        dataStore.edit { prefs ->
            writeProviderKeySlot(prefs, activeProviderId, envelope)
            clearLegacyKeySlot(prefs)
        }
        legacyCipher.deleteKey()
    }

    private suspend fun decryptSlot(
        record: CredentialRecord,
        cipher: CredentialCipher,
        onPermanentFailure: suspend () -> Unit,
    ): String? {
        val envelope = (CredentialEnvelope.inspect(record) as? CredentialEnvelopeState.Supported)?.envelope
            ?: return null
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
            Charsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .decode(ByteBuffer.wrap(plaintext))
                .toString()
        } catch (_: Exception) {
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

    private fun writeCommonFields(preferences: MutablePreferences, config: LlmConfig) {
        preferences[PROVIDER] = config.providerId
        preferences[STRATEGY] = config.strategy
        preferences[BASE_URL] = config.baseUrl
        preferences[MODEL] = config.model
        config.apiPath?.let { preferences[API_PATH] = it } ?: preferences.remove(API_PATH)
        config.apiVersion?.let { preferences[API_VERSION] = it } ?: preferences.remove(API_VERSION)
        preferences[CONFIGURED] = "true"
    }

    private fun writeProviderKeySlot(
        preferences: MutablePreferences,
        providerId: String,
        envelope: CredentialRecord,
    ) {
        val suffix = slotStorageId(providerId)
        preferences[keyFormatPref(suffix)] = envelope.formatVersion.toString()
        preferences[keyIvPref(suffix)] = envelope.ivBase64.orEmpty()
        preferences[keyCiphertextPref(suffix)] = envelope.ciphertextBase64.orEmpty()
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

    private fun readLegacyKeySlot(preferences: Preferences): CredentialRecord =
        CredentialRecord(
            formatVersion = preferences[KEY_FORMAT]?.toIntOrNull(),
            ivBase64 = preferences[KEY_IV],
            ciphertextBase64 = preferences[KEY_CIPHERTEXT],
        )

    private fun clearLegacyKeySlot(preferences: MutablePreferences) {
        preferences.remove(KEY_FORMAT)
        preferences.remove(KEY_IV)
        preferences.remove(KEY_CIPHERTEXT)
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

    private suspend fun cleanupLegacyKeySlot() {
        dataStore.edit { preferences ->
            preferences.remove(CONFIGURED)
            clearLegacyKeySlot(preferences)
        }
        legacyCipher.deleteKey()
    }

    companion object {
        private val PROVIDER = stringPreferencesKey("llm_provider")
        private val STRATEGY = stringPreferencesKey("llm_strategy")
        private val BASE_URL = stringPreferencesKey("llm_base_url")
        private val MODEL = stringPreferencesKey("llm_model")
        private val API_PATH = stringPreferencesKey("llm_api_path")
        private val API_VERSION = stringPreferencesKey("llm_api_version")
        private val CONFIGURED = stringPreferencesKey("llm_configured")
        private val KEY_FORMAT = stringPreferencesKey("llm_key_format")
        private val KEY_IV = stringPreferencesKey("llm_key_iv")
        private val KEY_CIPHERTEXT = stringPreferencesKey("llm_key_ciphertext")
        private val CONFIGURED_PROVIDERS = stringPreferencesKey("llm_configured_providers")
        private const val DEFAULT_PROVIDER = "open_ai_compatible"
        private const val DEFAULT_STRATEGY = "OPEN_AI_COMPATIBLE"

        private fun keyFormatPref(suffix: String) = stringPreferencesKey("llm_provider_${suffix}_key_format")
        private fun keyIvPref(suffix: String) = stringPreferencesKey("llm_provider_${suffix}_key_iv")
        private fun keyCiphertextPref(suffix: String) = stringPreferencesKey("llm_provider_${suffix}_key_ciphertext")

        internal fun slotStorageId(providerId: String): String {
            val digest = MessageDigest.getInstance("SHA-256")
                .digest(providerId.trim().encodeToByteArray())
            return digest.take(16).joinToString("") { "%02x".format(it) }
        }

        fun create(context: Context, providerLoader: () -> List<LlmProvider>): AndroidLlmConfigurationRepository {
            val appContext = context.applicationContext
            val store = PreferenceDataStoreFactory.create(
                corruptionHandler = androidx.datastore.core.handlers.ReplaceFileCorruptionHandler { emptyPreferences() },
                scope = CoroutineScope(Dispatchers.IO),
                produceFile = { appContext.noBackupFilesDir.resolve("llm_configuration.preferences_pb") },
            )
            val legacyCipher = AndroidKeyStoreCredentialCipher(AndroidKeyStoreCredentialPolicy.llm())
            return AndroidLlmConfigurationRepository(
                dataStore = store,
                legacyCipher = legacyCipher,
                cipherForProvider = { providerId ->
                    AndroidKeyStoreCredentialCipher(
                        AndroidKeyStoreCredentialPolicy.llmProvider(slotStorageId(providerId)),
                    )
                },
                providerLoader = providerLoader,
            )
        }
    }
}
