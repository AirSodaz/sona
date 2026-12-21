package com.sona.android.app.feature.settings

import android.content.ClipData
import android.content.ClipboardManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.component.SonaOptionSettingRow
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.component.rememberSonaListHorizontalPadding
import com.sona.android.app.ui.liquid.SonaOptionSheet
import com.sona.android.application.settings.AppLogLevel
import java.util.Locale
import kotlinx.coroutines.delay

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun DiagnosticsLogsSettingsPane(
    state: GeneralDiagnosticsUiState,
    onShown: () -> Unit,
    onLogLevelChanged: (AppLogLevel) -> Unit,
    onRefreshDiagnostics: () -> Unit,
    onExportLogs: (String) -> Unit,
    onClearLogs: () -> Unit,
    onOpenModelsSettings: (SettingsSection) -> Unit,
    onBuildDiagnosticReport: () -> String,
    onDismissNotice: () -> Unit,
    modifier: Modifier = Modifier,
    extraBottomPadding: Dp = 0.dp,
) {
    val context = LocalContext.current
    val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val horizontalInset = rememberSonaListHorizontalPadding()
    var logLevelDialogVisible by rememberSaveable { mutableStateOf(false) }
    var copiedBanner by rememberSaveable { mutableStateOf(false) }

    val logExporter = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("text/plain"),
    ) { uri -> uri?.let { onExportLogs(it.toString()) } }

    LaunchedEffect(Unit) { onShown() }
    LaunchedEffect(copiedBanner) {
        if (copiedBanner) {
            delay(2_500L)
            copiedBanner = false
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
                SettingsCategoryHeader(title = stringResource(R.string.general_logging_heading))
                InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                    SonaOptionSettingRow(
                        headline = stringResource(R.string.general_log_level),
                        selectedValueText = stringResource(state.settings.logLevel.labelRes()),
                        onClick = { logLevelDialogVisible = true },
                    )
                    TwoLineItemDivider()
                    SingleLineSettingRow(
                        headline = stringResource(R.string.general_log_file_title),
                        trailingValue = formatByteSize(state.logSizeBytes),
                        showDefaultTrailingChevron = false,
                    )
                    TwoLineItemDivider()
                    FlowRow(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 12.dp),
                        horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.End),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        OutlinedButton(
                            onClick = onClearLogs,
                            enabled = state.logSizeBytes > 0L && !state.exportingLogs,
                        ) {
                            Icon(Icons.Rounded.DeleteOutline, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(6.dp))
                            Text(stringResource(R.string.general_logs_clear))
                        }
                        FilledTonalButton(
                            onClick = { logExporter.launch("sona-android-logs.txt") },
                            enabled = !state.exportingLogs,
                        ) {
                            Icon(Icons.Rounded.Download, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(6.dp))
                            Text(stringResource(R.string.general_logs_export))
                        }
                    }
                }
            }

            Column(modifier = Modifier.fillMaxWidth()) {
                SettingsCategoryHeader(
                    title = stringResource(R.string.general_diagnostics_heading),
                    trailing = {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            IconButton(
                                onClick = {
                                    val report = onBuildDiagnosticReport()
                                    val clipboard = context.getSystemService(ClipboardManager::class.java)
                                    clipboard?.setPrimaryClip(ClipData.newPlainText("Sona Diagnostics", report))
                                    copiedBanner = true
                                },
                                modifier = Modifier.size(36.dp),
                            ) {
                                Icon(
                                    Icons.Rounded.ContentCopy,
                                    contentDescription = stringResource(R.string.general_diagnostics_copy),
                                    modifier = Modifier.size(18.dp),
                                )
                            }
                            IconButton(
                                onClick = onRefreshDiagnostics,
                                enabled = !state.loadingDiagnostics,
                                modifier = Modifier.size(36.dp),
                            ) {
                                if (state.loadingDiagnostics) {
                                    CircularProgressIndicator(modifier = Modifier.size(18.dp), strokeWidth = 2.dp)
                                } else {
                                    Icon(
                                        Icons.Rounded.Refresh,
                                        contentDescription = stringResource(R.string.general_diagnostics_refresh),
                                        modifier = Modifier.size(18.dp),
                                    )
                                }
                            }
                        }
                    },
                )
                InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                    if (copiedBanner) {
                        Text(
                            text = stringResource(R.string.sync_copied),
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                        )
                    }

                    val diag = state.diagnosticsSummary
                    if (diag == null) {
                        Text(
                            text = stringResource(R.string.general_diagnostics_loading),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 14.dp),
                        )
                    } else {
                        val ready = diag.overallStatus == "ready"
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 16.dp, vertical = 12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(
                                imageVector = if (ready) Icons.Rounded.CheckCircle else Icons.Rounded.WarningAmber,
                                contentDescription = null,
                                tint = if (ready) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error,
                                modifier = Modifier.size(20.dp),
                            )
                            Text(
                                text = stringResource(
                                    if (ready) {
                                        R.string.general_diagnostics_ready
                                    } else {
                                        R.string.general_diagnostics_attention
                                    },
                                ),
                                style = MaterialTheme.typography.bodyLarge,
                                fontWeight = FontWeight.Medium,
                            )
                        }
                        TwoLineItemDivider()
                        SingleLineSettingRow(
                            headline = stringResource(R.string.general_diag_device),
                            trailingValue = stringResource(
                                R.string.general_diag_device_summary,
                                diag.deviceAbi,
                                diag.deviceTier.uppercase(Locale.US),
                                pluralStringResource(R.plurals.general_diag_cores, diag.cpuCores, diag.cpuCores),
                                formatByteSize(diag.totalMemoryBytes),
                            ),
                            showDefaultTrailingChevron = false,
                        )
                        TwoLineItemDivider()
                        SingleLineSettingRow(
                            headline = stringResource(R.string.general_diag_mic_permission),
                            trailingValue = stringResource(
                                if (diag.microphonePermissionGranted) {
                                    R.string.general_diag_granted
                                } else {
                                    R.string.general_diag_missing
                                },
                            ),
                            showDefaultTrailingChevron = false,
                        )
                        TwoLineItemDivider()
                        SingleLineSettingRow(
                            headline = stringResource(R.string.general_diag_notif_permission),
                            trailingValue = stringResource(
                                if (diag.notificationPermissionGranted) {
                                    R.string.general_diag_granted
                                } else {
                                    R.string.general_diag_missing
                                },
                            ),
                            showDefaultTrailingChevron = false,
                        )
                        TwoLineItemDivider()
                        SingleLineSettingRow(
                            headline = stringResource(R.string.general_diag_live_model),
                            trailingValue = formatModelCheckValue(diag.liveModelCheck.label, diag.liveModelCheck.detail),
                            showDefaultTrailingChevron = false,
                        )
                        TwoLineItemDivider()
                        SingleLineSettingRow(
                            headline = stringResource(R.string.general_diag_batch_model),
                            trailingValue = formatModelCheckValue(diag.batchModelCheck.label, diag.batchModelCheck.detail),
                            showDefaultTrailingChevron = false,
                        )

                        if (!diag.liveModelCheck.ready || !diag.batchModelCheck.ready) {
                            TwoLineItemDivider()
                            val targetSection = if (
                                diag.liveModelCheck.detail == "credential_missing" ||
                                diag.batchModelCheck.detail == "credential_missing"
                            ) {
                                SettingsSection.ONLINE_MODELS
                            } else {
                                SettingsSection.LOCAL_MODELS
                            }
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(horizontal = 16.dp, vertical = 12.dp),
                                horizontalArrangement = Arrangement.End,
                            ) {
                                FilledTonalButton(onClick = { onOpenModelsSettings(targetSection) }) {
                                    Text(stringResource(R.string.general_diag_open_recognition))
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if (logLevelDialogVisible) {
        val options = AppLogLevel.entries.map { level ->
            SonaOptionItem(
                value = level,
                label = stringResource(level.labelRes()),
            )
        }
        SonaOptionSheet(
            title = stringResource(R.string.general_log_level),
            options = options,
            selectedValue = state.settings.logLevel,
            onSelect = onLogLevelChanged,
            onDismiss = { logLevelDialogVisible = false },
        )
    }
}

@Composable
private fun formatModelCheckValue(label: String, detail: String): String {
    val statusText = when (detail) {
        "installed", "credential_configured" -> stringResource(R.string.general_diag_status_ready)
        "credential_missing" -> stringResource(R.string.general_diag_status_missing_key)
        "model_missing" -> stringResource(R.string.general_diag_status_missing_model)
        else -> stringResource(R.string.general_diag_status_unselected)
    }
    return "$label ($statusText)"
}
