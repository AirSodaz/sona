package com.sona.android.adapters.android.audio

import com.sona.android.application.recording.AudioImportEngine
import com.sona.android.application.recording.AudioImportFailure
import com.sona.android.application.recording.AudioImportJob
import com.sona.android.application.recording.AudioImportSource
import com.sona.android.application.recording.AudioImportTarget
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.sona.android.application.recovery.RecoveryItem
import com.sona.android.application.recovery.RecoveryResolution
import com.sona.android.application.recovery.RecoverySource
import com.sona.android.application.recovery.RecoveryStage
import kotlin.io.path.createTempDirectory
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
    fun `manual retry requires a failed new import with its own intact staged file`() {
        val root = createTempDirectory().toFile()
        try {
            val source = root.resolve("recovery/import-sources/job-1/source.wav")
            checkNotNull(source.parentFile).mkdirs()
            source.writeText("audio")
            val job = AudioImportJob(
                "job-1", AudioImportTarget.NewImport(AudioImportSource(source.path), "meeting.wav"),
                AudioImportEngine.Local("model-1"), projectId = "project-2", projectName = "Work",
            )
            val item = RecoveryItem(
                job.id, "meeting.wav", source.path, RecoverySource.BATCH_IMPORT, RecoveryResolution.PENDING,
                0.0, null, null, RecoveryStage.TRANSCRIBING, 42, true, false, job.toRecoveryPayload(),
                lastError = AudioImportFailure.PERSISTENCE,
            )
            assertEquals(job, item.manualRetryJob(root))
            assertNull(item.copy(id = "other").matchingImportJob())
            assertNull(item.copy(payload = "invalid").matchingImportJob())
            assertNull(item.copy(filePath = "other").manualRetryJob(root))
            assertNull(item.copy(historyId = "history-1").manualRetryJob(root))
            assertNull(item.copy(retryable = true).manualRetryJob(root))
            assertNull(item.copy(lastError = null).manualRetryJob(root))
            assertNull(item.copy(resolution = RecoveryResolution.DISCARDED).manualRetryJob(root))
            val existing = job.copy(target = AudioImportTarget.ExistingRecording("h", source.path, "Old", 100))
            val retranscription = item.copy(historyId = "h", payload = existing.toRecoveryPayload())
            assertEquals(existing, retranscription.matchingImportJob())
            assertNull(retranscription.manualRetryJob(root))
            val outside = root.resolve("other.wav").also { it.writeText("audio") }
            val otherJob = job.copy(target = AudioImportTarget.NewImport(AudioImportSource(outside.path)))
            assertNull(item.copy(filePath = outside.path, payload = otherJob.toRecoveryPayload()).manualRetryJob(root))
            source.writeText("")
            assertNull(item.manualRetryJob(root))
            source.delete()
            assertNull(item.manualRetryJob(root))
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun `only pending or retrying jobs block a fresh retranscription of the same recording`() {
        val job = AudioImportJob(
            "job-2", AudioImportTarget.ExistingRecording("h", "recordings/h.wav", "Meeting", 1000),
            AudioImportEngine.Local("local"),
        )
        val pending = RecoveryItem(
            job.id, "Meeting", "recordings/h.wav", RecoverySource.BATCH_IMPORT, RecoveryResolution.PENDING,
            0.0, "h", null, RecoveryStage.QUEUED, 42, true, false, job.toRecoveryPayload(),
        )
        assertEquals(job, pending.matchingImportJob())
        assertTrue(pending.blocksRetranscription("h"))
        assertFalse(pending.blocksRetranscription("other"))
        assertFalse(pending.copy(resolution = RecoveryResolution.DISCARDED).blocksRetranscription("h"))
        val failed = pending.copy(lastError = AudioImportFailure.PERSISTENCE, retryable = false)
        assertFalse(failed.blocksRetranscription("h"))
        assertTrue(failed.copy(retryable = true).blocksRetranscription("h"))
    }

    @Test
    fun `rejects legacy and malformed recovery payloads`() {
        assertNull(recoveryPayloadToJob("{\"version\":1,\"id\":\"legacy\"}"))
        assertNull(recoveryPayloadToJob("not-json"))
    }
}
