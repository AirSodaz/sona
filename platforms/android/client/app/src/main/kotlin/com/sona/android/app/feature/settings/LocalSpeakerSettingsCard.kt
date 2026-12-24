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
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ArrowRight
import com.composables.icons.lucide.CircleCheck
import com.composables.icons.lucide.Download
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Pause
import com.composables.icons.lucide.Trash2
import com.composables.icons.lucide.TriangleAlert
import com.composables.icons.lucide.Users
import com.sona.android.app.R
import com.sona.android.app.ui.component.SonaIcons
import com.sona.android.app.feature.settings.localmodels.ModelDownloadManagerState
import com.sona.android.app.feature.settings.localmodels.formatLocalModelBytes
import com.sona.android.app.feature.settings.localmodels.resolveDownloadErrorText
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SingleLineSwitchRow
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.liquid.LiquidSegmentedControl
import com.sona.android.app.ui.liquid.SonaConfirmSheet
import com.sona.android.app.ui.liquid.SonaSheetOptionDefaults
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.app.ui.liquid.SonaTagTone
import com.sona.android.app.ui.liquid.SonaTonalTag
import com.sona.android.application.speaker.InstalledSpeakerModel
import com.sona.android.application.speaker.LocalSpeakerConfig
import com.sona.android.application.speaker.SpeakerDiarizationSensitivity
import com.sona.android.application.speaker.SpeakerModelCatalogItem
import com.sona.android.application.speaker.SpeakerModelKind
import com.sona.android.application.speaker.SpeakerScenario
import com.sona.android.application.speaker.effectiveSpeakerEmbeddingModelId
import com.sona.android.application.speaker.effectiveSpeakerSegmentationModelId

@Composable
internal fun LocalSpeakerSettingsSection(
    config: LocalSpeakerConfig,
    catalogModels: List<SpeakerModelCatalogItem>,
    installedModels: List<InstalledSpeakerModel>,
    profileCount: Int,
    downloadManager: ModelDownloadManagerState,
    onToggleScenarioEnabled: (SpeakerScenario, Boolean) -> Unit,
    onSelectSpeakerModel: (SpeakerScenario, SpeakerModelKind, String) -> Unit,
    onDownloadSpeakerModel: (String) -> Unit,
    onPauseDownload: (String) -> Unit,
    onDeleteSpeakerModel: (String) -> Unit,
    onSelectSensitivity: (SpeakerDiarizationSensitivity) -> Unit,
    onOpenSpeakerProfiles: () -> Unit,
    modifier: Modifier = Modifier,
    validationByModelId: Map<String, Boolean> = emptyMap(),
    validatingModelIds: Set<String> = emptySet(),
    deletingModelIds: Set<String> = emptySet(),
    onValidateSpeakerModel: (String) -> Unit = {},
) {
    var scenario by rememberSaveable { mutableStateOf(SpeakerScenario.BATCH) }
    var pickerKind by remember { mutableStateOf<SpeakerModelKind?>(null) }
    var pendingDeleteId by remember { mutableStateOf<String?>(null) }

    val installedById = remember(installedModels) { installedModels.associateBy { it.id } }
    val catalogById = remember(catalogModels) { catalogModels.associateBy { it.id } }
    val scenarioEnabled = config.isEnabled(scenario)
    val selectedEmbeddingId = remember(config, scenario, installedModels) {
        effectiveSpeakerEmbeddingModelId(config, scenario, installedModels)
    }
    val selectedSegmentationId = remember(config, scenario, installedModels) {
        effectiveSpeakerSegmentationModelId(config, scenario, installedModels)
    }

    val embeddingLabel = selectedEmbeddingId
        .takeIf { it.isNotEmpty() }
        ?.let { id -> catalogById[id]?.name ?: installedById[id]?.name ?: id }
        ?: stringResource(R.string.speaker_model_none_selected)
    val segmentationLabel = selectedSegmentationId
        .takeIf { it.isNotEmpty() }
        ?.let { id -> catalogById[id]?.name ?: installedById[id]?.name ?: id }
        ?: stringResource(R.string.speaker_model_none_selected)

    Column(modifier = modifier.fillMaxWidth()) {
        SettingsCategoryHeader(title = stringResource(R.string.speaker_settings_header))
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
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(
                            imageVector = Lucide.Users,
                            contentDescription = null,
                            tint = if (scenarioEnabled) {
                                MaterialTheme.colorScheme.primary
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant
                            },
                            modifier = Modifier.size(18.dp),
                        )
                        Text(
                            text = stringResource(R.string.speaker_settings_title),
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    TextButton(onClick = onOpenSpeakerProfiles) {
                        Text(pluralStringResource(R.plurals.speaker_profiles_manage_count, profileCount, profileCount))
                        Spacer(Modifier.width(4.dp))
                        Icon(Lucide.ArrowRight, contentDescription = null, modifier = Modifier.size(14.dp))
                    }
                }

                LiquidSegmentedControl(
                    items = SpeakerScenario.entries,
                    selectedItem = scenario,
                    onItemSelected = { scenario = it },
                    labelProvider = {
                        stringResource(
                            if (it == SpeakerScenario.LIVE) {
                                R.string.speaker_scenario_live
                            } else {
                                R.string.speaker_scenario_batch
                            },
                        )
                    },
                    modifier = Modifier.fillMaxWidth(),
                )
            }

            TwoLineItemDivider()

            SingleLineSwitchRow(
                headline = stringResource(
                    if (scenario == SpeakerScenario.LIVE) {
                        R.string.speaker_live_enable_label
                    } else {
                        R.string.speaker_batch_enable_label
                    },
                ),
                checked = scenarioEnabled,
                onCheckedChange = { onToggleScenarioEnabled(scenario, it) },
            )

            if (scenarioEnabled) {
                TwoLineItemDivider()
                SingleLineSettingRow(
                    headline = stringResource(R.string.speaker_embedding_model_label),
                    trailingValue = embeddingLabel,
                    onClick = { pickerKind = SpeakerModelKind.EMBEDDING },
                )

                if (scenario == SpeakerScenario.BATCH) {
                    TwoLineItemDivider()
                    SingleLineSettingRow(
                        headline = stringResource(R.string.speaker_segmentation_model_label),
                        trailingValue = segmentationLabel,
                        onClick = { pickerKind = SpeakerModelKind.SEGMENTATION },
                    )
                }

                TwoLineItemDivider()
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = stringResource(R.string.speaker_sensitivity_label),
                        style = MaterialTheme.typography.bodyLarge,
                    )
                    Text(
                        text = stringResource(R.string.speaker_sensitivity_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    val isEmbeddingActive = selectedEmbeddingId.isNotEmpty() && selectedEmbeddingId in installedById
                    LiquidSegmentedControl(
                        items = SpeakerDiarizationSensitivity.entries,
                        selectedItem = config.sensitivity,
                        onItemSelected = onSelectSensitivity,
                        enabled = isEmbeddingActive,
                        labelProvider = { sensitivity ->
                            stringResource(
                                when (sensitivity) {
                                    SpeakerDiarizationSensitivity.PERMISSIVE -> R.string.speaker_sensitivity_permissive
                                    SpeakerDiarizationSensitivity.BALANCED -> R.string.speaker_sensitivity_balanced
                                    SpeakerDiarizationSensitivity.STRICT -> R.string.speaker_sensitivity_strict
                                },
                            )
                        },
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
        }
    }

    pickerKind?.let { kind ->
        val options = remember(catalogModels, kind) {
            catalogModels.filter { it.kind == kind }
        }
        val selectedId = if (kind == SpeakerModelKind.EMBEDDING) {
            selectedEmbeddingId
        } else {
            selectedSegmentationId
        }
        SpeakerModelPickerSheet(
            title = stringResource(
                if (kind == SpeakerModelKind.EMBEDDING) {
                    R.string.speaker_embedding_model_label
                } else {
                    R.string.speaker_segmentation_model_label
                },
            ),
            options = options,
            installedById = installedById,
            selectedModelId = selectedId,
            downloadManager = downloadManager,
            onSelectModel = { modelId ->
                onSelectSpeakerModel(scenario, kind, modelId)
            },
            onDownloadModel = onDownloadSpeakerModel,
            onPauseDownload = onPauseDownload,
            onRequestDeleteModel = { pendingDeleteId = it },
            onDismiss = { pickerKind = null },
            validationByModelId = validationByModelId,
            validatingModelIds = validatingModelIds,
            deletingModelIds = deletingModelIds,
            onValidateModel = onValidateSpeakerModel,
        )
    }

    pendingDeleteId?.let { modelId ->
        val name = catalogById[modelId]?.name ?: installedById[modelId]?.name ?: modelId
        SonaConfirmSheet(
            title = stringResource(R.string.speaker_model_delete_title),
            message = stringResource(R.string.speaker_model_delete_body, name),
            confirmText = stringResource(R.string.action_delete),
            destructive = true,
            onConfirm = {
                pendingDeleteId = null
                onDeleteSpeakerModel(modelId)
            },
            onDismiss = { pendingDeleteId = null },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun SpeakerModelPickerSheet(
    title: String,
    options: List<SpeakerModelCatalogItem>,
    installedById: Map<String, InstalledSpeakerModel>,
    selectedModelId: String,
    downloadManager: ModelDownloadManagerState,
    onSelectModel: (String) -> Unit,
    onDownloadModel: (String) -> Unit,
    onPauseDownload: (String) -> Unit,
    onRequestDeleteModel: (String) -> Unit,
    onDismiss: () -> Unit,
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
                                        text = item.name,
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
                                val largeHint = if (item.estimatedSizeBytes >= 100L * 1024L * 1024L) {
                                    " · ${stringResource(R.string.speaker_model_large_hint)}"
                                } else {
                                    ""
                                }
                                Text(
                                    text = "$sizeText$largeHint",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }

                            when {
                                activeTask != null -> {
                                    IconButton(onClick = { onPauseDownload(item.id) }) {
                                        Icon(Lucide.Pause, contentDescription = stringResource(R.string.action_pause))
                                    }
                                }
                                isQueued -> {
                                    CircularProgressIndicator(modifier = Modifier.size(20.dp), strokeWidth = 2.dp)
                                }
                                installed != null -> {
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        val isValidating = item.id in validatingModelIds
                                        val isDeleting = item.id in deletingModelIds
                                        if (isSelected) {
                                            Icon(
                                                Lucide.CircleCheck,
                                                contentDescription = null,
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
                                    OutlinedButton(
                                        onClick = { onDownloadModel(item.id) },
                                        enabled = failed == null || failed.canRetry,
                                    ) {
                                        Icon(Lucide.Download, contentDescription = null, modifier = Modifier.size(16.dp))
                                        Spacer(Modifier.width(6.dp))
                                        Text(
                                            stringResource(
                                                when {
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

                        if (activeTask != null) {
                            val prog = activeTask.progress
                            if (prog != null && prog.totalBytes > 0L) {
                                LinearProgressIndicator(
                                    progress = { (prog.downloadedBytes.toFloat() / prog.totalBytes.toFloat()).coerceIn(0f, 1f) },
                                    modifier = Modifier.fillMaxWidth(),
                                )
                            } else {
                                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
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
