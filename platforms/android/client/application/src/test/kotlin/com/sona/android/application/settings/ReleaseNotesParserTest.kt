package com.sona.android.application.settings

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ReleaseNotesParserTest {
    @Test
    fun `parses nightly metadata comments, strips full changelog, and keeps clean body`() {
        val raw = """
            <!-- sona-nightly: from=1111111 to=2222222 to_build=42 -->

            ### Features
            - Add **modern** updater (`AppUpdateCoordinator`) (#625)

            **Full Changelog**: https://github.com/AirSodaz/sona/compare/1111111...2222222
        """.trimIndent()

        val parsed = ReleaseNotesParser.parseReleaseNotesMetadata(raw)

        assertEquals("1111111", parsed.meta.fromSha)
        assertEquals("2222222", parsed.meta.toSha)
        assertEquals(42, parsed.meta.toBuild)
        assertEquals("https://github.com/AirSodaz/sona/compare/1111111...2222222", parsed.meta.compareUrl)
        assertEquals(
            "### Features\n- Add **modern** updater (`AppUpdateCoordinator`) (#625)",
            parsed.cleanBody,
        )
    }

    @Test
    fun `filters exact CI placeholder release notes without dropping real prose`() {
        assertNull(ReleaseNotesParser.sanitizeReleaseNotes("See release page for details."))
        assertNull(ReleaseNotesParser.sanitizeReleaseNotes("Nightly build 0.10.13-nightly.42"))
        assertNull(ReleaseNotesParser.sanitizeReleaseNotes("Sona v0.10.13"))
        assertNull(ReleaseNotesParser.sanitizeReleaseNotes("Automated nightly build from commit abcdef1"))
        assertNull(ReleaseNotesParser.sanitizeReleaseNotes("(first nightly build, or previous nightly commit no longer reachable)"))
        assertNull(ReleaseNotesParser.prepareReleaseNotesForStorage("See release page for details"))

        // Real prose starting with "Nightly build " or "Sona v" must NOT be filtered out.
        assertEquals(
            "Nightly build improvements for Android 15.",
            ReleaseNotesParser.sanitizeReleaseNotes("Nightly build improvements for Android 15."),
        )
        assertEquals(
            "Sona v0.10.14 fixes audio recording on Pixel 9.",
            ReleaseNotesParser.sanitizeReleaseNotes("Sona v0.10.14 fixes audio recording on Pixel 9."),
        )

        val rawWithComment = "<!-- sona-nightly: from=aaaaaaa to=bbbbbbb -->\n\n### Bug Fixes\n- Fix crash (#12)"
        assertEquals(rawWithComment, ReleaseNotesParser.prepareReleaseNotesForStorage(rawWithComment))
    }

    @Test
    fun `compare url validation rejects userinfo, non-default ports, queries, and fragments`() {
        assertTrue(
            ReleaseNotesParser.isSafeGithubCompareUrl(
                "https://github.com/AirSodaz/sona/compare/1111111...2222222",
            ),
        )
        assertFalse(
            ReleaseNotesParser.isSafeGithubCompareUrl(
                "https://attacker@github.com/AirSodaz/sona/compare/1111111...2222222",
            ),
        )
        assertFalse(
            ReleaseNotesParser.isSafeGithubCompareUrl(
                "https://github.com:8443/AirSodaz/sona/compare/1111111...2222222",
            ),
        )
        assertFalse(
            ReleaseNotesParser.isSafeGithubCompareUrl(
                "https://github.com/AirSodaz/sona/compare/1111111...2222222?w=1",
            ),
        )
        assertFalse(
            ReleaseNotesParser.isSafeGithubCompareUrl(
                "https://github.com/AirSodaz/sona/compare/1111111...2222222#diff",
            ),
        )
    }

    @Test
    fun `comment-only nightly notes have null cleanBody while keeping compareUrl and toSha commit fallback`() {
        val commentOnly = "<!-- sona-nightly: from=1111111 to=2222222 to_build=42 -->\n\n" +
            "**Full Changelog**: https://github.com/AirSodaz/sona/compare/1111111...2222222"
        val parsed = ReleaseNotesParser.parseReleaseNotesMetadata(commentOnly)
        assertNull(parsed.cleanBody)
        assertEquals("https://github.com/AirSodaz/sona/compare/1111111...2222222", parsed.meta.compareUrl)

        val toShaOnly = ReleaseNotesParser.resolveReleaseCompareInfo(
            channel = AppUpdateChannel.NIGHTLY,
            targetVersion = "0.10.13-nightly.42",
            body = "<!-- sona-nightly: to=2222222 to_build=42 -->",
            baselineCommitSha = null,
            baselineBuildNumber = "40",
        )
        assertTrue(toShaOnly.isSkipped)
        assertFalse(toShaOnly.isCompareUrl)
        assertEquals("https://github.com/AirSodaz/sona/commit/2222222", toShaOnly.url)
    }

    @Test
    fun `detects skipped nightly builds via commit sha and builds full compare url`() {
        val body = """
            <!-- sona-nightly: from=bbbbbbb to=ccccccc to_build=45 -->

            ### Features
            - New sheet (#100)
        """.trimIndent()

        val skipped = ReleaseNotesParser.resolveReleaseCompareInfo(
            channel = AppUpdateChannel.NIGHTLY,
            targetVersion = "0.10.13-nightly.45",
            body = body,
            baselineCommitSha = "aaaaaaa1234",
            baselineBuildNumber = "40",
        )
        assertTrue(skipped.isSkipped)
        assertTrue(skipped.isCompareUrl)
        assertEquals("https://github.com/AirSodaz/sona/compare/aaaaaaa...ccccccc", skipped.url)

        val contiguous = ReleaseNotesParser.resolveReleaseCompareInfo(
            channel = AppUpdateChannel.NIGHTLY,
            targetVersion = "0.10.13-nightly.45",
            body = body,
            baselineCommitSha = "bbbbbbb9999",
            baselineBuildNumber = "44",
        )
        assertFalse(contiguous.isSkipped)
        assertTrue(contiguous.isCompareUrl)
        assertEquals("https://github.com/AirSodaz/sona/compare/bbbbbbb...ccccccc", contiguous.url)
    }

    @Test
    fun `stable channel resolves version release tag url safely`() {
        val info = ReleaseNotesParser.resolveReleaseCompareInfo(
            channel = AppUpdateChannel.STABLE,
            targetVersion = "0.10.14",
            body = "### Features\n- Something",
        )
        assertFalse(info.isSkipped)
        assertFalse(info.isCompareUrl)
        assertEquals("https://github.com/AirSodaz/sona/releases/tag/v0.10.14", info.url)
    }

    @Test
    fun `parses markdown sections, fenced code blocks, and classifies headings`() {
        val markdown = """
            ### Breaking Changes
            - Drop legacy flag

            ### Features
            - Support offline staged recovery (#625)

            ### Bug Fixes
            - Fix notification ID collision

            ### Performance
            - Avoid redundant allocations

            ### Other Changes
            - Update dependencies
            - Refresh docs

            ```bash
            pnpm run verify:android-client
            ```
        """.trimIndent()

        val sections = ReleaseNotesParser.parseMarkdownSections(markdown)
        assertEquals(5, sections.size)
        assertEquals(ReleaseNotesSectionKind.BREAKING, sections[0].kind)
        assertEquals(ReleaseNotesSectionKind.FEATURES, sections[1].kind)
        assertEquals(ReleaseNotesSectionKind.FIXES, sections[2].kind)
        assertEquals(ReleaseNotesSectionKind.PERFORMANCE, sections[3].kind)
        assertEquals(ReleaseNotesSectionKind.OTHER, sections[4].kind)
        assertEquals(3, sections[4].itemCount)
        val codeBlock = sections[4].blocks.filterIsInstance<ReleaseNotesBlock.CodeBlock>().singleOrNull()
        assertNotNull(codeBlock)
        assertEquals("pnpm run verify:android-client", codeBlock?.code)
    }

    @Test
    fun `parses inline bold, code, balanced-paren https links, rejects javascript urls, and links PRs`() {
        val tokens = ReleaseNotesParser.parseInlineTokens(
            "See **docs** in `AppUpdate.kt` [Wiki](https://en.wikipedia.org/wiki/Android_(operating_system)) " +
                "[Bad](javascript:alert(1)) (#622)",
        )
        assertEquals(
            listOf(
                ReleaseNotesInline.Text("See "),
                ReleaseNotesInline.Bold("docs"),
                ReleaseNotesInline.Text(" in "),
                ReleaseNotesInline.Code("AppUpdate.kt"),
                ReleaseNotesInline.Text(" "),
                ReleaseNotesInline.Link(
                    label = "Wiki",
                    url = "https://en.wikipedia.org/wiki/Android_(operating_system)",
                ),
                ReleaseNotesInline.Text(" "),
                ReleaseNotesInline.Text("Bad"),
                ReleaseNotesInline.Text(" "),
                ReleaseNotesInline.PrLink(
                    number = "622",
                    url = "https://github.com/AirSodaz/sona/pull/622",
                ),
            ),
            tokens,
        )
    }

    @Test
    fun `splits leading conventional commit scopes and detects canonical headings`() {
        assertEquals(
            "desktop" to "add in-app release notes (#622)",
            ReleaseNotesParser.splitLeadingScope("**desktop:** add in-app release notes (#622)"),
        )
        assertEquals(
            "sqlite,history" to "skip out-of-scope sync",
            ReleaseNotesParser.splitLeadingScope("**sqlite,history**: skip out-of-scope sync"),
        )
        assertEquals(
            null to "Keep **inline bold** intact",
            ReleaseNotesParser.splitLeadingScope("Keep **inline bold** intact"),
        )

        assertTrue(ReleaseNotesParser.isCanonicalSectionHeading("Breaking Changes", ReleaseNotesSectionKind.BREAKING))
        assertTrue(ReleaseNotesParser.isCanonicalSectionHeading("Features", ReleaseNotesSectionKind.FEATURES))
        assertTrue(ReleaseNotesParser.isCanonicalSectionHeading("Bug Fixes", ReleaseNotesSectionKind.FIXES))
        assertTrue(ReleaseNotesParser.isCanonicalSectionHeading("Performance", ReleaseNotesSectionKind.PERFORMANCE))
        assertTrue(ReleaseNotesParser.isCanonicalSectionHeading("Other Changes", ReleaseNotesSectionKind.OTHER))
        assertFalse(ReleaseNotesParser.isCanonicalSectionHeading("Other Platforms Support", ReleaseNotesSectionKind.OTHER))
        assertFalse(ReleaseNotesParser.isCanonicalSectionHeading("Custom Section", ReleaseNotesSectionKind.DEFAULT))
    }

    @Test
    fun `parses grouped PR links and preserves duplicate PR entries`() {
        val tokens = ReleaseNotesParser.parseInlineTokens("Refined UI (#640, #641)")
        assertEquals(
            listOf(
                ReleaseNotesInline.Text("Refined UI "),
                ReleaseNotesInline.Text("("),
                ReleaseNotesInline.PrLink(
                    number = "640",
                    url = "https://github.com/AirSodaz/sona/pull/640",
                    displayText = "#640",
                ),
                ReleaseNotesInline.Text(", "),
                ReleaseNotesInline.PrLink(
                    number = "641",
                    url = "https://github.com/AirSodaz/sona/pull/641",
                    displayText = "#641",
                ),
                ReleaseNotesInline.Text(")"),
            ),
            tokens,
        )
    }
}
