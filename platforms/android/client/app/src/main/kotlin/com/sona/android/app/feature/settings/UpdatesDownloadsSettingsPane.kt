package com.sona.android.app.feature.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SingleLineSwitchRow
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.component.SonaOptionSettingRow
import com.sona.android.app.ui.component.SonaSingleChoiceDialog
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.application.settings.DownloadMirror

@Composable
internal fun UpdatesDownloadsSettingsPane(
    state: GeneralDiagnosticsUiState,
    onAutoCheckUpdatesChanged: (Boolean) -> Unit,
    onWifiOnlyUpdatesChanged: (Boolean) -> Unit,
    onDownloadMirrorChanged: (DownloadMirror) -> Unit,
    onClearIgnoredUpdate: () -> Unit,
    modifier: Modifier = Modifier,
    extraBottomPadding: Dp = 0.dp,
) {
    val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    var mirrorDialogVisible by rememberSaveable { mutableStateOf(false) }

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
                SingleLineSwitchRow(
                    headline = stringResource(R.string.general_auto_check_updates),
                    checked = state.settings.autoCheckUpdates,
                    onCheckedChange = onAutoCheckUpdatesChanged,
                )
                TwoLineItemDivider(startIndent = 18.dp)
                SingleLineSwitchRow(
                    headline = stringResource(R.string.general_wifi_only_updates),
                    checked = state.settings.wifiOnlyUpdates,
                    onCheckedChange = onWifiOnlyUpdatesChanged,
                )
                TwoLineItemDivider(startIndent = 18.dp)
                SonaOptionSettingRow(
                    headline = stringResource(R.string.general_download_mirror),
                    selectedValueText = stringResource(state.settings.downloadMirror.labelRes()),
                    onClick = { mirrorDialogVisible = true },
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

    if (mirrorDialogVisible) {
        val options = DownloadMirror.entries.map { mirror ->
            SonaOptionItem(
                value = mirror,
                label = stringResource(mirror.labelRes()),
                supportingText = stringResource(mirror.descriptionRes()),
            )
        }
        SonaSingleChoiceDialog(
            title = stringResource(R.string.general_download_mirror),
            options = options,
            selectedValue = state.settings.downloadMirror,
            onSelect = onDownloadMirrorChanged,
            onDismiss = { mirrorDialogVisible = false },
        )
    }
}
