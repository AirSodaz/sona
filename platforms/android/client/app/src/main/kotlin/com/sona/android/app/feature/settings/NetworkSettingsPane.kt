package com.sona.android.app.feature.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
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
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SingleLineSwitchRow
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.component.SonaOptionSettingRow
import com.sona.android.app.ui.component.SonaSingleChoiceDialog
import com.sona.android.app.ui.component.SonaTextInputDialog
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.component.TwoLineItemRow
import com.sona.android.application.settings.DEFAULT_PROXY_BYPASS
import com.sona.android.application.settings.DownloadUrlResolver
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MeteredDownloadPolicy
import com.sona.android.application.settings.NetworkProxyConfig
import com.sona.android.application.settings.NetworkProxyMode

@Composable
internal fun NetworkSettingsPane(
    state: GeneralDiagnosticsUiState,
    onAutoCheckUpdatesChanged: (Boolean) -> Unit,
    onNetworkProxyChanged: (NetworkProxyConfig) -> Unit,
    onTestNetworkProxy: () -> Unit,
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
    val proxy = state.settings.networkProxy

    var proxyModeDialogVisible by rememberSaveable { mutableStateOf(false) }
    var proxyUrlDialogVisible by rememberSaveable { mutableStateOf(false) }
    var pendingCustomProxyActivation by rememberSaveable { mutableStateOf(false) }
    var proxyAuthDialogVisible by rememberSaveable { mutableStateOf(false) }
    var proxyBypassDialogVisible by rememberSaveable { mutableStateOf(false) }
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
                start = 24.dp,
                end = 24.dp,
                top = 20.dp,
                bottom = maxOf(navBarBottom + 16.dp, extraBottomPadding + 12.dp),
            ),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(
            modifier = Modifier
                .widthIn(max = 720.dp)
                .fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                SonaOptionSettingRow(
                    headline = stringResource(R.string.network_proxy_mode),
                    selectedValueText = stringResource(proxy.mode.labelRes()),
                    onClick = { proxyModeDialogVisible = true },
                )
                if (proxy.mode == NetworkProxyMode.CUSTOM) {
                    TwoLineItemDivider(startIndent = 18.dp)
                    SingleLineSettingRow(
                        headline = stringResource(R.string.network_proxy_address),
                        trailingValue = proxy.url.ifBlank {
                            stringResource(R.string.network_value_not_set)
                        },
                        onClick = { proxyUrlDialogVisible = true },
                    )
                    TwoLineItemDivider(startIndent = 18.dp)
                    SingleLineSettingRow(
                        headline = stringResource(R.string.network_proxy_auth),
                        trailingValue = if (proxy.username.isNullOrBlank()) {
                            stringResource(R.string.network_proxy_auth_none)
                        } else {
                            proxy.username
                        },
                        onClick = { proxyAuthDialogVisible = true },
                    )
                    TwoLineItemDivider(startIndent = 18.dp)
                    SingleLineSettingRow(
                        headline = stringResource(R.string.network_proxy_bypass),
                        trailingValue = proxy.bypass,
                        onClick = { proxyBypassDialogVisible = true },
                    )
                }
                TwoLineItemDivider(startIndent = 18.dp)
                TwoLineItemRow(
                    headline = stringResource(R.string.network_proxy_test_title),
                    supportingText = state.proxyTestResult?.let { result ->
                        if (result.ok) {
                            stringResource(
                                R.string.network_proxy_test_success,
                                result.testedUrl,
                                result.latencyMs,
                            )
                        } else {
                            stringResource(
                                R.string.network_proxy_test_failed,
                                result.error.orEmpty(),
                            )
                        }
                    },
                    showDefaultTrailingChevron = false,
                    trailingContent = {
                        OutlinedButton(
                            onClick = onTestNetworkProxy,
                            enabled = !state.proxyTesting &&
                                (proxy.mode != NetworkProxyMode.CUSTOM ||
                                    DownloadUrlResolver.isValidProxyUrl(proxy.url)),
                        ) {
                            if (state.proxyTesting) {
                                CircularProgressIndicator(
                                    modifier = Modifier.size(16.dp),
                                    strokeWidth = 2.dp,
                                )
                                Spacer(Modifier.width(8.dp))
                            }
                            Text(
                                stringResource(
                                    if (state.proxyTesting) R.string.network_proxy_testing
                                    else R.string.network_proxy_test_action,
                                ),
                            )
                        }
                    },
                )
            }

            InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                SonaOptionSettingRow(
                    headline = stringResource(R.string.network_github_mirror),
                    selectedValueText = stringResource(state.settings.githubMirror.labelRes()),
                    onClick = { githubMirrorDialogVisible = true },
                )
                if (state.settings.githubMirror == GitHubMirrorStrategy.CUSTOM) {
                    TwoLineItemDivider(startIndent = 18.dp)
                    SingleLineSettingRow(
                        headline = stringResource(R.string.network_github_custom_url),
                        trailingValue = state.settings.githubCustomMirrorUrl.orEmpty()
                            .ifBlank { stringResource(R.string.network_value_not_set) },
                        onClick = { githubCustomUrlDialogVisible = true },
                    )
                }
                TwoLineItemDivider(startIndent = 18.dp)
                SonaOptionSettingRow(
                    headline = stringResource(R.string.network_hf_mirror),
                    selectedValueText = stringResource(state.settings.huggingfaceMirror.labelRes()),
                    onClick = { huggingfaceMirrorDialogVisible = true },
                )
                if (state.settings.huggingfaceMirror == HuggingFaceMirrorStrategy.CUSTOM) {
                    TwoLineItemDivider(startIndent = 18.dp)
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
                TwoLineItemDivider(startIndent = 18.dp)
                SonaOptionSettingRow(
                    headline = stringResource(R.string.network_metered_policy),
                    selectedValueText = stringResource(
                        state.settings.meteredDownloadPolicy.labelRes(),
                    ),
                    onClick = { meteredPolicyDialogVisible = true },
                )
                TwoLineItemDivider(startIndent = 18.dp)
                SingleLineSwitchRow(
                    headline = stringResource(R.string.general_auto_check_updates),
                    checked = state.settings.autoCheckUpdates,
                    onCheckedChange = onAutoCheckUpdatesChanged,
                )
                state.settings.ignoredUpdateVersionCode?.let { ignoredCode ->
                    TwoLineItemDivider(startIndent = 18.dp)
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

    if (proxyModeDialogVisible) {
        SonaSingleChoiceDialog(
            title = stringResource(R.string.network_proxy_mode),
            options = NetworkProxyMode.entries.map { mode ->
                SonaOptionItem(
                    value = mode,
                    label = stringResource(mode.labelRes()),
                    supportingText = stringResource(mode.descriptionRes()),
                )
            },
            selectedValue = proxy.mode,
            onSelect = { mode ->
                if (mode == NetworkProxyMode.CUSTOM && !DownloadUrlResolver.isValidProxyUrl(proxy.url)) {
                    pendingCustomProxyActivation = true
                    proxyUrlDialogVisible = true
                } else {
                    pendingCustomProxyActivation = false
                    onNetworkProxyChanged(proxy.copy(mode = mode))
                }
            },
            onDismiss = { proxyModeDialogVisible = false },
        )
    }

    if (proxyUrlDialogVisible) {
        var draft by rememberSaveable(proxy.url) { mutableStateOf(proxy.url) }
        val valid = DownloadUrlResolver.isValidProxyUrl(draft)
        SonaTextInputDialog(
            title = stringResource(R.string.network_proxy_address),
            value = draft,
            onValueChange = { draft = it },
            label = "http://127.0.0.1:7890",
            confirmText = stringResource(R.string.action_save),
            confirmEnabled = valid,
            onConfirm = {
                val targetMode = if (pendingCustomProxyActivation) {
                    NetworkProxyMode.CUSTOM
                } else {
                    proxy.mode
                }
                pendingCustomProxyActivation = false
                onNetworkProxyChanged(
                    proxy.copy(mode = targetMode, url = draft.trim()).normalizedForStorage(),
                )
                proxyUrlDialogVisible = false
            },
            onDismiss = {
                pendingCustomProxyActivation = false
                proxyUrlDialogVisible = false
            },
            extraContent = {
                Text(
                    text = stringResource(
                        if (draft.isBlank() || valid) R.string.network_proxy_address_hint
                        else R.string.network_proxy_address_invalid,
                    ),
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

    if (proxyAuthDialogVisible) {
        var usernameDraft by rememberSaveable(proxy.username) {
            mutableStateOf(proxy.username.orEmpty())
        }
        var passwordDraft by rememberSaveable(proxy.password) {
            mutableStateOf(proxy.password.orEmpty())
        }
        val passwordFocusRequester = remember { FocusRequester() }
        val submitAuth = {
            onNetworkProxyChanged(
                proxy.copy(
                    username = usernameDraft.trim().takeIf { it.isNotEmpty() },
                    password = passwordDraft.takeIf { it.isNotEmpty() },
                ),
            )
            proxyAuthDialogVisible = false
        }
        AlertDialog(
            onDismissRequest = { proxyAuthDialogVisible = false },
            title = { Text(stringResource(R.string.network_proxy_auth)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    OutlinedTextField(
                        value = usernameDraft,
                        onValueChange = { usernameDraft = it },
                        label = { Text(stringResource(R.string.network_proxy_username)) },
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(
                            imeAction = ImeAction.Next,
                        ),
                        keyboardActions = KeyboardActions(
                            onNext = { passwordFocusRequester.requestFocus() },
                        ),
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = passwordDraft,
                        onValueChange = { passwordDraft = it },
                        label = { Text(stringResource(R.string.network_proxy_password)) },
                        singleLine = true,
                        visualTransformation = PasswordVisualTransformation(),
                        keyboardOptions = KeyboardOptions(
                            keyboardType = KeyboardType.Password,
                            imeAction = ImeAction.Done,
                        ),
                        keyboardActions = KeyboardActions(
                            onDone = { submitAuth() },
                        ),
                        modifier = Modifier
                            .fillMaxWidth()
                            .focusRequester(passwordFocusRequester),
                    )
                }
            },
            confirmButton = {
                Button(onClick = submitAuth) {
                    Text(stringResource(R.string.action_save))
                }
            },
            dismissButton = {
                TextButton(onClick = { proxyAuthDialogVisible = false }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }

    if (proxyBypassDialogVisible) {
        var draft by rememberSaveable(proxy.bypass) { mutableStateOf(proxy.bypass) }
        SonaTextInputDialog(
            title = stringResource(R.string.network_proxy_bypass),
            value = draft,
            onValueChange = { draft = it },
            label = DEFAULT_PROXY_BYPASS,
            confirmText = stringResource(R.string.action_save),
            confirmEnabled = true,
            onConfirm = {
                onNetworkProxyChanged(
                    proxy.copy(bypass = draft.trim().ifEmpty { DEFAULT_PROXY_BYPASS }),
                )
                proxyBypassDialogVisible = false
            },
            onDismiss = { proxyBypassDialogVisible = false },
            extraContent = {
                Text(
                    text = stringResource(R.string.network_proxy_bypass_hint),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            },
        )
    }

    if (githubMirrorDialogVisible) {
        SonaSingleChoiceDialog(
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
                onGitHubMirrorChanged(strategy)
                if (strategy == GitHubMirrorStrategy.CUSTOM &&
                    state.settings.githubCustomMirrorUrl.isNullOrBlank()
                ) {
                    githubCustomUrlDialogVisible = true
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
        SonaTextInputDialog(
            title = stringResource(R.string.network_github_custom_url),
            value = draft,
            onValueChange = { draft = it },
            label = "https://ghproxy.net/",
            confirmText = stringResource(R.string.action_save),
            confirmEnabled = valid,
            onConfirm = {
                onGitHubCustomMirrorUrlChanged(draft.trim())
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
        SonaSingleChoiceDialog(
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
                onHuggingFaceMirrorChanged(strategy)
                if (strategy == HuggingFaceMirrorStrategy.CUSTOM &&
                    state.settings.huggingfaceCustomMirrorUrl.isNullOrBlank()
                ) {
                    huggingfaceCustomUrlDialogVisible = true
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
        SonaTextInputDialog(
            title = stringResource(R.string.network_hf_custom_url),
            value = draft,
            onValueChange = { draft = it },
            label = "https://hf-mirror.com",
            confirmText = stringResource(R.string.action_save),
            confirmEnabled = valid,
            onConfirm = {
                onHuggingFaceCustomMirrorUrlChanged(draft.trim())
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
        SonaSingleChoiceDialog(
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
