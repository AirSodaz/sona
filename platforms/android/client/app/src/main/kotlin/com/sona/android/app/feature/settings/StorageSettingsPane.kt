package com.sona.android.app.feature.settings

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CleaningServices
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SettingsSectionFooter
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.component.rememberSonaListHorizontalPadding
import com.sona.android.app.ui.liquid.LiquidChip
import com.sona.android.app.ui.liquid.SonaSnapSheet

@Composable
internal fun StorageSettingsPane(
    state: GeneralDiagnosticsUiState,
    onShown: () -> Unit,
    onClearTempCaches: () -> Unit,
    onPreviewAudio: (Int) -> Unit,
    onConfirmAudio: () -> Unit,
    onDismissAudio: () -> Unit,
    onDismissNotice: () -> Unit,
    modifier: Modifier = Modifier,
    extraBottomPadding: Dp = 0.dp,
) {
    val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val horizontalInset = rememberSonaListHorizontalPadding()

    LaunchedEffect(Unit) { onShown() }
    var days by rememberSaveable { mutableIntStateOf(30) }

    state.audioPreview?.let { preview ->
        val report = preview.report
        var pendingConfirm by remember(preview) { mutableStateOf(false) }
        SonaSnapSheet(
            onDismissRequest = {
                if (pendingConfirm) {
                    pendingConfirm = false
                    onConfirmAudio()
                } else {
                    onDismissAudio()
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
                        Text(stringResource(R.string.action_close))
                    }
                    if (report.removedCount > 0) {
                        Button(
                            onClick = {
                                pendingConfirm = true
                                dismissWithAnimation()
                            },
                            enabled = !state.checkingAudio,
                            shape = RoundedCornerShape(16.dp),
                            colors = ButtonDefaults.buttonColors(
                                containerColor = MaterialTheme.colorScheme.error,
                                contentColor = MaterialTheme.colorScheme.onError,
                            ),
                            modifier = Modifier.weight(1f),
                        ) {
                            Text(stringResource(R.string.action_delete))
                        }
                    }
                }
            },
        ) {
            InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                Column(
                    modifier = Modifier.padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    val age = pluralStringResource(R.plurals.audio_cleanup_days, preview.days, preview.days)
                    Text(
                        text = pluralStringResource(
                            R.plurals.audio_cleanup_preview,
                            report.removedCount.toInt(),
                            age,
                            report.removedCount,
                            formatByteSize(report.removedBytes),
                            report.skippedActiveCount,
                        ),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurface,
                    )
                    if (report.removedCount > 0) {
                        Text(
                            text = stringResource(R.string.audio_cleanup_confirm),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }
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

            Column(modifier = Modifier.fillMaxWidth()) {
                SettingsCategoryHeader(title = stringResource(R.string.general_storage_heading))
                InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                    val storage = state.storageSummary
                    if (storage == null) {
                        Text(
                            text = stringResource(R.string.general_storage_loading),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 14.dp),
                        )
                    } else {
                        val cacheBytes = storage.updateCacheBytes + storage.tempCacheBytes
                        SingleLineSettingRow(
                            headline = stringResource(R.string.general_storage_total),
                            trailingValue = formatByteSize(storage.totalAppBytes),
                            showDefaultTrailingChevron = false,
                        )
                        TwoLineItemDivider()
                        SingleLineSettingRow(
                            headline = stringResource(R.string.general_storage_recordings),
                            trailingValue = formatByteSize(storage.audioBytes),
                            showDefaultTrailingChevron = false,
                        )
                        TwoLineItemDivider()
                        SingleLineSettingRow(
                            headline = stringResource(R.string.general_storage_models),
                            trailingValue = formatByteSize(storage.localModelsBytes),
                            showDefaultTrailingChevron = false,
                        )
                        TwoLineItemDivider()
                        SingleLineSettingRow(
                            headline = stringResource(R.string.general_storage_database),
                            trailingValue = formatByteSize(storage.databaseBytes),
                            showDefaultTrailingChevron = false,
                        )
                        TwoLineItemDivider()
                        SingleLineSettingRow(
                            headline = stringResource(R.string.general_storage_cache),
                            trailingValue = formatByteSize(cacheBytes),
                            showDefaultTrailingChevron = false,
                        )
                        TwoLineItemDivider()
                        SingleLineSettingRow(
                            headline = stringResource(R.string.general_storage_free),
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
                                colors = ButtonDefaults.filledTonalButtonColors(),
                            ) {
                                Icon(
                                    Icons.Rounded.CleaningServices,
                                    contentDescription = null,
                                    modifier = Modifier.size(18.dp),
                                )
                                Spacer(Modifier.width(6.dp))
                                Text(stringResource(R.string.general_storage_clear_cache))
                            }
                        }
                    }
                }
            }

            Column(modifier = Modifier.fillMaxWidth()) {
                SettingsCategoryHeader(title = stringResource(R.string.audio_cleanup_heading))
                InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                    Column(
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 14.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Row(
                            modifier = Modifier.horizontalScroll(rememberScrollState()),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            GeneralDiagnosticsViewModel.AUDIO_RETENTION_DAYS.forEach { value ->
                                LiquidChip(
                                    label = pluralStringResource(R.plurals.audio_cleanup_days, value, value),
                                    selected = days == value,
                                    onClick = { days = value },
                                    enabled = !state.checkingAudio,
                                    role = Role.RadioButton,
                                )
                            }
                        }
                        FilledTonalButton(
                            onClick = { onPreviewAudio(days) },
                            enabled = !state.checkingAudio,
                        ) {
                            Text(stringResource(R.string.audio_cleanup_review))
                        }
                        state.audioCleanupResult?.let { report ->
                            Text(
                                text = pluralStringResource(
                                    R.plurals.audio_cleanup_result,
                                    report.removedCount.toInt(),
                                    report.removedCount,
                                    formatByteSize(report.removedBytes),
                                    report.failedCount,
                                ),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
                SettingsSectionFooter(text = stringResource(R.string.audio_cleanup_hint))
            }
        }
    }
}
