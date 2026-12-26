package com.sona.android.app.feature.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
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
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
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
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.CircleCheck
import com.composables.icons.lucide.Clock
import com.composables.icons.lucide.Cpu
import com.composables.icons.lucide.Eraser
import com.composables.icons.lucide.FileAudio
import com.composables.icons.lucide.HardDrive
import com.composables.icons.lucide.Layers
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Smartphone
import com.composables.icons.lucide.Trash2
import com.composables.icons.lucide.TriangleAlert
import com.sona.android.app.R
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SettingsSectionFooter
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.component.SonaOptionSettingRow
import com.sona.android.app.ui.component.SonaSettingsBadge
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.component.TwoLineItemRow
import com.sona.android.app.ui.component.rememberSonaListHorizontalPadding
import com.sona.android.app.ui.liquid.SonaOptionSheet
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.application.settings.AudioCleanupReport
import com.sona.android.application.settings.StorageUsageSummary

@Composable
internal fun StorageSettingsPane(
    state: GeneralDiagnosticsUiState,
    onShown: () -> Unit,
    onRetentionChanged: (Int?) -> Unit,
    onPreviewAudio: (Int?) -> Unit,
    onConfirmAudio: () -> Unit,
    onDismissAudio: () -> Unit,
    onClearTempCaches: () -> Unit,
    onDismissNotice: () -> Unit,
    modifier: Modifier = Modifier,
    extraBottomPadding: Dp = 0.dp,
) {
    val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val horizontalInset = rememberSonaListHorizontalPadding()
    var retentionSheetVisible by rememberSaveable { mutableStateOf(false) }

    LaunchedEffect(Unit) { onShown() }

    val retentionDays = state.settings.historyAudioRetentionDays
    val retentionOptions = buildRetentionOptions(retentionDays)

    if (retentionSheetVisible) {
        SonaOptionSheet(
            title = stringResource(R.string.audio_cleanup_retention_label),
            options = retentionOptions,
            selectedValue = retentionDays,
            onSelect = onRetentionChanged,
            onDismiss = { retentionSheetVisible = false },
        )
    }

    state.audioPreview?.let { preview ->
        AudioCleanupPreviewSheet(
            preview = preview,
            checking = state.checkingAudio,
            onConfirm = onConfirmAudio,
            onDismiss = onDismissAudio,
        )
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(
                start = horizontalInset,
                end = horizontalInset,
                top = 12.dp,
                bottom = maxOf(navBarBottom + 16.dp, extraBottomPadding + 12.dp),
            ),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(
            modifier = Modifier
                .widthIn(max = 720.dp)
                .fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(SonaCardDefaults.SectionGap),
        ) {
            state.notice?.let { notice ->
                GeneralNoticeBanner(
                    notice = notice,
                    lastFreedBytes = state.lastFreedBytes,
                    onDismiss = onDismissNotice,
                )
            }

            // 1. Storage Usage & Cache Card
            Column(modifier = Modifier.fillMaxWidth()) {
                SettingsCategoryHeader(title = stringResource(R.string.general_storage_heading))
                InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                    val storage = state.storageSummary
                    if (storage == null) {
                        Text(
                            text = stringResource(R.string.general_storage_loading),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 16.dp),
                        )
                    } else {
                        val cacheBytes = storage.updateCacheBytes + storage.tempCacheBytes
                        StorageSummaryHeader(storage = storage, cacheBytes = cacheBytes)
                        TwoLineItemDivider()
                        StorageMetricRow(
                            headline = stringResource(R.string.general_storage_recordings),
                            bytes = storage.audioBytes,
                            dotColor = MaterialTheme.colorScheme.primary,
                            icon = Lucide.FileAudio,
                        )
                        TwoLineItemDivider(startIndent = SonaCardDefaults.DividerIndentWithIcon)
                        StorageMetricRow(
                            headline = stringResource(R.string.general_storage_models),
                            bytes = storage.localModelsBytes,
                            dotColor = MaterialTheme.colorScheme.secondary,
                            icon = Lucide.Cpu,
                        )
                        TwoLineItemDivider(startIndent = SonaCardDefaults.DividerIndentWithIcon)
                        StorageMetricRow(
                            headline = stringResource(R.string.general_storage_database),
                            bytes = storage.databaseBytes,
                            dotColor = MaterialTheme.colorScheme.tertiary,
                            icon = Lucide.Layers,
                        )
                        TwoLineItemDivider(startIndent = SonaCardDefaults.DividerIndentWithIcon)
                        StorageMetricRow(
                            headline = stringResource(R.string.general_storage_cache),
                            bytes = cacheBytes,
                            dotColor = MaterialTheme.colorScheme.outlineVariant,
                            icon = Lucide.Eraser,
                        )
                        TwoLineItemDivider(startIndent = SonaCardDefaults.DividerIndentWithIcon)
                        SingleLineSettingRow(
                            headline = stringResource(R.string.general_storage_free),
                            leadingContent = { SonaSettingsBadge(icon = Lucide.Smartphone) },
                            trailingValue = formatByteSize(storage.availableDeviceBytes),
                            showDefaultTrailingChevron = false,
                        )
                        TwoLineItemDivider()
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 16.dp, vertical = 12.dp),
                            horizontalArrangement = Arrangement.End,
                        ) {
                            FilledTonalButton(
                                onClick = onClearTempCaches,
                                enabled = !state.clearingCache && cacheBytes > 0L,
                                shape = RoundedCornerShape(14.dp),
                                colors = ButtonDefaults.filledTonalButtonColors(),
                            ) {
                                Icon(
                                    Lucide.Eraser,
                                    contentDescription = null,
                                    modifier = Modifier.size(16.dp),
                                )
                                Spacer(Modifier.width(6.dp))
                                Text(stringResource(R.string.general_storage_clear_cache))
                            }
                        }
                    }
                }
            }

            // 2. Clean History Audio Section
            Column(modifier = Modifier.fillMaxWidth()) {
                SettingsCategoryHeader(title = stringResource(R.string.audio_cleanup_heading))
                InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                    SonaOptionSettingRow(
                        headline = stringResource(R.string.audio_cleanup_retention_label),
                        selectedValueText = formatRetentionLabel(retentionDays),
                        leadingContent = { SonaSettingsBadge(icon = Lucide.Clock) },
                        onClick = { retentionSheetVisible = true },
                        enabled = !state.checkingAudio,
                    )
                    TwoLineItemDivider(startIndent = SonaCardDefaults.DividerIndentWithIcon)
                    TwoLineItemRow(
                        headline = stringResource(R.string.audio_cleanup_manual_title),
                        supportingText = stringResource(
                            if (retentionDays == null) {
                                R.string.audio_cleanup_manual_disabled_hint
                            } else {
                                R.string.audio_cleanup_manual_hint
                            },
                        ),
                        leadingContent = { SonaSettingsBadge(icon = Lucide.Trash2) },
                        showDefaultTrailingChevron = false,
                    )
                    state.audioCleanupResult?.let { report ->
                        AudioCleanupResultBanner(
                            report = report,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 2.dp),
                        )
                    }
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 12.dp),
                        horizontalArrangement = Arrangement.End,
                    ) {
                        FilledTonalButton(
                            onClick = { onPreviewAudio(retentionDays) },
                            enabled = !state.checkingAudio && retentionDays != null,
                            shape = RoundedCornerShape(14.dp),
                        ) {
                            if (state.checkingAudio) {
                                CircularProgressIndicator(
                                    modifier = Modifier.size(16.dp),
                                    strokeWidth = 2.dp,
                                )
                            } else {
                                Icon(
                                    Lucide.Trash2,
                                    contentDescription = null,
                                    modifier = Modifier.size(16.dp),
                                )
                            }
                            Spacer(Modifier.width(6.dp))
                            Text(
                                stringResource(
                                    if (state.checkingAudio) {
                                        R.string.audio_cleanup_checking
                                    } else {
                                        R.string.audio_cleanup_clean_now
                                    },
                                ),
                            )
                        }
                    }
                }
                SettingsSectionFooter(text = stringResource(R.string.audio_cleanup_hint))
            }
        }
    }
}

@Composable
private fun StorageSummaryHeader(
    storage: StorageUsageSummary,
    cacheBytes: Long,
) {
    val totalKnown = (
        storage.audioBytes +
            storage.localModelsBytes +
            storage.databaseBytes +
            cacheBytes
        ).coerceAtLeast(1L)
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(SonaCardDefaults.LeadingIconGap),
            ) {
                SonaSettingsBadge(icon = Lucide.HardDrive)
                Text(
                    text = stringResource(R.string.general_storage_total),
                    style = MaterialTheme.typography.bodyLarge,
                    fontWeight = FontWeight.Medium,
                    color = MaterialTheme.colorScheme.onSurface,
                )
            }
            Text(
                text = formatByteSize(storage.totalAppBytes),
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.onSurface,
            )
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(8.dp)
                .clip(RoundedCornerShape(4.dp))
                .background(MaterialTheme.colorScheme.surfaceContainerHighest),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            val segments = listOf(
                storage.audioBytes to MaterialTheme.colorScheme.primary,
                storage.localModelsBytes to MaterialTheme.colorScheme.secondary,
                storage.databaseBytes to MaterialTheme.colorScheme.tertiary,
                cacheBytes to MaterialTheme.colorScheme.outlineVariant,
            )
            segments.forEach { (bytes, color) ->
                if (bytes > 0L) {
                    val weight = (bytes.toFloat() / totalKnown.toFloat()).coerceAtLeast(0.02f)
                    Box(
                        modifier = Modifier
                            .weight(weight)
                            .fillMaxHeight()
                            .background(color),
                    )
                }
            }
        }
    }
}

@Composable
private fun StorageMetricRow(
    headline: String,
    bytes: Long,
    dotColor: Color,
    icon: androidx.compose.ui.graphics.vector.ImageVector,
) {
    SingleLineSettingRow(
        headline = headline,
        leadingContent = { SonaSettingsBadge(icon = icon) },
        trailingContent = {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    text = formatByteSize(bytes),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Box(
                    modifier = Modifier
                        .size(8.dp)
                        .clip(CircleShape)
                        .background(dotColor),
                )
            }
        },
        showDefaultTrailingChevron = false,
    )
}

@Composable
private fun AudioCleanupResultBanner(
    report: AudioCleanupReport,
    modifier: Modifier = Modifier,
) {
    val summary = formatCleanupReportSummary(report)
    val hasFailures = report.failedCount > 0L
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(14.dp),
        color = if (hasFailures) {
            MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.65f)
        } else {
            MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.65f)
        },
        contentColor = if (hasFailures) {
            MaterialTheme.colorScheme.onErrorContainer
        } else {
            MaterialTheme.colorScheme.onSecondaryContainer
        },
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Icon(
                imageVector = if (hasFailures) Lucide.TriangleAlert else Lucide.CircleCheck,
                contentDescription = null,
                modifier = Modifier.size(16.dp),
            )
            Text(
                text = summary,
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
}

@Composable
private fun AudioCleanupPreviewSheet(
    preview: AudioCleanupPreview,
    checking: Boolean,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    val report = preview.report
    val hasWork = report.removedCount > 0L || report.missingMarkedCount > 0L
    var pendingConfirm by remember(preview) { mutableStateOf(false) }

    SonaSnapSheet(
        onDismissRequest = {
            if (pendingConfirm) {
                pendingConfirm = false
                onConfirm()
            } else {
                onDismiss()
            }
        },
        title = stringResource(R.string.audio_cleanup_heading),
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
                    Text(
                        stringResource(
                            if (hasWork) R.string.action_cancel else R.string.action_close,
                        ),
                    )
                }
                if (hasWork) {
                    Button(
                        onClick = {
                            pendingConfirm = true
                            dismissWithAnimation()
                        },
                        enabled = !checking,
                        shape = RoundedCornerShape(16.dp),
                        colors = ButtonDefaults.buttonColors(
                            containerColor = MaterialTheme.colorScheme.error,
                            contentColor = MaterialTheme.colorScheme.onError,
                        ),
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(stringResource(R.string.audio_cleanup_clean_now))
                    }
                }
            }
        },
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f, fill = false)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                if (!hasWork) {
                    Text(
                        text = stringResource(R.string.audio_cleanup_noop),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurface,
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 14.dp),
                    )
                    if (report.skippedActiveCount > 0L) {
                        TwoLineItemDivider()
                        SingleLineSettingRow(
                            headline = stringResource(R.string.audio_cleanup_preview_skipped),
                            trailingValue = report.skippedActiveCount.toString(),
                            showDefaultTrailingChevron = false,
                        )
                    }
                } else {
                    SingleLineSettingRow(
                        headline = stringResource(R.string.audio_cleanup_retention_label),
                        trailingValue = formatRetentionLabel(preview.days),
                        showDefaultTrailingChevron = false,
                    )
                    TwoLineItemDivider()
                    SingleLineSettingRow(
                        headline = stringResource(R.string.audio_cleanup_preview_files),
                        trailingValue = report.removedCount.toString(),
                        showDefaultTrailingChevron = false,
                    )
                    TwoLineItemDivider()
                    SingleLineSettingRow(
                        headline = stringResource(R.string.audio_cleanup_preview_space),
                        trailingValue = formatByteSize(report.removedBytes),
                        showDefaultTrailingChevron = false,
                    )
                    if (report.missingMarkedCount > 0L) {
                        TwoLineItemDivider()
                        SingleLineSettingRow(
                            headline = stringResource(R.string.audio_cleanup_preview_missing),
                            trailingValue = report.missingMarkedCount.toString(),
                            showDefaultTrailingChevron = false,
                        )
                    }
                    if (report.skippedActiveCount > 0L) {
                        TwoLineItemDivider()
                        SingleLineSettingRow(
                            headline = stringResource(R.string.audio_cleanup_preview_skipped),
                            trailingValue = report.skippedActiveCount.toString(),
                            showDefaultTrailingChevron = false,
                        )
                    }
                }
            }
            if (report.removedCount > 0L) {
                Surface(
                    shape = RoundedCornerShape(16.dp),
                    color = MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.65f),
                    contentColor = MaterialTheme.colorScheme.onErrorContainer,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                        verticalAlignment = Alignment.Top,
                    ) {
                        Icon(
                            imageVector = Lucide.TriangleAlert,
                            contentDescription = null,
                            modifier = Modifier
                                .padding(top = 1.dp)
                                .size(18.dp),
                        )
                        Text(
                            text = stringResource(R.string.audio_cleanup_confirm),
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun buildRetentionOptions(currentDays: Int?): List<SonaOptionItem<Int?>> {
    val values = buildList {
        addAll(GeneralDiagnosticsViewModel.AUDIO_RETENTION_OPTIONS)
        if (currentDays != null && currentDays !in this) {
            add(currentDays)
        }
    }
    return values.map { value ->
        SonaOptionItem(
            value = value,
            label = formatRetentionLabel(value),
            supportingText = when (value) {
                null -> stringResource(R.string.audio_cleanup_retention_forever_desc)
                0 -> stringResource(R.string.audio_cleanup_retention_immediate_desc)
                else -> null
            },
        )
    }
}

@Composable
private fun formatRetentionLabel(days: Int?): String = when (days) {
    null -> stringResource(R.string.audio_cleanup_retention_forever)
    0 -> stringResource(R.string.audio_cleanup_retention_immediate)
    else -> pluralStringResource(R.plurals.audio_cleanup_days, days, days)
}

@Composable
private fun formatCleanupReportSummary(report: AudioCleanupReport): String {
    val parts = buildList {
        if (report.removedCount > 0L) {
            add(
                pluralStringResource(
                    R.plurals.audio_cleanup_result_removed,
                    report.removedCount.coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
                    report.removedCount,
                ),
            )
        }
        if (report.removedBytes > 0L) {
            add(
                stringResource(
                    R.string.audio_cleanup_result_bytes,
                    formatByteSize(report.removedBytes),
                ),
            )
        }
        if (report.missingMarkedCount > 0L) {
            add(
                pluralStringResource(
                    R.plurals.audio_cleanup_result_missing,
                    report.missingMarkedCount.coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
                    report.missingMarkedCount,
                ),
            )
        }
        if (report.failedCount > 0L) {
            add(
                pluralStringResource(
                    R.plurals.audio_cleanup_result_failed,
                    report.failedCount.coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
                    report.failedCount,
                ),
            )
        }
        if (report.skippedActiveCount > 0L) {
            add(
                pluralStringResource(
                    R.plurals.audio_cleanup_result_skipped,
                    report.skippedActiveCount.coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
                    report.skippedActiveCount,
                ),
            )
        }
    }
    return if (parts.isEmpty()) {
        stringResource(R.string.audio_cleanup_noop)
    } else {
        parts.joinToString(" · ")
    }
}
