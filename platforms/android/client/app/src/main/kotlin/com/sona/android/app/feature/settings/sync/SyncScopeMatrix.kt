package com.sona.android.app.feature.settings.sync

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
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
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SingleLineSwitchRow
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.component.SonaSettingsBadge
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.liquid.LiquidChip
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncScopeConfig
import com.composables.icons.lucide.Info
import com.composables.icons.lucide.KeyRound
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.SlidersHorizontal

@OptIn(ExperimentalLayoutApi::class)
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
    val isPrivacyTemplate = value.normalizedForPresetMatch() == privacyFirstTemplate.normalizedForPresetMatch()
    var detailsSheetOpen by rememberSaveable { mutableStateOf(defaultDetailsOpen) }

    val moduleCount = listOf(
        value.projectsAndHistory,
        value.vocabularies,
        value.templatesAndPrompts,
        value.speakerProfiles,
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

    Column(modifier = Modifier.fillMaxWidth()) {
        if (showTemplates) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = SonaCardDefaults.RowHorizontalPadding, vertical = 14.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    LiquidChip(
                        label = stringResource(R.string.sync_preset_content),
                        selected = matchedPreset == SyncPreset.CONTENT,
                        onClick = { onChange(SyncScopeConfig.fromPreset(SyncPreset.CONTENT)) },
                        enabled = enabled,
                    )
                    LiquidChip(
                        label = stringResource(R.string.sync_preset_standard),
                        selected = matchedPreset == SyncPreset.STANDARD && !isPrivacyTemplate,
                        onClick = { onChange(SyncScopeConfig.fromPreset(SyncPreset.STANDARD)) },
                        enabled = enabled,
                    )
                    LiquidChip(
                        label = stringResource(R.string.sync_preset_full),
                        selected = matchedPreset == SyncPreset.FULL,
                        onClick = { onChange(SyncScopeConfig.fromPreset(SyncPreset.FULL)) },
                        enabled = enabled,
                    )
                    LiquidChip(
                        label = stringResource(R.string.sync_preset_privacy),
                        selected = isPrivacyTemplate,
                        onClick = { onChange(privacyFirstTemplate) },
                        enabled = enabled,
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
        }

        if (collapsibleDetails) {
            if (showTemplates) {
                TwoLineItemDivider(startIndent = SonaCardDefaults.DividerIndent)
            }
            SingleLineSettingRow(
                headline = stringResource(R.string.sync_customize_scope_summary, moduleCount, credCount),
                leadingContent = {
                    SonaSettingsBadge(icon = Lucide.SlidersHorizontal)
                },
                onClick = { detailsSheetOpen = true },
                enabled = enabled,
            )
        } else {
            SyncScopeDetailsContent(
                value = value,
                onChange = onChange,
                enabled = enabled,
            )
        }

        if (hasPendingChanges && onApply != null) {
            TwoLineItemDivider(startIndent = SonaCardDefaults.DividerIndent)
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = SonaCardDefaults.RowHorizontalPadding, vertical = 12.dp),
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

    if (collapsibleDetails && detailsSheetOpen) {
        SonaSnapSheet(
            onDismissRequest = { detailsSheetOpen = false },
            title = stringResource(R.string.sync_customize_modules_secrets),
            footer = { dismissWithAnimation ->
                val showApplyActions = hasPendingChanges && onApply != null
                AnimatedContent(
                    targetState = showApplyActions,
                    transitionSpec = {
                        fadeIn(SonaLiquidMotion.smoothFadeSpec()) togetherWith
                            fadeOut(SonaLiquidMotion.smoothFadeSpec())
                    },
                    label = "syncScopeSheetFooter",
                ) { pending ->
                    if (pending && onApply != null) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            if (onCancel != null) {
                                OutlinedButton(
                                    onClick = {
                                        onCancel()
                                        dismissWithAnimation()
                                    },
                                    enabled = enabled,
                                    shape = RoundedCornerShape(16.dp),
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
                                onClick = {
                                    onApply()
                                    dismissWithAnimation()
                                },
                                enabled = enabled,
                                shape = RoundedCornerShape(16.dp),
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
                    } else {
                        Button(
                            onClick = dismissWithAnimation,
                            shape = RoundedCornerShape(16.dp),
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text(
                                text = stringResource(R.string.action_done),
                                maxLines = 1,
                                softWrap = false,
                                overflow = TextOverflow.Ellipsis,
                            )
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
            ) {
                SyncScopeDetailsContent(
                    value = value,
                    onChange = onChange,
                    enabled = enabled,
                )
            }
        }
    }
}

@Composable
private fun SyncScopeDetailsContent(
    value: SyncScopeConfig,
    onChange: (SyncScopeConfig) -> Unit,
    enabled: Boolean,
) {
    Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Surface(
            shape = RoundedCornerShape(14.dp),
            color = MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.4f),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(
                    imageVector = Lucide.Info,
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

        // Data Module Switches (7 active modules)
        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
            SingleLineSwitchRow(
                headline = stringResource(R.string.sync_scope_module_projects_history),
                supportingText = stringResource(R.string.sync_scope_module_projects_history_desc),
                checked = value.projectsAndHistory,
                enabled = enabled,
                onCheckedChange = { onChange(value.copy(projectsAndHistory = it)) },
            )
            TwoLineItemDivider()
            SingleLineSwitchRow(
                headline = stringResource(R.string.sync_scope_module_vocabularies),
                supportingText = stringResource(R.string.sync_scope_module_vocabularies_desc),
                checked = value.vocabularies,
                enabled = enabled,
                onCheckedChange = { onChange(value.copy(vocabularies = it)) },
            )
            TwoLineItemDivider()
            SingleLineSwitchRow(
                headline = stringResource(R.string.sync_scope_module_templates),
                supportingText = stringResource(R.string.sync_scope_module_templates_desc),
                checked = value.templatesAndPrompts,
                enabled = enabled,
                onCheckedChange = { onChange(value.copy(templatesAndPrompts = it)) },
            )
            TwoLineItemDivider()
            SingleLineSwitchRow(
                headline = stringResource(R.string.sync_scope_module_speakers),
                supportingText = stringResource(R.string.sync_scope_module_speakers_desc),
                checked = value.speakerProfiles,
                enabled = enabled,
                onCheckedChange = { onChange(value.copy(speakerProfiles = it)) },
            )
            TwoLineItemDivider()
            SingleLineSwitchRow(
                headline = stringResource(R.string.sync_scope_module_ai_asr),
                supportingText = stringResource(R.string.sync_scope_module_ai_asr_desc),
                checked = value.aiAndAsrConfigs,
                enabled = enabled,
                onCheckedChange = { onChange(value.copy(aiAndAsrConfigs = it)) },
            )
            TwoLineItemDivider()
            SingleLineSwitchRow(
                headline = stringResource(R.string.sync_scope_module_automation),
                supportingText = stringResource(R.string.sync_scope_module_automation_desc),
                checked = value.automationRules,
                enabled = enabled,
                onCheckedChange = { onChange(value.copy(automationRules = it)) },
            )
            TwoLineItemDivider()
            SingleLineSwitchRow(
                headline = stringResource(R.string.sync_scope_module_media_servers),
                supportingText = stringResource(R.string.sync_scope_module_media_servers_desc),
                checked = value.mediaServers,
                enabled = enabled,
                onCheckedChange = { onChange(value.copy(mediaServers = it)) },
            )
        }

        // HKDF-Isolated Encrypted Credentials Group
        Column(modifier = Modifier.fillMaxWidth()) {
            SettingsCategoryHeader(
                title = stringResource(R.string.sync_credentials_section_title),
                caption = stringResource(R.string.sync_credentials_section_hint),
                trailing = {
                    Icon(
                        imageVector = Lucide.KeyRound,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.size(18.dp),
                    )
                },
            )
            InsetGroupedCard(
                modifier = Modifier.fillMaxWidth(),
                border = BorderStroke(0.75.dp, MaterialTheme.colorScheme.primary.copy(alpha = 0.24f)),
            ) {
                SingleLineSwitchRow(
                    headline = stringResource(R.string.sync_cred_llm_providers),
                    supportingText = stringResource(R.string.sync_cred_llm_providers_desc),
                    checked = value.credentials.llmProviders,
                    enabled = enabled,
                    onCheckedChange = {
                        onChange(value.copy(credentials = value.credentials.copy(llmProviders = it)))
                    },
                )
                TwoLineItemDivider()
                SingleLineSwitchRow(
                    headline = stringResource(R.string.sync_cred_asr_providers),
                    supportingText = stringResource(R.string.sync_cred_asr_providers_desc),
                    checked = value.credentials.asrProviders,
                    enabled = enabled,
                    onCheckedChange = {
                        onChange(value.copy(credentials = value.credentials.copy(asrProviders = it)))
                    },
                )
                TwoLineItemDivider()
                SingleLineSwitchRow(
                    headline = stringResource(R.string.sync_cred_media_servers),
                    supportingText = stringResource(R.string.sync_cred_media_servers_desc),
                    checked = value.credentials.mediaServers,
                    enabled = enabled,
                    onCheckedChange = {
                        onChange(value.copy(credentials = value.credentials.copy(mediaServers = it)))
                    },
                )
                TwoLineItemDivider()
                SingleLineSwitchRow(
                    headline = stringResource(R.string.sync_cred_http_api_server),
                    supportingText = stringResource(R.string.sync_cred_http_api_server_desc),
                    checked = value.credentials.httpApiServer,
                    enabled = enabled,
                    onCheckedChange = {
                        onChange(value.copy(credentials = value.credentials.copy(httpApiServer = it)))
                    },
                )
            }
        }
    }
}
