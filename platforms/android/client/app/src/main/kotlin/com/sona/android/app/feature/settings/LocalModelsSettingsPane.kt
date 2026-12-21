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
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Memory
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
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
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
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
import com.sona.android.app.feature.settings.localmodels.modelLabelStringRes
import com.sona.android.app.feature.settings.localmodels.resolveDownloadErrorText
import com.sona.android.app.feature.settings.localmodels.resolveDownloadStageText
import com.sona.android.app.notification.SonaNotificationChannels
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.liquid.SonaConfirmSheet
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.app.ui.liquid.liquidPressFeedback
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.InterruptedLocalAsrDownload
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDeviceCapabilities
import com.sona.android.application.recording.LocalAsrDeviceTier
import com.sona.android.application.recording.LocalAsrDownloadStage
import com.sona.android.application.recording.LocalAsrModel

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
    val filterCriteria = LocalModelFilterCriteria(
        query = searchQuery,
        mode = modeFilter,
        tag = tagFilter,
    )

    val context = LocalContext.current
    var hasRequestedNotificationPermission by remember { mutableStateOf(false) }
    var pendingDownloadModelId by remember { mutableStateOf<String?>(null) }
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
    val installedById = remember(state.installedModels) {
        state.installedModels.associateBy { it.id }
    }
    val availableModels = remember(state.catalogModels, installedById) {
        state.catalogModels
            .filterNot { it.id in installedById }
            .sortedByDescending { it.isRecommended }
    }
    val filteredAvailableModels = remember(availableModels, filterCriteria) {
        filterLocalCatalogModels(availableModels, filterCriteria)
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
            catalogById = catalogById,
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
        val modelName = catalogById[modelId]?.displayName ?: modelId
        var pendingConfirm by remember { mutableStateOf(false) }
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

    Box(modifier = modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
                .align(Alignment.TopCenter)
                .widthIn(max = 720.dp)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(
                    start = 20.dp,
                    end = 20.dp,
                    top = 14.dp,
                    bottom = maxOf(navBarBottom + 16.dp, extraBottomPadding + 12.dp),
                ),
            verticalArrangement = Arrangement.spacedBy(18.dp),
        ) {
            if (shouldShowRuntimeStatus(bootstrapState)) {
                RuntimeStatusStrip(bootstrapState)
            }

            CompactDeviceStatusStrip(
                capabilities = state.deviceCapabilities,
                operationError = state.operationError,
                refreshEnabled = !state.catalogLoading,
                onRefreshCatalog = onRefreshCatalog,
            )

            AnimatedVisibility(
                visible = state.downloadManager.hasAnyTasks,
                enter = fadeIn(SonaLiquidMotion.effectsFast()) + expandVertically(SonaLiquidMotion.spatialSnappy()),
                exit = fadeOut(SonaLiquidMotion.effectsFast()) + shrinkVertically(SonaLiquidMotion.spatialSnappy()),
            ) {
                DownloadTasksGroup(
                    downloadManager = state.downloadManager,
                    catalogById = catalogById,
                    onOpenDetail = { activeDetailModelId = it },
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

            Column {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(start = 12.dp, end = 4.dp, bottom = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = "${stringResource(R.string.local_model_available_heading)} · ${filteredAvailableModels.size}",
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.primary,
                    )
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
                                imageVector = Icons.Rounded.Tune,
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
                }

                AnimatedVisibility(
                    visible = filterCriteria.isActive,
                    enter = fadeIn(SonaLiquidMotion.effectsFast()) + expandVertically(SonaLiquidMotion.spatialSnappy()),
                    exit = fadeOut(SonaLiquidMotion.effectsFast()) + shrinkVertically(SonaLiquidMotion.spatialSnappy()),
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
                        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                            filteredAvailableModels.forEachIndexed { index, model ->
                                val activeDownload = state.downloadManager.activeTask
                                    ?.takeIf { it.modelId == model.id }
                                val isQueued = state.downloadManager.isQueued(model.id)
                                val paused = state.downloadManager.pausedByModelId[model.id]
                                val failed = state.downloadManager.failedByModelId[model.id]
                                AvailableModelRow(
                                    model = model,
                                    activeDownload = activeDownload,
                                    isQueued = isQueued,
                                    pausedDownload = paused,
                                    failedDownload = failed,
                                    downloadEnabled = deviceSupported,
                                    onOpenDetail = { activeDetailModelId = model.id },
                                    onDownload = { handleDownload(model.id) },
                                    onPause = { onPauseDownload(model.id) },
                                    onResume = { onResumeDownload(model.id) },
                                    onRetry = { onRetryDownload(model.id) },
                                    onOpenQueue = { queueSheetOpen = true },
                                )
                                if (index < filteredAvailableModels.lastIndex) {
                                    TwoLineItemDivider(startIndent = 68.dp)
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
                    imageVector = Icons.Rounded.WarningAmber,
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
private fun CompactDeviceStatusStrip(
    capabilities: LocalAsrDeviceCapabilities?,
    operationError: Boolean,
    refreshEnabled: Boolean,
    onRefreshCatalog: () -> Unit,
) {
    val refreshInteraction = remember { MutableInteractionSource() }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(18.dp),
            color = MaterialTheme.colorScheme.surfaceContainerLow,
            border = BorderStroke(
                width = 0.8.dp,
                color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.3f),
            ),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 12.dp, end = 6.dp, top = 8.dp, bottom = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (capabilities != null) {
                    val (badgeBg, badgeFg, tierText) = when (capabilities.tier) {
                        LocalAsrDeviceTier.HIGH -> Triple(
                            MaterialTheme.colorScheme.primaryContainer,
                            MaterialTheme.colorScheme.onPrimaryContainer,
                            stringResource(R.string.local_device_tier_high),
                        )
                        LocalAsrDeviceTier.STANDARD -> Triple(
                            MaterialTheme.colorScheme.secondaryContainer,
                            MaterialTheme.colorScheme.onSecondaryContainer,
                            stringResource(R.string.local_device_tier_standard),
                        )
                        LocalAsrDeviceTier.LIMITED -> Triple(
                            MaterialTheme.colorScheme.tertiaryContainer,
                            MaterialTheme.colorScheme.onTertiaryContainer,
                            stringResource(R.string.local_device_tier_limited),
                        )
                    }
                    Surface(
                        shape = RoundedCornerShape(10.dp),
                        color = badgeBg,
                        contentColor = badgeFg,
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.Memory,
                                contentDescription = null,
                                modifier = Modifier.size(14.dp),
                            )
                            Text(
                                text = tierText,
                                style = MaterialTheme.typography.labelSmall,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }

                    val summaryText = listOf(
                        stringResource(R.string.local_model_device_cpu, capabilities.cpuCores),
                        stringResource(
                            R.string.local_model_device_ram,
                            formatLocalModelBytes(capabilities.totalMemoryBytes),
                        ),
                        stringResource(
                            R.string.local_model_device_free,
                            formatLocalModelBytes(capabilities.availableStorageBytes),
                        ),
                    ).joinToString(" · ")
                    val summaryA11y = stringResource(
                        R.string.local_device_summary,
                        tierText,
                        capabilities.cpuCores.toString(),
                        formatLocalModelBytes(capabilities.totalMemoryBytes),
                        formatLocalModelBytes(capabilities.availableStorageBytes),
                    )
                    Text(
                        text = summaryText,
                        style = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = "tnum"),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier
                            .weight(1f)
                            .semantics { contentDescription = summaryA11y },
                    )
                } else {
                    Text(
                        text = stringResource(R.string.settings_local_models_heading),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.weight(1f),
                    )
                }

                IconButton(
                    onClick = onRefreshCatalog,
                    enabled = refreshEnabled,
                    interactionSource = refreshInteraction,
                    modifier = Modifier
                        .size(34.dp)
                        .liquidPressFeedback(
                            interactionSource = refreshInteraction,
                            enabled = refreshEnabled,
                            pressedScale = 0.9f,
                        ),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Refresh,
                        contentDescription = stringResource(R.string.action_refresh_model_catalog),
                        modifier = Modifier.size(18.dp),
                    )
                }
            }
        }

        if (capabilities?.supported == false) {
            InlineWarningStrip(stringResource(R.string.local_device_unsupported))
        }
        if (operationError) {
            InlineWarningStrip(stringResource(R.string.local_model_operation_failed))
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
                imageVector = Icons.Rounded.WarningAmber,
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
                ActiveDownloadRow(
                    active = active,
                    catalogModel = catalogById[active.modelId],
                    onOpenDetail = { onOpenDetail(active.modelId) },
                    onPause = { onPauseDownload(active.modelId) },
                )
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
                        imageVector = Icons.AutoMirrored.Rounded.KeyboardArrowRight,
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
                imageVector = Icons.Rounded.DeleteOutline,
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
                    imageVector = Icons.Rounded.Refresh,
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
                imageVector = Icons.Rounded.Close,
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
                        imageVector = if (valid) Icons.Rounded.CheckCircle else Icons.Rounded.WarningAmber,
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
            imageVector = Icons.AutoMirrored.Rounded.KeyboardArrowRight,
            contentDescription = null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.65f),
            modifier = Modifier.size(20.dp),
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AvailableModelRow(
    model: LocalAsrCatalogModel,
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
    val actionInteraction = remember { MutableInteractionSource() }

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
            }

            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(4.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                ModelCapabilityTags(supportedModes = model.supportedModes)
                LanguageIsoBadges(languages = model.languages, maxVisible = 3)
                model.labels.firstOrNull()?.let { label ->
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
                        imageVector = Icons.Rounded.Refresh,
                        contentDescription = null,
                        modifier = Modifier.size(15.dp),
                    )
                    Spacer(Modifier.width(4.dp))
                    Text(
                        text = stringResource(R.string.local_model_action_retry),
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
                        contentDescription = null,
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
                        imageVector = Icons.Rounded.Download,
                        contentDescription = stringResource(R.string.action_download_model),
                        modifier = Modifier.size(15.dp),
                    )
                    Spacer(Modifier.width(4.dp))
                    Text(
                        text = model.sizeLabel,
                        style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }
        }
    }
}
