package com.sona.android.app.feature.settings

import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.BorderStroke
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
import androidx.compose.material.icons.automirrored.rounded.FactCheck
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Memory
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.bootstrap.SonaBootstrapUiState
import com.sona.android.app.navigation.NavMotionDirection
import com.sona.android.app.navigation.sonaDirectionalPaneTransition
import com.sona.android.app.notification.SonaNotificationChannels
import com.sona.android.app.ui.liquid.LiquidChip
import com.sona.android.app.ui.liquid.LiquidPressCard
import com.sona.android.app.ui.liquid.LiquidSegmentedControl
import com.sona.android.app.ui.liquid.SonaConfirmSheet
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.app.ui.liquid.liquidPressFeedback
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDeviceCapabilities
import com.sona.android.application.recording.LocalAsrDeviceTier
import com.sona.android.application.recording.LocalAsrDownloadProgress
import com.sona.android.application.recording.LocalAsrDownloadStage
import com.sona.android.application.recording.LocalAsrModel
import java.util.Locale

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
): List<LocalAsrCatalogModel> = when (filter) {
    LocalModelModeFilter.ALL -> models
    LocalModelModeFilter.STREAMING -> models.filter { AsrMode.STREAMING in it.supportedModes }
    LocalModelModeFilter.BATCH -> models.filter { AsrMode.BATCH in it.supportedModes }
}

private enum class LocalModelsTab {
    INSTALLED,
    CATALOG,
}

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
    onConfirmMeteredDownload: () -> Unit = {},
    onDismissMeteredDownloadDialogs: () -> Unit = {},
    extraBottomPadding: Dp = 0.dp,
) {
    val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    var pendingDeleteModelId by remember { mutableStateOf<String?>(null) }
    var activeModelSheetId by remember { mutableStateOf<String?>(null) }
    var selectedTab by rememberSaveable {
        mutableStateOf(
            if (state.installedModels.isEmpty()) LocalModelsTab.CATALOG else LocalModelsTab.INSTALLED,
        )
    }
    var modeFilter by rememberSaveable { mutableStateOf(LocalModelModeFilter.ALL) }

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
    val busy = state.operationModelId != null

    val sheetModel = activeModelSheetId?.let { id ->
        state.installedModels.firstOrNull { it.id == id }
    }
    LaunchedEffect(activeModelSheetId, sheetModel) {
        if (activeModelSheetId != null && sheetModel == null) {
            activeModelSheetId = null
        }
    }
    sheetModel?.let { model ->
        InstalledModelActionSheet(
            model = model,
            validationResult = state.validationByModelId[model.id],
            busy = busy,
            onValidate = {
                activeModelSheetId = null
                onValidateModel(model.id)
            },
            onDelete = {
                activeModelSheetId = null
                pendingDeleteModelId = model.id
            },
            onDismiss = { activeModelSheetId = null },
        )
    }

    pendingDeleteModelId?.let { modelId ->
        val modelName = state.installedModels.firstOrNull { it.id == modelId }?.displayName.orEmpty()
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
        val modelName = state.catalogModels.firstOrNull { it.id == modelId }?.displayName ?: modelId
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
        ) { dismissWithAnimation ->
            Text(
                text = stringResource(R.string.network_metered_confirm_model_message, modelName),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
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
        }
    }

    if (state.meteredDownloadBlocked) {
        SonaSnapSheet(
            onDismissRequest = onDismissMeteredDownloadDialogs,
            title = stringResource(R.string.network_metered_blocked_title),
        ) { dismissWithAnimation ->
            Text(
                text = stringResource(R.string.network_metered_blocked_message),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Button(
                onClick = dismissWithAnimation,
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(R.string.action_dismiss))
            }
        }
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(
                start = 20.dp,
                end = 20.dp,
                top = 16.dp,
                bottom = maxOf(navBarBottom + 16.dp, extraBottomPadding + 12.dp),
            ),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(
            modifier = Modifier
                .widthIn(max = 720.dp)
                .fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            if (shouldShowRuntimeStatus(bootstrapState)) {
                Surface(
                    shape = RoundedCornerShape(20.dp),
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
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        if (bootstrapState is SonaBootstrapUiState.Loading) {
                            CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                        } else {
                            Icon(
                                imageVector = Icons.Rounded.WarningAmber,
                                contentDescription = null,
                                modifier = Modifier.size(20.dp),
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
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }
                }
            }

            DeviceCapabilitiesCard(
                capabilities = state.deviceCapabilities,
                operationError = state.operationError,
                refreshEnabled = !busy && !state.catalogLoading,
                onRefreshCatalog = onRefreshCatalog,
            )

            val downloadingModel = state.downloadingModelId?.let { id ->
                state.catalogModels.firstOrNull { it.id == id }
            }
            AnimatedVisibility(
                visible = state.downloadingModelId != null,
                enter = fadeIn(SonaLiquidMotion.effectsFast()) + expandVertically(SonaLiquidMotion.spatialSnappy()),
                exit = fadeOut(SonaLiquidMotion.effectsFast()) + shrinkVertically(SonaLiquidMotion.spatialSnappy()),
            ) {
                ActiveDownloadBanner(
                    modelName = downloadingModel?.displayName ?: state.downloadingModelId.orEmpty(),
                    progress = state.downloadProgress,
                    onCancel = onCancelDownload,
                )
            }

            LiquidSegmentedControl(
                items = LocalModelsTab.entries,
                selectedItem = selectedTab,
                onItemSelected = { selectedTab = it },
                labelProvider = { tab ->
                    when (tab) {
                        LocalModelsTab.INSTALLED ->
                            "${stringResource(R.string.local_model_installed_heading)} (${state.installedModels.size})"

                        LocalModelsTab.CATALOG ->
                            "${stringResource(R.string.local_model_catalog_heading)} (${state.catalogModels.size})"
                    }
                },
            )

            val isRtl = LocalLayoutDirection.current == LayoutDirection.Rtl
            AnimatedContent(
                targetState = selectedTab,
                transitionSpec = {
                    val direction = when {
                        targetState.ordinal > initialState.ordinal -> NavMotionDirection.FORWARD
                        targetState.ordinal < initialState.ordinal -> NavMotionDirection.BACKWARD
                        else -> NavMotionDirection.NONE
                    }
                    sonaDirectionalPaneTransition(direction, isRtl = isRtl)
                },
                label = "localModelsTabBody",
            ) { tab ->
                when (tab) {
                    LocalModelsTab.INSTALLED -> InstalledModelsSection(
                        state = state,
                        busy = busy,
                        onSelectModel = onSelectModel,
                        onOpenActions = { modelId -> activeModelSheetId = modelId },
                        onBrowseCatalog = { selectedTab = LocalModelsTab.CATALOG },
                    )

                    LocalModelsTab.CATALOG -> CatalogModelsSection(
                        state = state,
                        modeFilter = modeFilter,
                        busy = busy,
                        onModeFilterChanged = { modeFilter = it },
                        onDownloadModel = handleDownload,
                        onOpenInstalled = { selectedTab = LocalModelsTab.INSTALLED },
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DeviceCapabilitiesCard(
    capabilities: LocalAsrDeviceCapabilities?,
    operationError: Boolean,
    refreshEnabled: Boolean,
    onRefreshCatalog: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val refreshInteraction = remember { MutableInteractionSource() }
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(22.dp),
        color = MaterialTheme.colorScheme.surfaceContainerLow,
        border = BorderStroke(
            width = 0.8.dp,
            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f),
        ),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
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
                        shape = RoundedCornerShape(12.dp),
                        color = badgeBg,
                        contentColor = badgeFg,
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.Memory,
                                contentDescription = null,
                                modifier = Modifier.size(15.dp),
                            )
                            Text(
                                text = tierText,
                                style = MaterialTheme.typography.labelMedium,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }
                } else {
                    Text(
                        text = stringResource(R.string.settings_local_models_heading),
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.primary,
                    )
                }

                Spacer(Modifier.weight(1f))

                IconButton(
                    onClick = onRefreshCatalog,
                    enabled = refreshEnabled,
                    interactionSource = refreshInteraction,
                    modifier = Modifier
                        .size(36.dp)
                        .liquidPressFeedback(
                            interactionSource = refreshInteraction,
                            enabled = refreshEnabled,
                            pressedScale = 0.9f,
                        ),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Refresh,
                        contentDescription = stringResource(R.string.action_refresh_model_catalog),
                        modifier = Modifier.size(20.dp),
                    )
                }
            }

            capabilities?.let { caps ->
                val tierLabel = stringResource(
                    when (caps.tier) {
                        LocalAsrDeviceTier.LIMITED -> R.string.local_device_tier_limited
                        LocalAsrDeviceTier.STANDARD -> R.string.local_device_tier_standard
                        LocalAsrDeviceTier.HIGH -> R.string.local_device_tier_high
                    },
                )
                val summaryDescription = stringResource(
                    R.string.local_device_summary,
                    tierLabel,
                    caps.cpuCores.toString(),
                    formatLocalBytes(caps.totalMemoryBytes),
                    formatLocalBytes(caps.availableStorageBytes),
                )
                FlowRow(
                    modifier = Modifier.semantics(mergeDescendants = true) {
                        contentDescription = summaryDescription
                    },
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    MetricPill(stringResource(R.string.local_model_device_cpu, caps.cpuCores))
                    MetricPill(
                        stringResource(
                            R.string.local_model_device_ram,
                            formatLocalBytes(caps.totalMemoryBytes),
                        ),
                    )
                    MetricPill(
                        stringResource(
                            R.string.local_model_device_free,
                            formatLocalBytes(caps.availableStorageBytes),
                        ),
                    )
                }

                if (!caps.supported) {
                    InlineErrorStrip(stringResource(R.string.local_device_unsupported))
                }
            }

            if (operationError) {
                InlineErrorStrip(stringResource(R.string.local_model_operation_failed))
            }
        }
    }
}

@Composable
private fun MetricPill(
    text: String,
    modifier: Modifier = Modifier,
) {
    Surface(
        modifier = modifier,
        shape = RoundedCornerShape(10.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
    ) {
        Text(
            text = text,
            style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
        )
    }
}

@Composable
private fun InlineErrorStrip(
    text: String,
    modifier: Modifier = Modifier,
) {
    Surface(
        modifier = modifier.fillMaxWidth(),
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
                modifier = Modifier.size(18.dp),
            )
            Text(
                text = text,
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
}

@Composable
private fun ActiveDownloadBanner(
    modelName: String,
    progress: LocalAsrDownloadProgress?,
    modifier: Modifier = Modifier,
    onCancel: (() -> Unit)? = null,
) {
    val rawFraction = if (progress != null && progress.totalBytes > 0) {
        (progress.downloadedBytes.toFloat() / progress.totalBytes).coerceIn(0f, 1f)
    } else {
        null
    }
    val animatedFraction by animateFloatAsState(
        targetValue = rawFraction ?: 0f,
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "activeDownloadProgress",
    )

    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(22.dp),
        color = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.55f),
        border = BorderStroke(
            width = 1.dp,
            color = MaterialTheme.colorScheme.primary.copy(alpha = 0.25f),
        ),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = modelName,
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.onSurface,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                if (rawFraction != null) {
                    Spacer(Modifier.width(8.dp))
                    Text(
                        text = "${(rawFraction * 100).toInt()}%",
                        style = MaterialTheme.typography.labelLarge.copy(fontFeatureSettings = "tnum"),
                        fontWeight = FontWeight.Bold,
                        color = MaterialTheme.colorScheme.primary,
                    )
                }
                if (onCancel != null) {
                    TextButton(onClick = onCancel) {
                        Text(stringResource(R.string.action_cancel))
                    }
                }
            }

            if (rawFraction == null) {
                LinearProgressIndicator(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(6.dp)
                        .clip(RoundedCornerShape(3.dp)),
                )
            } else {
                LinearProgressIndicator(
                    progress = { animatedFraction },
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(6.dp)
                        .clip(RoundedCornerShape(3.dp)),
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = stringResource(
                        when (progress?.stage ?: LocalAsrDownloadStage.DOWNLOADING) {
                            LocalAsrDownloadStage.DOWNLOADING -> R.string.local_model_downloading
                            LocalAsrDownloadStage.VERIFYING -> R.string.local_model_verifying
                            LocalAsrDownloadStage.INSTALLING -> R.string.local_model_installing
                        },
                    ),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (progress != null && progress.totalBytes > 0) {
                    Text(
                        text = "${formatLocalBytes(progress.downloadedBytes)} / ${formatLocalBytes(progress.totalBytes)}",
                        style = MaterialTheme.typography.labelSmall.copy(fontFeatureSettings = "tnum"),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

@Composable
private fun InstalledModelsSection(
    state: RecognitionSettingsUiState,
    busy: Boolean,
    onSelectModel: (AsrSelectionSlot, AsrModelSelection?) -> Unit,
    onOpenActions: (String) -> Unit,
    onBrowseCatalog: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (state.installedModels.isEmpty()) {
            val browseInteraction = remember { MutableInteractionSource() }
            Surface(
                shape = RoundedCornerShape(24.dp),
                color = MaterialTheme.colorScheme.surfaceContainerLow,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 24.dp, vertical = 28.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Surface(
                        shape = CircleShape,
                        color = MaterialTheme.colorScheme.surfaceContainerHigh,
                        modifier = Modifier.size(52.dp),
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            Icon(
                                imageVector = Icons.Rounded.GraphicEq,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.primary,
                                modifier = Modifier.size(26.dp),
                            )
                        }
                    }
                    Text(
                        text = stringResource(R.string.local_model_not_installed),
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Button(
                        onClick = onBrowseCatalog,
                        interactionSource = browseInteraction,
                        modifier = Modifier.liquidPressFeedback(browseInteraction, pressedScale = 0.96f),
                        shape = CircleShape,
                    ) {
                        Text(stringResource(R.string.local_model_browse_catalog))
                    }
                }
            }
        } else {
            state.installedModels.forEach { model ->
                val isLiveDefault = state.liveSelection == AsrModelSelection.Local(model.id)
                val isBatchDefault = state.batchSelection == AsrModelSelection.Local(model.id)
                InstalledModelCard(
                    model = model,
                    isLiveDefault = isLiveDefault,
                    isBatchDefault = isBatchDefault,
                    validationResult = state.validationByModelId[model.id],
                    busy = busy,
                    onToggleLiveDefault = {
                        onSelectModel(
                            AsrSelectionSlot.LIVE,
                            if (isLiveDefault) null else AsrModelSelection.Local(model.id),
                        )
                    },
                    onToggleBatchDefault = {
                        onSelectModel(
                            AsrSelectionSlot.BATCH,
                            if (isBatchDefault) null else AsrModelSelection.Local(model.id),
                        )
                    },
                    onOpenActions = { onOpenActions(model.id) },
                )
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun InstalledModelCard(
    model: LocalAsrModel,
    isLiveDefault: Boolean,
    isBatchDefault: Boolean,
    validationResult: Boolean?,
    busy: Boolean,
    onToggleLiveDefault: () -> Unit,
    onToggleBatchDefault: () -> Unit,
    onOpenActions: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val isActiveDefault = isLiveDefault || isBatchDefault
    val containerColor by animateColorAsState(
        targetValue = if (isActiveDefault) {
            MaterialTheme.colorScheme.surfaceContainerHigh
        } else {
            MaterialTheme.colorScheme.surfaceContainerLow
        },
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "installedModelBg",
    )
    val borderColor by animateColorAsState(
        targetValue = if (isActiveDefault) {
            MaterialTheme.colorScheme.primary.copy(alpha = 0.35f)
        } else {
            MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.32f)
        },
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "installedModelBorder",
    )

    LiquidPressCard(
        onClick = onOpenActions,
        modifier = modifier,
        shape = RoundedCornerShape(22.dp),
        containerColor = containerColor,
        border = BorderStroke(if (isActiveDefault) 1.dp else 0.8.dp, borderColor),
        pressedScale = 0.985f,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 16.dp, end = 8.dp, top = 14.dp, bottom = 14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Text(
                        text = model.displayName,
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        CapabilityBadges(supportedModes = model.supportedModes)
                        Text(
                            text = stringResource(
                                R.string.local_model_details,
                                model.config.modelType,
                                formatLocalBytes(model.sizeBytes),
                            ),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }

                validationResult?.let { valid ->
                    Icon(
                        imageVector = if (valid) Icons.Rounded.CheckCircle else Icons.Rounded.WarningAmber,
                        contentDescription = stringResource(
                            if (valid) R.string.local_model_valid else R.string.local_model_invalid,
                        ),
                        tint = if (valid) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error,
                        modifier = Modifier.size(20.dp),
                    )
                }

                IconButton(
                    onClick = onOpenActions,
                    enabled = !busy,
                    modifier = Modifier.size(40.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.MoreVert,
                        contentDescription = stringResource(R.string.action_more_options),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            if (model.supports(AsrMode.STREAMING) || model.supports(AsrMode.BATCH)) {
                FlowRow(
                    modifier = Modifier.padding(end = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    if (model.supports(AsrMode.STREAMING)) {
                        LiquidChip(
                            label = stringResource(
                                if (isLiveDefault) R.string.model_default_live_active else R.string.model_set_default_live,
                            ),
                            selected = isLiveDefault,
                            onClick = onToggleLiveDefault,
                            enabled = !busy,
                            role = Role.Checkbox,
                            leadingIcon = if (isLiveDefault) {
                                {
                                    Icon(
                                        imageVector = Icons.Rounded.Check,
                                        contentDescription = null,
                                        modifier = Modifier.size(16.dp),
                                    )
                                }
                            } else {
                                null
                            },
                        )
                    }
                    if (model.supports(AsrMode.BATCH)) {
                        LiquidChip(
                            label = stringResource(
                                if (isBatchDefault) R.string.model_default_batch_active else R.string.model_set_default_batch,
                            ),
                            selected = isBatchDefault,
                            onClick = onToggleBatchDefault,
                            enabled = !busy,
                            role = Role.Checkbox,
                            leadingIcon = if (isBatchDefault) {
                                {
                                    Icon(
                                        imageVector = Icons.Rounded.Check,
                                        contentDescription = null,
                                        modifier = Modifier.size(16.dp),
                                    )
                                }
                            } else {
                                null
                            },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun InstalledModelActionSheet(
    model: LocalAsrModel,
    validationResult: Boolean?,
    busy: Boolean,
    onValidate: () -> Unit,
    onDelete: () -> Unit,
    onDismiss: () -> Unit,
) {
    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = model.displayName,
        skipPartiallyExpanded = true,
    ) {
        Text(
            text = stringResource(
                R.string.local_model_details,
                model.config.modelType,
                formatLocalBytes(model.sizeBytes),
            ),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )

        validationResult?.let { valid ->
            Surface(
                shape = RoundedCornerShape(14.dp),
                color = if (valid) {
                    MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.65f)
                } else {
                    MaterialTheme.colorScheme.errorContainer
                },
                contentColor = if (valid) {
                    MaterialTheme.colorScheme.onPrimaryContainer
                } else {
                    MaterialTheme.colorScheme.onErrorContainer
                },
                modifier = Modifier.fillMaxWidth(),
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = if (valid) Icons.Rounded.CheckCircle else Icons.Rounded.WarningAmber,
                        contentDescription = null,
                        modifier = Modifier.size(18.dp),
                    )
                    Text(
                        text = stringResource(
                            if (valid) R.string.local_model_valid else R.string.local_model_invalid,
                        ),
                        style = MaterialTheme.typography.bodyMedium,
                        fontWeight = FontWeight.Medium,
                    )
                }
            }
        }

        LiquidPressCard(
            onClick = { if (!busy) onValidate() },
            enabled = !busy,
            shape = RoundedCornerShape(18.dp),
            containerColor = MaterialTheme.colorScheme.surfaceContainer,
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Icon(
                    imageVector = Icons.AutoMirrored.Rounded.FactCheck,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                )
                Text(
                    text = stringResource(R.string.action_validate_model),
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }

        LiquidPressCard(
            onClick = { if (!busy) onDelete() },
            enabled = !busy,
            shape = RoundedCornerShape(18.dp),
            containerColor = MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.55f),
            contentColor = MaterialTheme.colorScheme.onErrorContainer,
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.DeleteOutline,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.error,
                )
                Text(
                    text = stringResource(R.string.action_delete_model),
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.error,
                )
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun CatalogModelsSection(
    state: RecognitionSettingsUiState,
    modeFilter: LocalModelModeFilter,
    busy: Boolean,
    onModeFilterChanged: (LocalModelModeFilter) -> Unit,
    onDownloadModel: (String) -> Unit,
    onOpenInstalled: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val filteredCatalog = remember(state.catalogModels, modeFilter) {
        filterLocalCatalogModels(state.catalogModels, modeFilter)
    }

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            LocalModelModeFilter.entries.forEach { filter ->
                LiquidChip(
                    label = stringResource(
                        when (filter) {
                            LocalModelModeFilter.ALL -> R.string.local_model_mode_all
                            LocalModelModeFilter.STREAMING -> R.string.local_model_mode_streaming
                            LocalModelModeFilter.BATCH -> R.string.local_model_mode_batch
                        },
                    ),
                    selected = modeFilter == filter,
                    onClick = { onModeFilterChanged(filter) },
                )
            }
        }

        if (state.catalogLoading && filteredCatalog.isEmpty()) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(vertical = 28.dp),
                contentAlignment = Alignment.Center,
            ) {
                CircularProgressIndicator(modifier = Modifier.size(28.dp), strokeWidth = 2.5.dp)
            }
        } else if (filteredCatalog.isEmpty()) {
            Surface(
                shape = RoundedCornerShape(20.dp),
                color = MaterialTheme.colorScheme.surfaceContainerLow,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(
                    text = stringResource(R.string.local_model_empty_mode_filter),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 20.dp, vertical = 20.dp),
                )
            }
        } else {
            val installedIds = remember(state.installedModels) {
                state.installedModels.map { it.id }.toSet()
            }
            filteredCatalog.forEach { model ->
                val installed = model.id in installedIds
                val downloading = state.downloadingModelId == model.id
                CatalogModelCard(
                    model = model,
                    installed = installed,
                    downloading = downloading,
                    downloadProgress = if (downloading) state.downloadProgress else null,
                    downloadEnabled = !busy && state.deviceCapabilities?.supported != false,
                    onDownload = { onDownloadModel(model.id) },
                    onOpenInstalled = onOpenInstalled,
                )
            }
        }
    }
}

@Composable
private fun CatalogModelCard(
    model: LocalAsrCatalogModel,
    installed: Boolean,
    downloading: Boolean,
    downloadProgress: LocalAsrDownloadProgress?,
    downloadEnabled: Boolean,
    onDownload: () -> Unit,
    onOpenInstalled: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val downloadInteraction = remember { MutableInteractionSource() }
    val rawFraction = if (downloading && downloadProgress != null && downloadProgress.totalBytes > 0) {
        (downloadProgress.downloadedBytes.toFloat() / downloadProgress.totalBytes).coerceIn(0f, 1f)
    } else {
        null
    }
    val animatedFraction by animateFloatAsState(
        targetValue = rawFraction ?: 0f,
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "catalogItemDownloadProgress",
    )

    LiquidPressCard(
        onClick = when {
            installed -> onOpenInstalled
            !downloading && downloadEnabled -> onDownload
            else -> null
        },
        modifier = modifier,
        shape = RoundedCornerShape(22.dp),
        containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
        border = BorderStroke(
            width = 0.8.dp,
            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.32f),
        ),
        pressedScale = 0.985f,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            text = model.displayName,
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f, fill = false),
                        )
                        if (model.isRecommended) {
                            Surface(
                                shape = RoundedCornerShape(8.dp),
                                color = MaterialTheme.colorScheme.primaryContainer,
                                contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                            ) {
                                Text(
                                    text = stringResource(R.string.local_model_recommended),
                                    style = MaterialTheme.typography.labelSmall,
                                    fontWeight = FontWeight.Bold,
                                    modifier = Modifier.padding(horizontal = 7.dp, vertical = 2.dp),
                                )
                            }
                        }
                    }

                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        CapabilityBadges(supportedModes = model.supportedModes)
                        val langSummary = model.languageSummary()
                        val metaText = if (langSummary.isNotBlank()) {
                            "${model.modelType} · $langSummary"
                        } else {
                            model.modelType
                        }
                        Text(
                            text = metaText,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }

                when {
                    installed -> Surface(
                        shape = CircleShape,
                        color = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.7f),
                        contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.Check,
                                contentDescription = null,
                                modifier = Modifier.size(16.dp),
                            )
                            Text(
                                text = stringResource(R.string.local_model_downloaded),
                                style = MaterialTheme.typography.labelMedium,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }

                    downloading -> Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(18.dp),
                            strokeWidth = 2.dp,
                        )
                        if (rawFraction != null) {
                            Text(
                                text = "${(rawFraction * 100).toInt()}%",
                                style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                                fontWeight = FontWeight.Bold,
                                color = MaterialTheme.colorScheme.primary,
                            )
                        }
                    }

                    else -> FilledTonalButton(
                        onClick = onDownload,
                        enabled = downloadEnabled,
                        interactionSource = downloadInteraction,
                        modifier = Modifier.liquidPressFeedback(
                            interactionSource = downloadInteraction,
                            enabled = downloadEnabled,
                            pressedScale = 0.94f,
                        ),
                        shape = CircleShape,
                        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Download,
                            contentDescription = stringResource(R.string.action_download_model),
                            modifier = Modifier.size(16.dp),
                        )
                        Spacer(Modifier.width(5.dp))
                        Text(
                            text = model.sizeLabel,
                            style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }
            }

            if (downloading) {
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
            }
        }
    }
}

@Composable
private fun CapabilityBadges(
    supportedModes: Set<AsrMode>,
    modifier: Modifier = Modifier,
) {
    Row(
        modifier = modifier,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (AsrMode.STREAMING in supportedModes) {
            CapabilityTag(
                text = stringResource(R.string.local_model_mode_streaming),
                containerColor = MaterialTheme.colorScheme.secondaryContainer,
                contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
            )
        }
        if (AsrMode.BATCH in supportedModes) {
            CapabilityTag(
                text = stringResource(R.string.local_model_mode_batch),
                containerColor = MaterialTheme.colorScheme.tertiaryContainer,
                contentColor = MaterialTheme.colorScheme.onTertiaryContainer,
            )
        }
    }
}

@Composable
private fun CapabilityTag(
    text: String,
    containerColor: Color,
    contentColor: Color,
    modifier: Modifier = Modifier,
) {
    Surface(
        modifier = modifier,
        shape = RoundedCornerShape(6.dp),
        color = containerColor,
        contentColor = contentColor,
    ) {
        Text(
            text = text,
            style = MaterialTheme.typography.labelSmall,
            fontWeight = FontWeight.Medium,
            modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
        )
    }
}

private fun formatLocalBytes(bytes: Long): String {
    if (bytes <= 0) return "--"
    val gib = bytes.toDouble() / (1_024 * 1_024 * 1_024)
    return if (gib >= 1) {
        String.format(Locale.getDefault(), "%.1f GB", gib)
    } else {
        String.format(Locale.getDefault(), "%.0f MB", bytes.toDouble() / (1_024 * 1_024))
    }
}
