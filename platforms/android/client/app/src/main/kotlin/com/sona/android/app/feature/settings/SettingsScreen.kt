package com.sona.android.app.feature.settings

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Badge
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.TopAppBarScrollBehavior
import androidx.compose.material3.adaptive.ExperimentalMaterial3AdaptiveApi
import androidx.compose.material3.adaptive.currentWindowAdaptiveInfoV2
import androidx.compose.material3.adaptive.layout.AnimatedPane
import androidx.compose.material3.adaptive.layout.ListDetailPaneScaffoldRole
import androidx.compose.material3.adaptive.layout.ThreePaneScaffoldDestinationItem
import androidx.compose.material3.adaptive.layout.calculatePaneScaffoldDirective
import androidx.compose.material3.adaptive.navigation.NavigableListDetailPaneScaffold
import androidx.compose.material3.adaptive.navigation.rememberListDetailPaneScaffoldNavigator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.sona.android.app.R
import com.sona.android.app.composition.SettingsRootSummary
import com.sona.android.app.composition.SonaAppViewModels
import com.sona.android.app.navigation.NavMotionDirection
import com.sona.android.app.navigation.SonaNavMotion
import com.sona.android.app.navigation.blockPointerEventsWhen
import com.sona.android.app.navigation.rememberDynamicRoundedCornerShape
import com.sona.android.app.navigation.sonaSubPageEnterFromLeft
import com.sona.android.app.navigation.sonaSubPageEnterFromRight
import com.sona.android.app.navigation.sonaSubPageExitToLeft
import com.sona.android.app.navigation.sonaSubPageExitToRight
import com.sona.android.app.navigation.sonaTwoPaneSectionTransition
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SettingsCategoryHeader
import com.sona.android.app.ui.component.SingleLineSettingRow
import com.sona.android.app.ui.component.SonaBackButton
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.app.ui.component.SonaOptionItem
import com.sona.android.app.ui.component.SonaSettingsBadge
import com.sona.android.app.ui.component.SonaTopAppBar
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.component.rememberSonaListHorizontalPadding
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.liquid.SonaOptionSheet
import com.sona.android.app.ui.liquid.rememberSonaCollapsibleHeaderState
import com.sona.android.app.ui.liquid.sonaCollapsibleHeader
import com.sona.android.application.recording.AsrSelectionSlot
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.abs
import kotlinx.coroutines.launch
import com.composables.icons.lucide.Languages
import com.composables.icons.lucide.Lucide
import com.sona.android.app.ui.component.SonaIcons

/**
 * Pure single-source-of-truth stack transitions for single-pane mobile Settings navigation.
 */
internal object SettingsSinglePaneStackPolicy {
    fun push(
        stack: List<SettingsSection>,
        target: SettingsSection,
        resetStack: Boolean,
    ): List<SettingsSection> = when {
        resetStack -> listOf(target)
        stack.lastOrNull() == target -> stack
        else -> stack + target
    }

    fun pop(stack: List<SettingsSection>): List<SettingsSection> =
        if (stack.size <= 1) emptyList() else stack.dropLast(1)
}

@OptIn(ExperimentalMaterial3AdaptiveApi::class)
@Composable
internal fun SettingsScreen(
    viewModels: SonaAppViewModels,
    initialSection: SettingsSection?,
    requestedSection: SettingsSection? = initialSection,
    sectionRequestToken: Int = 0,
    requestCloudCredentialFocus: Boolean,
    onCloudCredentialFocusConsumed: () -> Unit,
    onReturnedToSettingsList: () -> Unit = {},
    onShowingSinglePaneDetailChanged: (Boolean) -> Unit = {},
    onShowingSinglePaneListChanged: (Boolean) -> Unit = {},
    onCloseToLibrary: (() -> Unit)? = null,
    isTabActive: Boolean = true,
    scrollToTopToken: Int = 0,
    bottomOverlayPadding: Dp = 0.dp,
) {
    val rootSummary by viewModels.settingsRootSummaryFlow.collectAsStateWithLifecycle(
        initialValue = SettingsRootSummary(),
    )
    val scaffoldDirective = calculatePaneScaffoldDirective(currentWindowAdaptiveInfoV2())
    val isTwoPane = scaffoldDirective.maxHorizontalPartitions > 1

    var selectedSectionRoute by rememberSaveable {
        mutableStateOf(initialSection?.route ?: SettingsSection.APPEARANCE.route)
    }
    var detailSectionStack by rememberSaveable {
        mutableStateOf(listOfNotNull(initialSection?.route))
    }
    var handledSectionRequestToken by rememberSaveable {
        mutableIntStateOf(sectionRequestToken)
    }
    var cloudCredentialFocusSessionActive by remember {
        mutableStateOf(requestCloudCredentialFocus)
    }
    val currentOnCloudCredentialFocusConsumed by rememberUpdatedState(onCloudCredentialFocusConsumed)
    val currentOnReturnedToSettingsList by rememberUpdatedState(onReturnedToSettingsList)
    val currentOnShowingSinglePaneDetailChanged by rememberUpdatedState(onShowingSinglePaneDetailChanged)
    val currentOnShowingSinglePaneListChanged by rememberUpdatedState(onShowingSinglePaneListChanged)

    val parsedDetailStack = remember(detailSectionStack) {
        detailSectionStack.mapNotNull(SettingsSection::fromRoute)
    }
    val selectedSection = SettingsSection.fromRoute(selectedSectionRoute)
        ?: SettingsSection.APPEARANCE
    val showingSinglePaneList = !isTwoPane && parsedDetailStack.isEmpty()
    val showingSinglePaneDetail = !isTwoPane && parsedDetailStack.isNotEmpty()

    val consumeCloudCredentialFocusSession = {
        if (cloudCredentialFocusSessionActive) {
            cloudCredentialFocusSessionActive = false
            onCloudCredentialFocusConsumed()
        }
    }

    LaunchedEffect(isTabActive) {
        if (isTabActive) {
            viewModels.generalDiagnosticsViewModel.ensureLoaded()
        }
    }

    LaunchedEffect(isTabActive, showingSinglePaneDetail) {
        if (isTabActive) {
            currentOnShowingSinglePaneDetailChanged(showingSinglePaneDetail)
        }
    }
    LaunchedEffect(isTabActive, showingSinglePaneList) {
        if (isTabActive) {
            currentOnShowingSinglePaneListChanged(showingSinglePaneList)
            if (showingSinglePaneList) {
                detailSectionStack = emptyList()
                consumeCloudCredentialFocusSession()
                currentOnReturnedToSettingsList()
            }
        }
    }
    LaunchedEffect(requestCloudCredentialFocus) {
        if (requestCloudCredentialFocus) {
            cloudCredentialFocusSessionActive = true
        }
    }
    DisposableEffect(Unit) {
        onDispose {
            currentOnCloudCredentialFocusConsumed()
            currentOnShowingSinglePaneDetailChanged(false)
            currentOnShowingSinglePaneListChanged(false)
        }
    }

    if (isTwoPane) {
        val initialDestinationHistory = remember(initialSection) {
            settingsDestinationHistory(initialSection)
        }
        val navigator = rememberListDetailPaneScaffoldNavigator<SettingsSection>(
            scaffoldDirective = scaffoldDirective,
            initialDestinationHistory = initialDestinationHistory,
        )
        val scope = rememberCoroutineScope()
        val currentDetailSection = navigator.currentDestination
            ?.takeIf { it.pane == ListDetailPaneScaffoldRole.Detail }
            ?.contentKey
        val activeSection = currentDetailSection ?: selectedSection
        val showDetailBack = initialSection != null && onCloseToLibrary != null

        LaunchedEffect(currentDetailSection) {
            if (currentDetailSection != null && currentDetailSection.route != selectedSectionRoute) {
                selectedSectionRoute = currentDetailSection.route
            }
        }
        val pushTwoPaneSection: (SettingsSection) -> Unit = { section ->
            selectedSectionRoute = section.route
            detailSectionStack = listOf(section.route)
            val currentDestination = navigator.currentDestination
            if (
                currentDestination?.pane != ListDetailPaneScaffoldRole.Detail ||
                currentDestination.contentKey != section
            ) {
                scope.launch {
                    navigator.navigateTo(ListDetailPaneScaffoldRole.Detail, section)
                }
            }
        }
        LaunchedEffect(initialSection, requestedSection, sectionRequestToken) {
            if (sectionRequestToken > 0 && sectionRequestToken != handledSectionRequestToken) {
                handledSectionRequestToken = sectionRequestToken
                (requestedSection ?: initialSection)?.let(pushTwoPaneSection)
            }
        }

        val isRtl = LocalLayoutDirection.current == LayoutDirection.Rtl
        val enterLeftOffset = if (isRtl) SonaNavMotion.EXIT_OFFSET_FRACTION else -SonaNavMotion.EXIT_OFFSET_FRACTION
        val exitRightSign = if (isRtl) -1f else 1f
        val exitOrigin = TransformOrigin(if (isRtl) 0.45f else 0.55f, 0.5f)
        NavigableListDetailPaneScaffold(
            modifier = Modifier
                .fillMaxSize()
                .background(MaterialTheme.colorScheme.background),
            navigator = navigator,
            listPane = {
                AnimatedPane(
                    enterTransition = sonaSubPageEnterFromLeft(offsetFraction = enterLeftOffset),
                    exitTransition = sonaSubPageExitToLeft(isRtl = isRtl),
                    boundsAnimationSpec = SonaNavMotion.boundsSpringSpec(),
                ) {
                    SettingsRootList(
                        selectedSection = activeSection,
                        showSelection = true,
                        appLanguage = viewModels.appLanguageProvider(),
                        onAppLanguageChanged = viewModels.onAppLanguageChanged,
                        summary = rootSummary,
                        scrollToTopToken = scrollToTopToken,
                        extraBottomPadding = bottomOverlayPadding,
                        onSectionSelected = { section ->
                            if (section != SettingsSection.ONLINE_MODELS) {
                                consumeCloudCredentialFocusSession()
                            }
                            pushTwoPaneSection(section)
                        },
                    )
                }
            },
            detailPane = {
                AnimatedPane(
                    enterTransition = sonaSubPageEnterFromRight(isRtl = isRtl),
                    exitTransition = sonaSubPageExitToRight(
                        directionSign = exitRightSign,
                        transformOrigin = exitOrigin,
                        fadeSpec = SonaNavMotion.predictivePopFadeOutSpec(),
                    ),
                    boundsAnimationSpec = SonaNavMotion.boundsSpringSpec(),
                ) {
                    SettingsDetailHost(
                        section = activeSection,
                        isTwoPane = true,
                        showBack = showDetailBack,
                        viewModels = viewModels,
                        requestCloudCredentialFocus = cloudCredentialFocusSessionActive,
                        onCloudCredentialFocusConsumed = consumeCloudCredentialFocusSession,
                        onOpenModelsSettings = pushTwoPaneSection,
                        onBack = {
                            consumeCloudCredentialFocusSession()
                            onCloseToLibrary?.invoke()
                        },
                        bottomOverlayPadding = bottomOverlayPadding,
                    )
                }
            },
        )
    } else {
        // Single-pane mobile: single-source-of-truth navigation stack with zero-recomposition transitions.
        val scope = rememberCoroutineScope()
        val stateHolder = rememberSaveableStateHolder()
        val density = LocalDensity.current
        val maxCornerRadius = SonaNavMotion.PREDICTIVE_BACK_CORNER_RADIUS_DP.dp
        val maxElevationPx = with(density) { SonaNavMotion.PREDICTIVE_BACK_ELEVATION_DP.dp.toPx() }
        val predictiveEdgeGapPx = with(density) { SonaNavMotion.PREDICTIVE_BACK_EDGE_GAP_DP.dp.toPx() }
        var renderedDetailStack by remember { mutableStateOf(parsedDetailStack) }
        val stackDepthProgress = remember { Animatable(parsedDetailStack.size.toFloat()) }
        var predictiveBackCommitting by remember { mutableStateOf(false) }
        var isPopAnimation by remember { mutableStateOf(false) }
        var popSwipeEdge by remember { mutableIntStateOf(0) }
        var isPredictiveScrubbing by remember { mutableStateOf(false) }
        var rootListScrollToTopToken by remember { mutableIntStateOf(0) }
        var handledScrollToTopToken by remember { mutableIntStateOf(scrollToTopToken) }
        val reselectHaptic = LocalHapticFeedback.current
        val currentConsumeCloudFocus by rememberUpdatedState(consumeCloudCredentialFocusSession)
        val currentParsedStack by rememberUpdatedState(parsedDetailStack)

        LaunchedEffect(scrollToTopToken) {
            if (scrollToTopToken > handledScrollToTopToken) {
                handledScrollToTopToken = scrollToTopToken
                if (currentParsedStack.isNotEmpty()) {
                    reselectHaptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    currentConsumeCloudFocus()
                    detailSectionStack = emptyList()
                } else {
                    rootListScrollToTopToken += 1
                }
            }
        }

        val pushSinglePaneSection: (SettingsSection, Boolean) -> Unit = { section, resetStack ->
            predictiveBackCommitting = false
            val updated = SettingsSinglePaneStackPolicy.push(
                stack = parsedDetailStack,
                target = section,
                resetStack = resetStack,
            )
            selectedSectionRoute = section.route
            detailSectionStack = updated.map(SettingsSection::route)
        }

        val navigateBack: () -> Unit = {
            predictiveBackCommitting = false
            consumeCloudCredentialFocusSession()
            if (parsedDetailStack.isNotEmpty()) {
                val updated = SettingsSinglePaneStackPolicy.pop(parsedDetailStack)
                detailSectionStack = updated.map(SettingsSection::route)
                updated.lastOrNull()?.let { selectedSectionRoute = it.route }
            } else {
                onCloseToLibrary?.invoke()
            }
        }

        LaunchedEffect(initialSection, requestedSection, sectionRequestToken) {
            if (sectionRequestToken > 0 && sectionRequestToken != handledSectionRequestToken) {
                handledSectionRequestToken = sectionRequestToken
                (requestedSection ?: initialSection)?.let { section ->
                    pushSinglePaneSection(section, parsedDetailStack.isEmpty())
                }
            }
        }

        LaunchedEffect(parsedDetailStack, isPredictiveScrubbing) {
            if (isPredictiveScrubbing) return@LaunchedEffect
            val targetDepth = parsedDetailStack.size
            val currentRendered = renderedDetailStack
            when {
                targetDepth > currentRendered.size -> {
                    isPopAnimation = false
                    renderedDetailStack = parsedDetailStack
                    stackDepthProgress.animateTo(
                        targetValue = targetDepth.toFloat(),
                        animationSpec = SonaLiquidMotion.spatialExpressive(),
                    )
                }

                targetDepth < currentRendered.size -> {
                    isPopAnimation = true
                    stackDepthProgress.animateTo(
                        targetValue = targetDepth.toFloat(),
                        animationSpec = SonaLiquidMotion.spatialExpressive(),
                    )
                    renderedDetailStack = parsedDetailStack
                    isPopAnimation = false
                }

                parsedDetailStack != currentRendered -> {
                    isPopAnimation = false
                    renderedDetailStack = parsedDetailStack
                    stackDepthProgress.snapTo(targetDepth.toFloat())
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

        PredictiveBackHandler(enabled = isTabActive && parsedDetailStack.isNotEmpty()) { progress ->
            if (predictiveBackCommitting) {
                progress.collect { }
                return@PredictiveBackHandler
            }
            val startDepth = currentParsedStack.size
            if (startDepth <= 0) {
                progress.collect { }
                return@PredictiveBackHandler
            }
            val targetDepth = (startDepth - 1).coerceAtLeast(0)
            isPredictiveScrubbing = true
            isPopAnimation = true
            renderedDetailStack = currentParsedStack
            try {
                progress.collect { backEvent ->
                    popSwipeEdge = backEvent.swipeEdge
                    val scrub = SonaNavMotion.predictiveBackScrubProgress(backEvent.progress)
                    stackDepthProgress.snapTo((startDepth - scrub).coerceAtLeast(targetDepth.toFloat()))
                }
                predictiveBackCommitting = true
                currentConsumeCloudFocus()
                stackDepthProgress.animateTo(
                    targetValue = targetDepth.toFloat(),
                    animationSpec = SonaNavMotion.fastSpatialSpringSpec(),
                )
                val updatedStack = SettingsSinglePaneStackPolicy.pop(currentParsedStack)
                updatedStack.lastOrNull()?.let { selectedSectionRoute = it.route }
                detailSectionStack = updatedStack.map(SettingsSection::route)
                renderedDetailStack = updatedStack
                isPopAnimation = false
                predictiveBackCommitting = false
                isPredictiveScrubbing = false
            } catch (cancelled: CancellationException) {
                predictiveBackCommitting = false
                scope.launch {
                    try {
                        stackDepthProgress.animateTo(
                            targetValue = startDepth.toFloat(),
                            animationSpec = SonaNavMotion.predictiveBackCancelSpringSpec(),
                        )
                    } finally {
                        isPopAnimation = false
                        isPredictiveScrubbing = false
                    }
                }
                throw cancelled
            }
        }

        val isListHiddenFromA11y by remember(stackDepthProgress) {
            derivedStateOf { stackDepthProgress.value.coerceIn(0f, 1f) > 0.5f }
        }

        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(MaterialTheme.colorScheme.background)
                .blockPointerEventsWhen { predictiveBackCommitting },
        ) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .graphicsLayer {
                        val cover = stackDepthProgress.value.coerceIn(0f, 1f)
                        val listSign = if (isPopAnimation) {
                            SonaNavMotion.resolvePredictiveBackSign(popSwipeEdge)
                        } else {
                            1f
                        }
                        if (cover >= 0.999f) {
                            alpha = 0f
                        } else if (cover > 0.001f) {
                            val scale = lerp(1f, SonaNavMotion.PREDICTIVE_BACK_UNDERLYING_SCALE, cover)
                            scaleX = scale
                            scaleY = scale
                            translationX = -size.width * SonaNavMotion.EXIT_OFFSET_FRACTION * listSign * cover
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
                        if (isListHiddenFromA11y) {
                            Modifier.semantics { hideFromAccessibility() }
                        } else {
                            Modifier
                        },
                    ),
            ) {
                stateHolder.SaveableStateProvider("settings_list") {
                    SettingsRootList(
                        selectedSection = selectedSection,
                        showSelection = false,
                        appLanguage = viewModels.appLanguageProvider(),
                        onAppLanguageChanged = viewModels.onAppLanguageChanged,
                        summary = rootSummary,
                        scrollToTopToken = rootListScrollToTopToken,
                        extraBottomPadding = bottomOverlayPadding,
                        onSectionSelected = { section ->
                            if (section != SettingsSection.ONLINE_MODELS) {
                                consumeCloudCredentialFocusSession()
                            }
                            pushSinglePaneSection(section, true)
                        },
                    )
                }
            }

            renderedDetailStack.forEachIndexed { index, section ->
                val sectionDepth = index + 1
                val isLayerVisible by remember(sectionDepth, stackDepthProgress) {
                    derivedStateOf { (stackDepthProgress.value - (sectionDepth - 1)) > 0.001f }
                }
                val isLayerHiddenFromA11y by remember(sectionDepth, stackDepthProgress) {
                    derivedStateOf { (stackDepthProgress.value - sectionDepth) > 0.5f }
                }
                if (isLayerVisible) {
                    val cornerShape = rememberDynamicRoundedCornerShape(section) {
                        val enterP = (stackDepthProgress.value - (sectionDepth - 1)).coerceIn(0f, 1f)
                        if (enterP < 0.998f) (1f - enterP) * maxCornerRadius.toPx() else 0f
                    }
                    Box(
                        modifier = Modifier
                            .fillMaxSize()
                            .graphicsLayer {
                                val enterP = (stackDepthProgress.value - (sectionDepth - 1)).coerceIn(0f, 1f)
                                val coverP = (stackDepthProgress.value - sectionDepth).coerceIn(0f, 1f)
                                val detailSign = if (isPopAnimation) {
                                    SonaNavMotion.resolvePredictiveBackSign(popSwipeEdge)
                                } else {
                                    1f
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
                                val coverP = (stackDepthProgress.value - sectionDepth).coerceIn(0f, 1f)
                                if (coverP < 0.999f) {
                                    drawContent()
                                    val scrimAlpha = SonaNavMotion.PARENT_SCRIM_ALPHA * coverP
                                    if (scrimAlpha > 0.001f) {
                                        drawRect(color = Color.Black.copy(alpha = scrimAlpha))
                                    }
                                }
                            }
                            .blockPointerEventsWhen {
                                val coverP = (stackDepthProgress.value - sectionDepth).coerceIn(0f, 1f)
                                val enterP = (stackDepthProgress.value - (sectionDepth - 1)).coerceIn(0f, 1f)
                                coverP > 0.01f || (enterP < 0.99f && isPopAnimation)
                            }
                            .then(
                                if (isLayerHiddenFromA11y) {
                                    Modifier.semantics { hideFromAccessibility() }
                                } else {
                                    Modifier
                                },
                            ),
                    ) {
                        stateHolder.SaveableStateProvider("settings_detail_${sectionDepth}_${section.route}") {
                            SettingsDetailHost(
                                section = section,
                                isTwoPane = false,
                                showBack = true,
                                viewModels = viewModels,
                                requestCloudCredentialFocus = cloudCredentialFocusSessionActive,
                                onCloudCredentialFocusConsumed = consumeCloudCredentialFocusSession,
                                onOpenModelsSettings = { target -> pushSinglePaneSection(target, false) },
                                onBack = navigateBack,
                                bottomOverlayPadding = bottomOverlayPadding,
                            )
                        }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SettingsDetailHost(
    section: SettingsSection,
    isTwoPane: Boolean,
    showBack: Boolean,
    viewModels: SonaAppViewModels,
    requestCloudCredentialFocus: Boolean,
    onCloudCredentialFocusConsumed: () -> Unit,
    onOpenModelsSettings: (SettingsSection) -> Unit,
    onBack: () -> Unit,
    bottomOverlayPadding: Dp,
) {
    val pageScrollBehavior = TopAppBarDefaults.pinnedScrollBehavior()
    LaunchedEffect(section, isTwoPane) {
        if (isTwoPane) {
            pageScrollBehavior.state.contentOffset = 0f
        }
    }
    SettingsDetailScaffold(
        section = section,
        showBack = showBack,
        onBack = onBack,
        scrollBehavior = pageScrollBehavior,
    ) {
        SettingsDetailPane(
            section = section,
            isTwoPane = isTwoPane,
            viewModels = viewModels,
            requestCloudCredentialFocus = requestCloudCredentialFocus,
            onCloudCredentialFocusConsumed = onCloudCredentialFocusConsumed,
            onOpenModelsSettings = onOpenModelsSettings,
            extraBottomPadding = bottomOverlayPadding,
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f),
        )
    }
}

@OptIn(ExperimentalMaterial3AdaptiveApi::class)
internal fun settingsDestinationHistory(
    initialSection: SettingsSection?,
): List<ThreePaneScaffoldDestinationItem<SettingsSection>> {
    val listDestination = ThreePaneScaffoldDestinationItem<SettingsSection>(
        pane = ListDetailPaneScaffoldRole.List,
        contentKey = null,
    )
    return if (initialSection == null) {
        listOf(listDestination)
    } else {
        listOf(
            listDestination,
            ThreePaneScaffoldDestinationItem(
                pane = ListDetailPaneScaffoldRole.Detail,
                contentKey = initialSection,
            ),
        )
    }
}

/**
 * Lightweight Settings root list using compact header chrome, InsetGrouped cards, tactile press
 * feedback, and [SonaOptionSheet] for language selection. Designed for instant idle prewarm.
 */
@Composable
internal fun SettingsRootList(
    selectedSection: SettingsSection,
    showSelection: Boolean,
    appLanguage: AppLanguage,
    onAppLanguageChanged: (AppLanguage) -> Unit,
    summary: SettingsRootSummary,
    onSectionSelected: (SettingsSection) -> Unit,
    scrollToTopToken: Int = 0,
    extraBottomPadding: Dp = 0.dp,
) {
    var languageSheetVisible by rememberSaveable { mutableStateOf(false) }

    if (languageSheetVisible) {
        SonaOptionSheet(
            title = stringResource(R.string.language_label),
            options = AppLanguage.entries.map { language ->
                SonaOptionItem(
                    value = language,
                    label = stringResource(language.labelRes),
                )
            },
            selectedValue = appLanguage,
            onSelect = onAppLanguageChanged,
            onDismiss = { languageSheetVisible = false },
        )
    }

    val headerCollapseState = rememberSonaCollapsibleHeaderState()
    val listState = rememberLazyListState()
    val haptic = LocalHapticFeedback.current
    val horizontalInset = rememberSonaListHorizontalPadding()
    var handledScrollToTopToken by remember { mutableIntStateOf(scrollToTopToken) }

    LaunchedEffect(scrollToTopToken) {
        if (scrollToTopToken > handledScrollToTopToken) {
            handledScrollToTopToken = scrollToTopToken
            val needsScroll = listState.firstVisibleItemIndex > 0 ||
                listState.firstVisibleItemScrollOffset > 0
            val headerCollapsed = headerCollapseState.collapseOffsetPx > 0.5f
            if (needsScroll || headerCollapsed) {
                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                headerCollapseState.expandImmediately()
                listState.animateScrollToItem(0)
            }
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background)
            .statusBarsPadding()
            .nestedScroll(headerCollapseState.nestedScrollConnection),
    ) {
        // Compact collapsible header reclaiming vertical space for grouped settings cards
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .sonaCollapsibleHeader(headerCollapseState)
                .height(52.dp)
                .padding(horizontal = horizontalInset),
            contentAlignment = Alignment.CenterStart,
        ) {
            Text(
                text = stringResource(R.string.destination_settings),
                style = MaterialTheme.typography.headlineSmall,
                fontWeight = FontWeight.Bold,
                color = MaterialTheme.colorScheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }

        val navBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
        LazyColumn(
            state = listState,
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(
                start = horizontalInset,
                end = horizontalInset,
                top = 8.dp,
                bottom = maxOf(navBarBottom + 16.dp, extraBottomPadding + 12.dp),
            ),
            verticalArrangement = Arrangement.spacedBy(SonaCardDefaults.SectionGap),
        ) {
            items(
                items = SettingsCategory.entries,
                key = { it.name },
            ) { category ->
                val sections = SettingsSection.entries.filter { it.category == category }
                Column(modifier = Modifier.fillMaxWidth()) {
                    SettingsCategoryHeader(title = stringResource(category.labelRes))
                    InsetGroupedCard(
                        shape = SonaCardDefaults.CardShape,
                    ) {
                        sections.forEachIndexed { index, section ->
                            val selected = showSelection && section == selectedSection
                            val trailingValue = when (section) {
                                SettingsSection.STORAGE -> summary.storageBytes?.let(::formatByteSize)
                                SettingsSection.ABOUT -> summary.versionName.takeIf { it.isNotBlank() }
                                    ?.let { "v$it" }

                                else -> null
                            }
                            SettingsListEntryRow(
                                headline = stringResource(section.labelRes),
                                icon = section.icon,
                                selected = selected,
                                showChevron = !showSelection,
                                trailingValue = trailingValue,
                                showErrorDot = summary.hasUpdateBadge && section == SettingsSection.ABOUT,
                                onClick = { onSectionSelected(section) },
                            )
                            val hasNextRow = index < sections.lastIndex ||
                                category == SettingsCategory.APPEARANCE_AND_LANGUAGE
                            if (hasNextRow) {
                                TwoLineItemDivider(startIndent = SonaCardDefaults.DividerIndentWithIcon)
                            }
                        }
                        if (category == SettingsCategory.APPEARANCE_AND_LANGUAGE) {
                            SettingsListEntryRow(
                                headline = stringResource(R.string.language_label),
                                icon = Lucide.Languages,
                                selected = false,
                                showChevron = true,
                                trailingValue = stringResource(appLanguage.labelRes),
                                showErrorDot = false,
                                onClick = { languageSheetVisible = true },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SettingsListEntryRow(
    headline: String,
    icon: ImageVector,
    selected: Boolean,
    showChevron: Boolean,
    trailingValue: String? = null,
    showErrorDot: Boolean = false,
    onClick: () -> Unit,
) {
    SingleLineSettingRow(
        headline = headline,
        trailingValue = trailingValue,
        leadingContent = {
            SonaSettingsBadge(
                icon = icon,
                selected = selected,
            )
        },
        trailingContent = if (showErrorDot) {
            {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Badge(
                        containerColor = MaterialTheme.colorScheme.error,
                        modifier = Modifier.size(8.dp),
                    )
                    if (showChevron) {
                        Icon(
                            imageVector = SonaIcons.ChevronRight,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.55f),
                            modifier = Modifier.size(20.dp),
                        )
                    }
                }
            }
        } else {
            null
        },
        showDefaultTrailingChevron = showChevron,
        onClick = onClick,
    )
}

@Composable
private fun SettingsDetailPane(
    section: SettingsSection,
    isTwoPane: Boolean,
    viewModels: SonaAppViewModels,
    requestCloudCredentialFocus: Boolean,
    onCloudCredentialFocusConsumed: () -> Unit,
    onOpenModelsSettings: (SettingsSection) -> Unit,
    extraBottomPadding: Dp,
    modifier: Modifier = Modifier,
) {
    val renderSectionContent: @Composable (SettingsSection, Modifier) -> Unit =
        { activeSection, contentModifier ->
            when (activeSection) {
                SettingsSection.APPEARANCE -> {
                    val appearanceState by viewModels.appearanceSettingsViewModel.state.collectAsStateWithLifecycle()
                    val appearanceVm = viewModels.appearanceSettingsViewModel
                    AppearanceSettingsPane(
                        state = appearanceState,
                        onThemeModeChanged = appearanceVm::setThemeMode,
                        onPureBlackDarkChanged = appearanceVm::setPureBlackDarkEnabled,
                        onSelectSystemDynamicColor = appearanceVm::selectSystemDynamicColor,
                        onSelectPalettePreset = appearanceVm::selectPalettePreset,
                        onCustomSeedColorChanged = appearanceVm::setCustomSeedColor,
                        onPaletteStyleChanged = appearanceVm::setPaletteStyle,
                        onContrastLevelChanged = appearanceVm::setContrastLevel,
                        onReadingPreferencesChanged = appearanceVm::updateReadingPreferences,
                        extraBottomPadding = extraBottomPadding,
                        modifier = contentModifier,
                    )
                }

                SettingsSection.LOCAL_MODELS -> {
                    val bootstrapState by viewModels.bootstrapViewModel.bootstrapState.collectAsStateWithLifecycle()
                    val recognitionState by viewModels.recognitionSettingsViewModel.uiState.collectAsStateWithLifecycle()
                    val recognitionVm = viewModels.recognitionSettingsViewModel
                    LocalModelsSettingsPane(
                        bootstrapState = bootstrapState,
                        state = recognitionState,
                        onSelectModel = recognitionVm::selectModel,
                        onDownloadModel = { modelId -> recognitionVm.downloadLocalModel(modelId) },
                        onCancelDownload = recognitionVm::cancelModelDownload,
                        onPauseDownload = recognitionVm::pauseDownload,
                        onPauseAllDownloads = recognitionVm::pauseAllDownloads,
                        onResumeDownload = recognitionVm::resumeDownload,
                        onCancelQueuedDownload = recognitionVm::cancelQueuedDownload,
                        onDiscardPausedDownload = recognitionVm::discardPausedDownload,
                        onRetryDownload = recognitionVm::retryDownload,
                        onClearDownloadError = recognitionVm::clearDownloadError,
                        onConfirmMeteredDownload = recognitionVm::confirmMeteredDownload,
                        onDismissMeteredDownloadDialogs = recognitionVm::dismissMeteredDownloadDialogs,
                        onValidateModel = recognitionVm::validateLocalModel,
                        onDeleteModel = recognitionVm::deleteLocalModel,
                        onRefreshCatalog = recognitionVm::refreshCatalog,
                        onToggleSpeakerScenarioEnabled = recognitionVm::toggleSpeakerScenarioEnabled,
                        onSelectSpeakerModel = recognitionVm::selectSpeakerModel,
                        onValidateSpeakerModel = recognitionVm::validateSpeakerModel,
                        onDeleteSpeakerModel = recognitionVm::deleteSpeakerModel,
                        onSelectSpeakerSensitivity = recognitionVm::selectSpeakerSensitivity,
                        onSelectCompanionModel = recognitionVm::selectCompanionModel,
                        onValidateCompanionModel = recognitionVm::validateCompanionModel,
                        onDeleteCompanionModel = recognitionVm::deleteCompanionModel,
                        onOpenSpeakerProfiles = {
                            viewModels.vocabularySettingsViewModel.selectSubTab(VocabularySubTab.SPEAKERS)
                            onOpenModelsSettings(SettingsSection.VOCABULARY)
                        },
                        extraBottomPadding = extraBottomPadding,
                        modifier = contentModifier,
                    )
                }

                SettingsSection.ONLINE_MODELS -> {
                    LaunchedEffect(Unit) {
                        viewModels.onlineModelsViewModel.ensureCatalogLoaded()
                    }
                    val onlineState by viewModels.onlineModelsViewModel.uiState.collectAsStateWithLifecycle()
                    val recognitionState by viewModels.recognitionSettingsViewModel.uiState.collectAsStateWithLifecycle()
                    val onlineVm = viewModels.onlineModelsViewModel
                    OnlineModelsSettingsPane(
                        state = onlineState,
                        recognitionState = recognitionState,
                        requestCloudCredentialFocus = requestCloudCredentialFocus,
                        onCloudCredentialFocusConsumed = onCloudCredentialFocusConsumed,
                        onOpenProvider = onlineVm::openProvider,
                        onApiKeyInputChanged = onlineVm::onApiKeyInputChanged,
                        onSaveApiKey = onlineVm::saveApiKey,
                        onClearApiKey = onlineVm::clearApiKey,
                        onUpdateProviderField = onlineVm::updateProviderField,
                        onSetModelAdded = onlineVm::setModelAdded,
                        onTestModelConnection = onlineVm::testModelConnection,
                        onSelectModel = viewModels.recognitionSettingsViewModel::selectModel,
                        onSelectBatchEmbeddingModel = { modelId ->
                            viewModels.recognitionSettingsViewModel.selectSpeakerModel(
                                com.sona.android.application.speaker.SpeakerScenario.BATCH,
                                com.sona.android.application.speaker.SpeakerModelKind.EMBEDDING,
                                modelId,
                            )
                        },
                        onDownloadSpeakerModel = { modelId ->
                            viewModels.recognitionSettingsViewModel.downloadLocalModel(modelId)
                        },
                        onPauseDownload = viewModels.recognitionSettingsViewModel::pauseDownload,
                        onValidateSpeakerModel = viewModels.recognitionSettingsViewModel::validateSpeakerModel,
                        onDeleteSpeakerModel = viewModels.recognitionSettingsViewModel::deleteSpeakerModel,
                        onConfirmMeteredDownload = viewModels.recognitionSettingsViewModel::confirmMeteredDownload,
                        onDismissMeteredDownloadDialogs = viewModels.recognitionSettingsViewModel::dismissMeteredDownloadDialogs,
                        onOpenSpeakerProfiles = {
                            viewModels.vocabularySettingsViewModel.selectSubTab(VocabularySubTab.SPEAKERS)
                            onOpenModelsSettings(SettingsSection.VOCABULARY)
                        },
                        extraBottomPadding = extraBottomPadding,
                        modifier = contentModifier,
                    )
                }

                SettingsSection.LLM -> {
                    val llmState by viewModels.llmSettingsViewModel.state.collectAsStateWithLifecycle()
                    LlmSettingsPane(
                        state = llmState,
                        actions = viewModels.llmActions,
                        extraBottomPadding = extraBottomPadding,
                        modifier = contentModifier,
                    )
                }

                SettingsSection.VOCABULARY -> {
                    LaunchedEffect(Unit) {
                        viewModels.vocabularySettingsViewModel.ensureLoaded()
                    }
                    val vocabularyState by viewModels.vocabularySettingsViewModel.state.collectAsStateWithLifecycle()
                    VocabularySettingsPane(
                        state = vocabularyState,
                        actions = viewModels.vocabularyActions,
                        extraBottomPadding = extraBottomPadding,
                        modifier = contentModifier,
                    )
                }

                SettingsSection.SYNC -> {
                    val syncState by viewModels.syncSettingsViewModel.state.collectAsStateWithLifecycle()
                    val syncVm = viewModels.syncSettingsViewModel
                    SyncSettingsPane(
                        state = syncState,
                        onRefresh = syncVm::refresh,
                        onTestProvider = syncVm::testProvider,
                        onCreate = syncVm::create,
                        onJoin = syncVm::join,
                        onUnlock = syncVm::unlock,
                        onUnlockWithRecovery = syncVm::unlockWithRecovery,
                        onRunNow = syncVm::runNow,
                        onSetPaused = syncVm::setPaused,
                        onLock = syncVm::lock,
                        onDisconnect = syncVm::disconnect,
                        onGenerateRecoveryKey = syncVm::generateRecoveryKey,
                        onExportRecoveryKey = syncVm::exportRecoveryKey,
                        onConsumeRecoveryKey = syncVm::consumeRecoveryKey,
                        onResolveConflict = syncVm::resolveConflict,
                        onLoadConflict = syncVm::loadConflict,
                        onChangePreset = syncVm::changePreset,
                        onChangePassword = syncVm::changePassword,
                        onDiscoverVaults = syncVm::discoverVaults,
                        onCreateWithVaultId = syncVm::create,
                        onApplyPairingToken = syncVm::applyPairingToken,
                        onClearPairingNotice = syncVm::clearPairingNotice,
                        onClearTestStatus = syncVm::clearTestStatus,
                        onClearPasswordChangedSuccess = syncVm::clearPasswordChangedSuccess,
                        onCreateWithScope = syncVm::create,
                        onJoinWithScope = syncVm::join,
                        onUpdateScope = syncVm::updateScope,
                        onCreatePairingBundle = syncVm::generatePairingBundle,
                        onConsumePairingBundle = syncVm::consumePairingBundle,
                        onJoinWithPairingToken = syncVm::joinWithPairingToken,
                        onUpgradeRemoteVault = syncVm::upgradeRemoteVault,
                        onClearUpgradePrompt = syncVm::clearUpgradePrompt,
                        extendedActions = viewModels.syncExtendedActions,
                        extraBottomPadding = extraBottomPadding,
                        modifier = contentModifier,
                    )
                }

                SettingsSection.STORAGE -> {
                    val diagnosticsState by viewModels.generalDiagnosticsViewModel.state.collectAsStateWithLifecycle()
                    val diagVm = viewModels.generalDiagnosticsViewModel
                    StorageSettingsPane(
                        state = diagnosticsState,
                        onShown = diagVm::refresh,
                        onRetentionChanged = diagVm::setHistoryAudioRetentionDays,
                        onPreviewAudio = diagVm::previewAudioCleanup,
                        onConfirmAudio = diagVm::confirmAudioCleanup,
                        onDismissAudio = diagVm::dismissAudioPreview,
                        onClearTempCaches = diagVm::clearTemporaryCaches,
                        onDismissNotice = diagVm::dismissNotice,
                        extraBottomPadding = extraBottomPadding,
                        modifier = contentModifier,
                    )
                }

                SettingsSection.NETWORK -> {
                    val diagnosticsState by viewModels.generalDiagnosticsViewModel.state.collectAsStateWithLifecycle()
                    val diagVm = viewModels.generalDiagnosticsViewModel
                    NetworkSettingsPane(
                        state = diagnosticsState,
                        onAutoCheckUpdatesChanged = diagVm::setAutoCheckUpdates,
                        onAutoDownloadUpdatesChanged = diagVm::setAutoDownloadUpdates,
                        onGitHubMirrorChanged = diagVm::setGitHubMirror,
                        onGitHubCustomMirrorUrlChanged = diagVm::setGitHubCustomMirrorUrl,
                        onHuggingFaceMirrorChanged = diagVm::setHuggingFaceMirror,
                        onHuggingFaceCustomMirrorUrlChanged = diagVm::setHuggingFaceCustomMirrorUrl,
                        onMeteredDownloadPolicyChanged = diagVm::setMeteredDownloadPolicy,
                        onRefreshNetworkStatus = diagVm::refreshNetworkStatus,
                        onClearIgnoredUpdate = viewModels.aboutSettingsViewModel::clearIgnoredUpdate,
                        extraBottomPadding = extraBottomPadding,
                        modifier = contentModifier,
                    )
                }

                SettingsSection.DIAGNOSTICS_LOGS -> {
                    val diagnosticsState by viewModels.generalDiagnosticsViewModel.state.collectAsStateWithLifecycle()
                    val diagVm = viewModels.generalDiagnosticsViewModel
                    DiagnosticsLogsSettingsPane(
                        state = diagnosticsState,
                        onShown = diagVm::refresh,
                        onLogLevelChanged = diagVm::setLogLevel,
                        onRefreshDiagnostics = diagVm::refresh,
                        onLoadRecentLogs = diagVm::loadRecentLogsPreview,
                        onExportLogs = diagVm::exportLogs,
                        onClearLogs = diagVm::clearLogs,
                        onOpenModelsSettings = onOpenModelsSettings,
                        onBuildDiagnosticReport = diagVm::buildDiagnosticReportText,
                        onDismissNotice = diagVm::dismissNotice,
                        extraBottomPadding = extraBottomPadding,
                        modifier = contentModifier,
                    )
                }

                SettingsSection.ABOUT -> {
                    val aboutState by viewModels.aboutSettingsViewModel.state.collectAsStateWithLifecycle()
                    val aboutVm = viewModels.aboutSettingsViewModel
                    AboutSettingsPane(
                        state = aboutState,
                        onDisposed = aboutVm::resetStatus,
                        onCheckForUpdates = aboutVm::checkForUpdates,
                        onDownloadUpdate = { aboutVm.startDownload() },
                        onCancelDownload = aboutVm::cancelDownload,
                        onInstallUpdate = { aboutVm.installDownloadedApk() },
                        onIgnoreUpdate = aboutVm::ignoreAvailableUpdate,
                        onClearIgnoredUpdate = aboutVm::clearIgnoredUpdate,
                        onOpenReleaseNotes = aboutVm::openReleaseNotesForCurrentUpdate,
                        onRetryWithMirror = aboutVm::retryDownloadWithMirror,
                        extraBottomPadding = extraBottomPadding,
                        modifier = contentModifier,
                    )
                }
            }
        }

    if (isTwoPane) {
        val isRtl = LocalLayoutDirection.current == LayoutDirection.Rtl
        AnimatedContent(
            targetState = section,
            transitionSpec = {
                resolveSettingsDetailSectionTransition(
                    isTwoPane = true,
                    allowSinglePaneSectionTransition = false,
                    isRtl = isRtl,
                )
            },
            label = "settingsDetailSection",
            modifier = modifier.fillMaxSize(),
        ) { activeSection ->
            renderSectionContent(activeSection, Modifier.fillMaxSize())
        }
    } else {
        renderSectionContent(section, modifier.fillMaxSize())
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SettingsDetailScaffold(
    section: SettingsSection,
    showBack: Boolean,
    onBack: () -> Unit,
    scrollBehavior: TopAppBarScrollBehavior,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(
        modifier = modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background)
            .nestedScroll(scrollBehavior.nestedScrollConnection),
    ) {
        SonaTopAppBar(
            title = stringResource(section.labelRes),
            navigationIcon = {
                if (showBack) {
                    SonaBackButton(onClick = onBack)
                }
            },
            scrollBehavior = scrollBehavior,
        )
        content()
    }
}

internal fun resolveSettingsDetailSectionTransition(
    isTwoPane: Boolean,
    allowSinglePaneSectionTransition: Boolean,
    direction: NavMotionDirection = NavMotionDirection.FORWARD,
    isRtl: Boolean = false,
): ContentTransform {
    val enterLeftOffset = if (isRtl) SonaNavMotion.EXIT_OFFSET_FRACTION else -SonaNavMotion.EXIT_OFFSET_FRACTION
    val exitRightSign = if (isRtl) -1f else 1f
    val exitOrigin = TransformOrigin(if (isRtl) 0.45f else 0.55f, 0.5f)
    return when {
        isTwoPane -> sonaTwoPaneSectionTransition()
        allowSinglePaneSectionTransition && direction == NavMotionDirection.BACKWARD ->
            (sonaSubPageEnterFromLeft(offsetFraction = enterLeftOffset) togetherWith sonaSubPageExitToRight(
                directionSign = exitRightSign,
                transformOrigin = exitOrigin,
                fadeSpec = SonaNavMotion.predictivePopFadeOutSpec(),
            )).apply {
                targetContentZIndex = -1f
            }

        allowSinglePaneSectionTransition ->
            (sonaSubPageEnterFromRight(isRtl = isRtl) togetherWith sonaSubPageExitToLeft(isRtl = isRtl)).apply {
                targetContentZIndex = 1f
            }

        else -> EnterTransition.None togetherWith ExitTransition.None
    }
}
