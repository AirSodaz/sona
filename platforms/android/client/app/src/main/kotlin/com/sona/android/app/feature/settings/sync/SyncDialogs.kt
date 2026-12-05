package com.sona.android.app.feature.settings.sync

import android.content.ClipboardManager
import android.content.Context
import android.graphics.Color
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.core.graphics.createBitmap
import androidx.core.graphics.set
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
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
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.sona.android.app.R
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.application.sync.DiscoveredVaultSummary
import com.sona.android.application.sync.PairingBundle
import com.sona.android.application.sync.PairingSecretMode
import com.sona.android.application.sync.SyncPairingInfo
import com.sona.android.application.sync.SyncPairingPayload
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.decodeSyncPairingToken
import com.sona.android.application.sync.encodeS3SyncPairingToken
import com.sona.android.application.sync.encodeSyncPairingToken
import com.sona.android.application.sync.isEncryptedPairingToken

@Composable
internal fun ImportPairingCodeDialog(
    onDismiss: () -> Unit,
    onApplyPairingToken: ((String) -> SyncPairingPayload?)?,
    onImported: (SyncPairingPayload) -> Unit,
    onJoinWithPairingToken: ((String, String, String?) -> Unit)? = null,
    busy: Boolean = false,
) {
    val context = LocalContext.current
    val clipboard = remember(context) {
        context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
    }
    var pairingTokenInput by remember { mutableStateOf("") }
    var pairingSecretInput by remember { mutableStateOf("") }
    var overrideProviderSecretInput by remember { mutableStateOf("") }
    var pairingTokenError by remember { mutableStateOf<String?>(null) }
    val invalidTokenMessage = stringResource(R.string.sync_invalid_pairing_token)
    val isEncryptedV3 = remember(pairingTokenInput) { isEncryptedPairingToken(pairingTokenInput) }
    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current

    val submitImport = {
        if (isEncryptedV3) {
            if (onJoinWithPairingToken == null) {
                pairingTokenError = invalidTokenMessage
            } else if (pairingSecretInput.isBlank()) {
                pairingTokenError = invalidTokenMessage
            } else {
                onJoinWithPairingToken(
                    pairingTokenInput.trim(),
                    pairingSecretInput,
                    overrideProviderSecretInput.takeIf { it.isNotBlank() },
                )
                onDismiss()
            }
        } else {
            val payload = onApplyPairingToken?.invoke(pairingTokenInput)
                ?: decodeSyncPairingToken(pairingTokenInput)
            if (payload != null) {
                onImported(payload)
                onDismiss()
            } else {
                pairingTokenError = invalidTokenMessage
            }
        }
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.sync_pairing_modal_title)) },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text(
                    text = stringResource(R.string.sync_pairing_modal_desc),
                    style = MaterialTheme.typography.bodySmall,
                )
                OutlinedTextField(
                    value = pairingTokenInput,
                    onValueChange = {
                        pairingTokenInput = it
                        pairingTokenError = null
                    },
                    label = { Text(stringResource(R.string.sync_pairing_token_label)) },
                    placeholder = { Text("sonasync://v3?data=...") },
                    keyboardOptions = KeyboardOptions(
                        keyboardType = KeyboardType.Uri,
                        autoCorrectEnabled = false,
                        imeAction = if (isEncryptedV3) ImeAction.Next else ImeAction.Done,
                    ),
                    keyboardActions = KeyboardActions(
                        onDone = {
                            keyboardController?.hide()
                            focusManager.clearFocus()
                            if (pairingTokenInput.isNotBlank()) submitImport()
                        },
                    ),
                    modifier = Modifier.fillMaxWidth(),
                    maxLines = 4,
                )
                OutlinedButton(
                    onClick = {
                        val clip = clipboard?.primaryClip?.takeIf { it.itemCount > 0 }
                            ?.getItemAt(0)?.coerceToText(context)?.toString()?.trim().orEmpty()
                        if (clip.isNotEmpty()) {
                            pairingTokenInput = clip
                            pairingTokenError = null
                        }
                    },
                ) {
                    Icon(Icons.Rounded.ContentCopy, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.width(4.dp))
                    Text(stringResource(R.string.sync_paste_from_clipboard))
                }
                if (isEncryptedV3) {
                    OutlinedTextField(
                        value = pairingSecretInput,
                        onValueChange = {
                            pairingSecretInput = it
                            pairingTokenError = null
                        },
                        label = { Text(stringResource(R.string.sync_pairing_secret_label)) },
                        visualTransformation = PasswordVisualTransformation(),
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                        keyboardOptions = KeyboardOptions(
                            keyboardType = KeyboardType.Password,
                            autoCorrectEnabled = false,
                            imeAction = ImeAction.Done,
                        ),
                    )
                    OutlinedTextField(
                        value = overrideProviderSecretInput,
                        onValueChange = { overrideProviderSecretInput = it },
                        label = { Text(stringResource(R.string.sync_pairing_override_secret_label)) },
                        visualTransformation = PasswordVisualTransformation(),
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                        keyboardOptions = KeyboardOptions(
                            keyboardType = KeyboardType.Password,
                            autoCorrectEnabled = false,
                            imeAction = ImeAction.Done,
                        ),
                    )
                }
                pairingTokenError?.let { err ->
                    Text(text = err, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Icon(
                        Icons.Rounded.Info,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(16.dp),
                    )
                    Text(
                        text = stringResource(
                            if (isEncryptedV3) R.string.sync_pairing_v3_security_note else R.string.sync_pairing_security_note,
                        ),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        },
        confirmButton = {
            Button(
                onClick = submitImport,
                enabled = !busy && pairingTokenInput.isNotBlank() && (!isEncryptedV3 || pairingSecretInput.isNotBlank()),
            ) {
                Text(
                    stringResource(
                        if (isEncryptedV3) R.string.sync_pairing_join_action else R.string.sync_action_import,
                    ),
                )
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_cancel))
            }
        },
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun PairNewDeviceDialog(
    pairingInfo: SyncPairingInfo?,
    vaultId: String?,
    onGetPairingToken: ((Boolean, String) -> String?)?,
    pairingBundle: PairingBundle? = null,
    busy: Boolean = false,
    onCreatePairingBundle: ((PairingSecretMode, Boolean, String?) -> Unit)? = null,
    onConsumePairingBundle: () -> Unit = {},
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val clipboard = remember(context) {
        context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
    }
    var secretMode by remember { mutableStateOf(PairingSecretMode.PIN) }
    var includeProviderSecret by remember { mutableStateOf(true) }
    var masterPasswordInput by remember { mutableStateOf("") }
    var copiedNotice by remember { mutableStateOf(false) }

    val legacyToken = remember(pairingInfo, vaultId) {
        onGetPairingToken?.invoke(false, "") ?: pairingInfo?.let { info ->
            if (info.providerId == "s3" || info.endpoint != null) {
                val ep = info.endpoint
                val bucket = info.bucket
                val ak = info.accessKeyId
                if (ep != null && bucket != null && ak != null) {
                    encodeS3SyncPairingToken(
                        endpoint = ep,
                        region = info.region ?: "us-east-1",
                        bucket = bucket,
                        remoteRoot = info.remoteRoot ?: "sona",
                        accessKeyId = ak,
                        vaultId = info.vaultId,
                        forcePathStyle = info.forcePathStyle ?: false,
                    )
                } else null
            } else {
                info.serverUrl?.let { s ->
                    encodeSyncPairingToken(
                        serverUrl = s,
                        remoteRoot = info.remoteRoot ?: "Sona",
                        username = info.username ?: "",
                        vaultId = info.vaultId,
                    )
                }
            }
        }.orEmpty()
    }
    val displayedToken = pairingBundle?.token ?: if (onCreatePairingBundle == null) legacyToken else ""
    val qrBitmap = remember(displayedToken) { generateQrImageBitmap(displayedToken) }

    val closeDialog = {
        onConsumePairingBundle()
        onDismiss()
    }

    AlertDialog(
        onDismissRequest = closeDialog,
        title = { Text(stringResource(R.string.sync_pair_device_modal_title)) },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text(
                    text = stringResource(R.string.sync_pair_device_desc),
                    style = MaterialTheme.typography.bodySmall,
                )

                Surface(
                    shape = SonaCardDefaults.SubGroupShape,
                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        if (pairingInfo?.providerId == "s3" || pairingInfo?.endpoint != null) {
                            pairingInfo.endpoint?.let {
                                Text(stringResource(R.string.sync_pair_summary_endpoint, it), style = MaterialTheme.typography.bodySmall)
                            }
                            pairingInfo.bucket?.let {
                                Text(stringResource(R.string.sync_pair_summary_bucket, it), style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.Medium)
                            }
                        } else {
                            pairingInfo?.serverUrl?.let {
                                Text(stringResource(R.string.sync_pair_summary_server, it), style = MaterialTheme.typography.bodySmall)
                            }
                            pairingInfo?.username?.let {
                                Text(stringResource(R.string.sync_pair_summary_username, it), style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.Medium)
                            }
                        }
                        vaultId?.let {
                            Text(stringResource(R.string.sync_pair_summary_vault, it), style = MaterialTheme.typography.bodySmall, fontFamily = FontFamily.Monospace)
                        }
                    }
                }

                if (onCreatePairingBundle != null) {
                    SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                        SegmentedButton(
                            selected = secretMode == PairingSecretMode.PIN,
                            onClick = { secretMode = PairingSecretMode.PIN },
                            enabled = !busy,
                            shape = SegmentedButtonDefaults.itemShape(index = 0, count = 2),
                            contentPadding = SyncSegmentedButtonContentPadding,
                            icon = {},
                        ) {
                            SyncSegmentedButtonLabel(stringResource(R.string.sync_pairing_mode_pin))
                        }
                        SegmentedButton(
                            selected = secretMode == PairingSecretMode.MASTER_PASSWORD,
                            onClick = { secretMode = PairingSecretMode.MASTER_PASSWORD },
                            enabled = !busy,
                            shape = SegmentedButtonDefaults.itemShape(index = 1, count = 2),
                            contentPadding = SyncSegmentedButtonContentPadding,
                            icon = {},
                        ) {
                            SyncSegmentedButtonLabel(stringResource(R.string.sync_pairing_mode_master))
                        }
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Checkbox(
                            checked = includeProviderSecret,
                            onCheckedChange = { includeProviderSecret = it },
                            enabled = !busy,
                        )
                        Text(
                            text = stringResource(R.string.sync_pairing_include_provider_secret),
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }

                    if (secretMode == PairingSecretMode.MASTER_PASSWORD) {
                        OutlinedTextField(
                            value = masterPasswordInput,
                            onValueChange = { masterPasswordInput = it },
                            label = { Text(stringResource(R.string.sync_master_password)) },
                            visualTransformation = PasswordVisualTransformation(),
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }

                    Button(
                        onClick = {
                            copiedNotice = false
                            onCreatePairingBundle(
                                secretMode,
                                includeProviderSecret,
                                if (secretMode == PairingSecretMode.MASTER_PASSWORD) masterPasswordInput else null,
                            )
                        },
                        enabled = !busy && (secretMode == PairingSecretMode.PIN || masterPasswordInput.isNotBlank()),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        if (busy) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(16.dp),
                                strokeWidth = 2.dp,
                                color = MaterialTheme.colorScheme.onPrimary,
                            )
                            Spacer(modifier = Modifier.width(8.dp))
                        }
                        Text(stringResource(R.string.sync_generate_pairing_code_btn))
                    }
                }

                pairingBundle?.pin?.let { pin ->
                    Surface(
                        shape = SonaCardDefaults.SubGroupShape,
                        color = MaterialTheme.colorScheme.primaryContainer,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(
                            modifier = Modifier.padding(12.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Text(
                                text = stringResource(R.string.sync_pairing_pin_label),
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onPrimaryContainer,
                            )
                            Text(
                                text = pin,
                                style = MaterialTheme.typography.headlineMedium,
                                fontFamily = FontFamily.Monospace,
                                fontWeight = FontWeight.Bold,
                                color = MaterialTheme.colorScheme.onPrimaryContainer,
                            )
                        }
                    }
                }

                if (qrBitmap != null) {
                    Box(
                        modifier = Modifier.fillMaxWidth(),
                        contentAlignment = Alignment.Center,
                    ) {
                        Surface(
                            shape = RoundedCornerShape(12.dp),
                            color = MaterialTheme.colorScheme.surface,
                            modifier = Modifier
                                .background(MaterialTheme.colorScheme.surface, RoundedCornerShape(12.dp))
                                .padding(8.dp),
                        ) {
                            Image(
                                bitmap = qrBitmap,
                                contentDescription = stringResource(R.string.sync_pairing_qr_alt),
                                modifier = Modifier.size(180.dp),
                            )
                        }
                    }
                }

                if (displayedToken.isNotBlank()) {
                    OutlinedTextField(
                        value = displayedToken,
                        onValueChange = {},
                        readOnly = true,
                        label = { Text(stringResource(R.string.sync_pairing_token_label)) },
                        modifier = Modifier.fillMaxWidth(),
                        maxLines = 4,
                    )

                    Button(
                        onClick = {
                            copyToClipboard(clipboard, "Sona Pairing Code", displayedToken, sensitive = true)
                            copiedNotice = true
                        },
                    ) {
                        Icon(if (copiedNotice) Icons.Rounded.Check else Icons.Rounded.ContentCopy, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(modifier = Modifier.width(4.dp))
                        Text(stringResource(if (copiedNotice) R.string.sync_copied else R.string.sync_copy_pairing_token))
                    }
                }

                HorizontalDivider()

                Text(stringResource(R.string.sync_pair_step_1), style = MaterialTheme.typography.bodySmall)
                Text(stringResource(R.string.sync_pair_step_2), style = MaterialTheme.typography.bodySmall)
                Text(stringResource(R.string.sync_pair_step_3), style = MaterialTheme.typography.bodySmall)
            }
        },
        confirmButton = {
            TextButton(onClick = closeDialog) {
                Text(stringResource(R.string.action_close))
            }
        },
    )
}

private fun generateQrImageBitmap(content: String, sizePx: Int = 512): ImageBitmap? {
    if (content.isBlank()) return null
    return runCatching {
        val matrix = QRCodeWriter().encode(
            content,
            BarcodeFormat.QR_CODE,
            sizePx,
            sizePx,
            mapOf(EncodeHintType.MARGIN to 1),
        )
        val bitmap = createBitmap(sizePx, sizePx)
        for (x in 0 until sizePx) {
            for (y in 0 until sizePx) {
                bitmap[x, y] = if (matrix.get(x, y)) Color.BLACK else Color.WHITE
            }
        }
        bitmap.asImageBitmap()
    }.getOrNull()
}

@Composable
internal fun MultiVaultSelectionDialog(
    vaults: List<DiscoveredVaultSummary>,
    allowCreateNew: Boolean = true,
    onDismiss: () -> Unit,
    onCreateNew: () -> Unit,
    onJoinSelected: (String) -> Unit,
) {
    var selectedVaultToJoin by remember(vaults) { mutableStateOf(vaults.firstOrNull()?.vaultId ?: "default") }
    var isCreatingNew by remember(vaults, allowCreateNew) { mutableStateOf(false) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.sync_multi_vault_title)) },
        text = {
            Column(
                modifier = Modifier.selectableGroup(),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    text = stringResource(R.string.sync_multi_vault_desc),
                    style = MaterialTheme.typography.bodySmall,
                )

                vaults.forEach { v ->
                    val selected = !isCreatingNew && selectedVaultToJoin == v.vaultId
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(12.dp))
                            .selectable(
                                selected = selected,
                                role = Role.RadioButton,
                                onClick = {
                                    isCreatingNew = false
                                    selectedVaultToJoin = v.vaultId
                                },
                            )
                            .padding(horizontal = 6.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        RadioButton(
                            selected = selected,
                            onClick = null,
                        )
                        Spacer(modifier = Modifier.width(8.dp))
                        Column {
                            Text(v.vaultId, fontWeight = FontWeight.Medium, fontFamily = FontFamily.Monospace)
                            Text(
                                text = stringResource(R.string.sync_preset_value, stringResource(v.preset.labelRes())),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }

                if (allowCreateNew) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(12.dp))
                            .selectable(
                                selected = isCreatingNew,
                                role = Role.RadioButton,
                                onClick = { isCreatingNew = true },
                            )
                            .padding(horizontal = 6.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        RadioButton(
                            selected = isCreatingNew,
                            onClick = null,
                        )
                        Spacer(modifier = Modifier.width(8.dp))
                        Text(stringResource(R.string.sync_create_new_vault_option), fontWeight = FontWeight.Medium)
                    }
                }
            }
        },
        confirmButton = {
            Button(
                onClick = {
                    if (allowCreateNew && isCreatingNew) onCreateNew() else onJoinSelected(selectedVaultToJoin)
                },
            ) {
                Text(stringResource(if (allowCreateNew && isCreatingNew) R.string.sync_create else R.string.sync_join_selected_vault))
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_cancel))
            }
        },
    )
}

@Composable
internal fun DisconnectConfirmDialog(
    onDismiss: () -> Unit,
    onConfirm: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.sync_disconnect)) },
        text = { Text(stringResource(R.string.sync_disconnect_warning)) },
        confirmButton = {
            Button(
                onClick = onConfirm,
                colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error),
            ) {
                Text(stringResource(R.string.sync_disconnect))
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_cancel))
            }
        },
    )
}

@Composable
internal fun ShrinkPresetConfirmDialog(
    targetPreset: SyncPreset,
    onDismiss: () -> Unit,
    onConfirm: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.sync_shrink_title)) },
        text = {
            Text(
                stringResource(
                    R.string.sync_shrink_confirm,
                    stringResource(targetPreset.labelRes()),
                ),
            )
        },
        confirmButton = {
            Button(onClick = onConfirm) {
                Text(stringResource(R.string.sync_apply_preset))
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_cancel))
            }
        },
    )
}
