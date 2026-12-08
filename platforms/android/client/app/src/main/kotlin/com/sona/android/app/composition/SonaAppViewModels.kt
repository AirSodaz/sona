package com.sona.android.app.composition

import androidx.compose.runtime.Immutable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.staticCompositionLocalOf
import com.sona.android.app.feature.bootstrap.SonaBootstrapViewModel
import com.sona.android.app.feature.library.AiWorkspaceOptionsActions
import com.sona.android.app.feature.library.LibraryUiState
import com.sona.android.app.feature.library.LibraryViewModel
import com.sona.android.app.feature.recording.RecordingViewModel
import com.sona.android.app.feature.settings.AboutSettingsViewModel
import com.sona.android.app.feature.settings.AppLanguage
import com.sona.android.app.feature.settings.AppearanceSettingsUiState
import com.sona.android.app.feature.settings.AppearanceSettingsViewModel
import com.sona.android.app.feature.settings.GeneralDiagnosticsViewModel
import com.sona.android.app.feature.settings.LlmSettingsActions
import com.sona.android.app.feature.settings.LlmSettingsViewModel
import com.sona.android.app.feature.settings.OnlineModelsViewModel
import com.sona.android.app.feature.settings.RecognitionSettingsViewModel
import com.sona.android.app.feature.settings.SyncExtendedActions
import com.sona.android.app.feature.settings.SyncSettingsViewModel
import com.sona.android.app.feature.settings.VocabularySettingsActions
import com.sona.android.app.feature.settings.VocabularySettingsViewModel
import com.sona.android.application.media.AudioPlaybackState
import com.sona.android.application.recording.AudioEnergyBands
import com.sona.android.application.recording.LiveRecordingState
import com.sona.android.application.settings.ReadingPreferences
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

@Immutable
data class RecordingChromeState(
    val isActive: Boolean = false,
    val isBusy: Boolean = false,
    val isPaused: Boolean = false,
)

fun LiveRecordingState.toChromeState(): RecordingChromeState = RecordingChromeState(
    isActive = this is LiveRecordingState.Preparing ||
        this is LiveRecordingState.Recording ||
        this is LiveRecordingState.Stopping,
    isBusy = this is LiveRecordingState.Preparing || this is LiveRecordingState.Stopping,
    isPaused = (this as? LiveRecordingState.Recording)?.isPaused == true,
)

@Immutable
data class SettingsRootSummary(
    val storageBytes: Long? = null,
    val versionName: String = "",
    val hasUpdateBadge: Boolean = false,
)

internal fun LibraryUiState.withoutPlaybackTicks(): LibraryUiState =
    copy(playback = AudioPlaybackState())

internal fun LiveRecordingState.withoutHighFrequencyTicks(): LiveRecordingState =
    if (this is LiveRecordingState.Recording) {
        copy(elapsedMillis = 0L, rmsLevel = 0f, audioBands = AudioEnergyBands())
    } else {
        this
    }

/**
 * Stable ViewModel and derived-flow registry scoped to [MainActivity], allowing each route and
 * leaf composable to collect only its own state slice instead of re-composing from root.
 */
@Stable
internal class SonaAppViewModels(
    val bootstrapViewModel: SonaBootstrapViewModel,
    val recordingViewModel: RecordingViewModel,
    val libraryViewModel: LibraryViewModel,
    val appearanceSettingsViewModel: AppearanceSettingsViewModel,
    val aboutSettingsViewModel: AboutSettingsViewModel,
    val generalDiagnosticsViewModel: GeneralDiagnosticsViewModel,
    val onlineModelsViewModel: OnlineModelsViewModel,
    val recognitionSettingsViewModel: RecognitionSettingsViewModel,
    val syncSettingsViewModel: SyncSettingsViewModel,
    val llmSettingsViewModel: LlmSettingsViewModel,
    val vocabularySettingsViewModel: VocabularySettingsViewModel,
    val appLanguageProvider: () -> AppLanguage,
    val onAppLanguageChanged: (AppLanguage) -> Unit,
) {
    val aiWorkspaceOptionsActions: AiWorkspaceOptionsActions = libraryViewModel.aiWorkspaceOptionsActions()
    val llmActions: LlmSettingsActions = llmSettingsViewModel.actions()
    val vocabularyActions: VocabularySettingsActions = vocabularySettingsViewModel.actions()
    val syncExtendedActions: SyncExtendedActions = SyncExtendedActions(
        onPreviewJoin = syncSettingsViewModel::previewJoin,
        onClearJoinPreview = syncSettingsViewModel::clearJoinPreview,
        onAcknowledgeRecoveryBackup = syncSettingsViewModel::acknowledgeRecoveryBackup,
        onUpdateSyncPolicy = syncSettingsViewModel::updateSyncPolicy,
        onUpdateProviderConfig = syncSettingsViewModel::updateProviderConfig,
        onRefreshDevices = syncSettingsViewModel::refreshDevices,
        onRenameCurrentDevice = syncSettingsViewModel::renameCurrentDevice,
        onRemoveDevice = syncSettingsViewModel::removeDevice,
        onResolveAllConflicts = syncSettingsViewModel::resolveAllConflicts,
        onClearProviderUpdatedNotice = syncSettingsViewModel::clearProviderUpdatedNotice,
        onUpgradeCurrentVault = syncSettingsViewModel::upgradeCurrentVault,
        onUpgradeLockedVault = syncSettingsViewModel::upgradeLockedVault,
    )

    val recordingChromeFlow: Flow<RecordingChromeState> =
        recordingViewModel.state
            .map { it.toChromeState() }
            .distinctUntilChanged()

    val recordingElapsedMillisFlow: Flow<Long> =
        recordingViewModel.state
            .map { (it as? LiveRecordingState.Recording)?.elapsedMillis ?: 0L }
            .distinctUntilChanged()

    val recordingAudioBandsFlow: Flow<AudioEnergyBands> =
        recordingViewModel.state
            .map { (it as? LiveRecordingState.Recording)?.audioBands ?: AudioEnergyBands() }
            .distinctUntilChanged()

    val recordingNonTickStateFlow: Flow<LiveRecordingState> =
        recordingViewModel.state
            .map { it.withoutHighFrequencyTicks() }
            .distinctUntilChanged()

    val libraryNonPlaybackFlow: Flow<LibraryUiState> =
        libraryViewModel.state
            .map { it.withoutPlaybackTicks() }
            .distinctUntilChanged()

    val libraryPlaybackFlow: Flow<AudioPlaybackState> =
        libraryViewModel.state
            .map { it.playback }
            .distinctUntilChanged()

    val libraryPlaybackHistoryIdFlow: Flow<String?> =
        libraryViewModel.state
            .map { it.playback.historyId }
            .distinctUntilChanged()

    val librarySelectionActiveFlow: Flow<Boolean> =
        libraryViewModel.state
            .map { it.selectedIds.isNotEmpty() }
            .distinctUntilChanged()

    val libraryEditorDirtyFlow: Flow<Boolean> =
        libraryViewModel.state
            .map { it.editor.dirty }
            .distinctUntilChanged()

    val themeAppearanceFlow: Flow<AppearanceSettingsUiState> =
        appearanceSettingsViewModel.state
            .map { it.withoutReadingPreferences() }
            .distinctUntilChanged()

    val readingPreferencesFlow: Flow<ReadingPreferences> =
        appearanceSettingsViewModel.state
            .map { it.readingPreferences }
            .distinctUntilChanged()

    val settingsRootSummaryFlow: Flow<SettingsRootSummary> =
        combine(
            generalDiagnosticsViewModel.state
                .map { it.storageSummary?.totalAppBytes }
                .distinctUntilChanged(),
            aboutSettingsViewModel.state
                .map { it.build.displayVersion to it.hasActionableUpdateBadge }
                .distinctUntilChanged(),
        ) { storageBytes, (versionName, hasUpdateBadge) ->
            SettingsRootSummary(
                storageBytes = storageBytes,
                versionName = versionName,
                hasUpdateBadge = hasUpdateBadge,
            )
        }.distinctUntilChanged()
}

internal val LocalSonaViewModels = staticCompositionLocalOf<SonaAppViewModels> {
    error("SonaAppViewModels has not been provided")
}
