package com.sona.android.app.feature.settings

import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.material.icons.rounded.ExpandLess
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.bootstrap.SonaBootstrapUiState
import com.sona.android.app.notification.SonaNotificationChannels
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.LocalAsrDeviceTier
import com.sona.android.application.recording.LocalAsrDownloadStage
import java.util.Locale

internal fun shouldShowRuntimeStatus(bootstrapState: SonaBootstrapUiState): Boolean =
    bootstrapState !is SonaBootstrapUiState.Ready || !bootstrapState.snapshot.localRuntimePackaged

@OptIn(ExperimentalLayoutApi::class)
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
    onConfirmMeteredDownload: () -> Unit = {},
    onDismissMeteredDownloadDialogs: () -> Unit = {},
    extraBottomPadding: Dp = 0.dp,
) {
    val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    var pendingDeleteModelId by remember { mutableStateOf<String?>(null) }
    var catalogExpanded by remember {
        mutableStateOf(state.installedModels.isEmpty() || state.downloadingModelId != null)
    }
    LaunchedEffect(state.downloadingModelId) {
        if (state.downloadingModelId != null) {
            catalogExpanded = true
        }
    }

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

    pendingDeleteModelId?.let { modelId ->
        val modelName = state.installedModels.firstOrNull { it.id == modelId }?.displayName.orEmpty()
        AlertDialog(
            onDismissRequest = { pendingDeleteModelId = null },
            title = { Text(stringResource(R.string.local_model_delete_title)) },
            text = { Text(stringResource(R.string.local_model_delete_message, modelName)) },
            confirmButton = {
                TextButton(
                    onClick = {
                        pendingDeleteModelId = null
                        onDeleteModel(modelId)
                    },
                ) {
                    Text(stringResource(R.string.action_delete))
                }
            },
            dismissButton = {
                TextButton(onClick = { pendingDeleteModelId = null }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }

    state.pendingMeteredDownloadModelId?.let { modelId ->
        val modelName = state.catalogModels.firstOrNull { it.id == modelId }?.displayName ?: modelId
        AlertDialog(
            onDismissRequest = onDismissMeteredDownloadDialogs,
            title = { Text(stringResource(R.string.network_metered_confirm_title)) },
            text = { Text(stringResource(R.string.network_metered_confirm_model_message, modelName)) },
            confirmButton = {
                TextButton(onClick = onConfirmMeteredDownload) {
                    Text(stringResource(R.string.action_download_model))
                }
            },
            dismissButton = {
                TextButton(onClick = onDismissMeteredDownloadDialogs) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }

    if (state.meteredDownloadBlocked) {
        AlertDialog(
            onDismissRequest = onDismissMeteredDownloadDialogs,
            title = { Text(stringResource(R.string.network_metered_blocked_title)) },
            text = { Text(stringResource(R.string.network_metered_blocked_message)) },
            confirmButton = {
                TextButton(onClick = onDismissMeteredDownloadDialogs) {
                    Text(stringResource(R.string.action_dismiss))
                }
            },
        )
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(
                start = 24.dp,
                end = 24.dp,
                top = 20.dp,
                bottom = maxOf(navBarBottom + 16.dp, extraBottomPadding + 12.dp),
            ),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(
            modifier = Modifier
                .widthIn(max = 720.dp)
                .fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            if (shouldShowRuntimeStatus(bootstrapState)) {
                InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                    Row(
                        modifier = Modifier.padding(16.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        if (bootstrapState is SonaBootstrapUiState.Loading) {
                            CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                        } else {
                            Icon(
                                imageVector = Icons.Rounded.WarningAmber,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.error,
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

            InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                Column(
                    modifier = Modifier.padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = stringResource(R.string.local_model_installed_heading),
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.SemiBold,
                            color = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.weight(1f),
                        )
                        IconButton(onClick = onRefreshCatalog, enabled = !busy && !state.catalogLoading) {
                            Icon(
                                Icons.Rounded.Refresh,
                                contentDescription = stringResource(R.string.action_refresh_model_catalog),
                            )
                        }
                    }

                    state.deviceCapabilities?.let { capabilities ->
                        val tier = stringResource(
                            when (capabilities.tier) {
                                LocalAsrDeviceTier.LIMITED -> R.string.local_device_tier_limited
                                LocalAsrDeviceTier.STANDARD -> R.string.local_device_tier_standard
                                LocalAsrDeviceTier.HIGH -> R.string.local_device_tier_high
                            },
                        )
                        Text(
                            text = stringResource(
                                R.string.local_device_summary,
                                tier,
                                capabilities.cpuCores.toString(),
                                formatLocalBytes(capabilities.totalMemoryBytes),
                                formatLocalBytes(capabilities.availableStorageBytes),
                            ),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        if (!capabilities.supported) {
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                Icon(
                                    Icons.Rounded.WarningAmber,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.error,
                                )
                                Text(
                                    text = stringResource(R.string.local_device_unsupported),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.error,
                                )
                            }
                        }
                    }

                    if (state.operationError) {
                        Text(
                            text = stringResource(R.string.local_model_operation_failed),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.error,
                        )
                    }

                    if (state.installedModels.isEmpty()) {
                        Text(
                            text = stringResource(R.string.local_model_not_installed),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    } else {
                        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                            state.installedModels.forEach { model ->
                                val isLiveDefault = state.liveSelection == AsrModelSelection.Local(model.id)
                                val isBatchDefault = state.batchSelection == AsrModelSelection.Local(model.id)
                                Surface(
                                    shape = RoundedCornerShape(14.dp),
                                    color = MaterialTheme.colorScheme.surfaceContainerLow,
                                    modifier = Modifier.fillMaxWidth(),
                                ) {
                                    Column(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(14.dp),
                                        verticalArrangement = Arrangement.spacedBy(8.dp),
                                    ) {
                                        Row(
                                            modifier = Modifier.fillMaxWidth(),
                                            verticalAlignment = Alignment.CenterVertically,
                                        ) {
                                            Column(modifier = Modifier.weight(1f)) {
                                                Text(
                                                    text = model.displayName,
                                                    style = MaterialTheme.typography.titleSmall,
                                                    fontWeight = FontWeight.SemiBold,
                                                )
                                                Spacer(Modifier.height(2.dp))
                                                Text(
                                                    text = stringResource(
                                                        R.string.local_model_details,
                                                        model.config.modelType,
                                                        formatLocalBytes(model.sizeBytes),
                                                    ),
                                                    style = MaterialTheme.typography.bodySmall,
                                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                                )
                                            }
                                            state.validationByModelId[model.id]?.let { valid ->
                                                Icon(
                                                    imageVector = if (valid) Icons.Rounded.CheckCircle else Icons.Rounded.WarningAmber,
                                                    contentDescription = stringResource(
                                                        if (valid) R.string.local_model_valid else R.string.local_model_invalid,
                                                    ),
                                                    tint = if (valid) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error,
                                                    modifier = Modifier.size(20.dp),
                                                )
                                                Spacer(Modifier.width(4.dp))
                                            }
                                            IconButton(
                                                onClick = { onValidateModel(model.id) },
                                                enabled = !busy,
                                            ) {
                                                Icon(
                                                    Icons.AutoMirrored.Rounded.FactCheck,
                                                    contentDescription = stringResource(R.string.action_validate_model),
                                                )
                                            }
                                            IconButton(
                                                onClick = { pendingDeleteModelId = model.id },
                                                enabled = !busy,
                                            ) {
                                                Icon(
                                                    Icons.Rounded.DeleteOutline,
                                                    contentDescription = stringResource(R.string.action_delete_model),
                                                    tint = MaterialTheme.colorScheme.error,
                                                )
                                            }
                                        }

                                        FlowRow(
                                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                                            verticalArrangement = Arrangement.spacedBy(4.dp),
                                        ) {
                                            if (model.supports(AsrMode.STREAMING)) {
                                                FilterChip(
                                                    selected = isLiveDefault,
                                                    enabled = !busy,
                                                    onClick = {
                                                        onSelectModel(
                                                            AsrSelectionSlot.LIVE,
                                                            if (isLiveDefault) null else AsrModelSelection.Local(model.id),
                                                        )
                                                    },
                                                    leadingIcon = if (isLiveDefault) {
                                                        {
                                                            Icon(
                                                                Icons.Rounded.Check,
                                                                contentDescription = null,
                                                                modifier = Modifier.size(16.dp),
                                                            )
                                                        }
                                                    } else null,
                                                    label = {
                                                        Text(
                                                            stringResource(
                                                                if (isLiveDefault) R.string.model_default_live_active
                                                                else R.string.model_set_default_live,
                                                            ),
                                                        )
                                                    },
                                                )
                                            }
                                            if (model.supports(AsrMode.BATCH)) {
                                                FilterChip(
                                                    selected = isBatchDefault,
                                                    enabled = !busy,
                                                    onClick = {
                                                        onSelectModel(
                                                            AsrSelectionSlot.BATCH,
                                                            if (isBatchDefault) null else AsrModelSelection.Local(model.id),
                                                        )
                                                    },
                                                    leadingIcon = if (isBatchDefault) {
                                                        {
                                                            Icon(
                                                                Icons.Rounded.Check,
                                                                contentDescription = null,
                                                                modifier = Modifier.size(16.dp),
                                                            )
                                                        }
                                                    } else null,
                                                    label = {
                                                        Text(
                                                            stringResource(
                                                                if (isBatchDefault) R.string.model_default_batch_active
                                                                else R.string.model_set_default_batch,
                                                            ),
                                                        )
                                                    },
                                                )
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    HorizontalDivider(modifier = Modifier.padding(vertical = 4.dp))

                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(12.dp))
                            .clickable { catalogExpanded = !catalogExpanded }
                            .padding(vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = stringResource(R.string.local_model_catalog_heading),
                            style = MaterialTheme.typography.labelLarge,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.weight(1f),
                        )
                        Surface(
                            shape = RoundedCornerShape(8.dp),
                            color = MaterialTheme.colorScheme.tertiaryContainer,
                        ) {
                            Text(
                                text = "${state.catalogModels.size}",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onTertiaryContainer,
                                fontWeight = FontWeight.Bold,
                                modifier = Modifier.padding(horizontal = 7.dp, vertical = 2.dp),
                            )
                        }
                        Icon(
                            imageVector = if (catalogExpanded) Icons.Rounded.ExpandLess else Icons.Rounded.ExpandMore,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }

                    AnimatedVisibility(visible = catalogExpanded) {
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            if (state.catalogLoading) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.Center,
                                ) {
                                    CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.5.dp)
                                }
                            }

                            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                state.catalogModels.forEach { model ->
                                    val installed = state.installedModels.any { it.id == model.id }
                                    val downloading = state.downloadingModelId == model.id
                                    Surface(
                                        shape = RoundedCornerShape(12.dp),
                                        color = MaterialTheme.colorScheme.surfaceContainerLow,
                                        modifier = Modifier.fillMaxWidth(),
                                    ) {
                                        Column(
                                            modifier = Modifier
                                                .fillMaxWidth()
                                                .padding(12.dp),
                                            verticalArrangement = Arrangement.spacedBy(8.dp),
                                        ) {
                                            Row(
                                                modifier = Modifier.fillMaxWidth(),
                                                verticalAlignment = Alignment.CenterVertically,
                                            ) {
                                                Column(modifier = Modifier.weight(1f)) {
                                                    Row(
                                                        verticalAlignment = Alignment.CenterVertically,
                                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                                    ) {
                                                        Text(
                                                            text = model.displayName,
                                                            style = MaterialTheme.typography.titleSmall,
                                                            fontWeight = FontWeight.SemiBold,
                                                        )
                                                        if (model.isRecommended) {
                                                            Surface(
                                                                shape = RoundedCornerShape(6.dp),
                                                                color = MaterialTheme.colorScheme.primaryContainer,
                                                            ) {
                                                                Text(
                                                                    text = stringResource(R.string.local_model_recommended),
                                                                    style = MaterialTheme.typography.labelSmall,
                                                                    color = MaterialTheme.colorScheme.onPrimaryContainer,
                                                                    fontWeight = FontWeight.Bold,
                                                                    modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                                                                )
                                                            }
                                                        }
                                                    }
                                                    Spacer(Modifier.height(4.dp))
                                                    Row(
                                                        verticalAlignment = Alignment.CenterVertically,
                                                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                                                    ) {
                                                        Text(
                                                            text = model.sizeLabel,
                                                            style = MaterialTheme.typography.labelMedium,
                                                            fontWeight = FontWeight.SemiBold,
                                                            color = MaterialTheme.colorScheme.primary,
                                                        )
                                                        val langSummary = model.languageSummary()
                                                        if (langSummary.isNotBlank()) {
                                                            Text(
                                                                text = "·",
                                                                style = MaterialTheme.typography.labelMedium,
                                                                color = MaterialTheme.colorScheme.outline,
                                                            )
                                                            Text(
                                                                text = langSummary,
                                                                style = MaterialTheme.typography.bodySmall,
                                                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                                                maxLines = 1,
                                                                overflow = TextOverflow.Ellipsis,
                                                                modifier = Modifier.weight(1f, fill = false),
                                                            )
                                                        }
                                                    }
                                                }

                                                Spacer(Modifier.width(8.dp))

                                                if (installed) {
                                                    Surface(
                                                        shape = CircleShape,
                                                        color = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.5f),
                                                        modifier = Modifier.size(36.dp),
                                                    ) {
                                                        Box(contentAlignment = Alignment.Center) {
                                                            Icon(
                                                                imageVector = Icons.Rounded.Check,
                                                                contentDescription = stringResource(R.string.local_model_downloaded),
                                                                tint = MaterialTheme.colorScheme.primary,
                                                                modifier = Modifier.size(20.dp),
                                                            )
                                                        }
                                                    }
                                                } else if (downloading) {
                                                    Box(
                                                        modifier = Modifier.size(36.dp),
                                                        contentAlignment = Alignment.Center,
                                                    ) {
                                                        CircularProgressIndicator(
                                                            modifier = Modifier.size(24.dp),
                                                            strokeWidth = 2.5.dp,
                                                        )
                                                    }
                                                } else {
                                                    FilledTonalIconButton(
                                                        onClick = { handleDownload(model.id) },
                                                        enabled = !busy && state.deviceCapabilities?.supported != false,
                                                        modifier = Modifier.size(36.dp),
                                                    ) {
                                                        Icon(
                                                            imageVector = Icons.Rounded.Download,
                                                            contentDescription = stringResource(R.string.action_download_model),
                                                            modifier = Modifier.size(20.dp),
                                                        )
                                                    }
                                                }
                                            }

                                            if (downloading) {
                                                val progress = state.downloadProgress
                                                val fraction = if (progress != null && progress.totalBytes > 0) {
                                                    (progress.downloadedBytes.toFloat() / progress.totalBytes).coerceIn(0f, 1f)
                                                } else {
                                                    null
                                                }
                                                Spacer(Modifier.height(2.dp))
                                                if (fraction == null) {
                                                    LinearProgressIndicator(
                                                        modifier = Modifier
                                                            .fillMaxWidth()
                                                            .height(6.dp)
                                                            .clip(RoundedCornerShape(3.dp)),
                                                    )
                                                } else {
                                                    LinearProgressIndicator(
                                                        progress = { fraction },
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
                                                        text = if (progress != null) {
                                                            stringResource(
                                                                when (progress.stage) {
                                                                    LocalAsrDownloadStage.DOWNLOADING -> R.string.local_model_downloading
                                                                    LocalAsrDownloadStage.VERIFYING -> R.string.local_model_verifying
                                                                    LocalAsrDownloadStage.INSTALLING -> R.string.local_model_installing
                                                                },
                                                            )
                                                        } else {
                                                            stringResource(R.string.local_model_downloading)
                                                        },
                                                        style = MaterialTheme.typography.bodySmall,
                                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                                    )
                                                    if (progress != null && progress.totalBytes > 0) {
                                                        Text(
                                                            text = "${(fraction?.times(100))?.toInt() ?: 0}% · ${formatLocalBytes(progress.downloadedBytes)} / ${formatLocalBytes(progress.totalBytes)}",
                                                            style = MaterialTheme.typography.labelSmall,
                                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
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
            }
        }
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
