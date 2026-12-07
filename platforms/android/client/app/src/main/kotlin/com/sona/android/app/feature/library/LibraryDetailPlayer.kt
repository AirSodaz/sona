package com.sona.android.app.feature.library

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Redo
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.rounded.Forward5
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Replay5
import androidx.compose.material.icons.rounded.Save
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.FloatingActionButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.sona.android.app.R
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.liquid.SonaOptionSheet
import com.sona.android.app.ui.liquid.liquidPressFeedback
import com.sona.android.application.media.AudioPlaybackState
import com.sona.android.application.media.AudioPlaybackStatus
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun DetailBottomWorkspaceBar(
    isEditingThis: Boolean,
    hasAudioPlayer: Boolean,
    playbackFlow: Flow<AudioPlaybackState>,
    editor: TranscriptEditorUiState,
    extraBottomPadding: Dp,
    onTogglePlayback: () -> Unit,
    onSeekPlayback: (Long) -> Unit,
    onSkipPlayback: (Long) -> Unit,
    onSetPlaybackSpeed: (Float) -> Unit,
    onUndoEdit: () -> Unit,
    onRedoEdit: () -> Unit,
    onSaveEdit: () -> Unit,
    onDiscardEdit: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val bottomDockInsetsModifier = if (extraBottomPadding > 0.dp) {
        Modifier.padding(bottom = extraBottomPadding)
    } else {
        Modifier.navigationBarsPadding()
    }
    val bottomDockMode = when {
        isEditingThis -> 2
        hasAudioPlayer -> 1
        else -> 0
    }

    AnimatedContent(
        targetState = bottomDockMode,
        transitionSpec = {
            (
                fadeIn(animationSpec = SonaLiquidMotion.effectsFast()) +
                    slideInVertically(
                        initialOffsetY = { it / 4 },
                        animationSpec = SonaLiquidMotion.spatialSnappy(),
                    )
                ) togetherWith (
                fadeOut(animationSpec = SonaLiquidMotion.effectsFast()) +
                    slideOutVertically(
                        targetOffsetY = { it / 4 },
                        animationSpec = SonaLiquidMotion.spatialSnappy(),
                    )
                ) using SizeTransform(clip = false) { _, _ ->
                SonaLiquidMotion.spatialSnappy()
            }
        },
        label = "detailBottomWorkspaceBar",
        modifier = modifier.fillMaxWidth(),
    ) { mode ->
        when (mode) {
            2 -> Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .then(bottomDockInsetsModifier),
            ) {
                if (hasAudioPlayer) {
                    val playback by playbackFlow.collectAsStateWithLifecycle(initialValue = AudioPlaybackState())
                    CompactProofreadAudioBar(
                        state = playback,
                        onToggle = onTogglePlayback,
                        onSkip = onSkipPlayback,
                    )
                }
                DockedEditToolbar(
                    editor = editor,
                    onUndo = onUndoEdit,
                    onRedo = onRedoEdit,
                    onSave = onSaveEdit,
                    onDiscard = onDiscardEdit,
                )
            }

            1 -> {
                val playback by playbackFlow.collectAsStateWithLifecycle(initialValue = AudioPlaybackState())
                DockedAudioPlayer(
                    state = playback,
                    onToggle = onTogglePlayback,
                    onSeek = onSeekPlayback,
                    onSkip = onSkipPlayback,
                    onSetSpeed = onSetPlaybackSpeed,
                    modifier = bottomDockInsetsModifier,
                )
            }

            else -> Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(0.dp),
            )
        }
    }
}

@Composable
private fun CompactProofreadAudioBar(
    state: AudioPlaybackState,
    onToggle: () -> Unit,
    onSkip: (Long) -> Unit,
) {
    val duration = state.durationMillis.coerceAtLeast(0L)
    val position = state.positionMillis.coerceIn(0L, duration.coerceAtLeast(1L))
    Surface(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 6.dp),
        shape = RoundedCornerShape(20.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        tonalElevation = 2.dp,
        border = BorderStroke(
            width = 0.8.dp,
            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f),
        ),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            FilledTonalIconButton(
                onClick = onToggle,
                modifier = Modifier.size(36.dp),
            ) {
                Icon(
                    imageVector = if (state.status == AudioPlaybackStatus.Playing) {
                        Icons.Rounded.Pause
                    } else {
                        Icons.Rounded.PlayArrow
                    },
                    contentDescription = stringResource(
                        if (state.status == AudioPlaybackStatus.Playing) R.string.playback_pause else R.string.playback_play,
                    ),
                    modifier = Modifier.size(18.dp),
                )
            }
            IconButton(onClick = { onSkip(-5_000) }, modifier = Modifier.size(34.dp)) {
                Icon(
                    Icons.Rounded.Replay5,
                    stringResource(R.string.playback_back_five),
                    modifier = Modifier.size(18.dp),
                )
            }
            IconButton(onClick = { onSkip(5_000) }, modifier = Modifier.size(34.dp)) {
                Icon(
                    Icons.Rounded.Forward5,
                    stringResource(R.string.playback_forward_five),
                    modifier = Modifier.size(18.dp),
                )
            }
            Spacer(Modifier.weight(1f))
            Text(
                text = "${formatMediaTime(position)} / ${formatMediaTime(duration)}",
                style = MaterialTheme.typography.labelMedium.copy(
                    fontFeatureSettings = "tnum",
                ),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun DockedAudioPlayer(
    state: AudioPlaybackState,
    onToggle: () -> Unit,
    onSeek: (Long) -> Unit,
    onSkip: (Long) -> Unit,
    onSetSpeed: (Float) -> Unit,
    modifier: Modifier = Modifier,
) {
    val duration = state.durationMillis.coerceAtLeast(0L)
    val position = state.positionMillis.coerceIn(0L, duration.coerceAtLeast(1L))
    val sliderEnabled = duration > 0 && state.status !is AudioPlaybackStatus.Failed
    var speedSheetVisible by rememberSaveable { mutableStateOf(false) }
    var isScrubbing by remember(state.historyId) { mutableStateOf(false) }
    var scrubPositionMs by remember(state.historyId) { mutableLongStateOf(position) }
    var pendingSeekPositionMs by remember(state.historyId) { mutableStateOf<Long?>(null) }
    val pendingSeek = pendingSeekPositionMs
    val displayedPosition = when {
        isScrubbing -> scrubPositionMs
        pendingSeek != null -> pendingSeek
        else -> position
    }

    LaunchedEffect(sliderEnabled) {
        if (!sliderEnabled) {
            isScrubbing = false
            pendingSeekPositionMs = null
        }
    }

    LaunchedEffect(pendingSeekPositionMs) {
        if (pendingSeekPositionMs != null) {
            delay(300L)
            pendingSeekPositionMs = null
        }
    }

    val playInteractionSource = remember { MutableInteractionSource() }

    Surface(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 10.dp),
        shape = RoundedCornerShape(28.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        tonalElevation = 4.dp,
        shadowElevation = 6.dp,
        border = BorderStroke(
            width = 0.8.dp,
            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f),
        ),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 18.dp, vertical = 10.dp),
        ) {
            val playbackDescription = stringResource(
                R.string.playback_position_description,
                formatMediaTime(displayedPosition),
                formatMediaTime(duration),
            )
            Slider(
                value = displayedPosition.toFloat(),
                onValueChange = { value ->
                    isScrubbing = true
                    pendingSeekPositionMs = null
                    scrubPositionMs = value.toLong()
                },
                onValueChangeFinished = {
                    pendingSeekPositionMs = scrubPositionMs
                    isScrubbing = false
                    onSeek(scrubPositionMs)
                },
                valueRange = 0f..duration.coerceAtLeast(1L).toFloat(),
                enabled = sliderEnabled,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(24.dp)
                    .semantics {
                        contentDescription = playbackDescription
                    },
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = "${formatMediaTime(displayedPosition)} / ${formatMediaTime(duration)}",
                    style = MaterialTheme.typography.labelMedium.copy(
                        fontFeatureSettings = "tnum",
                    ),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )

                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(
                        onClick = {
                            pendingSeekPositionMs = null
                            onSkip(-5_000)
                        },
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Replay5,
                            contentDescription = stringResource(R.string.playback_back_five),
                            modifier = Modifier.size(22.dp),
                        )
                    }
                    FloatingActionButton(
                        onClick = onToggle,
                        interactionSource = playInteractionSource,
                        shape = CircleShape,
                        containerColor = MaterialTheme.colorScheme.primary,
                        contentColor = MaterialTheme.colorScheme.onPrimary,
                        modifier = Modifier
                            .size(44.dp)
                            .liquidPressFeedback(
                                interactionSource = playInteractionSource,
                                pressedScale = 0.92f,
                            ),
                        elevation = FloatingActionButtonDefaults.elevation(defaultElevation = 2.dp),
                    ) {
                        Icon(
                            imageVector = if (state.status == AudioPlaybackStatus.Playing) {
                                Icons.Rounded.Pause
                            } else {
                                Icons.Rounded.PlayArrow
                            },
                            contentDescription = stringResource(
                                if (state.status == AudioPlaybackStatus.Playing) {
                                    R.string.playback_pause
                                } else {
                                    R.string.playback_play
                                },
                            ),
                            modifier = Modifier.size(24.dp),
                        )
                    }
                    IconButton(
                        onClick = {
                            pendingSeekPositionMs = null
                            onSkip(5_000)
                        },
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Forward5,
                            contentDescription = stringResource(R.string.playback_forward_five),
                            modifier = Modifier.size(22.dp),
                        )
                    }
                }

                TextButton(onClick = { speedSheetVisible = true }) {
                    Text(
                        text = "${state.speed}x",
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = FontWeight.Bold,
                    )
                }
                if (speedSheetVisible) {
                    val speedOptions = listOf(0.5f, 0.8f, 1f, 1.25f, 1.5f, 2f, 3f).map { speed ->
                        SonaOptionItem(
                            value = speed,
                            label = "${speed}x",
                        )
                    }
                    SonaOptionSheet(
                        title = stringResource(R.string.playback_speed),
                        options = speedOptions,
                        selectedValue = state.speed,
                        onSelect = onSetSpeed,
                        onDismiss = { speedSheetVisible = false },
                    )
                }
            }
            (state.status as? AudioPlaybackStatus.Failed)?.let {
                Text(
                    text = stringResource(R.string.playback_failed),
                    color = MaterialTheme.colorScheme.error,
                    style = MaterialTheme.typography.labelSmall,
                )
            }
        }
    }
}

@Composable
private fun DockedEditToolbar(
    editor: TranscriptEditorUiState,
    onUndo: () -> Unit,
    onRedo: () -> Unit,
    onSave: () -> Unit,
    onDiscard: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 6.dp),
        shape = RoundedCornerShape(24.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHighest,
        tonalElevation = 4.dp,
        border = BorderStroke(
            width = 0.8.dp,
            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f),
        ),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onUndo, enabled = editor.undoAvailable && !editor.saving) {
                    Icon(Icons.AutoMirrored.Rounded.Undo, stringResource(R.string.action_undo))
                }
                IconButton(onClick = onRedo, enabled = editor.redoAvailable && !editor.saving) {
                    Icon(Icons.AutoMirrored.Rounded.Redo, stringResource(R.string.action_redo))
                }
            }

            val statusText = when {
                editor.error != null -> when (editor.error) {
                    TranscriptEditorError.INVALID_EDIT -> stringResource(R.string.transcript_edit_invalid)
                    TranscriptEditorError.SAVE_FAILED -> stringResource(R.string.transcript_edit_save_failed)
                    TranscriptEditorError.STALE_TRANSCRIPT -> stringResource(R.string.transcript_edit_conflict)
                }

                editor.saving -> stringResource(R.string.transcript_auto_save_saving)
                editor.dirty -> stringResource(R.string.transcript_auto_save_unsaved)
                else -> stringResource(R.string.transcript_auto_save_saved)
            }
            val statusColor = if (editor.error != null || editor.dirty) {
                MaterialTheme.colorScheme.error
            } else {
                MaterialTheme.colorScheme.onSurfaceVariant
            }

            Text(
                text = statusText,
                style = MaterialTheme.typography.labelMedium,
                color = statusColor,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier
                    .weight(1f, fill = false)
                    .padding(horizontal = 6.dp),
            )

            Row(verticalAlignment = Alignment.CenterVertically) {
                TextButton(onClick = onDiscard, enabled = !editor.saving) {
                    Text(stringResource(if (editor.dirty) R.string.action_discard else R.string.action_done))
                }
                FilledTonalButton(onClick = onSave, enabled = editor.dirty && !editor.saving) {
                    Icon(Icons.Rounded.Save, null, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(stringResource(R.string.action_save))
                }
            }
        }
    }
}
