package com.sona.android.app.feature.settings.sync

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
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
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.settings.SyncSettingsUiState
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SonaSettingsBadge
import com.sona.android.app.ui.liquid.LiquidSegmentedControl

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SyncLockedSection(
    state: SyncSettingsUiState,
    onUnlock: (String, String) -> Unit,
    onUnlockWithRecovery: (String, String) -> Unit,
    onRequestDisconnect: () -> Unit,
    onUpgradeVault: (String, String) -> Unit = { _, _ -> },
) {
    var unlockMethod by remember { mutableStateOf("password") }
    var providerSecret by remember { mutableStateOf("") }
    var manualProviderSecret by remember(state.hasSavedProviderCredential) {
        mutableStateOf(!state.hasSavedProviderCredential)
    }
    var masterOrRecovery by remember { mutableStateOf("") }
    val isS3 = state.status.providerId == "s3" || state.pairingInfo?.endpoint != null
    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current

    val needsManualProviderSecret = !state.hasSavedProviderCredential || manualProviderSecret
    val canUnlock = !state.busy &&
        (!needsManualProviderSecret || providerSecret.isNotBlank()) &&
        masterOrRecovery.isNotEmpty()
    val submitUnlock = {
        val effectiveProviderSecret = if (needsManualProviderSecret) providerSecret else ""
        if (state.status.upgradeAvailable) {
            onUpgradeVault(effectiveProviderSecret, masterOrRecovery)
        } else if (unlockMethod == "recovery") {
            onUnlockWithRecovery(effectiveProviderSecret, masterOrRecovery)
        } else {
            onUnlock(effectiveProviderSecret, masterOrRecovery)
        }
    }

    Column(modifier = Modifier.fillMaxWidth()) {
        SettingsCategoryHeader(title = stringResource(R.string.sync_locked_title))
        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
            Column(
                modifier = Modifier.padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    SonaSettingsBadge(
                        icon = Icons.Rounded.Lock,
                        containerColor = MaterialTheme.colorScheme.secondaryContainer,
                        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
                    )
                    Column(modifier = Modifier.weight(1f)) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(
                                text = stringResource(R.string.sync_locked_title),
                                style = MaterialTheme.typography.titleMedium,
                                fontWeight = FontWeight.SemiBold,
                            )
                            Surface(
                                shape = RoundedCornerShape(8.dp),
                                color = MaterialTheme.colorScheme.surfaceContainerHigh,
                            ) {
                                Text(
                                    text = providerDisplayLabel(state.status.providerId),
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                                )
                            }
                        }
                        state.status.vaultId?.let { id ->
                            val endpointSummary = state.pairingInfo?.endpoint ?: state.pairingInfo?.serverUrl
                            Text(
                                text = if (endpointSummary.isNullOrBlank()) id else "$id · $endpointSummary",
                                style = MaterialTheme.typography.bodySmall,
                                fontFamily = FontFamily.Monospace,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }

                if (state.status.upgradeAvailable) {
                    Surface(
                        shape = RoundedCornerShape(12.dp),
                        color = MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.45f),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Text(
                                text = stringResource(R.string.sync_v4_upgrade_title),
                                style = MaterialTheme.typography.titleSmall,
                                fontWeight = FontWeight.SemiBold,
                                color = MaterialTheme.colorScheme.onSecondaryContainer,
                            )
                            Text(
                                text = stringResource(
                                    R.string.sync_v4_upgrade_desc,
                                    state.status.protocolVersion ?: 3,
                                ),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSecondaryContainer,
                            )
                        }
                    }
                }

                LiquidSegmentedControl(
                    items = listOf("password", "recovery"),
                    selectedItem = unlockMethod,
                    onItemSelected = { unlockMethod = it },
                    labelProvider = { mode ->
                        stringResource(
                            if (mode == "recovery") {
                                R.string.sync_recovery_key
                            } else {
                                R.string.sync_use_master_password
                            },
                        )
                    },
                    enabled = !state.busy,
                )

                if (needsManualProviderSecret) {
                    SecretField(
                        value = providerSecret,
                        onChange = { providerSecret = it },
                        labelRes = if (isS3) R.string.sync_s3_secret_access_key else R.string.sync_provider_password,
                        enabled = !state.busy,
                        imeAction = ImeAction.Next,
                        keyboardActions = KeyboardActions(
                            onNext = { focusManager.moveFocus(FocusDirection.Down) },
                        ),
                    )
                } else {
                    Surface(
                        shape = RoundedCornerShape(12.dp),
                        color = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.25f),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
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
                                text = stringResource(R.string.sync_provider_secret_saved),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurface,
                                modifier = Modifier.weight(1f),
                            )
                            TextButton(
                                onClick = { manualProviderSecret = true },
                                enabled = !state.busy,
                            ) {
                                Text(stringResource(R.string.sync_change_provider_password_link))
                            }
                        }
                    }
                }

                SecretField(
                    value = masterOrRecovery,
                    onChange = { masterOrRecovery = it },
                    labelRes = if (unlockMethod == "recovery") R.string.sync_recovery_key else R.string.sync_master_password,
                    enabled = !state.busy,
                    monospace = unlockMethod == "recovery",
                    imeAction = ImeAction.Done,
                    keyboardActions = KeyboardActions(
                        onDone = {
                            keyboardController?.hide()
                            focusManager.clearFocus()
                            if (canUnlock) submitUnlock()
                        },
                    ),
                )

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    OutlinedButton(
                        onClick = onRequestDisconnect,
                        enabled = !state.busy,
                        colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error),
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(
                            text = stringResource(R.string.sync_disconnect),
                            maxLines = 1,
                            softWrap = false,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    Button(
                        onClick = submitUnlock,
                        enabled = canUnlock,
                        modifier = Modifier.weight(1f),
                    ) {
                        if (state.busy && state.busyAction in setOf("unlock", "unlockWithRecovery", "upgrade_current_vault")) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(16.dp),
                                strokeWidth = 2.dp,
                                color = MaterialTheme.colorScheme.onPrimary,
                            )
                            Spacer(modifier = Modifier.width(8.dp))
                        }
                        Text(
                            text = stringResource(
                                if (state.status.upgradeAvailable) {
                                    R.string.sync_v4_upgrade_action
                                } else {
                                    R.string.sync_unlock
                                },
                            ),
                            maxLines = 1,
                            softWrap = false,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
    }
}
