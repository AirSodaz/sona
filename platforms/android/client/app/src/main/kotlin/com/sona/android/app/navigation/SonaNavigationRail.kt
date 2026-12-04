package com.sona.android.app.navigation

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.dp
import com.sona.android.application.recording.LiveRecordingState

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
 *
 * Vertically centered and content-hugging, pairing a detached `+` create / active recording timer
 * capsule above a rounded navigation pill (`Library`, `Settings`).
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SonaNavigationRail(
    currentRoute: String?,
    onDestinationSelected: (SonaDestination) -> Unit,
    onCreateClick: () -> Unit,
    modifier: Modifier = Modifier,
    recordingState: LiveRecordingState = LiveRecordingState.Idle,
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
            Column(
                modifier = Modifier
                    .verticalScroll(rememberScrollState())
                    .padding(
                        start = SonaNavigationRailDefaults.OuterStartMargin,
                        end = SonaNavigationRailDefaults.OuterEndMargin,
                        top = SonaNavigationRailDefaults.OuterVerticalMargin,
                        bottom = SonaNavigationRailDefaults.OuterVerticalMargin,
                    ),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                AnimatedVisibility(
                    visible = showCreateAction,
                    enter = expandVertically(
                        expandFrom = Alignment.CenterVertically,
                        clip = false,
                        animationSpec = motionScheme.fastSpatialSpec(),
                    ) + fadeIn(
                        animationSpec = motionScheme.fastEffectsSpec(),
                    ) + scaleIn(
                        initialScale = 0.85f,
                        animationSpec = motionScheme.fastSpatialSpec(),
                    ),
                    exit = shrinkVertically(
                        shrinkTowards = Alignment.CenterVertically,
                        clip = false,
                        animationSpec = motionScheme.fastSpatialSpec(),
                    ) + fadeOut(
                        animationSpec = motionScheme.fastEffectsSpec(),
                    ) + scaleOut(
                        targetScale = 0.85f,
                        animationSpec = motionScheme.fastSpatialSpec(),
                    ),
                ) {
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        SonaCreateActionButton(
                            recordingState = recordingState,
                            hideButton = hideCreateButton,
                            onClick = onCreateClick,
                            onBoundsChanged = onCreateAnchorBoundsChanged,
                        )
                        Spacer(modifier = Modifier.height(SonaNavigationRailDefaults.ItemSpacing))
                    }
                }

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
                        modifier = Modifier.padding(SonaNavChromeTokens.PillContainerPadding),
                        verticalArrangement = Arrangement.spacedBy(SonaNavChromeTokens.PillItemSpacing),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        destinations.forEach { destination ->
                            SonaNavigationPillItem(
                                destination = destination,
                                isSelected = destination.matches(currentRoute),
                                minWidth = SonaNavigationRailDefaults.ItemMinWidth,
                                minHeight = SonaNavigationRailDefaults.ItemMinHeight,
                                horizontalPadding = 8.dp,
                                verticalPadding = 8.dp,
                                showLabel = true,
                                onClick = { onDestinationSelected(destination) },
                            )
                        }
                    }
                }
            }
        }
    }
}
