package com.sona.android.app.feature.recording

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.PredictiveBackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitVerticalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.verticalDrag
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.displayCutoutPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import androidx.core.net.toUri
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.sona.android.app.R
import com.sona.android.app.feature.bootstrap.SonaBootstrapUiState
import com.sona.android.app.feature.settings.OnlineModelsUiState
import com.sona.android.app.feature.settings.RecognitionSettingsUiState
import com.sona.android.app.feature.settings.onlineProviderDisplayName
import com.sona.android.app.navigation.SonaNavMotion
import com.sona.android.app.navigation.blockPointerEventsWhen
import com.sona.android.app.navigation.rememberDynamicRoundedCornerShape
import com.sona.android.app.notification.SonaNotificationChannels
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.app.ui.theme.LocalSonaRecordingColor
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.AudioEnergyBands
import com.sona.android.application.recording.AudioInputStatus
import com.sona.android.application.recording.LiveRecordingState
import com.sona.android.application.recording.StreamingStatus
import com.sona.android.application.recording.TranscriptSegment
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun RecordScreen(
    bootstrapState: SonaBootstrapUiState,
    recordingState: LiveRecordingState,
    elapsedMillisFlow: Flow<Long> = emptyFlow(),
    audioBandsFlow: Flow<AudioEnergyBands> = emptyFlow(),
    onlineModelsState: OnlineModelsUiState = OnlineModelsUiState(),
    recognitionSettings: RecognitionSettingsUiState,
    isExpanded: Boolean = true,
    openProgressProvider: () -> Float = { 1f },
    persistedSegments: List<TranscriptSegment> = emptyList(),
    completedToast: LiveRecordingState.Completed? = null,
    autoStartRequestToken: Int = 0,
    hasRequestedMicPermission: Boolean = false,
    hasRequestedNotificationPermission: Boolean = false,
    onMicPermissionRequested: () -> Unit = {},
    onNotificationPermissionRequested: () -> Unit = {},
    onRetryBootstrap: () -> Unit,
    onStartRecording: () -> Unit,
    onPauseRecording: () -> Unit = {},
    onResumeRecording: () -> Unit = {},
    onStopRecording: () -> Unit,
    onSelectLiveModel: (AsrModelSelection?) -> Unit = {},
    onConfigureCredential: () -> Unit,
    onConfigureOnlineProvider: (String) -> Unit = { onConfigureCredential() },
    onConfigureRecognition: () -> Unit,
    onViewCompleted: (String) -> Unit = {},
    onMinimize: () -> Unit = {},
) {
    var pendingAutoStart by remember { mutableStateOf(false) }
    val minimizeRecordScreen = {
        pendingAutoStart = false
        onMinimize()
    }

    val sheetCoroutineScope = rememberCoroutineScope()
    val density = LocalDensity.current
    val sheetDragOffsetY = remember { Animatable(0f) }
    val predictiveProgress = remember { Animatable(0f) }
    var predictiveSwipeEdge by remember { mutableIntStateOf(0) }

    LaunchedEffect(isExpanded) {
        if (isExpanded) {
            sheetDragOffsetY.snapTo(0f)
            predictiveProgress.snapTo(0f)
        }
    }

    PredictiveBackHandler(enabled = isExpanded) { progress ->
        try {
            progress.collect { backEvent ->
                predictiveSwipeEdge = backEvent.swipeEdge
                predictiveProgress.snapTo(backEvent.progress)
            }
            minimizeRecordScreen()
        } catch (_: CancellationException) {
            sheetCoroutineScope.launch {
                predictiveProgress.animateTo(
                    targetValue = 0f,
                    animationSpec = SonaNavMotion.predictiveBackCancelSpringSpec(),
                )
            }
        }
    }

    val context = LocalContext.current
    val activity = remember(context) { context.findActivity() }
    val lifecycleOwner = LocalLifecycleOwner.current

    var localHasRequestedPermission by rememberSaveable { mutableStateOf(false) }
    var localHasRequestedNotificationPermission by rememberSaveable { mutableStateOf(false) }
    val effectiveHasRequestedPermission = hasRequestedMicPermission || localHasRequestedPermission
    val effectiveHasRequestedNotificationPermission =
        hasRequestedNotificationPermission || localHasRequestedNotificationPermission
    val markMicPermissionRequested = {
        localHasRequestedPermission = true
        onMicPermissionRequested()
    }
    val markNotificationPermissionRequested = {
        localHasRequestedNotificationPermission = true
        onNotificationPermissionRequested()
    }
    var permissionRevision by remember { mutableIntStateOf(0) }
    var permissionIssue by remember { mutableStateOf<MicrophonePermissionDecision?>(null) }
    var engineSheetVisible by remember { mutableStateOf(false) }
    var setupSheetVisible by remember { mutableStateOf(false) }

    val permissionGranted = remember(permissionRevision, context) {
        context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) ==
                PackageManager.PERMISSION_GRANTED
    }
    val shouldShowRationale = remember(permissionRevision, activity) {
        activity?.shouldShowRequestPermissionRationale(Manifest.permission.RECORD_AUDIO) == true
    }
    val shouldShowNotificationRationale = remember(permissionRevision, activity) {
        activity?.shouldShowRequestPermissionRationale(SonaNotificationChannels.PERMISSION_POST_NOTIFICATIONS) == true
    }
    val notificationPermissionGranted = remember(permissionRevision, context) {
        Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
                context.checkSelfPermission(SonaNotificationChannels.PERMISSION_POST_NOTIFICATIONS) ==
                PackageManager.PERMISSION_GRANTED
    }

    val notificationPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) {
        markNotificationPermissionRequested()
        permissionRevision += 1
        onStartRecording()
    }
    val startAfterOptionalNotificationPermission = {
        when (
            NotificationPermissionPolicy.decide(
                requiresRuntimePermission = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU,
                isGranted = notificationPermissionGranted,
                hasRequestedBefore = effectiveHasRequestedNotificationPermission,
            )
        ) {
            NotificationPermissionDecision.START_RECORDING -> onStartRecording()
            NotificationPermissionDecision.REQUEST_PERMISSION -> {
                markNotificationPermissionRequested()
                notificationPermissionLauncher.launch(SonaNotificationChannels.PERMISSION_POST_NOTIFICATIONS)
            }
        }
    }
    val permissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        markMicPermissionRequested()
        permissionRevision += 1
        if (granted) {
            permissionIssue = null
            setupSheetVisible = false
            startAfterOptionalNotificationPermission()
        } else {
            permissionIssue = MicrophonePermissionPolicy.decide(
                isGranted = false,
                hasRequestedBefore = true,
                shouldShowRationale =
                    activity?.shouldShowRequestPermissionRationale(
                        Manifest.permission.RECORD_AUDIO,
                    ) == true,
            )
            setupSheetVisible = true
        }
    }

    val latestEffectiveHasRequestedPermission by rememberUpdatedState(effectiveHasRequestedPermission)
    val latestActivity by rememberUpdatedState(activity)

    DisposableEffect(lifecycleOwner, context) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                permissionRevision += 1
                val isGranted = context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) ==
                        PackageManager.PERMISSION_GRANTED
                if (isGranted) {
                    permissionIssue = null
                } else if (latestEffectiveHasRequestedPermission) {
                    permissionIssue = MicrophonePermissionPolicy.decide(
                        isGranted = false,
                        hasRequestedBefore = true,
                        shouldShowRationale =
                            latestActivity?.shouldShowRequestPermissionRationale(
                                Manifest.permission.RECORD_AUDIO,
                            ) == true,
                    )
                }
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    val displayedSegments = when (recordingState) {
        is LiveRecordingState.Preparing -> emptyList()
        is LiveRecordingState.Recording -> recordingState.segments
        else -> persistedSegments
    }

    val liveSelection = recognitionSettings.liveSelection
    val onlineCredentialConfigured = liveSelection is AsrModelSelection.Online &&
            liveSelection.providerId in onlineModelsState.configuredProviderIds
    val bootstrapReady = bootstrapState is SonaBootstrapUiState.Ready && when (liveSelection) {
        is AsrModelSelection.Online -> bootstrapState.snapshot.onlineStreamingAvailable
        is AsrModelSelection.Local -> bootstrapState.snapshot.localStreamingSessionAvailable
        null -> false
    }
    val configurationMissing = when (liveSelection) {
        is AsrModelSelection.Online -> !onlineCredentialConfigured
        is AsrModelSelection.Local -> recognitionSettings.installedModels.none {
            it.id == liveSelection.modelId
        }

        null -> true
    }
    val isActive = recordingState is LiveRecordingState.Preparing ||
            recordingState is LiveRecordingState.Recording ||
            recordingState is LiveRecordingState.Stopping
    val keepScreenOn = recordingState is LiveRecordingState.Preparing ||
            (recordingState is LiveRecordingState.Recording && !recordingState.isPaused)
    KeepScreenOnEffect(enabled = keepScreenOn && isExpanded)

    val requestRecording = {
        if (configurationMissing || recordingState is LiveRecordingState.NeedsConfiguration) {
            setupSheetVisible = true
        } else if (bootstrapState is SonaBootstrapUiState.Loading) {
            pendingAutoStart = true
        } else if (!bootstrapReady) {
            setupSheetVisible = true
        } else {
            when (
                MicrophonePermissionPolicy.decide(
                    isGranted = permissionGranted,
                    hasRequestedBefore = effectiveHasRequestedPermission,
                    shouldShowRationale = shouldShowRationale,
                )
            ) {
                MicrophonePermissionDecision.START_RECORDING ->
                    startAfterOptionalNotificationPermission()

                MicrophonePermissionDecision.REQUEST_PERMISSION -> {
                    markMicPermissionRequested()
                    permissionLauncher.launch(Manifest.permission.RECORD_AUDIO)
                }

                MicrophonePermissionDecision.SHOW_RATIONALE -> {
                    permissionIssue = MicrophonePermissionDecision.SHOW_RATIONALE
                    setupSheetVisible = true
                }

                MicrophonePermissionDecision.OPEN_APP_SETTINGS -> {
                    permissionIssue = MicrophonePermissionDecision.OPEN_APP_SETTINGS
                    setupSheetVisible = true
                }
            }
        }
    }

    LaunchedEffect(autoStartRequestToken) {
        if (autoStartRequestToken > 0 && !isActive) {
            requestRecording()
        }
    }

    LaunchedEffect(bootstrapState) {
        if (pendingAutoStart && bootstrapState !is SonaBootstrapUiState.Loading) {
            pendingAutoStart = false
            if (!isActive) {
                requestRecording()
            }
        }
    }

    if (engineSheetVisible) {
        LiveEngineSelectorSheet(
            recognitionSettings = recognitionSettings,
            onlineModelsState = onlineModelsState,
            onSelectModel = { selection ->
                onSelectLiveModel(selection)
                engineSheetVisible = false
            },
            onOpenRecognitionSettings = {
                engineSheetVisible = false
                onConfigureRecognition()
            },
            onOpenOnlineProvider = { providerId ->
                engineSheetVisible = false
                onConfigureOnlineProvider(providerId)
            },
            onDismiss = { engineSheetVisible = false },
        )
    }

    if (setupSheetVisible) {
        RecordingSetupSheet(
            bootstrapState = bootstrapState,
            configurationMissing = configurationMissing,
            liveSelection = liveSelection,
            permissionIssue = permissionIssue,
            onRetryBootstrap = onRetryBootstrap,
            onRetryPermission = {
                setupSheetVisible = false
                markMicPermissionRequested()
                permissionLauncher.launch(Manifest.permission.RECORD_AUDIO)
            },
            onOpenAppSettings = {
                setupSheetVisible = false
                context.openAppSettings()
            },
            onConfigureCredential = {
                setupSheetVisible = false
                onConfigureCredential()
            },
            onConfigureRecognition = {
                setupSheetVisible = false
                onConfigureRecognition()
            },
            onSelectEngine = {
                setupSheetVisible = false
                engineSheetVisible = true
            },
            onDismiss = { setupSheetVisible = false },
        )
    }

    val maxPredictiveCornerPx = with(density) { 28.dp.toPx() }
    val predictiveShiftPx = with(density) { 36.dp.toPx() }
    val predictiveDropPx = with(density) { 48.dp.toPx() }
    val sheetElevationPx = with(density) { 8.dp.toPx() }
    val dragDismissThresholdPx = with(density) { 120.dp.toPx() }
    val dragDismissVelocityThresholdPx = with(density) { 400.dp.toPx() }
    val dragCancelVelocityThresholdPx = with(density) { 250.dp.toPx() }
    val sheetCornerShape = rememberDynamicRoundedCornerShape {
        val openP = openProgressProvider().coerceIn(0f, 1f)
        val p = predictiveProgress.value
        val dragRatio = (sheetDragOffsetY.value / 120.dp.toPx()).coerceIn(0f, 1f)
        val activeRatio = maxOf(p, dragRatio, 1f - openP)
        28.dp.toPx() * activeRatio
    }
    var containerCoords by remember { mutableStateOf<LayoutCoordinates?>(null) }
    var topBarCoords by remember { mutableStateOf<LayoutCoordinates?>(null) }
    val currentMinimizeRecordScreen by rememberUpdatedState(minimizeRecordScreen)
    val currentOpenProgressProvider by rememberUpdatedState(openProgressProvider)
    val currentIsExpanded by rememberUpdatedState(isExpanded)

    Box(
        modifier = Modifier
            .fillMaxSize()
            .onGloballyPositioned { containerCoords = it }
            .pointerInput(density) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    if (!currentIsExpanded) {
                        return@awaitEachGesture
                    }
                    val container = containerCoords
                    val bar = topBarCoords
                    if (container == null || !container.isAttached || bar == null || !bar.isAttached) {
                        return@awaitEachGesture
                    }
                    val topBarBounds = container.localBoundingBoxOf(bar, clipBounds = false)
                    if (!topBarBounds.contains(down.position)) {
                        return@awaitEachGesture
                    }

                    val velocityTracker = VelocityTracker()
                    velocityTracker.addPosition(down.uptimeMillis, down.position)
                    var currentDragY = sheetDragOffsetY.value
                    var started = false
                    val dragChannel = Channel<Float>(Channel.CONFLATED)
                    var dragSnapJob: Job? = null
                    val dragStart =
                        awaitVerticalTouchSlopOrCancellation(down.id) { change, overSlop ->
                            if (overSlop > 0f) {
                                change.consume()
                                started = true
                                velocityTracker.addPosition(change.uptimeMillis, change.position)
                                currentDragY = (currentDragY + overSlop).coerceAtLeast(0f)
                                dragSnapJob = sheetCoroutineScope.launch {
                                    for (y in dragChannel) {
                                        sheetDragOffsetY.snapTo(y)
                                    }
                                }
                                dragChannel.trySend(currentDragY)
                            }
                        }
                    if (!started || dragStart == null) {
                        dragChannel.close()
                        return@awaitEachGesture
                    }

                    val completed = try {
                        verticalDrag(dragStart.id) { dragChange ->
                            val deltaY = dragChange.positionChange().y
                            dragChange.consume()
                            velocityTracker.addPosition(dragChange.uptimeMillis, dragChange.position)
                            currentDragY = (currentDragY + deltaY).coerceAtLeast(0f)
                            dragChannel.trySend(currentDragY)
                        }
                    } finally {
                        dragChannel.close()
                        dragSnapJob?.cancel()
                    }
                    val velocityY = if (completed) velocityTracker.calculateVelocity().y else 0f
                    if (
                        completed &&
                        shouldDismissRecordSheetDrag(
                            dragOffsetPx = currentDragY,
                            velocityY = velocityY,
                            distanceThresholdPx = dragDismissThresholdPx,
                            dismissVelocityThresholdPx = dragDismissVelocityThresholdPx,
                            cancelVelocityThresholdPx = dragCancelVelocityThresholdPx,
                        )
                    ) {
                        currentMinimizeRecordScreen()
                    } else {
                        sheetCoroutineScope.launch {
                            sheetDragOffsetY.animateTo(
                                targetValue = 0f,
                                animationSpec = SonaNavMotion.recordSheetDragCancelSpringSpec(),
                            )
                        }
                    }
                }
            },
    ) {
        Surface(
            modifier = Modifier
                .fillMaxSize()
                .blockPointerEventsWhen { !currentIsExpanded }
                .graphicsLayer {
                    val openP = currentOpenProgressProvider().coerceIn(0f, 1f)
                    val transform = computeRecordSheetTransform(
                        openProgress = openP,
                        predictiveProgress = predictiveProgress.value,
                        dragOffsetPx = sheetDragOffsetY.value,
                        dragDismissThresholdPx = dragDismissThresholdPx,
                        containerHeightPx = size.height,
                        predictiveShiftPx = predictiveShiftPx,
                        predictiveDropPx = predictiveDropPx,
                        swipeEdge = predictiveSwipeEdge,
                    )
                    scaleX = transform.scale
                    scaleY = transform.scale
                    translationX = transform.translationX
                    translationY = transform.translationY
                    alpha = transform.alpha
                    if (transform.cornerRatio > 0.01f && maxPredictiveCornerPx > 0f) {
                        shape = sheetCornerShape
                        clip = true
                        shadowElevation = sheetElevationPx * transform.cornerRatio
                    }
                },
            color = MaterialTheme.colorScheme.background,
        ) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .statusBarsPadding()
                    .navigationBarsPadding()
                    .displayCutoutPadding(),
                contentAlignment = Alignment.TopCenter,
            ) {
                Column(
                    modifier = Modifier
                        .widthIn(max = 720.dp)
                        .fillMaxSize(),
                ) {
                    // 1. Minimalist Single-Row Top Bar (Engine Selector or Live Status + Timer)
                    val recordingColor = LocalSonaRecordingColor.current
                    val isRecording = recordingState is LiveRecordingState.Recording
                    val isPaused =
                        (recordingState as? LiveRecordingState.Recording)?.isPaused == true
                    val statusCategory =
                        recordingStatusForDisplay(recordingState, configurationMissing)

                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .onGloballyPositioned { topBarCoords = it }
                            .padding(horizontal = 12.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        IconButton(onClick = minimizeRecordScreen) {
                            Icon(
                                imageVector = Icons.Rounded.KeyboardArrowDown,
                                contentDescription = stringResource(R.string.action_back),
                                modifier = Modifier.size(28.dp),
                            )
                        }

                        Box(
                            modifier = Modifier
                                .weight(1f)
                                .padding(horizontal = 8.dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            AnimatedContent(
                                targetState = isActive,
                                transitionSpec = {
                                    fadeIn(animationSpec = SonaLiquidMotion.effectsFast()) togetherWith
                                        fadeOut(animationSpec = SonaLiquidMotion.effectsFast())
                                },
                                label = "topBarCenter",
                            ) { active ->
                                if (!active) {
                                    Row(
                                        modifier = Modifier
                                            .clip(RoundedCornerShape(14.dp))
                                            .clickable { engineSheetVisible = true }
                                            .padding(horizontal = 12.dp, vertical = 8.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    ) {
                                        Icon(
                                            imageVector = Icons.Rounded.GraphicEq,
                                            contentDescription = null,
                                            modifier = Modifier.size(16.dp),
                                            tint = if (configurationMissing) {
                                                MaterialTheme.colorScheme.error
                                            } else {
                                                MaterialTheme.colorScheme.primary
                                            },
                                        )
                                        Text(
                                            text = liveSelection.liveModelSummary(
                                                recognitionSettings
                                            ),
                                            style = MaterialTheme.typography.labelLarge,
                                            color = if (configurationMissing) {
                                                MaterialTheme.colorScheme.error
                                            } else {
                                                MaterialTheme.colorScheme.onSurface
                                            },
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        Icon(
                                            imageVector = Icons.Rounded.ExpandMore,
                                            contentDescription = null,
                                            modifier = Modifier.size(16.dp),
                                            tint = if (configurationMissing) {
                                                MaterialTheme.colorScheme.error
                                            } else {
                                                MaterialTheme.colorScheme.onSurfaceVariant
                                            },
                                        )
                                    }
                                } else {
                                    val pulseAlphaState = if (isRecording && !isPaused) {
                                        rememberInfiniteTransition(label = "topBarPulse").animateFloat(
                                            initialValue = 1f,
                                            targetValue = 0.28f,
                                            animationSpec = infiniteRepeatable(
                                                animation = SonaNavMotion.pulseBreathTweenSpec(),
                                                repeatMode = RepeatMode.Reverse,
                                            ),
                                            label = "topBarPulseAlpha",
                                        )
                                    } else {
                                        null
                                    }
                                    Row(
                                        modifier = Modifier.padding(
                                            horizontal = 8.dp,
                                            vertical = 8.dp
                                        ),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                                    ) {
                                        if (recordingState is LiveRecordingState.Preparing ||
                                            recordingState is LiveRecordingState.Stopping
                                        ) {
                                            CircularProgressIndicator(
                                                modifier = Modifier.size(14.dp),
                                                strokeWidth = 2.dp,
                                            )
                                        } else {
                                            Box(
                                                modifier = Modifier
                                                    .size(8.dp)
                                                    .graphicsLayer {
                                                        alpha = pulseAlphaState?.value ?: 0.85f
                                                    }
                                                    .background(
                                                        color = if (isPaused) {
                                                            MaterialTheme.colorScheme.tertiary
                                                        } else {
                                                            recordingColor
                                                        },
                                                        shape = CircleShape,
                                                    ),
                                            )
                                        }
                                        if (isRecording) {
                                            RecordTopBarTimerText(
                                                elapsedMillisFlow = elapsedMillisFlow,
                                                isPaused = isPaused,
                                                recordingColor = recordingColor,
                                            )
                                        }
                                        if (statusCategory != null) {
                                            Text(
                                                text = stringResource(statusCategory.labelRes()),
                                                style = MaterialTheme.typography.labelMedium,
                                                color = if (isPaused) {
                                                    MaterialTheme.colorScheme.tertiary
                                                } else {
                                                    MaterialTheme.colorScheme.onSurfaceVariant
                                                },
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                        }
                                    }
                                }
                            }
                        }

                        if (!isActive) {
                            IconButton(onClick = onConfigureRecognition) {
                                Icon(
                                    imageVector = Icons.Rounded.Settings,
                                    contentDescription = stringResource(R.string.action_configure),
                                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        } else {
                            Spacer(modifier = Modifier.size(48.dp))
                        }
                    }

                    // 2. Notices (Failures / AudioOnly / Mic silenced / Notification rationale)
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 20.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        BootstrapStatus(bootstrapState, onRetryBootstrap)
                        RecordingNotices(
                            state = recordingState,
                            configurationMissing = configurationMissing,
                            permissionIssue = permissionIssue,
                            onOpenSetup = { setupSheetVisible = true },
                            showNotificationNotice = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                                    !notificationPermissionGranted &&
                                    effectiveHasRequestedNotificationPermission,
                            onOpenNotificationSettings = {
                                SonaNotificationChannels.openNotificationSettings(
                                    context
                                )
                            },
                            shouldShowNotificationRationale = shouldShowNotificationRationale,
                        )
                    }

                    // 3. Dominant Flowing Live Transcript Stream + Non-intrusive Auto-dismiss Completed Toast
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f),
                    ) {
                        FlowingTranscriptStream(
                            segments = displayedSegments,
                            isRecording = isRecording,
                            toastVisible = completedToast != null,
                            modifier = Modifier
                                .fillMaxSize()
                                .padding(horizontal = 24.dp),
                        )

                        androidx.compose.animation.AnimatedVisibility(
                            visible = completedToast != null,
                            enter = slideInVertically(
                                initialOffsetY = { it / 2 },
                                animationSpec = SonaLiquidMotion.spatialSnappy(),
                            ) + fadeIn(
                                animationSpec = SonaLiquidMotion.effectsFast(),
                            ),
                            exit = slideOutVertically(
                                targetOffsetY = { it / 2 },
                                animationSpec = SonaLiquidMotion.spatialSnappy(),
                            ) + fadeOut(
                                animationSpec = SonaLiquidMotion.effectsFast(),
                            ),
                            modifier = Modifier
                                .align(Alignment.BottomCenter)
                                .padding(horizontal = 20.dp, vertical = 10.dp),
                        ) {
                            if (completedToast != null) {
                                RecordingCompletedToast(
                                    completed = completedToast,
                                    onView = { onViewCompleted(completedToast.historyId) },
                                )
                            }
                        }
                    }

                    // 4. Compact Wave-Backed Control Island
                    RecordControlDeck(
                        state = recordingState,
                        audioBandsFlow = audioBandsFlow,
                        bootstrapReady = bootstrapReady && !configurationMissing,
                        onStart = requestRecording,
                        onPause = onPauseRecording,
                        onResume = onResumeRecording,
                        onStop = onStopRecording,
                    )
                }
            }
        }
    }
}

@Composable
private fun RecordTopBarTimerText(
    elapsedMillisFlow: Flow<Long>,
    isPaused: Boolean,
    recordingColor: Color,
    modifier: Modifier = Modifier,
) {
    val elapsedMillis by elapsedMillisFlow.collectAsStateWithLifecycle(initialValue = 0L)
    Text(
        text = formatRecordingTimer(elapsedMillis),
        modifier = modifier,
        style = MaterialTheme.typography.titleMedium.copy(
            fontFamily = FontFamily.Monospace,
            fontFeatureSettings = "tnum",
            fontWeight = FontWeight.Bold,
        ),
        color = if (!isPaused) {
            recordingColor
        } else {
            MaterialTheme.colorScheme.onSurface
        },
        maxLines = 1,
    )
}

@Composable
internal fun AsrModelSelection?.liveModelSummary(state: RecognitionSettingsUiState): String =
    when (this) {
        is AsrModelSelection.Local -> state.installedModels.firstOrNull { it.id == modelId }
            ?.displayName
            ?: stringResource(R.string.local_model_not_installed)

        is AsrModelSelection.Online -> {
            val providerName = onlineProviderDisplayName(providerId)
            if (modelId.isNullOrBlank()) providerName else "$providerName · $modelId"
        }

        null -> stringResource(R.string.local_model_not_installed)
    }

@Composable
private fun RecordingNotices(
    state: LiveRecordingState,
    configurationMissing: Boolean,
    permissionIssue: MicrophonePermissionDecision?,
    onOpenSetup: () -> Unit,
    showNotificationNotice: Boolean = false,
    onOpenNotificationSettings: () -> Unit = {},
    shouldShowNotificationRationale: Boolean = false,
) {
    if (state is LiveRecordingState.Failed) {
        NoticePill(
            text = stringResource(state.toRecordingPresentation().statusCategory.labelRes()),
            isWarning = true,
        )
    }

    if (configurationMissing || state is LiveRecordingState.NeedsConfiguration || permissionIssue != null) {
        Surface(
            onClick = onOpenSetup,
            shape = RoundedCornerShape(16.dp),
            color = MaterialTheme.colorScheme.errorContainer,
            contentColor = MaterialTheme.colorScheme.onErrorContainer,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.WarningAmber,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.error,
                    modifier = Modifier.size(20.dp),
                )
                Text(
                    text = stringResource(
                        when (permissionIssue) {
                            MicrophonePermissionDecision.SHOW_RATIONALE -> R.string.microphone_permission_rationale
                            MicrophonePermissionDecision.OPEN_APP_SETTINGS -> R.string.microphone_permission_settings
                            else -> R.string.recording_needs_configuration
                        },
                    ),
                    style = MaterialTheme.typography.bodyMedium,
                    fontWeight = FontWeight.Medium,
                    modifier = Modifier.weight(1f),
                )
                Text(
                    text = stringResource(R.string.action_configure),
                    style = MaterialTheme.typography.labelLarge,
                    fontWeight = FontWeight.Bold,
                )
            }
        }
    }

    if (state is LiveRecordingState.Recording) {
        if (state.streamingStatus is StreamingStatus.AudioOnly) {
            NoticePill(
                text = stringResource(R.string.recording_audio_only),
                isWarning = true,
            )
        }
        when (state.inputStatus) {
            AudioInputStatus.Active,
            is AudioInputStatus.DeviceChanged,
                -> Unit

            AudioInputStatus.Silenced -> NoticePill(
                text = stringResource(R.string.microphone_silenced),
                isWarning = true,
            )

            AudioInputStatus.MonitoringUnavailable -> NoticePill(
                text = stringResource(R.string.microphone_monitoring_unavailable),
            )
        }
    }

    if (permissionIssue == null && showNotificationNotice) {
        Surface(
            shape = RoundedCornerShape(16.dp),
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text(
                    text = stringResource(
                        if (shouldShowNotificationRationale) {
                            R.string.notification_permission_rationale
                        } else {
                            R.string.notification_permission_notice
                        },
                    ),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = onOpenNotificationSettings) {
                    Text(stringResource(R.string.action_enable_notifications))
                }
            }
        }
    }
}

@Composable
private fun NoticePill(
    text: String,
    isWarning: Boolean = false,
) {
    Surface(
        shape = RoundedCornerShape(14.dp),
        color = if (isWarning) {
            MaterialTheme.colorScheme.errorContainer
        } else {
            MaterialTheme.colorScheme.surfaceContainerHigh
        },
        contentColor = if (isWarning) {
            MaterialTheme.colorScheme.onErrorContainer
        } else {
            MaterialTheme.colorScheme.onSurfaceVariant
        },
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 14.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Icon(
                imageVector = if (isWarning) Icons.Rounded.WarningAmber else Icons.Rounded.CheckCircle,
                contentDescription = null,
                modifier = Modifier.size(18.dp),
            )
            Text(text = text, style = MaterialTheme.typography.bodySmall)
        }
    }
}

@Composable
private fun BootstrapStatus(
    bootstrapState: SonaBootstrapUiState,
    onRetryBootstrap: () -> Unit,
) {
    if (!shouldShowBootstrapStatus(bootstrapState)) return

    Surface(
        shape = RoundedCornerShape(16.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(R.string.engine_label) + ": ",
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.Medium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.width(4.dp))
            when (bootstrapState) {
                SonaBootstrapUiState.Loading -> {
                    CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                    Spacer(Modifier.width(8.dp))
                    Text(
                        text = stringResource(R.string.status_loading),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }

                is SonaBootstrapUiState.Ready -> Unit
                is SonaBootstrapUiState.Error -> {
                    Text(
                        text = stringResource(R.string.status_error),
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    Spacer(Modifier.weight(1f))
                    FilledTonalButton(
                        onClick = onRetryBootstrap,
                        contentPadding = PaddingValues(horizontal = 14.dp, vertical = 6.dp),
                    ) {
                        Text(
                            text = stringResource(R.string.action_retry),
                            style = MaterialTheme.typography.labelMedium,
                        )
                    }
                }
            }
        }
    }
}

internal fun shouldShowBootstrapStatus(bootstrapState: SonaBootstrapUiState): Boolean =
    bootstrapState !is SonaBootstrapUiState.Ready

@StringRes
private fun RecordingStatusCategory.labelRes(): Int = when (this) {
    RecordingStatusCategory.IDLE -> R.string.recording_idle
    RecordingStatusCategory.NEEDS_CONFIGURATION -> R.string.recording_needs_configuration
    RecordingStatusCategory.PREPARING -> R.string.recording_preparing
    RecordingStatusCategory.RECORDING -> R.string.recording_active
    RecordingStatusCategory.PAUSED -> R.string.recording_paused
    RecordingStatusCategory.STOPPING -> R.string.recording_stopping
    RecordingStatusCategory.COMPLETED -> R.string.recording_completed
    RecordingStatusCategory.COMPLETED_WITH_WARNING -> R.string.recording_completed_warning
    RecordingStatusCategory.INVALID_CONFIGURATION_FAILURE ->
        R.string.recording_invalid_configuration

    RecordingStatusCategory.STARTUP_FAILURE -> R.string.recording_startup_failed
    RecordingStatusCategory.AUDIO_FAILURE -> R.string.recording_audio_failed
    RecordingStatusCategory.STREAMING_FAILURE -> R.string.recording_streaming_failed
    RecordingStatusCategory.PERSISTENCE_FAILURE -> R.string.recording_persistence_failed
}

private fun Context.findActivity(): Activity? {
    var current = this
    while (current is ContextWrapper) {
        if (current is Activity) {
            return current
        }
        current = current.baseContext
    }
    return current as? Activity
}

private fun Context.openAppSettings() {
    runCatching {
        startActivity(
            Intent(
                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                "package:$packageName".toUri(),
            ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}

internal data class RecordSheetTransform(
    val scale: Float,
    val translationX: Float,
    val translationY: Float,
    val alpha: Float,
    val cornerRatio: Float,
)

internal fun computeRecordSheetTransform(
    openProgress: Float,
    predictiveProgress: Float,
    dragOffsetPx: Float,
    dragDismissThresholdPx: Float,
    containerHeightPx: Float,
    predictiveShiftPx: Float,
    predictiveDropPx: Float,
    swipeEdge: Int,
): RecordSheetTransform {
    val openP = openProgress.coerceIn(0f, 1f)
    val p = predictiveProgress.coerceIn(0f, 1f)
    val dragY = dragOffsetPx.coerceAtLeast(0f)
    val dragRatio = if (dragDismissThresholdPx > 0f) {
        (dragY / dragDismissThresholdPx).coerceIn(0f, 1f)
    } else {
        0f
    }
    val edgeSign = SonaNavMotion.resolvePredictiveBackSign(swipeEdge)
    val modalOffsetY = (1f - openP) * (containerHeightPx * 0.52f)
    val modalScale = lerp(0.95f, 1f, openP)
    val gestureScale = 1f - (p * 0.10f) - (dragRatio * 0.04f)
    return RecordSheetTransform(
        scale = modalScale * gestureScale,
        translationX = p * predictiveShiftPx * edgeSign,
        translationY = dragY + (p * predictiveDropPx) + modalOffsetY,
        alpha = openP * (1f - p * 0.15f),
        cornerRatio = maxOf(p, dragRatio, 1f - openP),
    )
}

internal fun shouldDismissRecordSheetDrag(
    dragOffsetPx: Float,
    velocityY: Float,
    distanceThresholdPx: Float,
    dismissVelocityThresholdPx: Float,
    cancelVelocityThresholdPx: Float,
): Boolean {
    if (velocityY < -cancelVelocityThresholdPx) return false
    return dragOffsetPx > distanceThresholdPx || velocityY > dismissVelocityThresholdPx
}

@Composable
private fun KeepScreenOnEffect(enabled: Boolean) {
    val view = LocalView.current
    DisposableEffect(view, enabled) {
        if (enabled) {
            view.keepScreenOn = true
        }
        onDispose {
            if (enabled) {
                view.keepScreenOn = false
            }
        }
    }
}
