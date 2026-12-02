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
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CleaningServices
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.component.InsetGroupedCard

@Composable
internal fun StorageSettingsPane(
    state: GeneralDiagnosticsUiState,
    onShown: () -> Unit,
    onClearTempCaches: () -> Unit,
    onDismissNotice: () -> Unit,
    modifier: Modifier = Modifier,
    extraBottomPadding: Dp = 0.dp,
) {
    val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

    LaunchedEffect(Unit) { onShown() }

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
            state.notice?.let { notice ->
                GeneralNoticeBanner(
                    notice = notice,
                    lastFreedBytes = state.lastFreedBytes,
                    onDismiss = onDismissNotice,
                )
            }

            InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                Column(
                    modifier = Modifier.padding(18.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text(
                        text = stringResource(R.string.general_storage_heading),
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.primary,
                    )
                    val storage = state.storageSummary
                    if (storage == null) {
                        Text(
                            text = stringResource(R.string.general_storage_loading),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    } else {
                        DiagnosticKeyValueRow(
                            label = stringResource(R.string.general_storage_total),
                            value = formatByteSize(storage.totalAppBytes),
                        )
                        DiagnosticKeyValueRow(
                            label = stringResource(R.string.general_storage_recordings),
                            value = formatByteSize(storage.audioBytes),
                        )
                        DiagnosticKeyValueRow(
                            label = stringResource(R.string.general_storage_models),
                            value = formatByteSize(storage.localModelsBytes),
                        )
                        DiagnosticKeyValueRow(
                            label = stringResource(R.string.general_storage_database),
                            value = formatByteSize(storage.databaseBytes),
                        )
                        DiagnosticKeyValueRow(
                            label = stringResource(R.string.general_storage_cache),
                            value = formatByteSize(storage.updateCacheBytes + storage.tempCacheBytes),
                        )
                        DiagnosticKeyValueRow(
                            label = stringResource(R.string.general_storage_free),
                            value = formatByteSize(storage.availableDeviceBytes),
                        )
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.End,
                        ) {
                            FilledTonalButton(
                                onClick = onClearTempCaches,
                                enabled = !state.clearingCache &&
                                    (storage.updateCacheBytes + storage.tempCacheBytes) > 0L,
                                colors = ButtonDefaults.filledTonalButtonColors(),
                            ) {
                                Icon(
                                    Icons.Rounded.CleaningServices,
                                    contentDescription = null,
                                    modifier = Modifier.size(18.dp),
                                )
                                Spacer(Modifier.width(6.dp))
                                Text(stringResource(R.string.general_storage_clear_cache))
                            }
                        }
                    }
                }
            }
        }
    }
}
