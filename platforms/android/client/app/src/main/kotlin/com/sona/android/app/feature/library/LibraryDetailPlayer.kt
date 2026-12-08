package com.sona.android.app.feature.library

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Redo
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.rounded.Forward5
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Replay5
import androidx.compose.material.icons.rounded.Save
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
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

internal fun computeScrubPositionMillis(
    touchX: Float,
    trackWidthPx: Float,
    durationMillis: Long,
): Long {
    if (trackWidthPx <= 0f || durationMillis <= 0L) return 0L
    val fraction = (touchX / trackWidthPx).coerceIn(0f, 1f)
    return (fraction * durationMillis).toLong()
}

private fun formatPlaybackSpeed(speed: Float): String {
    val asInt = speed.toInt()
    return if (speed == asInt.toFloat()) "${asInt}x" else "${speed}x"
}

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
    fallbackDurationMillis: Long = 0L,
    isPlaybackReady: Boolean = true,
    playerCollapsed: Boolean = false,
    onPlayerCollapsedChanged: (Boolean) -> Unit = {},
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
    val backdropColor = MaterialTheme.colorScheme.background

    AnimatedVisibility(
        visible = bottomDockMode != 0,
        enter = slideInVertically(
            initialOffsetY = { it / 2 },
            animationSpec = SonaLiquidMotion.spatialGentle(),
        ) + fadeIn(
            animationSpec = SonaLiquidMotion.effectsFast(),
        ) + scaleIn(
            initialScale = 0.94f,
            animationSpec = SonaLiquidMotion.spatialGentle(),
        ),
        exit = slideOutVertically(
            targetOffsetY = { it / 2 },
            animationSpec = SonaLiquidMotion.spatialSnappy(),
        ) + fadeOut(
            animationSpec = SonaLiquidMotion.effectsFast(),
        ) + scaleOut(
            targetScale = 0.94f,
            animationSpec = SonaLiquidMotion.spatialSnappy(),
        ),
        modifier = modifier.fillMaxWidth(),
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .background(
                    Brush.verticalGradient(
                        colors = listOf(
                            Color.Transparent,
                            backdropColor.copy(alpha = 0.85f),
                            backdropColor,
                        ),
                    ),
                )
                .then(bottomDockInsetsModifier),
        ) {
            val activeMode = if (isEditingThis) 2 else 1
            AnimatedContent(
                targetState = activeMode,
                transitionSpec = {
                    (
                        fadeIn(animationSpec = SonaLiquidMotion.effectsFast()) +
                            scaleIn(
                                initialScale = 0.96f,
                                animationSpec = SonaLiquidMotion.spatialSnappy(),
                            )
                        ) togetherWith (
                        fadeOut(animationSpec = SonaLiquidMotion.effectsFast()) +
                            scaleOut(
                                targetScale = 0.96f,
                                animationSpec = SonaLiquidMotion.spatialSnappy(),
                            )
                        )
                },
                label = "detailBottomDockMode",
            ) { mode ->
                when (mode) {
                    2 -> Column(modifier = Modifier.fillMaxWidth()) {
                        if (hasAudioPlayer) {
                            ProofreadAudioBarHost(
                                playbackFlow = playbackFlow,
                                fallbackDurationMillis = fallbackDurationMillis,
                                isPlaybackReady = isPlaybackReady,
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

                    else -> {
                        val playback by playbackFlow.collectAsStateWithLifecycle(
                            initialValue = AudioPlaybackState(),
                        )
                        AnimatedContent(
                            targetState = playerCollapsed,
                            transitionSpec = {
                                (
                                    fadeIn(animationSpec = SonaLiquidMotion.effectsFast()) +
                                        scaleIn(
                                            initialScale = 0.96f,
                                            animationSpec = SonaLiquidMotion.spatialSnappy(),
                                        )
                                    ) togetherWith (
                                    fadeOut(animationSpec = SonaLiquidMotion.effectsFast()) +
                                        scaleOut(
                                            targetScale = 0.96f,
                                            animationSpec = SonaLiquidMotion.spatialSnappy(),
                                        )
                                    )
                            },
                            label = "playerCollapsedTransition",
                        ) { collapsed ->
                            if (collapsed) {
                                CollapsedAudioMiniPill(
                                    state = playback,
                                    fallbackDurationMillis = fallbackDurationMillis,
                                    isPlaybackReady = isPlaybackReady,
                                    onToggle = onTogglePlayback,
                                    onExpand = { onPlayerCollapsedChanged(false) },
                                )
                            } else {
                                DockedAudioPlayer(
                                    state = playback,
                                    fallbackDurationMillis = fallbackDurationMillis,
                                    isPlaybackReady = isPlaybackReady,
                                    onToggle = onTogglePlayback,
                                    onSeek = onSeekPlayback,
                                    onSkip = onSkipPlayback,
                                    onSetSpeed = onSetPlaybackSpeed,
                                    onCollapse = { onPlayerCollapsedChanged(true) },
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ProofreadAudioBarHost(
    playbackFlow: Flow<AudioPlaybackState>,
    fallbackDurationMillis: Long,
    isPlaybackReady: Boolean,
    onToggle: () -> Unit,
    onSkip: (Long) -> Unit,
) {
    val playback by playbackFlow.collectAsStateWithLifecycle(
        initialValue = AudioPlaybackState(),
    )
    CompactProofreadAudioBar(
        state = playback,
        fallbackDurationMillis = fallbackDurationMillis,
        isPlaybackReady = isPlaybackReady,
        onToggle = onToggle,
        onSkip = onSkip,
    )
}

@Composable
private fun CompactProofreadAudioBar(
    state: AudioPlaybackState,
    fallbackDurationMillis: Long,
    isPlaybackReady: Boolean,
    onToggle: () -> Unit,
    onSkip: (Long) -> Unit,
    modifier: Modifier = Modifier,
) {
    val effectiveDuration = if (state.durationMillis > 0L) {
        state.durationMillis
    } else {
        fallbackDurationMillis.coerceAtLeast(0L)
    }
    val position = state.positionMillis.coerceIn(0L, effectiveDuration.coerceAtLeast(1L))
    val isPlaying = state.status == AudioPlaybackStatus.Playing
    val controlsEnabled = isPlaybackReady && state.status !is AudioPlaybackStatus.Failed
    val toggleInteraction = remember { MutableInteractionSource() }
    val cornerRadius by animateDpAsState(
        targetValue = if (isPlaying) 12.dp else 18.dp,
        animationSpec = SonaLiquidMotion.spatialExpressive(),
        label = "compactPlayButtonShape",
    )

    Surface(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 6.dp),
        shape = RoundedCornerShape(22.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        tonalElevation = 2.dp,
        border = BorderStroke(
            width = 0.8.dp,
            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.32f),
        ),
    ) {
        Column(modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp, vertical = 7.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Surface(
                    onClick = onToggle,
                    enabled = controlsEnabled,
                    interactionSource = toggleInteraction,
                    shape = RoundedCornerShape(cornerRadius),
                    color = MaterialTheme.colorScheme.primaryContainer,
                    contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                    modifier = Modifier
                        .size(36.dp)
                        .liquidPressFeedback(
                            interactionSource = toggleInteraction,
                            enabled = controlsEnabled,
                            pressedScale = 0.92f,
                        ),
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Icon(
                            imageVector = if (isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                            contentDescription = stringResource(
                                if (isPlaying) R.string.playback_pause else R.string.playback_play,
                            ),
                            modifier = Modifier.size(18.dp),
                        )
                    }
                }
                IconButton(
                    onClick = { onSkip(-5_000) },
                    enabled = controlsEnabled,
                    modifier = Modifier.size(34.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Replay5,
                        contentDescription = stringResource(R.string.playback_back_five),
                        modifier = Modifier.size(18.dp),
                    )
                }
                IconButton(
                    onClick = { onSkip(5_000) },
                    enabled = controlsEnabled,
                    modifier = Modifier.size(34.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Forward5,
                        contentDescription = stringResource(R.string.playback_forward_five),
                        modifier = Modifier.size(18.dp),
                    )
                }
                Spacer(Modifier.weight(1f))
                Text(
                    text = "${formatMediaTime(position)} / ${formatMediaTime(effectiveDuration)}",
                    style = MaterialTheme.typography.labelMedium.copy(
                        fontFeatureSettings = "tnum",
                    ),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            if (effectiveDuration > 0L) {
                val fraction = (position.toFloat() / effectiveDuration.toFloat()).coerceIn(0f, 1f)
                LinearProgressIndicator(
                    progress = { fraction },
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(3.dp)
                        .clip(RoundedCornerShape(bottomStart = 22.dp, bottomEnd = 22.dp)),
                )
            }
        }
    }
}

@Composable
private fun CollapsedAudioMiniPill(
    state: AudioPlaybackState,
    fallbackDurationMillis: Long,
    isPlaybackReady: Boolean,
    onToggle: () -> Unit,
    onExpand: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val effectiveDuration = if (state.durationMillis > 0L) {
        state.durationMillis
    } else {
        fallbackDurationMillis.coerceAtLeast(0L)
    }
    val position = state.positionMillis.coerceIn(0L, effectiveDuration.coerceAtLeast(1L))
    val playbackReady = isPlaybackReady &&
        state.status != AudioPlaybackStatus.Idle &&
        state.status != AudioPlaybackStatus.Preparing &&
        state.status !is AudioPlaybackStatus.Failed
    val controlsEnabled = playbackReady
    val isPlaying = state.status == AudioPlaybackStatus.Playing
    val playInteraction = remember { MutableInteractionSource() }
    val cornerRadius by animateDpAsState(
        targetValue = if (isPlaying) 12.dp else 18.dp,
        animationSpec = SonaLiquidMotion.spatialExpressive(),
        label = "collapsedMiniPlayShape",
    )

    Surface(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 8.dp),
        shape = RoundedCornerShape(24.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        tonalElevation = 3.dp,
        shadowElevation = 3.dp,
        border = BorderStroke(
            width = 0.8.dp,
            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.30f),
        ),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clickable(
                    role = Role.Button,
                    onClickLabel = stringResource(R.string.playback_expand_player),
                    onClick = onExpand,
                ),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 6.dp, end = 12.dp, top = 4.dp, bottom = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Box(
                    modifier = Modifier
                        .size(48.dp)
                        .clickable(
                            interactionSource = playInteraction,
                            indication = null,
                            enabled = controlsEnabled,
                            role = Role.Button,
                            onClickLabel = stringResource(
                                if (isPlaying) R.string.playback_pause else R.string.playback_play,
                            ),
                            onClick = onToggle,
                        )
                        .liquidPressFeedback(
                            interactionSource = playInteraction,
                            enabled = controlsEnabled,
                            pressedScale = 0.91f,
                        ),
                    contentAlignment = Alignment.Center,
                ) {
                    Surface(
                        shape = RoundedCornerShape(cornerRadius),
                        color = MaterialTheme.colorScheme.primary,
                        contentColor = MaterialTheme.colorScheme.onPrimary,
                        modifier = Modifier.size(36.dp),
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            if (!playbackReady && state.status !is AudioPlaybackStatus.Failed) {
                                CircularProgressIndicator(
                                    modifier = Modifier.size(16.dp),
                                    strokeWidth = 2.dp,
                                    color = MaterialTheme.colorScheme.onPrimary,
                                )
                            } else {
                                Icon(
                                    imageVector = if (isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                                    contentDescription = stringResource(
                                        if (isPlaying) R.string.playback_pause else R.string.playback_play,
                                    ),
                                    modifier = Modifier.size(20.dp),
                                )
                            }
                        }
                    }
                }

                Text(
                    text = "${formatMediaTime(position)} / ${formatMediaTime(effectiveDuration)}",
                    style = MaterialTheme.typography.labelLarge.copy(fontFeatureSettings = "tnum"),
                    fontWeight = FontWeight.Medium,
                    color = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.weight(1f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )

                Text(
                    text = formatPlaybackSpeed(state.speed),
                    style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )

                Icon(
                    imageVector = Icons.Rounded.KeyboardArrowUp,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(22.dp),
                )
            }

            if (effectiveDuration > 0L) {
                val fraction = (position.toFloat() / effectiveDuration.toFloat()).coerceIn(0f, 1f)
                LinearProgressIndicator(
                    progress = { fraction },
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(2.5.dp)
                        .clip(RoundedCornerShape(bottomStart = 24.dp, bottomEnd = 24.dp)),
                )
            }
        }
    }
}

@Composable
private fun DockedAudioPlayer(
    state: AudioPlaybackState,
    fallbackDurationMillis: Long,
    isPlaybackReady: Boolean,
    onToggle: () -> Unit,
    onSeek: (Long) -> Unit,
    onSkip: (Long) -> Unit,
    onSetSpeed: (Float) -> Unit,
    onCollapse: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val effectiveDuration = if (state.durationMillis > 0L) {
        state.durationMillis
    } else {
        fallbackDurationMillis.coerceAtLeast(0L)
    }
    val position = state.positionMillis.coerceIn(0L, effectiveDuration.coerceAtLeast(1L))
    val playbackReady = isPlaybackReady &&
        state.status != AudioPlaybackStatus.Idle &&
        state.status != AudioPlaybackStatus.Preparing &&
        state.status !is AudioPlaybackStatus.Failed
    val controlsEnabled = playbackReady
    val sliderEnabled = controlsEnabled && effectiveDuration > 0L
    val isPlaying = state.status == AudioPlaybackStatus.Playing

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

    val playInteraction = remember { MutableInteractionSource() }
    val replayInteraction = remember { MutableInteractionSource() }
    val forwardInteraction = remember { MutableInteractionSource() }
    val speedInteraction = remember { MutableInteractionSource() }
    val playCornerRadius by animateDpAsState(
        targetValue = if (isPlaying) 16.dp else 25.dp,
        animationSpec = SonaLiquidMotion.spatialExpressive(),
        label = "dockedPlayShape",
    )

    Surface(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 10.dp),
        shape = RoundedCornerShape(28.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        tonalElevation = 3.dp,
        shadowElevation = 3.dp,
        border = BorderStroke(
            width = 0.8.dp,
            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.30f),
        ),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 18.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            val playbackDescription = stringResource(
                R.string.playback_position_description,
                formatMediaTime(displayedPosition),
                formatMediaTime(effectiveDuration),
            )
            LiquidAudioScrubBar(
                displayedPositionMillis = displayedPosition,
                bufferedPositionMillis = state.bufferedPositionMillis,
                durationMillis = effectiveDuration,
                enabled = sliderEnabled,
                isScrubbing = isScrubbing,
                contentDescription = playbackDescription,
                onScrubChange = { nextPos ->
                    isScrubbing = true
                    pendingSeekPositionMs = null
                    scrubPositionMs = nextPos
                },
                onScrubFinished = { finalPos ->
                    pendingSeekPositionMs = finalPos
                    isScrubbing = false
                    onSeek(finalPos)
                },
                onScrubCancelled = {
                    isScrubbing = false
                },
            )

            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = formatMediaTime(displayedPosition),
                    style = MaterialTheme.typography.labelSmall.copy(fontFeatureSettings = "tnum"),
                    color = if (isScrubbing) {
                        MaterialTheme.colorScheme.primary
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    },
                    fontWeight = if (isScrubbing) FontWeight.SemiBold else FontWeight.Normal,
                )
                if (!playbackReady && state.status !is AudioPlaybackStatus.Failed) {
                    Text(
                        text = stringResource(R.string.playback_preparing),
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Text(
                    text = formatMediaTime(effectiveDuration),
                    style = MaterialTheme.typography.labelSmall.copy(fontFeatureSettings = "tnum"),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Box(
                    modifier = Modifier.widthIn(min = 60.dp),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    Surface(
                        onClick = { speedSheetVisible = true },
                        enabled = controlsEnabled,
                        interactionSource = speedInteraction,
                        shape = RoundedCornerShape(14.dp),
                        color = MaterialTheme.colorScheme.surfaceContainerHighest,
                        contentColor = MaterialTheme.colorScheme.onSurface,
                        modifier = Modifier.liquidPressFeedback(
                            interactionSource = speedInteraction,
                            enabled = controlsEnabled,
                            pressedScale = 0.93f,
                        ),
                    ) {
                        Text(
                            text = formatPlaybackSpeed(state.speed),
                            style = MaterialTheme.typography.labelLarge.copy(fontFeatureSettings = "tnum"),
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                        )
                    }
                }

                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    IconButton(
                        onClick = {
                            pendingSeekPositionMs = null
                            onSkip(-5_000)
                        },
                        enabled = controlsEnabled,
                        interactionSource = replayInteraction,
                        modifier = Modifier
                            .defaultMinSize(minWidth = 48.dp, minHeight = 48.dp)
                            .liquidPressFeedback(
                                interactionSource = replayInteraction,
                                enabled = controlsEnabled,
                                pressedScale = 0.90f,
                            ),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Replay5,
                            contentDescription = stringResource(R.string.playback_back_five),
                            modifier = Modifier.size(22.dp),
                        )
                    }

                    Surface(
                        onClick = onToggle,
                        enabled = controlsEnabled,
                        interactionSource = playInteraction,
                        shape = RoundedCornerShape(playCornerRadius),
                        color = MaterialTheme.colorScheme.primary,
                        contentColor = MaterialTheme.colorScheme.onPrimary,
                        modifier = Modifier
                            .size(50.dp)
                            .liquidPressFeedback(
                                interactionSource = playInteraction,
                                enabled = controlsEnabled,
                                pressedScale = 0.91f,
                            ),
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            if (!playbackReady && state.status !is AudioPlaybackStatus.Failed) {
                                CircularProgressIndicator(
                                    modifier = Modifier.size(20.dp),
                                    strokeWidth = 2.2.dp,
                                    color = MaterialTheme.colorScheme.onPrimary,
                                )
                            } else {
                                AnimatedContent(
                                    targetState = isPlaying,
                                    transitionSpec = {
                                        (
                                            fadeIn(SonaLiquidMotion.effectsFast()) +
                                                scaleIn(
                                                    initialScale = 0.8f,
                                                    animationSpec = SonaLiquidMotion.spatialSnappy(),
                                                )
                                            ) togetherWith (
                                            fadeOut(SonaLiquidMotion.effectsFast()) +
                                                scaleOut(
                                                    targetScale = 0.8f,
                                                    animationSpec = SonaLiquidMotion.spatialSnappy(),
                                                )
                                            )
                                    },
                                    label = "playPauseIcon",
                                ) { playing ->
                                    Icon(
                                        imageVector = if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                                        contentDescription = stringResource(
                                            if (playing) R.string.playback_pause else R.string.playback_play,
                                        ),
                                        modifier = Modifier.size(26.dp),
                                    )
                                }
                            }
                        }
                    }

                    IconButton(
                        onClick = {
                            pendingSeekPositionMs = null
                            onSkip(5_000)
                        },
                        enabled = controlsEnabled,
                        interactionSource = forwardInteraction,
                        modifier = Modifier
                            .defaultMinSize(minWidth = 48.dp, minHeight = 48.dp)
                            .liquidPressFeedback(
                                interactionSource = forwardInteraction,
                                enabled = controlsEnabled,
                                pressedScale = 0.90f,
                            ),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Forward5,
                            contentDescription = stringResource(R.string.playback_forward_five),
                            modifier = Modifier.size(22.dp),
                        )
                    }
                }

                Box(
                    modifier = Modifier.widthIn(min = 60.dp),
                    contentAlignment = Alignment.CenterEnd,
                ) {
                    IconButton(
                        onClick = onCollapse,
                        modifier = Modifier.defaultMinSize(minWidth = 48.dp, minHeight = 48.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.KeyboardArrowDown,
                            contentDescription = stringResource(R.string.playback_collapse_player),
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(22.dp),
                        )
                    }
                }
            }

            if (speedSheetVisible) {
                val speedOptions = listOf(0.5f, 0.8f, 1f, 1.25f, 1.5f, 2f, 3f).map { speed ->
                    SonaOptionItem(
                        value = speed,
                        label = formatPlaybackSpeed(speed),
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
private fun LiquidAudioScrubBar(
    displayedPositionMillis: Long,
    bufferedPositionMillis: Long,
    durationMillis: Long,
    enabled: Boolean,
    isScrubbing: Boolean,
    contentDescription: String,
    onScrubChange: (Long) -> Unit,
    onScrubFinished: (Long) -> Unit,
    onScrubCancelled: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val haptic = LocalHapticFeedback.current
    val latestDurationMillis by rememberUpdatedState(durationMillis)
    val latestOnScrubChange by rememberUpdatedState(onScrubChange)
    val latestOnScrubFinished by rememberUpdatedState(onScrubFinished)
    val latestOnScrubCancelled by rememberUpdatedState(onScrubCancelled)
    var trackWidthPx by remember { mutableFloatStateOf(0f) }
    val trackHeight by animateDpAsState(
        targetValue = if (isScrubbing) 8.dp else 4.dp,
        animationSpec = SonaLiquidMotion.spatialSnappy(),
        label = "scrubTrackHeight",
    )
    val thumbRadius by animateDpAsState(
        targetValue = when {
            !enabled -> 0.dp
            isScrubbing -> 9.dp
            else -> 6.dp
        },
        animationSpec = SonaLiquidMotion.spatialSnappy(),
        label = "scrubThumbRadius",
    )

    val safeDuration = durationMillis.coerceAtLeast(1L).toFloat()
    val progressFraction = if (durationMillis > 0L) {
        (displayedPositionMillis.toFloat() / safeDuration).coerceIn(0f, 1f)
    } else {
        0f
    }
    val bufferedFraction = if (durationMillis > 0L) {
        (bufferedPositionMillis.toFloat() / safeDuration).coerceIn(0f, 1f)
    } else {
        0f
    }

    val inactiveTrackColor = MaterialTheme.colorScheme.surfaceContainerHighest
    val bufferedTrackColor = MaterialTheme.colorScheme.primary.copy(alpha = 0.22f)
    val activeTrackColor = if (enabled) {
        MaterialTheme.colorScheme.primary
    } else {
        MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.35f)
    }
    val thumbColor = MaterialTheme.colorScheme.primary

    Canvas(
        modifier = modifier
            .fillMaxWidth()
            .height(28.dp)
            .onSizeChanged { trackWidthPx = it.width.toFloat() }
            .semantics {
                this.contentDescription = contentDescription
                this.progressBarRangeInfo = ProgressBarRangeInfo(
                    current = displayedPositionMillis.toFloat(),
                    range = 0f..durationMillis.coerceAtLeast(0L).toFloat(),
                )
                setProgress { targetValue ->
                    val maxDuration = latestDurationMillis
                    if (!enabled || maxDuration <= 0L) return@setProgress false
                    val clamped = targetValue.toLong().coerceIn(0L, maxDuration)
                    latestOnScrubFinished(clamped)
                    true
                }
            }
            .pointerInput(enabled) {
                if (!enabled) return@pointerInput
                awaitEachGesture {
                    val activeDuration = latestDurationMillis
                    if (activeDuration <= 0L) return@awaitEachGesture
                    val down = awaitFirstDown(requireUnconsumed = false)
                    if (trackWidthPx <= 0f) return@awaitEachGesture
                    var currentPos = computeScrubPositionMillis(down.position.x, trackWidthPx, activeDuration)
                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    latestOnScrubChange(currentPos)
                    down.consume()
                    var finished = false
                    try {
                        while (true) {
                            val event = awaitPointerEvent()
                            val change = event.changes.firstOrNull { it.id == down.id } ?: break
                            val updatedDuration = latestDurationMillis
                            if (updatedDuration <= 0L) break
                            if (!change.pressed) {
                                change.consume()
                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                latestOnScrubFinished(currentPos.coerceIn(0L, updatedDuration))
                                finished = true
                                return@awaitEachGesture
                            }
                            currentPos = computeScrubPositionMillis(change.position.x, trackWidthPx, updatedDuration)
                            latestOnScrubChange(currentPos)
                            change.consume()
                        }
                    } finally {
                        if (!finished) {
                            latestOnScrubCancelled()
                        }
                    }
                }
            },
    ) {
        val barHeightPx = trackHeight.toPx()
        val radiusPx = barHeightPx / 2f
        val centerY = size.height / 2f
        val topY = centerY - barHeightPx / 2f

        drawRoundRect(
            color = inactiveTrackColor,
            topLeft = Offset(0f, topY),
            size = Size(size.width, barHeightPx),
            cornerRadius = CornerRadius(radiusPx, radiusPx),
        )

        if (bufferedFraction > progressFraction) {
            drawRoundRect(
                color = bufferedTrackColor,
                topLeft = Offset(0f, topY),
                size = Size(size.width * bufferedFraction, barHeightPx),
                cornerRadius = CornerRadius(radiusPx, radiusPx),
            )
        }

        val activeWidth = (size.width * progressFraction).coerceIn(0f, size.width)
        if (activeWidth > 0f) {
            drawRoundRect(
                color = activeTrackColor,
                topLeft = Offset(0f, topY),
                size = Size(activeWidth, barHeightPx),
                cornerRadius = CornerRadius(radiusPx, radiusPx),
            )
        }

        val thumbPx = thumbRadius.toPx()
        if (thumbPx > 0.5f) {
            val thumbCenterX = activeWidth.coerceIn(thumbPx, (size.width - thumbPx).coerceAtLeast(thumbPx))
            drawCircle(
                color = thumbColor,
                radius = thumbPx,
                center = Offset(thumbCenterX, centerY),
            )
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
