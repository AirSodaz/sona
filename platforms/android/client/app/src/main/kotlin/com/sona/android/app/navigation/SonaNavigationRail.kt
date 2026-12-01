package com.sona.android.app.navigation

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.sona.android.app.R
import com.sona.android.app.feature.recording.formatRecordingTimer
import com.sona.android.application.recording.LiveRecordingState

/**
 * Layout and styling defaults for the Material 3 Expressive large-screen navigation rail.
 */
object SonaNavigationRailDefaults {
    val RailWidth = 88.dp
    val ContainerShape = RoundedCornerShape(28.dp)
    val ItemHighlightShape = RoundedCornerShape(17.dp)
    val ItemTouchShape = RoundedCornerShape(18.dp)
    val FabShape = RoundedCornerShape(18.dp)
    val Elevation = 6.dp
    val OuterStartMargin = 12.dp
    val OuterVerticalMargin = 12.dp
    val FabWidth = 64.dp
    val FabMinHeight = 56.dp
    val ImportButtonSize = 48.dp
}

/**
 * Start-side Material 3 Expressive navigation rail for Medium and Expanded windows (>= 600dp).
 *
 * Hosts the primary Record FAB and secondary Import Audio action in the rail header, followed by
 * vertical root destinations (`Library`, `Settings`).
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SonaNavigationRail(
    currentRoute: String?,
    onDestinationSelected: (SonaDestination) -> Unit,
    onRecordClick: () -> Unit,
    onImportAudioClick: () -> Unit,
    modifier: Modifier = Modifier,
    recordingState: LiveRecordingState = LiveRecordingState.Idle,
    destinations: List<SonaDestination> = SonaDestination.entries,
    visible: Boolean = true,
) {
    val isActiveRecording = recordingState.isCaptureActive()
    val motionScheme = MaterialTheme.motionScheme

    AnimatedVisibility(
        visible = visible,
        enter = slideInHorizontally(
            initialOffsetX = { -it },
            animationSpec = motionScheme.defaultSpatialSpec(),
        ) + expandHorizontally(
            expandFrom = Alignment.Start,
            animationSpec = motionScheme.defaultSpatialSpec(),
        ) + fadeIn(
            animationSpec = motionScheme.defaultEffectsSpec(),
        ),
        exit = slideOutHorizontally(
            targetOffsetX = { -it },
            animationSpec = motionScheme.fastSpatialSpec(),
        ) + shrinkHorizontally(
            shrinkTowards = Alignment.Start,
            animationSpec = motionScheme.fastSpatialSpec(),
        ) + fadeOut(
            animationSpec = motionScheme.fastEffectsSpec(),
        ),
        modifier = modifier,
    ) {
        Box(
            modifier = Modifier
                .fillMaxHeight()
                .windowInsetsPadding(
                    WindowInsets.systemBars
                        .union(WindowInsets.displayCutout)
                        .only(WindowInsetsSides.Start + WindowInsetsSides.Vertical),
                )
                .padding(
                    start = SonaNavigationRailDefaults.OuterStartMargin,
                    top = SonaNavigationRailDefaults.OuterVerticalMargin,
                    bottom = SonaNavigationRailDefaults.OuterVerticalMargin,
                ),
        ) {
            Surface(
                modifier = Modifier
                    .width(SonaNavigationRailDefaults.RailWidth)
                    .fillMaxHeight()
                    .shadow(
                        elevation = SonaNavigationRailDefaults.Elevation,
                        shape = SonaNavigationRailDefaults.ContainerShape,
                        clip = false,
                    ),
                shape = SonaNavigationRailDefaults.ContainerShape,
                color = MaterialTheme.colorScheme.surfaceContainerHigh,
                tonalElevation = 2.dp,
                shadowElevation = 0.dp,
                border = BorderStroke(
                    width = 0.8.dp,
                    color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f),
                ),
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .verticalScroll(rememberScrollState())
                        .padding(horizontal = 8.dp, vertical = 14.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    RailRecordFab(
                        recordingState = recordingState,
                        onClick = onRecordClick,
                        onLongClick = onImportAudioClick,
                    )

                    ImportAudioQuickButton(
                        visible = !isActiveRecording,
                        onClick = onImportAudioClick,
                        buttonSize = SonaNavigationRailDefaults.ImportButtonSize,
                        iconSize = 20.dp,
                        elevation = 2.dp,
                        enter = fadeIn(animationSpec = motionScheme.fastEffectsSpec()) +
                            expandVertically(
                                expandFrom = Alignment.Top,
                                animationSpec = motionScheme.fastSpatialSpec(),
                            ),
                        exit = fadeOut(animationSpec = motionScheme.fastEffectsSpec()) +
                            shrinkVertically(
                                shrinkTowards = Alignment.Top,
                                animationSpec = motionScheme.fastSpatialSpec(),
                            ),
                        modifier = Modifier.padding(top = 10.dp),
                    )

                    Spacer(modifier = Modifier.height(20.dp))

                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        destinations.forEach { destination ->
                            SonaNavigationRailItem(
                                destination = destination,
                                isSelected = destination.matches(currentRoute),
                                onClick = { onDestinationSelected(destination) },
                            )
                        }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun RailRecordFab(
    recordingState: LiveRecordingState,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val isActive = recordingState.isCaptureActive()
    val isPaused = (recordingState as? LiveRecordingState.Recording)?.isPaused == true
    val elapsedMillis = (recordingState as? LiveRecordingState.Recording)?.elapsedMillis ?: 0L
    val motionScheme = MaterialTheme.motionScheme
    val colors = rememberCaptureCapsuleColors(isActive = isActive, isPaused = isPaused)

    val description = if (isActive) {
        stringResource(R.string.recording_active)
    } else {
        stringResource(R.string.record_action_description)
    }
    val longClickLabel = stringResource(R.string.file_select_audio)

    Surface(
        modifier = modifier
            .widthIn(min = SonaNavigationRailDefaults.FabWidth)
            .defaultMinSize(minHeight = SonaNavigationRailDefaults.FabMinHeight)
            .shadow(
                elevation = 4.dp,
                shape = SonaNavigationRailDefaults.FabShape,
                clip = false,
            )
            .clip(SonaNavigationRailDefaults.FabShape)
            .combinedClickable(
                role = Role.Button,
                onClick = onClick,
                onLongClick = onLongClick,
                onLongClickLabel = longClickLabel,
            )
            .semantics { contentDescription = description },
        shape = SonaNavigationRailDefaults.FabShape,
        color = colors.containerColor,
        contentColor = colors.contentColor,
    ) {
        AnimatedContent(
            targetState = isActive,
            transitionSpec = {
                fadeIn(animationSpec = motionScheme.fastEffectsSpec()) togetherWith
                    fadeOut(animationSpec = motionScheme.fastEffectsSpec())
            },
            label = "railRecordFabContent",
        ) { active ->
            Box(
                modifier = Modifier
                    .defaultMinSize(
                        minWidth = SonaNavigationRailDefaults.FabWidth,
                        minHeight = SonaNavigationRailDefaults.FabMinHeight,
                    )
                    .padding(horizontal = 6.dp, vertical = 8.dp),
                contentAlignment = Alignment.Center,
            ) {
                if (active) {
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(3.dp),
                    ) {
                        RecordingPulseDot(
                            isPaused = isPaused,
                            color = colors.contentColor,
                        )
                        Text(
                            text = formatRecordingTimer(elapsedMillis),
                            style = MaterialTheme.typography.labelMedium.copy(
                                fontFeatureSettings = "tnum",
                            ),
                            fontWeight = FontWeight.Bold,
                            maxLines = 1,
                            softWrap = false,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                } else {
                    Icon(
                        imageVector = Icons.Rounded.Mic,
                        contentDescription = null,
                        modifier = Modifier.size(24.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun SonaNavigationRailItem(
    destination: SonaDestination,
    isSelected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val label = stringResource(destination.labelRes)
    val appearance = rememberNavItemAppearance(isSelected)

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(SonaNavigationRailDefaults.ItemTouchShape)
            .clickable(
                interactionSource = interactionSource,
                indication = ripple(bounded = true),
                role = Role.Tab,
                onClick = onClick,
            )
            .semantics { selected = isSelected }
            .padding(vertical = 8.dp, horizontal = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            modifier = Modifier
                .width(56.dp)
                .height(34.dp)
                .clip(SonaNavigationRailDefaults.ItemHighlightShape)
                .background(
                    color = appearance.containerColor,
                    shape = SonaNavigationRailDefaults.ItemHighlightShape,
                ),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = destination.icon,
                contentDescription = null,
                tint = appearance.contentColor,
                modifier = Modifier
                    .size(22.dp)
                    .graphicsLayer {
                        scaleX = appearance.scale
                        scaleY = appearance.scale
                    }
                    .alpha(if (isSelected) 1f else 0.86f),
            )
        }
        Spacer(modifier = Modifier.height(4.dp))
        Text(
            text = label,
            color = appearance.contentColor,
            fontSize = 12.sp,
            lineHeight = 14.sp,
            fontWeight = if (isSelected) FontWeight.Bold else FontWeight.Medium,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.alpha(if (isSelected) 1f else 0.86f),
        )
    }
}
