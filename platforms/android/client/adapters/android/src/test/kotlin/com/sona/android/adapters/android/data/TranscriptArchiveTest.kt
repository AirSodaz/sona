package com.sona.android.adapters.android.data

import java.io.ByteArrayOutputStream
import java.io.File
import java.util.zip.ZipInputStream
import java.util.zip.ZipOutputStream
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TranscriptArchiveTest {
    @Test
    fun `archive preserves Unicode names and staged content and rejects nested paths`() = runTest {
        val source = File.createTempFile("sona-archive", ".txt")
        try {
            source.writeText("Transcript 文字".repeat(8000))
            val archive = ByteArrayOutputStream()
            ZipOutputStream(archive).use { output ->
                for (name in listOf("../unsafe", "..\\unsafe", "", "..")) {
                    assertTrue(runCatching { appendTranscript(output, name, source) }.exceptionOrNull() is IllegalArgumentException)
                }
                appendTranscript(output, "001-会议.txt", source)
                appendTranscript(output, "002-会议.txt", source)
            }
            ZipInputStream(archive.toByteArray().inputStream()).use { input ->
                for (name in listOf("001-会议.txt", "002-会议.txt")) {
                    assertEquals(name, input.nextEntry.name)
                    assertEquals(source.readText(), input.readBytes().decodeToString())
                }
                assertEquals(null, input.nextEntry)
            }
        } finally {
            source.delete()
        }
    }
}
