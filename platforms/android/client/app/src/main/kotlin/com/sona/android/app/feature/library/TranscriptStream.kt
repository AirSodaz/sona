package com.sona.android.app.feature.library

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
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
import androidx.compose.foundation.lazy.LazyListState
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
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.sona.android.app.R
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.settings.ReadingPreferences
import com.sona.android.application.settings.TranscriptDisplayMode
import java.util.Locale
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map

internal fun findActiveTranscriptSegmentIndex(
    segments: List<TranscriptSegment>,
    positionMillis: Long?,
): Int? {
    val position = positionMillis ?: return null
    if (segments.isEmpty()) return null
    var low = 0
    var high = segments.lastIndex
    var candidate = -1
    while (low <= high) {
        val mid = (low + high) ushr 1
        val startMs = (segments[mid].startSeconds * 1_000).toLong()
        if (startMs <= position) {
            candidate = mid
            low = mid + 1
        } else {
            high = mid - 1
        }
    }
    if (candidate >= 0) {
        val seg = segments[candidate]
        if (position >= (seg.startSeconds * 1_000).toLong() &&
            position < (seg.endSeconds * 1_000).toLong()
        ) {
            return candidate
        }
    }
    for (i in segments.indices) {
        val seg = segments[i]
        if (position >= (seg.startSeconds * 1_000).toLong() &&
            position < (seg.endSeconds * 1_000).toLong()
        ) {
            return i
        }
    }
    return null
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class, ExperimentalFoundationApi::class)
@Composable
internal fun TranscriptStream(
    segments: List<TranscriptSegment>,
    modifier: Modifier = Modifier,
    listState: LazyListState = rememberLazyListState(),
    editor: TranscriptEditorUiState? = null,
    playbackPositionMillis: Long? = null,
    playbackPositionFlow: Flow<Long?>? = null,
    readingPreferences: ReadingPreferences = ReadingPreferences(),
    searchQuery: String = "",
    activeSearchMatch: TranscriptSearchMatch? = null,
    searchJumpToken: Int = 0,
    onSeek: (Long) -> Unit = {},
    onEditSegment: (String?) -> Unit = {},
    onSegmentLongClick: ((TranscriptSegment) -> Unit)? = null,
    onScrollDownReadingChanged: (Boolean) -> Unit = {},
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

    val haptic = LocalHapticFeedback.current
    val density = LocalDensity.current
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
    val isEditing = editor?.active == true
    val currentEditing by rememberUpdatedState(isEditing)
    val isSearchActive = searchQuery.isNotBlank() && !isEditing

    val effectiveDisplayMode = remember(segments, readingPreferences.displayMode) {
        resolveEffectiveDisplayMode(segments, readingPreferences.displayMode)
    }
    val textScale = readingPreferences.textSize.scale
    val lineMultiplier = readingPreferences.lineSpacing.multiplier
    val originalFontSize = 16.sp * textScale
    val originalTextStyle = MaterialTheme.typography.bodyLarge.copy(
        fontSize = originalFontSize,
        lineHeight = originalFontSize * lineMultiplier,
    )
    val translationFontSize = 14.5.sp * textScale
    val translationTextStyle = MaterialTheme.typography.bodyMedium.copy(
        fontSize = translationFontSize,
        lineHeight = translationFontSize * lineMultiplier,
    )
    val playbackHighlightColor = MaterialTheme.colorScheme.primaryContainer
    val searchHighlightColor = MaterialTheme.colorScheme.tertiaryContainer.copy(alpha = 0.78f)
    val activeSearchColor = MaterialTheme.colorScheme.tertiary
    val activeSearchTextColor = MaterialTheme.colorScheme.onTertiary

    var hasUserDragInteraction by remember(listState) { mutableStateOf(false) }

    LaunchedEffect(listState.interactionSource) {
        listState.interactionSource.interactions.collect { interaction ->
            if (interaction is DragInteraction.Start) {
                hasUserDragInteraction = true
                if (currentActiveIndex != null && !currentEditing) {
                    followPlayback = false
                }
            }
        }
    }

    LaunchedEffect(activeIndex, isEditing, followPlayback) {
        if (activeIndex != null && !isEditing && followPlayback) {
            listState.animateScrollToItem(activeIndex)
        }
    }

    LaunchedEffect(
        activeSearchMatch?.segmentIndex,
        activeSearchMatch?.startIndex,
        activeSearchMatch?.inTranslation,
        searchJumpToken,
    ) {
        val match = activeSearchMatch ?: return@LaunchedEffect
        followPlayback = false
        listState.animateScrollToItem(match.segmentIndex)
    }

    val collapseThresholdPx = with(density) { 48.dp.roundToPx() }
    val expandThresholdPx = with(density) { 12.dp.roundToPx() }
    var isScrolledDownReading by remember(listState) { mutableStateOf(false) }
    val currentIsEditing by rememberUpdatedState(isEditing)
    val currentIsSearchActive by rememberUpdatedState(isSearchActive)
    val currentHasUserDragInteraction by rememberUpdatedState(hasUserDragInteraction)
    val currentOnScrollDownReadingChanged by rememberUpdatedState(onScrollDownReadingChanged)

    LaunchedEffect(isEditing, isSearchActive) {
        if (isEditing || isSearchActive) {
            isScrolledDownReading = false
            currentOnScrollDownReadingChanged(false)
        }
    }

    LaunchedEffect(listState, collapseThresholdPx, expandThresholdPx) {
        snapshotFlow { listState.firstVisibleItemIndex to listState.firstVisibleItemScrollOffset }
            .distinctUntilChanged()
            .collect { (index, offset) ->
                if (currentIsEditing || currentIsSearchActive) {
                    return@collect
                }
                val next = when {
                    index == 0 && offset < expandThresholdPx -> false
                    currentHasUserDragInteraction && (index > 0 || offset > collapseThresholdPx) -> true
                    else -> isScrolledDownReading
                }
                if (next != isScrolledDownReading) {
                    isScrolledDownReading = next
                    currentOnScrollDownReadingChanged(next)
                }
            }
    }

    val longClickLabel = stringResource(R.string.segment_actions_title)
    Box(modifier = modifier.fillMaxWidth()) {
        LazyColumn(
            state = listState,
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(top = 8.dp, bottom = 8.dp + extraBottomPadding),
        ) {
            itemsIndexed(
                segments,
                key = { _, segment -> segment.id },
                contentType = { _, _ -> "transcript_segment" },
            ) { index, segment ->
                val active = activeIndex == index
                val isEditingTarget =
                    isEditing && editor.editingSegmentId == segment.id
                val showTimestamps = readingPreferences.showTimestamps || isEditing
                val speakerLabel = segment.speaker?.label?.trim()?.takeIf(String::isNotEmpty)
                val previousSpeakerLabel = if (index > 0) {
                    segments[index - 1].speaker?.label?.trim()?.takeIf(String::isNotEmpty)
                } else {
                    null
                }
                val showSpeaker = speakerLabel != null && (showTimestamps || speakerLabel != previousSpeakerLabel)

                val origActiveMatch = activeSearchMatch?.takeIf {
                    it.segmentId == segment.id && !it.inTranslation
                }
                val transActiveMatch = activeSearchMatch?.takeIf {
                    it.segmentId == segment.id && it.inTranslation
                }

                val rowBackground by animateColorAsState(
                    targetValue = when {
                        isEditingTarget -> MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.55f)
                        active -> MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.65f)
                        origActiveMatch != null || transActiveMatch != null ->
                            MaterialTheme.colorScheme.surfaceContainerHigh.copy(alpha = 0.65f)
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
                        .combinedClickable(
                            onClick = {
                                if (isEditing) {
                                    onEditSegment(segment.id)
                                } else {
                                    onSeek((segment.startSeconds * 1_000).toLong())
                                }
                            },
                            onLongClickLabel = if (!isEditing && onSegmentLongClick != null) {
                                longClickLabel
                            } else {
                                null
                            },
                            onLongClick = if (!isEditing && onSegmentLongClick != null) {
                                {
                                    haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                                    onSegmentLongClick(segment)
                                }
                            } else {
                                null
                            },
                        )
                        .padding(
                            horizontal = if (showTimestamps) 14.dp else 16.dp,
                            vertical = if (showTimestamps) 12.dp else 8.dp,
                        ),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    if (showTimestamps || showSpeaker || isEditing) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            if (showTimestamps) {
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
                            }

                            if (showSpeaker) {
                                Surface(
                                    shape = RoundedCornerShape(8.dp),
                                    color = MaterialTheme.colorScheme.secondaryContainer,
                                    contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
                                ) {
                                    Text(
                                        text = speakerLabel,
                                        style = MaterialTheme.typography.labelSmall,
                                        fontWeight = FontWeight.Bold,
                                        modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                                    )
                                }
                            }

                            Spacer(Modifier.weight(1f))

                            if (isEditing) {
                                Icon(
                                    imageVector = Icons.Rounded.Edit,
                                    contentDescription = stringResource(R.string.transcript_edit),
                                    tint = MaterialTheme.colorScheme.primary.copy(alpha = 0.8f),
                                    modifier = Modifier.size(16.dp),
                                )
                            }
                        }
                    }

                    when (effectiveDisplayMode) {
                        TranscriptDisplayMode.ORIGINAL -> {
                            SegmentOriginalBody(
                                segment = segment,
                                active = active,
                                playbackPositionMillis = playbackPositionMillis,
                                playbackPositionFlow = playbackPositionFlow,
                                textStyle = originalTextStyle,
                                textColor = MaterialTheme.colorScheme.onSurface,
                                playbackHighlightColor = playbackHighlightColor,
                                searchQuery = searchQuery,
                                searchHighlightColor = searchHighlightColor,
                                activeMatch = origActiveMatch,
                                activeMatchColor = activeSearchColor,
                                activeMatchTextColor = activeSearchTextColor,
                            )
                        }

                        TranscriptDisplayMode.TRANSLATION -> {
                            val translation = segment.translation?.takeIf(String::isNotBlank)
                            if (translation != null) {
                                val highlightedTranslation = remember(
                                    translation,
                                    searchQuery,
                                    searchHighlightColor,
                                    transActiveMatch?.startIndex,
                                    transActiveMatch?.endIndex,
                                    activeSearchColor,
                                    activeSearchTextColor,
                                ) {
                                    highlightedPlainText(
                                        text = translation,
                                        searchQuery = searchQuery,
                                        searchHighlightColor = searchHighlightColor,
                                        activeMatchStart = transActiveMatch?.startIndex,
                                        activeMatchEnd = transActiveMatch?.endIndex,
                                        activeMatchColor = activeSearchColor,
                                        activeMatchTextColor = activeSearchTextColor,
                                    )
                                }
                                Text(
                                    text = highlightedTranslation,
                                    style = originalTextStyle,
                                    color = MaterialTheme.colorScheme.onSurface,
                                )
                            } else {
                                SegmentOriginalBody(
                                    segment = segment,
                                    active = active,
                                    playbackPositionMillis = playbackPositionMillis,
                                    playbackPositionFlow = playbackPositionFlow,
                                    textStyle = originalTextStyle,
                                    textColor = MaterialTheme.colorScheme.onSurfaceVariant,
                                    playbackHighlightColor = playbackHighlightColor,
                                    searchQuery = searchQuery,
                                    searchHighlightColor = searchHighlightColor,
                                    activeMatch = origActiveMatch,
                                    activeMatchColor = activeSearchColor,
                                    activeMatchTextColor = activeSearchTextColor,
                                )
                            }
                        }

                        TranscriptDisplayMode.BILINGUAL -> {
                            SegmentOriginalBody(
                                segment = segment,
                                active = active,
                                playbackPositionMillis = playbackPositionMillis,
                                playbackPositionFlow = playbackPositionFlow,
                                textStyle = originalTextStyle,
                                textColor = MaterialTheme.colorScheme.onSurface,
                                playbackHighlightColor = playbackHighlightColor,
                                searchQuery = searchQuery,
                                searchHighlightColor = searchHighlightColor,
                                activeMatch = origActiveMatch,
                                activeMatchColor = activeSearchColor,
                                activeMatchTextColor = activeSearchTextColor,
                            )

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
                                    val highlightedTranslation = remember(
                                        translation,
                                        searchQuery,
                                        searchHighlightColor,
                                        transActiveMatch?.startIndex,
                                        transActiveMatch?.endIndex,
                                        activeSearchColor,
                                        activeSearchTextColor,
                                    ) {
                                        highlightedPlainText(
                                            text = translation,
                                            searchQuery = searchQuery,
                                            searchHighlightColor = searchHighlightColor,
                                            activeMatchStart = transActiveMatch?.startIndex,
                                            activeMatchEnd = transActiveMatch?.endIndex,
                                            activeMatchColor = activeSearchColor,
                                            activeMatchTextColor = activeSearchTextColor,
                                        )
                                    }
                                    Text(
                                        text = highlightedTranslation,
                                        style = translationTextStyle,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        modifier = Modifier.weight(1f),
                                    )
                                }
                            }
                        }
                    }
                }

                if (showTimestamps) {
                    HorizontalDivider(
                        modifier = Modifier.padding(horizontal = 14.dp),
                        thickness = 0.5.dp,
                        color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.3f),
                    )
                }
            }
        }

        AnimatedVisibility(
            visible = !followPlayback && activeIndex != null && !isEditing,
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
private fun SegmentOriginalBody(
    segment: TranscriptSegment,
    active: Boolean,
    playbackPositionMillis: Long?,
    playbackPositionFlow: Flow<Long?>?,
    textStyle: TextStyle,
    textColor: Color,
    playbackHighlightColor: Color,
    searchQuery: String,
    searchHighlightColor: Color,
    activeMatch: TranscriptSearchMatch?,
    activeMatchColor: Color,
    activeMatchTextColor: Color,
) {
    if (playbackPositionFlow != null && active) {
        ActiveSegmentOriginalText(
            segment = segment,
            playbackPositionFlow = playbackPositionFlow,
            textStyle = textStyle,
            textColor = textColor,
            playbackHighlightColor = playbackHighlightColor,
            searchQuery = searchQuery,
            searchHighlightColor = searchHighlightColor,
            activeMatchStart = activeMatch?.startIndex,
            activeMatchEnd = activeMatch?.endIndex,
            activeMatchColor = activeMatchColor,
            activeMatchTextColor = activeMatchTextColor,
        )
    } else {
        val staticPlaybackPosition = if (playbackPositionFlow == null) playbackPositionMillis else null
        val styledText = remember(
            segment.text,
            segment.timing,
            staticPlaybackPosition,
            playbackHighlightColor,
            searchQuery,
            searchHighlightColor,
            activeMatch?.startIndex,
            activeMatch?.endIndex,
            activeMatchColor,
            activeMatchTextColor,
        ) {
            highlightedSegmentText(
                segment = segment,
                playbackPositionMillis = staticPlaybackPosition,
                highlightColor = playbackHighlightColor,
                searchQuery = searchQuery,
                searchHighlightColor = searchHighlightColor,
                activeMatchStart = activeMatch?.startIndex,
                activeMatchEnd = activeMatch?.endIndex,
                activeMatchColor = activeMatchColor,
                activeMatchTextColor = activeMatchTextColor,
            )
        }
        Text(
            text = styledText,
            style = textStyle,
            color = textColor,
        )
    }
}

@Composable
private fun ActiveSegmentOriginalText(
    segment: TranscriptSegment,
    playbackPositionFlow: Flow<Long?>,
    textStyle: TextStyle,
    textColor: Color,
    playbackHighlightColor: Color,
    searchQuery: String,
    searchHighlightColor: Color,
    activeMatchStart: Int?,
    activeMatchEnd: Int?,
    activeMatchColor: Color,
    activeMatchTextColor: Color,
) {
    val positionMillis by playbackPositionFlow.collectAsStateWithLifecycle(initialValue = null)
    val styledText = remember(
        segment.text,
        segment.timing,
        positionMillis,
        playbackHighlightColor,
        searchQuery,
        searchHighlightColor,
        activeMatchStart,
        activeMatchEnd,
        activeMatchColor,
        activeMatchTextColor,
    ) {
        highlightedSegmentText(
            segment = segment,
            playbackPositionMillis = positionMillis,
            highlightColor = playbackHighlightColor,
            searchQuery = searchQuery,
            searchHighlightColor = searchHighlightColor,
            activeMatchStart = activeMatchStart,
            activeMatchEnd = activeMatchEnd,
            activeMatchColor = activeMatchColor,
            activeMatchTextColor = activeMatchTextColor,
        )
    }
    Text(
        text = styledText,
        style = textStyle,
        color = textColor,
    )
}

internal fun highlightedPlainText(
    text: String,
    searchQuery: String,
    searchHighlightColor: Color,
    activeMatchStart: Int? = null,
    activeMatchEnd: Int? = null,
    activeMatchColor: Color = Color.Unspecified,
    activeMatchTextColor: Color = Color.Unspecified,
) = buildAnnotatedString {
    append(text)
    val needle = searchQuery.trim()
    if (needle.isEmpty() || text.isEmpty()) return@buildAnnotatedString
    var cursor = 0
    while (cursor <= text.length - needle.length) {
        val found = text.indexOf(needle, startIndex = cursor, ignoreCase = true)
        if (found < 0) break
        val end = found + needle.length
        val isActiveMatch = activeMatchStart == found && activeMatchEnd == end
        addStyle(
            style = if (isActiveMatch && activeMatchColor != Color.Unspecified) {
                SpanStyle(
                    background = activeMatchColor,
                    color = activeMatchTextColor,
                    fontWeight = FontWeight.SemiBold,
                )
            } else if (searchHighlightColor != Color.Unspecified) {
                SpanStyle(background = searchHighlightColor)
            } else {
                SpanStyle()
            },
            start = found,
            end = end,
        )
        cursor = end
    }
}

internal fun highlightedSegmentText(
    segment: TranscriptSegment,
    playbackPositionMillis: Long?,
    highlightColor: Color,
    searchQuery: String = "",
    searchHighlightColor: Color = Color.Unspecified,
    activeMatchStart: Int? = null,
    activeMatchEnd: Int? = null,
    activeMatchColor: Color = Color.Unspecified,
    activeMatchTextColor: Color = Color.Unspecified,
) = buildAnnotatedString {
    append(segment.text)

    // 1. Word-level playback highlight
    val positionSeconds = playbackPositionMillis?.div(1_000.0)
    val units = segment.timing?.units
    if (positionSeconds != null && units != null) {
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
                    break
                }
            } else if (isActive) {
                break
            }
        }
    }

    // 2. Search query highlights (applied after playback highlight so active search match stands out)
    val needle = searchQuery.trim()
    if (needle.isNotEmpty() && segment.text.isNotEmpty()) {
        var cursor = 0
        while (cursor <= segment.text.length - needle.length) {
            val found = segment.text.indexOf(needle, startIndex = cursor, ignoreCase = true)
            if (found < 0) break
            val end = found + needle.length
            val isActiveMatch = activeMatchStart == found && activeMatchEnd == end
            if (isActiveMatch && activeMatchColor != Color.Unspecified) {
                addStyle(
                    SpanStyle(
                        background = activeMatchColor,
                        color = activeMatchTextColor,
                        fontWeight = FontWeight.SemiBold,
                    ),
                    found,
                    end,
                )
            } else if (searchHighlightColor != Color.Unspecified) {
                addStyle(
                    SpanStyle(background = searchHighlightColor),
                    found,
                    end,
                )
            }
            cursor = end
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
