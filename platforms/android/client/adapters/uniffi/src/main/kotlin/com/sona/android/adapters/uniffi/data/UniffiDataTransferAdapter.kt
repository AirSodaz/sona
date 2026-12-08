package com.sona.android.adapters.uniffi.data

import com.sona.android.adapters.uniffi.recording.toFfi
import com.sona.android.application.data.TranscriptExportFormat
import com.sona.android.application.data.TranscriptExportMode
import com.sona.android.application.data.TranscriptExportPort
import com.sona.android.application.data.TranscriptExportRequest
import com.sona.android.application.data.TranscriptExportResult
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.sona_uniffi_bind.FfiExportFormatV1
import uniffi.sona_uniffi_bind.FfiExportModeV1
import uniffi.sona_uniffi_bind.FfiExportTranscriptFileRequestV1
import uniffi.sona_uniffi_bind.exportTranscriptFileV1

class UniffiTranscriptExportAdapter(
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
) : TranscriptExportPort {
    override suspend fun export(request: TranscriptExportRequest): TranscriptExportResult {
        require(request.outputPath.isNotBlank()) { "Export output path must not be blank." }
        val result = withContext(ioDispatcher) {
            exportTranscriptFileV1(
                FfiExportTranscriptFileRequestV1(
                    segments = request.segments.map { it.toFfi() },
                    format = request.format.toFfi(),
                    mode = request.mode.toFfi(),
                    outputPath = request.outputPath,
                ),
            )
        }
        return TranscriptExportResult(result.outputPath, result.bytesWritten.toLongChecked("Export size"))
    }
}

internal fun TranscriptExportFormat.toFfi() = when (this) {
    TranscriptExportFormat.JSON -> FfiExportFormatV1.JSON
    TranscriptExportFormat.TXT -> FfiExportFormatV1.TXT
    TranscriptExportFormat.SRT -> FfiExportFormatV1.SRT
    TranscriptExportFormat.VTT -> FfiExportFormatV1.VTT
    TranscriptExportFormat.MARKDOWN -> FfiExportFormatV1.MD
}

internal fun TranscriptExportMode.toFfi() = when (this) {
    TranscriptExportMode.ORIGINAL -> FfiExportModeV1.ORIGINAL
    TranscriptExportMode.TRANSLATION -> FfiExportModeV1.TRANSLATION
    TranscriptExportMode.BILINGUAL -> FfiExportModeV1.BILINGUAL
}

private fun ULong.toLongChecked(label: String): Long {
    require(this <= Long.MAX_VALUE.toULong()) { "$label exceeds the Android Long range." }
    return toLong()
}
