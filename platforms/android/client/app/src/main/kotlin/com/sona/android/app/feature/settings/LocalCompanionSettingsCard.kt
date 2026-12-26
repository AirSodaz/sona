package com.sona.android.app.feature.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.AudioLines
import com.composables.icons.lucide.CircleCheck
import com.composables.icons.lucide.Download
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Pause
import com.composables.icons.lucide.Trash2
import com.composables.icons.lucide.TriangleAlert
import com.composables.icons.lucide.X
import com.sona.android.app.R
import com.sona.android.app.feature.settings.localmodels.LanguageIsoBadges
import com.sona.android.app.feature.settings.localmodels.ModelDownloadManagerState
import com.sona.android.app.feature.settings.localmodels.ModelRatingMeters
import com.sona.android.app.feature.settings.localmodels.engineDisplayLabel
import com.sona.android.app.feature.settings.localmodels.formatLocalModelBytes
import com.sona.android.app.feature.settings.localmodels.resolveDownloadErrorText
import com.sona.android.app.feature.settings.localmodels.resolveDownloadStageText
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SonaIcons
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.liquid.LiquidSegmentedControl
import com.sona.android.app.ui.liquid.SonaConfirmSheet
import com.sona.android.app.ui.liquid.SonaSheetOptionDefaults
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.app.ui.liquid.SonaTagTone
import com.sona.android.app.ui.liquid.SonaTonalTag
import com.sona.android.application.recording.CompanionModelCatalogItem
import com.sona.android.application.recording.CompanionModelKind
import com.sona.android.application.recording.CompanionScenario
import com.sona.android.application.recording.InstalledCompanionModel
import com.sona.android.application.recording.LocalAsrDownloadStage
import com.sona.android.application.recording.LocalAsrModelRatings
import com.sona.android.application.recording.LocalCompanionConfig
import com.sona.android.application.recording.effectiveCompanionModel

@Composable
internal fun LocalCompanionSettingsSection(
    config: LocalCompanionConfig,
    catalogModels: List<CompanionModelCatalogItem>,
    installedModels: List<InstalledCompanionModel>,
    downloadManager: ModelDownloadManagerState,
    onSelectCompanionModel: (CompanionScenario, CompanionModelKind, String) -> Unit,
    onDownloadCompanionModel: (String) -> Unit,
    onPauseDownload: (String) -> Unit,
    onDeleteCompanionModel: (String) -> Unit,
    modifier: Modifier = Modifier,
    validationByModelId: Map<String, Boolean> = emptyMap(),
    validatingModelIds: Set<String> = emptySet(),
    deletingModelIds: Set<String> = emptySet(),
    onValidateCompanionModel: (String) -> Unit = {},
    onDiscardPausedDownload: (String) -> Unit = {},
    onCancelQueuedDownload: (String) -> Unit = {},
    liveModelRequiresVad: Boolean = false,
    liveModelRequiresPunctuation: Boolean = false,
    batchModelRequiresVad: Boolean = false,
    batchModelRequiresPunctuation: Boolean = false,
) {
    var scenario by rememberSaveable { mutableStateOf(CompanionScenario.LIVE) }
    var pickerKind by remember { mutableStateOf<CompanionModelKind?>(null) }
    var pendingDeleteId by remember { mutableStateOf<String?>(null) }

    val installedById = remember(installedModels) { installedModels.associateBy { it.id } }
    val catalogById = remember(catalogModels) { catalogModels.associateBy { it.id } }

    val effectiveVad = remember(config, scenario, installedModels) {
        effectiveCompanionModel(config, scenario, CompanionModelKind.VAD, installedModels)
    }
    val effectivePunct = remember(config, scenario, installedModels) {
        effectiveCompanionModel(config, scenario, CompanionModelKind.PUNCTUATION, installedModels)
    }

    val requiresVad = if (scenario == CompanionScenario.LIVE) liveModelRequiresVad else batchModelRequiresVad
    val requiresPunct = if (scenario == CompanionScenario.LIVE) liveModelRequiresPunctuation else batchModelRequiresPunctuation
    val missingRequiredVad = requiresVad && effectiveVad == null
    val missingRequiredPunct = requiresPunct && effectivePunct == null

    val vadLabel = effectiveVad?.let { installed ->
        catalogById[installed.id]?.displayLabel ?: installed.name
    } ?: stringResource(
        if (missingRequiredVad) {
            R.string.companion_model_missing_required
        } else {
            R.string.companion_model_not_installed
        },
    )
    val punctLabel = effectivePunct?.let { installed ->
        catalogById[installed.id]?.displayLabel ?: installed.name
    } ?: stringResource(
        if (missingRequiredPunct) {
            R.string.companion_model_missing_required
        } else {
            R.string.companion_model_not_installed
        },
    )

    Column(modifier = modifier.fillMaxWidth()) {
        SettingsCategoryHeader(title = stringResource(R.string.companion_settings_header))
        InsetGroupedCard {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 14.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = Lucide.AudioLines,
                        contentDescription = null,
                        tint = if (missingRequiredVad || missingRequiredPunct) {
                            MaterialTheme.colorScheme.error
                        } else {
                            MaterialTheme.colorScheme.primary
                        },
                        modifier = Modifier.size(18.dp),
                    )
                    Column(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        Text(
                            text = stringResource(R.string.companion_settings_title),
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            text = stringResource(R.string.companion_settings_hint),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }

                LiquidSegmentedControl(
                    items = CompanionScenario.entries,
                    selectedItem = scenario,
                    onItemSelected = { scenario = it },
                    labelProvider = {
                        stringResource(
                            if (it == CompanionScenario.LIVE) {
                                R.string.speaker_scenario_live
                            } else {
                                R.string.speaker_scenario_batch
                            },
                        )
                    },
                    modifier = Modifier.fillMaxWidth(),
                )

                if (missingRequiredVad || missingRequiredPunct) {
                    Surface(
                        shape = RoundedCornerShape(12.dp),
                        color = MaterialTheme.colorScheme.errorContainer,
                        contentColor = MaterialTheme.colorScheme.onErrorContainer,
                        modifier = Modifier.fillMaxWidth(),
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
                                text = stringResource(R.string.companion_missing_required_hint),
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                    }
                }
            }

            TwoLineItemDivider()

            SingleLineSettingRow(
                headline = stringResource(R.string.companion_vad_model_label),
                trailingValue = vadLabel,
                onClick = { pickerKind = CompanionModelKind.VAD },
            )

            TwoLineItemDivider()

            SingleLineSettingRow(
                headline = stringResource(R.string.companion_punctuation_model_label),
                trailingValue = punctLabel,
                onClick = { pickerKind = CompanionModelKind.PUNCTUATION },
            )
        }
    }

    pickerKind?.let { kind ->
        val options = remember(catalogModels, kind) {
            catalogModels.filter { it.kind == kind }
        }
        val selectedId = if (kind == CompanionModelKind.VAD) {
            effectiveVad?.id.orEmpty()
        } else {
            effectivePunct?.id.orEmpty()
        }
        CompanionModelPickerSheet(
            title = stringResource(
                if (kind == CompanionModelKind.VAD) {
                    R.string.companion_vad_model_label
                } else {
                    R.string.companion_punctuation_model_label
                },
            ),
            options = options,
            installedById = installedById,
            selectedModelId = selectedId,
            downloadManager = downloadManager,
            onSelectModel = { modelId ->
                onSelectCompanionModel(scenario, kind, modelId)
            },
            onDownloadModel = onDownloadCompanionModel,
            onPauseDownload = onPauseDownload,
            onDiscardPausedDownload = onDiscardPausedDownload,
            onCancelQueuedDownload = onCancelQueuedDownload,
            onRequestDeleteModel = { pendingDeleteId = it },
            onDismiss = { pickerKind = null },
            validationByModelId = validationByModelId,
            validatingModelIds = validatingModelIds,
            deletingModelIds = deletingModelIds,
            onValidateModel = onValidateCompanionModel,
        )
    }

    pendingDeleteId?.let { modelId ->
        val name = catalogById[modelId]?.displayLabel ?: installedById[modelId]?.name ?: modelId
        SonaConfirmSheet(
            title = stringResource(R.string.companion_model_delete_title),
            message = stringResource(R.string.companion_model_delete_body, name),
            confirmText = stringResource(R.string.action_delete),
            destructive = true,
            onConfirm = {
                pendingDeleteId = null
                onDeleteCompanionModel(modelId)
            },
            onDismiss = { pendingDeleteId = null },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun CompanionModelPickerSheet(
    title: String,
    options: List<CompanionModelCatalogItem>,
    installedById: Map<String, InstalledCompanionModel>,
    selectedModelId: String,
    downloadManager: ModelDownloadManagerState,
    onSelectModel: (String) -> Unit,
    onDownloadModel: (String) -> Unit,
    onPauseDownload: (String) -> Unit,
    onRequestDeleteModel: (String) -> Unit,
    onDismiss: () -> Unit,
    onDiscardPausedDownload: (String) -> Unit = {},
    onCancelQueuedDownload: (String) -> Unit = {},
    validationByModelId: Map<String, Boolean> = emptyMap(),
    validatingModelIds: Set<String> = emptySet(),
    deletingModelIds: Set<String> = emptySet(),
    onValidateModel: (String) -> Unit = {},
) {
    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = title,
    ) { dismissWithAnimation ->
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(SonaSheetOptionDefaults.ItemSpacing),
        ) {
            options.forEach { item ->
                key(item.id) {
                    val installed = installedById[item.id]
                    val activeTask = downloadManager.activeTask?.takeIf { it.modelId == item.id }
                    val isQueued = downloadManager.isQueued(item.id)
                    val paused = downloadManager.pausedByModelId[item.id]
                    val failed = downloadManager.failedByModelId[item.id]
                    val isSelected = selectedModelId == item.id

                    Surface(
                        shape = RoundedCornerShape(16.dp),
                        color = if (isSelected) {
                            MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.5f)
                        } else {
                            MaterialTheme.colorScheme.surfaceContainerLow
                        },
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
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Column(
                                    modifier = Modifier.weight(1f),
                                    verticalArrangement = Arrangement.spacedBy(4.dp),
                                ) {
                                    FlowRow(
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                        verticalArrangement = Arrangement.spacedBy(4.dp),
                                    ) {
                                        Text(
                                            text = item.displayLabel,
                                            style = MaterialTheme.typography.titleSmall,
                                            fontWeight = FontWeight.Medium,
                                        )
                                        if (item.isRecommended) {
                                            SonaTonalTag(
                                                text = stringResource(R.string.local_model_recommended),
                                                tone = SonaTagTone.Primary,
                                                compact = true,
                                            )
                                        }
                                        if (installed != null) {
                                            SonaTonalTag(
                                                text = stringResource(R.string.speaker_model_installed),
                                                tone = SonaTagTone.Secondary,
                                                compact = true,
                                            )
                                            validationByModelId[item.id]?.let { valid ->
                                                Icon(
                                                    imageVector = if (valid) Lucide.CircleCheck else Lucide.TriangleAlert,
                                                    contentDescription = stringResource(
                                                        if (valid) R.string.local_model_valid else R.string.local_model_invalid,
                                                    ),
                                                    tint = if (valid) {
                                                        MaterialTheme.colorScheme.primary
                                                    } else {
                                                        MaterialTheme.colorScheme.error
                                                    },
                                                    modifier = Modifier.size(16.dp),
                                                )
                                            }
                                        }
                                    }
                                    val sizeText = if (installed != null && installed.sizeBytes > 0L) {
                                        formatLocalModelBytes(installed.sizeBytes)
                                    } else {
                                        item.sizeLabel
                                    }
                                    Text(
                                        text = "${engineDisplayLabel(item.engine)} · $sizeText",
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                    if (item.languages.isNotEmpty() || item.accuracy != null || item.speed != null) {
                                        FlowRow(
                                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                                            verticalArrangement = Arrangement.spacedBy(4.dp),
                                        ) {
                                            if (item.languages.isNotEmpty()) {
                                                LanguageIsoBadges(languages = item.languages, maxVisible = 3)
                                            }
                                            if (item.accuracy != null || item.speed != null) {
                                                ModelRatingMeters(
                                                    ratings = LocalAsrModelRatings(
                                                        accuracy = item.accuracy,
                                                        speed = item.speed,
                                                    ),
                                                    compact = true,
                                                )
                                            }
                                        }
                                    }
                                }

                                when {
                                    activeTask != null -> {
                                        IconButton(onClick = { onPauseDownload(item.id) }) {
                                            Icon(Lucide.Pause, contentDescription = stringResource(R.string.action_pause))
                                        }
                                    }
                                    isQueued -> {
                                        val queuedLabel = stringResource(R.string.local_model_status_queued)
                                        Row(
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                                        ) {
                                            CircularProgressIndicator(
                                                modifier = Modifier
                                                    .size(18.dp)
                                                    .semantics { contentDescription = queuedLabel },
                                                strokeWidth = 2.dp,
                                            )
                                            IconButton(onClick = { onCancelQueuedDownload(item.id) }) {
                                                Icon(
                                                    Lucide.X,
                                                    contentDescription = stringResource(R.string.action_cancel),
                                                )
                                            }
                                        }
                                    }
                                    installed != null -> {
                                        Row(verticalAlignment = Alignment.CenterVertically) {
                                            val isValidating = item.id in validatingModelIds
                                            val isDeleting = item.id in deletingModelIds
                                            if (isSelected) {
                                                Icon(
                                                    Lucide.CircleCheck,
                                                    contentDescription = stringResource(R.string.companion_model_active),
                                                    tint = MaterialTheme.colorScheme.primary,
                                                    modifier = Modifier.size(20.dp),
                                                )
                                            } else {
                                                FilledTonalButton(
                                                    enabled = !isDeleting,
                                                    onClick = {
                                                        onSelectModel(item.id)
                                                        dismissWithAnimation()
                                                    },
                                                ) {
                                                    Text(stringResource(R.string.speaker_model_use))
                                                }
                                            }
                                            IconButton(
                                                onClick = { onValidateModel(item.id) },
                                                enabled = !isValidating && !isDeleting,
                                            ) {
                                                if (isValidating) {
                                                    CircularProgressIndicator(
                                                        modifier = Modifier.size(18.dp),
                                                        strokeWidth = 2.dp,
                                                    )
                                                } else {
                                                    Icon(
                                                        imageVector = SonaIcons.FactCheck,
                                                        contentDescription = stringResource(R.string.action_validate_model),
                                                    )
                                                }
                                            }
                                            IconButton(
                                                onClick = { onRequestDeleteModel(item.id) },
                                                enabled = !isDeleting && !isValidating,
                                            ) {
                                                if (isDeleting) {
                                                    CircularProgressIndicator(
                                                        modifier = Modifier.size(18.dp),
                                                        strokeWidth = 2.dp,
                                                    )
                                                } else {
                                                    Icon(
                                                        Lucide.Trash2,
                                                        contentDescription = stringResource(R.string.action_delete),
                                                        tint = MaterialTheme.colorScheme.error,
                                                    )
                                                }
                                            }
                                        }
                                    }
                                    else -> {
                                        Row(
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                                        ) {
                                            if (paused != null) {
                                                IconButton(onClick = { onDiscardPausedDownload(item.id) }) {
                                                    Icon(
                                                        Lucide.Trash2,
                                                        contentDescription = stringResource(R.string.local_model_action_discard),
                                                        tint = MaterialTheme.colorScheme.error,
                                                    )
                                                }
                                            }
                                            OutlinedButton(
                                                onClick = { onDownloadModel(item.id) },
                                                enabled = failed == null || failed.canRetry,
                                            ) {
                                                Icon(Lucide.Download, contentDescription = null, modifier = Modifier.size(16.dp))
                                                Spacer(Modifier.width(6.dp))
                                                Text(
                                                    stringResource(
                                                        when {
                                                            failed != null && !failed.canRetry -> R.string.local_model_status_failed
                                                            failed != null && failed.canRetry -> R.string.action_retry
                                                            paused != null -> R.string.action_resume
                                                            else -> R.string.action_download
                                                        },
                                                    ),
                                                )
                                            }
                                        }
                                    }
                                }
                            }

                            if (activeTask != null) {
                                val prog = activeTask.progress
                                val stageText = resolveDownloadStageText(activeTask.componentKind, prog?.stage)
                                val detailText = if (prog != null && prog.totalBytes > 0L) {
                                    val pct = ((prog.downloadedBytes * 100) / prog.totalBytes).toInt().coerceIn(0, 100)
                                    "$stageText · $pct% (${formatLocalModelBytes(prog.downloadedBytes)} / ${formatLocalModelBytes(prog.totalBytes)})"
                                } else if (prog != null && prog.downloadedBytes > 0L) {
                                    "$stageText · ${formatLocalModelBytes(prog.downloadedBytes)}"
                                } else {
                                    stageText
                                }
                                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                    if (prog != null &&
                                        prog.stage == LocalAsrDownloadStage.DOWNLOADING &&
                                        prog.totalBytes > 0L
                                    ) {
                                        LinearProgressIndicator(
                                            progress = { (prog.downloadedBytes.toFloat() / prog.totalBytes.toFloat()).coerceIn(0f, 1f) },
                                            modifier = Modifier.fillMaxWidth(),
                                        )
                                    } else {
                                        LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                                    }
                                    Text(
                                        text = detailText,
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                            } else if (failed != null) {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    Icon(
                                        imageVector = Lucide.TriangleAlert,
                                        contentDescription = null,
                                        tint = MaterialTheme.colorScheme.error,
                                        modifier = Modifier.size(14.dp),
                                    )
                                    Text(
                                        text = resolveDownloadErrorText(failed),
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.error,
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
