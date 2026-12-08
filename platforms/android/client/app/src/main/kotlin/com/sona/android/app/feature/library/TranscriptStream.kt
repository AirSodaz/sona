package com.sona.android.app.feature.library

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.MyLocation
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.sona.android.app.R
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.application.recording.TranscriptSegment
import java.util.Locale
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

internal fun findActiveTranscriptSegmentIndex(
    segments: List<TranscriptSegment>,
    positionMillis: Long?,
): Int? {
    val position = positionMillis ?: return null
    return segments.indexOfFirst { segment ->
        position >= (segment.startSeconds * 1_000).toLong() &&
            position < (segment.endSeconds * 1_000).toLong()
    }.takeIf { it >= 0 }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun TranscriptStream(
    segments: List<TranscriptSegment>,
    modifier: Modifier = Modifier,
    editor: TranscriptEditorUiState? = null,
    playbackPositionMillis: Long? = null,
    playbackPositionFlow: Flow<Long?>? = null,
    onSeek: (Long) -> Unit = {},
    onEditSegment: (String?) -> Unit = {},
    extraBottomPadding: Dp = 0.dp,
) {
    if (segments.isEmpty()) {
        Box(modifier = modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
            Text(
                text = stringResource(R.string.library_transcript_empty),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        return
    }

    val listState = rememberLazyListState()
    val activeIndex = if (playbackPositionFlow != null) {
        val observedIndex by remember(segments, playbackPositionFlow) {
            playbackPositionFlow
                .map { pos -> findActiveTranscriptSegmentIndex(segments, pos) }
                .distinctUntilChanged()
        }.collectAsStateWithLifecycle(initialValue = null)
        observedIndex
    } else {
        findActiveTranscriptSegmentIndex(segments, playbackPositionMillis)
    }
    var followPlayback by remember { mutableStateOf(true) }
    val currentActiveIndex by rememberUpdatedState(activeIndex)
    val currentEditing by rememberUpdatedState(editor?.active == true)

    LaunchedEffect(listState.interactionSource) {
        listState.interactionSource.interactions.collect { interaction ->
            if (interaction is DragInteraction.Start && currentActiveIndex != null && !currentEditing) {
                followPlayback = false
            }
        }
    }

    LaunchedEffect(activeIndex, editor?.active, followPlayback) {
        if (activeIndex != null && editor?.active != true && followPlayback) {
            listState.animateScrollToItem(activeIndex)
        }
    }

    Box(modifier = modifier.fillMaxWidth()) {
        LazyColumn(
            state = listState,
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(top = 8.dp, bottom = 8.dp + extraBottomPadding),
        ) {
            itemsIndexed(segments, key = { _, segment -> segment.id }) { index, segment ->
                val active = activeIndex == index
                val isEditingTarget =
                    editor?.active == true && editor.editingSegmentId == segment.id

                val rowBackground by animateColorAsState(
                    targetValue = when {
                        isEditingTarget -> MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.55f)
                        active -> MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.7f)
                        else -> Color.Transparent
                    },
                    animationSpec = SonaLiquidMotion.effectsFast(),
                    label = "transcriptRowBg",
                )

                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(16.dp))
                        .background(rowBackground)
                        .clickable {
                            if (editor?.active == true) {
                                onEditSegment(segment.id)
                            } else {
                                onSeek((segment.startSeconds * 1_000).toLong())
                            }
                        }
                        .padding(horizontal = 14.dp, vertical = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Surface(
                            shape = RoundedCornerShape(8.dp),
                            color = if (active) {
                                MaterialTheme.colorScheme.primary
                            } else {
                                MaterialTheme.colorScheme.surfaceContainerHigh
                            },
                            contentColor = if (active) {
                                MaterialTheme.colorScheme.onPrimary
                            } else {
                                MaterialTheme.colorScheme.primary
                            },
                        ) {
                            Text(
                                text = formatMediaTime((segment.startSeconds * 1_000).toLong()),
                                style = MaterialTheme.typography.labelSmall.copy(
                                    fontFeatureSettings = "tnum",
                                ),
                                fontWeight = FontWeight.SemiBold,
                                modifier = Modifier.padding(horizontal = 7.dp, vertical = 2.dp),
                            )
                        }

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

                        Spacer(Modifier.weight(1f))

                        if (editor?.active == true) {
                            Icon(
                                imageVector = Icons.Rounded.Edit,
                                contentDescription = stringResource(R.string.transcript_edit),
                                tint = MaterialTheme.colorScheme.primary.copy(alpha = 0.8f),
                                modifier = Modifier.size(16.dp),
                            )
                        }
                    }

                    if (playbackPositionFlow != null && active) {
                        ActiveSegmentOriginalText(
                            segment = segment,
                            playbackPositionFlow = playbackPositionFlow,
                        )
                    } else {
                        Text(
                            text = highlightedSegmentText(
                                segment = segment,
                                playbackPositionMillis = if (playbackPositionFlow == null) {
                                    playbackPositionMillis
                                } else {
                                    null
                                },
                                highlightColor = MaterialTheme.colorScheme.primaryContainer,
                            ),
                            style = MaterialTheme.typography.bodyLarge,
                            color = MaterialTheme.colorScheme.onSurface,
                        )
                    }

                    segment.translation?.takeIf(String::isNotBlank)?.let { translation ->
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(IntrinsicSize.Min)
                                .padding(top = 2.dp),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Box(
                                modifier = Modifier
                                    .width(2.5.dp)
                                    .fillMaxHeight()
                                    .background(
                                        color = MaterialTheme.colorScheme.primary.copy(alpha = 0.45f),
                                        shape = RoundedCornerShape(2.dp),
                                    ),
                            )
                            Text(
                                text = translation,
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.weight(1f),
                            )
                        }
                    }
                }

                HorizontalDivider(
                    modifier = Modifier.padding(horizontal = 14.dp),
                    thickness = 0.5.dp,
                    color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.3f),
                )
            }
        }

        AnimatedVisibility(
            visible = !followPlayback && activeIndex != null && editor?.active != true,
            enter = fadeIn(animationSpec = SonaLiquidMotion.effectsFast()),
            exit = fadeOut(animationSpec = SonaLiquidMotion.effectsFast()),
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .padding(bottom = extraBottomPadding + 12.dp),
        ) {
            FilledTonalButton(
                onClick = { followPlayback = true },
                shape = RoundedCornerShape(20.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.MyLocation,
                    contentDescription = null,
                    modifier = Modifier.size(16.dp),
                )
                Spacer(Modifier.width(6.dp))
                Text(stringResource(R.string.playback_follow))
            }
        }
    }
}

@Composable
private fun ActiveSegmentOriginalText(
    segment: TranscriptSegment,
    playbackPositionFlow: Flow<Long?>,
) {
    val positionMillis by playbackPositionFlow.collectAsStateWithLifecycle(initialValue = null)
    Text(
        text = highlightedSegmentText(
            segment = segment,
            playbackPositionMillis = positionMillis,
            highlightColor = MaterialTheme.colorScheme.primaryContainer,
        ),
        style = MaterialTheme.typography.bodyLarge,
        color = MaterialTheme.colorScheme.onSurface,
    )
}

internal fun highlightedSegmentText(
    segment: TranscriptSegment,
    playbackPositionMillis: Long?,
    highlightColor: Color,
) = buildAnnotatedString {
    append(segment.text)
    val positionSeconds = playbackPositionMillis?.div(1_000.0) ?: return@buildAnnotatedString
    val units = segment.timing?.units ?: return@buildAnnotatedString
    var searchFrom = 0
    for (unit in units) {
        val forwardMatch = segment.text.indexOf(unit.text, startIndex = searchFrom)
        val matchStart = if (forwardMatch >= 0) {
            forwardMatch
        } else {
            segment.text.indexOf(unit.text).takeIf { it >= 0 }
        }
        val isActive = positionSeconds >= unit.startSeconds && positionSeconds < unit.endSeconds
        if (matchStart != null) {
            val matchEnd = (matchStart + unit.text.length).coerceAtMost(segment.text.length)
            if (forwardMatch >= 0) {
                searchFrom = matchEnd
            }
            if (isActive) {
                addStyle(
                    SpanStyle(background = highlightColor),
                    matchStart,
                    matchEnd,
                )
                return@buildAnnotatedString
            }
        } else if (isActive) {
            return@buildAnnotatedString
        }
    }
}

internal fun formatMediaTime(millis: Long): String {
    val totalSeconds = millis.coerceAtLeast(0L) / 1_000
    val hours = totalSeconds / 3_600
    val minutes = (totalSeconds % 3_600) / 60
    val seconds = totalSeconds % 60
    return if (hours > 0) {
        "%d:%02d:%02d".format(Locale.US, hours, minutes, seconds)
    } else {
        "%d:%02d".format(Locale.US, minutes, seconds)
    }
}
