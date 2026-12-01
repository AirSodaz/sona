package com.sona.android.app.navigation

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.sona.android.app.R
import com.sona.android.app.feature.recording.formatRecordingTimer
import com.sona.android.application.recording.LiveRecordingState

/**
 * Layout and styling defaults for the Material 3 Expressive floating capture & navigation dock.
 */
object SonaFloatingDockDefaults {
    val ContainerShape = RoundedCornerShape(32.dp)
    val PillShape = RoundedCornerShape(22.dp)
    val CaptureShape = RoundedCornerShape(28.dp)
    val Elevation = 6.dp
    val HorizontalMargin = 16.dp
    val BottomMargin = 12.dp
    val MaxWidth = 480.dp
    val DockHeight = 62.dp

    val NarrowHorizontalMargin = 12.dp
    val NarrowBottomMargin = 10.dp
    val NarrowItemSpacing = 8.dp
    val NarrowActionSize = 56.dp

    fun shouldShow(route: String?, sectionArg: String? = null): Boolean =
        SonaNavMotion.isRootTab(route, sectionArg)

    fun resolveDockLayoutMode(
        availableWidthDp: Dp,
        fontScale: Float = 1f,
        isActiveRecording: Boolean = false,
    ): SonaDockLayoutMode = SonaAdaptiveNavigationPolicy.resolveDockLayoutMode(
        availableWidthDp = availableWidthDp,
        fontScale = fontScale,
        isActiveRecording = isActiveRecording,
    )
}

/**
 * Material 3 Expressive floating dock pairing the 2-destination navigation pill
 * (`Library` + `Settings`) with a global quick-capture capsule (tap to record immediately,
 * long-press or tap the adjacent file-import button to transcribe an audio file).
 *
 * On narrow widths or elevated font scales, switches automatically to [SonaDockLayoutMode.COMPACT_NARROW]
 * (vertical icon-above-label tabs and an icon-only idle capture pill) so destination labels remain legible
 * without truncation.
 */
@OptIn(ExperimentalFoundationApi::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SonaFloatingDock(
    currentRoute: String?,
    onDestinationSelected: (SonaDestination) -> Unit,
    onRecordClick: () -> Unit,
    onImportAudioClick: () -> Unit,
    modifier: Modifier = Modifier,
    recordingState: LiveRecordingState = LiveRecordingState.Idle,
    currentSectionArg: String? = null,
    destinations: List<SonaDestination> = SonaDestination.entries,
    visible: Boolean = SonaFloatingDockDefaults.shouldShow(currentRoute, currentSectionArg),
) {
    val isActiveRecording = recordingState.isCaptureActive()
    val motionScheme = MaterialTheme.motionScheme

    AnimatedVisibility(
        visible = visible,
        enter = slideInVertically(
            initialOffsetY = { it },
            animationSpec = motionScheme.defaultSpatialSpec(),
        ) + fadeIn(
            animationSpec = motionScheme.defaultEffectsSpec(),
        ),
        exit = slideOutVertically(
            targetOffsetY = { it },
            animationSpec = motionScheme.fastSpatialSpec(),
        ) + fadeOut(
            animationSpec = motionScheme.fastEffectsSpec(),
        ),
        modifier = modifier,
    ) {
        BoxWithConstraints(
            modifier = Modifier
                .fillMaxWidth()
                .windowInsetsPadding(WindowInsets.navigationBars),
            contentAlignment = Alignment.BottomCenter,
        ) {
            val fontScale = LocalDensity.current.fontScale
            val layoutMode = SonaFloatingDockDefaults.resolveDockLayoutMode(
                availableWidthDp = maxWidth,
                fontScale = fontScale,
                isActiveRecording = isActiveRecording,
            )
            val isNarrow = layoutMode == SonaDockLayoutMode.COMPACT_NARROW
            val horizontalMargin = if (isNarrow) {
                SonaFloatingDockDefaults.NarrowHorizontalMargin
            } else {
                SonaFloatingDockDefaults.HorizontalMargin
            }
            val bottomMargin = if (isNarrow) {
                SonaFloatingDockDefaults.NarrowBottomMargin
            } else {
                SonaFloatingDockDefaults.BottomMargin
            }
            val rowSpacing = if (isNarrow) {
                SonaFloatingDockDefaults.NarrowItemSpacing
            } else {
                10.dp
            }
            val importButtonSize = if (isNarrow) {
                SonaFloatingDockDefaults.NarrowActionSize
            } else {
                SonaFloatingDockDefaults.DockHeight
            }

            Row(
                modifier = Modifier
                    .padding(horizontal = horizontalMargin, vertical = bottomMargin)
                    .widthIn(max = SonaFloatingDockDefaults.MaxWidth)
                    .fillMaxWidth()
                    .height(IntrinsicSize.Min)
                    .defaultMinSize(minHeight = SonaFloatingDockDefaults.DockHeight),
                horizontalArrangement = Arrangement.spacedBy(rowSpacing),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                // Navigation Pill (Library + Settings)
                Surface(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .defaultMinSize(minHeight = SonaFloatingDockDefaults.DockHeight)
                        .shadow(
                            elevation = SonaFloatingDockDefaults.Elevation,
                            shape = SonaFloatingDockDefaults.ContainerShape,
                            clip = false,
                        ),
                    shape = SonaFloatingDockDefaults.ContainerShape,
                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                    tonalElevation = 2.dp,
                    shadowElevation = 0.dp,
                    border = BorderStroke(
                        width = 0.8.dp,
                        color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f),
                    ),
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 6.dp, vertical = 6.dp),
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        destinations.forEach { destination ->
                            val isSelected = destination.matches(currentRoute)
                            SonaFloatingDockItem(
                                destination = destination,
                                isSelected = isSelected,
                                isCompactVertical = isNarrow,
                                onClick = { onDestinationSelected(destination) },
                                modifier = Modifier
                                    .weight(1f)
                                    .fillMaxHeight(),
                            )
                        }
                    }
                }

                // File Import Quick Button (shown when not actively recording)
                ImportAudioQuickButton(
                    visible = !isActiveRecording,
                    onClick = onImportAudioClick,
                    buttonSize = importButtonSize,
                    iconSize = if (isNarrow) 20.dp else 22.dp,
                    enter = fadeIn(animationSpec = motionScheme.fastEffectsSpec()) +
                        expandHorizontally(
                            expandFrom = Alignment.End,
                            animationSpec = motionScheme.fastSpatialSpec(),
                        ),
                    exit = fadeOut(animationSpec = motionScheme.fastEffectsSpec()) +
                        shrinkHorizontally(
                            shrinkTowards = Alignment.End,
                            animationSpec = motionScheme.fastSpatialSpec(),
                        ),
                )

                // Expressive Record Capsule
                RecordCaptureCapsule(
                    recordingState = recordingState,
                    compactIdle = isNarrow,
                    onClick = onRecordClick,
                    onLongClick = onImportAudioClick,
                    modifier = Modifier.fillMaxHeight(),
                )
            }
        }
    }
}

@Composable
private fun SonaFloatingDockItem(
    destination: SonaDestination,
    isSelected: Boolean,
    isCompactVertical: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val label = stringResource(destination.labelRes)
    val appearance = rememberNavItemAppearance(isSelected)

    Box(
        modifier = modifier
            .clip(SonaFloatingDockDefaults.PillShape)
            .background(
                color = appearance.containerColor,
                shape = SonaFloatingDockDefaults.PillShape,
            )
            .clickable(
                interactionSource = interactionSource,
                indication = ripple(bounded = true),
                role = Role.Tab,
                onClick = onClick,
            )
            .semantics { selected = isSelected }
            .padding(
                horizontal = if (isCompactVertical) 6.dp else 10.dp,
                vertical = if (isCompactVertical) 4.dp else 0.dp,
            ),
        contentAlignment = Alignment.Center,
    ) {
        val animatedModifier = Modifier
            .graphicsLayer {
                scaleX = appearance.scale
                scaleY = appearance.scale
            }
            .alpha(if (isSelected) 1f else 0.86f)

        if (isCompactVertical) {
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
                modifier = animatedModifier,
            ) {
                Icon(
                    imageVector = destination.icon,
                    contentDescription = null,
                    tint = appearance.contentColor,
                    modifier = Modifier.size(19.dp),
                )
                Spacer(modifier = Modifier.height(2.dp))
                Text(
                    text = label,
                    color = appearance.contentColor,
                    fontSize = 11.sp,
                    lineHeight = 13.sp,
                    fontWeight = if (isSelected) FontWeight.Bold else FontWeight.Medium,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        } else {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.Center,
                modifier = animatedModifier,
            ) {
                Icon(
                    imageVector = destination.icon,
                    contentDescription = null,
                    tint = appearance.contentColor,
                    modifier = Modifier.size(20.dp),
                )
                Spacer(modifier = Modifier.width(6.dp))
                Text(
                    text = label,
                    color = appearance.contentColor,
                    fontSize = 13.sp,
                    fontWeight = if (isSelected) FontWeight.Bold else FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun RecordCaptureCapsule(
    recordingState: LiveRecordingState,
    compactIdle: Boolean,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val isActive = recordingState.isCaptureActive()
    val isPaused = (recordingState as? LiveRecordingState.Recording)?.isPaused == true
    val elapsedMillis = (recordingState as? LiveRecordingState.Recording)?.elapsedMillis ?: 0L
    val motionScheme = MaterialTheme.motionScheme
    val colors = rememberCaptureCapsuleColors(isActive = isActive, isPaused = isPaused)

    val recordActionLabel = stringResource(R.string.action_record)
    val longClickLabel = stringResource(R.string.file_select_audio)
    val capsuleDescription = if (isActive) {
        stringResource(R.string.recording_active)
    } else {
        stringResource(R.string.record_action_description)
    }

    Surface(
        modifier = modifier
            .defaultMinSize(
                minWidth = if (compactIdle && !isActive) {
                    SonaFloatingDockDefaults.NarrowActionSize
                } else {
                    0.dp
                },
                minHeight = SonaFloatingDockDefaults.DockHeight,
            )
            .shadow(
                elevation = SonaFloatingDockDefaults.Elevation,
                shape = SonaFloatingDockDefaults.CaptureShape,
                clip = false,
            )
            .clip(SonaFloatingDockDefaults.CaptureShape)
            .combinedClickable(
                role = Role.Button,
                onClick = onClick,
                onLongClick = onLongClick,
                onLongClickLabel = longClickLabel,
            )
            .semantics { contentDescription = capsuleDescription },
        shape = SonaFloatingDockDefaults.CaptureShape,
        color = colors.containerColor,
        contentColor = colors.contentColor,
    ) {
        AnimatedContent(
            targetState = isActive to compactIdle,
            transitionSpec = {
                fadeIn(animationSpec = motionScheme.fastEffectsSpec()) togetherWith
                    fadeOut(animationSpec = motionScheme.fastEffectsSpec())
            },
            label = "captureCapsuleContent",
        ) { (active, isCompactLayout) ->
            val iconOnlyIdle = !active && isCompactLayout
            val horizontalPadding = when {
                active && isCompactLayout -> 14.dp
                iconOnlyIdle -> 16.dp
                else -> 20.dp
            }
            Row(
                modifier = Modifier
                    .defaultMinSize(
                        minWidth = if (iconOnlyIdle) {
                            SonaFloatingDockDefaults.NarrowActionSize
                        } else {
                            0.dp
                        },
                        minHeight = SonaFloatingDockDefaults.DockHeight,
                    )
                    .padding(horizontal = horizontalPadding, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
            ) {
                if (active) {
                    RecordingPulseDot(
                        isPaused = isPaused,
                        color = colors.contentColor,
                    )
                    Text(
                        text = formatRecordingTimer(elapsedMillis),
                        style = MaterialTheme.typography.titleMedium.copy(
                            fontFeatureSettings = "tnum",
                        ),
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        softWrap = false,
                    )
                } else {
                    Icon(
                        imageVector = Icons.Rounded.Mic,
                        contentDescription = null,
                        modifier = Modifier.size(22.dp),
                    )
                    if (!iconOnlyIdle) {
                        Text(
                            text = recordActionLabel,
                            style = MaterialTheme.typography.labelLarge,
                            fontWeight = FontWeight.Bold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
    }
}
