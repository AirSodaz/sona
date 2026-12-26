package com.sona.android.app.feature.settings.sync

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.settings.SyncSettingsUiState
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.component.SonaOptionSettingRow
import com.sona.android.app.ui.component.SonaSettingsBadge
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.liquid.LiquidSegmentedControl
import com.sona.android.app.ui.liquid.SonaOptionSheet
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.application.sync.S3SyncProvider
import com.sona.android.application.sync.S3_PROVIDER_PRESETS
import com.sona.android.application.sync.SYNC_PROVIDER_PRESETS
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncProtocolType
import com.sona.android.application.sync.SyncProviderConfig
import com.sona.android.application.sync.SyncScopeConfig
import com.sona.android.application.sync.SyncUrlValidationError
import com.sona.android.application.sync.WebDavSyncProvider
import com.sona.android.application.sync.WellKnownS3ProviderId
import com.sona.android.application.sync.WellKnownSyncProviderId
import com.sona.android.application.sync.detectProviderPresetId
import com.sona.android.application.sync.detectS3ProviderPresetId
import com.sona.android.application.sync.validateSyncServerUrl
import com.composables.icons.lucide.Camera
import com.composables.icons.lucide.CircleAlert
import com.composables.icons.lucide.CircleCheck
import com.composables.icons.lucide.Copy
import com.composables.icons.lucide.Image
import com.composables.icons.lucide.KeyRound
import com.composables.icons.lucide.Link
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Search
import com.composables.icons.lucide.SlidersHorizontal
import com.composables.icons.lucide.Sparkles
import com.composables.icons.lucide.TriangleAlert
import com.sona.android.app.ui.component.SonaIcons

internal fun prefillEndpointForPreset(defaultEndpoint: String): String =
    if ('<' in defaultEndpoint) "" else defaultEndpoint

internal data class SyncSetupFormState(
    val setupMode: String = "storage",
    val resolvedAction: String = "configure",
    val protocolType: SyncProtocolType = SyncProtocolType.WEBDAV,
    val selectedWebDavPreset: WellKnownSyncProviderId = WellKnownSyncProviderId.NUTSTORE,
    val serverUrl: String = SYNC_PROVIDER_PRESETS.first().defaultServerUrl,
    val webDavRemoteRoot: String = SYNC_PROVIDER_PRESETS.first().defaultRemoteRoot,
    val username: String = "",
    val webDavPassword: String = "",
    val selectedS3Preset: WellKnownS3ProviderId = WellKnownS3ProviderId.CLOUDFLARE_R2,
    val s3Endpoint: String = prefillEndpointForPreset(S3_PROVIDER_PRESETS.first().defaultEndpoint),
    val s3Region: String = S3_PROVIDER_PRESETS.first().defaultRegion,
    val s3Bucket: String = S3_PROVIDER_PRESETS.first().defaultBucket,
    val s3RemoteRoot: String = S3_PROVIDER_PRESETS.first().defaultRemoteRoot,
    val s3AccessKeyId: String = "",
    val s3SecretAccessKey: String = "",
    val s3ForcePathStyle: Boolean = S3_PROVIDER_PRESETS.first().defaultForcePathStyle,
    val unlockMethod: String = "password",
    val masterPassword: String = "",
    val confirmPassword: String = "",
    val vaultId: String = "",
    val selectedPresetScope: SyncPreset = SyncPreset.STANDARD,
    val scope: SyncScopeConfig = SyncScopeConfig.fromPreset(SyncPreset.STANDARD),
    val createRecoveryKey: Boolean = true,
) {
    fun activeProviderConfig(): SyncProviderConfig = when (protocolType) {
        SyncProtocolType.S3 -> S3SyncProvider(
            endpoint = s3Endpoint,
            region = s3Region,
            bucket = s3Bucket,
            remoteRoot = s3RemoteRoot,
            accessKeyId = s3AccessKeyId,
            secretAccessKey = s3SecretAccessKey,
            forcePathStyle = s3ForcePathStyle,
        )
        SyncProtocolType.WEBDAV -> WebDavSyncProvider(
            serverUrl = serverUrl,
            remoteRoot = webDavRemoteRoot,
            username = username,
            password = webDavPassword,
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SyncSetupSection(
    form: SyncSetupFormState,
    onFormChange: (SyncSetupFormState) -> Unit,
    state: SyncSettingsUiState,
    externalErrorRes: Int? = null,
    onOpenImportPairing: () -> Unit,
    onTestProvider: (SyncProviderConfig) -> Unit,
    onDetectVaults: ((SyncProviderConfig) -> Unit)? = null,
    onClearTestStatus: () -> Unit,
    onSubmitConnect: (SyncProviderConfig) -> Unit,
    onUpgradeRemoteVault: ((SyncProviderConfig, String, String, SyncScopeConfig) -> Unit)? = null,
    onClearUpgradePrompt: () -> Unit = {},
) {
    var webDavPresetDialogVisible by rememberSaveable { mutableStateOf(false) }
    var s3PresetDialogVisible by rememberSaveable { mutableStateOf(false) }
    var showAdvanced by rememberSaveable { mutableStateOf(false) }
    var validationErrorRes by remember { mutableStateOf<Int?>(null) }

    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current
    val uriHandler = LocalUriHandler.current

    val activeWebDavPreset = remember(form.selectedWebDavPreset) {
        SYNC_PROVIDER_PRESETS.firstOrNull { it.id == form.selectedWebDavPreset }
    }
    val activeS3Preset = remember(form.selectedS3Preset) {
        S3_PROVIDER_PRESETS.firstOrNull { it.id == form.selectedS3Preset }
    }

    val updateForm: (SyncSetupFormState) -> Unit = { updated ->
        validationErrorRes = null
        onClearTestStatus()
        onFormChange(updated)
    }
    val updateStorageForm: (SyncSetupFormState) -> Unit = { updated ->
        updateForm(
            if (updated.resolvedAction != "configure") {
                updated.copy(resolvedAction = "configure", vaultId = "")
            } else {
                updated
            },
        )
    }

    val validateProviderFields: () -> Int? = {
        when (form.protocolType) {
            SyncProtocolType.S3 -> {
                val urlResult = validateSyncServerUrl(form.s3Endpoint)
                when {
                    form.s3Endpoint.isBlank() || form.s3Bucket.isBlank() || form.s3Region.isBlank() || form.s3AccessKeyId.isBlank() || form.s3SecretAccessKey.isBlank() ->
                        R.string.sync_validation_fill_all
                    !urlResult.valid && (urlResult.error == SyncUrlValidationError.HTTP_NOT_LOCAL || urlResult.error == SyncUrlValidationError.UNSUPPORTED_SCHEME) ->
                        R.string.sync_error_https_required
                    !urlResult.valid -> R.string.sync_error_invalid_url
                    else -> null
                }
            }
            SyncProtocolType.WEBDAV -> {
                val urlResult = validateSyncServerUrl(form.serverUrl)
                when {
                    form.serverUrl.isBlank() || form.webDavRemoteRoot.isBlank() || form.username.isBlank() || form.webDavPassword.isBlank() ->
                        R.string.sync_validation_fill_all
                    !urlResult.valid && (urlResult.error == SyncUrlValidationError.HTTP_NOT_LOCAL || urlResult.error == SyncUrlValidationError.UNSUPPORTED_SCHEME) ->
                        R.string.sync_error_https_required
                    !urlResult.valid -> R.string.sync_error_invalid_url
                    else -> null
                }
            }
        }
    }

    // NOTE: Wrap all top-level cards in a Column because SyncSettingsPane hosts
    // this section inside AnimatedContent (a Box-like container).
    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(SonaCardDefaults.SectionGap),
    ) {
    // 1. 2-Way Setup Mode Selector (Connect Cloud Storage | Pair via QR / Code)
    InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(horizontal = 18.dp, vertical = 14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            LiquidSegmentedControl(
                items = listOf("storage", "pair"),
                selectedItem = form.setupMode,
                onItemSelected = { modeId ->
                    validationErrorRes = null
                    onFormChange(form.copy(setupMode = modeId))
                },
                labelProvider = { modeId ->
                    stringResource(
                        if (modeId == "pair") R.string.sync_mode_pair_title else R.string.sync_mode_storage_title,
                    )
                },
                enabled = !state.busy,
            )
            Text(
                text = stringResource(
                    when (form.setupMode) {
                        "pair" -> R.string.sync_mode_pair_hint
                        else -> R.string.sync_mode_storage_hint
                    },
                ),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (form.setupMode == "pair") {
                FilledTonalButton(
                    onClick = onOpenImportPairing,
                    enabled = !state.busy,
                    modifier = Modifier.fillMaxWidth(),
                    contentPadding = PaddingValues(horizontal = 16.dp, vertical = 10.dp),
                ) {
                    Icon(Lucide.Link, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(modifier = Modifier.width(8.dp))
                    Text(
                        text = stringResource(R.string.sync_import_pairing_token),
                        maxLines = 1,
                        softWrap = false,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }

    if (form.setupMode != "pair") {

    // 2. Cloud Storage Configuration Group
    val activeAuthDocUrl = if (form.protocolType == SyncProtocolType.S3) {
        activeS3Preset?.authDocUrl
    } else {
        activeWebDavPreset?.authDocUrl
    }
    Column(modifier = Modifier.fillMaxWidth()) {
        SettingsCategoryHeader(
            title = stringResource(R.string.sync_section_storage),
            trailing = activeAuthDocUrl?.let { docUrl ->
                {
                    TextButton(
                        onClick = { runCatching { uriHandler.openUri(docUrl) } },
                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
                        modifier = Modifier.defaultMinSize(minHeight = 28.dp),
                    ) {
                        Text(
                            text = stringResource(R.string.sync_view_auth_guide),
                            maxLines = 1,
                            softWrap = false,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Spacer(modifier = Modifier.width(4.dp))
                        Icon(
                            SonaIcons.OpenInNew,
                            contentDescription = null,
                            modifier = Modifier.size(15.dp),
                        )
                    }
                }
            },
        )
        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
            Column(
                modifier = Modifier.padding(vertical = 14.dp),
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = SonaCardDefaults.RowHorizontalPadding),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    // Protocol Segmented Switcher (S3 first, WebDAV second; default WebDAV)
                    LiquidSegmentedControl(
                        items = listOf(SyncProtocolType.S3, SyncProtocolType.WEBDAV),
                        selectedItem = form.protocolType,
                        onItemSelected = { protocol ->
                            updateStorageForm(form.copy(protocolType = protocol))
                        },
                        labelProvider = { protocol ->
                            stringResource(
                                if (protocol == SyncProtocolType.S3) {
                                    R.string.sync_protocol_s3
                                } else {
                                    R.string.sync_protocol_webdav
                                },
                            )
                        },
                        enabled = !state.busy,
                    )
                }

                Spacer(modifier = Modifier.size(12.dp))

                if (form.protocolType == SyncProtocolType.S3) {
                    TwoLineItemDivider()

                    SonaOptionSettingRow(
                        headline = stringResource(R.string.sync_s3_provider_label),
                        selectedValueText = stringResource(form.selectedS3Preset.labelRes()),
                        onClick = { s3PresetDialogVisible = true },
                        enabled = !state.busy,
                    )

                    TwoLineItemDivider()

                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(start = 18.dp, end = 18.dp, top = 14.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        OutlinedTextField(
                            value = form.s3Endpoint,
                            onValueChange = { endpoint ->
                                updateStorageForm(
                                    form.copy(
                                        s3Endpoint = endpoint,
                                        selectedS3Preset = detectS3ProviderPresetId(endpoint),
                                    ),
                                )
                            },
                            enabled = !state.busy,
                            label = { Text(stringResource(R.string.sync_s3_endpoint)) },
                            placeholder = { Text(activeS3Preset?.defaultEndpoint ?: "https://s3.amazonaws.com") },
                            shape = MaterialTheme.shapes.medium,
                            keyboardOptions = KeyboardOptions(
                                keyboardType = KeyboardType.Uri,
                                autoCorrectEnabled = false,
                                imeAction = ImeAction.Next,
                            ),
                            keyboardActions = KeyboardActions(
                                onNext = { focusManager.moveFocus(FocusDirection.Down) },
                            ),
                            modifier = Modifier.fillMaxWidth(),
                            singleLine = true,
                        )

                        OutlinedTextField(
                            value = form.s3Bucket,
                            onValueChange = { updateStorageForm(form.copy(s3Bucket = it)) },
                            enabled = !state.busy,
                            label = { Text(stringResource(R.string.sync_s3_bucket)) },
                            placeholder = { Text("sona-sync") },
                            shape = MaterialTheme.shapes.medium,
                            keyboardOptions = KeyboardOptions(
                                autoCorrectEnabled = false,
                                imeAction = ImeAction.Next,
                            ),
                            keyboardActions = KeyboardActions(
                                onNext = { focusManager.moveFocus(FocusDirection.Down) },
                            ),
                            modifier = Modifier.fillMaxWidth(),
                            singleLine = true,
                        )

                        OutlinedTextField(
                            value = form.s3Region,
                            onValueChange = { updateStorageForm(form.copy(s3Region = it)) },
                            enabled = !state.busy,
                            label = { Text(stringResource(R.string.sync_s3_region)) },
                            placeholder = { Text("us-east-1") },
                            supportingText = { Text(stringResource(R.string.sync_s3_region_hint)) },
                            shape = MaterialTheme.shapes.medium,
                            keyboardOptions = KeyboardOptions(
                                autoCorrectEnabled = false,
                                imeAction = ImeAction.Next,
                            ),
                            keyboardActions = KeyboardActions(
                                onNext = { focusManager.moveFocus(FocusDirection.Down) },
                            ),
                            modifier = Modifier.fillMaxWidth(),
                            singleLine = true,
                        )

                        OutlinedTextField(
                            value = form.s3AccessKeyId,
                            onValueChange = { updateStorageForm(form.copy(s3AccessKeyId = it)) },
                            enabled = !state.busy,
                            label = { Text(stringResource(R.string.sync_s3_access_key_id)) },
                            placeholder = { Text(activeS3Preset?.accessKeyPlaceholder ?: "Access Key ID") },
                            shape = MaterialTheme.shapes.medium,
                            keyboardOptions = KeyboardOptions(
                                autoCorrectEnabled = false,
                                imeAction = ImeAction.Next,
                            ),
                            keyboardActions = KeyboardActions(
                                onNext = { focusManager.moveFocus(FocusDirection.Down) },
                            ),
                            modifier = Modifier.fillMaxWidth(),
                            singleLine = true,
                        )

                        SecretField(
                            value = form.s3SecretAccessKey,
                            onChange = { updateStorageForm(form.copy(s3SecretAccessKey = it)) },
                            labelRes = R.string.sync_s3_secret_access_key,
                            enabled = !state.busy,
                            imeAction = ImeAction.Next,
                            keyboardActions = KeyboardActions(
                                onNext = { focusManager.moveFocus(FocusDirection.Down) },
                            ),
                        )

                        Text(
                            text = stringResource(form.selectedS3Preset.helpRes()),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                } else {
                    TwoLineItemDivider()

                    SonaOptionSettingRow(
                        headline = stringResource(R.string.sync_preset_label),
                        selectedValueText = stringResource(form.selectedWebDavPreset.labelRes()),
                        onClick = { webDavPresetDialogVisible = true },
                        enabled = !state.busy,
                    )

                    TwoLineItemDivider()

                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(start = 18.dp, end = 18.dp, top = 14.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        OutlinedTextField(
                            value = form.serverUrl,
                            onValueChange = { url ->
                                updateStorageForm(
                                    form.copy(
                                        serverUrl = url,
                                        selectedWebDavPreset = detectProviderPresetId(url),
                                    ),
                                )
                            },
                            enabled = !state.busy,
                            label = { Text(stringResource(R.string.sync_server_url)) },
                            placeholder = { Text(activeWebDavPreset?.defaultServerUrl?.ifEmpty { "https://..." } ?: "https://...") },
                            shape = MaterialTheme.shapes.medium,
                            keyboardOptions = KeyboardOptions(
                                keyboardType = KeyboardType.Uri,
                                autoCorrectEnabled = false,
                                imeAction = ImeAction.Next,
                            ),
                            keyboardActions = KeyboardActions(
                                onNext = { focusManager.moveFocus(FocusDirection.Down) },
                            ),
                            modifier = Modifier.fillMaxWidth(),
                            singleLine = true,
                        )

                        OutlinedTextField(
                            value = form.username,
                            onValueChange = { updateStorageForm(form.copy(username = it)) },
                            enabled = !state.busy,
                            label = { Text(stringResource(R.string.sync_username)) },
                            placeholder = { Text(activeWebDavPreset?.usernamePlaceholder ?: "user@example.com") },
                            shape = MaterialTheme.shapes.medium,
                            keyboardOptions = KeyboardOptions(
                                keyboardType = KeyboardType.Email,
                                autoCorrectEnabled = false,
                                imeAction = ImeAction.Next,
                            ),
                            keyboardActions = KeyboardActions(
                                onNext = { focusManager.moveFocus(FocusDirection.Down) },
                            ),
                            modifier = Modifier.fillMaxWidth(),
                            singleLine = true,
                        )

                        SecretField(
                            value = form.webDavPassword,
                            onChange = { updateStorageForm(form.copy(webDavPassword = it)) },
                            labelRes = R.string.sync_provider_password,
                            enabled = !state.busy,
                            imeAction = ImeAction.Next,
                            keyboardActions = KeyboardActions(
                                onNext = { focusManager.moveFocus(FocusDirection.Down) },
                            ),
                        )

                        Text(
                            text = stringResource(form.selectedWebDavPreset.helpRes()),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }

                // Test Connection Row + Inline Feedback
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(start = 18.dp, end = 18.dp, top = 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    FilledTonalButton(
                        onClick = {
                            val fieldError = validateProviderFields()
                            if (fieldError != null) {
                                validationErrorRes = fieldError
                            } else {
                                validationErrorRes = null
                                onTestProvider(form.activeProviderConfig())
                            }
                        },
                        enabled = !state.busy,
                    ) {
                        if (state.busy && state.busyAction == "test_provider") {
                            CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                            Spacer(modifier = Modifier.width(6.dp))
                        } else if (state.testSuccessProviderName != null) {
                            Icon(
                                Lucide.CircleCheck,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.primary,
                                modifier = Modifier.size(16.dp),
                            )
                            Spacer(modifier = Modifier.width(6.dp))
                        }
                        Text(
                            text = if (state.testSuccessProviderName != null) {
                                stringResource(R.string.sync_connected_badge)
                            } else {
                                stringResource(R.string.sync_test)
                            },
                            maxLines = 1,
                            softWrap = false,
                        )
                    }

                    if (state.testSuccessProviderName != null) {
                        Text(
                            text = stringResource(R.string.sync_provider_ready, state.testSuccessProviderName),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.weight(1f),
                        )
                    } else if (state.testFailed) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                            modifier = Modifier.weight(1f),
                        ) {
                            Icon(
                                Lucide.CircleAlert,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.error,
                                modifier = Modifier.size(16.dp),
                            )
                            Text(
                                text = stringResource(R.string.sync_test_failed),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.error,
                            )
                        }
                    }
                }
                if (form.resolvedAction != "configure") {
                    HorizontalDivider(modifier = Modifier.padding(horizontal = 18.dp, vertical = 10.dp))
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 18.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Surface(
                            shape = RoundedCornerShape(14.dp),
                            color = MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.55f),
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Column(
                                modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Text(
                                    text = if (form.resolvedAction == "join") {
                                        stringResource(
                                            R.string.sync_detected_join_banner,
                                            form.vaultId.ifBlank { "default" },
                                        )
                                    } else {
                                        stringResource(R.string.sync_detected_create_banner)
                                    },
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSecondaryContainer,
                                )
                                TextButton(
                                    onClick = {
                                        val nextAction = if (form.resolvedAction == "join") "create" else "join"
                                        onFormChange(
                                            form.copy(
                                                resolvedAction = nextAction,
                                                unlockMethod = if (nextAction == "create") "password" else form.unlockMethod,
                                            ),
                                        )
                                    },
                                    enabled = !state.busy,
                                    contentPadding = PaddingValues(horizontal = 4.dp, vertical = 2.dp),
                                ) {
                                    Text(
                                        text = stringResource(
                                            if (form.resolvedAction == "join") {
                                                R.string.sync_switch_to_create_vault
                                            } else {
                                                R.string.sync_switch_to_join_vault
                                            },
                                        ),
                                    )
                                }
                            }
                        }

                        if (form.resolvedAction == "join") {
                            OutlinedTextField(
                                value = form.vaultId,
                                onValueChange = {
                                    validationErrorRes = null
                                    onFormChange(form.copy(vaultId = it))
                                },
                                enabled = !state.busy,
                                label = { Text(stringResource(R.string.sync_vault_id)) },
                                placeholder = { Text(stringResource(R.string.sync_vault_id_placeholder)) },
                                shape = MaterialTheme.shapes.medium,
                                textStyle = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace),
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                }
            }
        }
    }

    if (form.resolvedAction == "configure") {
        (validationErrorRes ?: externalErrorRes)?.let { errRes ->
            Surface(
                shape = RoundedCornerShape(18.dp),
                color = MaterialTheme.colorScheme.errorContainer,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Icon(
                        Lucide.CircleAlert,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.error,
                        modifier = Modifier.size(20.dp),
                    )
                    Text(
                        text = stringResource(errRes),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onErrorContainer,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        }

        Column(
            modifier = Modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Button(
                onClick = {
                    val providerErr = validateProviderFields()
                    if (providerErr != null) {
                        validationErrorRes = providerErr
                        return@Button
                    }
                    validationErrorRes = null
                    if (onDetectVaults != null) {
                        onDetectVaults(form.activeProviderConfig())
                    } else {
                        onTestProvider(form.activeProviderConfig())
                        onFormChange(form.copy(resolvedAction = "create"))
                    }
                },
                enabled = !state.busy,
                modifier = Modifier.fillMaxWidth(),
            ) {
                if (state.busy && state.busyAction in setOf("discover", "test_provider")) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(16.dp),
                        strokeWidth = 2.dp,
                        color = MaterialTheme.colorScheme.onPrimary,
                    )
                    Spacer(modifier = Modifier.width(8.dp))
                } else {
                    Icon(Lucide.Search, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.width(8.dp))
                }
                Text(stringResource(R.string.sync_connect_and_check_storage))
            }

            TextButton(
                onClick = {
                    validationErrorRes = null
                    onFormChange(form.copy(resolvedAction = "create"))
                },
                enabled = !state.busy,
                modifier = Modifier.align(Alignment.CenterHorizontally),
            ) {
                Text(stringResource(R.string.sync_manual_configure_action))
            }
        }
    }

    if (form.resolvedAction != "configure") {
    // 3. End-to-End Encryption Group
    Column(modifier = Modifier.fillMaxWidth()) {
        SettingsCategoryHeader(title = stringResource(R.string.sync_section_encryption))
        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
            Column(
                modifier = Modifier.padding(horizontal = SonaCardDefaults.RowHorizontalPadding, vertical = 14.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                if (form.resolvedAction == "join") {
                    LiquidSegmentedControl(
                        items = listOf("password", "recovery"),
                        selectedItem = form.unlockMethod,
                        onItemSelected = { method ->
                            validationErrorRes = null
                            onFormChange(form.copy(unlockMethod = method))
                        },
                        labelProvider = { method ->
                            stringResource(
                                if (method == "recovery") {
                                    R.string.sync_use_recovery_key
                                } else {
                                    R.string.sync_use_master_password
                                },
                            )
                        },
                        enabled = !state.busy,
                    )
                }

                if (form.resolvedAction == "create" || form.unlockMethod == "password") {
                    SecretField(
                        value = form.masterPassword,
                        onChange = {
                            validationErrorRes = null
                            onFormChange(form.copy(masterPassword = it))
                        },
                        labelRes = R.string.sync_master_password,
                        enabled = !state.busy,
                        imeAction = if (form.resolvedAction == "create") ImeAction.Next else ImeAction.Done,
                        keyboardActions = KeyboardActions(
                            onNext = { focusManager.moveFocus(FocusDirection.Down) },
                            onDone = {
                                keyboardController?.hide()
                                focusManager.clearFocus()
                            },
                        ),
                    )

                    if (form.resolvedAction == "create") {
                        if (form.masterPassword.isNotEmpty()) {
                            val strength = computePasswordStrength(form.masterPassword)
                            val strengthColor = when (strength) {
                                0 -> MaterialTheme.colorScheme.error
                                1 -> MaterialTheme.colorScheme.tertiary
                                else -> MaterialTheme.colorScheme.primary
                            }
                            LinearProgressIndicator(
                                progress = { (strength + 1) / 3f },
                                color = strengthColor,
                                modifier = Modifier.fillMaxWidth(),
                            )
                            Text(
                                text = stringResource(
                                    when (strength) {
                                        0 -> R.string.sync_password_weak
                                        1 -> R.string.sync_password_fair
                                        else -> R.string.sync_password_strong
                                    },
                                ),
                                style = MaterialTheme.typography.bodySmall,
                                color = strengthColor,
                            )
                        }

                        SecretField(
                            value = form.confirmPassword,
                            onChange = {
                                validationErrorRes = null
                                onFormChange(form.copy(confirmPassword = it))
                            },
                            labelRes = R.string.sync_confirm_password,
                            enabled = !state.busy,
                            imeAction = ImeAction.Done,
                            keyboardActions = KeyboardActions(
                                onDone = {
                                    keyboardController?.hide()
                                    focusManager.clearFocus()
                                },
                            ),
                        )
                    }
                } else {
                    SecretField(
                        value = form.masterPassword,
                        onChange = {
                            validationErrorRes = null
                            onFormChange(form.copy(masterPassword = it))
                        },
                        labelRes = R.string.sync_recovery_key,
                        enabled = !state.busy,
                        monospace = true,
                        imeAction = ImeAction.Done,
                        keyboardActions = KeyboardActions(
                            onDone = {
                                keyboardController?.hide()
                                focusManager.clearFocus()
                            },
                        ),
                    )
                }
            }
        }
    }

    // 4. Sync Scope Group (Template Chips + Drawer Entry for Module Switches)
    Column(modifier = Modifier.fillMaxWidth()) {
        SettingsCategoryHeader(title = stringResource(R.string.sync_preset))
        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
            SyncScopeMatrix(
                value = form.scope,
                collapsibleDetails = true,
                onChange = { nextScope ->
                    onFormChange(
                        form.copy(
                            scope = nextScope,
                            selectedPresetScope = nextScope.matchedPreset() ?: form.selectedPresetScope,
                        ),
                    )
                },
                enabled = !state.busy,
            )
        }
    }

    // 5. Advanced Settings Entry (Opens SonaSnapSheet Drawer)
    val remoteRootSummary = if (form.protocolType == SyncProtocolType.S3) {
        form.s3RemoteRoot
    } else {
        form.webDavRemoteRoot
    }.trim().takeIf { it.isNotEmpty() }
    InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
        SingleLineSettingRow(
            headline = stringResource(R.string.sync_advanced_title),
            trailingValue = remoteRootSummary,
            leadingContent = {
                SonaSettingsBadge(icon = Lucide.SlidersHorizontal)
            },
            enabled = !state.busy,
            onClick = { showAdvanced = true },
        )
    }

    if (showAdvanced) {
        SonaSnapSheet(
            onDismissRequest = { showAdvanced = false },
            title = stringResource(R.string.sync_advanced_title),
            footer = { dismissWithAnimation ->
                Button(
                    onClick = dismissWithAnimation,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(stringResource(R.string.action_done))
                }
            },
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f, fill = false)
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                    Column(
                        modifier = Modifier.padding(16.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        OutlinedTextField(
                            value = if (form.protocolType == SyncProtocolType.S3) form.s3RemoteRoot else form.webDavRemoteRoot,
                            onValueChange = { value ->
                                if (form.protocolType == SyncProtocolType.S3) {
                                    updateForm(form.copy(s3RemoteRoot = value))
                                } else {
                                    updateForm(form.copy(webDavRemoteRoot = value))
                                }
                            },
                            enabled = !state.busy,
                            label = { Text(stringResource(R.string.sync_remote_root)) },
                            shape = MaterialTheme.shapes.medium,
                            keyboardOptions = KeyboardOptions(
                                autoCorrectEnabled = false,
                                imeAction = ImeAction.Next,
                            ),
                            keyboardActions = KeyboardActions(
                                onNext = { focusManager.moveFocus(FocusDirection.Down) },
                            ),
                            modifier = Modifier.fillMaxWidth(),
                            singleLine = true,
                        )

                        if (form.resolvedAction == "create") {
                            OutlinedTextField(
                                value = form.vaultId,
                                onValueChange = {
                                    validationErrorRes = null
                                    onFormChange(form.copy(vaultId = it))
                                },
                                enabled = !state.busy,
                                label = { Text(stringResource(R.string.sync_vault_id)) },
                                placeholder = { Text(stringResource(R.string.sync_vault_id_placeholder)) },
                                shape = MaterialTheme.shapes.medium,
                                textStyle = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace),
                                keyboardOptions = KeyboardOptions(
                                    autoCorrectEnabled = false,
                                    imeAction = ImeAction.Done,
                                ),
                                keyboardActions = KeyboardActions(
                                    onDone = {
                                        keyboardController?.hide()
                                        focusManager.clearFocus()
                                    },
                                ),
                                modifier = Modifier.fillMaxWidth(),
                                singleLine = true,
                            )
                        }
                    }
                }

                if (form.protocolType == SyncProtocolType.S3 || form.resolvedAction == "create") {
                    InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                        if (form.protocolType == SyncProtocolType.S3) {
                            SyncToggleRow(
                                headline = stringResource(R.string.sync_s3_force_path_style),
                                checked = form.s3ForcePathStyle,
                                onCheckedChange = { updateForm(form.copy(s3ForcePathStyle = it)) },
                                enabled = !state.busy,
                            )
                        }
                        if (form.protocolType == SyncProtocolType.S3 && form.resolvedAction == "create") {
                            TwoLineItemDivider()
                        }
                        if (form.resolvedAction == "create") {
                            SyncToggleRow(
                                headline = stringResource(R.string.sync_create_recovery_key_label),
                                checked = form.createRecoveryKey,
                                onCheckedChange = { onFormChange(form.copy(createRecoveryKey = it)) },
                                enabled = !state.busy,
                            )
                        }
                    }
                }
            }
        }
    }

    // 5. V2 -> V3 Remote Upgrade Prompt / Validation Error & Save & Enable Button
    state.upgradeRequiredVaultId?.let { legacyVaultId ->
        Surface(
            shape = RoundedCornerShape(18.dp),
            color = MaterialTheme.colorScheme.tertiaryContainer,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Icon(
                        imageVector = Lucide.TriangleAlert,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onTertiaryContainer,
                        modifier = Modifier.size(20.dp),
                    )
                    Text(
                        text = stringResource(R.string.sync_v2_upgrade_prompt, legacyVaultId),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onTertiaryContainer,
                    )
                }
                if (onUpgradeRemoteVault != null) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        OutlinedButton(
                            onClick = onClearUpgradePrompt,
                            enabled = !state.busy,
                            modifier = Modifier.weight(1f),
                        ) {
                            Text(stringResource(R.string.action_cancel))
                        }
                        Button(
                            onClick = {
                                onUpgradeRemoteVault(
                                    form.activeProviderConfig(),
                                    legacyVaultId,
                                    form.masterPassword,
                                    form.scope,
                                )
                            },
                            enabled = !state.busy && form.masterPassword.isNotBlank(),
                            modifier = Modifier.weight(1.4f),
                        ) {
                            Text(stringResource(R.string.sync_upgrade_v2_to_v3_action))
                        }
                    }
                }
            }
        }
    }

    (validationErrorRes ?: externalErrorRes)?.let { errRes ->
        Surface(
            shape = RoundedCornerShape(18.dp),
            color = MaterialTheme.colorScheme.errorContainer,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Icon(
                    Lucide.CircleAlert,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.error,
                    modifier = Modifier.size(20.dp),
                )
                Text(
                    text = stringResource(errRes),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onErrorContainer,
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }

    Button(
        onClick = {
            val providerErr = validateProviderFields()
            if (providerErr != null) {
                validationErrorRes = providerErr
                return@Button
            }
            if (form.masterPassword.isBlank()) {
                validationErrorRes = if (form.unlockMethod == "recovery") {
                    R.string.sync_validation_recovery_key
                } else {
                    R.string.sync_validation_master_password
                }
                return@Button
            }
            if (form.resolvedAction == "create" && form.confirmPassword != form.masterPassword) {
                validationErrorRes = R.string.sync_validation_password_match
                return@Button
            }
            validationErrorRes = null
            onSubmitConnect(form.activeProviderConfig())
        },
        enabled = !state.busy,
        modifier = Modifier.fillMaxWidth(),
    ) {
        if (state.busy && state.busyAction in setOf("discover", "create", "join", "preview_join")) {
            CircularProgressIndicator(
                modifier = Modifier.size(16.dp),
                strokeWidth = 2.dp,
                color = MaterialTheme.colorScheme.onPrimary,
            )
            Spacer(modifier = Modifier.width(8.dp))
        }
        Text(
            stringResource(
                if (form.resolvedAction == "join") R.string.sync_preview_and_join else R.string.sync_save_and_enable,
            ),
        )
    }
    }
    }
    }

    if (webDavPresetDialogVisible) {
        SonaOptionSheet(
            title = stringResource(R.string.sync_preset_label),
            options = SYNC_PROVIDER_PRESETS.map { preset ->
                SonaOptionItem(
                    value = preset.id,
                    label = stringResource(preset.id.labelRes()),
                )
            },
            selectedValue = form.selectedWebDavPreset,
            onSelect = { presetId ->
                val meta = SYNC_PROVIDER_PRESETS.firstOrNull { it.id == presetId }
                if (meta != null) {
                    updateStorageForm(
                        form.copy(
                            selectedWebDavPreset = presetId,
                            serverUrl = if (presetId == WellKnownSyncProviderId.CUSTOM) form.serverUrl else meta.defaultServerUrl,
                            webDavRemoteRoot = meta.defaultRemoteRoot.ifBlank { form.webDavRemoteRoot },
                        ),
                    )
                }
            },
            onDismiss = { webDavPresetDialogVisible = false },
        )
    }

    if (s3PresetDialogVisible) {
        SonaOptionSheet(
            title = stringResource(R.string.sync_s3_provider_label),
            options = S3_PROVIDER_PRESETS.map { preset ->
                SonaOptionItem(
                    value = preset.id,
                    label = stringResource(preset.id.labelRes()),
                )
            },
            selectedValue = form.selectedS3Preset,
            onSelect = { presetId ->
                val meta = S3_PROVIDER_PRESETS.firstOrNull { it.id == presetId }
                if (meta != null) {
                    updateStorageForm(
                        form.copy(
                            selectedS3Preset = presetId,
                            s3Endpoint = if (presetId == WellKnownS3ProviderId.S3_CUSTOM) {
                                form.s3Endpoint
                            } else {
                                prefillEndpointForPreset(meta.defaultEndpoint)
                            },
                            s3Region = meta.defaultRegion.ifBlank { form.s3Region },
                            s3Bucket = meta.defaultBucket.ifBlank { form.s3Bucket },
                            s3RemoteRoot = meta.defaultRemoteRoot.ifBlank { form.s3RemoteRoot },
                            s3ForcePathStyle = meta.defaultForcePathStyle,
                        ),
                    )
                }
            },
            onDismiss = { s3PresetDialogVisible = false },
        )
    }
}
