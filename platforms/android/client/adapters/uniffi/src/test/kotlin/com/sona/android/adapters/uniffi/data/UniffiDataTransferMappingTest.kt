package com.sona.android.adapters.uniffi.data

import com.sona.android.application.data.TranscriptExportFormat
import com.sona.android.application.data.TranscriptExportMode
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.sona_uniffi_bind.FfiExportFormatV1
import uniffi.sona_uniffi_bind.FfiExportModeV1

class UniffiDataTransferMappingTest {
    @Test
    fun `maps every transcript export option`() {
        assertEquals(
            listOf(FfiExportFormatV1.JSON, FfiExportFormatV1.TXT, FfiExportFormatV1.SRT, FfiExportFormatV1.VTT, FfiExportFormatV1.MD),
            TranscriptExportFormat.entries.map { it.toFfi() },
        )
        assertEquals(
            listOf(FfiExportModeV1.ORIGINAL, FfiExportModeV1.TRANSLATION, FfiExportModeV1.BILINGUAL),
            TranscriptExportMode.entries.map { it.toFfi() },
        )
    }
}
