package com.sona.android.application.vocabulary

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class YamlDictionaryCodecTest {

    @Test
    fun parsesGlobalAndProjectTermsIncludingWeightsAndReplacements() {
        val yaml = """
            # Global
            - Sona :2.0
            - 苦伯内提斯 -> Kubernetes
            - api => API

            projects:
              Voice Typing (id:voice-typing):
                - Compose
                - m3 => Material 3
              Architecture (id:proj-1):
                - UniFFI :1.5
                - rust => Rust
        """.trimIndent()

        val parsed = YamlDictionaryCodec.parse(
            content = yaml,
            knownProjects = listOf(KnownProjectRef(id = "proj-1", name = "Architecture")),
        )

        assertEquals(3, parsed.globalTerms.size)
        assertEquals("Sona :2.0", parsed.globalTerms[0].text)
        assertEquals("Sona" to 2.0, YamlDictionaryCodec.extractHotwordWeight(parsed.globalTerms[0].text))
        assertTrue(parsed.globalTerms[1].isReplacement)
        assertEquals("苦伯内提斯", parsed.globalTerms[1].from)
        assertEquals("Kubernetes", parsed.globalTerms[1].to)
        assertEquals("api", parsed.globalTerms[2].from)
        assertEquals("API", parsed.globalTerms[2].to)

        assertEquals(2, parsed.projects.size)
        assertEquals(VOICE_TYPING_SCOPE_ID, parsed.projects[0].projectId)
        assertEquals("proj-1", parsed.projects[1].projectId)

        val resolved = YamlDictionaryCodec.getTermsForProject(parsed, projectId = "proj-1")
        assertEquals(
            listOf("Sona :2.0", "Kubernetes", "API", "UniFFI :1.5", "Rust"),
            resolved.hotwords,
        )
        assertEquals(3, resolved.replacementRuleSets.first().rules.size)
    }

    @Test
    fun validatesSyntaxErrorsAndMissingColons() {
        val yaml = """
            not a list item
            projects:
              Broken Project
                - -> broken
        """.trimIndent()

        val diagnostics = YamlDictionaryCodec.validate(yaml)
        assertTrue(diagnostics.any { it.severity == DictionaryDiagnosticSeverity.ERROR && it.line == 1 })
        assertTrue(diagnostics.any { it.severity == DictionaryDiagnosticSeverity.ERROR && it.line == 3 })
        assertTrue(diagnostics.any { it.severity == DictionaryDiagnosticSeverity.ERROR && it.line == 4 })
    }

    @Test
    fun addsUpdatesAndRemovesTermsAcrossScopes() {
        var yaml = YamlDictionaryCodec.addTerm(
            content = "",
            input = DictionaryTermInput(text = "Sona", weight = 2.5),
            scope = DictionaryScopeTarget.Global,
        )
        yaml = YamlDictionaryCodec.addTerm(
            content = yaml,
            input = DictionaryTermInput(from = "gpt", to = "GPT", isReplacement = true),
            scope = DictionaryScopeTarget.Project(id = "p1", name = "Mobile"),
        )

        var parsed = YamlDictionaryCodec.parse(yaml)
        assertEquals(listOf("Sona :2.5"), parsed.globalTerms.map { it.text })
        assertEquals("Mobile", parsed.projects.single().projectName)

        yaml = YamlDictionaryCodec.removeTerm(
            content = yaml,
            target = DictionaryTermTarget(from = "gpt", to = "GPT", isReplacement = true),
            scope = DictionaryScopeTarget.Project(id = "p1", name = "Mobile"),
        )
        parsed = YamlDictionaryCodec.parse(yaml)
        assertTrue(parsed.projects.isEmpty())
    }

    @Test
    fun preservesCommentsOnMutationAndRecognizesLocaleVoiceTypingHeaders() {
        val initial = """
            # Keep this comment
            - Sona :2.0

            projects:
              語音輸入:
                - Whisper
              InvalidHeaderWithoutColon
        """.trimIndent()

        val parsed = YamlDictionaryCodec.parse(initial)
        assertEquals(1, parsed.projects.size)
        assertEquals(VOICE_TYPING_SCOPE_ID, parsed.projects.single().projectId)

        val added = YamlDictionaryCodec.addTerm(
            content = initial,
            input = DictionaryTermInput(text = "DeepSeek"),
            scope = DictionaryScopeTarget.Global,
        )
        assertTrue(added.contains("# Keep this comment"))
        assertTrue(added.contains("- DeepSeek"))
    }

    @Test
    fun normalizesCrlfWeightsMultipleArrowsAndSyncsGlobalTermsPreservingProjects() {
        val crlf = "- localhost:8080\r\n- Sona :2.0\r\n- a -> b -> c\r\nprojects:\r\n  Old Name (id:p1):\r\n    - Whisper\r\n"
        val parsed = YamlDictionaryCodec.parse(crlf)
        assertEquals(listOf("localhost:8080", "Sona :2.0"), parsed.globalTerms.map { it.text })
        assertEquals("localhost:8080" to null, YamlDictionaryCodec.extractHotwordWeight("localhost:8080"))
        assertEquals(listOf("localhost:8080", "Sona"), YamlDictionaryCodec.stripHotwordWeights(listOf("localhost:8080", "Sona :2.0")))

        val diagnostics = YamlDictionaryCodec.validate(crlf)
        assertTrue(diagnostics.any { it.line == 3 && it.severity == DictionaryDiagnosticSeverity.ERROR })

        val formatted = YamlDictionaryCodec.format(
            crlf,
            knownProjects = listOf(KnownProjectRef(id = "p1", name = "Renamed Project")),
        )
        assertTrue(formatted.contains("Renamed Project (id:p1):"))

        val synced = YamlDictionaryCodec.syncGlobalTerms(
            existingContent = formatted,
            hotwordSets = listOf(HotwordRuleSet("unified-hotwords", "Unified", true, listOf(HotwordRule("1", "DeepSeek :1.5")))),
            textReplacementSets = listOf(TextReplacementSet("unified-replacements", "Unified", true, false, listOf(TextReplacementRule("1", "k8s", "Kubernetes")))),
        )
        assertTrue(synced.contains("- DeepSeek :1.5"))
        assertTrue(synced.contains("- k8s -> Kubernetes"))
        assertTrue(synced.contains("Renamed Project (id:p1):"))
        assertTrue(synced.contains("    - Whisper"))
    }
}
