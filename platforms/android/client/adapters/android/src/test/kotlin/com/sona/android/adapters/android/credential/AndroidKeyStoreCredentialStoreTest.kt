package com.sona.android.adapters.android.credential

import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import com.sona.android.application.llm.LlmCredentialStorePort
import com.sona.android.application.recording.ActiveBatchCredential
import com.sona.android.application.recording.BatchCredentialConfiguration
import com.sona.android.application.recording.BatchCredentialResolverPort
import com.sona.android.application.recording.BatchCredentialSettingsPort
import com.sona.android.application.recording.OnlineBatchCredential
import com.sona.android.application.sync.AppCredentialRecord
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class AndroidKeyStoreCredentialStoreTest {
    @get:Rule
    val tempFolder = TemporaryFolder()

    @Test
    fun `stores and syncs all 7 credential categories with multi-field maps`() = runBlocking {
        var localChangeCount = 0
        val store = createStore("all_categories.preferences_pb") { localChangeCount += 1 }

        val samples = listOf(
            AppCredentialRecord(
                entityId = "llm_provider::open_ai",
                category = "llm_provider",
                targetId = "open_ai",
                fields = mapOf("apiKey" to "sk-openai"),
                updatedAtMs = 100L,
            ),
            AppCredentialRecord(
                entityId = "llm_model::gpt-4o",
                category = "llm_model",
                targetId = "gpt-4o",
                fields = mapOf("apiKey" to "sk-model"),
                updatedAtMs = 101L,
            ),
            AppCredentialRecord(
                entityId = "asr_online::volcengine-doubao",
                category = "asr_online",
                targetId = "volcengine-doubao",
                fields = mapOf(
                    "apiKey" to "volc-key",
                    "appKey" to "volc-app",
                    "accessKey" to "volc-access",
                ),
                updatedAtMs = 102L,
            ),
            AppCredentialRecord(
                entityId = "asr_batch::deepgram",
                category = "asr_batch",
                targetId = "deepgram",
                fields = mapOf("apiKey" to "dg-batch"),
                updatedAtMs = 103L,
            ),
            AppCredentialRecord(
                entityId = "asr_streaming::assemblyai",
                category = "asr_streaming",
                targetId = "assemblyai",
                fields = mapOf("token" to "aai-token"),
                updatedAtMs = 104L,
            ),
            AppCredentialRecord(
                entityId = "media_server::emby-1",
                category = "media_server",
                targetId = "emby-1",
                fields = mapOf("apiKey" to "emby-key"),
                updatedAtMs = 105L,
            ),
            AppCredentialRecord(
                entityId = "http_api_server::default",
                category = "http_api_server",
                targetId = "default",
                fields = mapOf("apiKey" to "http-bearer"),
                updatedAtMs = 106L,
            ),
        )

        samples.forEach { assertTrue(store.upsertLocalCredential(it)) }
        // Remote sync upserts must never fire onLocalChange.
        assertEquals(0, localChangeCount)

        val listed = store.listLocalCredentials().associateBy { it.entityId }
        assertEquals(7, listed.size)
        assertEquals(
            mapOf("apiKey" to "volc-key", "appKey" to "volc-app", "accessKey" to "volc-access"),
            listed.getValue("asr_online::volcengine-doubao").fields,
        )
        assertEquals(mapOf("apiKey" to "emby-key"), listed.getValue("media_server::emby-1").fields)
        assertEquals(
            mapOf("apiKey" to "http-bearer"),
            listed.getValue("http_api_server::default").fields,
        )

        // Remote delete must not trigger local sync scheduling either.
        store.deleteLocalCredential("media_server::emby-1")
        assertEquals(0, localChangeCount)
        assertNull(store.getFields("media_server", "emby-1"))
    }

    @Test
    fun `port views preserve synced multi-field extras and emit local change notifications`() = runBlocking {
        var localChangeCount = 0
        val store = createStore("port_views.preferences_pb") { localChangeCount += 1 }
        val llmPort = store.asLlmCredentialStore()
        val batchPort = store.asBatchCredentialRepository()

        assertTrue(
            store.upsertLocalCredential(
                AppCredentialRecord(
                    entityId = "asr_online::volcengine-doubao",
                    category = "asr_online",
                    targetId = "volcengine-doubao",
                    fields = mapOf("apiKey" to "old-key", "accessKey" to "keep-access"),
                    updatedAtMs = 100L,
                ),
            ),
        )
        assertEquals(0, localChangeCount)

        // Updating apiKey via batch port notifies local sync and preserves accessKey.
        batchPort.save("volcengine-doubao", OnlineBatchCredential("new-key"))
        assertEquals(1, localChangeCount)
        assertEquals(
            mapOf("apiKey" to "new-key", "accessKey" to "keep-access"),
            store.getFields("asr_online", "volcengine-doubao"),
        )
        assertEquals("new-key", batchPort.load("volcengine-doubao")?.apiKey)

        llmPort.saveProviderApiKey("open_ai", "sk-local")
        assertEquals(2, localChangeCount)
        assertEquals("sk-local", llmPort.loadApiKey("open_ai"))
        assertEquals(setOf("open_ai"), llmPort.listConfiguredProviderIds())

        llmPort.clearProviderApiKey("open_ai")
        assertEquals(3, localChangeCount)
        assertNull(llmPort.loadApiKey("open_ai"))
    }

    @Test
    fun `migrates legacy llm and batch credentials idempotently without overwriting newer unified entries`() =
        runBlocking {
            val file = tempFolder.newFile("migration.preferences_pb")
            val ciphers = mutableMapOf<String, InMemoryCredentialCipher>()
            val existingStore = AndroidKeyStoreCredentialStore(
                dataStore = PreferenceDataStoreFactory.create(
                    scope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
                    produceFile = { file },
                ),
                cipherForSlot = { id -> ciphers.getOrPut(id) { InMemoryCredentialCipher() } },
            )
            // Seed a newer unified credential before legacy migration runs.
            existingStore.setFields(
                category = "llm_provider",
                targetId = "open_ai",
                fields = mapOf("apiKey" to "sk-newer-unified"),
                notifyLocalChange = false,
            )

            val fakeLegacyLlm = object : LlmCredentialStorePort {
                override val credentialChanges = MutableStateFlow(0L)
                override suspend fun loadApiKey(providerId: String) = when (providerId) {
                    "open_ai" -> "sk-legacy-should-not-overwrite"
                    "anthropic" -> "sk-legacy-anthropic"
                    else -> null
                }
                override suspend fun listConfiguredProviderIds() = setOf("open_ai", "anthropic")
                override suspend fun saveProviderApiKey(providerId: String, apiKey: String) = Unit
                override suspend fun clearProviderApiKey(providerId: String) = Unit
                override suspend fun clearAll() = Unit
            }

            var batchLookups = 0
            val fakeLegacyBatch = LegacyBatchMigrationSource(
                settings = object : BatchCredentialSettingsPort {
                    override val configuration = MutableStateFlow(
                        BatchCredentialConfiguration(
                            selectedProviderId = "deepgram",
                            configuredProviderIds = setOf("deepgram"),
                        ),
                    )
                    override suspend fun selectProvider(providerId: String) = Unit
                    override suspend fun save(providerId: String, credential: OnlineBatchCredential) = Unit
                    override suspend fun clear(providerId: String) = Unit
                },
                resolver = BatchCredentialResolverPort {
                    batchLookups += 1
                    ActiveBatchCredential("deepgram", OnlineBatchCredential("dg-legacy"))
                },
            )
            val batchResolverAdapter = object : BatchCredentialSettingsPort by fakeLegacyBatch.settings,
                BatchCredentialResolverPort {
                override suspend fun loadActive() = fakeLegacyBatch.resolver.loadActive()
                override suspend fun load(providerId: String): OnlineBatchCredential? {
                    batchLookups += 1
                    return if (providerId == "deepgram") OnlineBatchCredential("dg-legacy") else null
                }
            }

            val secondRun = AndroidKeyStoreCredentialStore(
                dataStore = PreferenceDataStoreFactory.create(
                    scope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
                    produceFile = { tempFolder.newFile("migration2.preferences_pb") },
                ),
                cipherForSlot = { id -> ciphers.getOrPut(id) { InMemoryCredentialCipher() } },
                legacyLlmFactory = { fakeLegacyLlm },
                legacyBatchFactory = {
                    LegacyBatchMigrationSource(fakeLegacyBatch.settings, batchResolverAdapter)
                },
            )
            assertEquals("sk-legacy-anthropic", secondRun.asLlmCredentialStore().loadApiKey("anthropic"))
            assertEquals("sk-legacy-should-not-overwrite", secondRun.asLlmCredentialStore().loadApiKey("open_ai"))
            assertEquals("dg-legacy", secondRun.asBatchCredentialRepository().loadActive()?.credential?.apiKey)
            assertFalse(batchLookups == 0)

            // Verify existingStore never clobbered open_ai when opened separately without overriding.
            assertEquals("sk-newer-unified", existingStore.asLlmCredentialStore().loadApiKey("open_ai"))
            val lookupsAfterFirstMigration = batchLookups
            secondRun.listLocalCredentials()
            assertEquals(lookupsAfterFirstMigration, batchLookups)
        }

    private fun createStore(
        fileName: String,
        onLocalChange: () -> Unit = {},
    ): AndroidKeyStoreCredentialStore {
        val dataStore = PreferenceDataStoreFactory.create(
            scope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
            produceFile = { tempFolder.newFile(fileName) },
        )
        val ciphers = mutableMapOf<String, InMemoryCredentialCipher>()
        return AndroidKeyStoreCredentialStore(
            dataStore = dataStore,
            cipherForSlot = { id -> ciphers.getOrPut(id) { InMemoryCredentialCipher() } },
            onLocalChange = onLocalChange,
        )
    }

    private class InMemoryCredentialCipher : CredentialCipher {
        override fun encrypt(plaintext: ByteArray): CredentialEnvelope {
            val copy = plaintext.copyOf()
            plaintext.fill(0)
            return CredentialEnvelope(
                iv = ByteArray(12) { 1 },
                ciphertext = ByteArray(16) + copy,
            )
        }

        override fun decrypt(envelope: CredentialEnvelope): ByteArray =
            envelope.ciphertext.copyOfRange(16, envelope.ciphertext.size)

        override fun deleteKey() = Unit
    }

    @Test
    fun `cleans up corrupted decoded json payload slot and deletes keystore key`() = runBlocking {
        val dataStore = PreferenceDataStoreFactory.create(
            scope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
            produceFile = { tempFolder.newFile("corrupt_payload.preferences_pb") },
        )
        var deletedKeys = 0
        val ciphers = mutableMapOf<String, CredentialCipher>()
        val store = AndroidKeyStoreCredentialStore(
            dataStore = dataStore,
            cipherForSlot = { id ->
                ciphers.getOrPut(id) {
                    object : CredentialCipher {
                        override fun encrypt(plaintext: ByteArray): CredentialEnvelope {
                            val copy = plaintext.copyOf()
                            plaintext.fill(0)
                            return CredentialEnvelope(ByteArray(12) { 1 }, ByteArray(16) + copy)
                        }

                        override fun decrypt(envelope: CredentialEnvelope): ByteArray =
                            envelope.ciphertext.copyOfRange(16, envelope.ciphertext.size)

                        override fun deleteKey() {
                            deletedKeys += 1
                        }
                    }
                }
            },
        )
        val entityId = AndroidKeyStoreCredentialStore.buildEntityId("llm_provider", "openai")
        val slotId = AndroidKeyStoreCredentialStore.slotStorageId(entityId)
        val badBytes = "not-json".encodeToByteArray()
        val envelope = InMemoryCredentialCipher().encrypt(badBytes).toRecord()
        dataStore.edit { prefs ->
            prefs[stringPreferencesKey("configured_entities")] = """["$entityId"]"""
            prefs[stringPreferencesKey("cred_${slotId}_format")] = envelope.formatVersion.toString()
            prefs[stringPreferencesKey("cred_${slotId}_iv")] = envelope.ivBase64!!
            prefs[stringPreferencesKey("cred_${slotId}_ciphertext")] = envelope.ciphertextBase64!!
        }

        val initialChanges = store.credentialChanges.first()
        assertNull(store.getFields("llm_provider", "openai"))
        assertEquals(1, deletedKeys)
        assertTrue(store.credentialChanges.first() > initialChanges)
        assertTrue(store.listLocalCredentials().isEmpty())
    }

    @Test
    fun `throws UNSUPPORTED_FORMAT and STORAGE_UNAVAILABLE in UnifiedBatchCredentialAdapter`() = runBlocking {
        val dataStore = PreferenceDataStoreFactory.create(
            scope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
            produceFile = { tempFolder.newFile("batch_errors.preferences_pb") },
        )
        var failWithCipherError = false
        val store = AndroidKeyStoreCredentialStore(
            dataStore = dataStore,
            cipherForSlot = {
                object : CredentialCipher {
                    override fun encrypt(plaintext: ByteArray): CredentialEnvelope {
                        if (failWithCipherError) {
                            throw CredentialCipherException(CredentialCipherFailureKind.TEMPORARY)
                        }
                        return InMemoryCredentialCipher().encrypt(plaintext)
                    }

                    override fun decrypt(envelope: CredentialEnvelope): ByteArray {
                        if (failWithCipherError) {
                            throw CredentialCipherException(CredentialCipherFailureKind.TEMPORARY)
                        }
                        return InMemoryCredentialCipher().decrypt(envelope)
                    }

                    override fun deleteKey() = Unit
                }
            },
        )
        val batch = store.asBatchCredentialRepository()

        val deepgramEntityId = AndroidKeyStoreCredentialStore.buildEntityId("asr_online", "deepgram")
        val slotId = AndroidKeyStoreCredentialStore.slotStorageId(deepgramEntityId)
        dataStore.edit { prefs ->
            prefs[stringPreferencesKey("configured_entities")] = """["$deepgramEntityId"]"""
            prefs[stringPreferencesKey("cred_${slotId}_format")] = "999"
            prefs[stringPreferencesKey("cred_${slotId}_iv")] = "AQID"
            prefs[stringPreferencesKey("cred_${slotId}_ciphertext")] = "AQID"
        }

        val loadErr = try {
            batch.load("deepgram")
            error("expected UNSUPPORTED_FORMAT")
        } catch (err: BatchCredentialPersistenceException) {
            err
        }
        assertEquals(CredentialErrorCode.UNSUPPORTED_FORMAT, loadErr.code)

        val saveErr = try {
            batch.save("deepgram", OnlineBatchCredential("dg-key"))
            error("expected UNSUPPORTED_FORMAT")
        } catch (err: BatchCredentialPersistenceException) {
            err
        }
        assertEquals(CredentialErrorCode.UNSUPPORTED_FORMAT, saveErr.code)

        failWithCipherError = true
        val cipherErr = try {
            batch.save("openai-whisper", OnlineBatchCredential("oai-key"))
            error("expected STORAGE_UNAVAILABLE")
        } catch (err: BatchCredentialPersistenceException) {
            err
        }
        assertEquals(CredentialErrorCode.STORAGE_UNAVAILABLE, cipherErr.code)
    }

    @Test
    fun `clearAll removes all llm provider credentials with a single change notification`() = runBlocking {
        var localChanges = 0
        val store = createStore("clear_all.preferences_pb") { localChanges += 1 }
        val llm = store.asLlmCredentialStore()
        llm.saveProviderApiKey("openai", "sk-1")
        llm.saveProviderApiKey("anthropic", "sk-2")
        localChanges = 0

        llm.clearAll()
        assertEquals(emptySet<String>(), llm.listConfiguredProviderIds())
        assertEquals(1, localChanges)
    }

    @Test
    fun `extracts primary api key from accessKey and access_key fields`() = runBlocking {
        val store = createStore("access_key_fallback.preferences_pb")
        store.setFields(
            category = "asr_online",
            targetId = "volcengine-doubao",
            fields = mapOf("accessKey" to "volc-ak", "appId" to "app-1"),
            updatedAtMs = 100L,
        )
        assertEquals("volc-ak", store.asBatchCredentialRepository().load("volcengine-doubao")?.apiKey)

        store.setFields(
            category = "asr_online",
            targetId = "volcengine-doubao",
            fields = mapOf("access_key" to "volc-snake-ak"),
            updatedAtMs = 200L,
        )
        assertEquals("volc-snake-ak", store.asBatchCredentialRepository().load("volcengine-doubao")?.apiKey)
    }

    @Test
    fun `idempotent upsertLocalCredential returns true without bumping change counter and blank fields delete returning false`() =
        runBlocking {
            var localChanges = 0
            val store = createStore("idempotent_upsert.preferences_pb") { localChanges += 1 }
            val record = AppCredentialRecord(
                entityId = "llm_provider::openai",
                category = "llm_provider",
                targetId = "openai",
                fields = mapOf("apiKey" to "sk-same"),
                updatedAtMs = 100L,
            )

            assertTrue(store.upsertLocalCredential(record))
            val initialCounter = store.credentialChanges.first()
            assertEquals(1L, initialCounter)
            assertEquals(0, localChanges)

            // Re-upserting identical fields must still return true so sync marks applied_to_domain = 1,
            // while avoiding redundant writes or changeCounter bumps.
            assertTrue(store.upsertLocalCredential(record.copy(updatedAtMs = 200L)))
            assertEquals(initialCounter, store.credentialChanges.first())
            assertEquals(0, localChanges)

            // Blank-only fields delete the entry and return false.
            assertFalse(
                store.upsertLocalCredential(
                    record.copy(fields = mapOf("apiKey" to "   "), updatedAtMs = 300L),
                ),
            )
            assertNull(store.getFields("llm_provider", "openai"))
            assertEquals(0, localChanges)
        }

    @Test
    fun `listLocalCredentialsLenient isolates corrupted slots without deleting them`() =
        runBlocking {
            val dataStore = PreferenceDataStoreFactory.create(
                scope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
                produceFile = { tempFolder.newFile("lenient_preserve.preferences_pb") },
            )
            var deletedKeys = 0
            val ciphers = mutableMapOf<String, CredentialCipher>()
            val store = AndroidKeyStoreCredentialStore(
                dataStore = dataStore,
                cipherForSlot = { id ->
                    ciphers.getOrPut(id) {
                        object : CredentialCipher {
                            override fun encrypt(plaintext: ByteArray): CredentialEnvelope {
                                val copy = plaintext.copyOf()
                                plaintext.fill(0)
                                return CredentialEnvelope(ByteArray(12) { 1 }, ByteArray(16) + copy)
                            }

                            override fun decrypt(envelope: CredentialEnvelope): ByteArray =
                                envelope.ciphertext.copyOfRange(16, envelope.ciphertext.size)

                            override fun deleteKey() {
                                deletedKeys += 1
                            }
                        }
                    }
                },
            )

            store.setFields("llm_provider", "openai", mapOf("apiKey" to "sk-valid"), 100L)
            val brokenEntityId = AndroidKeyStoreCredentialStore.buildEntityId("llm_provider", "broken")
            val brokenSlotId = AndroidKeyStoreCredentialStore.slotStorageId(brokenEntityId)
            val badEnvelope = InMemoryCredentialCipher().encrypt("not-json".encodeToByteArray()).toRecord()
            dataStore.edit { prefs ->
                prefs[stringPreferencesKey("configured_entities")] =
                    """["llm_provider::openai","$brokenEntityId"]"""
                prefs[stringPreferencesKey("cred_${brokenSlotId}_format")] = badEnvelope.formatVersion.toString()
                prefs[stringPreferencesKey("cred_${brokenSlotId}_iv")] = badEnvelope.ivBase64!!
                prefs[stringPreferencesKey("cred_${brokenSlotId}_ciphertext")] = badEnvelope.ciphertextBase64!!
            }

            val lenient = store.listLocalCredentialsLenient()
            assertEquals(listOf("llm_provider::openai"), lenient.records.map { it.entityId })
            assertEquals(listOf(brokenEntityId), lenient.failedEntityIds)
            assertEquals(0, deletedKeys)

            // Corrupted slot must still be present on a second lenient listing.
            val lenientAgain = store.listLocalCredentialsLenient()
            assertEquals(listOf(brokenEntityId), lenientAgain.failedEntityIds)
        }
}
