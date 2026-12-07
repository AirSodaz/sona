package com.sona.android.adapters.android.llm

import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import com.sona.android.adapters.android.credential.CredentialCipher
import com.sona.android.adapters.android.credential.CredentialEnvelope
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class AndroidLlmCredentialStoreTest {
    @get:Rule
    val tempFolder = TemporaryFolder()

    @Test
    fun `saves loads and clears per-provider keys while bumping credentialChanges`() = runBlocking {
        val dataStore = PreferenceDataStoreFactory.create(
            scope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
            produceFile = { tempFolder.newFile("llm_cred_test.preferences_pb") },
        )
        val ciphers = mutableMapOf<String, InMemoryCredentialCipher>()
        val store = AndroidLlmCredentialStore(
            dataStore = dataStore,
            cipherForProvider = { providerId -> ciphers.getOrPut(providerId) { InMemoryCredentialCipher() } },
        )

        store.saveProviderApiKey("open_ai", "sk-openai")
        store.saveProviderApiKey("anthropic", "sk-anthropic")

        assertEquals(setOf("open_ai", "anthropic"), store.listConfiguredProviderIds())
        assertEquals("sk-openai", store.loadApiKey("open_ai"))
        assertEquals("sk-anthropic", store.loadApiKey("anthropic"))
        val revBeforeClear = store.credentialChanges.first()
        assertTrue(revBeforeClear >= 2L)

        store.clearProviderApiKey("open_ai")
        assertEquals(setOf("anthropic"), store.listConfiguredProviderIds())
        assertNull(store.loadApiKey("open_ai"))

        store.clearAll()
        assertTrue(store.listConfiguredProviderIds().isEmpty())
        assertNull(store.loadApiKey("anthropic"))
        assertEquals(1, ciphers["open_ai"]?.deleteCalls)
        assertEquals(1, ciphers["anthropic"]?.deleteCalls)
        assertTrue(store.credentialChanges.first() > revBeforeClear)
    }

    private class InMemoryCredentialCipher : CredentialCipher {
        var deleteCalls = 0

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

        override fun deleteKey() {
            deleteCalls += 1
        }
    }
}
