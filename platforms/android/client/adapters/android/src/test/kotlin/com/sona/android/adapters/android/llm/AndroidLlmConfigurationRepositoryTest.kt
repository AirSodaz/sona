package com.sona.android.adapters.android.llm

import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import com.sona.android.adapters.android.credential.CredentialCipher
import com.sona.android.adapters.android.credential.CredentialEnvelope
import com.sona.android.application.llm.LlmConfig
import com.sona.android.application.llm.LlmProvider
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

class AndroidLlmConfigurationRepositoryTest {
    @get:Rule
    val tempFolder = TemporaryFolder()

    @Test
    fun `clear removes all configured provider key slots and ciphers and bumps credentialChanges`() = runBlocking {
        val dataStore = PreferenceDataStoreFactory.create(
            scope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
            produceFile = { tempFolder.newFile("llm_clear_test.preferences_pb") },
        )
        val ciphers = mutableMapOf<String, InMemoryCredentialCipher>()
        val legacyCipher = InMemoryCredentialCipher()
        val repository = AndroidLlmConfigurationRepository(
            dataStore = dataStore,
            legacyCipher = legacyCipher,
            cipherForProvider = { providerId -> ciphers.getOrPut(providerId) { InMemoryCredentialCipher() } },
            providerLoader = {
                listOf(
                    LlmProvider("open_ai_compatible", emptyList(), "https://api.openai.com", "/v1", null, "OPEN_AI_COMPATIBLE"),
                    LlmProvider("anthropic", emptyList(), "https://api.anthropic.com", "/v1", "2023-06-01", "ANTHROPIC"),
                )
            },
        )

        repository.save(
            LlmConfig(
                providerId = "open_ai_compatible",
                strategy = "OPEN_AI_COMPATIBLE",
                baseUrl = "https://api.openai.com",
                model = "gpt-4o-mini",
                configured = true,
            ),
            "sk-openai",
        )
        repository.saveProviderApiKey("anthropic", "sk-anthropic")

        assertEquals(setOf("open_ai_compatible", "anthropic"), repository.listConfiguredProviderIds())
        val revBeforeClear = repository.credentialChanges.first()
        assertTrue(revBeforeClear >= 2L)

        repository.clear()

        assertTrue(repository.listConfiguredProviderIds().isEmpty())
        assertNull(repository.loadApiKey("open_ai_compatible"))
        assertNull(repository.loadApiKey("anthropic"))
        assertEquals(1, ciphers["open_ai_compatible"]?.deleteCalls)
        assertEquals(1, ciphers["anthropic"]?.deleteCalls)
        assertTrue(repository.credentialChanges.first() > revBeforeClear)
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
