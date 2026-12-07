package com.sona.android.adapters.uniffi.vocabulary

import com.sona.android.adapters.uniffi.config.UniffiAppConfigBindings
import com.sona.android.adapters.uniffi.config.UniffiAppConfigStore
import com.sona.android.application.vocabulary.DictionaryScopeTarget
import com.sona.android.application.vocabulary.DictionaryTermInput
import com.sona.android.application.vocabulary.KnownProjectRef
import com.sona.android.application.vocabulary.PolishCustomPreset
import com.sona.android.application.vocabulary.PolishKeywordSet
import com.sona.android.application.vocabulary.SummaryCustomTemplate
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.sona_uniffi_bind.FfiTranscriptSegment

class UniffiVocabularyConfigAdapterTest {

    @Test
    fun `syncs dictionary yaml with hotwordSets and textReplacementSets and resolves project terms`() =
        runTest {
            var storedJson: String? = null
            var syncCount = 0
            val store = UniffiAppConfigStore(
                appDataDir = "/data/test",
                onLocalChange = { syncCount += 1 },
                bindings = object : UniffiAppConfigBindings {
                    override fun loadConfigJson(appDataDir: String): String? = storedJson
                    override fun saveConfigJson(appDataDir: String, configJson: String) {
                        storedJson = configJson
                    }
                },
            )
            var lastRulesJson = ""
            val adapter = UniffiVocabularyConfigAdapter(
                appConfigStore = store,
                bindings = object : UniffiVocabularyBindings {
                    override fun applyTextReplacements(text: String, ruleSetsJson: String): String {
                        lastRulesJson = ruleSetsJson
                        return text.replace("sona", "Sona")
                    }

                    override fun applyTextReplacementsToSegments(
                        segments: List<FfiTranscriptSegment>,
                        ruleSetsJson: String,
                    ): List<FfiTranscriptSegment> = segments.map {
                        it.copy(text = applyTextReplacements(it.text, ruleSetsJson))
                    }
                },
            )

            adapter.addDictionaryTerm(
                input = DictionaryTermInput(text = "DeepSeek", weight = 2.0),
                scope = DictionaryScopeTarget.Global,
            )
            adapter.addDictionaryTerm(
                input = DictionaryTermInput(from = "sona", to = "Sona", isReplacement = true),
                scope = DictionaryScopeTarget.Project("proj-1", "Client"),
                knownProjects = listOf(KnownProjectRef("proj-1", "Client")),
            )

            val resolvedGlobal = adapter.resolveTermsForProject(projectId = null)
            assertEquals(listOf("DeepSeek :2.0"), resolvedGlobal.hotwords)
            assertTrue(resolvedGlobal.replacementRuleSets.isEmpty())

            val resolvedProject = adapter.resolveTermsForProject(projectId = "proj-1")
            assertEquals(listOf("DeepSeek :2.0", "Sona"), resolvedProject.hotwords)
            assertEquals(1, resolvedProject.replacementRuleSets.size)

            val replaced = adapter.testTextReplacements("hello sona", projectId = "proj-1")
            assertEquals("hello Sona", replaced)
            assertTrue(lastRulesJson.contains("\"from\":\"sona\""))

            val root = Json.parseToJsonElement(storedJson!!).jsonObject
            assertEquals(
                "DeepSeek :2.0",
                root["hotwordSets"]!!.jsonArray.first().jsonObject["rules"]!!.jsonArray.first()
                    .jsonObject["text"]!!.jsonPrimitive.content,
            )
            assertTrue(syncCount >= 2)
        }

    @Test
    fun `persists polish presets keyword sets translation language and summary templates`() =
        runTest {
            var storedJson: String? = null
            val store = UniffiAppConfigStore(
                appDataDir = "/data/test",
                onLocalChange = {},
                bindings = object : UniffiAppConfigBindings {
                    override fun loadConfigJson(appDataDir: String): String? = storedJson
                    override fun saveConfigJson(appDataDir: String, configJson: String) {
                        storedJson = configJson
                    }
                },
            )
            val adapter = UniffiVocabularyConfigAdapter(store)

            adapter.upsertPolishCustomPreset(PolishCustomPreset("preset-dev", "Dev", "Keep identifiers"))
            adapter.savePolishPresetId("preset-dev")
            adapter.upsertPolishKeywordSet(PolishKeywordSet("kw-1", "Rust", "UniFFI, Cargo", enabled = true))
            adapter.upsertPolishKeywordSet(PolishKeywordSet("kw-2", "Disabled", "SecretTerm", enabled = false))
            adapter.saveTranslationLanguage("ja")
            adapter.upsertSummaryCustomTemplate(SummaryCustomTemplate("tpl-1", "Daily", "Bullets only"))
            adapter.saveSummaryTemplateId("tpl-1")
            adapter.saveSummaryEnabled(false)

            val snapshot = adapter.settings.first()
            assertEquals("preset-dev", snapshot.polishPresetId)
            assertEquals("Dev", snapshot.resolvePolishPreset().name)
            assertEquals("ja", snapshot.translationLanguage)
            assertEquals("tpl-1", snapshot.summaryTemplateId)
            assertEquals("Bullets only", snapshot.resolveSummaryTemplate().instructions)
            assertFalse(snapshot.summaryEnabled)
            assertEquals("UniFFI, Cargo", snapshot.combinedPolishKeywords())
            assertFalse(snapshot.polishKeywordSets.first { it.id == "kw-2" }.enabled)
            val root = Json.parseToJsonElement(storedJson!!).jsonObject
            assertFalse(
                root["polishKeywordSets"]!!.jsonArray
                    .first { it.jsonObject["id"]!!.jsonPrimitive.content == "kw-2" }
                    .jsonObject["enabled"]!!.jsonPrimitive.content.toBoolean(),
            )
        }
}
