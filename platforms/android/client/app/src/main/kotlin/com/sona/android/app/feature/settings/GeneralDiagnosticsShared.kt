package com.sona.android.app.feature.settings

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.application.settings.AppLogLevel
import com.sona.android.application.settings.DownloadMirror
import java.util.Locale

@Composable
internal fun GeneralNoticeBanner(
    notice: GeneralDiagnosticsNotice,
    lastFreedBytes: Long,
    onDismiss: () -> Unit,
) {
    val isError = notice == GeneralDiagnosticsNotice.OPERATION_FAILED
    Surface(
        shape = RoundedCornerShape(16.dp),
        color = if (isError) {
            MaterialTheme.colorScheme.errorContainer
        } else {
            MaterialTheme.colorScheme.secondaryContainer
        },
        contentColor = if (isError) {
            MaterialTheme.colorScheme.onErrorContainer
        } else {
            MaterialTheme.colorScheme.onSecondaryContainer
        },
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = when (notice) {
                    GeneralDiagnosticsNotice.CACHE_CLEARED -> stringResource(
                        R.string.general_cache_cleared_notice,
                        formatByteSize(lastFreedBytes),
                    )
                    GeneralDiagnosticsNotice.LOGS_EXPORTED ->
                        stringResource(R.string.general_logs_exported_notice)
                    GeneralDiagnosticsNotice.LOGS_CLEARED ->
                        stringResource(R.string.general_logs_cleared_notice)
                    GeneralDiagnosticsNotice.OPERATION_FAILED ->
                        stringResource(R.string.general_operation_failed)
                },
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.weight(1f),
            )
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_dismiss))
            }
        }
    }
}

@Composable
internal fun DiagnosticKeyValueRow(
    label: String,
    value: String,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(end = 12.dp),
        )
        Text(
            text = value,
            style = MaterialTheme.typography.bodyMedium,
            fontWeight = FontWeight.Medium,
            color = MaterialTheme.colorScheme.onSurface,
        )
    }
}

internal fun formatByteSize(bytes: Long): String {
    if (bytes < 1024L) return "$bytes B"
    val kb = bytes / 1024.0
    if (kb < 1024.0) return String.format(Locale.US, "%.1f KB", kb)
    val mb = kb / 1024.0
    if (mb < 1024.0) return String.format(Locale.US, "%.1f MB", mb)
    val gb = mb / 1024.0
    return String.format(Locale.US, "%.2f GB", gb)
}

@StringRes
internal fun com.sona.android.application.settings.GitHubMirrorStrategy.labelRes(): Int = when (this) {
    com.sona.android.application.settings.GitHubMirrorStrategy.AUTO -> R.string.mirror_auto
    com.sona.android.application.settings.GitHubMirrorStrategy.DIRECT -> R.string.mirror_direct
    com.sona.android.application.settings.GitHubMirrorStrategy.GH_PROXY -> R.string.mirror_ghproxy
    com.sona.android.application.settings.GitHubMirrorStrategy.GH_NET -> R.string.mirror_ghnet
    com.sona.android.application.settings.GitHubMirrorStrategy.CUSTOM -> R.string.network_mirror_custom
}

@StringRes
internal fun com.sona.android.application.settings.GitHubMirrorStrategy.descriptionRes(): Int = when (this) {
    com.sona.android.application.settings.GitHubMirrorStrategy.AUTO -> R.string.mirror_auto_desc
    com.sona.android.application.settings.GitHubMirrorStrategy.DIRECT -> R.string.mirror_direct_desc
    com.sona.android.application.settings.GitHubMirrorStrategy.GH_PROXY -> R.string.mirror_ghproxy_desc
    com.sona.android.application.settings.GitHubMirrorStrategy.GH_NET -> R.string.mirror_ghnet_desc
    com.sona.android.application.settings.GitHubMirrorStrategy.CUSTOM -> R.string.network_github_mirror_custom_desc
}

@StringRes
internal fun com.sona.android.application.settings.HuggingFaceMirrorStrategy.labelRes(): Int = when (this) {
    com.sona.android.application.settings.HuggingFaceMirrorStrategy.AUTO -> R.string.mirror_auto
    com.sona.android.application.settings.HuggingFaceMirrorStrategy.DIRECT -> R.string.mirror_direct
    com.sona.android.application.settings.HuggingFaceMirrorStrategy.HF_MIRROR -> R.string.mirror_hfmirror
    com.sona.android.application.settings.HuggingFaceMirrorStrategy.CUSTOM -> R.string.network_mirror_custom
}

@StringRes
internal fun com.sona.android.application.settings.HuggingFaceMirrorStrategy.descriptionRes(): Int = when (this) {
    com.sona.android.application.settings.HuggingFaceMirrorStrategy.AUTO -> R.string.network_hf_mirror_auto_desc
    com.sona.android.application.settings.HuggingFaceMirrorStrategy.DIRECT -> R.string.mirror_direct_desc
    com.sona.android.application.settings.HuggingFaceMirrorStrategy.HF_MIRROR -> R.string.mirror_hfmirror_desc
    com.sona.android.application.settings.HuggingFaceMirrorStrategy.CUSTOM -> R.string.network_hf_mirror_custom_desc
}

@StringRes
internal fun com.sona.android.application.settings.NetworkProxyMode.labelRes(): Int = when (this) {
    com.sona.android.application.settings.NetworkProxyMode.SYSTEM -> R.string.network_proxy_mode_system
    com.sona.android.application.settings.NetworkProxyMode.DIRECT -> R.string.network_proxy_mode_direct
    com.sona.android.application.settings.NetworkProxyMode.CUSTOM -> R.string.network_proxy_mode_custom
}

@StringRes
internal fun com.sona.android.application.settings.NetworkProxyMode.descriptionRes(): Int = when (this) {
    com.sona.android.application.settings.NetworkProxyMode.SYSTEM -> R.string.network_proxy_mode_system_desc
    com.sona.android.application.settings.NetworkProxyMode.DIRECT -> R.string.network_proxy_mode_direct_desc
    com.sona.android.application.settings.NetworkProxyMode.CUSTOM -> R.string.network_proxy_mode_custom_desc
}

@StringRes
internal fun com.sona.android.application.settings.MeteredDownloadPolicy.labelRes(): Int = when (this) {
    com.sona.android.application.settings.MeteredDownloadPolicy.ASK -> R.string.network_metered_policy_ask
    com.sona.android.application.settings.MeteredDownloadPolicy.ALLOW -> R.string.network_metered_policy_allow
    com.sona.android.application.settings.MeteredDownloadPolicy.BLOCK -> R.string.network_metered_policy_block
}

@StringRes
internal fun com.sona.android.application.settings.MeteredDownloadPolicy.descriptionRes(): Int = when (this) {
    com.sona.android.application.settings.MeteredDownloadPolicy.ASK -> R.string.network_metered_policy_ask_desc
    com.sona.android.application.settings.MeteredDownloadPolicy.ALLOW -> R.string.network_metered_policy_allow_desc
    com.sona.android.application.settings.MeteredDownloadPolicy.BLOCK -> R.string.network_metered_policy_block_desc
}

@StringRes
internal fun AppLogLevel.labelRes(): Int = when (this) {
    AppLogLevel.TRACE -> R.string.log_level_trace
    AppLogLevel.DEBUG -> R.string.log_level_debug
    AppLogLevel.INFO -> R.string.log_level_info
    AppLogLevel.WARN -> R.string.log_level_warn
    AppLogLevel.ERROR -> R.string.log_level_error
}
