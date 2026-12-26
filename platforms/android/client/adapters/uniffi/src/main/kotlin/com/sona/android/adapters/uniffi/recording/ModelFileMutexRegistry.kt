package com.sona.android.adapters.uniffi.recording

import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.sync.Mutex

/**
 * Shared per-model filesystem mutex registry across ASR and companion storage adapters so
 * companion downloads triggered during ASR installation cannot race with direct companion
 * delete/validate/download operations.
 */
internal object ModelFileMutexRegistry {
    private val mutexById = ConcurrentHashMap<String, Mutex>()

    fun mutexFor(modelId: String): Mutex = mutexById.computeIfAbsent(modelId) { Mutex() }
}
