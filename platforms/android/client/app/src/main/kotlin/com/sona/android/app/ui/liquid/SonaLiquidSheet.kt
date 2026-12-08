package com.sona.android.app.ui.liquid

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.ModalBottomSheetProperties
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.component.SonaOptionItem
import kotlinx.coroutines.launch

object SonaLiquidSheetDefaults {
    val TopCornerRadius = 28.dp
    val SheetShape = RoundedCornerShape(
        topStart = TopCornerRadius,
        topEnd = TopCornerRadius,
    )
}

@Composable
fun SonaLiquidDragHandle(
    modifier: Modifier = Modifier,
) {
    Box(
        modifier = modifier
            .fillMaxWidth()
            .padding(top = 12.dp, bottom = 6.dp),
        contentAlignment = Alignment.Center,
    ) {
        Surface(
            modifier = Modifier.size(width = 40.dp, height = 4.dp),
            shape = CircleShape,
            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.65f),
        ) {}
    }
}

/**
 * Unified non-glass MD3 fluid bottom sheet supporting animated programmatic dismissal,
 * consistent surface tonal hierarchy, navigation-bar insets, and IME padding.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SonaSnapSheet(
    onDismissRequest: () -> Unit,
    modifier: Modifier = Modifier,
    title: String? = null,
    trailingAction: (@Composable () -> Unit)? = null,
    skipPartiallyExpanded: Boolean = true,
    dismissible: Boolean = true,
    secure: Boolean = false,
    content: @Composable ColumnScope.(dismissWithAnimation: () -> Unit) -> Unit,
) {
    val currentDismissible by rememberUpdatedState(dismissible)
    val currentOnDismissRequest by rememberUpdatedState(onDismissRequest)
    var isDismissing by remember { mutableStateOf(false) }
    val sheetState = rememberModalBottomSheetState(
        skipPartiallyExpanded = skipPartiallyExpanded,
        confirmValueChange = { target -> currentDismissible || isDismissing || target != SheetValue.Hidden },
    )
    val scope = rememberCoroutineScope()
    val dismissWithAnimation: () -> Unit = {
        if (!isDismissing) {
            isDismissing = true
            scope.launch {
                sheetState.hide()
            }.invokeOnCompletion {
                isDismissing = false
                if (!sheetState.isVisible) {
                    currentOnDismissRequest()
                }
            }
        }
    }

    ModalBottomSheet(
        onDismissRequest = { if (currentDismissible || isDismissing) currentOnDismissRequest() },
        sheetState = sheetState,
        properties = ModalBottomSheetProperties(shouldDismissOnBackPress = dismissible),
        shape = SonaLiquidSheetDefaults.SheetShape,
        containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
        contentColor = MaterialTheme.colorScheme.onSurface,
        tonalElevation = 4.dp,
        dragHandle = if (dismissible) {
            { SonaLiquidDragHandle() }
        } else {
            null
        },
        contentWindowInsets = { WindowInsets(0, 0, 0, 0) },
        modifier = modifier,
    ) {
        if (secure) {
            SecureScreenFlagEffect(enabled = true)
        }
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .navigationBarsPadding()
                .imePadding()
                .padding(horizontal = 24.dp)
                .padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            if (!title.isNullOrBlank() || trailingAction != null) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    if (!title.isNullOrBlank()) {
                        Text(
                            text = title,
                            style = MaterialTheme.typography.titleLarge,
                            fontWeight = FontWeight.Bold,
                            modifier = Modifier.weight(1f),
                        )
                    } else {
                        Spacer(Modifier.weight(1f))
                    }
                    trailingAction?.invoke()
                }
            }
            content(dismissWithAnimation)
        }
    }
}

/**
 * Thumb-friendly MD3 fluid option sheet replacing centered single-choice AlertDialogs.
 */
@Composable
fun <T> SonaOptionSheet(
    title: String,
    options: List<SonaOptionItem<T>>,
    selectedValue: T?,
    onSelect: (T) -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    hasSelection: Boolean = true,
) {
    if (options.isEmpty()) {
        LaunchedEffect(Unit) { onDismiss() }
        return
    }

    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = title,
        modifier = modifier,
    ) { dismissWithAnimation ->
        var selectionLocked by remember { mutableStateOf(false) }
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(max = 400.dp)
                .verticalScroll(rememberScrollState())
                .then(if (hasSelection) Modifier.selectableGroup() else Modifier),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            options.forEach { option ->
                val selected = hasSelection && option.value == selectedValue
                val itemEnabled = option.enabled && !selectionLocked
                val optionShape = RoundedCornerShape(18.dp)
                val optionInteraction = remember { MutableInteractionSource() }
                val onOptionClick = {
                    if (!selectionLocked) {
                        selectionLocked = true
                        onSelect(option.value)
                        dismissWithAnimation()
                    }
                }
                val itemModifier = Modifier
                    .fillMaxWidth()
                    .then(
                        if (hasSelection) {
                            Modifier
                                .liquidPressFeedback(
                                    interactionSource = optionInteraction,
                                    enabled = itemEnabled,
                                    pressedScale = 0.985f,
                                )
                                .clip(optionShape)
                                .selectable(
                                    selected = selected,
                                    enabled = itemEnabled,
                                    role = Role.RadioButton,
                                    interactionSource = optionInteraction,
                                    indication = ripple(bounded = true),
                                    onClick = onOptionClick,
                                )
                        } else {
                            Modifier
                        },
                    )
                LiquidPressCard(
                    modifier = itemModifier,
                    onClick = if (hasSelection) null else onOptionClick,
                    enabled = itemEnabled,
                    shape = optionShape,
                    interactionSource = optionInteraction,
                    containerColor = if (selected) {
                        MaterialTheme.colorScheme.primaryContainer
                    } else {
                        MaterialTheme.colorScheme.surfaceContainer
                    },
                    contentColor = if (selected) {
                        MaterialTheme.colorScheme.onPrimaryContainer
                    } else {
                        MaterialTheme.colorScheme.onSurface
                    },
                    border = if (selected) {
                        null
                    } else {
                        BorderStroke(
                            width = 0.8.dp,
                            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f),
                        )
                    },
                    pressedScale = 0.985f,
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .defaultMinSize(minHeight = 52.dp)
                            .padding(horizontal = 16.dp, vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(
                            modifier = Modifier.weight(1f),
                            verticalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            Text(
                                text = option.label,
                                style = MaterialTheme.typography.bodyLarge,
                                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                                color = if (option.enabled) {
                                    if (selected) {
                                        MaterialTheme.colorScheme.onPrimaryContainer
                                    } else {
                                        MaterialTheme.colorScheme.onSurface
                                    }
                                } else {
                                    MaterialTheme.colorScheme.onSurface.copy(alpha = 0.38f)
                                },
                            )
                            if (!option.supportingText.isNullOrBlank()) {
                                Text(
                                    text = option.supportingText,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = if (option.enabled) {
                                        MaterialTheme.colorScheme.onSurfaceVariant
                                    } else {
                                        MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.38f)
                                    },
                                )
                            }
                        }
                        if (selected) {
                            Spacer(Modifier.width(12.dp))
                            Icon(
                                imageVector = Icons.Rounded.Check,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.primary,
                                modifier = Modifier.size(20.dp),
                            )
                        }
                    }
                }
            }
        }
    }
}

/**
 * Thumb-friendly MD3 fluid form sheet with IME handling and optional secondary actions.
 */
@Composable
fun SonaFormSheet(
    title: String,
    value: String,
    onValueChange: (String) -> Unit,
    confirmText: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    label: String? = null,
    confirmEnabled: Boolean = value.isNotBlank(),
    dismissText: String = stringResource(R.string.action_cancel),
    extraContent: (@Composable ColumnScope.(dismissWithAnimation: () -> Unit) -> Unit)? = null,
) {
    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = title,
        modifier = modifier,
    ) { dismissWithAnimation ->
        val focusManager = LocalFocusManager.current
        val keyboardController = LocalSoftwareKeyboardController.current
        val focusRequester = remember { FocusRequester() }
        var submitted by remember { mutableStateOf(false) }

        LaunchedEffect(value) {
            submitted = false
        }

        LaunchedEffect(Unit) {
            focusRequester.requestFocus()
        }

        OutlinedTextField(
            value = value,
            onValueChange = onValueChange,
            label = label?.let { text -> { Text(text) } },
            shape = RoundedCornerShape(16.dp),
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.Sentences,
                imeAction = ImeAction.Done,
            ),
            keyboardActions = KeyboardActions(
                onDone = {
                    keyboardController?.hide()
                    focusManager.clearFocus()
                    if (confirmEnabled && !submitted) {
                        submitted = true
                        onConfirm()
                    }
                },
            ),
            singleLine = true,
            modifier = Modifier
                .fillMaxWidth()
                .focusRequester(focusRequester),
        )

        extraContent?.invoke(this, dismissWithAnimation)

        Spacer(Modifier.height(2.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            OutlinedButton(
                onClick = dismissWithAnimation,
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier.weight(1f),
            ) {
                Text(dismissText)
            }
            Button(
                onClick = {
                    if (!submitted) {
                        submitted = true
                        keyboardController?.hide()
                        focusManager.clearFocus()
                        onConfirm()
                    }
                },
                enabled = confirmEnabled && !submitted,
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier.weight(1f),
            ) {
                Text(confirmText)
            }
        }
    }
}

/**
 * Thumb-friendly MD3 fluid confirmation sheet replacing centered AlertDialogs.
 */
@Composable
fun SonaConfirmSheet(
    title: String,
    message: String,
    confirmText: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    dismissText: String = stringResource(R.string.action_cancel),
    destructive: Boolean = false,
    confirmEnabled: Boolean = true,
) {
    var pendingConfirm by remember { mutableStateOf(false) }
    SonaSnapSheet(
        onDismissRequest = {
            if (pendingConfirm) {
                pendingConfirm = false
                onConfirm()
            } else {
                onDismiss()
            }
        },
        title = title,
        modifier = modifier,
    ) { dismissWithAnimation ->
        Text(
            text = message,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Spacer(Modifier.height(2.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            OutlinedButton(
                onClick = dismissWithAnimation,
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier.weight(1f),
            ) {
                Text(dismissText)
            }
            Button(
                onClick = {
                    if (!pendingConfirm) {
                        pendingConfirm = true
                        dismissWithAnimation()
                    }
                },
                enabled = confirmEnabled,
                colors = if (destructive) {
                    ButtonDefaults.buttonColors(
                        containerColor = MaterialTheme.colorScheme.error,
                        contentColor = MaterialTheme.colorScheme.onError,
                    )
                } else {
                    ButtonDefaults.buttonColors()
                },
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier.weight(1f),
            ) {
                Text(confirmText)
            }
        }
    }
}
