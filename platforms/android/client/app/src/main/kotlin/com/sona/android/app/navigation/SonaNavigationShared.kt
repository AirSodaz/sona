package com.sona.android.app.navigation

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationVector1D
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.snap
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.AudioFile
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.ui.unit.lerp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.util.lerp
import androidx.window.core.layout.WindowSizeClass
import com.sona.android.app.R
import com.sona.android.app.composition.RecordingChromeState
import com.sona.android.app.feature.recording.formatRecordingTimer
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.liquid.liquidElasticPress
import com.sona.android.app.ui.theme.LocalSonaSemanticColors
import com.sona.android.application.recording.LiveRecordingState
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.roundToInt
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.launch

enum class SonaNavigationChromeMode {
    FLOATING_DOCK,
    NAVIGATION_RAIL,
}

enum class SonaCreateMenuPlacement {
    ABOVE_END,
    END_TOP,
}

internal object SonaNavChromeTokens {
    val ContainerShape = RoundedCornerShape(32.dp)
    val PillShape = RoundedCornerShape(22.dp)
    val CaptureShape = RoundedCornerShape(28.dp)
    val IdleCreateCornerRadius = 28.dp
    val ExpandedCreateCornerRadius = 20.dp
    val Elevation = 6.dp
    val CreateButtonSize = 62.dp
    val ItemSpacing = 10.dp
    val PillContainerPadding = 6.dp
    val PillItemSpacing = 4.dp
    val TimerHorizontalPadding = 18.dp
}

internal object SonaAdaptiveNavigationPolicy {
    val RailBreakpointWidth = WindowSizeClass.WIDTH_DP_EXPANDED_LOWER_BOUND.dp

    fun resolveChromeMode(windowSizeClass: WindowSizeClass): SonaNavigationChromeMode =
        if (windowSizeClass.isWidthAtLeastBreakpoint(WindowSizeClass.WIDTH_DP_EXPANDED_LOWER_BOUND)) {
            SonaNavigationChromeMode.NAVIGATION_RAIL
        } else {
            SonaNavigationChromeMode.FLOATING_DOCK
        }

    fun resolveChromeMode(windowWidthDp: Dp): SonaNavigationChromeMode =
        if (windowWidthDp >= RailBreakpointWidth) {
            SonaNavigationChromeMode.NAVIGATION_RAIL
        } else {
            SonaNavigationChromeMode.FLOATING_DOCK
        }

    fun resolveCreateMenuPlacement(chromeMode: SonaNavigationChromeMode): SonaCreateMenuPlacement =
        when (chromeMode) {
            SonaNavigationChromeMode.FLOATING_DOCK -> SonaCreateMenuPlacement.ABOVE_END
            SonaNavigationChromeMode.NAVIGATION_RAIL -> SonaCreateMenuPlacement.END_TOP
        }

    fun shouldShowCreateAction(
        route: String?,
        isSelectionActive: Boolean,
        isRecordingActive: Boolean,
    ): Boolean = isRecordingActive ||
        (route?.substringBefore('?') == SonaDestination.LIBRARY.route && !isSelectionActive)

    fun canDragDockTabs(
        isAtRootShell: Boolean,
        settingsSinglePaneDetailActive: Boolean,
        isCreateOverlayActive: Boolean,
    ): Boolean = isAtRootShell && !settingsSinglePaneDetailActive && !isCreateOverlayActive
}

internal fun LiveRecordingState.isCaptureActive(): Boolean =
    this is LiveRecordingState.Preparing ||
        this is LiveRecordingState.Recording ||
        this is LiveRecordingState.Stopping

@Immutable
internal data class NavItemAppearance(
    val contentColor: Color,
    val contentAlpha: Float,
    val scale: Float,
)

internal object SonaSlidingIndicatorGeometry {
    /**
     * Interpolates a 1D span (`start..end`) between previous and target bounds using staggered
     * leading and trailing progress values so the pill stretches smoothly across tabs.
     */
    fun resolveSpan(
        previousStart: Float,
        previousEnd: Float,
        targetStart: Float,
        targetEnd: Float,
        leadingProgress: Float,
        trailingProgress: Float,
    ): Pair<Float, Float> {
        val clampedLeading = leadingProgress.coerceIn(0f, 1.2f)
        val clampedTrailing = trailingProgress.coerceIn(0f, 1.2f)
        val movingForward = (targetStart + targetEnd) >= (previousStart + previousEnd)
        val start = if (movingForward) {
            lerp(previousStart, targetStart, clampedTrailing)
        } else {
            lerp(previousStart, targetStart, clampedLeading)
        }
        val end = if (movingForward) {
            lerp(previousEnd, targetEnd, clampedLeading)
        } else {
            lerp(previousEnd, targetEnd, clampedTrailing)
        }
        return minOf(start, end) to maxOf(start, end)
    }

    fun resolveRect(
        previous: Rect,
        target: Rect,
        leadingProgress: Float,
        trailingProgress: Float,
        isHorizontal: Boolean,
    ): Rect = if (isHorizontal) {
        val (left, right) = resolveSpan(
            previousStart = previous.left,
            previousEnd = previous.right,
            targetStart = target.left,
            targetEnd = target.right,
            leadingProgress = leadingProgress,
            trailingProgress = trailingProgress,
        )
        val top = lerp(previous.top, target.top, leadingProgress.coerceIn(0f, 1f))
        val bottom = lerp(previous.bottom, target.bottom, leadingProgress.coerceIn(0f, 1f))
        Rect(left = left, top = top, right = right, bottom = bottom)
    } else {
        val (top, bottom) = resolveSpan(
            previousStart = previous.top,
            previousEnd = previous.bottom,
            targetStart = target.top,
            targetEnd = target.bottom,
            leadingProgress = leadingProgress,
            trailingProgress = trailingProgress,
        )
        val left = lerp(previous.left, target.left, leadingProgress.coerceIn(0f, 1f))
        val right = lerp(previous.right, target.right, leadingProgress.coerceIn(0f, 1f))
        Rect(left = left, top = top, right = right, bottom = bottom)
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun rememberSlidingIndicatorRectProvider(
    selectedIndex: Int,
    slotBounds: Map<Int, Rect>,
    isHorizontal: Boolean,
): () -> Rect? {
    val leadingAnim = remember { Animatable(1f) }
    val trailingAnim = remember { Animatable(1f) }
    var fromRect by remember { mutableStateOf<Rect?>(null) }
    var toRect by remember { mutableStateOf<Rect?>(null) }
    var lastSelectedIndex by remember { mutableStateOf(selectedIndex) }
    val motionScheme = MaterialTheme.motionScheme

    val targetBounds = slotBounds[selectedIndex]
    LaunchedEffect(selectedIndex, targetBounds) {
        val target = targetBounds ?: return@LaunchedEffect
        val currentFrom = fromRect
        val currentTo = toRect
        if (currentFrom == null || currentTo == null) {
            fromRect = target
            toRect = target
            lastSelectedIndex = selectedIndex
            leadingAnim.snapTo(1f)
            trailingAnim.snapTo(1f)
            return@LaunchedEffect
        }
        if (lastSelectedIndex == selectedIndex) {
            fromRect = target
            toRect = target
            leadingAnim.snapTo(1f)
            trailingAnim.snapTo(1f)
            return@LaunchedEffect
        }
        val currentSnapshot = SonaSlidingIndicatorGeometry.resolveRect(
            previous = currentFrom,
            target = currentTo,
            leadingProgress = leadingAnim.value,
            trailingProgress = trailingAnim.value,
            isHorizontal = isHorizontal,
        )
        fromRect = currentSnapshot
        toRect = target
        lastSelectedIndex = selectedIndex
        leadingAnim.snapTo(0f)
        trailingAnim.snapTo(0f)
        launch {
            leadingAnim.animateTo(
                targetValue = 1f,
                animationSpec = motionScheme.fastSpatialSpec(),
            )
        }
        launch {
            trailingAnim.animateTo(
                targetValue = 1f,
                animationSpec = motionScheme.defaultSpatialSpec(),
            )
        }
    }

    return remember(isHorizontal) {
        {
            val from = fromRect
            val to = toRect
            if (from != null && to != null) {
                SonaSlidingIndicatorGeometry.resolveRect(
                    previous = from,
                    target = to,
                    leadingProgress = leadingAnim.value,
                    trailingProgress = trailingAnim.value,
                    isHorizontal = isHorizontal,
                )
            } else {
                null
            }
        }
    }
}

@Composable
internal fun Modifier.sonaSlidingPillIndicatorBackground(
    indicatorRectProvider: () -> Rect?,
    indicatorColor: Color,
    cornerRadius: Dp = 22.dp,
    stretchScaleProvider: () -> Pair<Float, Float> = { 1f to 1f },
): Modifier = drawBehind {
    val rect = indicatorRectProvider() ?: return@drawBehind
    if (rect.width > 0.5f && rect.height > 0.5f) {
        val (scaleX, scaleY) = stretchScaleProvider()
        val w = rect.width * scaleX
        val h = rect.height * scaleY
        val center = rect.center
        val radiusPx = cornerRadius.toPx()
        drawRoundRect(
            color = indicatorColor,
            topLeft = Offset(center.x - w * 0.5f, center.y - h * 0.5f),
            size = Size(w, h),
            cornerRadius = CornerRadius(radiusPx, radiusPx),
        )
    }
}

@Composable
internal fun SonaAdaptiveActionRowOrColumnLayout(
    revealProgressProvider: () -> Float,
    itemSpacing: Dp,
    isHorizontal: Boolean,
    actionBeforeNav: Boolean,
    modifier: Modifier = Modifier,
    navContent: @Composable () -> Unit,
    actionContent: @Composable () -> Unit,
) {
    val density = LocalDensity.current
    val spacingPx = with(density) { itemSpacing.roundToPx() }
    val currentRevealProvider by rememberUpdatedState(revealProgressProvider)
    Layout(
        contents = listOf(navContent, actionContent),
        modifier = modifier,
    ) { (navMeasurables, actionMeasurables), constraints ->
        val navPlaceable = navMeasurables.first().measure(constraints)
        val actionPlaceable = actionMeasurables.first().measure(
            constraints.copy(minWidth = 0, minHeight = 0),
        )
        val p = currentRevealProvider().coerceIn(0f, 1f)
        if (isHorizontal) {
            val actionSlotWidth = (actionPlaceable.width * p).roundToInt()
            val gapPx = (spacingPx * p).roundToInt()
            val totalWidth = (navPlaceable.width + gapPx + actionSlotWidth)
                .coerceIn(constraints.minWidth, constraints.maxWidth)
            val totalHeight = maxOf(navPlaceable.height, actionPlaceable.height)
                .coerceIn(constraints.minHeight, constraints.maxHeight)
            layout(totalWidth, totalHeight) {
                val navY = (totalHeight - navPlaceable.height) / 2
                val actionY = (totalHeight - actionPlaceable.height) / 2
                if (actionBeforeNav) {
                    if (p > 0.01f) {
                        val actionX = actionSlotWidth - actionPlaceable.width
                        actionPlaceable.placeRelativeWithLayer(x = actionX, y = actionY) {
                            val s = lerp(0.80f, 1f, p)
                            scaleX = s
                            scaleY = s
                            alpha = p
                        }
                    }
                    navPlaceable.placeRelative(x = actionSlotWidth + gapPx, y = navY)
                } else {
                    navPlaceable.placeRelative(x = 0, y = navY)
                    if (p > 0.01f) {
                        val actionX = navPlaceable.width + gapPx
                        actionPlaceable.placeRelativeWithLayer(x = actionX, y = actionY) {
                            val s = lerp(0.80f, 1f, p)
                            scaleX = s
                            scaleY = s
                            alpha = p
                        }
                    }
                }
            }
        } else {
            val actionSlotHeight = (actionPlaceable.height * p).roundToInt()
            val gapPx = (spacingPx * p).roundToInt()
            val totalHeight = (navPlaceable.height + gapPx + actionSlotHeight)
                .coerceIn(constraints.minHeight, constraints.maxHeight)
            val totalWidth = maxOf(navPlaceable.width, actionPlaceable.width)
                .coerceIn(constraints.minWidth, constraints.maxWidth)
            layout(totalWidth, totalHeight) {
                val navX = (totalWidth - navPlaceable.width) / 2
                val actionX = (totalWidth - actionPlaceable.width) / 2
                if (actionBeforeNav) {
                    if (p > 0.01f) {
                        val actionY = actionSlotHeight - actionPlaceable.height
                        actionPlaceable.placeRelativeWithLayer(x = actionX, y = actionY) {
                            val s = lerp(0.80f, 1f, p)
                            scaleX = s
                            scaleY = s
                            alpha = p
                        }
                    }
                    navPlaceable.placeRelative(x = navX, y = actionSlotHeight + gapPx)
                } else {
                    navPlaceable.placeRelative(x = navX, y = 0)
                    if (p > 0.01f) {
                        val actionY = navPlaceable.height + gapPx
                        actionPlaceable.placeRelativeWithLayer(x = actionX, y = actionY) {
                            val s = lerp(0.80f, 1f, p)
                            scaleX = s
                            scaleY = s
                            alpha = p
                        }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun rememberNavItemAppearance(isSelected: Boolean): NavItemAppearance {
    val motionScheme = MaterialTheme.motionScheme
    val contentColor by animateColorAsState(
        targetValue = if (isSelected) {
            MaterialTheme.colorScheme.onPrimaryContainer
        } else {
            MaterialTheme.colorScheme.onSurfaceVariant
        },
        animationSpec = motionScheme.fastEffectsSpec(),
        label = "navItemContentColor",
    )
    val contentAlpha by animateFloatAsState(
        targetValue = if (isSelected) 1f else 0.80f,
        animationSpec = motionScheme.fastEffectsSpec(),
        label = "navItemContentAlpha",
    )
    val scale by animateFloatAsState(
        targetValue = if (isSelected) 1f else 0.94f,
        animationSpec = motionScheme.fastSpatialSpec(),
        label = "navItemPillScale",
    )
    return NavItemAppearance(
        contentColor = contentColor,
        contentAlpha = contentAlpha,
        scale = scale,
    )
}

@Immutable
internal data class CaptureCapsuleColors(
    val containerColor: Color,
    val contentColor: Color,
)

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun rememberCaptureCapsuleColors(
    isActive: Boolean,
    isPaused: Boolean,
): CaptureCapsuleColors {
    val semanticColors = LocalSonaSemanticColors.current
    val motionScheme = MaterialTheme.motionScheme
    val containerColor by animateColorAsState(
        targetValue = when {
            isActive && !isPaused -> semanticColors.recording
            isActive && isPaused -> MaterialTheme.colorScheme.tertiaryContainer
            else -> MaterialTheme.colorScheme.primary
        },
        animationSpec = motionScheme.fastEffectsSpec(),
        label = "captureCapsuleBg",
    )
    val contentColor by animateColorAsState(
        targetValue = when {
            isActive && !isPaused -> semanticColors.onRecording
            isActive && isPaused -> MaterialTheme.colorScheme.onTertiaryContainer
            else -> MaterialTheme.colorScheme.onPrimary
        },
        animationSpec = motionScheme.fastEffectsSpec(),
        label = "captureCapsuleFg",
    )
    return CaptureCapsuleColors(
        containerColor = containerColor,
        contentColor = contentColor,
    )
}

@Composable
internal fun RecordingPulseDot(
    isPaused: Boolean,
    color: Color,
    modifier: Modifier = Modifier,
) {
    val pulseAlphaState = if (!isPaused) {
        val transition = rememberInfiniteTransition(label = "capturePulse")
        transition.animateFloat(
            initialValue = 1f,
            targetValue = 0.3f,
            animationSpec = infiniteRepeatable(
                animation = SonaNavMotion.pulseBreathTweenSpec(),
                repeatMode = RepeatMode.Reverse,
            ),
            label = "capturePulseAlpha",
        )
    } else {
        null
    }
    Box(
        modifier = modifier
            .size(10.dp)
            .graphicsLayer { alpha = pulseAlphaState?.value ?: 0.6f }
            .background(color, CircleShape),
    )
}

@Composable
internal fun SonaNavigationPillItem(
    destination: SonaDestination,
    isSelected: Boolean,
    minWidth: Dp,
    horizontalPadding: Dp,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    verticalPadding: Dp = 4.dp,
    minHeight: Dp = Dp.Unspecified,
    showLabel: Boolean = true,
    contentColor: Color? = null,
    contentScaleProvider: (() -> Float)? = null,
    exposeSemantics: Boolean = true,
    containerCoordinatesProvider: (() -> LayoutCoordinates?)? = null,
    onBoundsInContainerChanged: ((Rect) -> Unit)? = null,
) {
    val label = stringResource(destination.labelRes)
    val resolvedColor = contentColor ?: if (isSelected) {
        MaterialTheme.colorScheme.primary
    } else {
        MaterialTheme.colorScheme.onSurfaceVariant
    }

    Box(
        modifier = modifier
            .defaultMinSize(minWidth = minWidth, minHeight = minHeight)
            .then(
                if (containerCoordinatesProvider != null && onBoundsInContainerChanged != null) {
                    Modifier.onGloballyPositioned { coordinates ->
                        val container = containerCoordinatesProvider()
                        if (container != null && container.isAttached && coordinates.isAttached) {
                            onBoundsInContainerChanged(
                                container.localBoundingBoxOf(coordinates, clipBounds = false),
                            )
                        }
                    }
                } else {
                    Modifier
                },
            )
            .then(
                if (exposeSemantics) {
                    Modifier.semantics {
                        role = Role.Tab
                        selected = isSelected
                        if (!showLabel) {
                            contentDescription = label
                        }
                        onClick(label = label) {
                            onClick()
                            true
                        }
                    }
                } else {
                    Modifier
                },
            )
            .padding(horizontal = horizontalPadding, vertical = verticalPadding),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
            modifier = Modifier.graphicsLayer {
                val s = contentScaleProvider?.invoke() ?: 1f
                scaleX = s
                scaleY = s
            },
        ) {
            Icon(
                imageVector = destination.icon,
                contentDescription = null,
                tint = resolvedColor,
                modifier = Modifier.size(if (showLabel) 20.dp else 22.dp),
            )
            if (showLabel) {
                Spacer(modifier = Modifier.height(2.dp))
                Text(
                    text = label,
                    color = resolvedColor,
                    fontSize = 11.sp,
                    lineHeight = 13.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
private fun RecordingTimerText(
    elapsedMillisFlow: Flow<Long>,
    verticalActiveLayout: Boolean,
) {
    val elapsedMillis by elapsedMillisFlow.collectAsStateWithLifecycle(initialValue = 0L)
    val timerTextStyle = if (verticalActiveLayout) {
        MaterialTheme.typography.labelMedium
    } else {
        MaterialTheme.typography.titleMedium
    }.copy(fontFeatureSettings = "tnum")
    Text(
        text = formatRecordingTimer(elapsedMillis),
        style = timerTextStyle,
        fontWeight = FontWeight.Bold,
        maxLines = 1,
        softWrap = false,
        overflow = TextOverflow.Ellipsis,
    )
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun SonaCreateActionButton(
    recordingChrome: RecordingChromeState,
    hideButton: Boolean,
    onClick: () -> Unit,
    onBoundsChanged: (Rect) -> Unit,
    modifier: Modifier = Modifier,
    elapsedMillisFlow: Flow<Long> = emptyFlow(),
    timerHorizontalPadding: Dp = SonaNavChromeTokens.TimerHorizontalPadding,
    shadowElevation: Dp = SonaNavChromeTokens.Elevation,
    verticalActiveLayout: Boolean = false,
    enableQuickSelectDrag: Boolean = false,
    onQuickSelectDragStart: () -> Unit = {},
    onQuickSelectDragMove: (Offset) -> Unit = {},
    onQuickSelectDragEnd: () -> Unit = {},
) {
    val isActive = recordingChrome.isActive
    val isBusy = recordingChrome.isBusy
    val isPaused = recordingChrome.isPaused
    val motionScheme = MaterialTheme.motionScheme
    val colors = rememberCaptureCapsuleColors(
        isActive = isActive,
        isPaused = isPaused,
    )

    val buttonDescription = if (isActive) {
        stringResource(R.string.recording_active)
    } else {
        stringResource(R.string.create_action_description)
    }

    var buttonCoords by remember { mutableStateOf<LayoutCoordinates?>(null) }
    val viewConfig = LocalViewConfiguration.current
    val currentEnableQuickSelect by rememberUpdatedState(enableQuickSelectDrag && !isActive && !hideButton)
    val currentOnDragStart by rememberUpdatedState(onQuickSelectDragStart)
    val currentOnDragMove by rememberUpdatedState(onQuickSelectDragMove)
    val currentOnDragEnd by rememberUpdatedState(onQuickSelectDragEnd)

    val clickInteractionSource = remember { MutableInteractionSource() }

    Surface(
        modifier = modifier
            .defaultMinSize(
                minWidth = SonaNavChromeTokens.CreateButtonSize,
                minHeight = SonaNavChromeTokens.CreateButtonSize,
            )
            .onGloballyPositioned { coordinates ->
                buttonCoords = coordinates
                onBoundsChanged(coordinates.boundsInRoot())
            }
            .liquidElasticPress(
                enabled = !hideButton,
                maxGrowth = 10.dp,
            )
            .pointerInput(viewConfig) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                    if (!currentEnableQuickSelect) return@awaitEachGesture
                    var dragActive = false
                    while (true) {
                        val event = awaitPointerEvent(PointerEventPass.Initial)
                        val change = event.changes.firstOrNull { it.id == down.id }
                            ?: event.changes.firstOrNull()
                        if (change == null || !change.pressed) {
                            if (dragActive) {
                                event.changes.forEach { it.consume() }
                                currentOnDragEnd()
                            }
                            break
                        }
                        val deltaY = change.position.y - down.position.y
                        if (!dragActive && deltaY < -viewConfig.touchSlop) {
                            dragActive = true
                            currentOnDragStart()
                        }
                        if (dragActive) {
                            event.changes.forEach { it.consume() }
                            val coords = buttonCoords
                            if (coords != null && coords.isAttached) {
                                currentOnDragMove(coords.localToRoot(change.position))
                            }
                        }
                    }
                }
            }
            .graphicsLayer { alpha = if (hideButton) 0f else 1f }
            .shadow(
                elevation = if (hideButton) 0.dp else shadowElevation,
                shape = SonaNavChromeTokens.CaptureShape,
                clip = false,
            )
            .clip(SonaNavChromeTokens.CaptureShape)
            .clickable(
                interactionSource = clickInteractionSource,
                indication = null,
                enabled = !hideButton,
                role = Role.Button,
                onClick = onClick,
            )
            .then(
                if (hideButton) {
                    Modifier.clearAndSetSemantics {}
                } else {
                    Modifier.semantics { contentDescription = buttonDescription }
                },
            ),
        shape = SonaNavChromeTokens.CaptureShape,
        color = colors.containerColor,
        contentColor = colors.contentColor,
        shadowElevation = 0.dp,
    ) {
        Box(
            modifier = Modifier.animateContentSize(animationSpec = motionScheme.fastSpatialSpec()),
            contentAlignment = Alignment.Center,
        ) {
            AnimatedContent(
                targetState = isActive,
                transitionSpec = {
                    (
                        fadeIn(animationSpec = motionScheme.fastEffectsSpec()) +
                            scaleIn(
                                initialScale = 0.86f,
                                animationSpec = motionScheme.fastSpatialSpec(),
                            )
                        ) togetherWith (
                        fadeOut(animationSpec = motionScheme.fastEffectsSpec()) +
                            scaleOut(
                                targetScale = 0.86f,
                                animationSpec = motionScheme.fastSpatialSpec(),
                            )
                        ) using SizeTransform(clip = false) { _, _ -> snap() }
                },
                contentAlignment = Alignment.Center,
                label = "createActionButtonContent",
            ) { active ->
                if (active) {
                    val statusIndicator: @Composable () -> Unit = {
                        if (isBusy) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(14.dp),
                                color = colors.contentColor,
                                strokeWidth = 2.dp,
                            )
                        } else {
                            RecordingPulseDot(
                                isPaused = isPaused,
                                color = colors.contentColor,
                            )
                        }
                    }
                    if (verticalActiveLayout) {
                        Column(
                            modifier = Modifier
                                .defaultMinSize(
                                    minWidth = SonaNavChromeTokens.CreateButtonSize,
                                    minHeight = SonaNavChromeTokens.CreateButtonSize,
                                )
                                .padding(horizontal = 6.dp, vertical = 8.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(
                                3.dp,
                                Alignment.CenterVertically,
                            ),
                        ) {
                            statusIndicator()
                            RecordingTimerText(
                                elapsedMillisFlow = elapsedMillisFlow,
                                verticalActiveLayout = true,
                            )
                        }
                    } else {
                        Row(
                            modifier = Modifier
                                .defaultMinSize(minHeight = SonaNavChromeTokens.CreateButtonSize)
                                .padding(horizontal = timerHorizontalPadding, vertical = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(
                                8.dp,
                                Alignment.CenterHorizontally,
                            ),
                        ) {
                            statusIndicator()
                            RecordingTimerText(
                                elapsedMillisFlow = elapsedMillisFlow,
                                verticalActiveLayout = false,
                            )
                        }
                    }
                } else {
                    Box(
                        modifier = Modifier.size(SonaNavChromeTokens.CreateButtonSize),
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
}

internal object SonaCreateMenuGeometry {
    fun resolveTargetRect(
        anchorRect: Rect,
        cardWidthPx: Float,
        cardHeightPx: Float,
        placement: SonaCreateMenuPlacement,
        layoutDirection: LayoutDirection,
        viewportWidthPx: Float,
        viewportHeightPx: Float,
        menuGapPx: Float,
        screenEdgePaddingPx: Float,
    ): Rect {
        val maxX = (viewportWidthPx - cardWidthPx - screenEdgePaddingPx)
            .coerceAtLeast(screenEdgePaddingPx)
        val maxY = (viewportHeightPx - cardHeightPx - screenEdgePaddingPx)
            .coerceAtLeast(screenEdgePaddingPx)
        val rawLeft = when (placement) {
            SonaCreateMenuPlacement.ABOVE_END -> if (layoutDirection == LayoutDirection.Rtl) {
                anchorRect.left
            } else {
                anchorRect.right - cardWidthPx
            }

            SonaCreateMenuPlacement.END_TOP -> if (layoutDirection == LayoutDirection.Rtl) {
                anchorRect.left - menuGapPx - cardWidthPx
            } else {
                anchorRect.right + menuGapPx
            }
        }
        val rawTop = when (placement) {
            SonaCreateMenuPlacement.ABOVE_END -> anchorRect.top - menuGapPx - cardHeightPx
            SonaCreateMenuPlacement.END_TOP -> anchorRect.top
        }
        val left = rawLeft.coerceIn(screenEdgePaddingPx, maxX)
        val top = rawTop.coerceIn(screenEdgePaddingPx, maxY)
        return Rect(
            left = left,
            top = top,
            right = left + cardWidthPx,
            bottom = top + cardHeightPx,
        )
    }

    fun interpolateMorphRect(
        anchorRect: Rect,
        targetRect: Rect,
        progress: Float,
        placement: SonaCreateMenuPlacement = SonaCreateMenuPlacement.ABOVE_END,
        layoutDirection: LayoutDirection = LayoutDirection.Ltr,
    ): Rect {
        val detachProgress = when {
            progress <= 0f -> 0f
            progress >= 1f -> progress
            else -> ((progress - 0.12f) / 0.88f).coerceIn(0f, 1f)
        }
        val width = lerp(anchorRect.width, targetRect.width, progress).coerceAtLeast(0f)
        val height = lerp(anchorRect.height, targetRect.height, progress).coerceAtLeast(0f)
        return when (placement) {
            SonaCreateMenuPlacement.ABOVE_END -> {
                val top = lerp(anchorRect.top, targetRect.top, progress)
                val bottom = lerp(anchorRect.bottom, targetRect.bottom, detachProgress)
                    .coerceAtLeast(top)
                val (left, right) = if (layoutDirection == LayoutDirection.Rtl) {
                    val l = lerp(anchorRect.left, targetRect.left, progress)
                    l to (l + width)
                } else {
                    val r = lerp(anchorRect.right, targetRect.right, progress)
                    (r - width) to r
                }
                Rect(
                    left = left,
                    top = top,
                    right = right,
                    bottom = bottom,
                )
            }

            SonaCreateMenuPlacement.END_TOP -> {
                val top = lerp(anchorRect.top, targetRect.top, progress)
                val (left, right) = if (layoutDirection == LayoutDirection.Rtl) {
                    val l = lerp(anchorRect.left, targetRect.left, progress)
                    val r = lerp(anchorRect.right, targetRect.right, detachProgress)
                        .coerceAtLeast(l)
                    l to r
                } else {
                    val l = lerp(anchorRect.left, targetRect.left, detachProgress)
                    val r = lerp(anchorRect.right, targetRect.right, progress)
                        .coerceAtLeast(l)
                    l to r
                }
                Rect(
                    left = left,
                    top = top,
                    right = right,
                    bottom = top + height,
                )
            }
        }
    }

    /**
     * Resolves which create-menu option (`0` = Live Recording, `1` = Batch Transcription) lies
     * under [pointerInRoot] when the user holds and drags upward from the `+` capsule.
     */
    fun resolveDragQuickSelectOption(
        pointerInRoot: Offset,
        targetRect: Rect,
    ): Int? {
        if (targetRect.width <= 0f || targetRect.height <= 0f) return null
        if (!targetRect.contains(pointerInRoot)) return null
        val midY = (targetRect.top + targetRect.bottom) * 0.5f
        return if (pointerInRoot.y < midY) 0 else 1
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun SonaCreateMenuOverlay(
    expanded: Boolean,
    morphProgress: Animatable<Float, AnimationVector1D>,
    anchorBoundsInRoot: Rect?,
    placement: SonaCreateMenuPlacement,
    onDismiss: () -> Unit,
    onReopen: () -> Unit,
    onStartLiveRecording: () -> Unit,
    onStartBatchTranscription: () -> Unit,
    modifier: Modifier = Modifier,
    highlightedOptionIndex: Int? = null,
    onTargetMenuRectChanged: (Rect?) -> Unit = {},
) {
    var actionDispatched by remember { mutableStateOf(false) }
    var isPredictiveScrubbing by remember { mutableStateOf(false) }
    val currentExpanded by rememberUpdatedState(expanded)
    val coroutineScope = rememberCoroutineScope()

    LaunchedEffect(expanded) {
        if (expanded) {
            actionDispatched = false
        }
        if (!isPredictiveScrubbing) {
            morphProgress.animateTo(
                targetValue = if (expanded) 1f else 0f,
                animationSpec = if (expanded) {
                    SonaNavMotion.createMenuExpandSpringSpec()
                } else {
                    SonaNavMotion.createMenuCollapseSpringSpec()
                },
            )
        }
    }

    LaunchedEffect(placement) {
        if (!expanded) {
            isPredictiveScrubbing = false
            morphProgress.snapTo(0f)
        }
    }

    PredictiveBackHandler(enabled = expanded) { backProgress ->
        isPredictiveScrubbing = true
        try {
            backProgress.collect { backEvent ->
                val scrubbed = (1f - backEvent.progress * 0.65f).coerceIn(0.3f, 1f)
                morphProgress.snapTo(scrubbed)
            }
            isPredictiveScrubbing = false
            onDismiss()
        } catch (_: CancellationException) {
            isPredictiveScrubbing = false
            if (currentExpanded) {
                coroutineScope.launch {
                    morphProgress.animateTo(
                        targetValue = 1f,
                        animationSpec = SonaNavMotion.predictiveBackCancelSpringSpec(),
                    )
                }
            }
        }
    }

    val isOverlayActive by remember(expanded, morphProgress) {
        derivedStateOf { expanded || morphProgress.isRunning || morphProgress.value > 0.002f }
    }

    val density = LocalDensity.current
    val layoutDirection = LocalLayoutDirection.current
    var overlayOriginInRoot by remember { mutableStateOf(Offset.Zero) }
    val scrimInteractionSource = remember { MutableInteractionSource() }

    DisposableEffect(Unit) {
        onDispose { onTargetMenuRectChanged(null) }
    }

    Box(
        modifier = modifier
            .fillMaxSize()
            .onGloballyPositioned { coordinates ->
                overlayOriginInRoot = coordinates.boundsInRoot().topLeft
            },
    ) {
        val relativeAnchor = anchorBoundsInRoot?.translate(
            translateX = -overlayOriginInRoot.x,
            translateY = -overlayOriginInRoot.y,
        )

        if (isOverlayActive && relativeAnchor != null) {
            val closeDesc = stringResource(R.string.create_menu_close_description)
            val openDesc = stringResource(R.string.create_action_description)

            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .drawBehind {
                        val p = morphProgress.value.coerceIn(0f, 1f)
                        val scrimAlpha = 0.28f * p
                        if (scrimAlpha > 0.001f) {
                            drawRect(color = Color.Black.copy(alpha = scrimAlpha))
                        }
                    }
                    .then(
                        if (expanded) {
                            Modifier.clickable(
                                interactionSource = scrimInteractionSource,
                                indication = null,
                                onClickLabel = closeDesc,
                                onClick = onDismiss,
                            )
                        } else {
                            Modifier
                        },
                    ),
            )

            val menuGapPx = with(density) { 12.dp.toPx() }
            val screenEdgePaddingPx = with(density) { 16.dp.roundToPx() }
            val idleCornerRadius = SonaNavChromeTokens.IdleCreateCornerRadius
            val expandedCornerRadius = SonaNavChromeTokens.ExpandedCreateCornerRadius
            val anchorElevation = SonaNavChromeTokens.Elevation
            val primaryColor = MaterialTheme.colorScheme.primary
            val onPrimaryColor = MaterialTheme.colorScheme.onPrimary
            val expandedToggleContainerColor = MaterialTheme.colorScheme.primaryContainer
            val expandedToggleContentColor = MaterialTheme.colorScheme.onPrimaryContainer
            val surfaceContainerHighColor = MaterialTheme.colorScheme.surfaceContainerHigh
            val outlineVariantColor = MaterialTheme.colorScheme.outlineVariant

            val canTriggerMenuItem by remember(expanded, actionDispatched, morphProgress) {
                derivedStateOf { !actionDispatched && (expanded || morphProgress.value > 0.45f) }
            }

            val toggleDesc = if (expanded) closeDesc else openDesc
            val toggleCanClick = expanded || !actionDispatched
            val anchorWidthDp = with(density) { relativeAnchor.width.toDp() }
            val anchorHeightDp = with(density) { relativeAnchor.height.toDp() }
            val currentOnTargetRect by rememberUpdatedState(onTargetMenuRectChanged)

            val toggleCornerShape = rememberDynamicRoundedCornerShape(
                key = idleCornerRadius,
            ) {
                val p = morphProgress.value.coerceIn(0f, 1f)
                lerp(idleCornerRadius, expandedCornerRadius, p).toPx()
            }
            val lastReportedTargetRect = remember {
                object {
                    var rect: Rect? = null
                }
            }
            val clipBoundsState = remember {
                object {
                    var left = 0f
                    var top = 0f
                    var right = 0f
                    var bottom = 0f
                    var radiusPx = 0f
                }
            }
            val clipShape = remember(clipBoundsState) {
                object : Shape {
                    override fun createOutline(
                        size: Size,
                        layoutDirection: LayoutDirection,
                        density: Density,
                    ): Outline = Outline.Rounded(
                        RoundRect(
                            left = clipBoundsState.left,
                            top = clipBoundsState.top,
                            right = clipBoundsState.right,
                            bottom = clipBoundsState.bottom,
                            cornerRadius = CornerRadius(
                                clipBoundsState.radiusPx,
                                clipBoundsState.radiusPx,
                            ),
                        ),
                    )
                }
            }

            Layout(
                modifier = Modifier.fillMaxSize(),
                contents = listOf(
                    // 0: Morphing card chrome (pure draw-phase surface & border, zero recomposition)
                    {
                        val cardCornerShape = rememberDynamicRoundedCornerShape(idleCornerRadius) {
                            val p = morphProgress.value.coerceIn(0f, 1f)
                            lerp(idleCornerRadius, 24.dp, p).toPx()
                        }
                        Box(
                            modifier = Modifier
                                .fillMaxSize()
                                .graphicsLayer {
                                    val progress = morphProgress.value
                                    val cardAlpha = ((progress - 0.01f) / 0.16f).coerceIn(0f, 1f)
                                    val detachShadowFactor = ((progress - 0.12f) / 0.38f).coerceIn(0f, 1f)
                                    alpha = cardAlpha
                                    shape = cardCornerShape
                                    clip = true
                                    shadowElevation = (8.dp * detachShadowFactor).toPx()
                                }
                                .drawBehind {
                                    val progress = morphProgress.value
                                    val cardAlpha = ((progress - 0.01f) / 0.16f).coerceIn(0f, 1f)
                                    if (cardAlpha <= 0.005f) return@drawBehind
                                    val clamped = progress.coerceIn(0f, 1f)
                                    val cornerPx = lerp(idleCornerRadius, 24.dp, clamped).toPx()
                                    drawRoundRect(
                                        color = surfaceContainerHighColor,
                                        cornerRadius = CornerRadius(cornerPx, cornerPx),
                                    )
                                    val borderAlpha = ((progress - 0.28f) / 0.72f).coerceIn(0f, 1f) * 0.45f
                                    if (borderAlpha > 0.01f) {
                                        drawRoundRect(
                                            color = outlineVariantColor.copy(alpha = borderAlpha),
                                            cornerRadius = CornerRadius(cornerPx, cornerPx),
                                            style = Stroke(width = 0.8.dp.toPx()),
                                        )
                                    }
                                },
                        )
                    },
                    // 1: Menu items (composed once, animated in draw phase)
                    {
                        SonaCreateMenuCardContent(
                            enabled = canTriggerMenuItem,
                            highlightedOptionIndex = highlightedOptionIndex,
                            onStartLiveRecording = {
                                if (!actionDispatched) {
                                    actionDispatched = true
                                    onStartLiveRecording()
                                }
                            },
                            onStartBatchTranscription = {
                                if (!actionDispatched) {
                                    actionDispatched = true
                                    onStartBatchTranscription()
                                }
                            },
                            modifier = Modifier.graphicsLayer {
                                val progress = morphProgress.value
                                val contentReveal = ((progress - 0.18f) / 0.65f).coerceIn(0f, 1f)
                                val flowOffsetPx = (12.dp * (1f - contentReveal)).toPx()
                                val shiftX = when (placement) {
                                    SonaCreateMenuPlacement.ABOVE_END -> 0f
                                    SonaCreateMenuPlacement.END_TOP ->
                                        if (layoutDirection == LayoutDirection.Rtl) flowOffsetPx else -flowOffsetPx
                                }
                                val shiftY = when (placement) {
                                    SonaCreateMenuPlacement.ABOVE_END -> flowOffsetPx
                                    SonaCreateMenuPlacement.END_TOP -> 0f
                                }
                                val innerScale = lerp(0.92f, 1f, contentReveal)
                                alpha = contentReveal
                                scaleX = innerScale
                                scaleY = innerScale
                                translationX = shiftX
                                translationY = shiftY
                            },
                        )
                    },
                    // 2: Rotating '+' / 'x' anchor toggle button
                    {
                        Surface(
                            onClick = {
                                if (expanded) {
                                    onDismiss()
                                } else if (!actionDispatched) {
                                    onReopen()
                                }
                            },
                            enabled = toggleCanClick,
                            modifier = Modifier
                                .size(width = anchorWidthDp, height = anchorHeightDp)
                                .graphicsLayer {
                                    val p = morphProgress.value.coerceIn(0f, 1f)
                                    shape = toggleCornerShape
                                    clip = true
                                    shadowElevation = anchorElevation.toPx()
                                }
                                .drawBehind {
                                    val p = morphProgress.value.coerceIn(0f, 1f)
                                    drawRect(
                                        color = lerp(
                                            primaryColor,
                                            expandedToggleContainerColor,
                                            p,
                                        ),
                                    )
                                }
                                .semantics { contentDescription = toggleDesc },
                            shape = toggleCornerShape,
                            color = Color.Transparent,
                            contentColor = onPrimaryColor,
                            shadowElevation = 0.dp,
                        ) {
                            Box(
                                contentAlignment = Alignment.Center,
                                modifier = Modifier.graphicsLayer {
                                    rotationZ = 45f * morphProgress.value.coerceIn(0f, 1f)
                                },
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Add,
                                    contentDescription = null,
                                    tint = onPrimaryColor,
                                    modifier = Modifier
                                        .size(24.dp)
                                        .graphicsLayer {
                                            alpha = 1f - morphProgress.value.coerceIn(0f, 1f)
                                        },
                                )
                                Icon(
                                    imageVector = Icons.Rounded.Add,
                                    contentDescription = null,
                                    tint = expandedToggleContentColor,
                                    modifier = Modifier
                                        .size(24.dp)
                                        .graphicsLayer {
                                            alpha = morphProgress.value.coerceIn(0f, 1f)
                                        },
                                )
                            }
                        }
                    },
                ),
            ) { (chromeMeasurables, contentMeasurables, toggleMeasurables), constraints ->
                val maxMenuWidthPx = (constraints.maxWidth - screenEdgePaddingPx * 2).coerceAtLeast(0)
                val maxMenuHeightPx = (constraints.maxHeight - screenEdgePaddingPx * 2).coerceAtLeast(0)
                val contentPlaceable = contentMeasurables.first().measure(
                    Constraints(
                        minWidth = 0,
                        maxWidth = maxMenuWidthPx,
                        minHeight = 0,
                        maxHeight = maxMenuHeightPx,
                    ),
                )
                val targetWidthPx = contentPlaceable.width.toFloat()
                val targetHeightPx = contentPlaceable.height.toFloat()
                val targetRect = SonaCreateMenuGeometry.resolveTargetRect(
                    anchorRect = relativeAnchor,
                    cardWidthPx = targetWidthPx,
                    cardHeightPx = targetHeightPx,
                    placement = placement,
                    layoutDirection = layoutDirection,
                    viewportWidthPx = constraints.maxWidth.toFloat(),
                    viewportHeightPx = constraints.maxHeight.toFloat(),
                    menuGapPx = menuGapPx,
                    screenEdgePaddingPx = screenEdgePaddingPx.toFloat(),
                )
                val rootTargetRect = targetRect.translate(
                    translateX = overlayOriginInRoot.x,
                    translateY = overlayOriginInRoot.y,
                )
                if (lastReportedTargetRect.rect != rootTargetRect) {
                    lastReportedTargetRect.rect = rootTargetRect
                    currentOnTargetRect(rootTargetRect)
                }

                val progress = morphProgress.value
                val currentRect = SonaCreateMenuGeometry.interpolateMorphRect(
                    anchorRect = relativeAnchor,
                    targetRect = targetRect,
                    progress = progress,
                    placement = placement,
                    layoutDirection = layoutDirection,
                )
                val chromePlaceable = chromeMeasurables.first().measure(
                    Constraints.fixed(
                        width = currentRect.width.roundToInt().coerceAtLeast(0),
                        height = currentRect.height.roundToInt().coerceAtLeast(0),
                    ),
                )
                val togglePlaceable = toggleMeasurables.first().measure(
                    constraints.copy(minWidth = 0, minHeight = 0),
                )

                val contentX = (currentRect.left + (currentRect.width - targetWidthPx) / 2f).roundToInt()
                val contentY = (currentRect.top + (currentRect.height - targetHeightPx) / 2f).roundToInt()
                val cardCornerRadius = lerp(idleCornerRadius, 24.dp, progress.coerceIn(0f, 1f))
                val contentReveal = ((progress - 0.18f) / 0.65f).coerceIn(0f, 1f)

                layout(constraints.maxWidth, constraints.maxHeight) {
                    if (((progress - 0.01f) / 0.16f).coerceIn(0f, 1f) > 0.005f) {
                        chromePlaceable.place(
                            x = currentRect.left.roundToInt(),
                            y = currentRect.top.roundToInt(),
                        )
                    }
                    if (contentReveal > 0.005f) {
                        clipBoundsState.left = currentRect.left - contentX
                        clipBoundsState.top = currentRect.top - contentY
                        clipBoundsState.right = clipBoundsState.left + currentRect.width
                        clipBoundsState.bottom = clipBoundsState.top + currentRect.height
                        clipBoundsState.radiusPx = cardCornerRadius.toPx()
                        contentPlaceable.placeWithLayer(x = contentX, y = contentY) {
                            clip = true
                            shape = clipShape
                        }
                    }
                    // Place in physical root-relative coordinates so RTL mirroring does not flip X.
                    togglePlaceable.place(
                        x = relativeAnchor.left.roundToInt(),
                        y = relativeAnchor.top.roundToInt(),
                    )
                }
            }
        }
    }
}

@Composable
private fun SonaCreateMenuCardContent(
    enabled: Boolean,
    highlightedOptionIndex: Int?,
    onStartLiveRecording: () -> Unit,
    onStartBatchTranscription: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier = modifier
            .widthIn(min = 204.dp, max = 256.dp)
            .padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        SonaCreateMenuItem(
            icon = Icons.Rounded.Mic,
            label = stringResource(R.string.create_option_live_recording),
            badgeContainerColor = MaterialTheme.colorScheme.primaryContainer,
            badgeContentColor = MaterialTheme.colorScheme.onPrimaryContainer,
            highlighted = highlightedOptionIndex == 0,
            enabled = enabled,
            onClick = onStartLiveRecording,
        )
        SonaCreateMenuItem(
            icon = Icons.Rounded.AudioFile,
            label = stringResource(R.string.create_option_batch_transcription),
            badgeContainerColor = MaterialTheme.colorScheme.secondaryContainer,
            badgeContentColor = MaterialTheme.colorScheme.onSecondaryContainer,
            highlighted = highlightedOptionIndex == 1,
            enabled = enabled,
            onClick = onStartBatchTranscription,
        )
    }
}

@Composable
private fun SonaCreateMenuItem(
    icon: ImageVector,
    label: String,
    badgeContainerColor: Color,
    badgeContentColor: Color,
    highlighted: Boolean,
    enabled: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val itemShape = RoundedCornerShape(16.dp)
    val bgColor by animateColorAsState(
        targetValue = if (highlighted) {
            MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.65f)
        } else {
            Color.Transparent
        },
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "createMenuItemBg",
    )
    val scaleState = animateFloatAsState(
        targetValue = if (highlighted) 1.03f else 1f,
        animationSpec = SonaLiquidMotion.spatialSnappy(),
        label = "createMenuItemScale",
    )
    Row(
        modifier = modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = 52.dp)
            .graphicsLayer {
                val s = scaleState.value
                scaleX = s
                scaleY = s
            }
            .clip(itemShape)
            .background(bgColor)
            .clickable(
                enabled = enabled,
                interactionSource = interactionSource,
                indication = ripple(bounded = true),
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(
            modifier = Modifier
                .size(36.dp)
                .clip(RoundedCornerShape(12.dp))
                .background(badgeContainerColor),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                tint = badgeContentColor,
                modifier = Modifier.size(20.dp),
            )
        }
        Text(
            text = label,
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.SemiBold,
            color = MaterialTheme.colorScheme.onSurface,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
