package com.sona.android.adapters.android.credential

import android.content.Context
import com.sona.android.application.recording.ActiveBatchCredential
import com.sona.android.application.recording.BatchCredentialConfiguration
import com.sona.android.application.recording.BatchCredentialResolverPort
import com.sona.android.application.recording.BatchCredentialSettingsPort
import com.sona.android.application.recording.CredentialStatus
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recording.OnlineBatchCredential
import java.nio.ByteBuffer
import java.nio.charset.CodingErrorAction
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

class BatchCredentialPersistenceException internal constructor(
    val code: CredentialErrorCode,
) : IllegalStateException(
    when (code) {
        CredentialErrorCode.INVALID_CREDENTIAL -> "Cloud transcription credential is invalid."
        CredentialErrorCode.UNSUPPORTED_FORMAT ->
            "Cloud transcription credential format is unsupported."
        CredentialErrorCode.STORAGE_UNAVAILABLE ->
            "Cloud transcription credential storage is unavailable."
    },
)

internal fun interface BatchCredentialCipherFactory {
    fun cipherFor(providerId: String): CredentialCipher
}

/**
 * Stores one online ASR API key per provider. Each provider owns an
 * independent Android Keystore alias, so saving or clearing one provider never
 * touches another. Plaintext leaves this class only through resolver loads.
 */
class AndroidBatchCredentialRepository internal constructor(
    private val store: BatchCredentialStore,
    private val ciphers: BatchCredentialCipherFactory,
    private val legacyStreamingCredential: LegacyStreamingCredentialSource? = null,
) : BatchCredentialSettingsPort, BatchCredentialResolverPort {
    private val operations = Mutex()
    @Volatile
    private var legacyMigrationComplete = legacyStreamingCredential == null

    internal suspend fun closeAndAwait() {
        (store as? BatchCredentialDataStore)?.closeAndAwait()
    }

    override val configuration: Flow<BatchCredentialConfiguration> = flow {
        try {
            migrateLegacyStreamingCredential()
        } catch (error: CancellationException) {
            throw error
        } catch (_: BatchCredentialPersistenceException) {
            // Keep settings usable; runtime resolution retries the migration.
        }
        emitAll(store.records)
    }
        .map(::projectConfiguration)
        .distinctUntilChanged()
        .catch { error ->
            if (error is CancellationException) throw error
            if (error is BatchCredentialPersistenceException) throw error
            throw failure(CredentialErrorCode.STORAGE_UNAVAILABLE)
        }

    override suspend fun selectProvider(providerId: String) {
        val normalizedId = requireValidProviderId(providerId)
        operations.withLock {
            try {
                store.writeSelectedProvider(normalizedId)
            } catch (error: CancellationException) {
                throw error
            } catch (error: BatchCredentialPersistenceException) {
                throw error
            } catch (_: Exception) {
                throw failure(CredentialErrorCode.STORAGE_UNAVAILABLE)
            }
        }
    }

    override suspend fun save(
        providerId: String,
        credential: OnlineBatchCredential,
    ) {
        val normalizedId = requireValidProviderId(providerId)
        val plaintext = credential.apiKey.encodeToByteArray()
        try {
            if (credential.apiKey.isBlank() || plaintext.size > MAX_API_KEY_UTF8_BYTES) {
                throw failure(CredentialErrorCode.INVALID_CREDENTIAL)
            }
            operations.withLock {
                when (CredentialEnvelope.inspect(readSlot(normalizedId))) {
                    CredentialEnvelopeState.Empty -> deleteKey(normalizedId)
                    CredentialEnvelopeState.Malformed -> cleanupInvalidSlot(normalizedId)
                    is CredentialEnvelopeState.Unsupported -> {
                        throw failure(CredentialErrorCode.UNSUPPORTED_FORMAT)
                    }
                    is CredentialEnvelopeState.Supported -> Unit
                }
                writeSlot(normalizedId, encrypt(normalizedId, plaintext).toRecord())
            }
        } finally {
            plaintext.fill(0)
        }
        if (normalizedId == DEFAULT_PROVIDER_ID) {
            migrateLegacyStreamingCredential()
        }
    }

    override suspend fun clear(providerId: String) {
        val normalizedId = requireValidProviderId(providerId)
        operations.withLock {
            if (normalizedId == DEFAULT_PROVIDER_ID) {
                val legacy = legacyStreamingCredential
                if (legacy != null && !legacyMigrationComplete) {
                    clearLegacyCredentialOrThrow(legacy)
                    legacyMigrationComplete = true
                }
            }
            clearSlot(normalizedId)
            deleteKey(normalizedId)
        }
    }

    override suspend fun loadActive(): ActiveBatchCredential? {
        migrateLegacyStreamingCredential()
        return operations.withLock {
            val records = readRecords()
            val providerId = selectedProviderId(records)
            loadCredential(providerId, records)
                ?.let { ActiveBatchCredential(providerId = providerId, credential = it) }
        }
    }

    override suspend fun load(providerId: String): OnlineBatchCredential? {
        val normalizedId = requireValidProviderId(providerId)
        migrateLegacyStreamingCredential()
        return operations.withLock {
            loadCredential(normalizedId, readRecords())
        }
    }

    private suspend fun migrateLegacyStreamingCredential() {
        val legacy = legacyStreamingCredential ?: return
        if (legacyMigrationComplete) return

        operations.withLock {
            if (legacyMigrationComplete) return@withLock
            val targetRecord = readRecords().slotFor(DEFAULT_PROVIDER_ID)
            val targetConfigured = when (CredentialEnvelope.inspect(targetRecord)) {
                CredentialEnvelopeState.Empty -> false
                CredentialEnvelopeState.Malformed -> {
                    cleanupInvalidSlot(DEFAULT_PROVIDER_ID)
                    false
                }
                is CredentialEnvelopeState.Supported,
                is CredentialEnvelopeState.Unsupported,
                -> true
            }

            if (!targetConfigured) {
                val credential = loadLegacyCredential(legacy)
                if (credential != null) {
                    val plaintext = credential.apiKey.encodeToByteArray()
                    try {
                        if (credential.apiKey.isBlank() || plaintext.size > MAX_API_KEY_UTF8_BYTES) {
                            throw failure(CredentialErrorCode.INVALID_CREDENTIAL)
                        }
                        writeSlot(DEFAULT_PROVIDER_ID, encrypt(DEFAULT_PROVIDER_ID, plaintext).toRecord())
                    } finally {
                        plaintext.fill(0)
                    }
                }
            }

            if (tryClearLegacyCredential(legacy)) {
                legacyMigrationComplete = true
            }
        }
    }

    private suspend fun loadLegacyCredential(
        legacy: LegacyStreamingCredentialSource,
    ) = try {
        legacy.load()
    } catch (error: CancellationException) {
        throw error
    } catch (_: Exception) {
        throw failure(CredentialErrorCode.STORAGE_UNAVAILABLE)
    }

    private suspend fun tryClearLegacyCredential(
        legacy: LegacyStreamingCredentialSource,
    ): Boolean = try {
        legacy.clear()
        true
    } catch (error: CancellationException) {
        throw error
    } catch (_: Exception) {
        false
    }

    private suspend fun clearLegacyCredentialOrThrow(
        legacy: LegacyStreamingCredentialSource,
    ) {
        try {
            legacy.clear()
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            throw failure(CredentialErrorCode.STORAGE_UNAVAILABLE)
        }
    }

    private suspend fun loadCredential(
        providerId: String,
        records: BatchCredentialRecords,
    ): OnlineBatchCredential? {
        val slot = records.slotFor(providerId)
        return when (val state = CredentialEnvelope.inspect(slot)) {
            CredentialEnvelopeState.Empty -> null
            CredentialEnvelopeState.Malformed -> {
                cleanupInvalidSlot(providerId)
                null
            }
            is CredentialEnvelopeState.Unsupported -> {
                throw failure(CredentialErrorCode.UNSUPPORTED_FORMAT)
            }
            is CredentialEnvelopeState.Supported -> loadSupported(providerId, state.envelope)
        }
    }

    private fun projectConfiguration(records: BatchCredentialRecords) = BatchCredentialConfiguration(
        selectedProviderId = selectedProviderId(records),
        configuredProviderIds = records.slots.entries
            .filter { (_, record) ->
                CredentialEnvelope.projectStatus(record) == CredentialStatus.CONFIGURED
            }
            .mapNotNull { (storageId, _) -> normalizeBatchProviderStorageId(storageId) }
            .toSet(),
    )

    private fun selectedProviderId(records: BatchCredentialRecords): String =
        normalizeBatchProviderStorageId(records.selectedProviderStorageId) ?: DEFAULT_PROVIDER_ID

    private suspend fun loadSupported(
        providerId: String,
        envelope: CredentialEnvelope,
    ): OnlineBatchCredential? {
        val plaintext = try {
            ciphers.cipherFor(providerId).decrypt(envelope)
        } catch (error: CredentialCipherException) {
            if (error.kind == CredentialCipherFailureKind.PERMANENT) {
                cleanupInvalidSlot(providerId)
                return null
            }
            throw failure(CredentialErrorCode.STORAGE_UNAVAILABLE)
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            throw failure(CredentialErrorCode.STORAGE_UNAVAILABLE)
        }
        return try {
            val apiKey = decodeUtf8(plaintext)
            if (apiKey == null || apiKey.isBlank() || plaintext.size > MAX_API_KEY_UTF8_BYTES) {
                cleanupInvalidSlot(providerId)
                null
            } else {
                OnlineBatchCredential(apiKey)
            }
        } finally {
            plaintext.fill(0)
        }
    }

    private suspend fun encrypt(
        providerId: String,
        plaintext: ByteArray,
    ): CredentialEnvelope {
        val plaintextCopy = plaintext.copyOf()
        try {
            return try {
                ciphers.cipherFor(providerId).encrypt(plaintextCopy)
            } catch (error: CancellationException) {
                throw error
            } catch (error: CredentialCipherException) {
                if (error.kind != CredentialCipherFailureKind.PERMANENT) {
                    throw failure(CredentialErrorCode.STORAGE_UNAVAILABLE)
                }
                cleanupInvalidSlot(providerId)
                try {
                    ciphers.cipherFor(providerId).encrypt(plaintextCopy)
                } catch (retryError: CancellationException) {
                    throw retryError
                } catch (_: Exception) {
                    throw failure(CredentialErrorCode.STORAGE_UNAVAILABLE)
                }
            } catch (_: Exception) {
                throw failure(CredentialErrorCode.STORAGE_UNAVAILABLE)
            }
        } finally {
            plaintextCopy.fill(0)
        }
    }

    private suspend fun cleanupInvalidSlot(providerId: String) {
        clearSlot(providerId)
        deleteKey(providerId)
    }

    private suspend fun readRecords(): BatchCredentialRecords = try {
        store.read()
    } catch (error: CancellationException) {
        throw error
    } catch (error: BatchCredentialPersistenceException) {
        throw error
    } catch (_: Exception) {
        throw failure(CredentialErrorCode.STORAGE_UNAVAILABLE)
    }

    private suspend fun readSlot(providerId: String): CredentialRecord =
        readRecords().slotFor(providerId)

    private suspend fun writeSlot(providerId: String, record: CredentialRecord) {
        try {
            store.writeSlot(providerId, record)
        } catch (error: CancellationException) {
            throw error
        } catch (error: BatchCredentialPersistenceException) {
            throw error
        } catch (_: Exception) {
            throw failure(CredentialErrorCode.STORAGE_UNAVAILABLE)
        }
    }

    private suspend fun clearSlot(providerId: String) {
        try {
            store.clearSlot(providerId)
        } catch (error: CancellationException) {
            throw error
        } catch (error: BatchCredentialPersistenceException) {
            throw error
        } catch (_: Exception) {
            throw failure(CredentialErrorCode.STORAGE_UNAVAILABLE)
        }
    }

    private fun deleteKey(providerId: String) {
        try {
            ciphers.cipherFor(providerId).deleteKey()
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            throw failure(CredentialErrorCode.STORAGE_UNAVAILABLE)
        }
    }

    private fun requireValidProviderId(providerId: String): String {
        val normalized = normalizeBatchProviderStorageId(providerId)
        if (normalized == null || !normalized.matches(SAFE_PROVIDER_ID)) {
            throw failure(CredentialErrorCode.INVALID_CREDENTIAL)
        }
        return normalized
    }

    companion object {
        private const val MAX_API_KEY_UTF8_BYTES = 16_384
        private const val DEFAULT_PROVIDER_ID = OnlineAsrProviderIds.VOLCENGINE_DOUBAO
        private val SAFE_PROVIDER_ID = Regex("[a-z0-9]+(?:-[a-z0-9]+)*")

        @JvmStatic
        fun create(context: Context): AndroidBatchCredentialRepository = try {
            AndroidBatchCredentialRepository(
                store = BatchCredentialDataStore.create(context.applicationContext),
                ciphers = { providerId ->
                    AndroidKeyStoreCredentialCipher(
                        AndroidKeyStoreCredentialPolicy.batch(providerId),
                    )
                },
                legacyStreamingCredential =
                    LegacyStreamingCredentialRepository.createIfPresent(context.applicationContext),
            )
        } catch (error: BatchCredentialPersistenceException) {
            throw error
        } catch (_: Exception) {
            throw failure(CredentialErrorCode.STORAGE_UNAVAILABLE)
        }

        private fun failure(code: CredentialErrorCode) = BatchCredentialPersistenceException(code)

        private fun decodeUtf8(bytes: ByteArray): String? = try {
            Charsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .decode(ByteBuffer.wrap(bytes))
                .toString()
        } catch (_: Exception) {
            null
        }
    }
}
