package com.sona.android.app.feature.settings.sync

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Cloud
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material.icons.rounded.Layers
import androidx.compose.material.icons.rounded.Link
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material.icons.rounded.Storage
import androidx.compose.material3.Button
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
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
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.settings.SyncSettingsUiState
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.component.SonaOptionSettingRow
import com.sona.android.app.ui.component.SonaSingleChoiceDialog
import com.sona.android.app.ui.component.SonaSwitch
import com.sona.android.application.sync.S3SyncProvider
import com.sona.android.application.sync.S3_PROVIDER_PRESETS
import com.sona.android.application.sync.SYNC_PROVIDER_PRESETS
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncProtocolType
import com.sona.android.application.sync.SyncProviderConfig
import com.sona.android.application.sync.SyncUrlValidationError
import com.sona.android.application.sync.WebDavSyncProvider
import com.sona.android.application.sync.WellKnownS3ProviderId
import com.sona.android.application.sync.WellKnownSyncProviderId
import com.sona.android.application.sync.detectProviderPresetId
import com.sona.android.application.sync.detectS3ProviderPresetId
import com.sona.android.application.sync.validateSyncServerUrl

internal fun prefillEndpointForPreset(defaultEndpoint: String): String =
    if ('<' in defaultEndpoint) "" else defaultEndpoint

internal data class SyncSetupFormState(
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
    onClearTestStatus: () -> Unit,
    onSubmitConnect: (SyncProviderConfig) -> Unit,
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

    // 1. Pairing Quick Import Card
    OutlinedCard(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.outlinedCardColors(
            containerColor = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.35f),
        ),
    ) {
        Row(
            modifier = Modifier.padding(14.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(
                imageVector = Icons.Rounded.Link,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.primary,
                modifier = Modifier.size(18.dp),
            )
            Text(
                text = stringResource(R.string.sync_have_device_hint),
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.weight(1f),
            )
            OutlinedButton(
                onClick = onOpenImportPairing,
                enabled = !state.busy,
            ) {
                Text(stringResource(R.string.sync_import_pairing_token))
            }
        }
    }

    // 2. Cloud Storage Configuration Card
    InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = stringResource(R.string.sync_section_storage),
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.primary,
            )
            Text(
                text = stringResource(R.string.sync_section_storage_desc),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

            // Protocol Segmented Switcher (S3 first, WebDAV second; default WebDAV)
            SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                SegmentedButton(
                    selected = form.protocolType == SyncProtocolType.S3,
                    onClick = { updateForm(form.copy(protocolType = SyncProtocolType.S3)) },
                    enabled = !state.busy,
                    shape = SegmentedButtonDefaults.itemShape(index = 0, count = 2),
                    icon = {
                        SegmentedButtonDefaults.Icon(active = form.protocolType == SyncProtocolType.S3) {
                            Icon(Icons.Rounded.Storage, contentDescription = null, modifier = Modifier.size(16.dp))
                        }
                    },
                ) {
                    Text(stringResource(R.string.sync_protocol_s3), maxLines = 1)
                }
                SegmentedButton(
                    selected = form.protocolType == SyncProtocolType.WEBDAV,
                    onClick = { updateForm(form.copy(protocolType = SyncProtocolType.WEBDAV)) },
                    enabled = !state.busy,
                    shape = SegmentedButtonDefaults.itemShape(index = 1, count = 2),
                    icon = {
                        SegmentedButtonDefaults.Icon(active = form.protocolType == SyncProtocolType.WEBDAV) {
                            Icon(Icons.Rounded.Cloud, contentDescription = null, modifier = Modifier.size(16.dp))
                        }
                    },
                ) {
                    Text(stringResource(R.string.sync_protocol_webdav), maxLines = 1)
                }
            }

            if (form.protocolType == SyncProtocolType.S3) {
                Surface(
                    shape = SonaCardDefaults.SubGroupShape,
                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    SonaOptionSettingRow(
                        headline = stringResource(R.string.sync_s3_provider_label),
                        selectedValueText = stringResource(form.selectedS3Preset.labelRes()),
                        onClick = { s3PresetDialogVisible = true },
                        enabled = !state.busy,
                    )
                }

                activeS3Preset?.authDocUrl?.let { docUrl ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.End,
                    ) {
                        TextButton(onClick = { runCatching { uriHandler.openUri(docUrl) } }) {
                            Text(stringResource(R.string.sync_view_auth_guide))
                            Spacer(modifier = Modifier.width(4.dp))
                            Icon(Icons.AutoMirrored.Rounded.OpenInNew, contentDescription = null, modifier = Modifier.size(14.dp))
                        }
                    }
                }

                OutlinedTextField(
                    value = form.s3Endpoint,
                    onValueChange = { endpoint ->
                        updateForm(
                            form.copy(
                                s3Endpoint = endpoint,
                                selectedS3Preset = detectS3ProviderPresetId(endpoint),
                            ),
                        )
                    },
                    enabled = !state.busy,
                    label = { Text(stringResource(R.string.sync_s3_endpoint)) },
                    placeholder = { Text(activeS3Preset?.defaultEndpoint ?: "https://s3.amazonaws.com") },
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
                    onValueChange = { updateForm(form.copy(s3Bucket = it)) },
                    enabled = !state.busy,
                    label = { Text(stringResource(R.string.sync_s3_bucket)) },
                    placeholder = { Text("sona-sync") },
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
                    onValueChange = { updateForm(form.copy(s3Region = it)) },
                    enabled = !state.busy,
                    label = { Text(stringResource(R.string.sync_s3_region)) },
                    placeholder = { Text("us-east-1") },
                    supportingText = { Text(stringResource(R.string.sync_s3_region_hint)) },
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
                    onValueChange = { updateForm(form.copy(s3AccessKeyId = it)) },
                    enabled = !state.busy,
                    label = { Text(stringResource(R.string.sync_s3_access_key_id)) },
                    placeholder = { Text(activeS3Preset?.accessKeyPlaceholder ?: "Access Key ID") },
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
                    onChange = { updateForm(form.copy(s3SecretAccessKey = it)) },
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
            } else {
                Surface(
                    shape = SonaCardDefaults.SubGroupShape,
                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    SonaOptionSettingRow(
                        headline = stringResource(R.string.sync_preset_label),
                        selectedValueText = stringResource(form.selectedWebDavPreset.labelRes()),
                        onClick = { webDavPresetDialogVisible = true },
                        enabled = !state.busy,
                    )
                }

                activeWebDavPreset?.authDocUrl?.let { docUrl ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.End,
                    ) {
                        TextButton(onClick = { runCatching { uriHandler.openUri(docUrl) } }) {
                            Text(stringResource(R.string.sync_view_auth_guide))
                            Spacer(modifier = Modifier.width(4.dp))
                            Icon(Icons.AutoMirrored.Rounded.OpenInNew, contentDescription = null, modifier = Modifier.size(14.dp))
                        }
                    }
                }

                OutlinedTextField(
                    value = form.serverUrl,
                    onValueChange = { url ->
                        updateForm(
                            form.copy(
                                serverUrl = url,
                                selectedWebDavPreset = detectProviderPresetId(url),
                            ),
                        )
                    },
                    enabled = !state.busy,
                    label = { Text(stringResource(R.string.sync_server_url)) },
                    placeholder = { Text(activeWebDavPreset?.defaultServerUrl?.ifEmpty { "https://..." } ?: "https://...") },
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
                    onValueChange = { updateForm(form.copy(username = it)) },
                    enabled = !state.busy,
                    label = { Text(stringResource(R.string.sync_username)) },
                    placeholder = { Text(activeWebDavPreset?.usernamePlaceholder ?: "user@example.com") },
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
                    onChange = { updateForm(form.copy(webDavPassword = it)) },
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

            // Test Connection Row + Inline Feedback
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                OutlinedButton(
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
                            Icons.Rounded.CheckCircle,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.size(16.dp),
                        )
                        Spacer(modifier = Modifier.width(6.dp))
                    }
                    Text(
                        if (state.testSuccessProviderName != null) {
                            stringResource(R.string.sync_connected_badge)
                        } else {
                            stringResource(R.string.sync_test)
                        },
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
                            Icons.Rounded.ErrorOutline,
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
        }
    }

    // 3. End-to-End Encryption Card
    InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = stringResource(R.string.sync_section_encryption),
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.primary,
            )
            Text(
                text = stringResource(R.string.sync_section_encryption_desc),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

            SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                SegmentedButton(
                    selected = form.unlockMethod == "password",
                    onClick = {
                        validationErrorRes = null
                        onFormChange(form.copy(unlockMethod = "password"))
                    },
                    enabled = !state.busy,
                    shape = SegmentedButtonDefaults.itemShape(index = 0, count = 2),
                    icon = {
                        SegmentedButtonDefaults.Icon(active = form.unlockMethod == "password") {
                            Icon(Icons.Rounded.Key, contentDescription = null, modifier = Modifier.size(16.dp))
                        }
                    },
                ) {
                    Text(stringResource(R.string.sync_use_master_password), maxLines = 1)
                }
                SegmentedButton(
                    selected = form.unlockMethod == "recovery",
                    onClick = {
                        validationErrorRes = null
                        onFormChange(form.copy(unlockMethod = "recovery"))
                    },
                    enabled = !state.busy,
                    shape = SegmentedButtonDefaults.itemShape(index = 1, count = 2),
                    icon = {
                        SegmentedButtonDefaults.Icon(active = form.unlockMethod == "recovery") {
                            Icon(Icons.Rounded.Shield, contentDescription = null, modifier = Modifier.size(16.dp))
                        }
                    },
                ) {
                    Text(stringResource(R.string.sync_use_recovery_key), maxLines = 1)
                }
            }

            if (form.unlockMethod == "password") {
                SecretField(
                    value = form.masterPassword,
                    onChange = {
                        validationErrorRes = null
                        onFormChange(form.copy(masterPassword = it))
                    },
                    labelRes = R.string.sync_master_password,
                    enabled = !state.busy,
                    imeAction = if (form.vaultId.isBlank()) ImeAction.Next else ImeAction.Done,
                    keyboardActions = KeyboardActions(
                        onNext = { focusManager.moveFocus(FocusDirection.Down) },
                        onDone = {
                            keyboardController?.hide()
                            focusManager.clearFocus()
                        },
                    ),
                )

                if (form.vaultId.isBlank()) {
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

    // 4. Advanced Settings Accordion
    InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
        Column(modifier = Modifier.padding(16.dp)) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable { showAdvanced = !showAdvanced },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = stringResource(R.string.sync_advanced_title),
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Text(
                        text = stringResource(R.string.sync_advanced_desc),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                IconButton(onClick = { showAdvanced = !showAdvanced }) {
                    Icon(
                        if (showAdvanced) Icons.Rounded.KeyboardArrowUp else Icons.Rounded.KeyboardArrowDown,
                        contentDescription = null,
                    )
                }
            }

            if (showAdvanced) {
                Spacer(modifier = Modifier.height(12.dp))
                HorizontalDivider()
                Spacer(modifier = Modifier.height(12.dp))

                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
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

                    if (form.protocolType == SyncProtocolType.S3) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(
                                modifier = Modifier
                                    .weight(1f)
                                    .padding(end = 12.dp),
                            ) {
                                Text(
                                    text = stringResource(R.string.sync_s3_force_path_style),
                                    style = MaterialTheme.typography.bodyMedium,
                                    fontWeight = FontWeight.Medium,
                                )
                                Text(
                                    text = stringResource(R.string.sync_s3_force_path_style_hint),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            SonaSwitch(
                                checked = form.s3ForcePathStyle,
                                onCheckedChange = { updateForm(form.copy(s3ForcePathStyle = it)) },
                                enabled = !state.busy,
                            )
                        }
                    }

                    OutlinedTextField(
                        value = form.vaultId,
                        onValueChange = {
                            validationErrorRes = null
                            onFormChange(form.copy(vaultId = it))
                        },
                        enabled = !state.busy,
                        label = { Text(stringResource(R.string.sync_vault_id)) },
                        placeholder = { Text(stringResource(R.string.sync_vault_id_placeholder)) },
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

                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(
                            text = stringResource(R.string.sync_preset),
                            style = MaterialTheme.typography.labelLarge,
                            fontWeight = FontWeight.SemiBold,
                        )
                        SyncPreset.entries.forEach { preset ->
                            val selected = form.selectedPresetScope == preset
                            Surface(
                                shape = RoundedCornerShape(14.dp),
                                color = if (selected) {
                                    MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.45f)
                                } else {
                                    MaterialTheme.colorScheme.surfaceContainerHigh
                                },
                                border = if (selected) {
                                    BorderStroke(1.dp, MaterialTheme.colorScheme.primary)
                                } else {
                                    null
                                },
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clickable(enabled = !state.busy) {
                                        onFormChange(form.copy(selectedPresetScope = preset))
                                    },
                            ) {
                                Row(
                                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    RadioButton(
                                        selected = selected,
                                        onClick = { onFormChange(form.copy(selectedPresetScope = preset)) },
                                        enabled = !state.busy,
                                    )
                                    Icon(
                                        Icons.Rounded.Layers,
                                        contentDescription = null,
                                        tint = if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                                        modifier = Modifier.size(18.dp),
                                    )
                                    Column(modifier = Modifier.weight(1f)) {
                                        Row(
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                                        ) {
                                            Text(
                                                text = stringResource(preset.labelRes()),
                                                style = MaterialTheme.typography.bodyMedium,
                                                fontWeight = FontWeight.Medium,
                                            )
                                            if (preset == SyncPreset.STANDARD) {
                                                Surface(
                                                    shape = RoundedCornerShape(6.dp),
                                                    color = MaterialTheme.colorScheme.primary.copy(alpha = 0.14f),
                                                ) {
                                                    Text(
                                                        text = stringResource(R.string.sync_recommended),
                                                        style = MaterialTheme.typography.labelSmall,
                                                        color = MaterialTheme.colorScheme.primary,
                                                        modifier = Modifier.padding(horizontal = 6.dp, vertical = 1.dp),
                                                    )
                                                }
                                            }
                                        }
                                        Text(
                                            text = stringResource(preset.descriptionRes()),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                }
                            }
                        }
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(
                            modifier = Modifier
                                .weight(1f)
                                .padding(end = 12.dp),
                        ) {
                            Text(
                                text = stringResource(R.string.sync_create_recovery_key_label),
                                style = MaterialTheme.typography.bodyMedium,
                                fontWeight = FontWeight.Medium,
                            )
                            Text(
                                text = stringResource(R.string.sync_create_recovery_key_hint),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        SonaSwitch(
                            checked = form.createRecoveryKey,
                            onCheckedChange = { onFormChange(form.copy(createRecoveryKey = it)) },
                            enabled = !state.busy,
                        )
                    }
                }
            }
        }
    }

    // 5. Validation Error & Save & Enable Button
    (validationErrorRes ?: externalErrorRes)?.let { errRes ->
        Surface(
            shape = RoundedCornerShape(14.dp),
            color = MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.55f),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier.padding(12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(
                    Icons.Rounded.ErrorOutline,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.error,
                    modifier = Modifier.size(18.dp),
                )
                Text(
                    text = stringResource(errRes),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onErrorContainer,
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
            if (form.unlockMethod == "password" && form.vaultId.isBlank() && form.confirmPassword != form.masterPassword) {
                validationErrorRes = R.string.sync_validation_password_match
                return@Button
            }
            validationErrorRes = null
            onSubmitConnect(form.activeProviderConfig())
        },
        enabled = !state.busy,
        modifier = Modifier.fillMaxWidth(),
    ) {
        if (state.busy && state.busyAction in setOf("discover", "create", "join")) {
            CircularProgressIndicator(
                modifier = Modifier.size(16.dp),
                strokeWidth = 2.dp,
                color = MaterialTheme.colorScheme.onPrimary,
            )
            Spacer(modifier = Modifier.width(8.dp))
        }
        Text(stringResource(R.string.sync_save_and_enable))
    }

    if (webDavPresetDialogVisible) {
        SonaSingleChoiceDialog(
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
                    updateForm(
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
        SonaSingleChoiceDialog(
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
                    updateForm(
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
