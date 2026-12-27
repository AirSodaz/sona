package com.sona.android.app.ui.liquid

import android.graphics.Color as AndroidColor
import android.os.Build
import android.view.WindowManager
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.graphics.drawable.toDrawable
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.sona.android.app.R
import com.sona.android.app.navigation.SonaNavMotion
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.theme.LocalSonaDarkTheme
import kotlinx.coroutines.Job
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

object SonaLiquidSheetDefaults {
    val TopCornerRadius = SonaSheetSpec.SHEET_CORNER_DP.dp
    val SheetShape = RoundedCornerShape(
        topStart = TopCornerRadius,
        topEnd = TopCornerRadius,
    )
    val ContentHorizontalPadding = 24.dp
    val HeaderFadeOverhang = 10.dp
}

@Composable
fun SonaLiquidDragHandle(
    modifier: Modifier = Modifier,
    isDragging: Boolean = false,
) {
    val handleWidth by animateDpAsState(
        targetValue = if (isDragging) {
            SonaSheetSpec.HANDLE_WIDTH_DRAG_DP.dp
        } else {
            SonaSheetSpec.HANDLE_WIDTH_REST_DP.dp
        },
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "sheetDragHandleWidth",
    )
    Box(
        modifier = modifier
            .fillMaxWidth()
            .padding(top = 10.dp, bottom = 6.dp),
        contentAlignment = Alignment.Center,
    ) {
        Surface(
            modifier = Modifier.size(
                width = handleWidth,
                height = SonaSheetSpec.HANDLE_HEIGHT_DP.dp,
            ),
            shape = CircleShape,
            color = MaterialTheme.colorScheme.onSurfaceVariant.copy(
                alpha = if (isDragging) 0.52f else 0.36f,
            ),
        ) {}
    }
}

/**
 * Unified `prism_ui`-modeled fluid snap bottom sheet:
 * - Short sheets (`<= 50%`) wrap content compactly in a floating card (`8.dp` inset, `28.dp` corners).
 * - Long sheets open at **50%** height with a floating card frame and smoothly expand via drag or
 *   nested upward scroll up to **90%** (or natural height if shorter), morphing seamlessly into a
 *   full-width docked sheet with flat bottom corners.
 * - Uses velocity-aware spring settling (`stiffness = 1000/3`, throw overshoot `ratio -> 0.80`),
 *   `0.099s` velocity projection on release, and hyperbolic past-max rubber-band stretch.
 * - Supports a pinned floating header with top fade scrim, an optional pinned [footer] slot with
 *   dismiss overhang lift, IME unfloating, and [SonaSurfaceLevel.Page] tonal hierarchy.
 */
@Composable
fun SonaSnapSheet(
    onDismissRequest: () -> Unit,
    modifier: Modifier = Modifier,
    title: String? = null,
    leadingBadge: (@Composable () -> Unit)? = null,
    trailingAction: (@Composable () -> Unit)? = null,
    footer: (@Composable ColumnScope.(dismissWithAnimation: () -> Unit) -> Unit)? = null,
    floatingFooter: (@Composable BoxScope.(dismissWithAnimation: () -> Unit) -> Unit)? = null,
    bodyHorizontalPadding: Dp = SonaLiquidSheetDefaults.ContentHorizontalPadding,
    detents: List<Float> = SonaSheetSpec.DEFAULT_DETENTS,
    fitsContent: Boolean = true,
    dismissible: Boolean = true,
    secure: Boolean = false,
    content: @Composable ColumnScope.(dismissWithAnimation: () -> Unit) -> Unit,
) {
    val currentDismissible by rememberUpdatedState(dismissible)
    val currentOnDismissRequest by rememberUpdatedState(onDismissRequest)
    val isDark = LocalSonaDarkTheme.current

    Dialog(
        onDismissRequest = { if (currentDismissible) currentOnDismissRequest() },
        properties = DialogProperties(
            usePlatformDefaultWidth = false,
            decorFitsSystemWindows = false,
            dismissOnBackPress = false,
            dismissOnClickOutside = false,
        ),
    ) {
        val view = LocalView.current
        SideEffect {
            val window = (view.parent as? DialogWindowProvider)?.window
            if (window != null) {
                window.setDimAmount(0f)
                window.clearFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND)
                @Suppress("DEPRECATION")
                window.clearFlags(
                    WindowManager.LayoutParams.FLAG_TRANSLUCENT_STATUS or
                        WindowManager.LayoutParams.FLAG_TRANSLUCENT_NAVIGATION,
                )
                window.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS)
                window.setBackgroundDrawable(AndroidColor.TRANSPARENT.toDrawable())
                window.setLayout(
                    WindowManager.LayoutParams.MATCH_PARENT,
                    WindowManager.LayoutParams.MATCH_PARENT,
                )
                @Suppress("DEPRECATION")
                window.statusBarColor = AndroidColor.TRANSPARENT
                @Suppress("DEPRECATION")
                window.navigationBarColor = AndroidColor.TRANSPARENT
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    window.isStatusBarContrastEnforced = false
                    window.isNavigationBarContrastEnforced = false
                }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    window.attributes = window.attributes.apply {
                        layoutInDisplayCutoutMode =
                            WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
                    }
                } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                    window.attributes = window.attributes.apply {
                        layoutInDisplayCutoutMode =
                            WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
                    }
                }
                WindowCompat.setDecorFitsSystemWindows(window, false)
                @Suppress("DEPRECATION")
                window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING)
                WindowInsetsControllerCompat(window, view).apply {
                    isAppearanceLightStatusBars = !isDark
                    isAppearanceLightNavigationBars = !isDark
                }
            }
        }

        if (secure) {
            SecureScreenFlagEffect(enabled = true)
        }

        SonaSnapSheetViewport(
            onDismissRequest = currentOnDismissRequest,
            modifier = modifier,
            title = title,
            leadingBadge = leadingBadge,
            trailingAction = trailingAction,
            footer = footer,
            floatingFooter = floatingFooter,
            bodyHorizontalPadding = bodyHorizontalPadding,
            detents = detents,
            fitsContent = fitsContent,
            dismissible = currentDismissible,
            content = content,
        )
    }
}

@Composable
private fun SonaSnapSheetViewport(
    onDismissRequest: () -> Unit,
    modifier: Modifier,
    title: String?,
    leadingBadge: (@Composable () -> Unit)?,
    trailingAction: (@Composable () -> Unit)?,
    footer: (@Composable ColumnScope.(dismissWithAnimation: () -> Unit) -> Unit)?,
    floatingFooter: (@Composable BoxScope.(dismissWithAnimation: () -> Unit) -> Unit)?,
    bodyHorizontalPadding: Dp,
    detents: List<Float>,
    fitsContent: Boolean,
    dismissible: Boolean,
    content: @Composable ColumnScope.(dismissWithAnimation: () -> Unit) -> Unit,
) {
    val currentDismissible by rememberUpdatedState(dismissible)
    val currentOnDismissRequest by rememberUpdatedState(onDismissRequest)
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current
    val isDark = LocalSonaDarkTheme.current
    val colorScheme = MaterialTheme.colorScheme

    val presentation = remember { Animatable(0f) }
    val heightAnim = remember { Animatable(0f) }
    val overshootAnim = remember { Animatable(0f) }

    var dragPresentation by remember { mutableFloatStateOf(0f) }
    var dragHeightPx by remember { mutableFloatStateOf(0f) }
    var dragOvershootPx by remember { mutableFloatStateOf(0f) }

    var windowHeightPx by remember { mutableFloatStateOf(0f) }
    var naturalTotalHeightPx by remember { mutableFloatStateOf(Float.POSITIVE_INFINITY) }
    var currentStopIndex by remember { mutableIntStateOf(0) }
    var isDragging by remember { mutableStateOf(false) }
    var isSettling by remember { mutableStateOf(false) }
    var isDismissing by remember { mutableStateOf(false) }
    var hasRisen by remember { mutableStateOf(false) }
    var initialized by remember { mutableStateOf(false) }
    var settleJob by remember { mutableStateOf<Job?>(null) }

    val statusTopPx = WindowInsets.statusBars.getTop(density).toFloat()
    val navBottomPx = WindowInsets.navigationBars.getBottom(density).toFloat()
    val imeBottomPx = WindowInsets.ime.getBottom(density).toFloat()
    val keyboardHeightPx = max(imeBottomPx - navBottomPx, 0f)
    val availableHeightPx = max(windowHeightPx - statusTopPx - navBottomPx, 0f)

    val stackedPeekPx = with(density) { SonaSheetSpec.STACKED_PEEK_DP.dp.toPx() }
    val peakEasePx = with(density) { SonaSheetSpec.PEAK_EASE_DP.dp.toPx() }
    val rubberBandExtentPx = with(density) { SonaSheetSpec.RUBBER_BAND_EXTENT_DP.dp.toPx() }
    val compactBounceExtentPx = with(density) { SonaSheetSpec.COMPACT_BOUNCE_EXTENT_DP.dp.toPx() }
    val minExpandDeltaPx = with(density) { SonaSheetSpec.MIN_EXPAND_DELTA_DP.dp.toPx() }
    val keyboardUnfloatPx = with(density) { SonaSheetSpec.KEYBOARD_UNFLOAT_DP.dp.toPx() }

    val stops = remember(
        availableHeightPx,
        naturalTotalHeightPx,
        detents,
        keyboardHeightPx,
        fitsContent,
        stackedPeekPx,
        peakEasePx,
        minExpandDeltaPx,
    ) {
        SonaSheetPhysics.resolveSheetStops(
            availableHeightPx = availableHeightPx,
            naturalContentHeightPx = naturalTotalHeightPx,
            detents = detents,
            keyboardHeightPx = keyboardHeightPx,
            fitsContent = fitsContent,
            stackedPeekPx = stackedPeekPx,
            peakEasePx = peakEasePx,
            minExpandDeltaPx = minExpandDeltaPx,
        )
    }

    val safeStopIndex = currentStopIndex.coerceIn(0, (stops.size - 1).coerceAtLeast(0))
    val targetStopHeightPx = stops.getOrElse(safeStopIndex) { 0f }

    val currentStops by rememberUpdatedState(stops)
    val currentKeyboardHeightPx by rememberUpdatedState(keyboardHeightPx)
    val currentAvailableHeightPx by rememberUpdatedState(availableHeightPx)

    val dismissWithAnimation: (Float) -> Unit = remember {
        { initialVelocityFraction: Float ->
            if (!isDismissing) {
                isDismissing = true
                settleJob?.cancel()
                settleJob = scope.launch {
                    isSettling = true
                    val launch = SonaSheetPhysics.computeLaunchSpring(
                        distancePx = -presentation.value,
                        velocityPxPerSec = initialVelocityFraction,
                        overshoots = false,
                    )
                    try {
                        presentation.animateTo(
                            targetValue = 0f,
                            animationSpec = launch.toSpringSpec(visibilityThreshold = 0.002f),
                            initialVelocity = launch.velocityPxPerSec,
                        )
                    } finally {
                        if (settleJob === coroutineContext[Job]) {
                            isSettling = false
                        }
                        currentOnDismissRequest()
                    }
                }
            }
        }
    }

    val dismissSimple: () -> Unit = remember {
        { dismissWithAnimation(0f) }
    }

    // Enter animation once the host viewport has been measured.
    // Note: Do NOT include `initialized` as a key, otherwise flipping `initialized = true`
    // would cancel this coroutine before `presentation.animateTo(1f)` runs!
    val viewportReady = availableHeightPx > 0f
    LaunchedEffect(viewportReady) {
        if (!viewportReady || initialized) return@LaunchedEffect
        heightAnim.snapTo(currentStops.firstOrNull() ?: 0f)
        initialized = true
        presentation.animateTo(
            targetValue = 1f,
            animationSpec = spring(
                dampingRatio = 1f,
                stiffness = SonaSheetSpec.SPRING_STIFFNESS,
                visibilityThreshold = 0.002f,
            ),
        )
        hasRisen = true
    }

    // Track dynamic content / keyboard / stop adjustments while idle, and tighten an in-flight
    // upward settle immediately if natural content height is discovered below the 90% detent.
    LaunchedEffect(targetStopHeightPx) {
        if (!initialized || isDragging || isDismissing || targetStopHeightPx <= 0f) {
            return@LaunchedEffect
        }
        if (isSettling) {
            if (currentStopIndex > 0 && targetStopHeightPx < heightAnim.targetValue - 1f) {
                settleJob?.cancel()
                val carryVelocity = heightAnim.velocity
                settleJob = scope.launch {
                    isSettling = true
                    try {
                        coroutineScope {
                            if (overshootAnim.value > 0f) {
                                launch {
                                    overshootAnim.animateTo(
                                        targetValue = 0f,
                                        animationSpec = spring(
                                            dampingRatio = 1f,
                                            stiffness = SonaSheetSpec.SPRING_STIFFNESS,
                                            visibilityThreshold = 0.5f,
                                        ),
                                    )
                                }
                            }
                            val launchParams = SonaSheetPhysics.computeLaunchSpring(
                                distancePx = targetStopHeightPx - heightAnim.value,
                                velocityPxPerSec = carryVelocity,
                                overshoots = false,
                            )
                            heightAnim.animateTo(
                                targetValue = targetStopHeightPx,
                                animationSpec = launchParams.toSpringSpec(visibilityThreshold = 0.5f),
                                initialVelocity = launchParams.velocityPxPerSec,
                            )
                        }
                    } finally {
                        if (settleJob === coroutineContext[Job]) {
                            isSettling = false
                        }
                    }
                }
            }
            return@LaunchedEffect
        }
        if (abs(heightAnim.value - targetStopHeightPx) > 1f) {
            if (!hasRisen && presentation.value < 0.25f) {
                heightAnim.snapTo(targetStopHeightPx)
            } else {
                heightAnim.animateTo(
                    targetValue = targetStopHeightPx,
                    animationSpec = spring(
                        dampingRatio = 1f,
                        stiffness = SonaSheetSpec.SPRING_STIFFNESS,
                        visibilityThreshold = 0.5f,
                    ),
                )
            }
        }
    }

    fun stretchExtentPx(): Float {
        if (currentStops.size <= 1) return 0f
        val peak = SonaSheetPhysics.computePeakHeightPx(currentAvailableHeightPx, stackedPeekPx)
        val tallest = currentStops.lastOrNull() ?: 0f
        return (peak - currentKeyboardHeightPx - tallest).coerceIn(0f, rubberBandExtentPx)
    }

    fun applyDragUp(
        deltaUpPx: Float,
        allowRubberBand: Boolean,
    ): Float {
        val activeStops = currentStops
        val activeKeyboard = currentKeyboardHeightPx
        if (isDismissing || !initialized || activeStops.isEmpty()) return deltaUpPx
        if (!isDragging) {
            settleJob?.cancel()
            isSettling = false
            dragPresentation = presentation.value
            dragHeightPx = heightAnim.value
            dragOvershootPx = overshootAnim.value
            isDragging = true
        }

        val expandable = activeStops.size > 1
        val shortest = activeStops.first()
        val tallest = activeStops.last()
        val extent = max(shortest + activeKeyboard, 1f)
        var rest = deltaUpPx

        if (rest < 0f) {
            if (dragOvershootPx > 0f) {
                val relax = max(rest, -dragOvershootPx)
                dragOvershootPx += relax
                rest -= relax
            }
            if (rest < 0f && expandable && dragHeightPx > shortest) {
                val shrink = max(rest, shortest - dragHeightPx)
                dragHeightPx += shrink
                rest -= shrink
            }
            if (rest < 0f && currentDismissible) {
                dragPresentation = (dragPresentation + rest / extent).coerceIn(0f, 1f)
                rest = 0f
            }
        } else if (rest > 0f) {
            if (dragPresentation < 1f) {
                val restored = min(rest / extent, 1f - dragPresentation)
                dragPresentation += restored
                rest -= restored * extent
            }
            if (rest > 0f && expandable && dragHeightPx < tallest) {
                val grow = min(rest, tallest - dragHeightPx)
                dragHeightPx += grow
                rest -= grow
            }
            if (rest > 0f && allowRubberBand) {
                if (expandable) {
                    if (stretchExtentPx() > 0f) {
                        dragOvershootPx += rest
                        rest = 0f
                    }
                } else {
                    // Non-expandable (< 50%) sheet: lock height, accumulate only tactile micro-bounce.
                    dragOvershootPx += rest
                    rest = 0f
                }
            }
        }
        return deltaUpPx - rest
    }

    fun finishDrag(velocityUpPxPerSec: Float) {
        if (!isDragging) return
        val activeStops = currentStops
        val activeKeyboard = currentKeyboardHeightPx
        val expandable = activeStops.size > 1
        val releasePresentation = dragPresentation
        val releaseHeight = dragHeightPx
        val releaseOvershoot = dragOvershootPx
        dragOvershootPx = 0f
        isDragging = false
        if (isDismissing || activeStops.isEmpty()) return

        val stretched = if (expandable) {
            SonaSheetPhysics.computeRubberBandStretch(
                overshootPx = releaseOvershoot,
                stretchExtentPx = stretchExtentPx(),
            )
        } else {
            0f
        }
        val visualHeight = releaseHeight + stretched
        val target = SonaSheetPhysics.projectReleaseTarget(
            currentHeightPx = visualHeight,
            presentation = releasePresentation,
            velocityPxPerSec = velocityUpPxPerSec,
            stops = activeStops,
            keyboardHeightPx = activeKeyboard,
            dismissible = currentDismissible,
        )

        settleJob?.cancel()
        settleJob = scope.launch {
            isSettling = true
            try {
                coroutineScope {
                    presentation.snapTo(releasePresentation)
                    heightAnim.snapTo(releaseHeight)
                    overshootAnim.snapTo(releaseOvershoot)

                    if (releaseOvershoot > 0f) {
                        launch {
                            overshootAnim.animateTo(
                                targetValue = 0f,
                                animationSpec = if (expandable) {
                                    spring(
                                        dampingRatio = 1f,
                                        stiffness = SonaSheetSpec.SPRING_STIFFNESS,
                                        visibilityThreshold = 0.5f,
                                    )
                                } else {
                                    // Crisp tactile bounce-back for non-expandable (< 50%) sheets.
                                    SonaLiquidMotion.pressSpring()
                                },
                            )
                        }
                    }
                    when (target) {
                        SheetReleaseTarget.Dismiss -> {
                            val extent = max(activeStops.first() + activeKeyboard, 1f)
                            dismissWithAnimation(velocityUpPxPerSec / extent)
                        }
                        SheetReleaseTarget.Restore -> {
                            currentStopIndex = 0
                            val extent = max(activeStops.first() + activeKeyboard, 1f)
                            val launchParams = SonaSheetPhysics.computeLaunchSpring(
                                distancePx = 1f - releasePresentation,
                                velocityPxPerSec = velocityUpPxPerSec / extent,
                                overshoots = false,
                            )
                            presentation.animateTo(
                                targetValue = 1f,
                                animationSpec = launchParams.toSpringSpec(visibilityThreshold = 0.002f),
                                initialVelocity = launchParams.velocityPxPerSec,
                            )
                        }
                        is SheetReleaseTarget.SettleTo -> {
                            val clampedIndex = target.stopIndex.coerceIn(0, activeStops.lastIndex)
                            currentStopIndex = clampedIndex
                            val destination = activeStops[clampedIndex]
                            val launchParams = SonaSheetPhysics.computeLaunchSpring(
                                distancePx = destination - releaseHeight,
                                velocityPxPerSec = velocityUpPxPerSec,
                                overshoots = true,
                            )
                            heightAnim.animateTo(
                                targetValue = destination,
                                animationSpec = launchParams.toSpringSpec(visibilityThreshold = 0.5f),
                                initialVelocity = launchParams.velocityPxPerSec,
                            )
                        }
                    }
                }
            } finally {
                if (settleJob === coroutineContext[Job]) {
                    isSettling = false
                }
            }
        }
    }

    val nestedScrollConnection = remember {
        var sheetOwnsGesture = false
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                if (source != NestedScrollSource.UserInput || available.y == 0f) return Offset.Zero
                val growUp = -available.y
                val tallest = currentStops.lastOrNull() ?: 0f
                val livePres = if (isDragging) dragPresentation else presentation.value
                val liveH = if (isDragging) dragHeightPx else heightAnim.value
                if (growUp > 0f && (livePres < 1f || liveH < tallest - 0.5f)) {
                    sheetOwnsGesture = true
                    val consumedUp = applyDragUp(growUp, allowRubberBand = false)
                    return Offset(0f, -consumedUp)
                }
                if (growUp < 0f && sheetOwnsGesture) {
                    val consumedDown = applyDragUp(growUp, allowRubberBand = false)
                    return Offset(0f, -consumedDown)
                }
                return Offset.Zero
            }

            override fun onPostScroll(
                consumed: Offset,
                available: Offset,
                source: NestedScrollSource,
            ): Offset {
                if (source != NestedScrollSource.UserInput) return Offset.Zero
                if (available.y > 0f) {
                    sheetOwnsGesture = true
                    val consumedDown = applyDragUp(-available.y, allowRubberBand = false)
                    return Offset(0f, -consumedDown)
                }
                if (available.y < 0f && currentStops.size <= 1) {
                    // Non-expandable (< 50%) sheet: give subtle elastic micro-bounce on upward tug.
                    sheetOwnsGesture = true
                    val consumedUp = applyDragUp(-available.y, allowRubberBand = true)
                    return Offset(0f, -consumedUp)
                }
                return Offset.Zero
            }

            override suspend fun onPreFling(available: Velocity): Velocity {
                val livePres = if (isDragging) dragPresentation else presentation.value
                val liveOver = if (isDragging) dragOvershootPx else overshootAnim.value
                if (sheetOwnsGesture || livePres < 1f || liveOver > 0f) {
                    sheetOwnsGesture = false
                    finishDrag(velocityUpPxPerSec = -available.y)
                    return Velocity(0f, available.y)
                }
                return Velocity.Zero
            }

            override suspend fun onPostFling(consumed: Velocity, available: Velocity): Velocity {
                if (sheetOwnsGesture) {
                    sheetOwnsGesture = false
                    finishDrag(velocityUpPxPerSec = -available.y)
                    return Velocity(0f, available.y)
                }
                return Velocity.Zero
            }
        }
    }

    val predictiveBackProgress = remember { Animatable(0f) }

    PredictiveBackHandler(enabled = true) { progress ->
        if (isDismissing) {
            progress.collect { }
            return@PredictiveBackHandler
        }
        try {
            progress.collect { backEvent ->
                val damped = SonaNavMotion.dampedRubberBandProgress(backEvent.progress)
                val target = if (currentDismissible) damped else damped * 0.25f
                predictiveBackProgress.snapTo(target.coerceIn(0f, 1f))
            }
            if (currentDismissible) {
                dismissSimple()
            } else {
                scope.launch {
                    predictiveBackProgress.animateTo(
                        targetValue = 0f,
                        animationSpec = SonaNavMotion.predictiveBackCancelSpringSpec(),
                    )
                }
            }
        } catch (cancelled: CancellationException) {
            scope.launch {
                predictiveBackProgress.animateTo(
                    targetValue = 0f,
                    animationSpec = SonaNavMotion.predictiveBackCancelSpringSpec(),
                )
            }
            throw cancelled
        }
    }

    val isExpandable = stops.size > 1
    val livePresentation = if (isDragging) dragPresentation else presentation.value
    val liveBaseHeight = if (isDragging) dragHeightPx else heightAnim.value
    val liveOvershoot = if (isDragging) dragOvershootPx else overshootAnim.value

    val stretchedOvershoot = if (isExpandable) {
        SonaSheetPhysics.computeRubberBandStretch(
            overshootPx = liveOvershoot,
            stretchExtentPx = stretchExtentPx(),
        )
    } else {
        0f
    }
    val compactFeedback = if (!isExpandable) {
        SonaSheetPhysics.computeCompactUpwardFeedback(
            overshootPx = liveOvershoot,
            bounceExtentPx = compactBounceExtentPx,
        )
    } else {
        CompactUpwardFeedback(translationYPx = 0f, scaleY = 1f)
    }
    val activeHeightPx = if (initialized) {
        liveBaseHeight + stretchedOvershoot
    } else {
        targetStopHeightPx
    }
    val placement = SonaSheetPhysics.computeSheetPlacement(
        shownHeightPx = activeHeightPx,
        stops = stops,
        presentation = livePresentation,
        keyboardHeightPx = keyboardHeightPx,
        keyboardUnfloatPx = keyboardUnfloatPx,
        availableHeightPx = availableHeightPx,
        detents = detents,
        hasRisen = hasRisen,
    )

    val sheetSurfaceColor = SonaSurfaceLevel.Page.colorOf(colorScheme, isDark)
    val sheetShape = RoundedCornerShape(
        topStart = placement.topCornerDp.dp,
        topEnd = placement.topCornerDp.dp,
        bottomStart = placement.bottomCornerDp.dp,
        bottomEnd = placement.bottomCornerDp.dp,
    )
    val sheetBorder = if (placement.floatFactor > 0.02f) {
        BorderStroke(
            width = 0.6.dp,
            color = colorScheme.outlineVariant.copy(alpha = (0.32f * placement.floatFactor)),
        )
    } else {
        null
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .onSizeChanged { windowHeightPx = it.height.toFloat() },
        contentAlignment = Alignment.BottomCenter,
    ) {
        // Animated modal scrim synchronized with sheet presentation and predictive back progress.
        Box(
            modifier = Modifier
                .fillMaxSize()
                .drawBehind {
                    val backP = predictiveBackProgress.value.coerceIn(0f, 1f)
                    val effectiveAlpha = placement.scrimAlpha * (1f - backP * 0.45f)
                    if (effectiveAlpha > 0.001f) {
                        drawRect(color = Color.Black.copy(alpha = effectiveAlpha))
                    }
                }
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    enabled = currentDismissible && !isDismissing,
                    onClick = dismissSimple,
                ),
        )

        if (availableHeightPx > 0f) {
            val navBottomDp = with(density) { navBottomPx.toDp() }
            val keyboardBottomDp = with(density) { keyboardHeightPx.toDp() }
            val externalBottomPaddingDp = if (keyboardHeightPx > 0f) {
                navBottomDp + keyboardBottomDp + placement.bottomFloatGapDp.dp
            } else {
                (navBottomDp * placement.floatFactor) + placement.bottomFloatGapDp.dp
            }
            // Docked bottom nav bar extension lives strictly outside measured content height so
            // transitioning `floatFactor` (1 -> 0) can never inflate `measuredTotal` across 50%.
            val internalBottomExtensionPx = if (keyboardHeightPx > 0f) {
                0
            } else {
                (navBottomPx * (1f - placement.floatFactor)).roundToInt().coerceAtLeast(0)
            }

            val slideTranslationY = (1f - livePresentation) * (
                max(activeHeightPx, stops.firstOrNull() ?: 0f) +
                    internalBottomExtensionPx +
                    with(density) { externalBottomPaddingDp.toPx() }
                )

            val sheetDraggableModifier = Modifier.draggable(
                orientation = Orientation.Vertical,
                state = rememberDraggableState { deltaY ->
                    applyDragUp(deltaUpPx = -deltaY, allowRubberBand = true)
                },
                onDragStopped = { velocityY ->
                    finishDrag(velocityUpPxPerSec = -velocityY)
                },
            )

            Surface(
                modifier = modifier
                    .fillMaxWidth()
                    .padding(
                        start = placement.horizontalInsetDp.dp,
                        end = placement.horizontalInsetDp.dp,
                        bottom = externalBottomPaddingDp,
                    )
                    .graphicsLayer {
                        val backP = predictiveBackProgress.value.coerceIn(0f, 1f)
                        val backScale = 1f - backP * 0.06f
                        val backDropPx = size.height * 0.08f * backP
                        translationY = slideTranslationY + compactFeedback.translationYPx + backDropPx
                        scaleX = backScale
                        scaleY = compactFeedback.scaleY * backScale
                        transformOrigin = TransformOrigin(0.5f, 1f)
                        alpha = if (initialized) 1f else 0f
                    }
                    .pointerInput(Unit) {
                        detectTapGestures(onTap = {})
                    }
                    .then(sheetDraggableModifier)
                    .nestedScroll(nestedScrollConnection),
                shape = sheetShape,
                color = sheetSurfaceColor,
                contentColor = colorScheme.onSurface,
                tonalElevation = 0.dp,
                shadowElevation = (10f * placement.floatFactor).dp,
                border = sheetBorder,
            ) {
                ProvideSonaSurfaceLevel(
                    level = SonaSurfaceLevel.Page,
                    inSheet = true,
                ) {
                    val headerDraggableModifier = Modifier.draggable(
                        orientation = Orientation.Vertical,
                        state = rememberDraggableState { deltaY ->
                            applyDragUp(deltaUpPx = -deltaY, allowRubberBand = true)
                        },
                        onDragStopped = { velocityY ->
                            finishDrag(velocityUpPxPerSec = -velocityY)
                        },
                    )

                    val showHeaderRow = !title.isNullOrBlank() ||
                        leadingBadge != null ||
                        trailingAction != null

                    val shortestDetentPx = (detents.minOrNull() ?: 0.50f) * availableHeightPx
                    val tallestDetentPx = (detents.maxOrNull() ?: 0.90f) * availableHeightPx
                    val peakMaxPx = max(
                        SonaSheetPhysics.computePeakHeightPx(availableHeightPx, stackedPeekPx) -
                            keyboardHeightPx,
                        0f,
                    )

                    Layout(
                        modifier = Modifier.fillMaxWidth(),
                        content = {
                            // Slot 0: Header (drag handle + title row + subtle bottom fade scrim)
                            Box(modifier = Modifier.fillMaxWidth()) {
                                Column(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .then(headerDraggableModifier)
                                        .padding(
                                            bottom = if (showHeaderRow) 10.dp else 4.dp,
                                        ),
                                ) {
                                    if (dismissible) {
                                        SonaLiquidDragHandle(isDragging = isDragging)
                                    } else {
                                        Spacer(Modifier.height(16.dp))
                                    }
                                    if (showHeaderRow) {
                                        Row(
                                            modifier = Modifier
                                                .fillMaxWidth()
                                                .padding(
                                                    horizontal = SonaLiquidSheetDefaults.ContentHorizontalPadding,
                                                ),
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                                        ) {
                                            if (leadingBadge != null) {
                                                leadingBadge()
                                            }
                                            if (!title.isNullOrBlank()) {
                                                Text(
                                                    text = title,
                                                    style = MaterialTheme.typography.titleLarge,
                                                    fontWeight = FontWeight.Bold,
                                                    maxLines = 2,
                                                    overflow = TextOverflow.Ellipsis,
                                                    modifier = Modifier.weight(1f),
                                                )
                                            } else {
                                                Spacer(Modifier.weight(1f))
                                            }
                                            trailingAction?.invoke()
                                        }
                                    }
                                }
                            }

                            // Slot 1: Body content
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(horizontal = bodyHorizontalPadding)
                                    .padding(
                                        top = 4.dp,
                                        bottom = when {
                                            floatingFooter != null && footer == null -> 0.dp
                                            footer != null -> 12.dp
                                            else -> 20.dp
                                        },
                                    ),
                                verticalArrangement = Arrangement.spacedBy(14.dp),
                            ) {
                                content(dismissSimple)
                            }

                            // Slot 2: Top fade overhang scrim below header (FloatingHeader effect)
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(SonaLiquidSheetDefaults.HeaderFadeOverhang)
                                    .background(
                                        Brush.verticalGradient(
                                            colors = listOf(
                                                sheetSurfaceColor.copy(alpha = 0.92f),
                                                sheetSurfaceColor.copy(alpha = 0f),
                                            ),
                                        ),
                                    ),
                            )

                            // Slot 3: Optional sticky footer moving rigidly with the sheet
                            if (footer != null) {
                                Column(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .background(sheetSurfaceColor),
                                ) {
                                    HorizontalDivider(
                                        thickness = 0.6.dp,
                                        color = colorScheme.outlineVariant.copy(alpha = 0.35f),
                                    )
                                    Column(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(
                                                start = SonaLiquidSheetDefaults.ContentHorizontalPadding,
                                                end = SonaLiquidSheetDefaults.ContentHorizontalPadding,
                                                top = 12.dp,
                                                bottom = 16.dp,
                                            ),
                                        verticalArrangement = Arrangement.spacedBy(10.dp),
                                    ) {
                                        footer(dismissSimple)
                                    }
                                }
                            } else {
                                Spacer(Modifier.size(0.dp))
                            }

                            // Slot 4: Optional floating bottom overlay bar (prism_ui FloatingFootBar)
                            if (floatingFooter != null) {
                                Box(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .background(
                                            Brush.verticalGradient(
                                                colors = listOf(
                                                    sheetSurfaceColor.copy(alpha = 0f),
                                                    sheetSurfaceColor.copy(alpha = 0.72f),
                                                    sheetSurfaceColor.copy(alpha = 0.94f),
                                                ),
                                            ),
                                        ),
                                ) {
                                    floatingFooter(dismissSimple)
                                }
                            } else {
                                Spacer(Modifier.size(0.dp))
                            }
                        },
                    ) { measurables, constraints ->
                        val width = constraints.maxWidth
                        val widthConstraints = Constraints(minWidth = width, maxWidth = width)

                        val headerPlaceable = measurables[0].measure(
                            widthConstraints.copy(maxHeight = peakMaxPx.roundToInt().coerceAtLeast(0)),
                        )
                        val footerPlaceable = measurables[3].measure(
                            widthConstraints.copy(
                                maxHeight = (peakMaxPx * 0.45f).roundToInt().coerceAtLeast(0),
                            ),
                        )
                        val floatingFooterPlaceable = measurables[4].measure(
                            widthConstraints.copy(
                                maxHeight = (peakMaxPx * 0.45f).roundToInt().coerceAtLeast(0),
                            ),
                        )
                        val fadePlaceable = measurables[2].measure(widthConstraints)

                        val chromeHeight = headerPlaceable.height + footerPlaceable.height
                        val maxTallestPx = min(tallestDetentPx, peakMaxPx)
                        val maxShortestPx = min(shortestDetentPx, peakMaxPx)

                        // Continuously track activeHeightPx during drag and spring settle so body
                        // and sticky footer stay seamlessly aligned without bottom-edge crushing.
                        val roomForBodyPx = when {
                            !isExpandable -> maxShortestPx
                            isDragging || isSettling -> activeHeightPx.coerceIn(
                                minimumValue = min(maxShortestPx, maxTallestPx),
                                maximumValue = max(maxShortestPx, maxTallestPx),
                            )
                            currentStopIndex > 0 -> maxTallestPx
                            else -> maxShortestPx
                        }
                        val bodyMaxH = (roomForBodyPx - chromeHeight)
                            .roundToInt()
                            .coerceAtLeast(0)
                        val bodyPlaceable = measurables[1].measure(
                            Constraints(
                                minWidth = width,
                                maxWidth = width,
                                minHeight = 0,
                                maxHeight = bodyMaxH,
                            ),
                        )

                        val measuredBodyHeight = max(bodyPlaceable.height, floatingFooterPlaceable.height)
                        val measuredTotal = (chromeHeight + measuredBodyHeight).toFloat()
                        val nextNatural = SonaSheetPhysics.resolveNextNaturalContentHeight(
                            currentNaturalHeightPx = naturalTotalHeightPx,
                            fitsContent = fitsContent,
                            bodyMaxH = bodyMaxH,
                            bodyMeasuredHeight = bodyPlaceable.height,
                            measuredTotalPx = measuredTotal,
                            isDraggingOrSettling = isDragging || isSettling,
                        )
                        if (nextNatural != naturalTotalHeightPx) {
                            naturalTotalHeightPx = nextNatural
                        }

                        val visualTargetHeight = if (initialized) {
                            activeHeightPx
                        } else {
                            min(measuredTotal, maxShortestPx)
                        }
                        val contentLayoutHeight = visualTargetHeight
                            .roundToInt()
                            .coerceIn(
                                minimumValue = (chromeHeight + floatingFooterPlaceable.height)
                                    .coerceAtMost(peakMaxPx.roundToInt().coerceAtLeast(0)),
                                maximumValue = peakMaxPx.roundToInt().coerceAtLeast(chromeHeight),
                            )
                        val totalLayoutHeight = contentLayoutHeight + internalBottomExtensionPx

                        layout(width, totalLayoutHeight) {
                            // Place body behind header/footer so fade scrim and floating/sticky footers overlay cleanly.
                            bodyPlaceable.placeRelative(0, headerPlaceable.height)
                            fadePlaceable.placeRelative(0, headerPlaceable.height)
                            headerPlaceable.placeRelative(0, 0)
                            if (floatingFooterPlaceable.height > 0) {
                                floatingFooterPlaceable.placeRelative(
                                    0,
                                    contentLayoutHeight - footerPlaceable.height - floatingFooterPlaceable.height,
                                )
                            }
                            if (footerPlaceable.height > 0) {
                                footerPlaceable.placeRelative(0, contentLayoutHeight - footerPlaceable.height)
                            }
                        }
                    }
                }
            }
        }
    }
}

internal fun <T> filterSonaOptions(
    options: List<SonaOptionItem<T>>,
    query: String,
): List<SonaOptionItem<T>> {
    val trimmed = query.trim()
    if (trimmed.isEmpty()) return options
    return options.filter { option ->
        option.label.contains(trimmed, ignoreCase = true) ||
            option.supportingText?.contains(trimmed, ignoreCase = true) == true
    }
}

/**
 * Thumb-friendly fluid option sheet replacing centered single-choice AlertDialogs.
 * Short option lists wrap compactly; long lists open at 50% and expand smoothly up to 90%.
 * Automatically enables a docked bottom floating search bar when `options.size >= 10`
 * (matching `prism_ui`'s `sheetSearchMinItemCount`), unless explicitly overridden via [searchable].
 */
@Composable
fun <T> SonaOptionSheet(
    title: String,
    options: List<SonaOptionItem<T>>,
    selectedValue: T?,
    onSelect: (T) -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    hasSelection: Boolean = true,
    searchable: Boolean? = null,
    searchPlaceholder: String? = null,
) {
    if (options.isEmpty()) {
        LaunchedEffect(Unit) { onDismiss() }
        return
    }

    val showSearch = searchable ?: (options.size >= SonaSearchFieldDefaults.SheetSearchMinItemCount)
    var searchQuery by remember { mutableStateOf("") }
    val visibleOptions = remember(options, searchQuery, showSearch) {
        if (showSearch) filterSonaOptions(options, searchQuery) else options
    }
    val resolvedPlaceholder = searchPlaceholder ?: stringResource(R.string.action_search)

    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = title,
        bodyHorizontalPadding = 0.dp,
        floatingFooter = if (showSearch) {
            {
                SonaFloatingSearchBar(
                    value = searchQuery,
                    onValueChange = { searchQuery = it },
                    placeholder = resolvedPlaceholder,
                )
            }
        } else {
            null
        },
        modifier = modifier,
    ) { dismissWithAnimation ->
        var selectionLocked by remember { mutableStateOf(false) }
        LazyColumn(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f, fill = false)
                .then(if (hasSelection) Modifier.selectableGroup() else Modifier),
            contentPadding = PaddingValues(
                start = SonaLiquidSheetDefaults.ContentHorizontalPadding,
                end = SonaLiquidSheetDefaults.ContentHorizontalPadding,
                top = 4.dp,
                bottom = if (showSearch) SonaSearchFieldDefaults.FloatingBottomContentInset else 4.dp,
            ),
            verticalArrangement = Arrangement.spacedBy(SonaSheetOptionDefaults.ItemSpacing),
        ) {
            itemsIndexed(
                items = visibleOptions,
                key = { index, option -> "${index}_${option.label}_${option.value}" },
            ) { _, option ->
                val selected = hasSelection && option.value == selectedValue
                val itemEnabled = option.enabled && !selectionLocked
                SonaSheetOptionCard(
                    title = option.label,
                    subtitle = option.supportingText,
                    selected = selected,
                    selectableRole = hasSelection,
                    enabled = itemEnabled,
                    onClick = {
                        if (!selectionLocked) {
                            selectionLocked = true
                            onSelect(option.value)
                            dismissWithAnimation()
                        }
                    },
                )
            }
        }
    }
}

/**
 * Thumb-friendly fluid form sheet with IME unfloating, sticky action footer, and optional extra fields.
 */
@Composable
fun SonaFormSheet(
    title: String,
    value: String,
    onValueChange: (String) -> Unit,
    confirmText: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    label: String? = null,
    confirmEnabled: Boolean = value.isNotBlank(),
    dismissText: String = stringResource(R.string.action_cancel),
    extraContent: (@Composable ColumnScope.(dismissWithAnimation: () -> Unit) -> Unit)? = null,
) {
    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current
    val focusRequester = remember { FocusRequester() }
    var submitted by remember { mutableStateOf(false) }

    LaunchedEffect(value) {
        submitted = false
    }

    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = title,
        modifier = modifier,
        footer = { dismissWithAnimation ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                OutlinedButton(
                    onClick = dismissWithAnimation,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Text(dismissText)
                }
                Button(
                    onClick = {
                        if (!submitted) {
                            submitted = true
                            keyboardController?.hide()
                            focusManager.clearFocus()
                            onConfirm()
                        }
                    },
                    enabled = confirmEnabled && !submitted,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Text(confirmText)
                }
            }
        },
    ) { dismissWithAnimation ->
        LaunchedEffect(Unit) {
            focusRequester.requestFocus()
        }

        OutlinedTextField(
            value = value,
            onValueChange = onValueChange,
            label = label?.let { text -> { Text(text) } },
            shape = RoundedCornerShape(16.dp),
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.Sentences,
                imeAction = ImeAction.Done,
            ),
            keyboardActions = KeyboardActions(
                onDone = {
                    keyboardController?.hide()
                    focusManager.clearFocus()
                    if (confirmEnabled && !submitted) {
                        submitted = true
                        onConfirm()
                    }
                },
            ),
            singleLine = true,
            modifier = Modifier
                .fillMaxWidth()
                .focusRequester(focusRequester),
        )

        extraContent?.invoke(this, dismissWithAnimation)
    }
}

/**
 * Thumb-friendly fluid confirmation sheet replacing centered AlertDialogs.
 */
@Composable
fun SonaConfirmSheet(
    title: String,
    message: String,
    confirmText: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    dismissText: String = stringResource(R.string.action_cancel),
    destructive: Boolean = false,
    confirmEnabled: Boolean = true,
) {
    var pendingConfirm by remember { mutableStateOf(false) }
    SonaSnapSheet(
        onDismissRequest = {
            if (pendingConfirm) {
                pendingConfirm = false
                onConfirm()
            } else {
                onDismiss()
            }
        },
        title = title,
        modifier = modifier,
        footer = { dismissWithAnimation ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                OutlinedButton(
                    onClick = dismissWithAnimation,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Text(dismissText)
                }
                Button(
                    onClick = {
                        if (!pendingConfirm) {
                            pendingConfirm = true
                            dismissWithAnimation()
                        }
                    },
                    enabled = confirmEnabled,
                    colors = if (destructive) {
                        ButtonDefaults.buttonColors(
                            containerColor = MaterialTheme.colorScheme.error,
                            contentColor = MaterialTheme.colorScheme.onError,
                        )
                    } else {
                        ButtonDefaults.buttonColors()
                    },
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Text(confirmText)
                }
            }
        },
    ) {
        Text(
            text = message,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
