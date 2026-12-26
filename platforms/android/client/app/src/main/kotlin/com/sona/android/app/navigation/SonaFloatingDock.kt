package com.sona.android.app.navigation

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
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
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.composition.RecordingChromeState
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.emptyFlow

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
 * Layout and styling defaults for the `prism_ui` non-glass centered floating dock.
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
        @Suppress("UNUSED_PARAMETER") sectionArg: String? = null,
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
 * Centered split floating dock pairing a `prism_ui`-modeled non-glass fluid navigation pill
 * (press swell, lifted jelly lens, drag-to-scrub with edge rubber-band stretch, and per-pixel
 * lens tint/magnification) with a detached elastic `+` create button.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SonaFloatingDock(
    currentRoute: String?,
    onDestinationSelected: (SonaDestination) -> Unit,
    onCreateClick: () -> Unit,
    modifier: Modifier = Modifier,
    onDestinationReselected: (SonaDestination) -> Unit = {},
    recordingChrome: RecordingChromeState = RecordingChromeState(),
    elapsedMillisFlow: Flow<Long> = emptyFlow(),
    showCreateAction: Boolean = true,
    hideCreateButton: Boolean = false,
    onCreateAnchorBoundsChanged: (Rect) -> Unit = {},
    currentSectionArg: String? = null,
    destinations: List<SonaDestination> = SonaDestination.entries,
    visible: Boolean = SonaFloatingDockDefaults.shouldShow(currentRoute, currentSectionArg),
    canDragTabs: Boolean = false,
    onTabScrubStart: () -> Unit = {},
    onTabScrubProgress: (Float) -> Unit = {},
    onTabScrubEnd: (progress: Float, velocityPxPerSec: Float, startIndex: Int) -> Unit = { _, _, _ -> },
    onQuickSelectDragStart: () -> Unit = {},
    onQuickSelectDragMove: (Offset) -> Unit = {},
    onQuickSelectDragEnd: () -> Unit = {},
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
            val isRecordingActive = recordingChrome.isActive
            val layoutSpec = SonaFloatingDockDefaults.resolveLayoutSpec(
                availableWidthDp = maxWidth,
                fontScale = LocalDensity.current.fontScale,
                isActiveRecording = isRecordingActive,
            )

            val actionRevealState = animateFloatAsState(
                targetValue = if (showCreateAction) 1f else 0f,
                animationSpec = motionScheme.fastSpatialSpec(),
                label = "floatingDockCreateReveal",
            )
            val hideCreateEffective by remember(hideCreateButton, actionRevealState) {
                derivedStateOf { hideCreateButton || actionRevealState.value <= 0.01f }
            }
            val selectedIndex = destinations.indexOfFirst { it.matches(currentRoute) }
                .coerceAtLeast(0)

            val dockState = rememberSonaPrismDockState(
                selectedIndex = selectedIndex,
                isHorizontal = true,
            )
            val dockCallbacks = remember(
                destinations,
                onDestinationSelected,
                onDestinationReselected,
                onTabScrubStart,
                onTabScrubProgress,
                onTabScrubEnd,
            ) {
                SonaPrismDockCallbacks(
                    onSelectIndex = { idx ->
                        destinations.getOrNull(idx)?.let(onDestinationSelected)
                    },
                    onReselectIndex = { idx ->
                        destinations.getOrNull(idx)?.let(onDestinationReselected)
                    },
                    onScrubStart = onTabScrubStart,
                    onScrubProgress = onTabScrubProgress,
                    onScrubEnd = { targetIndex, _, startIndex ->
                        // Emit exact projected target index so host peer-page snap matches the
                        // dock lens landing destination 1:1.
                        onTabScrubEnd(targetIndex.toFloat(), 0f, startIndex)
                    },
                )
            }

            SonaAdaptiveActionRowOrColumnLayout(
                revealProgressProvider = { actionRevealState.value },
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
                    SonaPrismDockSurface(
                        state = dockState,
                        selectedIndex = selectedIndex,
                        itemCount = destinations.size,
                        canScrubHost = canDragTabs && destinations.size > 1,
                        callbacks = dockCallbacks,
                        containerShape = SonaFloatingDockDefaults.ContainerShape,
                        elevation = SonaFloatingDockDefaults.Elevation,
                        modifier = Modifier
                            .fillMaxHeight()
                            .defaultMinSize(minHeight = SonaFloatingDockDefaults.DockHeight),
                    ) { isLensOverlay, contentColor, contentScaleProvider ->
                        Row(
                            modifier = Modifier
                                .wrapContentWidth()
                                .fillMaxHeight(),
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
                                    contentColor = contentColor,
                                    contentScaleProvider = contentScaleProvider,
                                    exposeSemantics = !isLensOverlay,
                                    containerCoordinatesProvider = if (!isLensOverlay) {
                                        { dockState.containerCoordinates }
                                    } else {
                                        null
                                    },
                                    onBoundsInContainerChanged = if (!isLensOverlay) {
                                        { bounds -> dockState.slotBounds[index] = bounds }
                                    } else {
                                        null
                                    },
                                    onClick = {
                                        if (destination.matches(currentRoute)) {
                                            onDestinationReselected(destination)
                                        } else {
                                            onDestinationSelected(destination)
                                        }
                                    },
                                    modifier = Modifier.fillMaxHeight(),
                                )
                            }
                        }
                    }
                },
                actionContent = {
                    SonaCreateActionButton(
                        recordingChrome = recordingChrome,
                        elapsedMillisFlow = elapsedMillisFlow,
                        hideButton = hideCreateEffective,
                        timerHorizontalPadding = layoutSpec.timerHorizontalPadding,
                        onClick = onCreateClick,
                        onBoundsChanged = onCreateAnchorBoundsChanged,
                        enableQuickSelectDrag = true,
                        onQuickSelectDragStart = onQuickSelectDragStart,
                        onQuickSelectDragMove = onQuickSelectDragMove,
                        onQuickSelectDragEnd = onQuickSelectDragEnd,
                        modifier = Modifier.fillMaxHeight(),
                    )
                },
            )
        }
    }
}
