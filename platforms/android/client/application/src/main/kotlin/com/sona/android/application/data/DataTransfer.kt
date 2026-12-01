package com.sona.android.application.data

import com.sona.android.application.recording.TranscriptSegment

enum class TranscriptExportFormat { JSON, TXT, SRT, VTT, MARKDOWN }
enum class TranscriptExportMode { ORIGINAL, TRANSLATION, BILINGUAL }

data class TranscriptExportRequest(
    val segments: List<TranscriptSegment>,
    val format: TranscriptExportFormat,
    val mode: TranscriptExportMode,
    val outputPath: String,
)

data class TranscriptExportResult(val outputPath: String, val bytesWritten: Long)

fun interface TranscriptExportPort {
    suspend fun export(request: TranscriptExportRequest): TranscriptExportResult
}

interface FileTransferPort {
    suspend fun stageImport(sourceUri: String): String
    suspend fun publishExport(stagedPath: String, destinationUri: String)
    suspend fun createExportStagingPath(fileName: String): String
    suspend fun cleanup(path: String)
    suspend fun publishText(text: String, destinationUri: String)
}
