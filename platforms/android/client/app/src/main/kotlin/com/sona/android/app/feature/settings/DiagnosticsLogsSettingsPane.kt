package com.sona.android.app.feature.settings

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.sona.android.app.R
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.component.SonaEmptyBackdropShape
import com.sona.android.app.ui.component.SonaEmptyState
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.component.SonaSettingsBadge
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.component.TwoLineItemRow
import com.sona.android.app.ui.component.rememberSonaListHorizontalPadding
import com.sona.android.app.ui.liquid.SonaOptionSheet
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.app.ui.theme.LocalSonaSemanticColors
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.DiagnosticsModelCheck
import com.sona.android.application.settings.DiagnosticsSummary
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import kotlinx.coroutines.delay
import com.composables.icons.lucide.AudioLines
import com.composables.icons.lucide.Bell
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.CircleCheck
import com.composables.icons.lucide.CircuitBoard
import com.composables.icons.lucide.Copy
import com.composables.icons.lucide.Cpu
import com.composables.icons.lucide.Download
import com.composables.icons.lucide.FileAudio
import com.composables.icons.lucide.FileText
import com.composables.icons.lucide.HardDrive
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.MemoryStick
import com.composables.icons.lucide.Mic
import com.composables.icons.lucide.RefreshCw
import com.composables.icons.lucide.SlidersHorizontal
import com.composables.icons.lucide.Trash2
import com.composables.icons.lucide.TriangleAlert
import com.sona.android.app.ui.component.SonaIcons

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun DiagnosticsLogsSettingsPane(
    state: GeneralDiagnosticsUiState,
    onShown: () -> Unit,
    onLogLevelChanged: (AppLogLevel) -> Unit,
    onRefreshDiagnostics: () -> Unit,
    onLoadRecentLogs: () -> Unit,
    onExportLogs: (String) -> Unit,
    onClearLogs: () -> Unit,
    onOpenModelsSettings: (SettingsSection) -> Unit,
    onBuildDiagnosticReport: () -> String,
    onDismissNotice: () -> Unit,
    modifier: Modifier = Modifier,
    extraBottomPadding: Dp = 0.dp,
) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val horizontalInset = rememberSonaListHorizontalPadding()
    var logLevelSheetVisible by rememberSaveable { mutableStateOf(false) }
    var logPreviewSheetVisible by rememberSaveable { mutableStateOf(false) }
    var reportCopied by rememberSaveable { mutableStateOf(false) }

    val logExporter = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("text/plain"),
    ) { uri -> uri?.let { onExportLogs(it.toString()) } }

    LaunchedEffect(Unit) { onShown() }
    LaunchedEffect(reportCopied) {
        if (reportCopied) {
            delay(2_500L)
            reportCopied = false
        }
    }

    // Re-check permissions when returning from Android system app settings.
    var sawInitialResume by remember { mutableStateOf(false) }
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                if (sawInitialResume) {
                    onRefreshDiagnostics()
                } else {
                    sawInitialResume = true
                }
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    val openAppPermissionSettings: () -> Unit = {
        runCatching {
            val intent = Intent(
                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.fromParts("package", context.packageName, null),
            ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            context.startActivity(intent)
        }
    }

    PullToRefreshBox(
        isRefreshing = state.loadingDiagnostics && state.diagnosticsSummary != null,
        onRefresh = onRefreshDiagnostics,
        modifier = modifier.fillMaxSize(),
    ) {
        Column(
            modifier = Modifier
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

                // 1. Health Overview Hero Card
                DiagnosticsHealthHeroCard(
                    diagnostics = state.diagnosticsSummary,
                    copied = reportCopied,
                    onCopyReport = {
                        val report = onBuildDiagnosticReport()
                        val clipboard = context.getSystemService(ClipboardManager::class.java)
                        clipboard?.setPrimaryClip(ClipData.newPlainText("Sona Diagnostics", report))
                        reportCopied = true
                    },
                )

                val diag = state.diagnosticsSummary
                if (diag != null) {
                    // 2. Speech Recognition Models Readiness
                    Column(modifier = Modifier.fillMaxWidth()) {
                        SettingsCategoryHeader(title = stringResource(R.string.general_diag_section_models))
                        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                            DiagnosticModelStatusRow(
                                headline = stringResource(R.string.general_diag_live_model),
                                icon = Lucide.AudioLines,
                                check = diag.liveModelCheck,
                                onClick = {
                                    onOpenModelsSettings(targetSectionForModelCheck(diag.liveModelCheck))
                                },
                            )
                            TwoLineItemDivider(startIndent = SonaCardDefaults.DividerIndentWithIcon)
                            DiagnosticModelStatusRow(
                                headline = stringResource(R.string.general_diag_batch_model),
                                icon = Lucide.FileAudio,
                                check = diag.batchModelCheck,
                                onClick = {
                                    onOpenModelsSettings(targetSectionForModelCheck(diag.batchModelCheck))
                                },
                            )
                        }
                    }

                    // 3. System Permissions
                    Column(modifier = Modifier.fillMaxWidth()) {
                        SettingsCategoryHeader(title = stringResource(R.string.general_diag_section_permissions))
                        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                            DiagnosticPermissionRow(
                                headline = stringResource(R.string.general_diag_mic_permission),
                                icon = Lucide.Mic,
                                granted = diag.microphonePermissionGranted,
                                onOpenSettings = openAppPermissionSettings,
                            )
                            TwoLineItemDivider(startIndent = SonaCardDefaults.DividerIndentWithIcon)
                            DiagnosticPermissionRow(
                                headline = stringResource(R.string.general_diag_notif_permission),
                                icon = Lucide.Bell,
                                granted = diag.notificationPermissionGranted,
                                onOpenSettings = openAppPermissionSettings,
                            )
                        }
                    }

                    // 4. Device & Runtime Environment (2x2 Metric Grid)
                    Column(modifier = Modifier.fillMaxWidth()) {
                        SettingsCategoryHeader(
                            title = stringResource(R.string.general_diag_section_environment),
                            trailing = {
                                DeviceTierPill(tier = diag.deviceTier)
                            },
                        )
                        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(12.dp),
                                verticalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    DeviceMetricTile(
                                        icon = Lucide.CircuitBoard,
                                        label = stringResource(R.string.general_diag_metric_abi),
                                        value = diag.deviceAbi,
                                        monospace = true,
                                        modifier = Modifier.weight(1f),
                                    )
                                    DeviceMetricTile(
                                        icon = Lucide.Cpu,
                                        label = stringResource(R.string.general_diag_metric_cpu),
                                        value = pluralStringResource(
                                            R.plurals.general_diag_cores,
                                            diag.cpuCores,
                                            diag.cpuCores,
                                        ),
                                        modifier = Modifier.weight(1f),
                                    )
                                }
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    DeviceMetricTile(
                                        icon = Lucide.MemoryStick,
                                        label = stringResource(R.string.general_diag_metric_ram),
                                        value = formatByteSize(diag.totalMemoryBytes),
                                        modifier = Modifier.weight(1f),
                                    )
                                    DeviceMetricTile(
                                        icon = Lucide.HardDrive,
                                        label = stringResource(R.string.general_diag_metric_storage),
                                        value = formatByteSize(diag.availableStorageBytes),
                                        modifier = Modifier.weight(1f),
                                    )
                                }
                            }
                        }
                    }
                }

                // 5. Log Management
                Column(modifier = Modifier.fillMaxWidth()) {
                    SettingsCategoryHeader(title = stringResource(R.string.general_logging_heading))
                    InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                        SingleLineSettingRow(
                            headline = stringResource(R.string.general_log_level),
                            trailingValue = stringResource(state.settings.logLevel.labelRes()),
                            leadingContent = { SonaSettingsBadge(icon = Lucide.SlidersHorizontal) },
                            onClick = { logLevelSheetVisible = true },
                        )
                        TwoLineItemDivider(startIndent = SonaCardDefaults.DividerIndentWithIcon)
                        SingleLineSettingRow(
                            headline = stringResource(R.string.general_log_file_title),
                            trailingValue = formatByteSize(state.logSizeBytes),
                            leadingContent = { SonaSettingsBadge(icon = Lucide.FileText) },
                            showDefaultTrailingChevron = false,
                        )
                        TwoLineItemDivider(startIndent = SonaCardDefaults.DividerIndentWithIcon)
                        SingleLineSettingRow(
                            headline = stringResource(R.string.general_logs_preview_action),
                            leadingContent = { SonaSettingsBadge(icon = Lucide.FileText) },
                            onClick = { logPreviewSheetVisible = true },
                        )
                        TwoLineItemDivider()
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 16.dp, vertical = 12.dp),
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            OutlinedButton(
                                onClick = onClearLogs,
                                enabled = state.logSizeBytes > 0L && !state.exportingLogs,
                                shape = RoundedCornerShape(16.dp),
                                modifier = Modifier.weight(1f),
                            ) {
                                Icon(
                                    Lucide.Trash2,
                                    contentDescription = null,
                                    modifier = Modifier.size(18.dp),
                                )
                                Spacer(Modifier.width(6.dp))
                                Text(stringResource(R.string.general_logs_clear))
                            }
                            FilledTonalButton(
                                onClick = { logExporter.launch("sona-android-logs.txt") },
                                enabled = !state.exportingLogs,
                                shape = RoundedCornerShape(16.dp),
                                modifier = Modifier.weight(1f),
                            ) {
                                Icon(
                                    Lucide.Download,
                                    contentDescription = null,
                                    modifier = Modifier.size(18.dp),
                                )
                                Spacer(Modifier.width(6.dp))
                                Text(stringResource(R.string.general_logs_export))
                            }
                        }
                    }
                }
            }
        }
    }

    if (logLevelSheetVisible) {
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
            onDismiss = { logLevelSheetVisible = false },
        )
    }

    if (logPreviewSheetVisible) {
        RecentLogsPreviewSheet(
            logsText = state.recentLogsPreview,
            loading = state.loadingLogsPreview,
            onLoad = onLoadRecentLogs,
            onCopy = { text ->
                val clipboard = context.getSystemService(ClipboardManager::class.java)
                clipboard?.setPrimaryClip(ClipData.newPlainText("Sona Logs", text))
            },
            onDismiss = { logPreviewSheetVisible = false },
        )
    }
}

@Composable
private fun DiagnosticsHealthHeroCard(
    diagnostics: DiagnosticsSummary?,
    copied: Boolean,
    onCopyReport: () -> Unit,
) {
    val semantic = LocalSonaSemanticColors.current
    if (diagnostics == null) {
        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 18.dp, vertical = 20.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                CircularProgressIndicator(
                    modifier = Modifier.size(22.dp),
                    strokeWidth = 2.2.dp,
                )
                Text(
                    text = stringResource(R.string.general_diagnostics_loading),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        return
    }

    val ready = diagnostics.overallStatus == "ready"
    val accentColor = if (ready) semantic.statusIdle else semantic.statusWarning
    val grantedPermissions = listOf(
        diagnostics.microphonePermissionGranted,
        diagnostics.notificationPermissionGranted,
    ).count { it }
    val readyModels = listOf(
        diagnostics.liveModelCheck.ready,
        diagnostics.batchModelCheck.ready,
    ).count { it }
    val formattedTime = remember(diagnostics.scannedAt) {
        formatDiagnosticScanTime(diagnostics.scannedAt)
    }

    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = SonaCardDefaults.CardShape,
        color = MaterialTheme.colorScheme.surfaceContainer,
        tonalElevation = 0.dp,
        shadowElevation = 0.dp,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Surface(
                    shape = CircleShape,
                    color = accentColor.copy(alpha = 0.14f),
                    contentColor = accentColor,
                    modifier = Modifier.size(46.dp),
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Icon(
                            imageVector = if (ready) Lucide.CircleCheck else Lucide.TriangleAlert,
                            contentDescription = null,
                            modifier = Modifier.size(24.dp),
                        )
                    }
                }
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    Text(
                        text = stringResource(
                            if (ready) {
                                R.string.general_diagnostics_ready
                            } else {
                                R.string.general_diagnostics_attention
                            },
                        ),
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.onSurface,
                    )
                    val summaryLine = buildList {
                        add(
                            stringResource(
                                R.string.general_diag_hero_summary,
                                grantedPermissions,
                                readyModels,
                            ),
                        )
                        if (!formattedTime.isNullOrBlank()) {
                            add(formattedTime)
                        }
                    }.joinToString(" · ")
                    Text(
                        text = summaryLine,
                        style = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = "tnum"),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            FilledTonalButton(
                onClick = onCopyReport,
                shape = RoundedCornerShape(16.dp),
                contentPadding = PaddingValues(horizontal = 16.dp, vertical = 10.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Icon(
                    imageVector = if (copied) Lucide.Check else Lucide.Copy,
                    contentDescription = null,
                    modifier = Modifier.size(18.dp),
                )
                Spacer(Modifier.width(8.dp))
                Text(
                    text = stringResource(
                        if (copied) R.string.sync_copied else R.string.general_diagnostics_copy,
                    ),
                )
            }
        }
    }
}

@Composable
private fun DiagnosticModelStatusRow(
    headline: String,
    icon: ImageVector,
    check: DiagnosticsModelCheck,
    onClick: () -> Unit,
) {
    val semantic = LocalSonaSemanticColors.current
    val (statusLabelRes, pillBg, pillFg) = when (check.detail) {
        "installed", "credential_configured" -> Triple(
            R.string.general_diag_status_ready,
            semantic.statusIdle.copy(alpha = 0.14f),
            semantic.statusIdle,
        )

        "credential_missing" -> Triple(
            R.string.general_diag_status_missing_key,
            semantic.statusWarning.copy(alpha = 0.16f),
            semantic.statusWarning,
        )

        "model_missing" -> Triple(
            R.string.general_diag_status_missing_model,
            semantic.statusWarning.copy(alpha = 0.16f),
            semantic.statusWarning,
        )

        else -> Triple(
            R.string.general_diag_status_unselected,
            MaterialTheme.colorScheme.surfaceContainerHighest,
            MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    TwoLineItemRow(
        headline = headline,
        supportingText = check.label.ifBlank { stringResource(R.string.general_diag_status_unselected) },
        leadingContent = { SonaSettingsBadge(icon = icon) },
        trailingContent = {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                DiagnosticStatusPill(
                    text = stringResource(statusLabelRes),
                    containerColor = pillBg,
                    contentColor = pillFg,
                )
                Icon(
                    imageVector = SonaIcons.ChevronRight,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.55f),
                    modifier = Modifier.size(20.dp),
                )
            }
        },
        onClick = onClick,
    )
}

@Composable
private fun DiagnosticPermissionRow(
    headline: String,
    icon: ImageVector,
    granted: Boolean,
    onOpenSettings: () -> Unit,
) {
    val semantic = LocalSonaSemanticColors.current
    val pillBg = if (granted) {
        semantic.statusIdle.copy(alpha = 0.14f)
    } else {
        semantic.statusWarning.copy(alpha = 0.16f)
    }
    val pillFg = if (granted) semantic.statusIdle else semantic.statusWarning

    SingleLineSettingRow(
        headline = headline,
        leadingContent = { SonaSettingsBadge(icon = icon) },
        trailingContent = {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                DiagnosticStatusPill(
                    text = stringResource(
                        if (granted) R.string.general_diag_granted else R.string.general_diag_missing,
                    ),
                    containerColor = pillBg,
                    contentColor = pillFg,
                )
                if (!granted) {
                    Icon(
                        imageVector = SonaIcons.ChevronRight,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.55f),
                        modifier = Modifier.size(20.dp),
                    )
                }
            }
        },
        showDefaultTrailingChevron = false,
        onClick = if (granted) null else onOpenSettings,
    )
}

@Composable
private fun DiagnosticStatusPill(
    text: String,
    containerColor: Color,
    contentColor: Color,
) {
    Surface(
        shape = CircleShape,
        color = containerColor,
        contentColor = contentColor,
    ) {
        Text(
            text = text,
            style = MaterialTheme.typography.labelSmall,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
        )
    }
}

@Composable
private fun DeviceTierPill(tier: String) {
    val (labelRes, container, content) = when (tier.lowercase(Locale.US)) {
        "high" -> Triple(
            R.string.local_device_tier_high,
            MaterialTheme.colorScheme.primaryContainer,
            MaterialTheme.colorScheme.onPrimaryContainer,
        )

        "limited" -> Triple(
            R.string.local_device_tier_limited,
            MaterialTheme.colorScheme.tertiaryContainer,
            MaterialTheme.colorScheme.onTertiaryContainer,
        )

        else -> Triple(
            R.string.local_device_tier_standard,
            MaterialTheme.colorScheme.secondaryContainer,
            MaterialTheme.colorScheme.onSecondaryContainer,
        )
    }
    DiagnosticStatusPill(
        text = stringResource(labelRes),
        containerColor = container,
        contentColor = content,
    )
}

@Composable
private fun DeviceMetricTile(
    icon: ImageVector,
    label: String,
    value: String,
    modifier: Modifier = Modifier,
    monospace: Boolean = false,
) {
    Surface(
        modifier = modifier,
        shape = SonaCardDefaults.SubGroupShape,
        color = MaterialTheme.colorScheme.surfaceContainerHigh.copy(alpha = 0.7f),
        tonalElevation = 0.dp,
        shadowElevation = 0.dp,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(
                    imageVector = icon,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(16.dp),
                )
                Text(
                    text = label,
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Text(
                text = value,
                style = MaterialTheme.typography.titleMedium.copy(
                    fontFamily = if (monospace) FontFamily.Monospace else FontFamily.Default,
                    fontFeatureSettings = "tnum",
                ),
                fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun RecentLogsPreviewSheet(
    logsText: String?,
    loading: Boolean,
    onLoad: () -> Unit,
    onCopy: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    var copied by remember { mutableStateOf(false) }

    LaunchedEffect(Unit) { onLoad() }
    LaunchedEffect(copied) {
        if (copied) {
            delay(2_000L)
            copied = false
        }
    }

    val hasLogs = !logsText.isNullOrBlank()

    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = stringResource(R.string.general_logs_preview_title),
        footer = {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                OutlinedButton(
                    onClick = onLoad,
                    enabled = !loading,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(
                        imageVector = Lucide.RefreshCw,
                        contentDescription = null,
                        modifier = Modifier.size(18.dp),
                    )
                    Spacer(Modifier.width(6.dp))
                    Text(stringResource(R.string.general_logs_preview_refresh))
                }
                FilledTonalButton(
                    onClick = {
                        logsText?.takeIf { it.isNotBlank() }?.let {
                            onCopy(it)
                            copied = true
                        }
                    },
                    enabled = hasLogs && !loading,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(
                        imageVector = if (copied) Lucide.Check else Lucide.Copy,
                        contentDescription = null,
                        modifier = Modifier.size(18.dp),
                    )
                    Spacer(Modifier.width(6.dp))
                    Text(
                        stringResource(
                            if (copied) R.string.sync_copied else R.string.general_logs_preview_copy,
                        ),
                    )
                }
            }
        },
    ) {
        when {
            loading && logsText == null -> {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 180.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    CircularProgressIndicator(modifier = Modifier.size(26.dp), strokeWidth = 2.4.dp)
                }
            }

            !hasLogs -> {
                SonaEmptyState(
                    icon = Lucide.FileText,
                    title = stringResource(R.string.general_logs_preview_empty),
                    backdropShape = SonaEmptyBackdropShape.SQUIRCLE,
                    compact = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            }

            else -> {
                Surface(
                    shape = SonaCardDefaults.SubGroupShape,
                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 180.dp, max = 420.dp),
                ) {
                    SelectionContainer {
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .verticalScroll(rememberScrollState())
                                .horizontalScroll(rememberScrollState())
                                .padding(14.dp),
                        ) {
                            Text(
                                text = logsText.orEmpty(),
                                style = MaterialTheme.typography.bodySmall.copy(
                                    fontFamily = FontFamily.Monospace,
                                    lineHeight = 18.sp,
                                ),
                                color = MaterialTheme.colorScheme.onSurface,
                            )
                        }
                    }
                }
            }
        }
    }
}

internal fun targetSectionForModelCheck(check: DiagnosticsModelCheck): SettingsSection =
    if (check.detail == "credential_missing" || check.detail == "credential_configured") {
        SettingsSection.ONLINE_MODELS
    } else {
        SettingsSection.LOCAL_MODELS
    }

internal fun formatDiagnosticScanTime(
    scannedAtIso: String,
    zoneId: ZoneId = ZoneId.systemDefault(),
    locale: Locale = Locale.getDefault(),
): String? {
    val trimmed = scannedAtIso.trim()
    if (trimmed.isEmpty()) return null
    return runCatching {
        val instant = Instant.parse(trimmed)
        DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT)
            .withLocale(locale)
            .withZone(zoneId)
            .format(instant)
    }.getOrNull()
}
