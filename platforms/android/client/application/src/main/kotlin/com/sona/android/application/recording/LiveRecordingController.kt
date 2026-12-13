package com.sona.android.application.recording

import kotlinx.coroutines.flow.StateFlow

/** Captured when the user starts recording, independent of subsequent library navigation. */
data class RecordingProject(val id: String, val name: String?)

interface LiveRecordingController {
    val state: StateFlow<LiveRecordingState>

    suspend fun start(project: RecordingProject? = null)
    suspend fun stop()
    suspend fun pause() {}
    suspend fun resume() {}
}
