package com.sona.android.app.feature.settings.sync

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.component.SonaSwitch
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncScopeConfig

@OptIn(ExperimentalLayoutApi::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun SyncScopeMatrix(
    value: SyncScopeConfig,
    onChange: (SyncScopeConfig) -> Unit,
    enabled: Boolean = true,
    showTemplates: Boolean = true,
    collapsibleDetails: Boolean = false,
    defaultDetailsOpen: Boolean = false,
    hasPendingChanges: Boolean = false,
    onApply: (() -> Unit)? = null,
    onCancel: (() -> Unit)? = null,
) {
    val privacyFirstTemplate = SyncScopeConfig.privacyFirst()
    val matchedPreset = value.matchedPreset()
    val isPrivacyTemplate = value == privacyFirstTemplate
    var detailsOpen by rememberSaveable { mutableStateOf(defaultDetailsOpen) }

    val moduleCount = listOf(
        value.projectsAndHistory,
        value.vocabularies,
        value.templatesAndPrompts,
        value.speakerProfiles,
        value.generalSettings,
        value.aiAndAsrConfigs,
        value.automationRules,
        value.mediaServers,
    ).count { it }
    val credCount = listOf(
        value.credentials.llmProviders,
        value.credentials.asrProviders,
        value.credentials.mediaServers,
        value.credentials.httpApiServer,
    ).count { it }

    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        // Quick template chips
        if (showTemplates) {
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
            val templateDescRes = when {
                isPrivacyTemplate -> R.string.sync_preset_privacy_desc
                matchedPreset == SyncPreset.CONTENT -> R.string.sync_scope_content_desc
                matchedPreset == SyncPreset.STANDARD -> R.string.sync_scope_standard_desc
                matchedPreset == SyncPreset.FULL -> R.string.sync_scope_full_desc
                else -> null
            }
            if (templateDescRes != null) {
                Text(
                    text = stringResource(templateDescRes),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }

        if (collapsibleDetails) {
            TextButton(
                onClick = { detailsOpen = !detailsOpen },
                enabled = enabled,
                contentPadding = PaddingValues(horizontal = 4.dp, vertical = 4.dp),
            ) {
                Icon(Icons.Rounded.Tune, contentDescription = null, modifier = Modifier.size(16.dp))
                Spacer(modifier = Modifier.width(6.dp))
                Text(stringResource(R.string.sync_customize_scope_summary, moduleCount, credCount))
            }
        }

        val motionScheme = MaterialTheme.motionScheme
        AnimatedVisibility(
            visible = !collapsibleDetails || detailsOpen,
            enter = fadeIn(animationSpec = motionScheme.fastEffectsSpec()) +
                expandVertically(animationSpec = motionScheme.fastSpatialSpec()),
            exit = fadeOut(animationSpec = motionScheme.fastEffectsSpec()) +
                shrinkVertically(animationSpec = motionScheme.fastSpatialSpec()),
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {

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
            if (value.aiAndAsrConfigs) {
                Column(modifier = Modifier.padding(start = 16.dp)) {
                    SyncScopeSwitchRow(
                        title = stringResource(R.string.sync_scope_sync_active_engine_selections),
                        description = stringResource(R.string.sync_scope_sync_active_engine_selections_desc),
                        checked = value.syncActiveEngineSelections,
                        enabled = enabled,
                        onCheckedChange = { onChange(value.copy(syncActiveEngineSelections = it)) },
                    )
                }
            }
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
            } // end scope details Column
        } // end AnimatedVisibility scope details

        if (hasPendingChanges && onApply != null) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                if (onCancel != null) {
                    OutlinedButton(
                        onClick = onCancel,
                        enabled = enabled,
                        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(
                            text = stringResource(R.string.action_cancel),
                            maxLines = 1,
                            softWrap = false,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                Button(
                    onClick = onApply,
                    enabled = enabled,
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                    modifier = Modifier.weight(1.3f),
                ) {
                    Text(
                        text = stringResource(R.string.sync_apply_scope_change),
                        maxLines = 1,
                        softWrap = false,
                        overflow = TextOverflow.Ellipsis,
                    )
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
        SonaSwitch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            enabled = enabled,
        )
    }
}
