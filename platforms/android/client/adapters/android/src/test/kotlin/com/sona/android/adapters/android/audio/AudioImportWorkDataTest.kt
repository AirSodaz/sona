package com.sona.android.adapters.android.audio

import com.sona.android.application.recording.AudioImportEngine
import com.sona.android.application.recording.AudioImportJob
import com.sona.android.application.recording.AudioImportSource
import com.sona.android.application.recording.AudioImportTarget
import com.sona.android.application.recording.OnlineAsrProviderIds
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AudioImportWorkDataTest {
    @Test
    fun `round trips new import without credentials`() {
        val job = AudioImportJob(
            id = "job-1",
            target = AudioImportTarget.NewImport(AudioImportSource("content://audio/1")),
            engine = AudioImportEngine.Online(OnlineAsrProviderIds.GROQ_WHISPER),
        )

        val data = job.toWorkData("Meeting.m4a")

        assertEquals(job, data.toAudioImportJob())
        assertFalse(data.keyValueMap.values.any { it == "secret" })
    }

    @Test
    fun `round trips existing local retranscription`() {
        val job = AudioImportJob(
            id = "job-2",
            target = AudioImportTarget.ExistingRecording(
                historyId = "history-1",
                audioPath = "/history/one.wav",
                displayName = "Meeting",
                durationMillis = 9_000,
            ),
            engine = AudioImportEngine.Local("model-1"),
        )

        assertEquals(job, job.toWorkData("Meeting").toAudioImportJob())
    }

    @Test
    fun `round trips a versioned Android recovery leaf`() {
        val job = AudioImportJob(
            id = "job-recovery",
            target = AudioImportTarget.NewImport(AudioImportSource("/data/recovery/source.m4a")),
            engine = AudioImportEngine.Local("model-1"),
        )

        val payload = job.toRecoveryPayload()

        assertTrue(payload.contains("\"androidAudioImportV1\""))
        assertFalse(payload.contains("content://"))
        assertEquals(job, recoveryPayloadToJob(payload))
    }

    @Test
    fun `round trips new import target displayName through work data and recovery payload`() {
        val job = AudioImportJob(
            id = "job-named",
            target = AudioImportTarget.NewImport(
                source = AudioImportSource("/data/recovery/source.m4a"),
                displayName = "Interview.m4a",
            ),
            engine = AudioImportEngine.Local("model-1"),
            projectId = "proj-9",
        )

        assertEquals(job, job.toWorkData(null).toAudioImportJob())
        assertEquals(job, recoveryPayloadToJob(job.toRecoveryPayload()))
    }

    @Test
    fun `rejects legacy and malformed recovery payloads`() {
        assertNull(recoveryPayloadToJob("{\"version\":1,\"id\":\"legacy\"}"))
        assertNull(recoveryPayloadToJob("not-json"))
    }
}
