package com.sona.android.app.feature.settings

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import androidx.compose.foundation.BorderStroke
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
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.CircleAlert
import com.composables.icons.lucide.CircleCheck
import com.composables.icons.lucide.CloudDownload
import com.composables.icons.lucide.Download
import com.composables.icons.lucide.FileText
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.RefreshCw
import com.composables.icons.lucide.Smartphone
import com.sona.android.app.R
import com.sona.android.app.feature.settings.localmodels.formatTransferSpeed
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.component.SonaIcons
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.component.rememberSonaListHorizontalPadding
import com.sona.android.app.ui.liquid.SonaOptionSheet
import com.sona.android.app.ui.theme.LocalSonaDarkTheme
import com.sona.android.app.ui.theme.LocalSonaSemanticColors
import com.sona.android.app.ui.theme.SonaColorEngine
import com.sona.android.app.ui.theme.SonaSemanticColors
import com.sona.android.application.settings.AppBuildInfo
import com.sona.android.application.settings.AppUpdateChannel
import com.sona.android.application.settings.AppUpdateErrorCategory
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.ReleaseNotesParser

private const val PROJECT_URL = "https://github.com/AirSodaz/sona"

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AboutSettingsPane(
    state: AboutSettingsUiState,
    onDisposed: () -> Unit,
    onCheckForUpdates: () -> Unit,
    modifier: Modifier = Modifier,
    onDownloadUpdate: () -> Unit = {},
    onCancelDownload: () -> Unit = {},
    onInstallUpdate: () -> Unit = {},
    onIgnoreUpdate: () -> Unit = {},
    onClearIgnoredUpdate: () -> Unit = {},
    onOpenReleaseNotes: () -> Unit = {},
    onRetryWithMirror: (GitHubMirrorStrategy) -> Unit = {},
    extraBottomPadding: Dp = 0.dp,
) {
    val uriHandler = LocalUriHandler.current
    val context = LocalContext.current
    val currentOnDisposed by rememberUpdatedState(onDisposed)
    val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val horizontalInset = rememberSonaListHorizontalPadding()
    var mirrorPickerVisible by rememberSaveable { mutableStateOf(false) }

    DisposableEffect(Unit) {
        onDispose {
            if (shouldResetAboutStatusOnDispose(context.findActivity()?.isChangingConfigurations == true)) {
                currentOnDisposed()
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
            InsetGroupedCard {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    SonaBrandAppIcon(modifier = Modifier.size(64.dp))
                    Spacer(Modifier.width(16.dp))
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text(
                            text = state.build.appName,
                            style = MaterialTheme.typography.headlineSmall,
                            fontWeight = FontWeight.SemiBold,
                        )
                        VersionChannelBadge(
                            displayVersion = state.build.displayVersion,
                            channel = state.build.channel,
                        )
                        Text(
                            text = stringResource(R.string.about_build_code, state.build.versionCode),
                            style = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = "tnum"),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }

            Column(modifier = Modifier.fillMaxWidth()) {
                SettingsCategoryHeader(title = stringResource(R.string.about_update_heading))
                InsetGroupedCard {
                    Column(
                        modifier = Modifier.padding(16.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        if (state.build.isUpdateSupported) {
                            UpdateStatusCardContent(
                                build = state.build,
                                status = state.updateStatus,
                                lastCheckedAtMillis = state.lastCheckedAtMillis,
                                githubMirror = state.githubMirror,
                                onCheckForUpdates = onCheckForUpdates,
                                onDownloadUpdate = onDownloadUpdate,
                                onCancelDownload = onCancelDownload,
                                onInstallUpdate = onInstallUpdate,
                                onIgnoreUpdate = onIgnoreUpdate,
                                onClearIgnoredUpdate = onClearIgnoredUpdate,
                                onOpenReleaseNotes = onOpenReleaseNotes,
                                onSwitchMirror = { mirrorPickerVisible = true },
                                onOpenRelease = { url ->
                                    if (ReleaseNotesParser.isSafeHttpsUrl(url)) {
                                        runCatching { uriHandler.openUri(url) }
                                    }
                                },
                            )
                        } else {
                            val channelLabel = stringResource(state.build.channel.labelRes)
                            Text(
                                text = stringResource(R.string.about_update_disabled_for_channel, channelLabel),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }

            InsetGroupedCard {
                SingleLineSettingRow(
                    headline = stringResource(R.string.about_project_page),
                    showDefaultTrailingChevron = false,
                    trailingContent = {
                        Icon(
                            SonaIcons.OpenInNew,
                            contentDescription = stringResource(R.string.about_open_external),
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(18.dp),
                        )
                    },
                    onClick = { runCatching { uriHandler.openUri(PROJECT_URL) } },
                )
            }
        }
    }

    if (mirrorPickerVisible) {
        val options = listOfNotNull(
            GitHubMirrorStrategy.AUTO,
            GitHubMirrorStrategy.DIRECT,
            GitHubMirrorStrategy.GH_NET,
            GitHubMirrorStrategy.GH_PROXY,
            GitHubMirrorStrategy.CUSTOM.takeIf { !state.githubCustomMirrorUrl.isNullOrBlank() },
        ).map { mirror ->
            SonaOptionItem(
                value = mirror,
                label = stringResource(mirror.labelRes()),
            )
        }
        SonaOptionSheet(
            title = stringResource(R.string.network_github_mirror),
            options = options,
            selectedValue = state.githubMirror,
            onSelect = onRetryWithMirror,
            onDismiss = { mirrorPickerVisible = false },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun UpdateStatusCardContent(
    build: AppBuildInfo,
    status: AboutUpdateStatus,
    lastCheckedAtMillis: Long?,
    githubMirror: GitHubMirrorStrategy,
    onCheckForUpdates: () -> Unit,
    onDownloadUpdate: () -> Unit,
    onCancelDownload: () -> Unit,
    onInstallUpdate: () -> Unit,
    onIgnoreUpdate: () -> Unit,
    onClearIgnoredUpdate: () -> Unit,
    onOpenReleaseNotes: () -> Unit,
    onSwitchMirror: () -> Unit,
    onOpenRelease: (String) -> Unit,
) {
    val semanticColors = LocalSonaSemanticColors.current
    val lastCheckedFormatted = remember(lastCheckedAtMillis) {
        lastCheckedAtMillis?.let { formatCheckTimestamp(it) }
    }
    val lastCheckedSubtitle = if (lastCheckedFormatted != null) {
        stringResource(R.string.about_update_last_checked, lastCheckedFormatted)
    } else {
        stringResource(R.string.about_update_last_checked_never)
    }

    val icon = when (status) {
        AboutUpdateStatus.Idle -> Lucide.CloudDownload
        AboutUpdateStatus.Checking -> null
        is AboutUpdateStatus.UpToDate -> Lucide.CircleCheck
        is AboutUpdateStatus.UpdateAvailable -> Lucide.CloudDownload
        is AboutUpdateStatus.Downloading -> Lucide.Download
        is AboutUpdateStatus.Verifying -> null
        is AboutUpdateStatus.ReadyToInstall ->
            if (status.lastApplyError != null) Lucide.CircleAlert else Lucide.CircleCheck
        is AboutUpdateStatus.Error -> Lucide.CircleAlert
    }

    val badgeTint = when (status) {
        is AboutUpdateStatus.UpToDate -> semanticColors.statusIdle
        is AboutUpdateStatus.ReadyToInstall ->
            if (status.lastApplyError != null) semanticColors.statusWarning else semanticColors.statusIdle
        is AboutUpdateStatus.Error -> MaterialTheme.colorScheme.error
        is AboutUpdateStatus.UpdateAvailable,
        is AboutUpdateStatus.Downloading,
        is AboutUpdateStatus.Verifying,
        AboutUpdateStatus.Checking,
        -> MaterialTheme.colorScheme.primary
        AboutUpdateStatus.Idle -> MaterialTheme.colorScheme.onSurfaceVariant
    }

    val titleText = when (status) {
        AboutUpdateStatus.Idle -> stringResource(R.string.about_update_heading)
        AboutUpdateStatus.Checking -> stringResource(R.string.about_update_checking)
        is AboutUpdateStatus.UpToDate -> stringResource(R.string.about_update_current)
        is AboutUpdateStatus.UpdateAvailable -> stringResource(
            R.string.about_update_available,
            status.release.versionName,
        )
        is AboutUpdateStatus.Downloading -> stringResource(R.string.about_update_downloading)
        is AboutUpdateStatus.Verifying -> stringResource(R.string.about_update_verifying)
        is AboutUpdateStatus.ReadyToInstall -> stringResource(
            R.string.about_update_ready_to_install,
            status.release.versionName,
        )
        is AboutUpdateStatus.Error -> when (status.category) {
            AppUpdateErrorCategory.NETWORK ->
                if (status.release != null) {
                    stringResource(R.string.about_update_download_failed)
                } else {
                    stringResource(R.string.about_update_failed)
                }
            AppUpdateErrorCategory.VERIFICATION_FAILED -> stringResource(R.string.about_update_verify_failed)
            AppUpdateErrorCategory.UNSUPPORTED_ABI -> stringResource(R.string.about_update_unsupported_abi)
            AppUpdateErrorCategory.WIFI_REQUIRED -> stringResource(R.string.about_update_wifi_required)
            AppUpdateErrorCategory.INSTALL_PERMISSION_REQUIRED -> stringResource(R.string.about_install_permission_title)
            AppUpdateErrorCategory.INSTALL_FAILED -> stringResource(R.string.about_update_install_failed)
        }
    }

    val release = when (status) {
        is AboutUpdateStatus.UpdateAvailable -> status.release
        is AboutUpdateStatus.ReadyToInstall -> status.release
        is AboutUpdateStatus.Error -> status.release
        else -> null
    }
    val hasReleaseNotes = remember(release?.notes) {
        ReleaseNotesParser.sanitizeReleaseNotes(release?.notes) != null
    }
    val resolvedExternalCompare = remember(
        build.channel,
        build.commitSha,
        build.buildNumber,
        release?.versionName,
        release?.notes,
    ) {
        release?.let { rel ->
            ReleaseNotesParser.resolveReleaseCompareInfo(
                channel = build.channel,
                targetVersion = rel.versionName,
                body = rel.notes,
                baselineCommitSha = build.commitSha,
                baselineBuildNumber = build.buildNumber,
            )
        }
    }
    val fallbackReleaseUrl = resolvedExternalCompare?.url ?: release?.releasePageUrl.orEmpty()
    val fallbackReleaseLabel = if (resolvedExternalCompare?.isCompareUrl == true) {
        stringResource(R.string.about_update_compare_on_github)
    } else {
        stringResource(R.string.about_update_view_release)
    }

    val subtitleText = when (status) {
        AboutUpdateStatus.Idle,
        AboutUpdateStatus.Checking,
        is AboutUpdateStatus.UpToDate,
        -> lastCheckedSubtitle
        is AboutUpdateStatus.Downloading -> {
            val total = status.totalBytes ?: 0L
            val speed = status.speedBytesPerSec?.takeIf { it > 0L }?.let(::formatTransferSpeed)
            buildList {
                if (total > 0L) {
                    val pct = ((status.downloadedBytes * 100) / total).toInt().coerceIn(0, 100)
                    add("${formatByteSize(status.downloadedBytes)} / ${formatByteSize(total)} ($pct%)")
                } else if (status.downloadedBytes > 0L) {
                    add(formatByteSize(status.downloadedBytes))
                }
                speed?.let(::add)
            }.joinToString(" · ").takeIf { it.isNotEmpty() }
        }
        is AboutUpdateStatus.Verifying -> "v${status.release.versionName}"
        is AboutUpdateStatus.UpdateAvailable,
        is AboutUpdateStatus.ReadyToInstall,
        is AboutUpdateStatus.Error,
        -> release?.let { rel ->
            buildList {
                formatReleaseDate(rel.pubDate)?.let(::add)
                if (status is AboutUpdateStatus.UpdateAvailable && status.matchingAsset != null) {
                    add("${status.matchingAsset.abi} · ${formatByteSize(status.matchingAsset.sizeBytes)}")
                }
                if (rel.signing == "debug") {
                    add(stringResource(R.string.about_update_preview_signed))
                }
            }.joinToString(" · ").takeIf { it.isNotEmpty() }
        } ?: lastCheckedSubtitle
    }

    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Surface(
                shape = RoundedCornerShape(12.dp),
                color = badgeTint.copy(alpha = 0.14f),
                modifier = Modifier.size(40.dp),
            ) {
                Box(contentAlignment = Alignment.Center) {
                    if (status is AboutUpdateStatus.Checking || status is AboutUpdateStatus.Verifying) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(20.dp),
                            strokeWidth = 2.dp,
                            color = badgeTint,
                        )
                    } else if (icon != null) {
                        Icon(
                            imageVector = icon,
                            contentDescription = null,
                            tint = badgeTint,
                            modifier = Modifier.size(20.dp),
                        )
                    }
                }
            }

            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(
                    text = titleText,
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.onSurface,
                )
                if (!subtitleText.isNullOrBlank()) {
                    Text(
                        text = subtitleText,
                        style = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = "tnum"),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }

        if (status is AboutUpdateStatus.Downloading) {
            val total = status.totalBytes ?: 0L
            if (total > 0L) {
                val fraction = (status.downloadedBytes.toFloat() / total.toFloat()).coerceIn(0f, 1f)
                LinearProgressIndicator(
                    progress = { fraction },
                    modifier = Modifier.fillMaxWidth(),
                )
            } else {
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            }
        } else if (status is AboutUpdateStatus.Verifying) {
            LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
        }

        if (status is AboutUpdateStatus.ReadyToInstall && !status.lastApplyError.isNullOrBlank()) {
            Surface(
                shape = RoundedCornerShape(12.dp),
                color = MaterialTheme.colorScheme.errorContainer,
                contentColor = MaterialTheme.colorScheme.onErrorContainer,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(
                    text = stringResource(R.string.about_update_apply_failed_hint, status.lastApplyError),
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.padding(12.dp),
                )
            }
        }

        if (status !is AboutUpdateStatus.UpToDate && status !is AboutUpdateStatus.Verifying) {
            FlowRow(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                when (status) {
                    is AboutUpdateStatus.UpdateAvailable -> {
                        if (hasReleaseNotes) {
                            TextButton(onClick = onOpenReleaseNotes) {
                                Icon(Lucide.FileText, contentDescription = null, modifier = Modifier.size(16.dp))
                                Spacer(Modifier.width(6.dp))
                                Text(stringResource(R.string.about_update_release_notes_btn))
                            }
                        } else if (status.matchingAsset != null) {
                            TextButton(onClick = { onOpenRelease(fallbackReleaseUrl) }) {
                                Text(fallbackReleaseLabel)
                            }
                        }
                        if (status.isIgnored) {
                            OutlinedButton(onClick = onClearIgnoredUpdate) {
                                Text(stringResource(R.string.about_update_unignore))
                            }
                        } else {
                            TextButton(onClick = onIgnoreUpdate) {
                                Text(stringResource(R.string.about_update_ignore))
                            }
                        }
                        if (status.matchingAsset != null) {
                            Button(onClick = onDownloadUpdate) {
                                Icon(Lucide.Download, contentDescription = null, modifier = Modifier.size(18.dp))
                                Spacer(Modifier.width(6.dp))
                                Text(stringResource(R.string.about_download_install))
                            }
                        } else {
                            FilledTonalButton(onClick = { onOpenRelease(fallbackReleaseUrl) }) {
                                Text(fallbackReleaseLabel)
                                Spacer(Modifier.width(6.dp))
                                Icon(SonaIcons.OpenInNew, contentDescription = null, modifier = Modifier.size(18.dp))
                            }
                        }
                    }

                    is AboutUpdateStatus.Downloading -> {
                        OutlinedButton(onClick = onCancelDownload) {
                            Text(stringResource(R.string.action_cancel))
                        }
                    }

                    is AboutUpdateStatus.ReadyToInstall -> {
                        if (hasReleaseNotes) {
                            TextButton(onClick = onOpenReleaseNotes) {
                                Icon(Lucide.FileText, contentDescription = null, modifier = Modifier.size(16.dp))
                                Spacer(Modifier.width(6.dp))
                                Text(stringResource(R.string.about_update_release_notes_btn))
                            }
                        } else {
                            TextButton(onClick = { onOpenRelease(fallbackReleaseUrl) }) {
                                Text(fallbackReleaseLabel)
                            }
                        }
                        OutlinedButton(onClick = onCheckForUpdates) {
                            Icon(Lucide.RefreshCw, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(Modifier.width(6.dp))
                            Text(stringResource(R.string.about_check_updates))
                        }
                        Button(onClick = onInstallUpdate) {
                            Icon(Lucide.Smartphone, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(6.dp))
                            Text(stringResource(R.string.about_install_now))
                        }
                    }

                    is AboutUpdateStatus.Error -> {
                        status.release?.let { errRelease ->
                            when (status.category) {
                                AppUpdateErrorCategory.UNSUPPORTED_ABI -> {
                                    OutlinedButton(onClick = onCheckForUpdates) {
                                        Icon(Lucide.RefreshCw, contentDescription = null, modifier = Modifier.size(16.dp))
                                        Spacer(Modifier.width(6.dp))
                                        Text(stringResource(R.string.about_check_updates))
                                    }
                                    FilledTonalButton(onClick = { onOpenRelease(fallbackReleaseUrl) }) {
                                        Text(stringResource(R.string.about_view_update))
                                        Spacer(Modifier.width(6.dp))
                                        Icon(
                                            SonaIcons.OpenInNew,
                                            contentDescription = null,
                                            modifier = Modifier.size(18.dp),
                                        )
                                    }
                                }
                                AppUpdateErrorCategory.INSTALL_FAILED,
                                AppUpdateErrorCategory.INSTALL_PERMISSION_REQUIRED -> {
                                    TextButton(onClick = { onOpenRelease(fallbackReleaseUrl) }) {
                                        Text(stringResource(R.string.about_view_update))
                                    }
                                    Button(onClick = onDownloadUpdate) {
                                        Icon(Lucide.Smartphone, contentDescription = null, modifier = Modifier.size(18.dp))
                                        Spacer(Modifier.width(6.dp))
                                        Text(stringResource(R.string.about_install_now))
                                    }
                                }
                                AppUpdateErrorCategory.WIFI_REQUIRED -> {
                                    TextButton(onClick = { onOpenRelease(fallbackReleaseUrl) }) {
                                        Text(stringResource(R.string.about_view_update))
                                    }
                                    Button(onClick = onDownloadUpdate) {
                                        Icon(Lucide.RefreshCw, contentDescription = null, modifier = Modifier.size(18.dp))
                                        Spacer(Modifier.width(6.dp))
                                        Text(stringResource(R.string.about_retry_download))
                                    }
                                }
                                AppUpdateErrorCategory.NETWORK,
                                AppUpdateErrorCategory.VERIFICATION_FAILED -> {
                                    if (hasReleaseNotes) {
                                        TextButton(onClick = onOpenReleaseNotes) {
                                            Text(stringResource(R.string.about_update_release_notes_btn))
                                        }
                                    } else {
                                        TextButton(onClick = { onOpenRelease(fallbackReleaseUrl) }) {
                                            Text(fallbackReleaseLabel)
                                        }
                                    }
                                    if (status.category == AppUpdateErrorCategory.VERIFICATION_FAILED) {
                                        OutlinedButton(onClick = onCheckForUpdates) {
                                            Text(stringResource(R.string.about_check_updates))
                                        }
                                    }
                                    OutlinedButton(onClick = onSwitchMirror) {
                                        Text(
                                            stringResource(
                                                R.string.about_switch_mirror,
                                                stringResource(githubMirror.labelRes()),
                                            ),
                                        )
                                    }
                                    Button(onClick = onDownloadUpdate) {
                                        Icon(Lucide.RefreshCw, contentDescription = null, modifier = Modifier.size(18.dp))
                                        Spacer(Modifier.width(6.dp))
                                        Text(stringResource(R.string.about_retry_download))
                                    }
                                }
                            }
                        } ?: run {
                            if (status.category == AppUpdateErrorCategory.NETWORK) {
                                OutlinedButton(onClick = onSwitchMirror) {
                                    Text(
                                        stringResource(
                                            R.string.about_switch_mirror,
                                            stringResource(githubMirror.labelRes()),
                                        ),
                                    )
                                }
                            }
                            FilledTonalButton(onClick = onCheckForUpdates) {
                                Icon(Lucide.RefreshCw, contentDescription = null)
                                Spacer(Modifier.width(8.dp))
                                Text(stringResource(R.string.about_check_updates))
                            }
                        }
                    }

                    AboutUpdateStatus.Idle,
                    AboutUpdateStatus.Checking -> {
                        FilledTonalButton(
                            onClick = onCheckForUpdates,
                            enabled = status !is AboutUpdateStatus.Checking,
                        ) {
                            Icon(Lucide.RefreshCw, contentDescription = null)
                            Spacer(Modifier.width(8.dp))
                            Text(stringResource(R.string.about_check_updates))
                        }
                    }

                    is AboutUpdateStatus.UpToDate,
                    is AboutUpdateStatus.Verifying -> Unit
                }
            }
        }
    }
}

internal data class BrandIconPalette(
    val background: Color,
    val foreground: Color,
)

internal fun resolveBrandIconPalette(isDark: Boolean): BrandIconPalette = if (isDark) {
    BrandIconPalette(
        background = Color(0xFF202020),
        foreground = Color(0xFFD9C2B2),
    )
} else {
    BrandIconPalette(
        background = Color(0xFFF9F5F0),
        foreground = Color(0xFF5C4D43),
    )
}

/**
 * Brand app icon matching desktop `sona.svg` and launcher adaptive icon proportions without
 * adaptive safe-zone double-shrinking or Material You container color clashes.
 */
@Composable
private fun SonaBrandAppIcon(
    modifier: Modifier = Modifier,
) {
    val isDark = LocalSonaDarkTheme.current
    val palette = resolveBrandIconPalette(isDark)
    Surface(
        shape = SonaCardDefaults.SubGroupShape,
        color = palette.background,
        border = BorderStroke(
            width = 0.75.dp,
            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = if (isDark) 0.35f else 0.45f),
        ),
        modifier = modifier,
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .drawWithCache {
                    val scale = size.minDimension / 512f
                    val offsetX = (size.width - 512f * scale) * 0.5f
                    val offsetY = (size.height - 512f * scale) * 0.5f
                    fun px(x: Float) = offsetX + x * scale
                    fun py(y: Float) = offsetY + y * scale

                    val wavePath = Path().apply {
                        moveTo(px(320f), py(112f))
                        cubicTo(px(272f), py(112f), px(192f), py(112f), px(192f), py(192f))
                        cubicTo(px(192f), py(272f), px(320f), py(240f), px(320f), py(320f))
                        cubicTo(px(320f), py(400f), px(240f), py(400f), px(192f), py(400f))
                    }
                    val waveStroke = Stroke(
                        width = 48f * scale,
                        cap = StrokeCap.Round,
                        join = StrokeJoin.Round,
                    )
                    val accentColor = palette.foreground.copy(alpha = 0.6f)
                    val accentStrokeWidth = 32f * scale
                    val leftStart = Offset(px(128f), py(224f))
                    val leftEnd = Offset(px(128f), py(288f))
                    val rightStart = Offset(px(384f), py(224f))
                    val rightEnd = Offset(px(384f), py(288f))

                    onDrawBehind {
                        drawPath(
                            path = wavePath,
                            color = palette.foreground,
                            style = waveStroke,
                        )
                        drawLine(
                            color = accentColor,
                            start = leftStart,
                            end = leftEnd,
                            strokeWidth = accentStrokeWidth,
                            cap = StrokeCap.Round,
                        )
                        drawLine(
                            color = accentColor,
                            start = rightStart,
                            end = rightEnd,
                            strokeWidth = accentStrokeWidth,
                            cap = StrokeCap.Round,
                        )
                    }
                },
        )
    }
}

internal data class VersionChannelBadgeColors(
    val labelColor: Color,
    val borderColor: Color,
)

internal fun resolveVersionChannelBadgeColors(
    channel: AppUpdateChannel,
    surfaceColor: Color,
    semanticColors: SonaSemanticColors,
    stableBorderColor: Color,
): VersionChannelBadgeColors {
    val isLightSurface = surfaceColor.luminance() >= 0.5f
    val baseColor = when (channel) {
        AppUpdateChannel.STABLE -> semanticColors.statusIdle
        AppUpdateChannel.NIGHTLY -> if (isLightSurface) Color(0xFF6D28D9) else Color(0xFFA78BFA)
        AppUpdateChannel.CI -> if (isLightSurface) Color(0xFF1D4ED8) else Color(0xFF60A5FA)
        AppUpdateChannel.DEV -> semanticColors.statusWarning
    }
    val labelColor = SonaColorEngine.ensureContrast(
        foreground = baseColor,
        background = surfaceColor,
        minRatio = 4.5,
        preferLighter = !isLightSurface,
    )
    val borderColor = if (channel == AppUpdateChannel.STABLE) {
        stableBorderColor
    } else {
        labelColor.copy(alpha = 0.35f)
    }
    return VersionChannelBadgeColors(
        labelColor = labelColor,
        borderColor = borderColor,
    )
}

internal fun shouldResetAboutStatusOnDispose(isChangingConfigurations: Boolean): Boolean =
    !isChangingConfigurations

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}

@Composable
private fun VersionChannelBadge(
    displayVersion: String,
    channel: AppUpdateChannel,
) {
    val surfaceColor = MaterialTheme.colorScheme.surfaceContainerHighest
    val colors = resolveVersionChannelBadgeColors(
        channel = channel,
        surfaceColor = surfaceColor,
        semanticColors = LocalSonaSemanticColors.current,
        stableBorderColor = MaterialTheme.colorScheme.outlineVariant,
    )
    Surface(
        shape = RoundedCornerShape(50),
        color = surfaceColor,
        border = BorderStroke(1.dp, colors.borderColor),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Text(
                text = "v$displayVersion",
                style = MaterialTheme.typography.labelMedium.copy(fontFamily = FontFamily.Monospace),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            Text(
                text = "/",
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f),
                maxLines = 1,
                softWrap = false,
            )
            Text(
                text = stringResource(channel.labelRes),
                style = MaterialTheme.typography.labelMedium,
                fontWeight = FontWeight.SemiBold,
                color = colors.labelColor,
                maxLines = 1,
                softWrap = false,
            )
        }
    }
}

internal val AppUpdateChannel.labelRes: Int
    get() = when (this) {
        AppUpdateChannel.STABLE -> R.string.about_channel_stable
        AppUpdateChannel.NIGHTLY -> R.string.about_channel_nightly
        AppUpdateChannel.CI -> R.string.about_channel_ci
        AppUpdateChannel.DEV -> R.string.about_channel_dev
    }
