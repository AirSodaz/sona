package com.sona.android.app.feature.settings.sync

import android.content.ClipData
import android.content.ClipboardManager
import android.os.PersistableBundle
import android.text.format.DateUtils
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.application.sync.SyncLifecycleState
import com.sona.android.application.sync.SyncPairingInfo
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.WellKnownS3ProviderId
import com.sona.android.application.sync.WellKnownSyncProviderId
import java.net.URI
import java.text.DateFormat
import java.util.Date

@Composable
internal fun SecretField(
    value: String,
    onChange: (String) -> Unit,
    @StringRes labelRes: Int,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    monospace: Boolean = false,
    imeAction: ImeAction = ImeAction.Next,
    keyboardActions: KeyboardActions = KeyboardActions.Default,
) {
    var passwordVisible by remember { mutableStateOf(false) }

    OutlinedTextField(
        value = value,
        onValueChange = onChange,
        enabled = enabled,
        label = { Text(stringResource(labelRes)) },
        singleLine = true,
        textStyle = if (monospace) {
            MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace)
        } else {
            MaterialTheme.typography.bodyMedium
        },
        keyboardOptions = KeyboardOptions(
            keyboardType = KeyboardType.Password,
            autoCorrectEnabled = false,
            imeAction = imeAction,
        ),
        keyboardActions = keyboardActions,
        visualTransformation = if (passwordVisible) VisualTransformation.None else PasswordVisualTransformation(),
        trailingIcon = {
            val image = if (passwordVisible) Icons.Rounded.VisibilityOff else Icons.Rounded.Visibility
            IconButton(onClick = { passwordVisible = !passwordVisible }, enabled = enabled) {
                Icon(
                    imageVector = image,
                    contentDescription = stringResource(
                        if (passwordVisible) R.string.action_hide_password else R.string.action_show_password,
                    ),
                )
            }
        },
        modifier = modifier.fillMaxWidth(),
    )
}

@Composable
internal fun SyncMetricTile(
    icon: ImageVector,
    label: String,
    value: String,
    modifier: Modifier = Modifier,
    valueColor: Color = MaterialTheme.colorScheme.onSurface,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainerHigh,
) {
    Surface(
        shape = RoundedCornerShape(14.dp),
        color = containerColor,
        modifier = modifier,
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(5.dp),
            ) {
                Icon(
                    imageVector = icon,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(14.dp),
                )
                Text(
                    text = label,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Text(
                text = value,
                style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold,
                color = valueColor,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
internal fun formatFriendlySyncTime(
    epochMillis: Long?,
    @StringRes fallbackRes: Int,
): String {
    if (epochMillis == null) return stringResource(fallbackRes)
    val now = System.currentTimeMillis()
    val diff = now - epochMillis
    return when {
        diff < 0 -> DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(epochMillis))
        diff < 60_000L -> stringResource(R.string.sync_just_now)
        diff < 3_600_000L -> stringResource(R.string.sync_minutes_ago, (diff / 60_000L).toInt())
        diff < 86_400_000L -> stringResource(R.string.sync_hours_ago, (diff / 3_600_000L).toInt())
        else -> DateUtils.formatSameDayTime(
            epochMillis,
            now,
            DateFormat.SHORT,
            DateFormat.SHORT,
        ).toString()
    }
}

internal fun formatPartiallyMaskedKey(key: String): String {
    val trimmed = key.trim()
    if (trimmed.isEmpty()) return ""
    if (trimmed.length <= 10) {
        return "${trimmed.take(2)}••••${trimmed.takeLast(2)}"
    }
    return "${trimmed.take(6)}••••••••••••${trimmed.takeLast(4)}"
}

internal fun isPresetShrink(from: SyncPreset, to: SyncPreset): Boolean {
    fun rank(p: SyncPreset) = when (p) {
        SyncPreset.CONTENT -> 0
        SyncPreset.STANDARD -> 1
        SyncPreset.FULL -> 2
    }
    return rank(to) < rank(from)
}

internal fun providerDisplayLabel(providerId: String?): String = when (providerId?.lowercase()) {
    "s3" -> "S3"
    "webdav" -> "WebDAV"
    else -> "Encrypted"
}

internal fun pairingLocationSummary(info: SyncPairingInfo?): String? {
    if (info == null) return null
    if (info.providerId == "s3" || info.endpoint != null) {
        val host = extractHost(info.endpoint)
        val bucket = info.bucket?.takeIf { it.isNotBlank() }
        return listOfNotNull(bucket, host).joinToString(" @ ").takeIf { it.isNotBlank() }
    }
    return extractHost(info.serverUrl)
}

private fun extractHost(url: String?): String? {
    val trimmed = url?.trim()?.takeIf { it.isNotEmpty() } ?: return null
    return runCatching { URI(trimmed).host?.takeIf { it.isNotBlank() } }.getOrNull() ?: trimmed
}

internal fun copyToClipboard(
    clipboard: ClipboardManager?,
    label: String,
    text: String,
    sensitive: Boolean,
) {
    val clip = ClipData.newPlainText(label, text).apply {
        if (sensitive) {
            description.extras = PersistableBundle().apply {
                putBoolean("android.content.extra.IS_SENSITIVE", true)
            }
        }
    }
    clipboard?.setPrimaryClip(clip)
}

@StringRes
internal fun SyncPreset.labelRes(): Int = when (this) {
    SyncPreset.CONTENT -> R.string.sync_preset_content
    SyncPreset.STANDARD -> R.string.sync_preset_standard
    SyncPreset.FULL -> R.string.sync_preset_full
}

@StringRes
internal fun SyncPreset.descriptionRes(): Int = when (this) {
    SyncPreset.CONTENT -> R.string.sync_scope_content_desc
    SyncPreset.STANDARD -> R.string.sync_scope_standard_desc
    SyncPreset.FULL -> R.string.sync_scope_full_desc
}

@StringRes
internal fun SyncLifecycleState.labelRes(): Int = when (this) {
    SyncLifecycleState.DISABLED -> R.string.sync_state_disabled
    SyncLifecycleState.LOCKED -> R.string.sync_state_locked
    SyncLifecycleState.IDLE -> R.string.sync_state_idle
    SyncLifecycleState.SYNCING -> R.string.sync_state_syncing
    SyncLifecycleState.PAUSED -> R.string.sync_state_paused
    SyncLifecycleState.ERROR -> R.string.sync_state_error
}

@StringRes
internal fun WellKnownSyncProviderId.labelRes(): Int = when (this) {
    WellKnownSyncProviderId.NUTSTORE -> R.string.sync_webdav_preset_nutstore
    WellKnownSyncProviderId.NEXTCLOUD -> R.string.sync_webdav_preset_nextcloud
    WellKnownSyncProviderId.INFINICLOUD -> R.string.sync_webdav_preset_infinicloud
    WellKnownSyncProviderId.SYNOLOGY -> R.string.sync_webdav_preset_synology
    WellKnownSyncProviderId.ALIST -> R.string.sync_webdav_preset_alist
    WellKnownSyncProviderId.CUSTOM -> R.string.sync_webdav_preset_custom
}

@StringRes
internal fun WellKnownSyncProviderId.helpRes(): Int = when (this) {
    WellKnownSyncProviderId.NUTSTORE -> R.string.sync_webdav_help_nutstore
    WellKnownSyncProviderId.NEXTCLOUD -> R.string.sync_webdav_help_nextcloud
    WellKnownSyncProviderId.INFINICLOUD -> R.string.sync_webdav_help_infinicloud
    WellKnownSyncProviderId.SYNOLOGY -> R.string.sync_webdav_help_synology
    WellKnownSyncProviderId.ALIST -> R.string.sync_webdav_help_alist
    WellKnownSyncProviderId.CUSTOM -> R.string.sync_webdav_help_custom
}

@StringRes
internal fun WellKnownS3ProviderId.labelRes(): Int = when (this) {
    WellKnownS3ProviderId.CLOUDFLARE_R2 -> R.string.sync_s3_preset_r2
    WellKnownS3ProviderId.AWS_S3 -> R.string.sync_s3_preset_aws
    WellKnownS3ProviderId.ALIYUN_OSS -> R.string.sync_s3_preset_oss
    WellKnownS3ProviderId.TENCENT_COS -> R.string.sync_s3_preset_cos
    WellKnownS3ProviderId.MINIO -> R.string.sync_s3_preset_minio
    WellKnownS3ProviderId.S3_CUSTOM -> R.string.sync_s3_preset_custom
}

@StringRes
internal fun WellKnownS3ProviderId.helpRes(): Int = when (this) {
    WellKnownS3ProviderId.CLOUDFLARE_R2 -> R.string.sync_s3_help_r2
    WellKnownS3ProviderId.AWS_S3 -> R.string.sync_s3_help_aws
    WellKnownS3ProviderId.ALIYUN_OSS -> R.string.sync_s3_help_oss
    WellKnownS3ProviderId.TENCENT_COS -> R.string.sync_s3_help_cos
    WellKnownS3ProviderId.MINIO -> R.string.sync_s3_help_minio
    WellKnownS3ProviderId.S3_CUSTOM -> R.string.sync_s3_help_custom
}
