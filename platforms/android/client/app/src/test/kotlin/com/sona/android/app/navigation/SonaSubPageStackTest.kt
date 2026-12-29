package com.sona.android.app.navigation

import com.sona.android.app.feature.settings.SettingsSection
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SonaSubPageStackTest {

    @Test
    fun `sub-page encode and decode round-trips library details and settings sections`() {
        val library = SonaSubPage.LibraryDetail("hist:2026/12-29 id")
        assertEquals(library, SonaSubPage.decode(library.encode()))

        for (section in SettingsSection.entries) {
            val page = SonaSubPage.SettingsDetail(section)
            assertEquals(page, SonaSubPage.decode(page.encode()))
        }

        assertNull(SonaSubPage.decode(""))
        assertNull(SonaSubPage.decode("library:"))
        assertNull(SonaSubPage.decode("library:   "))
        assertNull(SonaSubPage.decode("settings:unknown"))
        assertNull(SonaSubPage.decode("other:foo"))
    }

    @Test
    fun `stack policy pushes, deduplicates consecutive top, and pops back along cross-module path`() {
        val detail = SonaSubPage.LibraryDetail("rec-1")
        val llm = SonaSubPage.SettingsDetail(SettingsSection.LLM)
        val vocab = SonaSubPage.SettingsDetail(SettingsSection.VOCABULARY)

        val step1 = SonaSubPageStackPolicy.push(emptyList(), detail)
        assertEquals(listOf(detail), step1)

        // Double-tap on same item does not push a duplicate layer
        assertEquals(step1, SonaSubPageStackPolicy.push(step1, detail))

        // Jumping from Library detail -> Settings LLM -> Settings Vocabulary preserves full back chain
        val step2 = SonaSubPageStackPolicy.push(step1, llm)
        val step3 = SonaSubPageStackPolicy.push(step2, vocab)
        assertEquals(listOf(detail, llm, vocab), step3)

        // Encoded saveable state round-trips entire mixed stack
        val restored = SonaSubPageStackPolicy.decodeAll(SonaSubPageStackPolicy.encodeAll(step3))
        assertEquals(step3, restored)

        // Popping returns step-by-step directly to the originating Library detail, then root shell
        assertEquals(listOf(detail, llm), SonaSubPageStackPolicy.pop(step3))
        assertEquals(listOf(detail), SonaSubPageStackPolicy.pop(step2))
        assertEquals(emptyList<SonaSubPage>(), SonaSubPageStackPolicy.pop(step1))
        assertEquals(emptyList<SonaSubPage>(), SonaSubPageStackPolicy.pop(emptyList()))
    }

    @Test
    fun `stack policy reset replaces existing entries`() {
        val initial = listOf(
            SonaSubPage.LibraryDetail("rec-1"),
            SonaSubPage.SettingsDetail(SettingsSection.LOCAL_MODELS),
        )
        val replacement = SonaSubPage.SettingsDetail(SettingsSection.ABOUT)

        assertEquals(
            listOf(replacement),
            SonaSubPageStackPolicy.push(initial, replacement, resetStack = true),
        )
    }

    @Test
    fun `two-pane reconciliation promotes settings-only stack when on settings tab and preserves library stacks`() {
        val settingsOnlyStack = listOf(
            SonaSubPage.SettingsDetail(SettingsSection.LOCAL_MODELS),
            SonaSubPage.SettingsDetail(SettingsSection.VOCABULARY),
        )
        val promoted = SonaSubPageStackPolicy.reconcileForTwoPane(
            stack = settingsOnlyStack,
            activeRootTab = SonaDestination.SETTINGS,
        )
        assertEquals(emptyList<SonaSubPage>(), promoted.remainingStack)
        assertEquals(SettingsSection.VOCABULARY, promoted.promotedSettingsSection)

        // Settings sub-page pushed from Library root stays on stack so back returns to Library
        val fromLibrary = SonaSubPageStackPolicy.reconcileForTwoPane(
            stack = listOf(SonaSubPage.SettingsDetail(SettingsSection.SYNC)),
            activeRootTab = SonaDestination.LIBRARY,
        )
        assertEquals(listOf(SonaSubPage.SettingsDetail(SettingsSection.SYNC)), fromLibrary.remainingStack)
        assertNull(fromLibrary.promotedSettingsSection)

        // Mixed LibraryDetail -> SettingsDetail stack stays intact
        val mixedStack = listOf(
            SonaSubPage.LibraryDetail("rec-42"),
            SonaSubPage.SettingsDetail(SettingsSection.LLM),
        )
        val mixedResult = SonaSubPageStackPolicy.reconcileForTwoPane(
            stack = mixedStack,
            activeRootTab = SonaDestination.SETTINGS,
        )
        assertEquals(mixedStack, mixedResult.remainingStack)
        assertNull(mixedResult.promotedSettingsSection)

        // Empty stack stays empty without promoting a section
        val emptyResult = SonaSubPageStackPolicy.reconcileForTwoPane(
            stack = emptyList(),
            activeRootTab = SonaDestination.SETTINGS,
        )
        assertEquals(emptyList<SonaSubPage>(), emptyResult.remainingStack)
        assertNull(emptyResult.promotedSettingsSection)
    }

    @Test
    fun `push deduplicates an earlier identical library detail and popIfTop guards concurrent pushes`() {
        val rec1 = SonaSubPage.LibraryDetail("rec-1")
        val rec2 = SonaSubPage.LibraryDetail("rec-2")
        val llm = SonaSubPage.SettingsDetail(SettingsSection.LLM)

        // Re-opening rec-1 from LibraryDetail(rec-1) -> SettingsDetail(LLM) moves rec-1 to top once
        val stack = listOf(rec1, llm)
        assertEquals(listOf(llm, rec1), SonaSubPageStackPolicy.push(stack, rec1))

        // Opening a different record still stacks cleanly
        assertEquals(listOf(rec1, rec2), SonaSubPageStackPolicy.push(listOf(rec1), rec2))

        // popIfTop pops only when expectedTop is still at the top
        assertEquals(listOf(rec1), SonaSubPageStackPolicy.popIfTop(listOf(rec1, llm), llm))
        assertNull(SonaSubPageStackPolicy.popIfTop(listOf(rec1, llm, rec2), llm))
        assertNull(SonaSubPageStackPolicy.popIfTop(emptyList(), rec1))
    }
}
