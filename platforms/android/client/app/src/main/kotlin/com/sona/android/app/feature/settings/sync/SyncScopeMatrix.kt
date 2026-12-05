package com.sona.android.app.feature.settings.sync

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncScopeConfig

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun SyncScopeMatrix(
    value: SyncScopeConfig,
    onChange: (SyncScopeConfig) -> Unit,
    enabled: Boolean = true,
    hasPendingChanges: Boolean = false,
    onApply: (() -> Unit)? = null,
    onCancel: (() -> Unit)? = null,
) {
    val privacyFirstTemplate = SyncScopeConfig.privacyFirst()
    val matchedPreset = value.matchedPreset()
    val isPrivacyTemplate = value == privacyFirstTemplate

    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        // Quick template chips
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            FilterChip(
                selected = matchedPreset == SyncPreset.CONTENT,
                onClick = { onChange(SyncScopeConfig.fromPreset(SyncPreset.CONTENT)) },
                enabled = enabled,
                label = { Text(stringResource(R.string.sync_preset_content)) },
            )
            FilterChip(
                selected = matchedPreset == SyncPreset.STANDARD && !isPrivacyTemplate,
                onClick = { onChange(SyncScopeConfig.fromPreset(SyncPreset.STANDARD)) },
                enabled = enabled,
                label = { Text(stringResource(R.string.sync_preset_standard)) },
            )
            FilterChip(
                selected = matchedPreset == SyncPreset.FULL,
                onClick = { onChange(SyncScopeConfig.fromPreset(SyncPreset.FULL)) },
                enabled = enabled,
                label = { Text(stringResource(R.string.sync_preset_full)) },
            )
            FilterChip(
                selected = isPrivacyTemplate,
                onClick = { onChange(privacyFirstTemplate) },
                enabled = enabled,
                label = { Text(stringResource(R.string.sync_preset_privacy)) },
            )
        }

        Surface(
            shape = RoundedCornerShape(12.dp),
            color = MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.4f),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.Info,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSecondaryContainer,
                    modifier = Modifier.size(16.dp),
                )
                Text(
                    text = stringResource(R.string.sync_non_destructive_scope_note),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSecondaryContainer,
                )
            }
        }

        // Data Module Switches (8 modules)
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            SyncScopeSwitchRow(
                title = stringResource(R.string.sync_scope_module_projects_history),
                description = stringResource(R.string.sync_scope_module_projects_history_desc),
                checked = value.projectsAndHistory,
                enabled = enabled,
                onCheckedChange = { onChange(value.copy(projectsAndHistory = it)) },
            )
            SyncScopeSwitchRow(
                title = stringResource(R.string.sync_scope_module_vocabularies),
                description = stringResource(R.string.sync_scope_module_vocabularies_desc),
                checked = value.vocabularies,
                enabled = enabled,
                onCheckedChange = { onChange(value.copy(vocabularies = it)) },
            )
            SyncScopeSwitchRow(
                title = stringResource(R.string.sync_scope_module_templates),
                description = stringResource(R.string.sync_scope_module_templates_desc),
                checked = value.templatesAndPrompts,
                enabled = enabled,
                onCheckedChange = { onChange(value.copy(templatesAndPrompts = it)) },
            )
            SyncScopeSwitchRow(
                title = stringResource(R.string.sync_scope_module_speakers),
                description = stringResource(R.string.sync_scope_module_speakers_desc),
                checked = value.speakerProfiles,
                enabled = enabled,
                onCheckedChange = { onChange(value.copy(speakerProfiles = it)) },
            )
            SyncScopeSwitchRow(
                title = stringResource(R.string.sync_scope_module_general),
                description = stringResource(R.string.sync_scope_module_general_desc),
                checked = value.generalSettings,
                enabled = enabled,
                onCheckedChange = { onChange(value.copy(generalSettings = it)) },
            )
            SyncScopeSwitchRow(
                title = stringResource(R.string.sync_scope_module_ai_asr),
                description = stringResource(R.string.sync_scope_module_ai_asr_desc),
                checked = value.aiAndAsrConfigs,
                enabled = enabled,
                onCheckedChange = { onChange(value.copy(aiAndAsrConfigs = it)) },
            )
            SyncScopeSwitchRow(
                title = stringResource(R.string.sync_scope_module_automation),
                description = stringResource(R.string.sync_scope_module_automation_desc),
                checked = value.automationRules,
                enabled = enabled,
                onCheckedChange = { onChange(value.copy(automationRules = it)) },
            )
            SyncScopeSwitchRow(
                title = stringResource(R.string.sync_scope_module_media_servers),
                description = stringResource(R.string.sync_scope_module_media_servers_desc),
                checked = value.mediaServers,
                enabled = enabled,
                onCheckedChange = { onChange(value.copy(mediaServers = it)) },
            )
        }

        // HKDF-Isolated Encrypted Credentials Card
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(14.dp),
            color = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.22f),
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.primary.copy(alpha = 0.28f)),
        ) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Key,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.size(18.dp),
                    )
                    Text(
                        text = stringResource(R.string.sync_credentials_section_title),
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.primary,
                    )
                }
                Text(
                    text = stringResource(R.string.sync_credentials_section_hint),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                HorizontalDivider(color = MaterialTheme.colorScheme.primary.copy(alpha = 0.16f))
                SyncScopeSwitchRow(
                    title = stringResource(R.string.sync_cred_llm_providers),
                    description = stringResource(R.string.sync_cred_llm_providers_desc),
                    checked = value.credentials.llmProviders,
                    enabled = enabled,
                    onCheckedChange = {
                        onChange(value.copy(credentials = value.credentials.copy(llmProviders = it)))
                    },
                )
                SyncScopeSwitchRow(
                    title = stringResource(R.string.sync_cred_asr_providers),
                    description = stringResource(R.string.sync_cred_asr_providers_desc),
                    checked = value.credentials.asrProviders,
                    enabled = enabled,
                    onCheckedChange = {
                        onChange(value.copy(credentials = value.credentials.copy(asrProviders = it)))
                    },
                )
                SyncScopeSwitchRow(
                    title = stringResource(R.string.sync_cred_media_servers),
                    description = stringResource(R.string.sync_cred_media_servers_desc),
                    checked = value.credentials.mediaServers,
                    enabled = enabled,
                    onCheckedChange = {
                        onChange(value.copy(credentials = value.credentials.copy(mediaServers = it)))
                    },
                )
                SyncScopeSwitchRow(
                    title = stringResource(R.string.sync_cred_http_api_server),
                    description = stringResource(R.string.sync_cred_http_api_server_desc),
                    checked = value.credentials.httpApiServer,
                    enabled = enabled,
                    onCheckedChange = {
                        onChange(value.copy(credentials = value.credentials.copy(httpApiServer = it)))
                    },
                )
            }
        }

        if (hasPendingChanges && onApply != null) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                if (onCancel != null) {
                    OutlinedButton(
                        onClick = onCancel,
                        enabled = enabled,
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(stringResource(R.string.action_cancel))
                    }
                }
                Button(
                    onClick = onApply,
                    enabled = enabled,
                    modifier = Modifier.weight(1.3f),
                ) {
                    Text(stringResource(R.string.sync_apply_scope_change))
                }
            }
        }
    }
}

@Composable
private fun SyncScopeSwitchRow(
    title: String,
    description: String,
    checked: Boolean,
    enabled: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                text = title,
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.Medium,
            )
            Text(
                text = description,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Spacer(modifier = Modifier.size(2.dp))
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            enabled = enabled,
        )
    }
}
