package com.sona.android.adapters.uniffi.library

import com.sona.android.application.library.ProjectFields
import com.sona.android.application.library.ProjectRecord
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class UniffiProjectWorkspaceAdapterTest {
    @Test
    fun `only changes are sent and description can be cleared independently of visuals`() {
        val project = ProjectRecord("p", "Work", "Existing", "📌", "#ac1298", 0, 1, 2)
        val rename = ProjectFields(" Renamed ", "Existing", "📌", "#ac1298").changesFrom(project)
        assertEquals("Renamed", rename.name)
        assertNull(rename.description)
        assertNull(rename.icon)
        assertNull(rename.color)
        val edit = ProjectFields("Work", "", "system:mic", "#4EC39D").changesFrom(project)
        assertNull(edit.name)
        assertEquals("", edit.description)
        assertEquals("system:mic", edit.icon)
        assertEquals("#4EC39D", edit.color)
    }
}
