package com.sona.android.app.navigation

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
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
    val ContainerShape = SonaNavChromeTokens.ContainerShape
    val PillShape = SonaNavChromeTokens.PillShape
    val CaptureShape = SonaNavChromeTokens.CaptureShape
    val ExpandedCreateCornerRadius = SonaNavChromeTokens.ExpandedCreateCornerRadius
    val IdleCreateCornerRadius = SonaNavChromeTokens.IdleCreateCornerRadius
    val Elevation = SonaNavChromeTokens.Elevation
    val HorizontalMargin = 16.dp
    val CompactHorizontalMargin = 12.dp
    val BottomMargin = 12.dp
    val DockHeight = SonaNavChromeTokens.CreateButtonSize
    val CreateButtonSize = SonaNavChromeTokens.CreateButtonSize
    val ItemSpacing = SonaNavChromeTokens.ItemSpacing
    val CompactItemSpacing = 8.dp
    val TabMinWidth = 72.dp
    val CompactTabMinWidth = 64.dp
    val IconOnlyTabMinWidth = 52.dp
    val StandardTimerHorizontalPadding = SonaNavChromeTokens.TimerHorizontalPadding
    val CompactTimerHorizontalPadding = 14.dp
    val ExtraNarrowThreshold = 340.dp
    val IconOnlyActiveThreshold = 300.dp
    val IconOnlyIdleThreshold = 260.dp

    fun shouldShow(
        route: String?,
        @Suppress("UNUSED_PARAMETER") sectionArg: String? = null
    ): Boolean =
        SonaDestination.entries.any { it.matches(route) }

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
 * Material 3 Expressive centered split floating dock pairing a persistent content-hugging
 * navigation pill (`Library` + `Settings`) and a conditional detached `+` create button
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
    showCreateAction: Boolean = true,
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

            val actionRevealProgress by animateFloatAsState(
                targetValue = if (showCreateAction) 1f else 0f,
                animationSpec = motionScheme.fastSpatialSpec(),
                label = "floatingDockCreateReveal",
            )
            val selectedIndex = destinations.indexOfFirst { it.matches(currentRoute) }
                .coerceAtLeast(0)
            val slotBounds = remember { mutableStateMapOf<Int, Rect>() }
            var pillRowCoordinates by remember { mutableStateOf<LayoutCoordinates?>(null) }
            val indicatorRectProvider = rememberSlidingIndicatorRectProvider(
                selectedIndex = selectedIndex,
                slotBounds = slotBounds,
                isHorizontal = true,
            )

            SonaAdaptiveActionRowOrColumnLayout(
                revealProgress = actionRevealProgress,
                itemSpacing = layoutSpec.itemSpacing,
                isHorizontal = true,
                actionBeforeNav = false,
                modifier = Modifier
                    .padding(
                        horizontal = layoutSpec.horizontalMargin,
                        vertical = SonaFloatingDockDefaults.BottomMargin,
                    )
                    .wrapContentWidth()
                    .height(IntrinsicSize.Min)
                    .defaultMinSize(minHeight = SonaFloatingDockDefaults.DockHeight),
                navContent = {
                    // Content-hugging Navigation Pill (Library + Settings)
                    Surface(
                        modifier = Modifier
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
                                .padding(SonaNavChromeTokens.PillContainerPadding)
                                .onGloballyPositioned { pillRowCoordinates = it }
                                .sonaSlidingPillIndicatorBackground(
                                    indicatorRectProvider = indicatorRectProvider,
                                    indicatorColor = MaterialTheme.colorScheme.primaryContainer,
                                ),
                            horizontalArrangement = Arrangement.spacedBy(SonaNavChromeTokens.PillItemSpacing),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            destinations.forEachIndexed { index, destination ->
                                SonaNavigationPillItem(
                                    destination = destination,
                                    isSelected = destination.matches(currentRoute),
                                    minWidth = layoutSpec.tabMinWidth,
                                    horizontalPadding = layoutSpec.tabHorizontalPadding,
                                    verticalPadding = 4.dp,
                                    showLabel = layoutSpec.showTabLabels,
                                    containerCoordinatesProvider = { pillRowCoordinates },
                                    onBoundsInContainerChanged = { bounds ->
                                        slotBounds[index] = bounds
                                    },
                                    onClick = { onDestinationSelected(destination) },
                                    modifier = Modifier.fillMaxHeight(),
                                )
                            }
                        }
                    }
                },
                actionContent = {
                    SonaCreateActionButton(
                        recordingState = recordingState,
                        hideButton = hideCreateButton || actionRevealProgress <= 0.01f,
                        timerHorizontalPadding = layoutSpec.timerHorizontalPadding,
                        onClick = onCreateClick,
                        onBoundsChanged = onCreateAnchorBoundsChanged,
                        modifier = Modifier.fillMaxHeight(),
                    )
                },
            )
        }
    }
}
