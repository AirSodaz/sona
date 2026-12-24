package com.sona.android.app.feature.settings

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.component.SonaSwitch
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.component.rememberSonaListHorizontalPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import com.sona.android.app.ui.liquid.LiquidChip
import com.sona.android.app.ui.liquid.SonaConfirmSheet
import com.sona.android.app.ui.liquid.SonaSheetSectionLabel
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.app.ui.liquid.SonaTagTone
import com.sona.android.app.ui.liquid.SonaTonalTag
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AsrSelectionSlot
import com.sona.android.application.recording.CredentialStatus
import com.sona.android.application.recording.OnlineAsrProviderConfig
import com.sona.android.application.recording.OnlineAsrProviderDescriptor
import com.sona.android.application.recording.OnlineAsrProviderIds
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.CircleAlert
import com.composables.icons.lucide.Eye
import com.composables.icons.lucide.EyeOff
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Save
import com.composables.icons.lucide.Trash2
import com.composables.icons.lucide.Zap
import com.sona.android.app.feature.settings.localmodels.resolveDownloadErrorText
import com.sona.android.app.ui.component.SonaIcons
import com.sona.android.application.speaker.SpeakerModelKind
import com.sona.android.application.speaker.SpeakerScenario
import com.sona.android.application.speaker.effectiveSpeakerEmbeddingModelId

@Composable
internal fun OnlineModelsSettingsPane(
    state: OnlineModelsUiState,
    recognitionState: RecognitionSettingsUiState,
    requestCloudCredentialFocus: Boolean,
    onCloudCredentialFocusConsumed: () -> Unit,
    onOpenProvider: (String) -> Unit,
    onApiKeyInputChanged: (String) -> Unit,
    onSaveApiKey: (String) -> Unit,
    onClearApiKey: (String) -> Unit,
    onUpdateProviderField: (String, String, String) -> Unit,
    onSetModelAdded: (String, String, Boolean) -> Unit,
    onTestModelConnection: (String, String) -> Unit,
    onSelectModel: (AsrSelectionSlot, AsrModelSelection?) -> Unit,
    modifier: Modifier = Modifier,
    onSelectBatchEmbeddingModel: (String) -> Unit = {},
    onDownloadSpeakerModel: (String) -> Unit = {},
    onPauseDownload: (String) -> Unit = {},
    onValidateSpeakerModel: (String) -> Unit = {},
    onDeleteSpeakerModel: (String) -> Unit = {},
    onConfirmMeteredDownload: () -> Unit = {},
    onDismissMeteredDownloadDialogs: () -> Unit = {},
    onOpenSpeakerProfiles: () -> Unit = {},
    extraBottomPadding: Dp = 0.dp,
) {
    val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    var activeSheetProviderId by rememberSaveable { mutableStateOf<String?>(null) }

    LaunchedEffect(requestCloudCredentialFocus, state.providers) {
        if (requestCloudCredentialFocus && state.providers.isNotEmpty()) {
            val targetId = state.selectedProviderId
            onOpenProvider(targetId)
            activeSheetProviderId = targetId
        }
    }

    val configuredProviders = remember(state.providers, state.configuredProviderIds) {
        state.providers.filter { it.id in state.configuredProviderIds }
    }
    val otherProviders = remember(state.providers, state.configuredProviderIds) {
        state.providers.filterNot { it.id in state.configuredProviderIds }
    }

    val horizontalInset = rememberSonaListHorizontalPadding()
    Box(modifier = modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
                .align(Alignment.TopCenter)
                .widthIn(max = 720.dp)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(
                    start = horizontalInset,
                    end = horizontalInset,
                    top = 12.dp,
                    bottom = maxOf(navBarBottom + 16.dp, extraBottomPadding + 12.dp),
                ),
            verticalArrangement = Arrangement.spacedBy(SonaCardDefaults.SectionGap),
        ) {
            if (state.catalogLoading && state.providers.isEmpty()) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(vertical = 32.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    CircularProgressIndicator()
                }
            } else {
                if (configuredProviders.isNotEmpty()) {
                    Column {
                        SettingsCategoryHeader(
                            title = stringResource(R.string.online_providers_configured_heading),
                        )
                        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                            configuredProviders.forEachIndexed { index, provider ->
                                OnlineProviderRow(
                                    provider = provider,
                                    isConfigured = true,
                                    config = state.configFor(provider.id),
                                    onClick = {
                                        onOpenProvider(provider.id)
                                        activeSheetProviderId = provider.id
                                    },
                                )
                                if (index < configuredProviders.lastIndex) {
                                    TwoLineItemDivider()
                                }
                            }
                        }
                    }
                }

                if (otherProviders.isNotEmpty()) {
                    Column {
                        SettingsCategoryHeader(
                            title = stringResource(
                                if (configuredProviders.isNotEmpty()) {
                                    R.string.online_providers_more_heading
                                } else {
                                    R.string.online_providers_all_heading
                                },
                            ),
                        )
                        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                            otherProviders.forEachIndexed { index, provider ->
                                OnlineProviderRow(
                                    provider = provider,
                                    isConfigured = false,
                                    config = state.configFor(provider.id),
                                    onClick = {
                                        onOpenProvider(provider.id)
                                        activeSheetProviderId = provider.id
                                    },
                                )
                                if (index < otherProviders.lastIndex) {
                                    TwoLineItemDivider()
                                }
                            }
                        }
                    }
                }

                if (recognitionState.speakerCatalogModels.isNotEmpty() || recognitionState.installedSpeakerModels.isNotEmpty()) {
                    var embPickerOpen by remember { mutableStateOf(false) }
                    var pendingDeleteSpeakerId by remember { mutableStateOf<String?>(null) }
                    val installedById = remember(recognitionState.installedSpeakerModels) {
                        recognitionState.installedSpeakerModels.associateBy { it.id }
                    }
                    val embOptions = remember(recognitionState.speakerCatalogModels) {
                        recognitionState.speakerCatalogModels.filter { it.kind == SpeakerModelKind.EMBEDDING }
                    }
                    val selectedEmbId = remember(
                        recognitionState.speakerConfig,
                        recognitionState.installedSpeakerModels,
                    ) {
                        effectiveSpeakerEmbeddingModelId(
                            config = recognitionState.speakerConfig,
                            scenario = SpeakerScenario.BATCH,
                            installedModels = recognitionState.installedSpeakerModels,
                        )
                    }
                    val embLabel = selectedEmbId.takeIf { it.isNotEmpty() }?.let { id ->
                        embOptions.firstOrNull { it.id == id }?.name ?: installedById[id]?.name ?: id
                    } ?: stringResource(R.string.speaker_model_none_selected)
                    val embFailures = remember(embOptions, recognitionState.downloadManager.failedByModelId) {
                        embOptions.mapNotNull { recognitionState.downloadManager.failedByModelId[it.id] }
                    }
                    Column {
                        SettingsCategoryHeader(title = stringResource(R.string.speaker_cloud_voiceprint_header))
                        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                            SingleLineSettingRow(
                                headline = stringResource(R.string.speaker_embedding_model_label),
                                trailingValue = embLabel,
                                onClick = { embPickerOpen = true },
                            )
                            embFailures.forEach { failure ->
                                TwoLineItemDivider()
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(horizontal = 16.dp, vertical = 10.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Text(
                                        text = "${failure.displayName}: ${resolveDownloadErrorText(failure)}",
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.error,
                                        modifier = Modifier.weight(1f),
                                    )
                                    if (failure.canRetry) {
                                        TextButton(onClick = { onDownloadSpeakerModel(failure.modelId) }) {
                                            Text(stringResource(R.string.action_retry))
                                        }
                                    }
                                }
                            }
                            TwoLineItemDivider()
                            SingleLineSettingRow(
                                headline = stringResource(R.string.speaker_profiles_heading),
                                trailingValue = pluralStringResource(
                                    R.plurals.speaker_profiles_manage_count,
                                    recognitionState.speakerProfileCount,
                                    recognitionState.speakerProfileCount,
                                ),
                                onClick = onOpenSpeakerProfiles,
                            )
                        }
                    }
                    if (embPickerOpen) {
                        SpeakerModelPickerSheet(
                            title = stringResource(R.string.speaker_embedding_model_label),
                            options = embOptions,
                            installedById = installedById,
                            selectedModelId = selectedEmbId,
                            downloadManager = recognitionState.downloadManager,
                            onSelectModel = onSelectBatchEmbeddingModel,
                            onDownloadModel = onDownloadSpeakerModel,
                            onPauseDownload = onPauseDownload,
                            onRequestDeleteModel = { pendingDeleteSpeakerId = it },
                            onDismiss = { embPickerOpen = false },
                            validationByModelId = recognitionState.validationByModelId,
                            validatingModelIds = recognitionState.validatingModelIds,
                            deletingModelIds = recognitionState.deletingModelIds,
                            onValidateModel = onValidateSpeakerModel,
                        )
                    }
                    pendingDeleteSpeakerId?.let { modelId ->
                        val name = embOptions.firstOrNull { it.id == modelId }?.name
                            ?: installedById[modelId]?.name
                            ?: modelId
                        SonaConfirmSheet(
                            title = stringResource(R.string.speaker_model_delete_title),
                            message = stringResource(R.string.speaker_model_delete_body, name),
                            confirmText = stringResource(R.string.action_delete),
                            destructive = true,
                            onConfirm = {
                                pendingDeleteSpeakerId = null
                                onDeleteSpeakerModel(modelId)
                            },
                            onDismiss = { pendingDeleteSpeakerId = null },
                        )
                    }
                }
            }
        }
    }

    recognitionState.pendingMeteredDownloadModelId?.let { modelId ->
        val modelName = recognitionState.speakerCatalogModels.firstOrNull { it.id == modelId }?.name
            ?: recognitionState.catalogModels.firstOrNull { it.id == modelId }?.displayName
            ?: modelId
        var pendingConfirm by remember(modelId) { mutableStateOf(false) }
        SonaSnapSheet(
            onDismissRequest = {
                if (pendingConfirm) {
                    pendingConfirm = false
                    onConfirmMeteredDownload()
                } else {
                    onDismissMeteredDownloadDialogs()
                }
            },
            title = stringResource(R.string.network_metered_confirm_title),
            footer = { dismissWithAnimation ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    OutlinedButton(
                        onClick = dismissWithAnimation,
                        shape = RoundedCornerShape(16.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(stringResource(R.string.action_cancel))
                    }
                    Button(
                        onClick = {
                            pendingConfirm = true
                            dismissWithAnimation()
                        },
                        shape = RoundedCornerShape(16.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(stringResource(R.string.action_download_model))
                    }
                }
            },
        ) {
            Text(
                text = stringResource(R.string.network_metered_confirm_model_message, modelName),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }

    if (recognitionState.meteredDownloadBlocked) {
        SonaSnapSheet(
            onDismissRequest = onDismissMeteredDownloadDialogs,
            title = stringResource(R.string.network_metered_blocked_title),
            footer = { dismissWithAnimation ->
                Button(
                    onClick = dismissWithAnimation,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(stringResource(R.string.action_dismiss))
                }
            },
        ) {
            Text(
                text = stringResource(R.string.network_metered_blocked_message),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }

    val sheetProvider = activeSheetProviderId?.let { state.providerById(it) }
    if (sheetProvider != null) {
        val uriHandler = LocalUriHandler.current
        SonaSnapSheet(
            onDismissRequest = {
                activeSheetProviderId = null
                if (requestCloudCredentialFocus) {
                    onCloudCredentialFocusConsumed()
                }
            },
            title = onlineProviderDisplayName(sheetProvider.id),
            trailingAction = sheetProvider.consoleUrl?.takeIf { it.isNotBlank() }?.let { url ->
                {
                    TextButton(onClick = { runCatching { uriHandler.openUri(url) } }) {
                        Text(stringResource(R.string.online_provider_get_api_key))
                        Spacer(Modifier.width(4.dp))
                        Icon(
                            imageVector = SonaIcons.OpenInNew,
                            contentDescription = null,
                            modifier = Modifier.size(16.dp),
                        )
                    }
                }
            },
        ) {
            OnlineProviderConfigSheetContent(
                provider = sheetProvider,
                state = state,
                recognitionState = recognitionState,
                requestApiKeyFocus = requestCloudCredentialFocus && sheetProvider.id == state.selectedProviderId,
                onFocusConsumed = onCloudCredentialFocusConsumed,
                onApiKeyInputChanged = onApiKeyInputChanged,
                onSaveApiKey = { onSaveApiKey(sheetProvider.id) },
                onClearApiKey = { onClearApiKey(sheetProvider.id) },
                onUpdateProviderField = onUpdateProviderField,
                onSetModelAdded = onSetModelAdded,
                onTestModelConnection = onTestModelConnection,
                onSelectModel = onSelectModel,
            )
        }
    }
}

@Composable
private fun OnlineProviderRow(
    provider: OnlineAsrProviderDescriptor,
    isConfigured: Boolean,
    config: OnlineAsrProviderConfig,
    onClick: () -> Unit,
) {
    val enabledCount = config.resolvedAddedModels(provider, isConfigured).size
    val statusText = when {
        !isConfigured -> stringResource(R.string.online_provider_status_unconfigured)
        enabledCount > 0 -> pluralStringResource(
            R.plurals.online_provider_status_enabled_count,
            enabledCount,
            enabledCount,
        )
        else -> stringResource(R.string.online_provider_status_configured)
    }
    SingleLineSettingRow(
        headline = onlineProviderDisplayName(provider.id),
        trailingValue = statusText,
        onClick = onClick,
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun OnlineProviderConfigSheetContent(
    provider: OnlineAsrProviderDescriptor,
    state: OnlineModelsUiState,
    recognitionState: RecognitionSettingsUiState,
    requestApiKeyFocus: Boolean,
    onFocusConsumed: () -> Unit,
    onApiKeyInputChanged: (String) -> Unit,
    onSaveApiKey: () -> Unit,
    onClearApiKey: () -> Unit,
    onUpdateProviderField: (String, String, String) -> Unit,
    onSetModelAdded: (String, String, Boolean) -> Unit,
    onTestModelConnection: (String, String) -> Unit,
    onSelectModel: (AsrSelectionSlot, AsrModelSelection?) -> Unit,
) {
    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current
    val apiKeyFocusRequester = remember { FocusRequester() }
    var apiKeyVisible by remember { mutableStateOf(false) }
    var apiKeyFieldPlaced by remember { mutableStateOf(false) }

    val hasApiKey = provider.id in state.configuredProviderIds
    val config = state.configFor(provider.id)
    val addedIds = config.resolvedAddedModels(provider, hasApiKey).toSet()

    LaunchedEffect(requestApiKeyFocus, apiKeyFieldPlaced, state.operationInProgress) {
        if (requestApiKeyFocus && apiKeyFieldPlaced && !state.operationInProgress) {
            apiKeyFocusRequester.requestFocus()
            keyboardController?.show()
            onFocusConsumed()
        }
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {

        // Credentials & Endpoint Config
        InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
            Column(
                modifier = Modifier.padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                SonaSheetSectionLabel(
                    title = stringResource(R.string.credential_api_key),
                    trailing = {
                        SonaTonalTag(
                            text = stringResource(
                                if (hasApiKey) R.string.credential_configured else R.string.credential_not_configured,
                            ),
                            tone = if (hasApiKey) SonaTagTone.Primary else SonaTagTone.Error,
                        )
                    },
                )

                OutlinedTextField(
                    value = state.apiKeyInput,
                    onValueChange = onApiKeyInputChanged,
                    enabled = !state.operationInProgress,
                    modifier = Modifier
                        .fillMaxWidth()
                        .focusRequester(apiKeyFocusRequester)
                        .onGloballyPositioned { apiKeyFieldPlaced = true },
                    label = {
                        Text(
                            stringResource(
                                if (hasApiKey && state.apiKeyInput.isBlank()) {
                                    R.string.llm_api_key_stored
                                } else {
                                    R.string.credential_api_key
                                },
                            ),
                        )
                    },
                    singleLine = true,
                    shape = MaterialTheme.shapes.medium,
                    keyboardOptions = KeyboardOptions(
                        keyboardType = KeyboardType.Password,
                        autoCorrectEnabled = false,
                        imeAction = ImeAction.Done,
                    ),
                    keyboardActions = KeyboardActions(
                        onDone = {
                            keyboardController?.hide()
                            focusManager.clearFocus()
                            if (state.apiKeyInput.isNotBlank() && !state.operationInProgress) {
                                onSaveApiKey()
                            }
                        },
                    ),
                    visualTransformation = if (apiKeyVisible) {
                        VisualTransformation.None
                    } else {
                        PasswordVisualTransformation()
                    },
                    trailingIcon = {
                        IconButton(onClick = { apiKeyVisible = !apiKeyVisible }) {
                            Icon(
                                imageVector = if (apiKeyVisible) {
                                    Lucide.EyeOff
                                } else {
                                    Lucide.Eye
                                },
                                contentDescription = stringResource(
                                    if (apiKeyVisible) {
                                        R.string.action_hide_credential
                                    } else {
                                        R.string.action_show_credential
                                    },
                                ),
                            )
                        }
                    },
                )

                if (state.operationFailed) {
                    Text(
                        text = stringResource(R.string.credential_operation_failed),
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (state.operationInProgress) {
                        CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                        Spacer(Modifier.width(4.dp))
                    }
                    if (hasApiKey) {
                        OutlinedButton(
                            onClick = onClearApiKey,
                            enabled = !state.operationInProgress,
                            colors = ButtonDefaults.outlinedButtonColors(
                                contentColor = MaterialTheme.colorScheme.error,
                            ),
                            border = BorderStroke(1.dp, MaterialTheme.colorScheme.error.copy(alpha = 0.5f)),
                            shape = MaterialTheme.shapes.medium,
                        ) {
                            Icon(
                                imageVector = Lucide.Trash2,
                                contentDescription = null,
                                modifier = Modifier.size(18.dp),
                            )
                            Spacer(Modifier.width(6.dp))
                            Text(stringResource(R.string.action_clear_credential))
                        }
                    }
                    Button(
                        onClick = onSaveApiKey,
                        enabled = state.apiKeyInput.isNotBlank() && !state.operationInProgress,
                        shape = MaterialTheme.shapes.medium,
                    ) {
                        Icon(
                            imageVector = Lucide.Save,
                            contentDescription = null,
                            modifier = Modifier.size(18.dp),
                        )
                        Spacer(Modifier.width(6.dp))
                        Text(stringResource(R.string.action_save_credential))
                    }
                }

                // Dynamic non-secret fields (synced via AppConfig)
                val editableFields = provider.fields.filter {
                    it.name != "apiKey" && it.name != "model"
                }
                editableFields.forEach { field ->
                    val currentValue = config.fieldValue(field.name, provider)
                    var draftValue by remember(provider.id, field.name, currentValue) {
                        mutableStateOf(currentValue)
                    }
                    OutlinedTextField(
                        value = draftValue,
                        onValueChange = { draftValue = it },
                        label = { Text(onlineFieldLabel(field.name)) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                        keyboardOptions = KeyboardOptions(
                            autoCorrectEnabled = false,
                            imeAction = ImeAction.Done,
                        ),
                        keyboardActions = KeyboardActions(
                            onDone = {
                                keyboardController?.hide()
                                focusManager.clearFocus()
                                onUpdateProviderField(provider.id, field.name, draftValue)
                            },
                        ),
                        trailingIcon = if (draftValue.trim() != currentValue.trim()) {
                            {
                                IconButton(
                                    onClick = {
                                        keyboardController?.hide()
                                        focusManager.clearFocus()
                                        onUpdateProviderField(provider.id, field.name, draftValue)
                                    },
                                ) {
                                    Icon(
                                        imageVector = Lucide.Check,
                                        contentDescription = stringResource(R.string.action_save),
                                    )
                                }
                            }
                        } else null,
                    )
                }
            }
        }

        // Supported Models
        if (provider.models.isNotEmpty()) {
            SonaSheetSectionLabel(
                title = stringResource(R.string.online_provider_models_heading),
                modifier = Modifier.padding(horizontal = 4.dp),
            )

            provider.models.forEach { model ->
                val isAdded = model.id in addedIds
                val testKey = "${provider.id}::${model.id}"
                val testState = state.testStates[testKey]
                val isLiveDefault = isOnlineModelSelected(
                    selection = recognitionState.liveSelection,
                    providerId = provider.id,
                    modelId = model.id,
                    isDefaultModel = model.isDefault,
                )
                val isBatchDefault = isOnlineModelSelected(
                    selection = recognitionState.batchSelection,
                    providerId = provider.id,
                    modelId = model.id,
                    isDefaultModel = model.isDefault,
                )

                InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(16.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(
                                modifier = Modifier.weight(1f),
                                verticalArrangement = Arrangement.spacedBy(4.dp),
                            ) {
                                Text(
                                    text = model.name,
                                    style = MaterialTheme.typography.titleSmall,
                                    fontWeight = FontWeight.SemiBold,
                                )
                                FlowRow(
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    verticalArrangement = Arrangement.spacedBy(4.dp),
                                ) {
                                    if (model.supports(AsrMode.STREAMING)) {
                                        ModeTagChip(stringResource(R.string.model_mode_live))
                                    }
                                    if (model.supports(AsrMode.BATCH)) {
                                        ModeTagChip(stringResource(R.string.model_mode_batch))
                                    }
                                    model.tags.take(2).forEach { tag ->
                                        ModeTagChip(tag)
                                    }
                                }
                            }

                            val canTestConnection = OnlineAsrProviderIds.supportsConnectionTest(provider.id)
                            if (canTestConnection) {
                                IconButton(
                                    onClick = { onTestModelConnection(provider.id, model.id) },
                                    enabled = (hasApiKey || state.apiKeyInput.isNotBlank()) &&
                                        testState !is OnlineModelTestState.Testing,
                                ) {
                                    when (testState) {
                                        OnlineModelTestState.Testing -> CircularProgressIndicator(
                                            modifier = Modifier.size(18.dp),
                                            strokeWidth = 2.dp,
                                        )
                                        is OnlineModelTestState.Success -> Icon(
                                            imageVector = Lucide.Check,
                                            contentDescription = null,
                                            tint = MaterialTheme.colorScheme.primary,
                                        )
                                        is OnlineModelTestState.Error -> Icon(
                                            imageVector = Lucide.CircleAlert,
                                            contentDescription = null,
                                            tint = MaterialTheme.colorScheme.error,
                                        )
                                        null -> Icon(
                                            imageVector = Lucide.Zap,
                                            contentDescription = stringResource(R.string.online_model_test_connection),
                                        )
                                    }
                                }

                                Spacer(Modifier.width(4.dp))
                            }

                            SonaSwitch(
                                checked = isAdded,
                                enabled = hasApiKey,
                                onCheckedChange = { checked ->
                                    onSetModelAdded(provider.id, model.id, checked)
                                },
                            )
                        }

                        if (OnlineAsrProviderIds.supportsConnectionTest(provider.id)) {
                            when (testState) {
                                is OnlineModelTestState.Success -> {
                                    Text(
                                        text = stringResource(
                                            R.string.online_model_test_success,
                                            testState.latencyMs,
                                        ),
                                        style = MaterialTheme.typography.labelMedium,
                                        color = MaterialTheme.colorScheme.primary,
                                    )
                                }
                                is OnlineModelTestState.Error -> {
                                    val errorRes = when (testState.category) {
                                        OnlineModelTestFailureCategory.MISSING_CREDENTIAL ->
                                            R.string.online_model_test_error_missing_credential
                                        OnlineModelTestFailureCategory.AUTHENTICATION ->
                                            R.string.online_model_test_error_auth
                                        OnlineModelTestFailureCategory.NETWORK ->
                                            R.string.online_model_test_error_network
                                        OnlineModelTestFailureCategory.CONFIGURATION ->
                                            R.string.online_model_test_error_config
                                        OnlineModelTestFailureCategory.UNKNOWN ->
                                            R.string.online_model_test_failed
                                    }
                                    Text(
                                        text = stringResource(errorRes),
                                        style = MaterialTheme.typography.labelMedium,
                                        color = MaterialTheme.colorScheme.error,
                                    )
                                }
                                else -> Unit
                            }
                        }

                        if (isAdded && hasApiKey) {
                            FlowRow(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalArrangement = Arrangement.spacedBy(4.dp),
                            ) {
                                if (model.supports(AsrMode.STREAMING) && provider.supportsStreaming) {
                                    LiquidChip(
                                        label = stringResource(
                                            if (isLiveDefault) R.string.model_default_live_active
                                            else R.string.model_set_default_live,
                                        ),
                                        selected = isLiveDefault,
                                        onClick = {
                                            onSelectModel(
                                                AsrSelectionSlot.LIVE,
                                                if (isLiveDefault) null else AsrModelSelection.Online(provider.id, model.id),
                                            )
                                        },
                                        leadingIcon = if (isLiveDefault) {
                                            {
                                                Icon(
                                                    Lucide.Check,
                                                    contentDescription = null,
                                                    modifier = Modifier.size(16.dp),
                                                )
                                            }
                                        } else null,
                                        role = Role.Checkbox,
                                    )
                                }
                                if (model.supports(AsrMode.BATCH) && provider.supportsBatch) {
                                    LiquidChip(
                                        label = stringResource(
                                            if (isBatchDefault) R.string.model_default_batch_active
                                            else R.string.model_set_default_batch,
                                        ),
                                        selected = isBatchDefault,
                                        onClick = {
                                            onSelectModel(
                                                AsrSelectionSlot.BATCH,
                                                if (isBatchDefault) null else AsrModelSelection.Online(provider.id, model.id),
                                            )
                                        },
                                        leadingIcon = if (isBatchDefault) {
                                            {
                                                Icon(
                                                    Lucide.Check,
                                                    contentDescription = null,
                                                    modifier = Modifier.size(16.dp),
                                                )
                                            }
                                        } else null,
                                        role = Role.Checkbox,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
        Spacer(Modifier.height(8.dp))
    }
}

@Composable
private fun ModeTagChip(label: String) {
    SonaTonalTag(
        text = label,
        tone = SonaTagTone.Secondary,
        compact = true,
    )
}

private fun isOnlineModelSelected(
    selection: AsrModelSelection?,
    providerId: String,
    modelId: String,
    isDefaultModel: Boolean,
): Boolean {
    val online = selection as? AsrModelSelection.Online ?: return false
    if (online.providerId != providerId) return false
    return online.modelId == modelId || (online.modelId.isNullOrBlank() && isDefaultModel)
}

@Composable
private fun onlineFieldLabel(fieldName: String): String = when (fieldName) {
    "batchEndpoint", "endpoint" -> stringResource(R.string.online_field_endpoint)
    "streamingEndpoint" -> stringResource(R.string.online_field_streaming_endpoint)
    "batchResourceId" -> stringResource(R.string.online_field_batch_resource_id)
    "streamingResourceId" -> stringResource(R.string.online_field_streaming_resource_id)
    "region" -> stringResource(R.string.online_field_region)
    "cluster" -> stringResource(R.string.online_field_cluster)
    "appId" -> stringResource(R.string.online_field_app_id)
    "projectId" -> stringResource(R.string.online_field_project_id)
    else -> stringResource(R.string.online_field_custom_param)
}

@Composable
internal fun onlineProviderDisplayName(providerId: String): String = when (OnlineAsrProviderIds.normalizeLegacyId(providerId) ?: providerId) {
    OnlineAsrProviderIds.VOLCENGINE_DOUBAO -> stringResource(R.string.batch_provider_volcengine_doubao)
    OnlineAsrProviderIds.GROQ_WHISPER -> stringResource(R.string.batch_provider_groq_whisper)
    OnlineAsrProviderIds.MISTRAL_VOXTRAL -> stringResource(R.string.batch_provider_mistral_voxtral)
    "openai-whisper" -> "OpenAI Whisper"
    "deepgram" -> "Deepgram"
    "assemblyai" -> "AssemblyAI"
    "elevenlabs" -> "ElevenLabs"
    "azure-speech" -> "Azure Speech"
    "google-gemini" -> "Google Gemini"
    "xai" -> "xAI Audio"
    "gladia" -> "Gladia"
    "revai" -> "Rev.ai"
    "fal-whisper" -> "FAL AI Whisper"
    else -> providerId
}
