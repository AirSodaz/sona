package com.sona.android.app.feature.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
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
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Info
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Sparkles
import com.sona.android.app.R
import com.sona.android.app.ui.component.SonaIcons
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.application.settings.AppBuildInfo
import com.sona.android.application.settings.AppUpdateChannel
import com.sona.android.application.settings.ReleaseNotesParser
import java.time.Instant
import java.time.LocalDate
import java.time.OffsetDateTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale

private enum class ReleaseNotesPendingAction {
    NONE,
    DOWNLOAD,
    INSTALL,
}

@Composable
internal fun ReleaseNotesSheet(
    sheetState: ReleaseNotesSheetState,
    build: AppBuildInfo,
    updateStatus: AboutUpdateStatus,
    onDismiss: () -> Unit,
    onDownloadUpdate: () -> Unit,
    onInstallUpdate: () -> Unit,
) {
    val uriHandler = LocalUriHandler.current
    val isWhatsNew = sheetState.source == ReleaseNotesSheetSource.WHATS_NEW
    val isNightly = build.channel == AppUpdateChannel.NIGHTLY
    val formattedDate = remember(sheetState.date) { formatReleaseDate(sheetState.date) }

    val compareInfo = remember(
        build.channel,
        sheetState.version,
        sheetState.body,
        sheetState.fromCommitSha,
        sheetState.fromBuildNumber,
        isWhatsNew,
        build.commitSha,
        build.buildNumber,
    ) {
        ReleaseNotesParser.resolveReleaseCompareInfo(
            channel = build.channel,
            targetVersion = sheetState.version,
            body = sheetState.body,
            baselineCommitSha = if (isWhatsNew) sheetState.fromCommitSha else build.commitSha,
            baselineBuildNumber = if (isWhatsNew) sheetState.fromBuildNumber else build.buildNumber,
        )
    }

    val title = if (isWhatsNew) {
        stringResource(R.string.about_update_whats_new_title, sheetState.version)
    } else {
        stringResource(R.string.about_update_release_notes_title, sheetState.version)
    }

    val metaParts = buildList {
        formattedDate?.let(::add)
        if (isNightly && !compareInfo.isSkipped && compareInfo.isCompareUrl) {
            add(stringResource(R.string.about_update_nightly_since_previous))
        }
    }

    val primaryAction = when {
        isWhatsNew -> ReleaseNotesPendingAction.NONE
        updateStatus is AboutUpdateStatus.ReadyToInstall -> ReleaseNotesPendingAction.INSTALL
        updateStatus is AboutUpdateStatus.UpdateAvailable && updateStatus.matchingAsset != null ->
            ReleaseNotesPendingAction.DOWNLOAD
        else -> ReleaseNotesPendingAction.NONE
    }

    val primaryLabel = when {
        isWhatsNew -> stringResource(R.string.about_update_whats_new_dismiss)
        primaryAction == ReleaseNotesPendingAction.INSTALL -> stringResource(R.string.about_install_now)
        primaryAction == ReleaseNotesPendingAction.DOWNLOAD -> stringResource(R.string.about_download_install)
        else -> stringResource(R.string.action_close)
    }

    val externalLabel = if (compareInfo.isCompareUrl) {
        stringResource(R.string.about_update_compare_on_github)
    } else {
        stringResource(R.string.about_update_view_release)
    }

    var pendingAction by remember { mutableStateOf(ReleaseNotesPendingAction.NONE) }

    SonaSnapSheet(
        onDismissRequest = {
            val action = pendingAction
            pendingAction = ReleaseNotesPendingAction.NONE
            onDismiss()
            when (action) {
                ReleaseNotesPendingAction.DOWNLOAD -> onDownloadUpdate()
                ReleaseNotesPendingAction.INSTALL -> onInstallUpdate()
                ReleaseNotesPendingAction.NONE -> Unit
            }
        },
        title = title,
        leadingBadge = if (isWhatsNew) {
            {
                Surface(
                    shape = RoundedCornerShape(10.dp),
                    color = MaterialTheme.colorScheme.primaryContainer,
                    modifier = Modifier.size(30.dp),
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Icon(
                            imageVector = Lucide.Sparkles,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onPrimaryContainer,
                            modifier = Modifier.size(16.dp),
                        )
                    }
                }
            }
        } else {
            null
        },
        footer = { dismissWithAnimation ->
            val buttonPadding = PaddingValues(horizontal = 12.dp, vertical = 10.dp)
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                OutlinedButton(
                    onClick = {
                        if (ReleaseNotesParser.isSafeHttpsUrl(compareInfo.url)) {
                            runCatching { uriHandler.openUri(compareInfo.url) }
                        }
                    },
                    shape = RoundedCornerShape(16.dp),
                    contentPadding = buttonPadding,
                    modifier = Modifier.weight(1f),
                ) {
                    Text(
                        text = externalLabel,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    Spacer(Modifier.width(6.dp))
                    Icon(
                        imageVector = SonaIcons.OpenInNew,
                        contentDescription = null,
                        modifier = Modifier.size(16.dp),
                    )
                }
                Button(
                    onClick = {
                        pendingAction = primaryAction
                        dismissWithAnimation()
                    },
                    shape = RoundedCornerShape(16.dp),
                    contentPadding = buttonPadding,
                    modifier = Modifier.weight(1f),
                ) {
                    Text(
                        text = primaryLabel,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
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
            if (metaParts.isNotEmpty()) {
                Text(
                    text = metaParts.joinToString(" · "),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            if (isNightly && compareInfo.isSkipped) {
                Surface(
                    shape = RoundedCornerShape(14.dp),
                    color = MaterialTheme.colorScheme.secondaryContainer,
                    contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(
                        modifier = Modifier.padding(12.dp),
                        verticalAlignment = Alignment.Top,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Icon(
                            imageVector = Lucide.Info,
                            contentDescription = null,
                            modifier = Modifier
                                .padding(top = 2.dp)
                                .size(16.dp),
                        )
                        Column(
                            modifier = Modifier.weight(1f),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Text(
                                text = stringResource(R.string.about_update_nightly_skipped_hint),
                                style = MaterialTheme.typography.bodySmall,
                            )
                            if (compareInfo.isCompareUrl) {
                                TextButton(
                                    onClick = {
                                        if (ReleaseNotesParser.isSafeHttpsUrl(compareInfo.url)) {
                                            runCatching { uriHandler.openUri(compareInfo.url) }
                                        }
                                    },
                                ) {
                                    Text(
                                        text = stringResource(R.string.about_update_nightly_compare_full),
                                        fontWeight = FontWeight.SemiBold,
                                    )
                                }
                            }
                        }
                    }
                }
            }

            key(sheetState.source, sheetState.version) {
                ReleaseNotesContent(
                    body = sheetState.body,
                    emptyText = stringResource(R.string.about_update_release_notes_empty),
                )
            }
        }
    }
}

internal fun formatReleaseDate(
    rawDate: String?,
    locale: Locale = Locale.getDefault(),
    zoneId: ZoneId = ZoneId.systemDefault(),
): String? {
    val trimmed = rawDate?.trim()?.takeIf { it.isNotEmpty() } ?: return null
    val localDate = runCatching {
        OffsetDateTime.parse(trimmed).toInstant().atZone(zoneId).toLocalDate()
    }.recoverCatching {
        Instant.parse(trimmed).atZone(zoneId).toLocalDate()
    }.recoverCatching {
        LocalDate.parse(trimmed)
    }.getOrNull() ?: return null

    return runCatching {
        DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM)
            .withLocale(locale)
            .format(localDate)
    }.getOrNull()
}

internal fun formatCheckTimestamp(
    timestampMillis: Long,
    locale: Locale = Locale.getDefault(),
    zoneId: ZoneId = ZoneId.systemDefault(),
): String? {
    if (timestampMillis <= 0L) return null
    return runCatching {
        val zoned = Instant.ofEpochMilli(timestampMillis).atZone(zoneId)
        DateTimeFormatter.ofLocalizedDateTime(FormatStyle.MEDIUM, FormatStyle.SHORT)
            .withLocale(locale)
            .format(zoned)
    }.getOrNull()
}
