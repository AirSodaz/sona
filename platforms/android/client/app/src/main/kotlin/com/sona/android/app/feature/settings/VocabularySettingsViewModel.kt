package com.sona.android.app.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.sona.android.application.library.ProjectRecord
import com.sona.android.application.library.ProjectWorkspacePort
import com.sona.android.application.speaker.SpeakerProfilePort
import com.sona.android.application.speaker.SpeakerProfileRecord
import java.util.UUID
import com.sona.android.application.vocabulary.DEFAULT_POLISH_PRESET_ID
import com.sona.android.application.vocabulary.DEFAULT_SUMMARY_TEMPLATE_ID
import com.sona.android.application.vocabulary.DEFAULT_TRANSLATION_LANGUAGE
import com.sona.android.application.vocabulary.DictionaryDiagnostic
import com.sona.android.application.vocabulary.DictionaryProjectSection
import com.sona.android.application.vocabulary.DictionaryScopeTarget
import com.sona.android.application.vocabulary.DictionaryTerm
import com.sona.android.application.vocabulary.DictionaryTermInput
import com.sona.android.application.vocabulary.DictionaryTermTarget
import com.sona.android.application.vocabulary.KnownProjectRef
import com.sona.android.application.vocabulary.ParsedYamlDictionary
import com.sona.android.application.vocabulary.PolishCustomPreset
import com.sona.android.application.vocabulary.PolishKeywordSet
import com.sona.android.application.vocabulary.SummaryCustomTemplate
import com.sona.android.application.vocabulary.VOICE_TYPING_SCOPE_ID
import com.sona.android.application.vocabulary.VOICE_TYPING_SCOPE_NAME
import com.sona.android.application.vocabulary.VocabularyConfigPort
import com.sona.android.application.vocabulary.VocabularySettingsSnapshot
import com.sona.android.application.vocabulary.YamlDictionaryCodec
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

sealed interface VocabularyScopeFilter {
    data object All : VocabularyScopeFilter
    data object Global : VocabularyScopeFilter
    data object VoiceTyping : VocabularyScopeFilter
    data class Project(val id: String, val name: String) : VocabularyScopeFilter
}

data class VisualDictionaryTerm(
    val id: String,
    val scope: DictionaryScopeTarget,
    val scopeLabel: String,
    val term: DictionaryTerm,
)

enum class VocabularySubTab {
    DICTIONARY,
    SPEAKERS,
}

data class VocabularySettingsUiState(
    val activeSubTab: VocabularySubTab = VocabularySubTab.DICTIONARY,
    val speakerProfiles: List<SpeakerProfileRecord> = emptyList(),
    val settings: VocabularySettingsSnapshot = VocabularySettingsSnapshot(),
    val projects: List<ProjectRecord> = emptyList(),
    val parsedDictionary: ParsedYamlDictionary = ParsedYamlDictionary(),
    val diagnostics: List<DictionaryDiagnostic> = emptyList(),
    val scopeFilter: VocabularyScopeFilter = VocabularyScopeFilter.All,
    val yamlEditorVisible: Boolean = false,
    val yamlDraft: String = "",
    val yamlDraftDiagnostics: List<DictionaryDiagnostic> = emptyList(),
    val replacementTesterVisible: Boolean = false,
    val replacementTestScopeProjectId: String? = null,
    val replacementTestInput: String = "",
    val replacementTestOutput: String = "",
    val replacementTestRunning: Boolean = false,
    val saving: Boolean = false,
    val errorMessage: String? = null,
) {
    val visualTerms: List<VisualDictionaryTerm>
        get() {
            val all = buildList {
                parsedDictionary.globalTerms.forEachIndexed { idx, term ->
                    add(
                        VisualDictionaryTerm(
                            id = "global-$idx-${term.line}",
                            scope = DictionaryScopeTarget.Global,
                            scopeLabel = "",
                            term = term,
                        ),
                    )
                }
                parsedDictionary.projects.forEachIndexed { sectionIdx, section ->
                    val isVoice = YamlDictionaryCodec.isVoiceTypingScope(
                        section.projectId,
                        section.projectName,
                    )
                    val scope = when {
                        isVoice -> DictionaryScopeTarget.VoiceTyping
                        else -> DictionaryScopeTarget.Project(
                            id = section.projectId.orEmpty(),
                            name = section.projectName,
                        )
                    }
                    section.terms.forEachIndexed { termIdx, term ->
                        add(
                            VisualDictionaryTerm(
                                id = "proj-$sectionIdx-$termIdx-${term.line}",
                                scope = scope,
                                scopeLabel = if (isVoice) VOICE_TYPING_SCOPE_NAME else section.projectName,
                                term = term,
                            ),
                        )
                    }
                }
            }
            return when (val filter = scopeFilter) {
                VocabularyScopeFilter.All -> all
                VocabularyScopeFilter.Global -> all.filter { it.scope is DictionaryScopeTarget.Global }
                VocabularyScopeFilter.VoiceTyping -> all.filter { it.scope is DictionaryScopeTarget.VoiceTyping }
                is VocabularyScopeFilter.Project -> all.filter {
                    val project = it.scope as? DictionaryScopeTarget.Project
                    project != null && project.id == filter.id
                }
            }
        }

    val knownProjectRefs: List<KnownProjectRef>
        get() = projects.map { KnownProjectRef(id = it.id, name = it.name) }
}

data class VocabularySettingsActions(
    val onSelectScopeFilter: (VocabularyScopeFilter) -> Unit = {},
    val onAddTerm: (DictionaryTermInput, DictionaryScopeTarget) -> Unit = { _, _ -> },
    val onUpdateTerm: (DictionaryTermTarget, DictionaryScopeTarget, DictionaryTermInput, DictionaryScopeTarget) -> Unit = { _, _, _, _ -> },
    val onRemoveTerm: (DictionaryTermTarget, DictionaryScopeTarget) -> Unit = { _, _ -> },
    val onOpenYamlEditor: () -> Unit = {},
    val onDismissYamlEditor: () -> Unit = {},
    val onYamlDraftChanged: (String) -> Unit = {},
    val onFormatYamlDraft: () -> Unit = {},
    val onSaveYamlDraft: () -> Unit = {},
    val onOpenReplacementTester: () -> Unit = {},
    val onDismissReplacementTester: () -> Unit = {},
    val onReplacementTestInputChanged: (String) -> Unit = {},
    val onReplacementTestScopeChanged: (String?) -> Unit = {},
    val onRunReplacementTest: () -> Unit = {},
    val onSelectPolishPreset: (String) -> Unit = {},
    val onUpsertPolishCustomPreset: (PolishCustomPreset) -> Unit = {},
    val onDeletePolishCustomPreset: (String) -> Unit = {},
    val onUpsertPolishKeywordSet: (PolishKeywordSet) -> Unit = {},
    val onDeletePolishKeywordSet: (String) -> Unit = {},
    val onSelectTranslationLanguage: (String) -> Unit = {},
    val onSetSummaryEnabled: (Boolean) -> Unit = {},
    val onSelectSummaryTemplate: (String) -> Unit = {},
    val onUpsertSummaryCustomTemplate: (SummaryCustomTemplate) -> Unit = {},
    val onDeleteSummaryCustomTemplate: (String) -> Unit = {},
    val onRefreshProjects: () -> Unit = {},
    val onDismissError: () -> Unit = {},
    val onSelectSubTab: (VocabularySubTab) -> Unit = {},
    val onCreateSpeakerProfile: (name: String, scope: String, projectIds: List<String>) -> Unit = { _, _, _ -> },
    val onToggleSpeakerProfileEnabled: (profileId: String, enabled: Boolean) -> Unit = { _, _ -> },
    val onUpdateSpeakerProfileScope: (profileId: String, scope: String, projectIds: List<String>) -> Unit = { _, _, _ -> },
    val onDeleteSpeakerProfile: (profileId: String) -> Unit = {},
    val onImportSpeakerSample: (profileId: String, sourceLocator: String, sourceName: String?) -> Unit = { _, _, _ -> },
    val onDeleteSpeakerSample: (profileId: String, sampleId: String) -> Unit = { _, _ -> },
)

class VocabularySettingsViewModel(
    private val vocabularyConfig: VocabularyConfigPort,
    private val projectWorkspace: ProjectWorkspacePort? = null,
    deferInitialLoad: Boolean = false,
    private val parseDispatcher: CoroutineDispatcher = Dispatchers.Default,
    private val speakerProfiles: SpeakerProfilePort? = null,
) : ViewModel() {

    private val mutableState = MutableStateFlow(VocabularySettingsUiState())
    val state: StateFlow<VocabularySettingsUiState> = mutableState.asStateFlow()
    private var replacementTestJob: Job? = null
    private var started = false

    init {
        if (!deferInitialLoad) {
            ensureLoaded()
        }
    }

    fun ensureLoaded() {
        if (started) return
        started = true
        refreshProjectsInternal()
        speakerProfiles?.let { port ->
            viewModelScope.launch {
                runCatching { port.load() }
            }
            viewModelScope.launch {
                port.profiles.collect { list ->
                    mutableState.update { it.copy(speakerProfiles = list) }
                }
            }
        }
        viewModelScope.launch {
            vocabularyConfig.settings.collect { settings ->
                val refs = mutableState.value.knownProjectRefs
                val (parsed, diagnostics) = withContext(parseDispatcher) {
                    YamlDictionaryCodec.parse(settings.dictionaryContent, refs) to
                        YamlDictionaryCodec.validate(settings.dictionaryContent, refs)
                }
                mutableState.update {
                    it.copy(
                        settings = settings,
                        parsedDictionary = parsed,
                        diagnostics = diagnostics,
                    )
                }
            }
        }
    }

    fun actions(): VocabularySettingsActions = VocabularySettingsActions(
        onSelectScopeFilter = ::selectScopeFilter,
        onAddTerm = ::addTerm,
        onUpdateTerm = ::updateTerm,
        onRemoveTerm = ::removeTerm,
        onOpenYamlEditor = ::openYamlEditor,
        onDismissYamlEditor = ::dismissYamlEditor,
        onYamlDraftChanged = ::updateYamlDraft,
        onFormatYamlDraft = ::formatYamlDraft,
        onSaveYamlDraft = ::saveYamlDraft,
        onOpenReplacementTester = ::openReplacementTester,
        onDismissReplacementTester = ::dismissReplacementTester,
        onReplacementTestInputChanged = ::updateReplacementTestInput,
        onReplacementTestScopeChanged = ::updateReplacementTestScope,
        onRunReplacementTest = ::runReplacementTest,
        onSelectPolishPreset = ::selectPolishPreset,
        onUpsertPolishCustomPreset = ::upsertPolishCustomPreset,
        onDeletePolishCustomPreset = ::deletePolishCustomPreset,
        onUpsertPolishKeywordSet = ::upsertPolishKeywordSet,
        onDeletePolishKeywordSet = ::deletePolishKeywordSet,
        onSelectTranslationLanguage = ::selectTranslationLanguage,
        onSetSummaryEnabled = ::setSummaryEnabled,
        onSelectSummaryTemplate = ::selectSummaryTemplate,
        onUpsertSummaryCustomTemplate = ::upsertSummaryCustomTemplate,
        onDeleteSummaryCustomTemplate = ::deleteSummaryCustomTemplate,
        onRefreshProjects = ::refreshProjects,
        onDismissError = ::dismissError,
        onSelectSubTab = ::selectSubTab,
        onCreateSpeakerProfile = ::createSpeakerProfile,
        onToggleSpeakerProfileEnabled = ::toggleSpeakerProfileEnabled,
        onUpdateSpeakerProfileScope = ::updateSpeakerProfileScope,
        onDeleteSpeakerProfile = ::deleteSpeakerProfile,
        onImportSpeakerSample = ::importSpeakerSample,
        onDeleteSpeakerSample = ::deleteSpeakerSample,
    )

    fun dismissError() {
        mutableState.update { it.copy(errorMessage = null) }
    }

    fun refreshProjects() {
        if (!started) return
        refreshProjectsInternal()
    }

    private fun refreshProjectsInternal() {
        val workspace = projectWorkspace ?: return
        viewModelScope.launch {
            try {
                val projects = workspace.listProjects()
                val refs = projects.map { KnownProjectRef(id = it.id, name = it.name) }
                val dictionaryContent = mutableState.value.settings.dictionaryContent
                val (parsed, diagnostics) = withContext(parseDispatcher) {
                    YamlDictionaryCodec.parse(dictionaryContent, refs) to
                        YamlDictionaryCodec.validate(dictionaryContent, refs)
                }
                mutableState.update { current ->
                    val nextFilter = when (val filter = current.scopeFilter) {
                        is VocabularyScopeFilter.Project ->
                            if (projects.any { it.id == filter.id }) filter else VocabularyScopeFilter.All
                        else -> filter
                    }
                    val currentContent = current.settings.dictionaryContent
                    val (resolvedParsed, resolvedDiagnostics) = if (currentContent == dictionaryContent) {
                        parsed to diagnostics
                    } else {
                        YamlDictionaryCodec.parse(currentContent, refs) to
                            YamlDictionaryCodec.validate(currentContent, refs)
                    }
                    current.copy(
                        projects = projects,
                        scopeFilter = nextFilter,
                        parsedDictionary = resolvedParsed,
                        diagnostics = resolvedDiagnostics,
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                // Keep existing projects list when workspace query fails transiently.
            }
        }
    }

    fun selectScopeFilter(filter: VocabularyScopeFilter) {
        mutableState.update { it.copy(scopeFilter = filter) }
    }

    fun addTerm(input: DictionaryTermInput, scope: DictionaryScopeTarget) {
        mutate {
            vocabularyConfig.addDictionaryTerm(
                input = input,
                scope = scope,
                knownProjects = mutableState.value.knownProjectRefs,
            )
        }
    }

    fun updateTerm(
        oldTarget: DictionaryTermTarget,
        oldScope: DictionaryScopeTarget,
        newInput: DictionaryTermInput,
        newScope: DictionaryScopeTarget,
    ) {
        mutate {
            vocabularyConfig.moveDictionaryTerm(
                oldTarget = oldTarget,
                oldScope = oldScope,
                newInput = newInput,
                newScope = newScope,
                knownProjects = mutableState.value.knownProjectRefs,
            )
        }
    }

    fun removeTerm(target: DictionaryTermTarget, scope: DictionaryScopeTarget) {
        mutate {
            vocabularyConfig.removeDictionaryTerm(
                target = target,
                scope = scope,
                knownProjects = mutableState.value.knownProjectRefs,
            )
        }
    }

    fun openYamlEditor() {
        val current = mutableState.value
        val draft = current.settings.dictionaryContent
        mutableState.update {
            it.copy(
                yamlEditorVisible = true,
                yamlDraft = draft,
                yamlDraftDiagnostics = YamlDictionaryCodec.validate(draft, current.knownProjectRefs),
            )
        }
    }

    fun dismissYamlEditor() {
        mutableState.update { it.copy(yamlEditorVisible = false) }
    }

    fun updateYamlDraft(value: String) {
        mutableState.update {
            it.copy(
                yamlDraft = value,
                yamlDraftDiagnostics = YamlDictionaryCodec.validate(value, it.knownProjectRefs),
            )
        }
    }

    fun formatYamlDraft() {
        val current = mutableState.value
        val formatted = YamlDictionaryCodec.format(current.yamlDraft, current.knownProjectRefs)
        updateYamlDraft(formatted)
    }

    fun saveYamlDraft() {
        val current = mutableState.value
        val draft = current.yamlDraft
        mutate(onSuccess = { mutableState.update { it.copy(yamlEditorVisible = false) } }) {
            vocabularyConfig.updateDictionaryContent(draft, current.knownProjectRefs)
        }
    }

    fun openReplacementTester() {
        mutableState.update {
            it.copy(
                replacementTesterVisible = true,
                replacementTestOutput = "",
            )
        }
    }

    fun dismissReplacementTester() {
        mutableState.update { it.copy(replacementTesterVisible = false) }
    }

    fun updateReplacementTestInput(value: String) {
        mutableState.update { it.copy(replacementTestInput = value) }
        runReplacementTest()
    }

    fun updateReplacementTestScope(projectId: String?) {
        mutableState.update { it.copy(replacementTestScopeProjectId = projectId) }
        runReplacementTest()
    }

    fun runReplacementTest() {
        replacementTestJob?.cancel()
        val current = mutableState.value
        val input = current.replacementTestInput
        if (input.isEmpty()) {
            mutableState.update { it.copy(replacementTestOutput = "", replacementTestRunning = false) }
            return
        }
        val projectId = current.replacementTestScopeProjectId
        val projectName = current.projects.firstOrNull { it.id == projectId }?.name
            ?: if (projectId == VOICE_TYPING_SCOPE_ID) VOICE_TYPING_SCOPE_NAME else null
        replacementTestJob = viewModelScope.launch {
            mutableState.update { it.copy(replacementTestRunning = true) }
            try {
                val output = vocabularyConfig.testTextReplacements(input, projectId, projectName)
                mutableState.update {
                    if (it.replacementTestInput == input && it.replacementTestScopeProjectId == projectId) {
                        it.copy(replacementTestOutput = output, replacementTestRunning = false)
                    } else {
                        it
                    }
                }
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                mutableState.update {
                    if (it.replacementTestInput == input && it.replacementTestScopeProjectId == projectId) {
                        it.copy(
                            replacementTestRunning = false,
                            errorMessage = error.message,
                        )
                    } else {
                        it
                    }
                }
            }
        }
    }

    fun selectPolishPreset(presetId: String) {
        mutate { vocabularyConfig.savePolishPresetId(presetId.ifBlank { DEFAULT_POLISH_PRESET_ID }) }
    }

    fun upsertPolishCustomPreset(preset: PolishCustomPreset) {
        mutate { vocabularyConfig.upsertPolishCustomPreset(preset) }
    }

    fun deletePolishCustomPreset(id: String) {
        mutate { vocabularyConfig.deletePolishCustomPreset(id) }
    }

    fun upsertPolishKeywordSet(keywordSet: PolishKeywordSet) {
        mutate { vocabularyConfig.upsertPolishKeywordSet(keywordSet) }
    }

    fun deletePolishKeywordSet(id: String) {
        mutate { vocabularyConfig.deletePolishKeywordSet(id) }
    }

    fun selectTranslationLanguage(code: String) {
        mutate { vocabularyConfig.saveTranslationLanguage(code.ifBlank { DEFAULT_TRANSLATION_LANGUAGE }) }
    }

    fun setSummaryEnabled(enabled: Boolean) {
        mutate { vocabularyConfig.saveSummaryEnabled(enabled) }
    }

    fun selectSummaryTemplate(templateId: String) {
        mutate { vocabularyConfig.saveSummaryTemplateId(templateId.ifBlank { DEFAULT_SUMMARY_TEMPLATE_ID }) }
    }

    fun upsertSummaryCustomTemplate(template: SummaryCustomTemplate) {
        mutate { vocabularyConfig.upsertSummaryCustomTemplate(template) }
    }

    fun selectSubTab(tab: VocabularySubTab) {
        mutableState.update { it.copy(activeSubTab = tab) }
        if (tab == VocabularySubTab.SPEAKERS) {
            viewModelScope.launch {
                runCatching { speakerProfiles?.refreshFromStore() }
            }
        }
    }

    fun createSpeakerProfile(name: String, scope: String, projectIds: List<String>) {
        val port = speakerProfiles ?: return
        val trimmed = name.trim()
        if (trimmed.isEmpty()) return
        mutate {
            val record = SpeakerProfileRecord(
                id = UUID.randomUUID().toString(),
                name = trimmed,
                enabled = true,
                scope = if (scope == "project") "project" else "global",
                projectIds = if (scope == "project") projectIds.distinct() else emptyList(),
            )
            port.update { current -> current + record }
        }
    }

    fun toggleSpeakerProfileEnabled(profileId: String, enabled: Boolean) {
        val port = speakerProfiles ?: return
        mutate {
            port.update { current ->
                current.map { profile ->
                    if (profile.id == profileId) profile.copy(enabled = enabled) else profile
                }
            }
        }
    }

    fun updateSpeakerProfileScope(profileId: String, scope: String, projectIds: List<String>) {
        val port = speakerProfiles ?: return
        mutate {
            val normalizedScope = if (scope == "project") "project" else "global"
            port.update { current ->
                current.map { profile ->
                    if (profile.id == profileId) {
                        profile.copy(
                            scope = normalizedScope,
                            projectIds = if (normalizedScope == "project") projectIds.distinct() else emptyList(),
                        )
                    } else {
                        profile
                    }
                }
            }
        }
    }

    fun deleteSpeakerProfile(profileId: String) {
        val port = speakerProfiles ?: return
        mutate {
            port.update { current -> current.filterNot { it.id == profileId } }
        }
    }

    fun importSpeakerSample(profileId: String, sourceLocator: String, sourceName: String?) {
        val port = speakerProfiles ?: return
        mutate {
            val sample = port.importSample(profileId, sourceLocator, sourceName)
            try {
                port.update { current ->
                    if (current.none { it.id == profileId }) {
                        throw IllegalStateException("Speaker profile no longer exists")
                    }
                    current.map { profile ->
                        if (profile.id == profileId) {
                            profile.copy(samples = profile.samples + sample)
                        } else {
                            profile
                        }
                    }
                }
            } catch (error: Throwable) {
                withContext(NonCancellable) {
                    runCatching { port.deleteSampleFile(profileId, sample.id) }
                }
                throw error
            }
        }
    }

    fun deleteSpeakerSample(profileId: String, sampleId: String) {
        val port = speakerProfiles ?: return
        mutate {
            port.update { current ->
                current.map { profile ->
                    if (profile.id == profileId) {
                        profile.copy(samples = profile.samples.filterNot { it.id == sampleId })
                    } else {
                        profile
                    }
                }
            }
            try {
                port.deleteSampleFile(profileId, sampleId)
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                // DB record is already removed; avoid surfacing a false failure that leaves state out of sync.
            }
        }
    }

    fun deleteSummaryCustomTemplate(id: String) {
        mutate { vocabularyConfig.deleteSummaryCustomTemplate(id) }
    }

    private fun mutate(
        onSuccess: () -> Unit = {},
        block: suspend () -> Unit,
    ) {
        viewModelScope.launch {
            mutableState.update { it.copy(saving = true, errorMessage = null) }
            try {
                block()
                mutableState.update { it.copy(saving = false) }
                onSuccess()
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                mutableState.update {
                    it.copy(
                        saving = false,
                        errorMessage = error.message ?: "Operation failed",
                    )
                }
            }
        }
    }

    companion object {
        fun factory(
            vocabularyConfig: VocabularyConfigPort,
            projectWorkspace: ProjectWorkspacePort? = null,
            deferInitialLoad: Boolean = false,
            parseDispatcher: CoroutineDispatcher = Dispatchers.Default,
            speakerProfiles: SpeakerProfilePort? = null,
        ): ViewModelProvider.Factory = object : ViewModelProvider.Factory {
            @Suppress("UNCHECKED_CAST")
            override fun <T : ViewModel> create(modelClass: Class<T>): T =
                VocabularySettingsViewModel(
                    vocabularyConfig = vocabularyConfig,
                    projectWorkspace = projectWorkspace,
                    deferInitialLoad = deferInitialLoad,
                    parseDispatcher = parseDispatcher,
                    speakerProfiles = speakerProfiles,
                ) as T
        }
    }
}
