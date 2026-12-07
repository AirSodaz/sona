package com.sona.android.app.feature.recording

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.sona.android.app.R
import com.sona.android.app.ui.component.SonaWaveform
import com.sona.android.app.ui.component.WaveformVisualMode
import com.sona.android.app.ui.component.toWaveformVisualMode
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.liquid.liquidPressFeedback
import com.sona.android.app.ui.theme.LocalSonaRecordingColor
import com.sona.android.app.ui.theme.LocalSonaSemanticColors
import com.sona.android.application.recording.AudioEnergyBands
import com.sona.android.application.recording.LiveRecordingState
import kotlinx.coroutines.flow.Flow

internal enum class RecordControlDeckMode {
    IDLE,
    BUSY,
    RECORDING,
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun RecordControlDeck(
    state: LiveRecordingState,
    audioBandsFlow: Flow<AudioEnergyBands>,
    bootstrapReady: Boolean,
    onStart: () -> Unit,
    onPause: () -> Unit,
    onResume: () -> Unit,
    onStop: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val presentation = remember(state) { state.toRecordingPresentation() }
    val deckMode = when {
        state is LiveRecordingState.Preparing || state is LiveRecordingState.Stopping ->
            RecordControlDeckMode.BUSY

        state is LiveRecordingState.Recording ->
            RecordControlDeckMode.RECORDING

        else ->
            RecordControlDeckMode.IDLE
    }
    val isPaused = (state as? LiveRecordingState.Recording)?.isPaused == true
    val recordingColor = LocalSonaRecordingColor.current
    val waveMode = remember(state) { state.toWaveformVisualMode() }

    Box(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 20.dp, vertical = 12.dp)
            .height(52.dp),
        contentAlignment = Alignment.Center,
    ) {
        AnimatedContent(
            targetState = deckMode,
            transitionSpec = {
                (
                    fadeIn(animationSpec = SonaLiquidMotion.effectsFast()) +
                        scaleIn(
                            initialScale = 0.94f,
                            animationSpec = SonaLiquidMotion.spatialSnappy(),
                        )
                    ) togetherWith (
                    fadeOut(animationSpec = SonaLiquidMotion.effectsFast()) +
                        scaleOut(
                            targetScale = 0.94f,
                            animationSpec = SonaLiquidMotion.spatialSnappy(),
                        )
                    )
            },
            label = "recordControlDeckMode",
        ) { mode ->
            when (mode) {
                RecordControlDeckMode.BUSY -> {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.2.dp)
                        Text(
                            text = stringResource(
                                if (state is LiveRecordingState.Preparing) {
                                    R.string.recording_preparing
                                } else {
                                    R.string.recording_stopping
                                },
                            ),
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.SemiBold,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                        )
                    }
                }

                RecordControlDeckMode.RECORDING -> {
                    val pauseInteraction = remember { MutableInteractionSource() }
                    val stopInteraction = remember { MutableInteractionSource() }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        RecordWaveformLeaf(
                            audioBandsFlow = audioBandsFlow,
                            visualMode = waveMode,
                            modifier = Modifier.weight(1f),
                        )

                        FilledTonalIconButton(
                            onClick = { if (isPaused) onResume() else onPause() },
                            interactionSource = pauseInteraction,
                            modifier = Modifier
                                .size(48.dp)
                                .liquidPressFeedback(pauseInteraction, pressedScale = 0.93f),
                            shape = CircleShape,
                            colors = IconButtonDefaults.filledTonalIconButtonColors(
                                containerColor = if (isPaused) {
                                    MaterialTheme.colorScheme.primaryContainer
                                } else {
                                    MaterialTheme.colorScheme.surfaceContainerHigh
                                },
                            ),
                        ) {
                            Icon(
                                imageVector = if (isPaused) Icons.Rounded.PlayArrow else Icons.Rounded.Pause,
                                contentDescription = stringResource(
                                    if (isPaused) {
                                        R.string.record_resume_description
                                    } else {
                                        R.string.record_pause_description
                                    },
                                ),
                                modifier = Modifier.size(22.dp),
                            )
                        }

                        FilledIconButton(
                            onClick = onStop,
                            interactionSource = stopInteraction,
                            modifier = Modifier
                                .size(48.dp)
                                .liquidPressFeedback(stopInteraction, pressedScale = 0.93f),
                            shape = CircleShape,
                            colors = IconButtonDefaults.filledIconButtonColors(
                                containerColor = recordingColor,
                                contentColor = LocalSonaSemanticColors.current.onRecording,
                            ),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.Stop,
                                contentDescription = stringResource(R.string.record_stop_description),
                                modifier = Modifier.size(22.dp),
                            )
                        }
                    }
                }

                RecordControlDeckMode.IDLE -> {
                    val enabled = presentation.isStartAvailable
                    val startInteraction = remember { MutableInteractionSource() }
                    Button(
                        onClick = onStart,
                        enabled = enabled,
                        interactionSource = startInteraction,
                        shape = CircleShape,
                        contentPadding = PaddingValues(horizontal = 24.dp),
                        colors = ButtonDefaults.buttonColors(
                            containerColor = if (bootstrapReady) {
                                MaterialTheme.colorScheme.primary
                            } else {
                                MaterialTheme.colorScheme.secondaryContainer
                            },
                            contentColor = if (bootstrapReady) {
                                MaterialTheme.colorScheme.onPrimary
                            } else {
                                MaterialTheme.colorScheme.onSecondaryContainer
                            },
                        ),
                        modifier = Modifier
                            .height(48.dp)
                            .liquidPressFeedback(startInteraction, enabled = enabled, pressedScale = 0.95f),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Mic,
                            contentDescription = null,
                            modifier = Modifier.size(20.dp),
                        )
                        Spacer(Modifier.width(8.dp))
                        Text(
                            text = stringResource(R.string.record_action_description),
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.Bold,
                            maxLines = 1,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun RecordWaveformLeaf(
    audioBandsFlow: Flow<AudioEnergyBands>,
    visualMode: WaveformVisualMode,
    modifier: Modifier = Modifier,
) {
    val audioBands by audioBandsFlow.collectAsStateWithLifecycle(initialValue = AudioEnergyBands())
    SonaWaveform(
        audioBands = audioBands,
        mode = visualMode,
        peakCenterFraction = 0.5f,
        modifier = modifier,
        height = 48.dp,
    )
}

@Composable
internal fun RecordingCompletedToast(
    completed: LiveRecordingState.Completed,
    onView: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val hasWarning = completed.warning != null
    val viewInteraction = remember { MutableInteractionSource() }
    Surface(
        modifier = modifier.widthIn(max = 420.dp),
        shape = RoundedCornerShape(14.dp),
        color = if (hasWarning) {
            MaterialTheme.colorScheme.errorContainer
        } else {
            MaterialTheme.colorScheme.inverseSurface
        },
        contentColor = if (hasWarning) {
            MaterialTheme.colorScheme.onErrorContainer
        } else {
            MaterialTheme.colorScheme.inverseOnSurface
        },
        shadowElevation = 4.dp,
    ) {
        Row(
            modifier = Modifier.padding(start = 14.dp, end = 6.dp, top = 4.dp, bottom = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(
                imageVector = if (hasWarning) Icons.Rounded.WarningAmber else Icons.Rounded.CheckCircle,
                contentDescription = null,
                tint = if (hasWarning) {
                    MaterialTheme.colorScheme.error
                } else {
                    MaterialTheme.colorScheme.inversePrimary
                },
                modifier = Modifier.size(18.dp),
            )
            Text(
                text = stringResource(
                    if (hasWarning) R.string.recording_completed_warning else R.string.recording_completed,
                ),
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.weight(1f, fill = false),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            TextButton(
                onClick = onView,
                interactionSource = viewInteraction,
                modifier = Modifier.liquidPressFeedback(viewInteraction, pressedScale = 0.94f),
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 4.dp),
            ) {
                Text(
                    text = stringResource(R.string.file_view_result),
                    style = MaterialTheme.typography.labelLarge,
                    fontWeight = FontWeight.SemiBold,
                    color = if (hasWarning) {
                        MaterialTheme.colorScheme.error
                    } else {
                        MaterialTheme.colorScheme.inversePrimary
                    },
                )
            }
        }
    }
}
