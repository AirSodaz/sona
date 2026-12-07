package com.sona.android.app.navigation

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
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
import androidx.compose.ui.unit.dp
import com.sona.android.app.composition.RecordingChromeState
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.emptyFlow

/**
 * Layout and styling defaults for the Material 3 Expressive large-screen split navigation rail.
 */
object SonaNavigationRailDefaults {
    val ContainerShape = SonaNavChromeTokens.ContainerShape
    val PillShape = SonaNavChromeTokens.PillShape
    val CaptureShape = SonaNavChromeTokens.CaptureShape
    val Elevation = SonaNavChromeTokens.Elevation
    val OuterStartMargin = 12.dp
    val OuterEndMargin = 12.dp
    val OuterVerticalMargin = 12.dp
    val CreateButtonSize = SonaNavChromeTokens.CreateButtonSize
    val ItemSpacing = SonaNavChromeTokens.ItemSpacing
    val PillMinWidth = 76.dp
    val ItemMinWidth = 64.dp
    val ItemMinHeight = 52.dp
}

/**
 * Start-side Material 3 Expressive split floating navigation rail for Expanded windows (>= 840dp).
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SonaNavigationRail(
    currentRoute: String?,
    onDestinationSelected: (SonaDestination) -> Unit,
    onCreateClick: () -> Unit,
    modifier: Modifier = Modifier,
    recordingChrome: RecordingChromeState = RecordingChromeState(),
    elapsedMillisFlow: Flow<Long> = emptyFlow(),
    showCreateAction: Boolean = true,
    hideCreateButton: Boolean = false,
    onCreateAnchorBoundsChanged: (Rect) -> Unit = {},
    destinations: List<SonaDestination> = SonaDestination.entries,
    visible: Boolean = true,
) {
    val motionScheme = MaterialTheme.motionScheme

    AnimatedVisibility(
        visible = visible,
        enter = slideInHorizontally(
            initialOffsetX = { -it },
            animationSpec = motionScheme.defaultSpatialSpec(),
        ) + expandHorizontally(
            expandFrom = Alignment.Start,
            clip = false,
            animationSpec = motionScheme.defaultSpatialSpec(),
        ) + fadeIn(
            animationSpec = motionScheme.defaultEffectsSpec(),
        ),
        exit = slideOutHorizontally(
            targetOffsetX = { -it },
            animationSpec = motionScheme.fastSpatialSpec(),
        ) + shrinkHorizontally(
            shrinkTowards = Alignment.Start,
            clip = false,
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
                ),
            contentAlignment = Alignment.Center,
        ) {
            val actionRevealState = animateFloatAsState(
                targetValue = if (showCreateAction) 1f else 0f,
                animationSpec = motionScheme.fastSpatialSpec(),
                label = "navigationRailCreateReveal",
            )
            val hideCreateEffective by remember(hideCreateButton, actionRevealState) {
                derivedStateOf { hideCreateButton || actionRevealState.value <= 0.01f }
            }
            val selectedIndex = destinations.indexOfFirst { it.matches(currentRoute) }
                .coerceAtLeast(0)
            val slotBounds = remember { mutableStateMapOf<Int, Rect>() }
            var pillColumnCoordinates by remember { mutableStateOf<LayoutCoordinates?>(null) }
            val indicatorRectProvider = rememberSlidingIndicatorRectProvider(
                selectedIndex = selectedIndex,
                slotBounds = slotBounds,
                isHorizontal = false,
            )

            SonaAdaptiveActionRowOrColumnLayout(
                revealProgressProvider = { actionRevealState.value },
                itemSpacing = SonaNavigationRailDefaults.ItemSpacing,
                isHorizontal = false,
                actionBeforeNav = true,
                modifier = Modifier
                    .verticalScroll(rememberScrollState())
                    .padding(
                        start = SonaNavigationRailDefaults.OuterStartMargin,
                        end = SonaNavigationRailDefaults.OuterEndMargin,
                        top = SonaNavigationRailDefaults.OuterVerticalMargin,
                        bottom = SonaNavigationRailDefaults.OuterVerticalMargin,
                    ),
                actionContent = {
                    SonaCreateActionButton(
                        recordingChrome = recordingChrome,
                        elapsedMillisFlow = elapsedMillisFlow,
                        hideButton = hideCreateEffective,
                        verticalActiveLayout = true,
                        onClick = onCreateClick,
                        onBoundsChanged = onCreateAnchorBoundsChanged,
                    )
                },
                navContent = {
                    Surface(
                        modifier = Modifier
                            .widthIn(min = SonaNavigationRailDefaults.PillMinWidth)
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
                                .padding(SonaNavChromeTokens.PillContainerPadding)
                                .onGloballyPositioned { pillColumnCoordinates = it }
                                .sonaSlidingPillIndicatorBackground(
                                    indicatorRectProvider = indicatorRectProvider,
                                    indicatorColor = MaterialTheme.colorScheme.primaryContainer,
                                ),
                            verticalArrangement = Arrangement.spacedBy(SonaNavChromeTokens.PillItemSpacing),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            destinations.forEachIndexed { index, destination ->
                                SonaNavigationPillItem(
                                    destination = destination,
                                    isSelected = destination.matches(currentRoute),
                                    minWidth = SonaNavigationRailDefaults.ItemMinWidth,
                                    minHeight = SonaNavigationRailDefaults.ItemMinHeight,
                                    horizontalPadding = 8.dp,
                                    verticalPadding = 8.dp,
                                    showLabel = true,
                                    containerCoordinatesProvider = { pillColumnCoordinates },
                                    onBoundsInContainerChanged = { bounds ->
                                        slotBounds[index] = bounds
                                    },
                                    onClick = { onDestinationSelected(destination) },
                                )
                            }
                        }
                    }
                },
            )
        }
    }
}
