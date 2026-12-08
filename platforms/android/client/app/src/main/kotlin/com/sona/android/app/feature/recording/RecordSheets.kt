package com.sona.android.app.feature.recording

import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.bootstrap.SonaBootstrapUiState
import com.sona.android.app.feature.settings.OnlineModelsUiState
import com.sona.android.app.feature.settings.RecognitionSettingsUiState
import com.sona.android.app.feature.settings.onlineProviderDisplayName
import com.sona.android.app.ui.liquid.LiquidPressCard
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.app.ui.liquid.liquidPressFeedback
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.OnlineAsrProviderIds

internal data class LiveOnlineEngineOption(
    val providerId: String,
    val modelId: String?,
    val modelDisplayName: String?,
    val configured: Boolean,
    val selected: Boolean,
)

internal fun buildLiveOnlineEngineOptions(
    onlineModelsState: OnlineModelsUiState,
    currentSelection: AsrModelSelection?,
): List<LiveOnlineEngineOption> {
    val streamingProviders = onlineModelsState.providers.filter { it.supportsStreaming }
    if (streamingProviders.isEmpty()) {
        val configured =
            OnlineAsrProviderIds.VOLCENGINE_DOUBAO in onlineModelsState.configuredProviderIds
        return listOf(
            LiveOnlineEngineOption(
                providerId = OnlineAsrProviderIds.VOLCENGINE_DOUBAO,
                modelId = null,
                modelDisplayName = null,
                configured = configured,
                selected = currentSelection is AsrModelSelection.Online &&
                    currentSelection.providerId == OnlineAsrProviderIds.VOLCENGINE_DOUBAO,
            ),
        )
    }
    return streamingProviders.flatMap { provider ->
        val configured = provider.id in onlineModelsState.configuredProviderIds
        val config = onlineModelsState.configFor(provider.id)
        val streamingModels = provider.models.filter { it.supports(AsrMode.STREAMING) }
        val addedStreamingModels = config.resolvedAddedModels(provider, configured)
            .mapNotNull { candidateId -> streamingModels.firstOrNull { it.id == candidateId } }
        if (configured && addedStreamingModels.isNotEmpty()) {
            addedStreamingModels.map { model ->
                val isSelected = currentSelection is AsrModelSelection.Online &&
                    currentSelection.providerId == provider.id &&
                    (
                        currentSelection.modelId == model.id ||
                            (
                                currentSelection.modelId.isNullOrBlank() &&
                                    (model.isDefault || addedStreamingModels.size == 1)
                                )
                        )
                LiveOnlineEngineOption(
                    providerId = provider.id,
                    modelId = model.id,
                    modelDisplayName = if (addedStreamingModels.size > 1) model.name else null,
                    configured = true,
                    selected = isSelected,
                )
            }
        } else {
            val activeModelId = (currentSelection as? AsrModelSelection.Online)
                ?.takeIf { it.providerId == provider.id }
                ?.modelId
                ?.takeIf { candidate ->
                    candidate.isNotBlank() &&
                        provider.models.firstOrNull { it.id == candidate }
                            ?.supports(AsrMode.STREAMING) != false
                }
            val configuredModel = config.model?.takeIf { candidate ->
                provider.models.firstOrNull { it.id == candidate }
                    ?.supports(AsrMode.STREAMING) != false
            }
            val fallbackModelId =
                activeModelId ?: configuredModel ?: provider.defaultModelId(AsrMode.STREAMING)
            listOf(
                LiveOnlineEngineOption(
                    providerId = provider.id,
                    modelId = fallbackModelId,
                    modelDisplayName = null,
                    configured = configured,
                    selected = currentSelection is AsrModelSelection.Online &&
                        currentSelection.providerId == provider.id,
                ),
            )
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun LiveEngineSelectorSheet(
    recognitionSettings: RecognitionSettingsUiState,
    onlineModelsState: OnlineModelsUiState,
    onSelectModel: (AsrModelSelection?) -> Unit,
    onOpenRecognitionSettings: () -> Unit,
    onOpenOnlineProvider: (String) -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val localStreamingModels = remember(recognitionSettings.installedModels) {
        recognitionSettings.installedModels.filter { it.supports(AsrMode.STREAMING) }
    }
    val current = recognitionSettings.liveSelection
    val onlineOptions = remember(onlineModelsState, current) {
        buildLiveOnlineEngineOptions(
            onlineModelsState = onlineModelsState,
            currentSelection = current,
        )
    }
    val configureInteraction = remember { MutableInteractionSource() }

    SonaSnapSheet(
        onDismissRequest = onDismiss,
        modifier = modifier,
        title = stringResource(R.string.recognition_live_model),
        skipPartiallyExpanded = true,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .selectableGroup(),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            localStreamingModels.forEach { model ->
                val selection = AsrModelSelection.Local(model.id)
                val selected = current == selection
                EngineOptionRow(
                    title = model.displayName,
                    subtitle = model.config.modelType,
                    selected = selected,
                    onClick = { onSelectModel(selection) },
                )
            }

            onlineOptions.forEach { option ->
                val selection = AsrModelSelection.Online(option.providerId, option.modelId)
                val statusLabel = stringResource(
                    if (option.configured) R.string.credential_configured else R.string.credential_not_configured,
                )
                val providerTitle = onlineProviderDisplayName(option.providerId)
                val title = if (option.modelDisplayName.isNullOrBlank()) {
                    providerTitle
                } else {
                    "$providerTitle · ${option.modelDisplayName}"
                }
                EngineOptionRow(
                    title = title,
                    subtitle = if (option.modelId.isNullOrBlank()) statusLabel else "${option.modelId} · $statusLabel",
                    selected = option.selected,
                    onClick = {
                        if (option.configured) {
                            onSelectModel(selection)
                        } else {
                            onOpenOnlineProvider(option.providerId)
                        }
                    },
                )
            }

            Spacer(Modifier.height(4.dp))
            OutlinedButton(
                onClick = onOpenRecognitionSettings,
                interactionSource = configureInteraction,
                modifier = Modifier
                    .fillMaxWidth()
                    .liquidPressFeedback(configureInteraction, pressedScale = 0.97f),
                shape = RoundedCornerShape(16.dp),
            ) {
                Icon(Icons.Rounded.Settings, null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(8.dp))
                Text(stringResource(R.string.action_configure))
            }
        }
    }
}

@Composable
private fun EngineOptionRow(
    title: String,
    subtitle: String,
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    LiquidPressCard(
        onClick = onClick,
        modifier = modifier.semantics {
            role = Role.RadioButton
            this.selected = selected
        },
        shape = RoundedCornerShape(18.dp),
        containerColor = if (selected) {
            MaterialTheme.colorScheme.primaryContainer
        } else {
            MaterialTheme.colorScheme.surfaceContainerHigh
        },
        pressedScale = 0.98f,
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    title,
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    color = if (selected) {
                        MaterialTheme.colorScheme.onPrimaryContainer
                    } else {
                        MaterialTheme.colorScheme.onSurface
                    },
                )
                Text(
                    subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = if (selected) {
                        MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.8f)
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    },
                )
            }
            if (selected) {
                Icon(
                    imageVector = Icons.Rounded.Check,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onPrimaryContainer,
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun RecordingSetupSheet(
    bootstrapState: SonaBootstrapUiState,
    configurationMissing: Boolean,
    liveSelection: AsrModelSelection?,
    permissionIssue: MicrophonePermissionDecision?,
    onRetryBootstrap: () -> Unit,
    onRetryPermission: () -> Unit,
    onOpenAppSettings: () -> Unit,
    onConfigureCredential: () -> Unit,
    onConfigureRecognition: () -> Unit,
    onSelectEngine: () -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    SonaSnapSheet(
        onDismissRequest = onDismiss,
        modifier = modifier,
        title = stringResource(R.string.record_setup_sheet_title),
        skipPartiallyExpanded = true,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Text(
                text = stringResource(
                    when {
                        permissionIssue == MicrophonePermissionDecision.SHOW_RATIONALE ->
                            R.string.microphone_permission_rationale

                        permissionIssue == MicrophonePermissionDecision.OPEN_APP_SETTINGS ->
                            R.string.microphone_permission_settings

                        configurationMissing -> R.string.record_setup_sheet_body
                        bootstrapState is SonaBootstrapUiState.Error -> R.string.status_error
                        else -> R.string.status_loading
                    },
                ),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

            when {
                permissionIssue == MicrophonePermissionDecision.SHOW_RATIONALE -> {
                    val interaction = remember { MutableInteractionSource() }
                    Button(
                        onClick = onRetryPermission,
                        interactionSource = interaction,
                        modifier = Modifier
                            .fillMaxWidth()
                            .liquidPressFeedback(interaction, pressedScale = 0.97f),
                        shape = RoundedCornerShape(18.dp),
                    ) {
                        Text(stringResource(R.string.action_grant_permission))
                    }
                }

                permissionIssue == MicrophonePermissionDecision.OPEN_APP_SETTINGS -> {
                    val interaction = remember { MutableInteractionSource() }
                    Button(
                        onClick = onOpenAppSettings,
                        interactionSource = interaction,
                        modifier = Modifier
                            .fillMaxWidth()
                            .liquidPressFeedback(interaction, pressedScale = 0.97f),
                        shape = RoundedCornerShape(18.dp),
                    ) {
                        Text(stringResource(R.string.action_open_app_settings))
                    }
                }

                configurationMissing -> {
                    val primaryInteraction = remember { MutableInteractionSource() }
                    val secondaryInteraction = remember { MutableInteractionSource() }
                    Button(
                        onClick = if (liveSelection is AsrModelSelection.Online) {
                            onConfigureCredential
                        } else {
                            onConfigureRecognition
                        },
                        interactionSource = primaryInteraction,
                        modifier = Modifier
                            .fillMaxWidth()
                            .liquidPressFeedback(primaryInteraction, pressedScale = 0.97f),
                        shape = RoundedCornerShape(18.dp),
                    ) {
                        Text(stringResource(R.string.action_configure))
                    }
                    FilledTonalButton(
                        onClick = onSelectEngine,
                        interactionSource = secondaryInteraction,
                        modifier = Modifier
                            .fillMaxWidth()
                            .liquidPressFeedback(secondaryInteraction, pressedScale = 0.97f),
                        shape = RoundedCornerShape(18.dp),
                    ) {
                        Text(stringResource(R.string.recognition_live_model))
                    }
                }

                bootstrapState is SonaBootstrapUiState.Error -> {
                    val interaction = remember { MutableInteractionSource() }
                    Button(
                        onClick = onRetryBootstrap,
                        interactionSource = interaction,
                        modifier = Modifier
                            .fillMaxWidth()
                            .liquidPressFeedback(interaction, pressedScale = 0.97f),
                        shape = RoundedCornerShape(18.dp),
                    ) {
                        Text(stringResource(R.string.action_retry))
                    }
                }
            }
        }
    }
}
