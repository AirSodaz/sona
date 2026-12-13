package com.sona.android.application.data

import com.sona.android.application.library.HistoryItemStatus
import com.sona.android.application.library.HistoryMediaSource
import com.sona.android.application.library.HistoryWorkspacePort
import com.sona.android.application.recording.TranscriptSegment
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext

interface LibraryFileTransferPort : FileTransferPort {
    suspend fun publishAudio(source: HistoryMediaSource, destinationUri: String)
    suspend fun publishArchive(destinationUri: String, write: suspend (ArchiveWriter) -> Unit)
}

fun interface ArchiveWriter {
    suspend fun append(name: String, stagedPath: String)
}

data class BatchExportResult(val exported: Int, val skipped: Int)

/** Generate one transcript at a time. A failed ZIP write invalidates the whole archive. */
class LibraryExport(
    private val library: HistoryWorkspacePort,
    private val exporter: TranscriptExportPort,
    private val files: LibraryFileTransferPort,
) {
    suspend fun single(
        segments: List<TranscriptSegment>,
        destinationUri: String,
        format: TranscriptExportFormat,
        mode: TranscriptExportMode,
    ) {
        val path = files.createExportStagingPath(transcriptFileName(null, format))
        try {
            exporter.export(TranscriptExportRequest(segments, format, mode, path))
            files.publishExport(path, destinationUri)
        } finally {
            withContext(NonCancellable) { files.cleanup(path) }
        }
    }

    suspend fun selected(
        historyIds: List<String>,
        destinationUri: String,
        format: TranscriptExportFormat,
        mode: TranscriptExportMode,
        onProgress: (Int, Int) -> Unit,
    ): BatchExportResult {
        val ids = historyIds.distinct()
        require(ids.isNotEmpty())
        var exported = 0
        files.publishArchive(destinationUri) { archive ->
            ids.forEachIndexed { index, id ->
                currentCoroutineContext().ensureActive()
                val path = files.createExportStagingPath(transcriptFileName(null, format))
                try {
                    val name = try {
                        val item = checkNotNull(library.loadItem(id))
                        check(item.historyId == id && item.deletedAtEpochMillis == null && item.status == HistoryItemStatus.COMPLETE)
                        val segments = library.loadTranscript(id)
                        check(segments.isNotEmpty())
                        exporter.export(TranscriptExportRequest(segments, format, mode, path))
                        transcriptFileName(item.title, format)
                    } catch (error: CancellationException) {
                        throw error
                    } catch (_: Exception) {
                        return@forEachIndexed
                    }
                    val number = (index + 1).toString().padStart(3, '0')
                    archive.append("$number-$name", path)
                    exported++
                } finally {
                    withContext(NonCancellable) { files.cleanup(path) }
                    onProgress(index + 1, ids.size)
                }
            }
            currentCoroutineContext().ensureActive()
            check(exported > 0) { "No transcripts could be exported" }
        }
        return BatchExportResult(exported, ids.size - exported)
    }
}

fun transcriptFileName(title: String?, format: TranscriptExportFormat): String {
    val sanitized = title.orEmpty()
        .trim()
        .replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_")
        .replace(Regex("\\s+"), " ")
        .trim('.', ' ')
        .take(120)
    val stem = sanitized.ifBlank { "sona-transcript" }
    val extension = when (format) {
        TranscriptExportFormat.JSON -> "json"
        TranscriptExportFormat.TXT -> "txt"
        TranscriptExportFormat.SRT -> "srt"
        TranscriptExportFormat.VTT -> "vtt"
        TranscriptExportFormat.MARKDOWN -> "md"
    }
    return "$stem.$extension"
}
