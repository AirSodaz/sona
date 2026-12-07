package com.sona.android.app.feature.recording

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowDownward
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.liquid.liquidPressFeedback
import com.sona.android.application.recording.TranscriptSegment
import kotlinx.coroutines.launch

@Composable
internal fun FlowingTranscriptStream(
    segments: List<TranscriptSegment>,
    isRecording: Boolean,
    modifier: Modifier = Modifier,
    toastVisible: Boolean = false,
) {
    val listState = rememberLazyListState()
    val coroutineScope = rememberCoroutineScope()
    val lastSegment = segments.lastOrNull()
    val jumpButtonBottomPadding by animateDpAsState(
        targetValue = if (toastVisible) 76.dp else 12.dp,
        animationSpec = SonaLiquidMotion.spatialSnappy(),
        label = "jumpToLatestBottomPadding",
    )

    val isAtBottom by remember {
        derivedStateOf {
            !listState.canScrollForward
        }
    }
    var autoFollow by remember { mutableStateOf(true) }

    LaunchedEffect(listState.interactionSource) {
        listState.interactionSource.interactions.collect { interaction ->
            if (interaction is DragInteraction.Start) {
                autoFollow = false
            }
        }
    }

    LaunchedEffect(listState.isScrollInProgress, isAtBottom) {
        if (!listState.isScrollInProgress && isAtBottom) {
            autoFollow = true
        }
    }

    LaunchedEffect(segments.size, lastSegment?.id, lastSegment?.text) {
        if (segments.isNotEmpty() && autoFollow) {
            withFrameNanos { }
            val lastItem =
                listState.layoutInfo.visibleItemsInfo.lastOrNull { it.index == segments.lastIndex }
            if (lastItem != null) {
                val viewportBottom =
                    listState.layoutInfo.viewportEndOffset - listState.layoutInfo.afterContentPadding
                val overflow = (lastItem.offset + lastItem.size) - viewportBottom
                if (overflow > 0) {
                    listState.scrollBy(overflow.toFloat())
                }
            } else {
                listState.animateScrollToItem(segments.lastIndex)
            }
        }
    }

    Box(modifier = modifier) {
        if (segments.isEmpty()) {
            Box(
                modifier = Modifier.fillMaxSize(),
                contentAlignment = Alignment.Center,
            ) {
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Mic,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.35f),
                        modifier = Modifier.size(40.dp),
                    )
                    Text(
                        text = stringResource(
                            if (isRecording) R.string.transcript_waiting else R.string.recording_idle,
                        ),
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        } else {
            LazyColumn(
                state = listState,
                modifier = Modifier.fillMaxSize(),
                verticalArrangement = Arrangement.spacedBy(14.dp),
                contentPadding = PaddingValues(vertical = 16.dp),
            ) {
                items(segments, key = TranscriptSegment::id) { segment ->
                    FlowingTranscriptSegmentRow(
                        segment = segment,
                        modifier = Modifier.animateItem(
                            fadeInSpec = SonaLiquidMotion.effectsFast(),
                            placementSpec = SonaLiquidMotion.spatialSnappy(),
                        ),
                    )
                }
            }

            AnimatedVisibility(
                visible = !autoFollow && !isAtBottom,
                enter = fadeIn(animationSpec = SonaLiquidMotion.effectsFast()),
                exit = fadeOut(animationSpec = SonaLiquidMotion.effectsFast()),
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .padding(bottom = jumpButtonBottomPadding.coerceAtLeast(0.dp)),
            ) {
                val jumpInteraction = remember { MutableInteractionSource() }
                FilledTonalButton(
                    onClick = {
                        autoFollow = true
                        coroutineScope.launch {
                            listState.animateScrollToItem(segments.lastIndex)
                        }
                    },
                    interactionSource = jumpInteraction,
                    modifier = Modifier.liquidPressFeedback(jumpInteraction, pressedScale = 0.95f),
                    shape = RoundedCornerShape(20.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.ArrowDownward,
                        contentDescription = null,
                        modifier = Modifier.size(16.dp),
                    )
                    Spacer(Modifier.width(6.dp))
                    Text(stringResource(R.string.record_jump_to_latest))
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun FlowingTranscriptSegmentRow(
    segment: TranscriptSegment,
    modifier: Modifier = Modifier,
) {
    val isPartial = !segment.isFinal
    val backgroundColor by animateColorAsState(
        targetValue = if (isPartial) {
            MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.48f)
        } else {
            Color.Transparent
        },
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "liveSegmentBg",
    )
    val horizontalPadding by animateDpAsState(
        targetValue = if (isPartial) 14.dp else 4.dp,
        animationSpec = SonaLiquidMotion.spatialSnappy(),
        label = "liveSegmentHorizontalPad",
    )
    val verticalPadding by animateDpAsState(
        targetValue = if (isPartial) 10.dp else 2.dp,
        animationSpec = SonaLiquidMotion.spatialSnappy(),
        label = "liveSegmentVerticalPad",
    )
    val textColor by animateColorAsState(
        targetValue = if (isPartial) {
            MaterialTheme.colorScheme.onPrimaryContainer
        } else {
            MaterialTheme.colorScheme.onSurface
        },
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "liveSegmentTextColor",
    )

    Column(
        modifier = modifier
            .fillMaxWidth()
            .background(
                color = backgroundColor,
                shape = RoundedCornerShape(16.dp),
            )
            .padding(
                horizontal = horizontalPadding.coerceAtLeast(0.dp),
                vertical = verticalPadding.coerceAtLeast(0.dp),
            ),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        segment.speaker?.label?.takeIf(String::isNotBlank)?.let { speaker ->
            Surface(
                shape = RoundedCornerShape(8.dp),
                color = MaterialTheme.colorScheme.secondaryContainer,
                contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
            ) {
                Text(
                    text = speaker,
                    style = MaterialTheme.typography.labelSmall,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                )
            }
        }
        Text(
            text = segment.text,
            style = MaterialTheme.typography.bodyLarge,
            color = textColor,
            fontWeight = if (isPartial) FontWeight.Medium else FontWeight.Normal,
        )
    }
}
