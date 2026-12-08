package com.sona.android.app.navigation

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.horizontalDrag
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import com.sona.android.app.composition.RecordingChromeState
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import kotlin.math.floor
import kotlin.math.round
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.consumeAsFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.launch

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
 * Layout and styling defaults for the Material 3 + Liquid centered floating dock.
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
 * Material 3 + Liquid centered split floating dock pairing a finger-trackable navigation pill
 * (`Library` + `Settings`) with a conditional detached `+` create button (supports tap-to-morph
 * and press-and-drag-up quick-select, or morphs into the active recording timer capsule).
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SonaFloatingDock(
    currentRoute: String?,
    onDestinationSelected: (SonaDestination) -> Unit,
    onCreateClick: () -> Unit,
    modifier: Modifier = Modifier,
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
            val slotBounds = remember { mutableStateMapOf<Int, Rect>() }
            var pillRowCoordinates by remember { mutableStateOf<LayoutCoordinates?>(null) }

            val tapIndicatorRectProvider = rememberSlidingIndicatorRectProvider(
                selectedIndex = selectedIndex,
                slotBounds = slotBounds,
                isHorizontal = true,
            )

            var isScrubbing by remember { mutableStateOf(false) }
            var isSnapAnimating by remember { mutableStateOf(false) }
            var snapGeneration by remember { mutableIntStateOf(0) }
            val scrubProgressAnim = remember { Animatable(selectedIndex.toFloat()) }
            val jellyStretchAnim = remember { Animatable(0f) }
            var previousSelectedIndex by remember { mutableIntStateOf(selectedIndex) }
            var lastCrossedIndex by remember { mutableIntStateOf(selectedIndex) }
            val scope = rememberCoroutineScope()
            val haptic = LocalHapticFeedback.current
            val density = LocalDensity.current
            val layoutDirection = LocalLayoutDirection.current
            val currentCanDragTabs by rememberUpdatedState(canDragTabs && destinations.size > 1)
            val currentSelectedIndex by rememberUpdatedState(selectedIndex)
            val currentDestinations by rememberUpdatedState(destinations)
            val currentOnTabScrubStart by rememberUpdatedState(onTabScrubStart)
            val currentOnTabScrubProgress by rememberUpdatedState(onTabScrubProgress)
            val currentOnTabScrubEnd by rememberUpdatedState(onTabScrubEnd)

            LaunchedEffect(selectedIndex, isScrubbing, isSnapAnimating) {
                if (!isScrubbing && !isSnapAnimating) {
                    lastCrossedIndex = selectedIndex
                    scrubProgressAnim.snapTo(selectedIndex.toFloat())
                }
            }

            LaunchedEffect(selectedIndex) {
                if (previousSelectedIndex != selectedIndex && !isScrubbing && !isSnapAnimating) {
                    previousSelectedIndex = selectedIndex
                    jellyStretchAnim.animateTo(
                        targetValue = 0.14f,
                        animationSpec = tween(durationMillis = 85),
                    )
                    jellyStretchAnim.animateTo(
                        targetValue = -0.08f,
                        animationSpec = tween(durationMillis = 75),
                    )
                    jellyStretchAnim.animateTo(
                        targetValue = 0f,
                        animationSpec = SonaLiquidMotion.jellyWobbleSpring(),
                    )
                } else {
                    previousSelectedIndex = selectedIndex
                }
            }

            val combinedIndicatorRectProvider: () -> Rect? = remember(
                tapIndicatorRectProvider,
                destinations.size,
            ) {
                {
                    if (!isScrubbing && !isSnapAnimating && !scrubProgressAnim.isRunning) {
                        tapIndicatorRectProvider()
                    } else {
                        val maxIdx = (currentDestinations.size - 1).coerceAtLeast(0)
                        val p = scrubProgressAnim.value
                        val clamped = p.coerceIn(0f, maxIdx.toFloat())
                        val lower = floor(clamped).toInt().coerceIn(0, maxIdx)
                        val upper = kotlin.math.ceil(clamped).toInt().coerceIn(0, maxIdx)
                        val lowerRect = slotBounds[lower]
                        val upperRect = slotBounds[upper] ?: lowerRect
                        if (lowerRect == null || upperRect == null) {
                            tapIndicatorRectProvider()
                        } else {
                            val frac = clamped - lower
                            var left = lerp(lowerRect.left, upperRect.left, frac)
                            var top = lerp(lowerRect.top, upperRect.top, frac)
                            var right = lerp(lowerRect.right, upperRect.right, frac)
                            var bottom = lerp(lowerRect.bottom, upperRect.bottom, frac)
                            if (p < 0f) {
                                val shift = p * lowerRect.width * 0.4f
                                left += shift
                                right += shift
                            } else if (p > maxIdx.toFloat()) {
                                val shift = (p - maxIdx) * upperRect.width * 0.4f
                                left += shift
                                right += shift
                            }
                            Rect(left, top, right, bottom)
                        }
                    }
                }
            }

            val stretchScaleProvider: () -> Pair<Float, Float> = remember {
                {
                    SonaLiquidMotion.jellyStretchScales(jellyStretchAnim.value)
                }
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
                                .pointerInput(destinations.size, layoutDirection) {
                                    awaitEachGesture {
                                        val down = awaitFirstDown(requireUnconsumed = false)
                                        if (!currentCanDragTabs) return@awaitEachGesture
                                        val velocityTracker = VelocityTracker()
                                        velocityTracker.addPosition(down.uptimeMillis, down.position)
                                        var startIdx = currentSelectedIndex
                                        var rawProgress = startIdx.toFloat()
                                        var started = false
                                        val isRtl = layoutDirection == LayoutDirection.Rtl
                                        val dirSign = if (isRtl) -1f else 1f
                                        val scrubChannel = Channel<Float>(Channel.CONFLATED)
                                        val jellyChannel = Channel<Float>(Channel.CONFLATED)
                                        var scrubMoveJob: kotlinx.coroutines.Job? = null
                                        var jellyMoveJob: kotlinx.coroutines.Job? = null

                                        fun visualProgressFor(raw: Float, maxIdx: Float): Float = when {
                                            raw < 0f -> SonaLiquidMotion.liquidRubberBand(raw, 0.22f)
                                            raw > maxIdx -> maxIdx + SonaLiquidMotion.liquidRubberBand(raw - maxIdx, 0.22f)
                                            else -> raw
                                        }

                                        val dragStart = awaitHorizontalTouchSlopOrCancellation(down.id) { change, overSlop ->
                                            val firstRect = slotBounds[0]
                                            val lastRect = slotBounds[currentDestinations.size - 1]
                                            if (firstRect != null && lastRect != null) {
                                                change.consume()
                                                started = true
                                                snapGeneration += 1
                                                isSnapAnimating = false
                                                isScrubbing = true
                                                startIdx = currentSelectedIndex
                                                lastCrossedIndex = startIdx
                                                currentOnTabScrubStart()
                                                velocityTracker.addPosition(change.uptimeMillis, change.position)

                                                scrubMoveJob = scope.launch {
                                                    for (visualP in scrubChannel) {
                                                        scrubProgressAnim.snapTo(visualP)
                                                    }
                                                }
                                                jellyMoveJob = scope.launch {
                                                    jellyChannel.consumeAsFlow().collectLatest { target ->
                                                        jellyStretchAnim.animateTo(
                                                            targetValue = target,
                                                            animationSpec = SonaLiquidMotion.jellyWobbleSpring(),
                                                        )
                                                    }
                                                }

                                                val span = SonaLiquidMotion.computeDockScrubSpanPx(
                                                    firstSlotCenterX = firstRect.center.x,
                                                    lastSlotCenterX = lastRect.center.x,
                                                )
                                                val maxIdx = (currentDestinations.size - 1).toFloat()
                                                rawProgress = startIdx.toFloat() + SonaLiquidMotion.computeDockScrubDeltaProgress(
                                                    deltaX = overSlop,
                                                    spanPx = span,
                                                    isRtl = isRtl,
                                                )
                                                scrubChannel.trySend(visualProgressFor(rawProgress, maxIdx))
                                                currentOnTabScrubProgress(rawProgress.coerceIn(0f, maxIdx))
                                            }
                                        }
                                        if (!started || dragStart == null) {
                                            scrubChannel.close()
                                            jellyChannel.close()
                                            return@awaitEachGesture
                                        }

                                        val maxIdx = (currentDestinations.size - 1).toFloat()
                                        val completed = try {
                                            horizontalDrag(dragStart.id) { dragChange ->
                                                val deltaX = dragChange.positionChange().x
                                                dragChange.consume()
                                                velocityTracker.addPosition(dragChange.uptimeMillis, dragChange.position)
                                                val firstRect = slotBounds[0]
                                                val lastRect = slotBounds[currentDestinations.size - 1]
                                                if (firstRect != null && lastRect != null) {
                                                    val span = SonaLiquidMotion.computeDockScrubSpanPx(
                                                        firstSlotCenterX = firstRect.center.x,
                                                        lastSlotCenterX = lastRect.center.x,
                                                    )
                                                    rawProgress += SonaLiquidMotion.computeDockScrubDeltaProgress(
                                                        deltaX = deltaX,
                                                        spanPx = span,
                                                        isRtl = isRtl,
                                                    )
                                                    val visualP = visualProgressFor(rawProgress, maxIdx)
                                                    val clamped = rawProgress.coerceIn(0f, maxIdx)
                                                    val nearest = round(clamped).toInt().coerceIn(0, currentDestinations.size - 1)
                                                    if (nearest != lastCrossedIndex) {
                                                        lastCrossedIndex = nearest
                                                        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                                    }
                                                    val scrubVelocityPx = velocityTracker.calculateVelocity().x * dirSign
                                                    val velSlots = scrubVelocityPx / span
                                                    val jellyTarget = SonaLiquidMotion.computeJellyStretchTarget(velSlots)
                                                    jellyChannel.trySend(jellyTarget)
                                                    scrubChannel.trySend(visualP)
                                                    currentOnTabScrubProgress(clamped)
                                                }
                                            }
                                        } finally {
                                            scrubChannel.close()
                                            jellyChannel.close()
                                            scrubMoveJob?.cancel()
                                            jellyMoveJob?.cancel()
                                        }

                                        val rawVel = if (completed) velocityTracker.calculateVelocity().x else 0f
                                        val dirVel = rawVel * dirSign
                                        val velocityThresholdPx = with(density) {
                                            SonaLiquidMotion.DOCK_SNAP_VELOCITY_THRESHOLD_DP.dp.toPx()
                                        }
                                        val effectiveProgress = if (completed) {
                                            rawProgress.coerceIn(0f, maxIdx)
                                        } else {
                                            startIdx.toFloat()
                                        }
                                        val targetIdx = if (completed) {
                                            SonaLiquidMotion.resolveDockSnapTarget(
                                                currentProgress = effectiveProgress,
                                                velocityPxPerSec = dirVel,
                                                velocityThresholdPxPerSec = velocityThresholdPx,
                                                startTabIndex = startIdx,
                                                tabCount = currentDestinations.size,
                                            )
                                        } else {
                                            startIdx
                                        }
                                        val mySnapGeneration = ++snapGeneration
                                        isSnapAnimating = true
                                        isScrubbing = false
                                        currentOnTabScrubEnd(effectiveProgress, dirVel, startIdx)
                                        scope.launch {
                                            try {
                                                scrubProgressAnim.animateTo(
                                                    targetValue = targetIdx.toFloat(),
                                                    animationSpec = SonaLiquidMotion.spatialSnappy(),
                                                )
                                            } finally {
                                                if (snapGeneration == mySnapGeneration) {
                                                    isSnapAnimating = false
                                                }
                                            }
                                        }
                                        scope.launch {
                                            jellyStretchAnim.animateTo(
                                                targetValue = -0.08f,
                                                animationSpec = tween(durationMillis = 70),
                                            )
                                            jellyStretchAnim.animateTo(
                                                targetValue = 0f,
                                                animationSpec = SonaLiquidMotion.jellyWobbleSpring(),
                                            )
                                        }
                                    }
                                }
                                .sonaSlidingPillIndicatorBackground(
                                    indicatorRectProvider = combinedIndicatorRectProvider,
                                    indicatorColor = MaterialTheme.colorScheme.primaryContainer,
                                    stretchScaleProvider = stretchScaleProvider,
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
