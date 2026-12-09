package com.sona.android.app.feature.library

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AudioFile
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material.icons.rounded.Restore
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.recording.formatRecordingTimer
import com.sona.android.app.ui.liquid.LiquidPressCard
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.application.library.HistoryItem
import com.sona.android.application.library.HistoryItemKind
import com.sona.android.application.library.HistoryItemStatus
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun SwipeableLibraryItemRow(
    item: HistoryItem,
    projectName: String?,
    inTrash: Boolean,
    selected: Boolean,
    selectionActive: Boolean,
    operationInProgress: Boolean,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
    onSwipeAction: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val currentOnSwipeAction by rememberUpdatedState(onSwipeAction)
    val currentOperationInProgress by rememberUpdatedState(operationInProgress)
    val dismissState = rememberSwipeToDismissBoxState()
    val haptic = LocalHapticFeedback.current
    val thresholdReached = dismissState.targetValue == SwipeToDismissBoxValue.EndToStart

    LaunchedEffect(thresholdReached) {
        if (thresholdReached) {
            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
        }
    }

    LaunchedEffect(dismissState.currentValue) {
        if (dismissState.currentValue == SwipeToDismissBoxValue.EndToStart) {
            snapshotFlow { currentOperationInProgress }.first { !it }
            if (dismissState.currentValue == SwipeToDismissBoxValue.EndToStart) {
                currentOnSwipeAction()
                delay(280L)
                snapshotFlow { currentOperationInProgress }.first { !it }
                if (dismissState.currentValue == SwipeToDismissBoxValue.EndToStart) {
                    dismissState.reset()
                }
            }
        }
    }

    SwipeToDismissBox(
        state = dismissState,
        modifier = modifier,
        enableDismissFromStartToEnd = false,
        enableDismissFromEndToStart = !selectionActive,
        gesturesEnabled = !selectionActive,
        backgroundContent = {
            if (dismissState.dismissDirection != SwipeToDismissBoxValue.Settled) {
                val bgColor by animateColorAsState(
                    targetValue = when {
                        inTrash && thresholdReached -> MaterialTheme.colorScheme.primaryContainer
                        inTrash -> MaterialTheme.colorScheme.surfaceContainerHigh
                        thresholdReached -> MaterialTheme.colorScheme.errorContainer
                        else -> MaterialTheme.colorScheme.surfaceContainerHigh
                    },
                    animationSpec = SonaLiquidMotion.effectsFast(),
                    label = "swipeBgColor",
                )
                val iconScaleState = animateFloatAsState(
                    targetValue = if (thresholdReached) 1.15f else 0.85f,
                    animationSpec = SonaLiquidMotion.spatialSnappy(),
                    label = "swipeIconScale",
                )
                val iconTint by animateColorAsState(
                    targetValue = when {
                        inTrash && thresholdReached -> MaterialTheme.colorScheme.onPrimaryContainer
                        thresholdReached -> MaterialTheme.colorScheme.onErrorContainer
                        else -> MaterialTheme.colorScheme.onSurfaceVariant
                    },
                    animationSpec = SonaLiquidMotion.effectsFast(),
                    label = "swipeIconTint",
                )
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(bgColor, RoundedCornerShape(22.dp))
                        .padding(horizontal = 24.dp),
                    contentAlignment = Alignment.CenterEnd,
                ) {
                    Icon(
                        imageVector = if (inTrash) Icons.Rounded.Restore else Icons.Rounded.Delete,
                        contentDescription = stringResource(
                            if (inTrash) R.string.history_restore else R.string.history_move_to_trash,
                        ),
                        tint = iconTint,
                        modifier = Modifier.graphicsLayer {
                            val s = iconScaleState.value
                            scaleX = s
                            scaleY = s
                        },
                    )
                }
            }
        },
    ) {
        LibraryItemRow(
            item = item,
            projectName = projectName,
            selected = selected,
            onClick = onClick,
            onLongClick = onLongClick,
        )
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun LibraryItemRow(
    item: HistoryItem,
    projectName: String? = null,
    selected: Boolean = false,
    onClick: () -> Unit,
    onLongClick: () -> Unit = {},
) {
    val fallbackTitle = stringResource(R.string.library_detail_heading)
    val containerColor by animateColorAsState(
        targetValue = when {
            selected -> MaterialTheme.colorScheme.secondaryContainer
            item.status == HistoryItemStatus.DRAFT -> MaterialTheme.colorScheme.surfaceContainerLow
            else -> MaterialTheme.colorScheme.surfaceContainer
        },
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "libraryItemContainerColor",
    )
    val avatarColor by animateColorAsState(
        targetValue = when {
            selected -> MaterialTheme.colorScheme.primary
            item.status == HistoryItemStatus.DRAFT -> MaterialTheme.colorScheme.tertiaryContainer
            else -> MaterialTheme.colorScheme.primaryContainer
        },
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "libraryItemAvatarColor",
    )
    val avatarContentColor by animateColorAsState(
        targetValue = when {
            selected -> MaterialTheme.colorScheme.onPrimary
            item.status == HistoryItemStatus.DRAFT -> MaterialTheme.colorScheme.onTertiaryContainer
            else -> MaterialTheme.colorScheme.onPrimaryContainer
        },
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "libraryItemAvatarContentColor",
    )

    val status = if (item.status == HistoryItemStatus.DRAFT) {
        stringResource(R.string.library_status_draft)
    } else {
        stringResource(R.string.library_status_complete)
    }

    val formattedTimestamp = remember(item.timestampEpochMillis) {
        formatLibraryTimestamp(item.timestampEpochMillis)
    }
    val formattedDuration = remember(item.durationMillis) {
        formatRecordingTimer(item.durationMillis)
    }

    val accessibilityDescription = stringResource(
        R.string.library_item_metadata,
        formattedTimestamp,
        formattedDuration,
        status,
    )

    LiquidPressCard(
        onClick = onClick,
        shape = RoundedCornerShape(22.dp),
        containerColor = containerColor,
        border = if (selected) {
            BorderStroke(1.dp, MaterialTheme.colorScheme.primary.copy(alpha = 0.4f))
        } else {
            null
        },
        pressedScale = 0.985f,
        modifier = Modifier
            .fillMaxWidth()
            .semantics {
                contentDescription = accessibilityDescription
                onLongClick {
                    onLongClick()
                    true
                }
            },
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Surface(
                shape = CircleShape,
                color = avatarColor,
                contentColor = avatarContentColor,
                modifier = Modifier.size(42.dp),
            ) {
                Box(contentAlignment = Alignment.Center) {
                    AnimatedContent(
                        targetState = selected,
                        transitionSpec = {
                            (
                                fadeIn(animationSpec = SonaLiquidMotion.effectsFast()) +
                                    scaleIn(
                                        initialScale = 0.7f,
                                        animationSpec = SonaLiquidMotion.spatialSnappy(),
                                    )
                                ) togetherWith (
                                fadeOut(animationSpec = SonaLiquidMotion.effectsFast()) +
                                    scaleOut(
                                        targetScale = 0.7f,
                                        animationSpec = SonaLiquidMotion.spatialSnappy(),
                                    )
                                )
                        },
                        label = "libraryItemAvatarIcon",
                    ) { isSelected ->
                        Icon(
                            imageVector = when {
                                isSelected -> Icons.Rounded.Check
                                item.kind == HistoryItemKind.BATCH -> Icons.Rounded.AudioFile
                                else -> Icons.Rounded.Mic
                            },
                            contentDescription = null,
                            modifier = Modifier.size(20.dp),
                        )
                    }
                }
            }

            Spacer(Modifier.width(14.dp))

            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = item.title.ifBlank { fallbackTitle },
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.height(4.dp))
                LibraryItemMetadata(
                    item = item,
                    projectName = projectName,
                    formattedTimestamp = formattedTimestamp,
                    formattedDuration = formattedDuration,
                )
                val preview = item.searchMatch?.snippet ?: item.previewText
                if (preview.isNotBlank()) {
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = highlightedPreview(item, preview),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            Spacer(Modifier.width(8.dp))
            Icon(
                imageVector = Icons.Rounded.ChevronRight,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.55f),
            )
        }
    }
}

@Composable
private fun highlightedPreview(item: HistoryItem, preview: String) = buildAnnotatedString {
    append(preview)
    val match = item.searchMatch ?: return@buildAnnotatedString
    val start = match.highlightStart.coerceIn(0, preview.length)
    val end = match.highlightEnd.coerceIn(start, preview.length)
    if (start < end) {
        addStyle(
            SpanStyle(
                color = MaterialTheme.colorScheme.primary,
                fontWeight = FontWeight.Bold,
            ),
            start,
            end,
        )
    }
}

@Composable
internal fun LibraryItemMetadata(
    item: HistoryItem,
    projectName: String? = null,
    formattedTimestamp: String = remember(item.timestampEpochMillis) {
        formatLibraryTimestamp(item.timestampEpochMillis)
    },
    formattedDuration: String = remember(item.durationMillis) {
        formatRecordingTimer(item.durationMillis)
    },
) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(
            text = formattedTimestamp,
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            text = "·",
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.5f),
        )
        Text(
            text = formattedDuration,
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.primary,
            fontWeight = FontWeight.SemiBold,
        )
        if (item.status == HistoryItemStatus.DRAFT) {
            Surface(
                shape = RoundedCornerShape(6.dp),
                color = MaterialTheme.colorScheme.tertiaryContainer,
                contentColor = MaterialTheme.colorScheme.onTertiaryContainer,
            ) {
                Text(
                    text = stringResource(R.string.library_status_draft),
                    style = MaterialTheme.typography.labelSmall,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                )
            }
        } else if (!projectName.isNullOrBlank()) {
            Surface(
                shape = RoundedCornerShape(6.dp),
                color = MaterialTheme.colorScheme.surfaceContainerHighest,
                contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
            ) {
                Text(
                    text = projectName,
                    style = MaterialTheme.typography.labelSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                )
            }
        }
    }
}
