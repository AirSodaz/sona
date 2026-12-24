package com.sona.android.app.feature.settings

import com.sona.android.app.MainDispatcherRule
import com.sona.android.application.library.ProjectFields
import com.sona.android.application.library.ProjectRecord
import com.sona.android.application.library.ProjectWorkspacePort
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.speaker.SpeakerProfilePort
import com.sona.android.application.speaker.SpeakerProfileRecord
import com.sona.android.application.speaker.SpeakerProfileSample
import com.sona.android.application.vocabulary.DictionaryScopeTarget
import com.sona.android.application.vocabulary.DictionaryTermInput
import com.sona.android.application.vocabulary.DictionaryTermTarget
import com.sona.android.application.vocabulary.KnownProjectRef
import com.sona.android.application.vocabulary.PolishCustomPreset
import com.sona.android.application.vocabulary.PolishKeywordSet
import com.sona.android.application.vocabulary.ResolvedVocabularyTerms
import com.sona.android.application.vocabulary.SummaryCustomTemplate
import com.sona.android.application.vocabulary.VocabularyConfigPort
import com.sona.android.application.vocabulary.VocabularySettingsSnapshot
import com.sona.android.application.vocabulary.YamlDictionaryCodec
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class VocabularySettingsViewModelTest {
    @get:Rule
    val mainDispatcherRule = MainDispatcherRule()

    @Test
    fun `manages dictionary terms yaml diagnostics and replacement testing`() =
        runTest(mainDispatcherRule.dispatcher) {
            val vocab = FakeVocabularyConfigPort()
            val workspace = FakeProjectWorkspacePort(
                listOf(ProjectRecord("p1", "Design", "", "", "", 0L, 0L, 0L)),
            )
            val vm = VocabularySettingsViewModel(
                vocab,
                workspace,
                parseDispatcher = mainDispatcherRule.dispatcher,
            )
            advanceUntilIdle()

            vm.addTerm(DictionaryTermInput(text = "Sona", weight = 2.0), DictionaryScopeTarget.Global)
            vm.addTerm(
                DictionaryTermInput(from = "sona", to = "Sona", isReplacement = true),
                DictionaryScopeTarget.Project("p1", "Design"),
            )
            advanceUntilIdle()

            assertEquals(2, vm.state.value.visualTerms.size)
            vm.selectScopeFilter(VocabularyScopeFilter.Project("p1", "Design"))
            assertEquals(1, vm.state.value.visualTerms.size)

            vm.updateReplacementTestScope("p1")
            vm.updateReplacementTestInput("hello sona")
            advanceUntilIdle()
            assertEquals("hello Sona", vm.state.value.replacementTestOutput)

            vm.openYamlEditor()
            vm.updateYamlDraft("broken line")
            assertTrue(vm.state.value.yamlDraftDiagnostics.isNotEmpty())
        }

    @Test
    fun `updates polish presets keyword sets translation language and summary templates`() =
        runTest(mainDispatcherRule.dispatcher) {
            val vocab = FakeVocabularyConfigPort()
            val vm = VocabularySettingsViewModel(
                vocab,
                parseDispatcher = mainDispatcherRule.dispatcher,
            )
            advanceUntilIdle()

            vm.upsertPolishCustomPreset(PolishCustomPreset("p-custom", "Code", "Keep snake_case"))
            vm.selectPolishPreset("p-custom")
            vm.upsertPolishKeywordSet(PolishKeywordSet("kw1", "Core", "UniFFI", enabled = true))
            vm.upsertPolishKeywordSet(PolishKeywordSet("kw2", "Disabled", "Ignored", enabled = false))
            vm.selectTranslationLanguage("ja")
            vm.upsertSummaryCustomTemplate(SummaryCustomTemplate("tpl-1", "Brief", "3 bullets"))
            vm.selectSummaryTemplate("tpl-1")
            vm.setSummaryEnabled(false)
            advanceUntilIdle()

            val settings = vm.state.value.settings
            assertEquals("p-custom", settings.polishPresetId)
            assertEquals("UniFFI", settings.combinedPolishKeywords())
            assertFalse(settings.polishKeywordSets.first { it.id == "kw2" }.enabled)
            assertEquals("ja", settings.translationLanguage)
            assertEquals("tpl-1", settings.summaryTemplateId)
            assertFalse(settings.summaryEnabled)
        }

    @Test
    fun `importSpeakerSample deletes orphaned sample file when profile disappears`() =
        runTest(mainDispatcherRule.dispatcher) {
            val deleted = mutableListOf<Pair<String, String>>()
            val speakerPort = object : SpeakerProfilePort {
                private val state = MutableStateFlow<List<SpeakerProfileRecord>>(emptyList())
                override val profiles: Flow<List<SpeakerProfileRecord>> = state
                override suspend fun load(): List<SpeakerProfileRecord> = state.value
                override suspend fun save(profiles: List<SpeakerProfileRecord>) {
                    state.value = profiles
                }
                override suspend fun importSample(
                    profileId: String,
                    sourceLocator: String,
                    sourceName: String?,
                ): SpeakerProfileSample = SpeakerProfileSample("s1", "/tmp/s1.wav", "clip.wav", 6.0f)

                override suspend fun enrollSampleFromRecording(
                    profileId: String,
                    sourceAudioPath: String,
                    startSeconds: Double,
                    endSeconds: Double,
                    sourceName: String?,
                ): SpeakerProfileSample = error("unused")

                override suspend fun deleteSampleFile(profileId: String, sampleId: String) {
                    deleted += profileId to sampleId
                }
            }
            val vm = VocabularySettingsViewModel(
                FakeVocabularyConfigPort(),
                parseDispatcher = mainDispatcherRule.dispatcher,
                speakerProfiles = speakerPort,
            )
            advanceUntilIdle()

            vm.importSpeakerSample("deleted-profile", "content://audio/1", "clip.wav")
            advanceUntilIdle()

            assertEquals(listOf("deleted-profile" to "s1"), deleted)
            assertTrue(vm.state.value.errorMessage != null)
        }
}

private class FakeVocabularyConfigPort : VocabularyConfigPort {
    private val state = MutableStateFlow(VocabularySettingsSnapshot())
    override val settings: Flow<VocabularySettingsSnapshot> = state

    override suspend fun currentSettings(): VocabularySettingsSnapshot = state.value

    override suspend fun updateDictionaryContent(content: String, knownProjects: List<KnownProjectRef>) {
        val parsed = YamlDictionaryCodec.parse(content, knownProjects)
        state.value = state.value.copy(
            dictionaryContent = content,
            hotwordSets = YamlDictionaryCodec.toHotwordSets(parsed),
            textReplacementSets = YamlDictionaryCodec.toTextReplacementSets(parsed),
        )
    }

    override suspend fun addDictionaryTerm(
        input: DictionaryTermInput,
        scope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef>,
    ) {
        updateDictionaryContent(
            YamlDictionaryCodec.addTerm(state.value.dictionaryContent, input, scope, knownProjects),
            knownProjects,
        )
    }

    override suspend fun updateDictionaryTerm(
        oldTarget: DictionaryTermTarget,
        newInput: DictionaryTermInput,
        scope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef>,
    ) {
        updateDictionaryContent(
            YamlDictionaryCodec.updateTerm(state.value.dictionaryContent, oldTarget, newInput, scope, knownProjects),
            knownProjects,
        )
    }

    override suspend fun removeDictionaryTerm(
        target: DictionaryTermTarget,
        scope: DictionaryScopeTarget,
        knownProjects: List<KnownProjectRef>,
    ) {
        updateDictionaryContent(
            YamlDictionaryCodec.removeTerm(state.value.dictionaryContent, target, scope, knownProjects),
            knownProjects,
        )
    }

    override suspend fun savePolishPresetId(presetId: String) {
        state.value = state.value.copy(polishPresetId = presetId)
    }

    override suspend fun upsertPolishCustomPreset(preset: PolishCustomPreset) {
        state.value = state.value.copy(
            polishCustomPresets = state.value.polishCustomPresets.filterNot { it.id == preset.id } + preset,
        )
    }

    override suspend fun deletePolishCustomPreset(id: String) {
        state.value = state.value.copy(
            polishCustomPresets = state.value.polishCustomPresets.filterNot { it.id == id },
        )
    }

    override suspend fun upsertPolishKeywordSet(keywordSet: PolishKeywordSet) {
        state.value = state.value.copy(
            polishKeywordSets = state.value.polishKeywordSets.filterNot { it.id == keywordSet.id } + keywordSet,
        )
    }

    override suspend fun deletePolishKeywordSet(id: String) {
        state.value = state.value.copy(
            polishKeywordSets = state.value.polishKeywordSets.filterNot { it.id == id },
        )
    }

    override suspend fun saveTranslationLanguage(languageCode: String) {
        state.value = state.value.copy(translationLanguage = languageCode)
    }

    override suspend fun saveSummaryEnabled(enabled: Boolean) {
        state.value = state.value.copy(summaryEnabled = enabled)
    }

    override suspend fun saveSummaryTemplateId(templateId: String) {
        state.value = state.value.copy(summaryTemplateId = templateId)
    }

    override suspend fun upsertSummaryCustomTemplate(template: SummaryCustomTemplate) {
        state.value = state.value.copy(
            summaryCustomTemplates = state.value.summaryCustomTemplates.filterNot { it.id == template.id } + template,
        )
    }

    override suspend fun deleteSummaryCustomTemplate(id: String) {
        state.value = state.value.copy(
            summaryCustomTemplates = state.value.summaryCustomTemplates.filterNot { it.id == id },
        )
    }

    override suspend fun resolveTermsForProject(projectId: String?, projectName: String?): ResolvedVocabularyTerms {
        val parsed = YamlDictionaryCodec.parse(state.value.dictionaryContent)
        return YamlDictionaryCodec.getTermsForProject(parsed, projectId, projectName)
    }

    override suspend fun testTextReplacements(text: String, projectId: String?, projectName: String?): String {
        val rules = resolveTermsForProject(projectId, projectName).replacementRuleSets.flatMap { it.rules }
        var out = text
        rules.forEach { out = out.replace(it.from, it.to) }
        return out
    }

    override suspend fun applyTextReplacementsToSegments(
        segments: List<TranscriptSegment>,
        projectId: String?,
        projectName: String?,
    ): List<TranscriptSegment> = segments
}

private class FakeProjectWorkspacePort(
    private val items: List<ProjectRecord>,
) : ProjectWorkspacePort {
    override suspend fun listProjects(): List<ProjectRecord> = items
    override suspend fun createProject(request: ProjectFields): ProjectRecord = items.first()
    override suspend fun updateProject(original: ProjectRecord, request: ProjectFields): ProjectRecord? = null
    override suspend fun reorderProjects(projectIds: List<String>): List<ProjectRecord> = error("Unexpected reorder")
    override suspend fun deleteProject(projectId: String) {}
}
