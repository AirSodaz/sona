package com.sona.android.app.feature.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SingleLineSwitchRow
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.component.SonaOptionSettingRow
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.component.rememberSonaListHorizontalPadding
import com.sona.android.app.ui.liquid.SonaFormSheet
import com.sona.android.app.ui.liquid.SonaOptionSheet
import com.sona.android.application.settings.DownloadUrlResolver
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MeteredDownloadPolicy

@Composable
internal fun NetworkSettingsPane(
    state: GeneralDiagnosticsUiState,
    onAutoCheckUpdatesChanged: (Boolean) -> Unit,
    onAutoDownloadUpdatesChanged: (Boolean) -> Unit,
    onGitHubMirrorChanged: (GitHubMirrorStrategy) -> Unit,
    onGitHubCustomMirrorUrlChanged: (String?) -> Unit,
    onHuggingFaceMirrorChanged: (HuggingFaceMirrorStrategy) -> Unit,
    onHuggingFaceCustomMirrorUrlChanged: (String?) -> Unit,
    onMeteredDownloadPolicyChanged: (MeteredDownloadPolicy) -> Unit,
    onRefreshNetworkStatus: () -> Unit,
    onClearIgnoredUpdate: () -> Unit,
    modifier: Modifier = Modifier,
    extraBottomPadding: Dp = 0.dp,
) {
    val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val horizontalInset = rememberSonaListHorizontalPadding()

    var githubMirrorDialogVisible by rememberSaveable { mutableStateOf(false) }
    var githubCustomUrlDialogVisible by rememberSaveable { mutableStateOf(false) }
    var huggingfaceMirrorDialogVisible by rememberSaveable { mutableStateOf(false) }
    var huggingfaceCustomUrlDialogVisible by rememberSaveable { mutableStateOf(false) }
    var meteredPolicyDialogVisible by rememberSaveable { mutableStateOf(false) }

    LaunchedEffect(Unit) {
        onRefreshNetworkStatus()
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
            InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                SonaOptionSettingRow(
                    headline = stringResource(R.string.network_github_mirror),
                    selectedValueText = stringResource(state.settings.githubMirror.labelRes()),
                    onClick = { githubMirrorDialogVisible = true },
                )
                if (state.settings.githubMirror == GitHubMirrorStrategy.CUSTOM) {
                    TwoLineItemDivider()
                    SingleLineSettingRow(
                        headline = stringResource(R.string.network_github_custom_url),
                        trailingValue = state.settings.githubCustomMirrorUrl.orEmpty()
                            .ifBlank { stringResource(R.string.network_value_not_set) },
                        onClick = { githubCustomUrlDialogVisible = true },
                    )
                }
                TwoLineItemDivider()
                SonaOptionSettingRow(
                    headline = stringResource(R.string.network_hf_mirror),
                    selectedValueText = stringResource(state.settings.huggingfaceMirror.labelRes()),
                    onClick = { huggingfaceMirrorDialogVisible = true },
                )
                if (state.settings.huggingfaceMirror == HuggingFaceMirrorStrategy.CUSTOM) {
                    TwoLineItemDivider()
                    SingleLineSettingRow(
                        headline = stringResource(R.string.network_hf_custom_url),
                        trailingValue = state.settings.huggingfaceCustomMirrorUrl.orEmpty()
                            .ifBlank { stringResource(R.string.network_value_not_set) },
                        onClick = { huggingfaceCustomUrlDialogVisible = true },
                    )
                }
            }

            InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                SingleLineSettingRow(
                    headline = stringResource(R.string.network_current_connection),
                    trailingContent = {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(
                                text = stringResource(
                                    if (state.isMeteredNetwork) R.string.network_status_metered
                                    else R.string.network_status_unmetered,
                                ),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            TextButton(onClick = onRefreshNetworkStatus) {
                                Text(stringResource(R.string.network_refresh))
                            }
                        }
                    },
                )
                TwoLineItemDivider()
                SonaOptionSettingRow(
                    headline = stringResource(R.string.network_metered_policy),
                    selectedValueText = stringResource(
                        state.settings.meteredDownloadPolicy.labelRes(),
                    ),
                    onClick = { meteredPolicyDialogVisible = true },
                )
                TwoLineItemDivider()
                SingleLineSwitchRow(
                    headline = stringResource(R.string.general_auto_check_updates),
                    checked = state.settings.autoCheckUpdates,
                    onCheckedChange = onAutoCheckUpdatesChanged,
                )
                TwoLineItemDivider()
                SingleLineSwitchRow(
                    headline = stringResource(R.string.general_auto_download_updates),
                    checked = state.settings.autoCheckUpdates && state.settings.autoDownloadUpdates,
                    enabled = state.settings.autoCheckUpdates,
                    onCheckedChange = onAutoDownloadUpdatesChanged,
                )
                state.settings.ignoredUpdateVersionCode?.let { ignoredCode ->
                    TwoLineItemDivider()
                    SingleLineSettingRow(
                        headline = stringResource(R.string.general_ignored_version_title),
                        trailingValue = "#$ignoredCode",
                        trailingContent = {
                            TextButton(onClick = onClearIgnoredUpdate) {
                                Text(stringResource(R.string.general_ignored_version_reset))
                            }
                        },
                    )
                }
            }
        }
    }

    if (githubMirrorDialogVisible) {
        SonaOptionSheet(
            title = stringResource(R.string.network_github_mirror),
            options = GitHubMirrorStrategy.entries.map { strategy ->
                SonaOptionItem(
                    value = strategy,
                    label = stringResource(strategy.labelRes()),
                    supportingText = stringResource(strategy.descriptionRes()),
                )
            },
            selectedValue = state.settings.githubMirror,
            onSelect = { strategy ->
                if (strategy == GitHubMirrorStrategy.CUSTOM &&
                    state.settings.githubCustomMirrorUrl.isNullOrBlank()
                ) {
                    githubMirrorDialogVisible = false
                    githubCustomUrlDialogVisible = true
                } else {
                    onGitHubMirrorChanged(strategy)
                }
            },
            onDismiss = { githubMirrorDialogVisible = false },
        )
    }

    if (githubCustomUrlDialogVisible) {
        var draft by rememberSaveable(state.settings.githubCustomMirrorUrl) {
            mutableStateOf(state.settings.githubCustomMirrorUrl.orEmpty())
        }
        val valid = DownloadUrlResolver.normalizeCustomGitHubMirrorPrefix(draft) != null
        SonaFormSheet(
            title = stringResource(R.string.network_github_custom_url),
            value = draft,
            onValueChange = { draft = it },
            label = "https://gh-proxy.org/",
            confirmText = stringResource(R.string.action_save),
            confirmEnabled = valid,
            onConfirm = {
                onGitHubCustomMirrorUrlChanged(draft.trim())
                onGitHubMirrorChanged(GitHubMirrorStrategy.CUSTOM)
                githubCustomUrlDialogVisible = false
            },
            onDismiss = { githubCustomUrlDialogVisible = false },
            extraContent = {
                Text(
                    text = stringResource(R.string.network_github_custom_url_hint),
                    style = MaterialTheme.typography.bodySmall,
                    color = if (draft.isNotBlank() && !valid) {
                        MaterialTheme.colorScheme.error
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    },
                )
            },
        )
    }

    if (huggingfaceMirrorDialogVisible) {
        SonaOptionSheet(
            title = stringResource(R.string.network_hf_mirror),
            options = HuggingFaceMirrorStrategy.entries.map { strategy ->
                SonaOptionItem(
                    value = strategy,
                    label = stringResource(strategy.labelRes()),
                    supportingText = stringResource(strategy.descriptionRes()),
                )
            },
            selectedValue = state.settings.huggingfaceMirror,
            onSelect = { strategy ->
                if (strategy == HuggingFaceMirrorStrategy.CUSTOM &&
                    state.settings.huggingfaceCustomMirrorUrl.isNullOrBlank()
                ) {
                    huggingfaceMirrorDialogVisible = false
                    huggingfaceCustomUrlDialogVisible = true
                } else {
                    onHuggingFaceMirrorChanged(strategy)
                }
            },
            onDismiss = { huggingfaceMirrorDialogVisible = false },
        )
    }

    if (huggingfaceCustomUrlDialogVisible) {
        var draft by rememberSaveable(state.settings.huggingfaceCustomMirrorUrl) {
            mutableStateOf(state.settings.huggingfaceCustomMirrorUrl.orEmpty())
        }
        val valid = DownloadUrlResolver.normalizeCustomHuggingFaceMirrorOrigin(draft) != null
        SonaFormSheet(
            title = stringResource(R.string.network_hf_custom_url),
            value = draft,
            onValueChange = { draft = it },
            label = "https://hf-mirror.com",
            confirmText = stringResource(R.string.action_save),
            confirmEnabled = valid,
            onConfirm = {
                onHuggingFaceCustomMirrorUrlChanged(draft.trim())
                onHuggingFaceMirrorChanged(HuggingFaceMirrorStrategy.CUSTOM)
                huggingfaceCustomUrlDialogVisible = false
            },
            onDismiss = { huggingfaceCustomUrlDialogVisible = false },
            extraContent = {
                Text(
                    text = stringResource(R.string.network_hf_custom_url_hint),
                    style = MaterialTheme.typography.bodySmall,
                    color = if (draft.isNotBlank() && !valid) {
                        MaterialTheme.colorScheme.error
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    },
                )
            },
        )
    }

    if (meteredPolicyDialogVisible) {
        SonaOptionSheet(
            title = stringResource(R.string.network_metered_policy),
            options = MeteredDownloadPolicy.entries.map { policy ->
                SonaOptionItem(
                    value = policy,
                    label = stringResource(policy.labelRes()),
                    supportingText = stringResource(policy.descriptionRes()),
                )
            },
            selectedValue = state.settings.meteredDownloadPolicy,
            onSelect = onMeteredDownloadPolicyChanged,
            onDismiss = { meteredPolicyDialogVisible = false },
        )
    }
}
