package com.sona.android.app.navigation

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import com.sona.android.app.feature.settings.SettingsSection
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.abs
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * Unified foreground sub-page destinations rendered above the root shell (including the mobile
 * floating dock) with a single continuous Animatable stack transition engine.
 */
internal sealed interface SonaSubPage {
    val stateKey: String
    val route: String

    data class LibraryDetail(val historyId: String) : SonaSubPage {
        override val stateKey: String get() = "library_detail:$historyId"
        override val route: String get() = libraryDetailRoute(historyId)
    }

    data class SettingsDetail(val section: SettingsSection) : SonaSubPage {
        override val stateKey: String get() = "settings_detail:${section.route}"
        override val route: String get() = settingsRoute(section)
    }

    fun encode(): String = when (this) {
        is LibraryDetail -> "$LIBRARY_PREFIX$historyId"
        is SettingsDetail -> "$SETTINGS_PREFIX${section.route}"
    }

    companion object {
        private const val LIBRARY_PREFIX = "library:"
        private const val SETTINGS_PREFIX = "settings:"

        fun decode(encoded: String): SonaSubPage? = when {
            encoded.startsWith(LIBRARY_PREFIX) -> {
                encoded.removePrefix(LIBRARY_PREFIX)
                    .takeIf(String::isNotBlank)
                    ?.let(::LibraryDetail)
            }

            encoded.startsWith(SETTINGS_PREFIX) -> {
                SettingsSection.fromRoute(encoded.removePrefix(SETTINGS_PREFIX))
                    ?.let(::SettingsDetail)
            }

            else -> null
        }
    }
}

internal data class TwoPaneReconciliationResult(
    val remainingStack: List<SonaSubPage>,
    val promotedSettingsSection: SettingsSection?,
)

/**
 * Pure stack transitions for the unified sub-page stack.
 */
internal object SonaSubPageStackPolicy {
    fun push(
        stack: List<SonaSubPage>,
        target: SonaSubPage,
        resetStack: Boolean = false,
    ): List<SonaSubPage> = when {
        resetStack -> listOf(target)
        stack.lastOrNull() == target -> stack
        target is SonaSubPage.LibraryDetail && stack.any { it == target } -> {
            stack.filterNot { it == target } + target
        }

        else -> stack + target
    }

    fun pop(stack: List<SonaSubPage>): List<SonaSubPage> =
        if (stack.size <= 1) emptyList() else stack.dropLast(1)

    fun popIfTop(
        stack: List<SonaSubPage>,
        expectedTop: SonaSubPage,
    ): List<SonaSubPage>? =
        if (stack.lastOrNull() == expectedTop) pop(stack) else null

    fun encodeAll(stack: List<SonaSubPage>): List<String> =
        stack.map(SonaSubPage::encode)

    fun decodeAll(encoded: List<String>): List<SonaSubPage> =
        encoded.mapNotNull(SonaSubPage::decode)

    /**
     * When resizing from single-pane into two-pane Settings (e.g. unfolding a foldable), promotes
     * settings-only sub-pages into the two-pane detail selection instead of leaving a redundant
     * single-pane Settings overlay on top of the two-pane scaffold.
     */
    fun reconcileForTwoPane(
        stack: List<SonaSubPage>,
        activeRootTab: SonaDestination,
    ): TwoPaneReconciliationResult {
        if (
            activeRootTab == SonaDestination.SETTINGS &&
            stack.isNotEmpty() &&
            stack.all { it is SonaSubPage.SettingsDetail }
        ) {
            val topSection = (stack.last() as SonaSubPage.SettingsDetail).section
            return TwoPaneReconciliationResult(
                remainingStack = emptyList(),
                promotedSettingsSection = topSection,
            )
        }
        return TwoPaneReconciliationResult(
            remainingStack = stack,
            promotedSettingsSection = null,
        )
    }
}

/**
 * Hosts the root shell (Depth 0) and any number of stacked sub-pages (Depth 1..N) using the
 * single-source-of-truth `Animatable<Float>` motion engine originally crafted for single-pane
 * Settings transitions:
 * - Forward enter: `spatialExpressive()`, +30% horizontal slide, 0..35% alpha ramp, 24dp corners, 10dp shadow.
 * - Programmatic pop: `spatialExpressive()`, scale 1->0.90, +30% slide, quadratic tail fade, 24dp corners, 10dp shadow.
 * - Predictive back: linear scrub with official `(width * 0.05 - 8dp)` shift, `fastSpatialSpringSpec()` commit,
 *   `predictiveBackCancelSpringSpec()` cancel.
 * - Underlying parent (including the mobile floating dock inside Depth 0): 1->0.96 scale, -8% parallax,
 *   14% black scrim, skipped draw and blocked pointers once covered.
 */
private fun subPageStateHolderKey(depth: Int, page: SonaSubPage): String =
    "subpage_${depth}_${page.stateKey}"

@Composable
internal fun SonaSubPageStackHost(
    stack: List<SonaSubPage>,
    predictiveBackEnabled: Boolean,
    onPredictiveBackCommitted: (updatedStack: List<SonaSubPage>, poppedPage: SonaSubPage) -> Unit,
    modifier: Modifier = Modifier,
    baseContent: @Composable () -> Unit,
    subPageContent: @Composable (page: SonaSubPage, depth: Int, isTopLayer: Boolean) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val stateHolder = rememberSaveableStateHolder()
    val density = LocalDensity.current
    val isRtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val defaultSwipeEdge = if (isRtl) SonaNavMotion.SWIPE_EDGE_RIGHT else 0
    val forwardSign = if (isRtl) -1f else 1f
    val maxCornerRadius = SonaNavMotion.PREDICTIVE_BACK_CORNER_RADIUS_DP.dp
    val maxElevationPx = with(density) { SonaNavMotion.PREDICTIVE_BACK_ELEVATION_DP.dp.toPx() }
    val predictiveEdgeGapPx = with(density) { SonaNavMotion.PREDICTIVE_BACK_EDGE_GAP_DP.dp.toPx() }

    var renderedStack by remember { mutableStateOf(stack) }
    var activeStateKeys by remember {
        mutableStateOf(
            stack.mapIndexed { idx, page -> subPageStateHolderKey(idx + 1, page) }.toSet(),
        )
    }
    val stackDepthProgress = remember { Animatable(stack.size.toFloat()) }
    var predictiveBackCommitting by remember { mutableStateOf(false) }
    var isPopAnimation by remember { mutableStateOf(false) }
    var popSwipeEdge by remember { mutableIntStateOf(defaultSwipeEdge) }
    var isPredictiveScrubbing by remember { mutableStateOf(false) }
    var predictiveBackGeneration by remember { mutableIntStateOf(0) }
    var cancelAnimationJob by remember { mutableStateOf<Job?>(null) }

    val currentStack by rememberUpdatedState(stack)
    val currentOnPredictiveBackCommitted by rememberUpdatedState(onPredictiveBackCommitted)

    val syncRenderedStack: (List<SonaSubPage>) -> Unit = { nextStack ->
        val nextKeys = nextStack.mapIndexed { idx, page ->
            subPageStateHolderKey(idx + 1, page)
        }.toSet()
        (activeStateKeys - nextKeys).forEach(stateHolder::removeState)
        activeStateKeys = nextKeys
        renderedStack = nextStack
    }

    LaunchedEffect(stack, isPredictiveScrubbing) {
        if (isPredictiveScrubbing) return@LaunchedEffect
        val targetDepth = stack.size
        val currentRendered = renderedStack
        when {
            targetDepth > currentRendered.size -> {
                isPopAnimation = false
                syncRenderedStack(stack)
                stackDepthProgress.animateTo(
                    targetValue = targetDepth.toFloat(),
                    animationSpec = SonaLiquidMotion.spatialExpressive(),
                )
            }

            targetDepth < currentRendered.size -> {
                isPopAnimation = true
                popSwipeEdge = defaultSwipeEdge
                stackDepthProgress.animateTo(
                    targetValue = targetDepth.toFloat(),
                    animationSpec = SonaLiquidMotion.spatialExpressive(),
                )
                syncRenderedStack(stack)
                isPopAnimation = false
            }

            stack != currentRendered -> {
                val animateEnter = isPopAnimation || abs(stackDepthProgress.value - targetDepth.toFloat()) > 0.001f
                isPopAnimation = false
                syncRenderedStack(stack)
                if (animateEnter) {
                    stackDepthProgress.animateTo(
                        targetValue = targetDepth.toFloat(),
                        animationSpec = SonaLiquidMotion.spatialExpressive(),
                    )
                } else {
                    stackDepthProgress.snapTo(targetDepth.toFloat())
                }
            }

            abs(stackDepthProgress.value - targetDepth.toFloat()) > 0.001f -> {
                isPopAnimation = false
                stackDepthProgress.animateTo(
                    targetValue = targetDepth.toFloat(),
                    animationSpec = SonaLiquidMotion.spatialExpressive(),
                )
            }
        }
    }

    val isBaseHiddenFromA11y by remember(stackDepthProgress) {
        derivedStateOf { stackDepthProgress.value.coerceIn(0f, 1f) > 0.5f }
    }

    Box(
        modifier = modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background)
            .blockPointerEventsWhen { predictiveBackCommitting },
    ) {
        // Depth 0: Root shell (Peer tabs + mobile SonaFloatingDock)
        Box(
            modifier = Modifier
                .fillMaxSize()
                .layout { measurable, constraints ->
                    val placeable = measurable.measure(constraints)
                    layout(placeable.width, placeable.height) {
                        if (stackDepthProgress.value.coerceIn(0f, 1f) < 0.999f) {
                            placeable.place(0, 0)
                        }
                    }
                }
                .graphicsLayer {
                    val cover = stackDepthProgress.value.coerceIn(0f, 1f)
                    val baseSign = if (isPopAnimation) {
                        SonaNavMotion.resolvePredictiveBackSign(popSwipeEdge)
                    } else {
                        forwardSign
                    }
                    if (cover >= 0.999f) {
                        alpha = 0f
                    } else if (cover > 0.001f) {
                        val scale = lerp(1f, SonaNavMotion.PREDICTIVE_BACK_UNDERLYING_SCALE, cover)
                        scaleX = scale
                        scaleY = scale
                        translationX = -size.width * SonaNavMotion.EXIT_OFFSET_FRACTION * baseSign * cover
                        alpha = 1f
                    }
                }
                .drawWithContent {
                    val cover = stackDepthProgress.value.coerceIn(0f, 1f)
                    if (cover < 0.999f) {
                        drawContent()
                        val scrimAlpha = SonaNavMotion.PARENT_SCRIM_ALPHA * cover
                        if (scrimAlpha > 0.001f) {
                            drawRect(color = Color.Black.copy(alpha = scrimAlpha))
                        }
                    }
                }
                .blockPointerEventsWhen { stackDepthProgress.value.coerceIn(0f, 1f) > 0.01f }
                .then(
                    if (isBaseHiddenFromA11y) {
                        Modifier
                            .clearAndSetSemantics {}
                            .focusProperties {
                                canFocus = false
                                onEnter = { cancelFocusChange() }
                            }
                    } else {
                        Modifier
                    },
                ),
        ) {
            baseContent()
        }

        // Registered after baseContent() and before Depth 1..N sub-pages so stack pop always
        // preempts Depth 0 back handlers while still allowing active sub-page inner handlers
        // (such as search bar or dirty-editor confirmation) to take priority.
        PredictiveBackHandler(enabled = predictiveBackEnabled && stack.isNotEmpty()) { progress ->
            if (predictiveBackCommitting) {
                progress.collect { }
                return@PredictiveBackHandler
            }
            val startStack = currentStack
            val startDepth = startStack.size
            if (startDepth <= 0) {
                progress.collect { }
                return@PredictiveBackHandler
            }
            val targetDepth = (startDepth - 1).coerceAtLeast(0)
            val generation = ++predictiveBackGeneration
            cancelAnimationJob?.cancel()
            cancelAnimationJob = null
            isPredictiveScrubbing = true
            isPopAnimation = true
            popSwipeEdge = defaultSwipeEdge
            syncRenderedStack(startStack)
            var committed = false
            try {
                progress.collect { backEvent ->
                    popSwipeEdge = backEvent.swipeEdge
                    val scrub = SonaNavMotion.predictiveBackScrubProgress(backEvent.progress)
                    stackDepthProgress.snapTo((startDepth - scrub).coerceAtLeast(targetDepth.toFloat()))
                }
                committed = true
                predictiveBackCommitting = true
                val poppedPage = startStack.last()
                scope.launch {
                    try {
                        stackDepthProgress.animateTo(
                            targetValue = targetDepth.toFloat(),
                            animationSpec = SonaNavMotion.fastSpatialSpringSpec(),
                        )
                        val updatedStack = SonaSubPageStackPolicy.popIfTop(
                            stack = currentStack,
                            expectedTop = poppedPage,
                        )
                        if (updatedStack != null) {
                            syncRenderedStack(updatedStack)
                            currentOnPredictiveBackCommitted(updatedStack, poppedPage)
                        }
                    } finally {
                        if (predictiveBackGeneration == generation) {
                            isPopAnimation = false
                            predictiveBackCommitting = false
                            isPredictiveScrubbing = false
                        }
                    }
                }
            } catch (cancelled: CancellationException) {
                if (!committed) {
                    predictiveBackCommitting = false
                    cancelAnimationJob = scope.launch {
                        try {
                            stackDepthProgress.animateTo(
                                targetValue = startDepth.toFloat(),
                                animationSpec = SonaNavMotion.predictiveBackCancelSpringSpec(),
                            )
                        } finally {
                            if (predictiveBackGeneration == generation) {
                                isPopAnimation = false
                                isPredictiveScrubbing = false
                            }
                        }
                    }
                }
                throw cancelled
            }
        }

        // Depth 1..N: Foreground sub-pages (LibraryDetail & SettingsDetail)
        renderedStack.forEachIndexed { index, page ->
            val sectionDepth = index + 1
            key(sectionDepth, page.stateKey) {
                val isLayerVisible by remember(sectionDepth, stackDepthProgress) {
                    derivedStateOf { (stackDepthProgress.value - (sectionDepth - 1)) > 0.001f }
                }
                val isLayerHiddenFromA11y by remember(sectionDepth, renderedStack.size, stackDepthProgress) {
                    derivedStateOf {
                        sectionDepth < renderedStack.size &&
                            (stackDepthProgress.value - sectionDepth) > 0.5f
                    }
                }
                if (isLayerVisible) {
                    val cornerShape = rememberDynamicRoundedCornerShape(page.stateKey) {
                        val enterP = (stackDepthProgress.value - (sectionDepth - 1)).coerceIn(0f, 1f)
                        if (enterP < 0.998f) (1f - enterP) * maxCornerRadius.toPx() else 0f
                    }
                    val isTopLayer = index == stack.lastIndex && stack.getOrNull(index) == page
                    Box(
                        modifier = Modifier
                            .fillMaxSize()
                            .layout { measurable, constraints ->
                                val placeable = measurable.measure(constraints)
                                layout(placeable.width, placeable.height) {
                                    val coverP = if (sectionDepth < renderedStack.size) {
                                        (stackDepthProgress.value - sectionDepth).coerceIn(0f, 1f)
                                    } else {
                                        0f
                                    }
                                    if (coverP < 0.999f) {
                                        placeable.place(0, 0)
                                    }
                                }
                            }
                            .graphicsLayer {
                                val enterP = (stackDepthProgress.value - (sectionDepth - 1)).coerceIn(0f, 1f)
                                val coverP = if (sectionDepth < renderedStack.size) {
                                    (stackDepthProgress.value - sectionDepth).coerceIn(0f, 1f)
                                } else {
                                    0f
                                }
                                val detailSign = if (isPopAnimation) {
                                    SonaNavMotion.resolvePredictiveBackSign(popSwipeEdge)
                                } else {
                                    forwardSign
                                }
                                if (coverP >= 0.999f) {
                                    alpha = 0f
                                } else if (coverP > 0.001f) {
                                    val s = lerp(1f, SonaNavMotion.PREDICTIVE_BACK_UNDERLYING_SCALE, coverP)
                                    scaleX = s
                                    scaleY = s
                                    translationX = -size.width * SonaNavMotion.EXIT_OFFSET_FRACTION * detailSign * coverP
                                } else if (enterP < 0.999f) {
                                    val exitP = 1f - enterP
                                    if (isPopAnimation) {
                                        val s = lerp(SonaNavMotion.PREDICTIVE_BACK_EXIT_SCALE, 1f, enterP)
                                        scaleX = s
                                        scaleY = s
                                        val shiftPx = if (isPredictiveScrubbing) {
                                            SonaNavMotion.computePredictiveBackShiftPx(
                                                widthPx = size.width,
                                                edgeGapPx = predictiveEdgeGapPx,
                                            )
                                        } else {
                                            size.width * SonaNavMotion.ENTER_OFFSET_FRACTION
                                        }
                                        translationX = shiftPx * detailSign * exitP
                                        transformOrigin = SonaNavMotion.resolvePredictiveBackTransformOrigin(popSwipeEdge)
                                        alpha = SonaNavMotion.evaluatePredictiveFadeOutAlpha(exitP)
                                    } else {
                                        translationX = size.width * SonaNavMotion.ENTER_OFFSET_FRACTION * detailSign * exitP
                                        alpha = SonaNavMotion.evaluateSubPageEnterAlpha(enterP)
                                    }
                                    shape = cornerShape
                                    clip = true
                                    shadowElevation = maxElevationPx * exitP
                                }
                            }
                            .drawWithContent {
                                val coverP = if (sectionDepth < renderedStack.size) {
                                    (stackDepthProgress.value - sectionDepth).coerceIn(0f, 1f)
                                } else {
                                    0f
                                }
                                if (coverP < 0.999f) {
                                    drawContent()
                                    val scrimAlpha = SonaNavMotion.PARENT_SCRIM_ALPHA * coverP
                                    if (scrimAlpha > 0.001f) {
                                        drawRect(color = Color.Black.copy(alpha = scrimAlpha))
                                    }
                                }
                            }
                            .blockPointerEventsWhen {
                                val coverP = if (sectionDepth < renderedStack.size) {
                                    (stackDepthProgress.value - sectionDepth).coerceIn(0f, 1f)
                                } else {
                                    0f
                                }
                                val enterP = (stackDepthProgress.value - (sectionDepth - 1)).coerceIn(0f, 1f)
                                coverP > 0.01f || (enterP < 0.99f && isPopAnimation)
                            }
                            .then(
                                if (isLayerHiddenFromA11y) {
                                    Modifier
                                        .clearAndSetSemantics {}
                                        .focusProperties {
                                            canFocus = false
                                            onEnter = { cancelFocusChange() }
                                        }
                                } else {
                                    Modifier
                                },
                            ),
                    ) {
                        stateHolder.SaveableStateProvider(subPageStateHolderKey(sectionDepth, page)) {
                            subPageContent(page, sectionDepth, isTopLayer)
                        }
                    }
                }
            }
        }
    }
}
