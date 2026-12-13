package com.sona.android.adapters.uniffi.library

import com.sona.android.application.library.SpeakerChange
import com.sona.android.application.library.SpeakerFilter
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.sona_uniffi_bind.FfiSpeakerChangeV1
import uniffi.sona_uniffi_bind.FfiSpeakerFilterV1

class UniffiSpeakerMappingTest {
    @Test
    fun `speaker changes keep segment group and profile identities distinct`() {
        assertEquals(FfiSpeakerFilterV1.entries.map { it.name }.toSet(), SpeakerFilter.entries.map { it.name }.toSet())
        assertEquals(FfiSpeakerChangeV1.AssignProfile("g", "p"), SpeakerChange.AssignProfile("g", "p").toFfi())
        assertEquals(FfiSpeakerChangeV1.LabelGroup("g", "A"), SpeakerChange.LabelGroup("g", "A").toFfi())
        assertEquals(FfiSpeakerChangeV1.JoinGroup("s", "g"), SpeakerChange.JoinGroup("s", "g").toFfi())
        assertEquals(FfiSpeakerChangeV1.AssignSegmentProfile("s", "p"), SpeakerChange.AssignSegmentProfile("s", "p").toFfi())
        assertEquals(FfiSpeakerChangeV1.NewGroup("s", "A"), SpeakerChange.NewGroup("s", "A").toFfi())
        assertEquals(FfiSpeakerChangeV1.Clear("s"), SpeakerChange.Clear("s").toFfi())
        assertEquals(FfiSpeakerChangeV1.Confirm("g"), SpeakerChange.Confirm("g").toFfi())
        assertEquals(FfiSpeakerChangeV1.Reset("g"), SpeakerChange.Reset("g").toFfi())
    }
}
