package com.sona.android.app.feature.settings

import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalLocale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.bootstrap.SonaBootstrapUiState
import com.sona.android.app.feature.settings.localmodels.ActiveModelDownload
import com.sona.android.app.feature.settings.localmodels.CompactMetaTag
import com.sona.android.app.feature.settings.localmodels.LanguageIsoBadges
import com.sona.android.app.feature.settings.localmodels.LocalModelDetailSheet
import com.sona.android.app.feature.settings.localmodels.LocalModelDownloadQueueSheet
import com.sona.android.app.feature.settings.localmodels.LocalModelFamilyGroup
import com.sona.android.app.feature.settings.localmodels.LocalModelFilterCriteria
import com.sona.android.app.feature.settings.localmodels.LocalModelFilterSheet
import com.sona.android.app.feature.settings.localmodels.LocalModelTagFilter
import com.sona.android.app.feature.settings.localmodels.ModelBrandLogo
import com.sona.android.app.feature.settings.localmodels.ModelCapabilityTags
import com.sona.android.app.feature.settings.localmodels.ModelDownloadFailure
import com.sona.android.app.feature.settings.localmodels.ModelDownloadManagerState
import com.sona.android.app.feature.settings.localmodels.ModelRatingMeters
import com.sona.android.app.feature.settings.localmodels.filterLocalCatalogModels
import com.sona.android.app.feature.settings.localmodels.formatEtaLabel
import com.sona.android.app.feature.settings.localmodels.formatLocalModelBytes
import com.sona.android.app.feature.settings.localmodels.formatTransferSpeed
import com.sona.android.app.feature.settings.localmodels.formatVariantRowLabel
import com.sona.android.app.feature.settings.localmodels.groupLocalCatalogModels
import com.sona.android.app.feature.settings.localmodels.modelLabelStringRes
import com.sona.android.app.feature.settings.localmodels.resolveDownloadErrorText
import com.sona.android.app.feature.settings.localmodels.resolveDownloadStageText
import com.sona.android.app.feature.settings.localmodels.resolveLocalizedFamilyDescription
import com.sona.android.app.notification.SonaNotificationChannels
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.component.rememberSonaListHorizontalPadding
import com.sona.android.app.ui.liquid.SonaConfirmSheet
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.app.ui.liquid.liquidPressFeedback
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.CompanionModelKind
import com.sona.android.application.recording.CompanionScenario
import com.sona.android.application.recording.InterruptedLocalAsrDownload
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDownloadStage
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.speaker.SpeakerDiarizationSensitivity
import com.sona.android.application.speaker.SpeakerModelKind
import com.sona.android.application.speaker.SpeakerScenario
import com.composables.icons.lucide.ChevronDown
import com.composables.icons.lucide.ChevronUp
import com.composables.icons.lucide.CircleCheck
import com.composables.icons.lucide.Download
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.RefreshCw
import com.composables.icons.lucide.SlidersHorizontal
import com.composables.icons.lucide.Trash2
import com.composables.icons.lucide.TriangleAlert
import com.composables.icons.lucide.X
import com.sona.android.app.ui.component.SonaIcons

internal fun shouldShowRuntimeStatus(bootstrapState: SonaBootstrapUiState): Boolean =
    bootstrapState !is SonaBootstrapUiState.Ready || !bootstrapState.snapshot.localRuntimePackaged

internal enum class LocalModelModeFilter {
    ALL,
    STREAMING,
    BATCH,
}

internal fun filterLocalCatalogModels(
    models: List<LocalAsrCatalogModel>,
    filter: LocalModelModeFilter,
): List<LocalAsrCatalogModel> = filterLocalCatalogModels(
    models = models,
    criteria = LocalModelFilterCriteria(mode = filter),
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun LocalModelsSettingsPane(
    bootstrapState: SonaBootstrapUiState,
    state: RecognitionSettingsUiState,
    onSelectModel: (AsrSelectionSlot, AsrModelSelection?) -> Unit,
    onDownloadModel: (String) -> Unit,
    onValidateModel: (String) -> Unit,
    onDeleteModel: (String) -> Unit,
    onRefreshCatalog: () -> Unit,
    modifier: Modifier = Modifier,
    onCancelDownload: () -> Unit = {},
    onPauseDownload: (String) -> Unit = { onCancelDownload() },
    onPauseAllDownloads: () -> Unit = onCancelDownload,
    onResumeDownload: (String) -> Unit = onDownloadModel,
    onCancelQueuedDownload: (String) -> Unit = {},
    onDiscardPausedDownload: (String) -> Unit = {},
    onRetryDownload: (String) -> Unit = onDownloadModel,
    onClearDownloadError: (String?) -> Unit = {},
    onConfirmMeteredDownload: () -> Unit = {},
    onDismissMeteredDownloadDialogs: () -> Unit = {},
    onToggleSpeakerScenarioEnabled: (SpeakerScenario, Boolean) -> Unit = { _, _ -> },
    onSelectSpeakerModel: (SpeakerScenario, SpeakerModelKind, String) -> Unit = { _, _, _ -> },
    onValidateSpeakerModel: (String) -> Unit = {},
    onDeleteSpeakerModel: (String) -> Unit = {},
    onSelectSpeakerSensitivity: (SpeakerDiarizationSensitivity) -> Unit = {},
    onSelectCompanionModel: (CompanionScenario, CompanionModelKind, String) -> Unit = { _, _, _ -> },
    onValidateCompanionModel: (String) -> Unit = {},
    onDeleteCompanionModel: (String) -> Unit = {},
    onOpenSpeakerProfiles: () -> Unit = {},
    extraBottomPadding: Dp = 0.dp,
) {
    val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    var activeDetailModelId by rememberSaveable { mutableStateOf<String?>(null) }
    var pendingDeleteModelId by remember { mutableStateOf<String?>(null) }
    var filterSheetOpen by remember { mutableStateOf(false) }
    var queueSheetOpen by remember { mutableStateOf(false) }

    var searchQuery by rememberSaveable { mutableStateOf("") }
    var modeFilter by rememberSaveable { mutableStateOf(LocalModelModeFilter.ALL) }
    var tagFilter by rememberSaveable { mutableStateOf(LocalModelTagFilter.ALL) }
    var expandedFamilyKeys by rememberSaveable(
        stateSaver = listSaver(
            save = { it.toList() },
            restore = { it.toSet() },
        ),
    ) { mutableStateOf(emptySet<String>()) }
    val filterCriteria = LocalModelFilterCriteria(
        query = searchQuery,
        mode = modeFilter,
        tag = tagFilter,
    )

    val context = LocalContext.current
    var hasRequestedNotificationPermission by rememberSaveable { mutableStateOf(false) }
    var pendingDownloadModelId by rememberSaveable { mutableStateOf<String?>(null) }
    val notificationPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) {
        hasRequestedNotificationPermission = true
        pendingDownloadModelId?.let { id ->
            pendingDownloadModelId = null
            onDownloadModel(id)
        }
    }
    val handleDownload: (String) -> Unit = { modelId ->
        if (
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            !hasRequestedNotificationPermission &&
            context.checkSelfPermission(SonaNotificationChannels.PERMISSION_POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            hasRequestedNotificationPermission = true
            pendingDownloadModelId = modelId
            notificationPermissionLauncher.launch(SonaNotificationChannels.PERMISSION_POST_NOTIFICATIONS)
        } else {
            onDownloadModel(modelId)
        }
    }

    val catalogById = remember(state.catalogModels) {
        state.catalogModels.associateBy { it.id }
    }
    val downloadCatalogById = remember(
        state.catalogModels,
        state.companionCatalogModels,
        state.speakerCatalogModels,
    ) {
        catalogById +
            state.companionCatalogModels.associate { companion ->
                companion.id to companion.toDownloadCatalogModel()
            } +
            state.speakerCatalogModels.associate { speaker ->
                speaker.id to LocalAsrCatalogModel(
                    id = speaker.id,
                    displayName = speaker.name,
                    modelType = speaker.kind.modelType,
                    sizeLabel = speaker.sizeLabel,
                    estimatedSizeBytes = speaker.estimatedSizeBytes,
                    isRecommended = speaker.isRecommended,
                    supportedModes = emptySet(),
                )
            }
    }
    val nonAsrCatalogIds = remember(state.speakerCatalogModels, state.companionCatalogModels) {
        state.speakerCatalogModels.mapTo(mutableSetOf()) { it.id } +
            state.companionCatalogModels.mapTo(mutableSetOf()) { it.id }
    }
    val installedById = remember(state.installedModels) {
        state.installedModels.associateBy { it.id }
    }
    val availableModels = remember(state.catalogModels, installedById) {
        state.catalogModels
            .filterNot { it.id in installedById }
            .sortedByDescending { it.isRecommended }
    }
    val currentLocale = LocalLocale.current.platformLocale
    val filteredAvailableModels = remember(availableModels, filterCriteria, currentLocale) {
        filterLocalCatalogModels(availableModels, filterCriteria, currentLocale)
    }
    val groupedAvailableFamilies = remember(filteredAvailableModels, state.installedModels, catalogById) {
        groupLocalCatalogModels(
            availableModels = filteredAvailableModels,
            installedModels = state.installedModels,
            catalogById = catalogById,
        )
    }

    val deviceSupported = state.deviceCapabilities?.supported != false

    LaunchedEffect(activeDetailModelId, catalogById, installedById) {
        val id = activeDetailModelId ?: return@LaunchedEffect
        if (id !in catalogById && id !in installedById) {
            activeDetailModelId = null
        }
    }

    activeDetailModelId?.let { modelId ->
        val installed = installedById[modelId]
        val catalog = catalogById[modelId]
        val isLiveDefault = state.liveSelection == AsrModelSelection.Local(modelId)
        val isBatchDefault = state.batchSelection == AsrModelSelection.Local(modelId)
        LocalModelDetailSheet(
            modelId = modelId,
            catalogModel = catalog,
            installedModel = installed,
            installedCompanionIds = state.installedCompanionIds,
            installedCompanionModels = state.installedCompanionModels,
            isLiveDefault = isLiveDefault,
            isBatchDefault = isBatchDefault,
            validationResult = state.validationByModelId[modelId],
            isValidating = modelId in state.validatingModelIds,
            isDeleting = modelId in state.deletingModelIds,
            deviceSupported = deviceSupported,
            activeDownload = state.downloadManager.activeTask?.takeIf { it.modelId == modelId },
            isQueued = state.downloadManager.isQueued(modelId),
            pausedDownload = state.downloadManager.pausedByModelId[modelId],
            failedDownload = state.downloadManager.failedByModelId[modelId],
            onToggleLiveDefault = {
                onSelectModel(
                    AsrSelectionSlot.LIVE,
                    if (isLiveDefault) null else AsrModelSelection.Local(modelId),
                )
            },
            onToggleBatchDefault = {
                onSelectModel(
                    AsrSelectionSlot.BATCH,
                    if (isBatchDefault) null else AsrModelSelection.Local(modelId),
                )
            },
            onValidate = { onValidateModel(modelId) },
            onRequestDelete = {
                activeDetailModelId = null
                pendingDeleteModelId = modelId
            },
            onDownload = { handleDownload(modelId) },
            onPauseDownload = { onPauseDownload(modelId) },
            onResumeDownload = { onResumeDownload(modelId) },
            onCancelQueued = { onCancelQueuedDownload(modelId) },
            onDiscardPaused = { onDiscardPausedDownload(modelId) },
            onRetryDownload = { onRetryDownload(modelId) },
            onDismiss = { activeDetailModelId = null },
        )
    }

    if (filterSheetOpen) {
        LocalModelFilterSheet(
            criteria = filterCriteria,
            onCriteriaChanged = { updated ->
                searchQuery = updated.query
                modeFilter = updated.mode
                tagFilter = updated.tag
            },
            onDismiss = { filterSheetOpen = false },
        )
    }

    if (queueSheetOpen) {
        LocalModelDownloadQueueSheet(
            downloadManager = state.downloadManager,
            catalogById = downloadCatalogById,
            onPauseDownload = onPauseDownload,
            onPauseAll = onPauseAllDownloads,
            onResumeDownload = onResumeDownload,
            onCancelQueued = onCancelQueuedDownload,
            onDiscardPaused = onDiscardPausedDownload,
            onRetryDownload = onRetryDownload,
            onClearFailed = onClearDownloadError,
            onDismiss = { queueSheetOpen = false },
        )
    }

    pendingDeleteModelId?.let { modelId ->
        val modelName = installedById[modelId]?.displayName ?: catalogById[modelId]?.displayName.orEmpty()
        SonaConfirmSheet(
            title = stringResource(R.string.local_model_delete_title),
            message = stringResource(R.string.local_model_delete_message, modelName),
            confirmText = stringResource(R.string.action_delete),
            destructive = true,
            onConfirm = {
                pendingDeleteModelId = null
                onDeleteModel(modelId)
            },
            onDismiss = { pendingDeleteModelId = null },
        )
    }

    state.pendingMeteredDownloadModelId?.let { modelId ->
        val modelName = downloadCatalogById[modelId]?.displayName ?: modelId
        var pendingConfirm by remember(modelId) { mutableStateOf(false) }
        SonaSnapSheet(
            onDismissRequest = {
                if (pendingConfirm) {
                    pendingConfirm = false
                    onConfirmMeteredDownload()
                } else {
                    onDismissMeteredDownloadDialogs()
                }
            },
            title = stringResource(R.string.network_metered_confirm_title),
            footer = { dismissWithAnimation ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    OutlinedButton(
                        onClick = dismissWithAnimation,
                        shape = RoundedCornerShape(16.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(stringResource(R.string.action_cancel))
                    }
                    Button(
                        onClick = {
                            pendingConfirm = true
                            dismissWithAnimation()
                        },
                        shape = RoundedCornerShape(16.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(stringResource(R.string.action_download_model))
                    }
                }
            },
        ) {
            Text(
                text = stringResource(R.string.network_metered_confirm_model_message, modelName),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }

    if (state.meteredDownloadBlocked) {
        SonaSnapSheet(
            onDismissRequest = onDismissMeteredDownloadDialogs,
            title = stringResource(R.string.network_metered_blocked_title),
            footer = { dismissWithAnimation ->
                Button(
                    onClick = dismissWithAnimation,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(stringResource(R.string.action_dismiss))
                }
            },
        ) {
            Text(
                text = stringResource(R.string.network_metered_blocked_message),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }

    val horizontalInset = rememberSonaListHorizontalPadding()
    PullToRefreshBox(
        isRefreshing = state.catalogLoading && state.catalogModels.isNotEmpty(),
        onRefresh = onRefreshCatalog,
        modifier = modifier.fillMaxSize(),
    ) {
        Column(
            modifier = Modifier
                .align(Alignment.TopCenter)
                .widthIn(max = 720.dp)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(
                    start = horizontalInset,
                    end = horizontalInset,
                    top = 12.dp,
                    bottom = maxOf(navBarBottom + 16.dp, extraBottomPadding + 12.dp),
                ),
            verticalArrangement = Arrangement.spacedBy(SonaCardDefaults.SectionGap),
        ) {
            if (shouldShowRuntimeStatus(bootstrapState)) {
                RuntimeStatusStrip(bootstrapState)
            }

            if (!deviceSupported || state.operationError) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (!deviceSupported) {
                        InlineWarningStrip(stringResource(R.string.local_device_unsupported))
                    }
                    if (state.operationError) {
                        InlineWarningStrip(stringResource(R.string.local_model_operation_failed))
                    }
                }
            }

            AnimatedVisibility(
                visible = state.downloadManager.hasAnyTasks,
                enter = fadeIn(SonaLiquidMotion.smoothFadeSpec()) + expandVertically(SonaLiquidMotion.smoothContentSizeSpec()),
                exit = fadeOut(SonaLiquidMotion.smoothFadeSpec()) + shrinkVertically(SonaLiquidMotion.smoothContentSizeSpec()),
            ) {
                DownloadTasksGroup(
                    downloadManager = state.downloadManager,
                    catalogById = downloadCatalogById,
                    onOpenDetail = { modelId ->
                        if (modelId !in nonAsrCatalogIds) {
                            activeDetailModelId = modelId
                        }
                    },
                    onOpenQueue = { queueSheetOpen = true },
                    onPauseDownload = onPauseDownload,
                    onResumeDownload = onResumeDownload,
                    onDiscardPaused = onDiscardPausedDownload,
                    onRetryDownload = onRetryDownload,
                    onClearFailed = { onClearDownloadError(it) },
                )
            }

            if (state.installedModels.isNotEmpty()) {
                Column {
                    SettingsCategoryHeader(
                        title = "${stringResource(R.string.local_model_installed_heading)} · ${state.installedModels.size}",
                    )
                    InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                        state.installedModels.forEachIndexed { index, model ->
                            key(model.id) {
                                val catalog = catalogById[model.id]
                                InstalledModelRow(
                                    model = model,
                                    catalogModel = catalog,
                                    isLiveDefault = state.liveSelection == AsrModelSelection.Local(model.id),
                                    isBatchDefault = state.batchSelection == AsrModelSelection.Local(model.id),
                                    validationResult = state.validationByModelId[model.id],
                                    onClick = { activeDetailModelId = model.id },
                                )
                                if (index < state.installedModels.lastIndex) {
                                    TwoLineItemDivider(startIndent = 68.dp)
                                }
                            }
                        }
                    }
                }
            }

            if (state.companionCatalogModels.isNotEmpty() || state.installedCompanionModels.isNotEmpty()) {
                val liveLocalRules = (state.liveSelection as? AsrModelSelection.Local)?.modelId?.let { id ->
                    installedById[id]?.rules ?: catalogById[id]?.rules
                }
                val batchLocalRules = (state.batchSelection as? AsrModelSelection.Local)?.modelId?.let { id ->
                    installedById[id]?.rules ?: catalogById[id]?.rules
                }
                LocalCompanionSettingsSection(
                    config = state.companionConfig,
                    catalogModels = state.companionCatalogModels,
                    installedModels = state.installedCompanionModels,
                    downloadManager = state.downloadManager,
                    onSelectCompanionModel = onSelectCompanionModel,
                    onDownloadCompanionModel = handleDownload,
                    onPauseDownload = onPauseDownload,
                    onDeleteCompanionModel = onDeleteCompanionModel,
                    validationByModelId = state.validationByModelId,
                    validatingModelIds = state.validatingModelIds,
                    deletingModelIds = state.deletingModelIds,
                    onValidateCompanionModel = onValidateCompanionModel,
                    onDiscardPausedDownload = onDiscardPausedDownload,
                    onCancelQueuedDownload = onCancelQueuedDownload,
                    liveModelRequiresVad = liveLocalRules?.requiresVad == true,
                    liveModelRequiresPunctuation = liveLocalRules?.requiresPunctuation == true,
                    batchModelRequiresVad = batchLocalRules?.requiresVad == true,
                    batchModelRequiresPunctuation = batchLocalRules?.requiresPunctuation == true,
                )
            }

            if (state.speakerCatalogModels.isNotEmpty() || state.installedSpeakerModels.isNotEmpty()) {
                LocalSpeakerSettingsSection(
                    config = state.speakerConfig,
                    catalogModels = state.speakerCatalogModels,
                    installedModels = state.installedSpeakerModels,
                    profileCount = state.speakerProfileCount,
                    downloadManager = state.downloadManager,
                    onToggleScenarioEnabled = onToggleSpeakerScenarioEnabled,
                    onSelectSpeakerModel = onSelectSpeakerModel,
                    onDownloadSpeakerModel = handleDownload,
                    onPauseDownload = onPauseDownload,
                    onDeleteSpeakerModel = onDeleteSpeakerModel,
                    onSelectSensitivity = onSelectSpeakerSensitivity,
                    onOpenSpeakerProfiles = onOpenSpeakerProfiles,
                    validationByModelId = state.validationByModelId,
                    validatingModelIds = state.validatingModelIds,
                    deletingModelIds = state.deletingModelIds,
                    onValidateSpeakerModel = onValidateSpeakerModel,
                )
            }

            Column {
                SettingsCategoryHeader(
                    title = "${stringResource(R.string.local_model_available_heading)} · ${filteredAvailableModels.size}",
                    trailing = {
                        IconButton(
                            onClick = { filterSheetOpen = true },
                            modifier = Modifier.size(36.dp),
                        ) {
                            BadgedBox(
                                badge = {
                                    if (filterCriteria.isActive) {
                                        Badge(
                                            containerColor = MaterialTheme.colorScheme.primary,
                                            modifier = Modifier.size(7.dp),
                                        )
                                    }
                                },
                            ) {
                                Icon(
                                    imageVector = Lucide.SlidersHorizontal,
                                    contentDescription = stringResource(R.string.local_model_filter_action),
                                    tint = if (filterCriteria.isActive) {
                                        MaterialTheme.colorScheme.primary
                                    } else {
                                        MaterialTheme.colorScheme.onSurfaceVariant
                                    },
                                    modifier = Modifier.size(20.dp),
                                )
                            }
                        }
                    },
                )

                AnimatedVisibility(
                    visible = filterCriteria.isActive,
                    enter = fadeIn(SonaLiquidMotion.smoothFadeSpec()) + expandVertically(SonaLiquidMotion.smoothContentSizeSpec()),
                    exit = fadeOut(SonaLiquidMotion.smoothFadeSpec()) + shrinkVertically(SonaLiquidMotion.smoothContentSizeSpec()),
                ) {
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.55f),
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(bottom = 10.dp),
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 12.dp, vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                text = stringResource(
                                    R.string.local_model_filter_active_summary,
                                    filteredAvailableModels.size,
                                ),
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSecondaryContainer,
                                modifier = Modifier.weight(1f),
                            )
                            TextButton(
                                onClick = {
                                    searchQuery = ""
                                    modeFilter = LocalModelModeFilter.ALL
                                    tagFilter = LocalModelTagFilter.ALL
                                },
                                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
                            ) {
                                Text(stringResource(R.string.local_model_filter_reset))
                            }
                        }
                    }
                }

                when {
                    state.catalogLoading && state.catalogModels.isEmpty() -> {
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(vertical = 32.dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            CircularProgressIndicator(modifier = Modifier.size(28.dp), strokeWidth = 2.5.dp)
                        }
                    }

                    filteredAvailableModels.isEmpty() -> {
                        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                            Text(
                                text = stringResource(
                                    if (filterCriteria.isActive) {
                                        R.string.local_model_filter_empty
                                    } else {
                                        R.string.local_model_empty_mode_filter
                                    },
                                ),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.padding(horizontal = 18.dp, vertical = 18.dp),
                            )
                        }
                    }

                    else -> {
                        Column(
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            groupedAvailableFamilies.forEach { group ->
                                key(group.key) {
                                    if (!group.isMultiVariant) {
                                        val model = group.leadModel
                                        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                                            AvailableModelRow(
                                                model = model,
                                                installedSiblingCount = group.installedSiblingCount,
                                                activeDownload = state.downloadManager.activeTask
                                                    ?.takeIf { it.modelId == model.id },
                                                isQueued = state.downloadManager.isQueued(model.id),
                                                pausedDownload = state.downloadManager.pausedByModelId[model.id],
                                                failedDownload = state.downloadManager.failedByModelId[model.id],
                                                downloadEnabled = deviceSupported,
                                                onOpenDetail = { activeDetailModelId = model.id },
                                                onDownload = { handleDownload(model.id) },
                                                onPause = { onPauseDownload(model.id) },
                                                onResume = { onResumeDownload(model.id) },
                                                onRetry = { onRetryDownload(model.id) },
                                                onOpenQueue = { queueSheetOpen = true },
                                            )
                                        }
                                    } else {
                                        val isExpanded = group.key in expandedFamilyKeys
                                        AvailableModelFamilyCard(
                                            group = group,
                                            isExpanded = isExpanded,
                                            downloadManager = state.downloadManager,
                                            downloadEnabled = deviceSupported,
                                            onToggleExpanded = {
                                                expandedFamilyKeys = if (isExpanded) {
                                                    expandedFamilyKeys - group.key
                                                } else {
                                                    expandedFamilyKeys + group.key
                                                }
                                            },
                                            onOpenDetail = { activeDetailModelId = it },
                                            onDownload = handleDownload,
                                            onPause = onPauseDownload,
                                            onResume = onResumeDownload,
                                            onRetry = onRetryDownload,
                                            onOpenQueue = { queueSheetOpen = true },
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun RuntimeStatusStrip(bootstrapState: SonaBootstrapUiState) {
    Surface(
        shape = RoundedCornerShape(18.dp),
        color = if (bootstrapState is SonaBootstrapUiState.Loading) {
            MaterialTheme.colorScheme.surfaceContainerHigh
        } else {
            MaterialTheme.colorScheme.errorContainer
        },
        contentColor = if (bootstrapState is SonaBootstrapUiState.Loading) {
            MaterialTheme.colorScheme.onSurface
        } else {
            MaterialTheme.colorScheme.onErrorContainer
        },
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (bootstrapState is SonaBootstrapUiState.Loading) {
                CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
            } else {
                Icon(
                    imageVector = Lucide.TriangleAlert,
                    contentDescription = null,
                    modifier = Modifier.size(18.dp),
                )
            }
            Text(
                text = stringResource(
                    when (bootstrapState) {
                        SonaBootstrapUiState.Loading -> R.string.status_loading
                        is SonaBootstrapUiState.Error -> R.string.status_error
                        is SonaBootstrapUiState.Ready -> R.string.local_runtime_unavailable
                    },
                ),
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
}

@Composable
private fun InlineWarningStrip(text: String) {
    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(14.dp),
        color = MaterialTheme.colorScheme.errorContainer,
        contentColor = MaterialTheme.colorScheme.onErrorContainer,
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Icon(
                imageVector = Lucide.TriangleAlert,
                contentDescription = null,
                modifier = Modifier.size(16.dp),
            )
            Text(
                text = text,
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
}

@Composable
private fun DownloadTasksGroup(
    downloadManager: ModelDownloadManagerState,
    catalogById: Map<String, LocalAsrCatalogModel>,
    onOpenDetail: (String) -> Unit,
    onOpenQueue: () -> Unit,
    onPauseDownload: (String) -> Unit,
    onResumeDownload: (String) -> Unit,
    onDiscardPaused: (String) -> Unit,
    onRetryDownload: (String) -> Unit,
    onClearFailed: (String) -> Unit,
) {
    val pausedList = remember(downloadManager.pausedByModelId, downloadManager.failedByModelId) {
        downloadManager.pausedByModelId.values
            .filterNot { it.modelId in downloadManager.failedByModelId }
            .toList()
    }
    val failedList = remember(downloadManager.failedByModelId) {
        downloadManager.failedByModelId.values.toList()
    }

    Column {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 12.dp, end = 4.dp, bottom = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = "${stringResource(R.string.local_model_downloads_heading)} · ${downloadManager.totalTaskCount}",
                style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.primary,
            )
            TextButton(
                onClick = onOpenQueue,
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 2.dp),
            ) {
                Text(stringResource(R.string.local_model_manage_queue))
            }
        }

        InsetGroupedCard(
            modifier = Modifier.fillMaxWidth(),
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.primary.copy(alpha = 0.2f)),
        ) {
            var renderedItems = 0

            downloadManager.activeTask?.let { active ->
                key(active.modelId, active.progress?.componentModelId) {
                    ActiveDownloadRow(
                        active = active,
                        catalogModel = catalogById[active.modelId],
                        onOpenDetail = { onOpenDetail(active.modelId) },
                        onPause = { onPauseDownload(active.modelId) },
                    )
                }
                renderedItems++
            }

            failedList.take(2).forEach { failure ->
                if (renderedItems > 0) TwoLineItemDivider(startIndent = 64.dp)
                FailedDownloadRow(
                    failure = failure,
                    catalogModel = catalogById[failure.modelId],
                    onOpenDetail = { onOpenDetail(failure.modelId) },
                    onRetry = { onRetryDownload(failure.modelId) },
                    onClear = { onClearFailed(failure.modelId) },
                )
                renderedItems++
            }

            pausedList.take(2).forEach { paused ->
                if (renderedItems > 0) TwoLineItemDivider(startIndent = 64.dp)
                PausedDownloadRow(
                    paused = paused,
                    catalogModel = catalogById[paused.modelId],
                    onOpenDetail = { onOpenDetail(paused.modelId) },
                    onResume = { onResumeDownload(paused.modelId) },
                    onDiscard = { onDiscardPaused(paused.modelId) },
                )
                renderedItems++
            }

            val remainingCount = downloadManager.queuedModels.size +
                (failedList.size - 2).coerceAtLeast(0) +
                (pausedList.size - 2).coerceAtLeast(0)
            if (remainingCount > 0) {
                if (renderedItems > 0) TwoLineItemDivider(startIndent = 16.dp)
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clickable(onClick = onOpenQueue)
                        .padding(horizontal = 16.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = stringResource(R.string.local_model_queue_more_waiting, remainingCount),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.primary,
                    )
                    Icon(
                        imageVector = SonaIcons.ChevronRight,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.size(18.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun ActiveDownloadRow(
    active: ActiveModelDownload,
    catalogModel: LocalAsrCatalogModel?,
    onOpenDetail: () -> Unit,
    onPause: () -> Unit,
) {
    val progress = active.progress
    val rawFraction = if (progress != null && progress.totalBytes > 0L &&
        progress.stage == LocalAsrDownloadStage.DOWNLOADING
    ) {
        (progress.downloadedBytes.toFloat() / progress.totalBytes).coerceIn(0f, 1f)
    } else {
        null
    }
    val animatedFraction by animateFloatAsState(
        targetValue = rawFraction ?: 0f,
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "activeDownloadRowProgress",
    )

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onOpenDetail)
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            ModelBrandLogo(
                id = active.modelId,
                modelType = catalogModel?.modelType.orEmpty(),
                groupId = catalogModel?.groupId,
                displayName = active.displayName,
                size = 38.dp,
            )
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(
                    text = active.displayName,
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                val stageText = resolveDownloadStageText(active.componentKind, progress?.stage)
                val speedText = active.speedBytesPerSec?.let(::formatTransferSpeed).orEmpty()
                val etaText = active.etaSeconds?.let { formatEtaLabel(it) }.orEmpty()
                Text(
                    text = listOf(stageText, speedText, etaText)
                        .filter { it.isNotBlank() }
                        .joinToString(" · "),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            FilledTonalIconButton(
                onClick = onPause,
                modifier = Modifier.size(36.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.Pause,
                    contentDescription = stringResource(R.string.local_model_action_pause),
                    modifier = Modifier.size(18.dp),
                )
            }
        }

        if (rawFraction == null) {
            LinearProgressIndicator(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(5.dp)
                    .clip(RoundedCornerShape(3.dp)),
            )
        } else {
            LinearProgressIndicator(
                progress = { animatedFraction },
                modifier = Modifier
                    .fillMaxWidth()
                    .height(5.dp)
                    .clip(RoundedCornerShape(3.dp)),
            )
        }

        if (progress != null && progress.totalBytes > 0L) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = "${formatLocalModelBytes(progress.downloadedBytes)} / ${formatLocalModelBytes(progress.totalBytes)}",
                    style = MaterialTheme.typography.labelSmall.copy(fontFeatureSettings = "tnum"),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (rawFraction != null) {
                    Text(
                        text = "${(rawFraction * 100).toInt()}%",
                        style = MaterialTheme.typography.labelSmall.copy(fontFeatureSettings = "tnum"),
                        fontWeight = FontWeight.Bold,
                        color = MaterialTheme.colorScheme.primary,
                    )
                }
            }
        }
    }
}

@Composable
private fun PausedDownloadRow(
    paused: InterruptedLocalAsrDownload,
    catalogModel: LocalAsrCatalogModel?,
    onOpenDetail: () -> Unit,
    onResume: () -> Unit,
    onDiscard: () -> Unit,
) {
    val name = catalogModel?.displayName ?: paused.modelId
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onOpenDetail)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ModelBrandLogo(
            id = paused.modelId,
            modelType = catalogModel?.modelType.orEmpty(),
            groupId = catalogModel?.groupId,
            displayName = name,
            size = 36.dp,
        )
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                text = name,
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            val statusText = paused.percentage?.let {
                "${stringResource(R.string.local_model_status_paused_percent, it)} · ${formatLocalModelBytes(paused.downloadedBytes)}"
            } ?: "${stringResource(R.string.local_model_status_paused)} · ${formatLocalModelBytes(paused.downloadedBytes)}"
            Text(
                text = statusText,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        FilledTonalIconButton(
            onClick = onResume,
            modifier = Modifier.size(34.dp),
        ) {
            Icon(
                imageVector = Icons.Rounded.PlayArrow,
                contentDescription = stringResource(R.string.local_model_action_resume),
                modifier = Modifier.size(18.dp),
            )
        }
        IconButton(
            onClick = onDiscard,
            modifier = Modifier.size(34.dp),
        ) {
            Icon(
                imageVector = Lucide.Trash2,
                contentDescription = stringResource(R.string.local_model_action_discard),
                tint = MaterialTheme.colorScheme.error,
                modifier = Modifier.size(18.dp),
            )
        }
    }
}

@Composable
private fun FailedDownloadRow(
    failure: ModelDownloadFailure,
    catalogModel: LocalAsrCatalogModel?,
    onOpenDetail: () -> Unit,
    onRetry: () -> Unit,
    onClear: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onOpenDetail)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ModelBrandLogo(
            id = failure.modelId,
            modelType = catalogModel?.modelType.orEmpty(),
            groupId = catalogModel?.groupId,
            displayName = failure.displayName,
            size = 36.dp,
        )
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                text = failure.displayName,
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = resolveDownloadErrorText(failure),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.error,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (failure.canRetry) {
            FilledTonalIconButton(
                onClick = onRetry,
                modifier = Modifier.size(34.dp),
            ) {
                Icon(
                    imageVector = Lucide.RefreshCw,
                    contentDescription = stringResource(R.string.local_model_action_retry),
                    modifier = Modifier.size(18.dp),
                )
            }
        }
        IconButton(
            onClick = onClear,
            modifier = Modifier.size(34.dp),
        ) {
            Icon(
                imageVector = Lucide.X,
                contentDescription = stringResource(R.string.action_dismiss),
                modifier = Modifier.size(18.dp),
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun InstalledModelRow(
    model: LocalAsrModel,
    catalogModel: LocalAsrCatalogModel?,
    isLiveDefault: Boolean,
    isBatchDefault: Boolean,
    validationResult: Boolean?,
    onClick: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ModelBrandLogo(
            id = model.id,
            modelType = model.config.modelType,
            groupId = catalogModel?.groupId,
            displayName = model.displayName,
            size = 40.dp,
        )
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = model.displayName,
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                validationResult?.let { valid ->
                    Icon(
                        imageVector = if (valid) Lucide.CircleCheck else Lucide.TriangleAlert,
                        contentDescription = stringResource(
                            if (valid) R.string.local_model_valid else R.string.local_model_invalid,
                        ),
                        tint = if (valid) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error,
                        modifier = Modifier.size(16.dp),
                    )
                }
            }
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                if (isLiveDefault) {
                    CompactMetaTag(
                        text = stringResource(R.string.local_model_default_live_badge),
                        containerColor = MaterialTheme.colorScheme.primaryContainer,
                        contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                    )
                }
                if (isBatchDefault) {
                    CompactMetaTag(
                        text = stringResource(R.string.local_model_default_batch_badge),
                        containerColor = MaterialTheme.colorScheme.primaryContainer,
                        contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                    )
                }
                if (!isLiveDefault && !isBatchDefault) {
                    ModelCapabilityTags(supportedModes = model.supportedModes)
                }
                val sizeLabel = formatLocalModelBytes(model.sizeBytes)
                Text(
                    text = sizeLabel,
                    style = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = "tnum"),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.align(Alignment.CenterVertically),
                )
            }
        }
        Icon(
            imageVector = SonaIcons.ChevronRight,
            contentDescription = null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.65f),
            modifier = Modifier.size(20.dp),
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AvailableModelFamilyCard(
    group: LocalModelFamilyGroup,
    isExpanded: Boolean,
    downloadManager: ModelDownloadManagerState,
    downloadEnabled: Boolean,
    onToggleExpanded: () -> Unit,
    onOpenDetail: (String) -> Unit,
    onDownload: (String) -> Unit,
    onPause: (String) -> Unit,
    onResume: (String) -> Unit,
    onRetry: (String) -> Unit,
    onOpenQueue: () -> Unit,
) {
    val lead = group.leadModel
    val description = resolveLocalizedFamilyDescription(group)
    val pinnedVariantIds = remember(
        group.models,
        downloadManager.activeTask?.modelId,
        downloadManager.queuedModels,
        downloadManager.pausedByModelId.keys,
        downloadManager.failedByModelId.keys,
    ) {
        group.models.mapNotNullTo(hashSetOf()) { variant ->
            val hasActivity = downloadManager.activeTask?.modelId == variant.id ||
                downloadManager.isQueued(variant.id) ||
                variant.id in downloadManager.pausedByModelId ||
                variant.id in downloadManager.failedByModelId
            if (hasActivity) variant.id else null
        }
    }
    val visibleVariants = group.visibleModels(isExpanded, pinnedVariantIds)
    val canToggleCollapse =
        group.visibleModels(expanded = false, pinnedIds = pinnedVariantIds).size < group.models.size

    InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                ModelBrandLogo(
                    id = lead.id,
                    modelType = lead.modelType,
                    groupId = lead.groupId,
                    displayName = group.familyName,
                    size = 40.dp,
                )
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            text = group.familyName,
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f, fill = false),
                        )
                        if (group.isRecommended) {
                            CompactMetaTag(
                                text = stringResource(R.string.local_model_recommended),
                                containerColor = MaterialTheme.colorScheme.primaryContainer,
                                contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                            )
                        }
                        if (group.installedSiblingCount > 0) {
                            CompactMetaTag(
                                text = pluralStringResource(
                                    R.plurals.local_model_family_installed_count,
                                    group.installedSiblingCount,
                                    group.installedSiblingCount,
                                ),
                                containerColor = MaterialTheme.colorScheme.secondaryContainer,
                                contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
                            )
                        }
                    }

                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        ModelCapabilityTags(supportedModes = group.supportedModes)
                        LanguageIsoBadges(languages = group.languages, maxVisible = 3)
                        group.labels.forEach { label ->
                            CompactMetaTag(
                                text = stringResource(modelLabelStringRes(label)),
                                containerColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                                contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }

            if (!description.isNullOrBlank()) {
                Text(
                    text = description,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }

            if (!group.hasDistinctVariantRatings) {
                ModelRatingMeters(
                    ratings = group.ratings,
                    compact = true,
                )
            }
        }

        TwoLineItemDivider(startIndent = 14.dp)

        visibleVariants.forEachIndexed { index, variant ->
            key(variant.id) {
                AvailableModelVariantRow(
                    model = variant,
                    variantLabel = formatVariantRowLabel(variant, group.familyName),
                    showLanguages = group.hasDistinctVariantLanguages,
                    showModes = group.hasDistinctVariantModes,
                    showRatings = group.hasDistinctVariantRatings,
                    activeDownload = downloadManager.activeTask?.takeIf { it.modelId == variant.id },
                    isQueued = downloadManager.isQueued(variant.id),
                    pausedDownload = downloadManager.pausedByModelId[variant.id],
                    failedDownload = downloadManager.failedByModelId[variant.id],
                    downloadEnabled = downloadEnabled,
                    onOpenDetail = { onOpenDetail(variant.id) },
                    onDownload = { onDownload(variant.id) },
                    onPause = { onPause(variant.id) },
                    onResume = { onResume(variant.id) },
                    onRetry = { onRetry(variant.id) },
                    onOpenQueue = onOpenQueue,
                )
                if (index < visibleVariants.lastIndex || canToggleCollapse) {
                    TwoLineItemDivider(startIndent = 14.dp)
                }
            }
        }

        if (canToggleCollapse) {
            val toggleLabel = if (isExpanded) {
                stringResource(R.string.local_model_family_collapse)
            } else {
                pluralStringResource(
                    R.plurals.local_model_family_expand_all,
                    group.models.size,
                    group.models.size,
                )
            }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 48.dp)
                    .clickable(role = Role.Button, onClick = onToggleExpanded)
                    .padding(horizontal = 14.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.Center,
            ) {
                Text(
                    text = toggleLabel,
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.primary,
                )
                Spacer(Modifier.width(4.dp))
                Icon(
                    imageVector = if (isExpanded) Lucide.ChevronUp else Lucide.ChevronDown,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(16.dp),
                )
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AvailableModelVariantRow(
    model: LocalAsrCatalogModel,
    variantLabel: String,
    showLanguages: Boolean,
    showModes: Boolean,
    showRatings: Boolean,
    activeDownload: ActiveModelDownload?,
    isQueued: Boolean,
    pausedDownload: InterruptedLocalAsrDownload?,
    failedDownload: ModelDownloadFailure?,
    downloadEnabled: Boolean,
    onOpenDetail: () -> Unit,
    onDownload: () -> Unit,
    onPause: () -> Unit,
    onResume: () -> Unit,
    onRetry: () -> Unit,
    onOpenQueue: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onOpenDetail)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(
                text = variantLabel,
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (showLanguages || showModes) {
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    if (showModes) {
                        ModelCapabilityTags(supportedModes = model.supportedModes)
                    }
                    if (showLanguages) {
                        LanguageIsoBadges(languages = model.languages, maxVisible = 3)
                    }
                }
            }
            if (showRatings && model.ratings != null) {
                ModelRatingMeters(
                    ratings = model.ratings,
                    compact = true,
                )
            }
        }

        AvailableModelActionButton(
            sizeLabel = model.sizeLabel,
            activeDownload = activeDownload,
            isQueued = isQueued,
            pausedDownload = pausedDownload,
            failedDownload = failedDownload,
            downloadEnabled = downloadEnabled,
            onDownload = onDownload,
            onPause = onPause,
            onResume = onResume,
            onRetry = onRetry,
            onOpenQueue = onOpenQueue,
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AvailableModelRow(
    model: LocalAsrCatalogModel,
    installedSiblingCount: Int = 0,
    activeDownload: ActiveModelDownload?,
    isQueued: Boolean,
    pausedDownload: InterruptedLocalAsrDownload?,
    failedDownload: ModelDownloadFailure?,
    downloadEnabled: Boolean,
    onOpenDetail: () -> Unit,
    onDownload: () -> Unit,
    onPause: () -> Unit,
    onResume: () -> Unit,
    onRetry: () -> Unit,
    onOpenQueue: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onOpenDetail)
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        ModelBrandLogo(
            id = model.id,
            modelType = model.modelType,
            groupId = model.groupId,
            displayName = model.displayName,
            size = 40.dp,
        )

        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(5.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = model.displayName,
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                if (model.isRecommended) {
                    CompactMetaTag(
                        text = stringResource(R.string.local_model_recommended),
                        containerColor = MaterialTheme.colorScheme.primaryContainer,
                        contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                    )
                }
                if (installedSiblingCount > 0) {
                    CompactMetaTag(
                        text = pluralStringResource(
                            R.plurals.local_model_family_installed_count,
                            installedSiblingCount,
                            installedSiblingCount,
                        ),
                        containerColor = MaterialTheme.colorScheme.secondaryContainer,
                        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
                    )
                }
            }

            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(4.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                ModelCapabilityTags(supportedModes = model.supportedModes)
                LanguageIsoBadges(languages = model.languages, maxVisible = 3)
                model.labels.forEach { label ->
                    CompactMetaTag(
                        text = stringResource(modelLabelStringRes(label)),
                        containerColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                        contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            ModelRatingMeters(
                ratings = model.ratings,
                compact = true,
            )
        }

        AvailableModelActionButton(
            sizeLabel = model.sizeLabel,
            activeDownload = activeDownload,
            isQueued = isQueued,
            pausedDownload = pausedDownload,
            failedDownload = failedDownload,
            downloadEnabled = downloadEnabled,
            onDownload = onDownload,
            onPause = onPause,
            onResume = onResume,
            onRetry = onRetry,
            onOpenQueue = onOpenQueue,
        )
    }
}

@Composable
private fun AvailableModelActionButton(
    sizeLabel: String,
    activeDownload: ActiveModelDownload?,
    isQueued: Boolean,
    pausedDownload: InterruptedLocalAsrDownload?,
    failedDownload: ModelDownloadFailure?,
    downloadEnabled: Boolean,
    onDownload: () -> Unit,
    onPause: () -> Unit,
    onResume: () -> Unit,
    onRetry: () -> Unit,
    onOpenQueue: () -> Unit,
) {
    val actionInteraction = remember { MutableInteractionSource() }

    when {
        activeDownload != null -> {
            val prog = activeDownload.progress
            val pct = prog?.takeIf { it.totalBytes > 0L }?.let {
                ((it.downloadedBytes * 100) / it.totalBytes).toInt().coerceIn(0, 100)
            }
            FilledTonalButton(
                onClick = onPause,
                shape = CircleShape,
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.Pause,
                    contentDescription = stringResource(R.string.local_model_action_pause),
                    modifier = Modifier.size(15.dp),
                )
                if (pct != null) {
                    Spacer(Modifier.width(4.dp))
                    Text(
                        text = "$pct%",
                        style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }
        }

        isQueued -> {
            FilledTonalButton(
                onClick = onOpenQueue,
                shape = CircleShape,
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
            ) {
                Text(
                    text = stringResource(R.string.local_model_status_queued),
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }

        failedDownload != null -> {
            FilledTonalButton(
                onClick = onRetry,
                enabled = downloadEnabled && failedDownload.canRetry,
                shape = CircleShape,
                colors = ButtonDefaults.filledTonalButtonColors(
                    containerColor = MaterialTheme.colorScheme.errorContainer,
                    contentColor = MaterialTheme.colorScheme.onErrorContainer,
                ),
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
            ) {
                Icon(
                    imageVector = Lucide.RefreshCw,
                    contentDescription = null,
                    modifier = Modifier.size(15.dp),
                )
                Spacer(Modifier.width(4.dp))
                Text(
                    text = if (failedDownload.canRetry) {
                        stringResource(R.string.local_model_action_retry)
                    } else {
                        stringResource(R.string.local_model_status_failed)
                    },
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }

        pausedDownload != null -> {
            FilledTonalButton(
                onClick = onResume,
                enabled = downloadEnabled,
                shape = CircleShape,
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.PlayArrow,
                    contentDescription = if (pausedDownload.percentage != null) {
                        stringResource(R.string.local_model_action_resume)
                    } else {
                        null
                    },
                    modifier = Modifier.size(15.dp),
                )
                Spacer(Modifier.width(3.dp))
                Text(
                    text = pausedDownload.percentage?.let { "$it%" }
                        ?: stringResource(R.string.local_model_action_resume),
                    style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }

        else -> {
            FilledTonalButton(
                onClick = onDownload,
                enabled = downloadEnabled,
                interactionSource = actionInteraction,
                modifier = Modifier.liquidPressFeedback(
                    interactionSource = actionInteraction,
                    enabled = downloadEnabled,
                    pressedScale = 0.94f,
                ),
                shape = CircleShape,
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
            ) {
                Icon(
                    imageVector = Lucide.Download,
                    contentDescription = stringResource(R.string.action_download_model),
                    modifier = Modifier.size(15.dp),
                )
                Spacer(Modifier.width(4.dp))
                Text(
                    text = sizeLabel,
                    style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }
    }
}
