package com.sona.android.app.feature.settings.localmodels

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.liquid.LiquidChip
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.liquid.SonaSheetSectionLabel
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.app.ui.liquid.SonaTagTone
import com.sona.android.app.ui.liquid.SonaTonalTag
import com.sona.android.app.ui.liquid.raisedSonaSurfaceColor
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.COMPATIBLE_PUNCTUATION_MODEL_IDS
import com.sona.android.application.recording.COMPATIBLE_VAD_MODEL_IDS
import com.sona.android.application.recording.CompanionModelKind
import com.sona.android.application.recording.InstalledCompanionModel
import com.sona.android.application.recording.InterruptedLocalAsrDownload
import com.sona.android.application.recording.LanguageMode
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDownloadStage
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrTimestampHint
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.CircleCheck
import com.composables.icons.lucide.Download
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.RefreshCw
import com.composables.icons.lucide.Trash2
import com.composables.icons.lucide.TriangleAlert
import com.composables.icons.lucide.X
import com.sona.android.app.ui.component.SonaIcons

private const val COLLAPSED_LANGUAGES_LIMIT = 12

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun LocalModelDetailSheet(
    modelId: String,
    catalogModel: LocalAsrCatalogModel?,
    installedModel: LocalAsrModel?,
    installedCompanionIds: Set<String>,
    installedCompanionModels: List<InstalledCompanionModel> = emptyList(),
    isLiveDefault: Boolean,
    isBatchDefault: Boolean,
    validationResult: Boolean?,
    isValidating: Boolean,
    isDeleting: Boolean,
    deviceSupported: Boolean,
    activeDownload: ActiveModelDownload?,
    isQueued: Boolean,
    pausedDownload: InterruptedLocalAsrDownload?,
    failedDownload: ModelDownloadFailure?,
    onToggleLiveDefault: () -> Unit,
    onToggleBatchDefault: () -> Unit,
    onValidate: () -> Unit,
    onRequestDelete: () -> Unit,
    onDownload: () -> Unit,
    onPauseDownload: () -> Unit,
    onResumeDownload: () -> Unit,
    onCancelQueued: () -> Unit,
    onDiscardPaused: () -> Unit,
    onRetryDownload: () -> Unit,
    onDismiss: () -> Unit,
) {
    val displayName = installedModel?.displayName ?: catalogModel?.displayName ?: modelId
    val modelType = catalogModel?.modelType ?: installedModel?.config?.modelType.orEmpty()
    val supportedModes = installedModel?.supportedModes ?: catalogModel?.supportedModes.orEmpty()
    val engineLabel = engineDisplayLabel(catalogModel?.engine ?: "sherpa-onnx")
    val description = resolveLocalizedModelDescription(catalogModel)
    val currentLocale = androidx.compose.ui.platform.LocalLocale.current.platformLocale
    val localizedLanguages = remember(catalogModel, currentLocale) {
        catalogModel?.localizedLanguages(currentLocale).orEmpty()
    }
    var showAllLanguages by remember(modelId) { mutableStateOf(false) }

    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = displayName,
        footer = {
            when {
                installedModel != null -> {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        FilledTonalButton(
                            onClick = onValidate,
                            enabled = !isValidating && !isDeleting,
                            shape = RoundedCornerShape(16.dp),
                            modifier = Modifier.weight(1f),
                        ) {
                            if (isValidating) {
                                CircularProgressIndicator(
                                    modifier = Modifier.size(16.dp),
                                    strokeWidth = 2.dp,
                                )
                            } else {
                                Icon(
                                    imageVector = SonaIcons.FactCheck,
                                    contentDescription = null,
                                    modifier = Modifier.size(18.dp),
                                )
                            }
                            Spacer(Modifier.width(6.dp))
                            Text(
                                text = stringResource(R.string.action_validate_model),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }

                        OutlinedButton(
                            onClick = onRequestDelete,
                            enabled = !isValidating && !isDeleting,
                            shape = RoundedCornerShape(16.dp),
                            colors = ButtonDefaults.outlinedButtonColors(
                                contentColor = MaterialTheme.colorScheme.error,
                            ),
                            modifier = Modifier.weight(1f),
                        ) {
                            if (isDeleting) {
                                CircularProgressIndicator(
                                    modifier = Modifier.size(16.dp),
                                    strokeWidth = 2.dp,
                                )
                            } else {
                                Icon(
                                    imageVector = Lucide.Trash2,
                                    contentDescription = null,
                                    modifier = Modifier.size(18.dp),
                                )
                            }
                            Spacer(Modifier.width(6.dp))
                            Text(
                                text = stringResource(R.string.action_delete_model),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }

                activeDownload != null -> {
                    OutlinedButton(
                        onClick = onPauseDownload,
                        shape = RoundedCornerShape(16.dp),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Pause,
                            contentDescription = null,
                            modifier = Modifier.size(18.dp),
                        )
                        Spacer(Modifier.width(6.dp))
                        Text(stringResource(R.string.local_model_action_pause))
                    }
                }

                isQueued -> {
                    OutlinedButton(
                        onClick = onCancelQueued,
                        shape = RoundedCornerShape(16.dp),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Icon(
                            imageVector = Lucide.X,
                            contentDescription = null,
                            modifier = Modifier.size(18.dp),
                        )
                        Spacer(Modifier.width(6.dp))
                        Text(stringResource(R.string.local_model_action_remove_queue))
                    }
                }

                failedDownload != null -> {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        if (pausedDownload != null) {
                            OutlinedButton(
                                onClick = onDiscardPaused,
                                shape = RoundedCornerShape(16.dp),
                                colors = ButtonDefaults.outlinedButtonColors(
                                    contentColor = MaterialTheme.colorScheme.error,
                                ),
                                modifier = Modifier.weight(1f),
                            ) {
                                Text(stringResource(R.string.local_model_action_discard))
                            }
                        }
                        if (failedDownload.canRetry) {
                            Button(
                                onClick = onRetryDownload,
                                enabled = deviceSupported,
                                shape = RoundedCornerShape(16.dp),
                                modifier = Modifier.weight(1f),
                            ) {
                                Icon(
                                    imageVector = Lucide.RefreshCw,
                                    contentDescription = null,
                                    modifier = Modifier.size(18.dp),
                                )
                                Spacer(Modifier.width(6.dp))
                                Text(stringResource(R.string.local_model_action_retry))
                            }
                        }
                    }
                }

                pausedDownload != null -> {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        OutlinedButton(
                            onClick = onDiscardPaused,
                            shape = RoundedCornerShape(16.dp),
                            colors = ButtonDefaults.outlinedButtonColors(
                                contentColor = MaterialTheme.colorScheme.error,
                            ),
                            modifier = Modifier.weight(1f),
                        ) {
                            Icon(
                                imageVector = Lucide.Trash2,
                                contentDescription = null,
                                modifier = Modifier.size(18.dp),
                            )
                            Spacer(Modifier.width(6.dp))
                            Text(stringResource(R.string.local_model_action_discard))
                        }
                        Button(
                            onClick = onResumeDownload,
                            enabled = deviceSupported,
                            shape = RoundedCornerShape(16.dp),
                            modifier = Modifier.weight(1f),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.PlayArrow,
                                contentDescription = null,
                                modifier = Modifier.size(18.dp),
                            )
                            Spacer(Modifier.width(6.dp))
                            Text(stringResource(R.string.local_model_action_resume))
                        }
                    }
                }

                else -> {
                    Button(
                        onClick = onDownload,
                        enabled = deviceSupported,
                        shape = RoundedCornerShape(16.dp),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Icon(
                            imageVector = Lucide.Download,
                            contentDescription = null,
                            modifier = Modifier.size(18.dp),
                        )
                        Spacer(Modifier.width(8.dp))
                        Text(
                            text = stringResource(
                                R.string.local_model_detail_download_with_size,
                                catalogModel?.sizeLabel.orEmpty().ifBlank { "--" },
                            ),
                        )
                    }
                }
            }
        },
    ) {
        val infoCardColor = raisedSonaSurfaceColor()
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            // Identity & status header
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                ModelBrandLogo(
                    id = modelId,
                    modelType = modelType,
                    groupId = catalogModel?.groupId,
                    displayName = displayName,
                    size = 46.dp,
                )
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    val subtitleParts = buildList {
                        add(engineLabel)
                        catalogModel?.versionLabel?.takeIf { it.isNotBlank() }?.let { add(it) }
                            ?: add("INT8")
                    }
                    Text(
                        text = subtitleParts.joinToString(" · "),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        ModelCapabilityTags(supportedModes = supportedModes)
                        if (catalogModel?.isRecommended == true) {
                            CompactMetaTag(
                                text = stringResource(R.string.local_model_recommended),
                                containerColor = MaterialTheme.colorScheme.primaryContainer,
                                contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                            )
                        }
                        catalogModel?.labels?.forEach { label ->
                            CompactMetaTag(
                                text = stringResource(modelLabelStringRes(label)),
                                containerColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                                contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
                DetailStatusChip(
                    installed = installedModel != null,
                    activeDownload = activeDownload,
                    isQueued = isQueued,
                    pausedDownload = pausedDownload,
                    failedDownload = failedDownload,
                )
            }

            if (!description.isNullOrBlank()) {
                Text(
                    text = description,
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            // Accuracy & Speed dot ratings (Desktop-unified)
            catalogModel?.ratings?.let { ratings ->
                if (ratings.accuracy != null || ratings.speed != null) {
                    Surface(
                        shape = RoundedCornerShape(16.dp),
                        color = infoCardColor,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        ModelRatingMeters(
                            ratings = ratings,
                            compact = false,
                            modifier = Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
                        )
                    }
                }
            }

            // Supported languages section
            if (localizedLanguages.isNotEmpty()) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    val modeRes = when (catalogModel?.languageMode) {
                        LanguageMode.SELECTABLE -> R.string.local_model_detail_lang_mode_selectable
                        LanguageMode.AUTO -> R.string.local_model_detail_lang_mode_auto
                        LanguageMode.FIXED -> R.string.local_model_detail_lang_mode_fixed
                        LanguageMode.NONE, null -> null
                    }
                    SonaSheetSectionLabel(
                        title = stringResource(R.string.local_model_detail_languages_heading),
                        trailing = modeRes?.let { res ->
                            {
                                SonaTonalTag(
                                    text = stringResource(res),
                                    tone = SonaTagTone.Neutral,
                                    compact = true,
                                )
                            }
                        },
                    )
                    val visibleLanguages = if (showAllLanguages || localizedLanguages.size <= COLLAPSED_LANGUAGES_LIMIT) {
                        localizedLanguages
                    } else {
                        localizedLanguages.take(COLLAPSED_LANGUAGES_LIMIT)
                    }
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        visibleLanguages.forEach { lang ->
                            SonaTonalTag(
                                text = lang,
                                tone = SonaTagTone.Neutral,
                                compact = true,
                            )
                        }
                    }
                    if (localizedLanguages.size > COLLAPSED_LANGUAGES_LIMIT) {
                        TextButton(
                            onClick = { showAllLanguages = !showAllLanguages },
                        ) {
                            Text(
                                text = if (showAllLanguages) {
                                    stringResource(R.string.local_model_detail_show_less_languages)
                                } else {
                                    stringResource(
                                        R.string.local_model_detail_show_all_languages,
                                        localizedLanguages.size,
                                    )
                                },
                            )
                        }
                    }
                }
            }

            // Technical specs & companion dependencies
            Surface(
                shape = RoundedCornerShape(18.dp),
                color = infoCardColor,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 14.dp, vertical = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    SonaSheetSectionLabel(title = stringResource(R.string.local_model_detail_specs_heading))
                    val exactBytes = catalogModel?.exactSizeBytes
                    val sizeText = when {
                        installedModel != null && installedModel.sizeBytes > 0L ->
                            formatLocalModelBytes(installedModel.sizeBytes)
                        exactBytes != null && exactBytes > 0L ->
                            formatLocalModelBytes(exactBytes)
                        else -> catalogModel?.sizeLabel.orEmpty().ifBlank { "--" }
                    }
                    DetailKeyValueRow(stringResource(R.string.local_model_detail_size), sizeText)
                    if (modelType.isNotBlank()) {
                        DetailKeyValueRow(
                            stringResource(R.string.local_model_detail_architecture),
                            modelType,
                        )
                    }
                    DetailKeyValueRow(stringResource(R.string.local_model_detail_engine), engineLabel)
                    catalogModel?.rules?.timestampSupportHint?.let { hint ->
                        val hintText = when (hint) {
                            LocalAsrTimestampHint.TOKEN ->
                                stringResource(R.string.local_model_detail_timestamp_token)
                            LocalAsrTimestampHint.SEGMENT ->
                                stringResource(R.string.local_model_detail_timestamp_segment)
                            LocalAsrTimestampHint.UNKNOWN -> null
                        }
                        if (hintText != null) {
                            DetailKeyValueRow(
                                stringResource(R.string.local_model_detail_timestamps),
                                hintText,
                            )
                        }
                    }

                    val effectiveRules = catalogModel?.rules ?: installedModel?.rules
                    effectiveRules?.let { rules ->
                        HorizontalDivider(
                            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f),
                        )
                        if (!rules.requiresVad && !rules.requiresPunctuation) {
                            Text(
                                text = stringResource(R.string.local_model_detail_companion_none),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        } else {
                            if (rules.requiresVad) {
                                val vadInstalled = installedCompanionModels.any { it.kind == CompanionModelKind.VAD } ||
                                    COMPATIBLE_VAD_MODEL_IDS.any { it in installedCompanionIds } ||
                                    !installedModel?.config?.vadModel.isNullOrBlank()
                                val vadMissingWhileInstalled = installedModel != null && !vadInstalled
                                DetailKeyValueRow(
                                    label = stringResource(R.string.local_model_detail_companion_vad),
                                    value = stringResource(
                                        when {
                                            vadInstalled -> R.string.local_model_detail_companion_ready
                                            vadMissingWhileInstalled -> R.string.local_model_detail_companion_missing
                                            else -> R.string.local_model_detail_companion_auto
                                        },
                                    ),
                                    highlightValue = vadInstalled,
                                    errorValue = vadMissingWhileInstalled,
                                )
                            }
                            if (rules.requiresPunctuation) {
                                val punctInstalled = installedCompanionModels.any { it.kind == CompanionModelKind.PUNCTUATION } ||
                                    COMPATIBLE_PUNCTUATION_MODEL_IDS.any { it in installedCompanionIds } ||
                                    !installedModel?.config?.punctuationModel.isNullOrBlank()
                                val punctMissingWhileInstalled = installedModel != null && !punctInstalled
                                DetailKeyValueRow(
                                    label = stringResource(R.string.local_model_detail_companion_punct),
                                    value = stringResource(
                                        when {
                                            punctInstalled -> R.string.local_model_detail_companion_ready
                                            punctMissingWhileInstalled -> R.string.local_model_detail_companion_missing
                                            else -> R.string.local_model_detail_companion_auto
                                        },
                                    ),
                                    highlightValue = punctInstalled,
                                    errorValue = punctMissingWhileInstalled,
                                )
                            }
                        }
                    }
                }
            }

            // Contextual status & default-slot chips (primary CTA buttons live in sticky footer)
            when {
                installedModel != null -> {
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        if (installedModel.supports(AsrMode.STREAMING) || installedModel.supports(AsrMode.BATCH)) {
                            SonaSheetSectionLabel(title = stringResource(R.string.local_model_detail_actions_heading))
                            FlowRow(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                if (installedModel.supports(AsrMode.STREAMING)) {
                                    LiquidChip(
                                        label = stringResource(
                                            if (isLiveDefault) {
                                                R.string.model_default_live_active
                                            } else {
                                                R.string.model_set_default_live
                                            },
                                        ),
                                        selected = isLiveDefault,
                                        onClick = onToggleLiveDefault,
                                        enabled = !isDeleting,
                                        role = Role.Checkbox,
                                        leadingIcon = if (isLiveDefault) {
                                            {
                                                Icon(
                                                    imageVector = Lucide.Check,
                                                    contentDescription = null,
                                                    modifier = Modifier.size(16.dp),
                                                )
                                            }
                                        } else {
                                            null
                                        },
                                    )
                                }
                                if (installedModel.supports(AsrMode.BATCH)) {
                                    LiquidChip(
                                        label = stringResource(
                                            if (isBatchDefault) {
                                                R.string.model_default_batch_active
                                            } else {
                                                R.string.model_set_default_batch
                                            },
                                        ),
                                        selected = isBatchDefault,
                                        onClick = onToggleBatchDefault,
                                        enabled = !isDeleting,
                                        role = Role.Checkbox,
                                        leadingIcon = if (isBatchDefault) {
                                            {
                                                Icon(
                                                    imageVector = Lucide.Check,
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
                                        imageVector = if (valid) {
                                            Lucide.CircleCheck
                                        } else {
                                            Lucide.TriangleAlert
                                        },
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
                    }
                }

                activeDownload != null -> {
                    key(activeDownload.modelId, activeDownload.progress?.componentModelId) {
                        val progress = activeDownload.progress
                        val fraction = if (progress != null && progress.totalBytes > 0L &&
                            progress.stage == LocalAsrDownloadStage.DOWNLOADING
                        ) {
                            (progress.downloadedBytes.toFloat() / progress.totalBytes).coerceIn(0f, 1f)
                        } else {
                            null
                        }
                        val animatedFraction by animateFloatAsState(
                            targetValue = fraction ?: 0f,
                            animationSpec = SonaLiquidMotion.effectsFast(),
                            label = "detailDownloadProgress",
                        )

                        Surface(
                            shape = RoundedCornerShape(18.dp),
                            color = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.4f),
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(14.dp),
                                verticalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                val stageText = resolveDownloadStageText(
                                    activeDownload.componentKind,
                                    progress?.stage,
                                )
                                val speedText = activeDownload.speedBytesPerSec?.let(::formatTransferSpeed).orEmpty()
                                val etaText = activeDownload.etaSeconds?.let { formatEtaLabel(it) }.orEmpty()
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text(
                                        text = listOf(stageText, speedText, etaText)
                                            .filter { it.isNotBlank() }
                                            .joinToString(" · "),
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        modifier = Modifier.weight(1f),
                                    )
                                    if (fraction != null) {
                                        Text(
                                            text = "${(fraction * 100).toInt()}%",
                                            style = MaterialTheme.typography.labelLarge.copy(fontFeatureSettings = "tnum"),
                                            fontWeight = FontWeight.Bold,
                                            color = MaterialTheme.colorScheme.primary,
                                        )
                                    }
                                }
                                if (fraction == null) {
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
                                if (progress != null && progress.totalBytes > 0L) {
                                    Text(
                                        text = "${formatLocalModelBytes(progress.downloadedBytes)} / ${formatLocalModelBytes(progress.totalBytes)}",
                                        style = MaterialTheme.typography.labelSmall.copy(fontFeatureSettings = "tnum"),
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                            }
                        }
                    }
                }

                failedDownload != null -> {
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = MaterialTheme.colorScheme.errorContainer,
                        contentColor = MaterialTheme.colorScheme.onErrorContainer,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(
                                imageVector = Lucide.TriangleAlert,
                                contentDescription = null,
                                modifier = Modifier.size(18.dp),
                            )
                            Text(
                                text = resolveDownloadErrorText(failedDownload),
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                    }
                }

                pausedDownload != null -> {
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.65f),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(
                            text = stringResource(
                                R.string.local_model_detail_paused_bytes,
                                formatLocalModelBytes(pausedDownload.downloadedBytes),
                            ),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSecondaryContainer,
                            modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                        )
                    }
                }

                else -> Unit
            }

            Spacer(Modifier.height(4.dp))
        }
    }
}

@Composable
private fun DetailStatusChip(
    installed: Boolean,
    activeDownload: ActiveModelDownload?,
    isQueued: Boolean,
    pausedDownload: InterruptedLocalAsrDownload?,
    failedDownload: ModelDownloadFailure?,
) {
    val (text, tone, tabular) = when {
        installed -> Triple(
            stringResource(R.string.local_model_downloaded),
            SonaTagTone.Primary,
            false,
        )
        activeDownload != null -> {
            val pct = activeDownload.progress?.takeIf { it.totalBytes > 0L }?.let {
                ((it.downloadedBytes * 100) / it.totalBytes).toInt().coerceIn(0, 100)
            }
            Triple(
                if (pct != null) "$pct%" else stringResource(R.string.local_model_downloading),
                SonaTagTone.Primary,
                pct != null,
            )
        }
        isQueued -> Triple(
            stringResource(R.string.local_model_status_queued),
            SonaTagTone.Secondary,
            false,
        )
        failedDownload != null -> Triple(
            stringResource(R.string.local_model_status_failed),
            SonaTagTone.Error,
            false,
        )
        pausedDownload != null -> Triple(
            pausedDownload.percentage?.let {
                stringResource(R.string.local_model_status_paused_percent, it)
            } ?: stringResource(R.string.local_model_status_paused),
            SonaTagTone.Tertiary,
            pausedDownload.percentage != null,
        )
        else -> Triple(
            stringResource(R.string.local_model_status_not_installed),
            SonaTagTone.Neutral,
            false,
        )
    }
    SonaTonalTag(
        text = text,
        tone = tone,
        compact = true,
        tabularNumbers = tabular,
    )
}

@Composable
private fun DetailKeyValueRow(
    label: String,
    value: String,
    highlightValue: Boolean = false,
    errorValue: Boolean = false,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Spacer(Modifier.width(12.dp))
        Text(
            text = value,
            style = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = "tnum"),
            fontWeight = if (highlightValue || errorValue) FontWeight.SemiBold else FontWeight.Medium,
            color = when {
                errorValue -> MaterialTheme.colorScheme.error
                highlightValue -> MaterialTheme.colorScheme.primary
                else -> MaterialTheme.colorScheme.onSurface
            },
        )
    }
}
