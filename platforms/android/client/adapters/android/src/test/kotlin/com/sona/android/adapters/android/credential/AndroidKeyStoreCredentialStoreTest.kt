package com.sona.android.adapters.android.credential

import androidx.datastore.preferences.core.PreferenceDataStoreFactory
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
}
