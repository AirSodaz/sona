package com.sona.android.app.navigation

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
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

@Immutable
internal data class SonaFloatingDockLayoutSpec(
    val tabMinWidth: Dp,
    val tabHorizontalPadding: Dp,
    val itemSpacing: Dp,
    val horizontalMargin: Dp,
    val timerHorizontalPadding: Dp,
    val showTabLabels: Boolean,
)

/**
 * Layout and styling defaults for the Material 3 Expressive centered floating dock.
 */
object SonaFloatingDockDefaults {
    val ContainerShape = RoundedCornerShape(32.dp)
    val PillShape = RoundedCornerShape(22.dp)
    val CaptureShape = RoundedCornerShape(28.dp)
    val ExpandedCreateCornerRadius = 20.dp
    val IdleCreateCornerRadius = 28.dp
    val Elevation = 6.dp
    val HorizontalMargin = 16.dp
    val CompactHorizontalMargin = 12.dp
    val BottomMargin = 12.dp
    val DockHeight = 62.dp
    val CreateButtonSize = 62.dp
    val ItemSpacing = 10.dp
    val CompactItemSpacing = 8.dp
    val TabMinWidth = 72.dp
    val CompactTabMinWidth = 64.dp
    val IconOnlyTabMinWidth = 52.dp
    val StandardTimerHorizontalPadding = 18.dp
    val CompactTimerHorizontalPadding = 14.dp
    val ExtraNarrowThreshold = 340.dp
    val IconOnlyActiveThreshold = 300.dp
    val IconOnlyIdleThreshold = 260.dp

    fun shouldShow(route: String?, sectionArg: String? = null): Boolean =
        SonaNavMotion.isRootTab(route, sectionArg)

    internal fun resolveLayoutSpec(
        availableWidthDp: Dp,
        fontScale: Float = 1f,
        isActiveRecording: Boolean = false,
    ): SonaFloatingDockLayoutSpec {
        val safeFontScale = fontScale.coerceAtLeast(1f)
        val effectiveWidthDp = (availableWidthDp.value / safeFontScale).dp
        val isExtraNarrow = effectiveWidthDp < ExtraNarrowThreshold
        val iconOnly = (isActiveRecording && effectiveWidthDp < IconOnlyActiveThreshold) ||
            effectiveWidthDp < IconOnlyIdleThreshold
        return when {
            iconOnly -> SonaFloatingDockLayoutSpec(
                tabMinWidth = IconOnlyTabMinWidth,
                tabHorizontalPadding = 8.dp,
                itemSpacing = CompactItemSpacing,
                horizontalMargin = CompactHorizontalMargin,
                timerHorizontalPadding = CompactTimerHorizontalPadding,
                showTabLabels = false,
            )
            isExtraNarrow -> SonaFloatingDockLayoutSpec(
                tabMinWidth = CompactTabMinWidth,
                tabHorizontalPadding = 10.dp,
                itemSpacing = CompactItemSpacing,
                horizontalMargin = CompactHorizontalMargin,
                timerHorizontalPadding = CompactTimerHorizontalPadding,
                showTabLabels = true,
            )
            else -> SonaFloatingDockLayoutSpec(
                tabMinWidth = TabMinWidth,
                tabHorizontalPadding = 14.dp,
                itemSpacing = ItemSpacing,
                horizontalMargin = HorizontalMargin,
                timerHorizontalPadding = StandardTimerHorizontalPadding,
                showTabLabels = true,
            )
        }
    }
}

/**
 * Material 3 Expressive centered split floating dock pairing a content-hugging navigation pill
 * (`Library` + `Settings` with compact icon-above-label tabs) and a detached `+` create button
 * (morphs upward into Live recording / Batch transcription choices, or morphs into the active
 * recording timer capsule while recording is running).
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SonaFloatingDock(
    currentRoute: String?,
    onDestinationSelected: (SonaDestination) -> Unit,
    onCreateClick: () -> Unit,
    modifier: Modifier = Modifier,
    recordingState: LiveRecordingState = LiveRecordingState.Idle,
    hideCreateButton: Boolean = false,
    onCreateAnchorBoundsChanged: (Rect) -> Unit = {},
    currentSectionArg: String? = null,
    destinations: List<SonaDestination> = SonaDestination.entries,
    visible: Boolean = SonaFloatingDockDefaults.shouldShow(currentRoute, currentSectionArg),
) {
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
            val isRecordingActive = recordingState.isCaptureActive()
            val layoutSpec = SonaFloatingDockDefaults.resolveLayoutSpec(
                availableWidthDp = maxWidth,
                fontScale = LocalDensity.current.fontScale,
                isActiveRecording = isRecordingActive,
            )

            Row(
                modifier = Modifier
                    .padding(
                        horizontal = layoutSpec.horizontalMargin,
                        vertical = SonaFloatingDockDefaults.BottomMargin,
                    )
                    .wrapContentWidth()
                    .height(IntrinsicSize.Min)
                    .defaultMinSize(minHeight = SonaFloatingDockDefaults.DockHeight),
                horizontalArrangement = Arrangement.spacedBy(layoutSpec.itemSpacing),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                // Content-hugging Navigation Pill (Library + Settings)
                Surface(
                    modifier = Modifier
                        .weight(1f, fill = false)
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
                            .wrapContentWidth()
                            .padding(horizontal = 6.dp, vertical = 6.dp),
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        destinations.forEach { destination ->
                            val isSelected = destination.matches(currentRoute)
                            SonaFloatingDockItem(
                                destination = destination,
                                isSelected = isSelected,
                                minWidth = layoutSpec.tabMinWidth,
                                horizontalPadding = layoutSpec.tabHorizontalPadding,
                                showLabel = layoutSpec.showTabLabels,
                                onClick = { onDestinationSelected(destination) },
                                modifier = Modifier.fillMaxHeight(),
                            )
                        }
                    }
                }

                // Detached Create / Active Recording Action Button
                FloatingCreateActionButton(
                    recordingState = recordingState,
                    hideButton = hideCreateButton,
                    timerHorizontalPadding = layoutSpec.timerHorizontalPadding,
                    onClick = onCreateClick,
                    onBoundsChanged = onCreateAnchorBoundsChanged,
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
    minWidth: Dp,
    horizontalPadding: Dp,
    showLabel: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val label = stringResource(destination.labelRes)
    val appearance = rememberNavItemAppearance(isSelected)

    Box(
        modifier = modifier
            .defaultMinSize(minWidth = minWidth)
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
            .semantics {
                selected = isSelected
                if (!showLabel) {
                    contentDescription = label
                }
            }
            .padding(horizontal = horizontalPadding, vertical = 4.dp),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
            modifier = Modifier
                .graphicsLayer {
                    scaleX = appearance.scale
                    scaleY = appearance.scale
                }
                .alpha(if (isSelected) 1f else 0.86f),
        ) {
            Icon(
                imageVector = destination.icon,
                contentDescription = null,
                tint = appearance.contentColor,
                modifier = Modifier.size(if (showLabel) 20.dp else 22.dp),
            )
            if (showLabel) {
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
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun FloatingCreateActionButton(
    recordingState: LiveRecordingState,
    hideButton: Boolean,
    timerHorizontalPadding: Dp,
    onClick: () -> Unit,
    onBoundsChanged: (Rect) -> Unit,
    modifier: Modifier = Modifier,
) {
    val isActive = recordingState.isCaptureActive()
    val isPaused = (recordingState as? LiveRecordingState.Recording)?.isPaused == true
    val elapsedMillis = (recordingState as? LiveRecordingState.Recording)?.elapsedMillis ?: 0L
    val motionScheme = MaterialTheme.motionScheme
    val colors = rememberCaptureCapsuleColors(
        isActive = isActive,
        isPaused = isPaused,
    )
    val shape = SonaFloatingDockDefaults.CaptureShape

    val buttonDescription = if (isActive) {
        stringResource(R.string.recording_active)
    } else {
        stringResource(R.string.create_action_description)
    }

    Surface(
        onClick = onClick,
        enabled = !hideButton,
        modifier = modifier
            .defaultMinSize(
                minWidth = SonaFloatingDockDefaults.CreateButtonSize,
                minHeight = SonaFloatingDockDefaults.DockHeight,
            )
            .onGloballyPositioned { coordinates ->
                onBoundsChanged(coordinates.boundsInRoot())
            }
            .graphicsLayer { alpha = if (hideButton) 0f else 1f }
            .animateContentSize(animationSpec = motionScheme.fastSpatialSpec())
            .then(
                if (hideButton) {
                    Modifier.clearAndSetSemantics {}
                } else {
                    Modifier.semantics { contentDescription = buttonDescription }
                },
            ),
        shape = shape,
        color = colors.containerColor,
        contentColor = colors.contentColor,
        shadowElevation = SonaFloatingDockDefaults.Elevation,
    ) {
        AnimatedContent(
            targetState = isActive,
            transitionSpec = {
                fadeIn(animationSpec = motionScheme.fastEffectsSpec()) togetherWith
                    fadeOut(animationSpec = motionScheme.fastEffectsSpec())
            },
            contentAlignment = Alignment.Center,
            label = "floatingCreateContent",
        ) { active ->
            if (active) {
                Row(
                    modifier = Modifier
                        .defaultMinSize(minHeight = SonaFloatingDockDefaults.DockHeight)
                        .padding(horizontal = timerHorizontalPadding, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                ) {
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
                }
            } else {
                Box(
                    modifier = Modifier.size(SonaFloatingDockDefaults.CreateButtonSize),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Add,
                        contentDescription = null,
                        modifier = Modifier.size(24.dp),
                    )
                }
            }
        }
    }
}
