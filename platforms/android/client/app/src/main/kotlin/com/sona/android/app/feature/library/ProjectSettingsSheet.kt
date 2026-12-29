package com.sona.android.app.feature.library

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ArrowLeft
import com.composables.icons.lucide.ArrowRight
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Trash2
import com.sona.android.app.R
import com.sona.android.app.ui.component.prismPressHighlight
import com.sona.android.app.ui.liquid.ProvideSonaSurfaceLevel
import com.sona.android.app.ui.liquid.SonaColorPaletteMath
import com.sona.android.app.ui.liquid.SonaColorPaletteSheet
import com.sona.android.app.ui.liquid.SonaSheetSectionLabel
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.app.ui.liquid.SonaSurfaceLevel
import com.sona.android.app.ui.liquid.SonaTagTone
import com.sona.android.app.ui.liquid.SonaTonalTag
import com.sona.android.app.ui.liquid.liquidElasticPress
import com.sona.android.app.ui.liquid.raisedSonaSurfaceColor
import com.sona.android.application.library.ProjectFields
import com.sona.android.application.library.ProjectRecord

@Composable
internal fun LibraryProjectFormSheet(
    title: String,
    project: ProjectRecord? = null,
    projectIndex: Int = -1,
    projectCount: Int = 0,
    confirmText: String,
    confirmEnabled: Boolean,
    onConfirm: (ProjectFields) -> Unit,
    onDismiss: () -> Unit,
    onRequestDelete: (() -> Unit)? = null,
    onMoveEarlier: (() -> Unit)? = null,
    onMoveLater: (() -> Unit)? = null,
) {
    val isEditMode = project != null
    var name by rememberSaveable(project?.id) { mutableStateOf(project?.name.orEmpty()) }
    var description by rememberSaveable(project?.id) { mutableStateOf(project?.description.orEmpty()) }
    // Preserve original icon/color verbatim on edit so untouched desktop-synced values
    // (emojis or lowercase custom hexes) remain untouched via ProjectFields.changesFrom().
    var icon by rememberSaveable(project?.id) {
        mutableStateOf(project?.icon ?: DEFAULT_PROJECT_ICON)
    }
    var color by rememberSaveable(project?.id) {
        mutableStateOf(project?.color ?: DEFAULT_PROJECT_COLOR)
    }
    var colorPaletteSheetVisible by rememberSaveable(project?.id) { mutableStateOf(false) }

    var pendingConfirmFields by remember(project?.id) { mutableStateOf<ProjectFields?>(null) }
    var pendingDeleteAfterDismiss by remember(project?.id) { mutableStateOf<(() -> Unit)?>(null) }

    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current
    val nameFocusRequester = remember { FocusRequester() }
    val haptic = LocalHapticFeedback.current

    val normalizedHex = normalizeProjectColorHex(color)
    val customColorLabel = stringResource(R.string.project_custom_color_description)
    val isPendingDismiss = pendingConfirmFields != null || pendingDeleteAfterDismiss != null
    val canSubmit = confirmEnabled &&
        name.isNotBlank() &&
        !isPendingDismiss

    val hasReorderControls = isEditMode &&
        projectIndex >= 0 &&
        projectCount > 1 &&
        (onMoveEarlier != null || onMoveLater != null)
    val showManageSection = isEditMode && (hasReorderControls || onRequestDelete != null)

    SonaSnapSheet(
        onDismissRequest = {
            keyboardController?.hide()
            val deleteAction = pendingDeleteAfterDismiss
            val fieldsToSave = pendingConfirmFields
            pendingDeleteAfterDismiss = null
            pendingConfirmFields = null
            if (deleteAction != null) {
                onDismiss()
                deleteAction()
            } else if (fieldsToSave != null) {
                onConfirm(fieldsToSave)
                onDismiss()
            } else {
                onDismiss()
            }
        },
        title = title,
        footer = { dismissWithAnimation ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                OutlinedButton(
                    enabled = !isPendingDismiss,
                    onClick = {
                        keyboardController?.hide()
                        focusManager.clearFocus()
                        dismissWithAnimation()
                    },
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(R.string.action_cancel))
                }
                Button(
                    onClick = {
                        if (canSubmit) {
                            keyboardController?.hide()
                            focusManager.clearFocus()
                            pendingConfirmFields = ProjectFields(
                                name = name.trim(),
                                description = description,
                                icon = icon,
                                color = color,
                            )
                            dismissWithAnimation()
                        }
                    },
                    enabled = canSubmit,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Text(confirmText)
                }
            }
        },
    ) { dismissWithAnimation ->
        // Only auto-focus the name field when creating a new project so editing opens
        // with the full preview, appearance picker, and management controls visible.
        LaunchedEffect(isEditMode) {
            if (!isEditMode) {
                nameFocusRequester.requestFocus()
            }
        }

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f, fill = false)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            // 1. Hero Live Preview Card
            ProjectPreviewHeroCard(
                name = name,
                description = description,
                icon = icon,
                colorHex = color,
            )

            // 2. Basic Info Section
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                SonaSheetSectionLabel(title = stringResource(R.string.project_section_details))
                ProjectSectionCard {
                    OutlinedTextField(
                        value = name,
                        onValueChange = { name = it },
                        label = { Text(stringResource(R.string.history_project_name)) },
                        shape = RoundedCornerShape(16.dp),
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(
                            capitalization = KeyboardCapitalization.Sentences,
                            imeAction = ImeAction.Next,
                        ),
                        modifier = Modifier
                            .fillMaxWidth()
                            .focusRequester(nameFocusRequester),
                    )
                    OutlinedTextField(
                        value = description,
                        onValueChange = { description = it },
                        label = { Text(stringResource(R.string.history_project_description)) },
                        shape = RoundedCornerShape(16.dp),
                        minLines = 2,
                        maxLines = 4,
                        keyboardOptions = KeyboardOptions(
                            capitalization = KeyboardCapitalization.Sentences,
                            imeAction = ImeAction.Done,
                        ),
                        keyboardActions = KeyboardActions(
                            onDone = {
                                keyboardController?.hide()
                                focusManager.clearFocus()
                            },
                        ),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }

            // 3. Appearance Section (Tinted 4-Icon Picker + 7 Presets & Custom Palette Entry)
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                SonaSheetSectionLabel(
                    title = stringResource(R.string.project_section_appearance),
                    trailing = {
                        SonaTonalTag(
                            text = normalizedHex,
                            tone = SonaTagTone.Neutral,
                            modifier = Modifier.semantics {
                                contentDescription = "$customColorLabel: $normalizedHex"
                            },
                            leadingIcon = {
                                Box(
                                    modifier = Modifier
                                        .size(10.dp)
                                        .clip(CircleShape)
                                        .background(projectTint(color))
                                        .border(
                                            width = 0.6.dp,
                                            color = MaterialTheme.colorScheme.outlineVariant,
                                            shape = CircleShape,
                                        ),
                                )
                            },
                            onClick = {
                                if (!isPendingDismiss) {
                                    keyboardController?.hide()
                                    focusManager.clearFocus()
                                    colorPaletteSheetVisible = true
                                }
                            },
                        )
                    },
                )
                ProjectSectionCard {
                    Text(
                        text = stringResource(R.string.project_icon_label),
                        style = MaterialTheme.typography.labelMedium,
                        fontWeight = FontWeight.Medium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    ProjectIconSelector(
                        icon = icon,
                        colorHex = color,
                        onIconSelected = { icon = it },
                    )
                    HorizontalDivider(
                        thickness = 0.6.dp,
                        color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f),
                    )
                    Text(
                        text = stringResource(R.string.project_color_label),
                        style = MaterialTheme.typography.labelMedium,
                        fontWeight = FontWeight.Medium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    ProjectColorSelector(
                        colorHex = color,
                        onSelectPreset = {
                            if (!isPendingDismiss) {
                                color = it
                            }
                        },
                        onOpenCustomPalette = {
                            if (!isPendingDismiss) {
                                keyboardController?.hide()
                                focusManager.clearFocus()
                                colorPaletteSheetVisible = true
                            }
                        },
                    )
                }
            }

            // 4. Manage Section (Edit Mode Only: Reorder + Delete)
            if (showManageSection) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    SonaSheetSectionLabel(title = stringResource(R.string.project_section_manage))

                    if (hasReorderControls) {
                        ProjectSectionCard {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(
                                    text = stringResource(R.string.project_order_label),
                                    style = MaterialTheme.typography.bodyMedium,
                                    fontWeight = FontWeight.Medium,
                                    color = MaterialTheme.colorScheme.onSurface,
                                )
                                if (projectIndex >= 0 && projectCount > 0) {
                                    SonaTonalTag(
                                        text = stringResource(
                                            R.string.project_order_position,
                                            projectIndex + 1,
                                            projectCount,
                                        ),
                                        tone = SonaTagTone.Neutral,
                                        tabularNumbers = true,
                                    )
                                }
                            }
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                FilledTonalButton(
                                    onClick = {
                                        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                        onMoveEarlier?.invoke()
                                    },
                                    enabled = !isPendingDismiss && onMoveEarlier != null,
                                    shape = RoundedCornerShape(14.dp),
                                    modifier = Modifier.weight(1f),
                                ) {
                                    Icon(
                                        imageVector = Lucide.ArrowLeft,
                                        contentDescription = null,
                                        modifier = Modifier.size(16.dp),
                                    )
                                    Spacer(Modifier.width(6.dp))
                                    Text(
                                        text = stringResource(R.string.project_move_earlier),
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                FilledTonalButton(
                                    onClick = {
                                        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                        onMoveLater?.invoke()
                                    },
                                    enabled = !isPendingDismiss && onMoveLater != null,
                                    shape = RoundedCornerShape(14.dp),
                                    modifier = Modifier.weight(1f),
                                ) {
                                    Text(
                                        text = stringResource(R.string.project_move_later),
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Spacer(Modifier.width(6.dp))
                                    Icon(
                                        imageVector = Lucide.ArrowRight,
                                        contentDescription = null,
                                        modifier = Modifier.size(16.dp),
                                    )
                                }
                            }
                        }
                    }

                    onRequestDelete?.let { deleteAction ->
                        ProjectDeleteActionCard(
                            enabled = !isPendingDismiss,
                            onClick = {
                                if (!isPendingDismiss) {
                                    keyboardController?.hide()
                                    focusManager.clearFocus()
                                    pendingDeleteAfterDismiss = deleteAction
                                    dismissWithAnimation()
                                }
                            },
                        )
                    }
                }
            }
        }
    }

    if (colorPaletteSheetVisible) {
        SonaColorPaletteSheet(
            title = stringResource(R.string.project_custom_color_title),
            initialColorArgb = parseProjectColorArgb(color),
            onApply = { chosenArgb ->
                color = SonaColorPaletteMath.formatHexRgb(chosenArgb, includeHash = true)
            },
            onDismiss = { colorPaletteSheetVisible = false },
            previewContent = { selectedArgb, _ ->
                val previewHex = SonaColorPaletteMath.formatHexRgb(selectedArgb, includeHash = true)
                ProjectPalettePreviewCard(
                    name = name,
                    icon = icon,
                    colorHex = previewHex,
                )
            },
        )
    }
}

@Composable
private fun ProjectSectionCard(
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(20.dp),
        color = raisedSonaSurfaceColor(),
        tonalElevation = 0.dp,
        shadowElevation = 0.dp,
    ) {
        ProvideSonaSurfaceLevel(level = SonaSurfaceLevel.Card) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                content()
            }
        }
    }
}

@Composable
private fun ProjectPreviewHeroCard(
    name: String,
    description: String,
    icon: String,
    colorHex: String,
) {
    val displayName = name.trim().ifBlank { stringResource(R.string.project_preview_empty_name) }
    val displayDesc = description.trim().ifBlank { stringResource(R.string.project_preview_empty_description) }
    val hasName = name.isNotBlank()
    val hasDesc = description.isNotBlank()

    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(20.dp),
        color = raisedSonaSurfaceColor(),
        border = BorderStroke(
            width = 0.8.dp,
            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.40f),
        ),
    ) {
        ProvideSonaSurfaceLevel(level = SonaSurfaceLevel.Card) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(14.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                ProjectIconBadge(
                    icon = icon,
                    colorHex = colorHex,
                    badgeSize = 48.dp,
                    iconSize = 23.dp,
                    cornerRadius = 15.dp,
                )
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    Text(
                        text = displayName,
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        color = if (hasName) {
                            MaterialTheme.colorScheme.onSurface
                        } else {
                            MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.72f)
                        },
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = displayDesc,
                        style = MaterialTheme.typography.bodySmall,
                        color = if (hasDesc) {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        } else {
                            MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.65f)
                        },
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

@Composable
private fun ProjectPalettePreviewCard(
    name: String,
    icon: String,
    colorHex: String,
) {
    val displayName = name.trim().ifBlank { stringResource(R.string.project_preview_empty_name) }
    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(18.dp),
        color = raisedSonaSurfaceColor(),
        border = BorderStroke(
            width = 0.8.dp,
            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f),
        ),
    ) {
        ProvideSonaSurfaceLevel(level = SonaSurfaceLevel.Card) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                ProjectIconBadge(
                    icon = icon,
                    colorHex = colorHex,
                    badgeSize = 42.dp,
                    iconSize = 20.dp,
                    cornerRadius = 13.dp,
                )
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    Text(
                        text = displayName,
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.onSurface,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = colorHex,
                        style = MaterialTheme.typography.labelMedium,
                        fontFamily = FontFamily.Monospace,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Box(
                    modifier = Modifier
                        .size(28.dp)
                        .clip(CircleShape)
                        .background(projectTint(colorHex))
                        .border(
                            width = 1.dp,
                            color = MaterialTheme.colorScheme.outlineVariant,
                            shape = CircleShape,
                        ),
                )
            }
        }
    }
}

@Composable
private fun ProjectDeleteActionCard(
    enabled: Boolean,
    onClick: () -> Unit,
) {
    val haptic = LocalHapticFeedback.current
    val interactionSource = remember { MutableInteractionSource() }
    val shape = RoundedCornerShape(18.dp)
    val errorColor = MaterialTheme.colorScheme.error
    val containerColor = MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.45f)

    Surface(
        modifier = Modifier
            .fillMaxWidth()
            .liquidElasticPress(enabled = enabled, maxGrowth = 8.dp)
            .clip(shape)
            .clickable(
                enabled = enabled,
                role = Role.Button,
                interactionSource = interactionSource,
                indication = null,
                onClick = {
                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    onClick()
                },
            ),
        shape = shape,
        color = containerColor,
        contentColor = errorColor,
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .prismPressHighlight(
                    interactionSource = interactionSource,
                    enabled = enabled,
                    highlightColor = errorColor.copy(alpha = 0.10f),
                )
                .padding(horizontal = 16.dp, vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Icon(
                imageVector = Lucide.Trash2,
                contentDescription = null,
                tint = errorColor,
                modifier = Modifier.size(20.dp),
            )
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(
                    text = stringResource(R.string.action_delete),
                    style = MaterialTheme.typography.bodyLarge,
                    fontWeight = FontWeight.SemiBold,
                    color = errorColor,
                )
                Text(
                    text = stringResource(R.string.project_delete_action_hint),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onErrorContainer.copy(alpha = 0.85f),
                )
            }
        }
    }
}
