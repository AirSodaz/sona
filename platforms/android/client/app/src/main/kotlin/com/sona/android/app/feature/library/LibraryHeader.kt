package com.sona.android.app.feature.library

import androidx.activity.BackEventCompat
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationVector1D
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.DeleteForever
import androidx.compose.material.icons.rounded.FolderOpen
import androidx.compose.material.icons.rounded.Restore
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.settings.SyncSettingsUiState
import com.sona.android.app.feature.settings.sync.SyncTopBarPill
import com.sona.android.app.ui.liquid.LiquidChip
import com.sona.android.app.ui.liquid.SonaLiquidMotion
import com.sona.android.application.library.HistoryScope
import com.sona.android.application.library.ProjectRecord
import kotlin.math.roundToInt

/**
 * Lightweight nested-scroll state that smoothly collapses the compact 52.dp title row while
 * keeping the permanent search pill and scope strip visible.
 */
@Stable
internal class LibraryHeaderCollapseState(
    private val maxCollapsePx: Float,
) {
    var collapseOffsetPx by mutableFloatStateOf(0f)
        private set

    val nestedScrollConnection: NestedScrollConnection = object : NestedScrollConnection {
        override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
            if (maxCollapsePx <= 0f) return Offset.Zero
            val dy = available.y
            if (dy < 0f && collapseOffsetPx < maxCollapsePx) {
                val previous = collapseOffsetPx
                val next = (previous - dy).coerceIn(0f, maxCollapsePx)
                collapseOffsetPx = next
                return Offset(0f, previous - next)
            }
            return Offset.Zero
        }

        override fun onPostScroll(
            consumed: Offset,
            available: Offset,
            source: NestedScrollSource,
        ): Offset {
            if (maxCollapsePx <= 0f) return Offset.Zero
            val dy = available.y
            if (dy > 0f && collapseOffsetPx > 0f) {
                val previous = collapseOffsetPx
                val next = (previous - dy).coerceIn(0f, maxCollapsePx)
                collapseOffsetPx = next
                return Offset(0f, previous - next)
            }
            return Offset.Zero
        }
    }

    fun expandImmediately() {
        collapseOffsetPx = 0f
    }
}

@Composable
internal fun rememberLibraryHeaderCollapseState(): LibraryHeaderCollapseState {
    val maxCollapsePx = with(LocalDensity.current) { 52.dp.toPx() }
    return remember(maxCollapsePx) { LibraryHeaderCollapseState(maxCollapsePx) }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun LibraryHeader(
    query: String,
    activeFilterCount: Int,
    selectedIds: Set<String>,
    scope: HistoryScope,
    projects: List<ProjectRecord>,
    workspaceCount: Long,
    allCount: Long,
    inboxCount: Long,
    trashCount: Long,
    projectCounts: Map<String, Long>,
    hasActiveFilter: Boolean,
    syncState: SyncSettingsUiState?,
    collapseState: LibraryHeaderCollapseState,
    selectionBackProgress: Animatable<Float, AnimationVector1D>,
    selectionBackEdge: Int,
    onSearchChanged: (String) -> Unit,
    onOpenFilters: () -> Unit,
    onScopeChanged: (HistoryScope) -> Unit,
    onOpenCreateProject: () -> Unit,
    onManageProject: (ProjectRecord) -> Unit,
    onRunSync: () -> Unit,
    onOpenSyncSettings: () -> Unit,
    onClearSelection: () -> Unit,
    onRestoreSelected: () -> Unit,
    onOpenPurgeConfirmation: () -> Unit,
    onOpenProjectMoveSheet: () -> Unit,
    onTrashSelected: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val isSelecting = selectedIds.isNotEmpty()
    val headerFocusManager = LocalFocusManager.current
    LaunchedEffect(isSelecting) {
        if (isSelecting) {
            headerFocusManager.clearFocus()
        }
    }

    val baseHeaderAlpha by animateFloatAsState(
        targetValue = if (isSelecting) 0f else 1f,
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "libraryHeaderBaseAlpha",
    )

    Column(modifier = modifier.fillMaxWidth()) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .statusBarsPadding(),
        ) {
            val selectionBackDensity = LocalDensity.current
            val selectionShiftMaxPx = with(selectionBackDensity) { 28.dp.toPx() }
            val selectionLiftMaxPx = with(selectionBackDensity) { 14.dp.toPx() }

            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .graphicsLayer {
                        val p = selectionBackProgress.value.coerceIn(0f, 1f)
                        alpha = maxOf(baseHeaderAlpha, p * 0.7f)
                    }
                    .then(
                        if (isSelecting) {
                            Modifier.clearAndSetSemantics {}
                        } else {
                            Modifier
                        },
                    ),
            ) {
                // Compact single-row title bar (reclaims ~60-80dp vs LargeTopAppBar, collapses on scroll)
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .layout { measurable, constraints ->
                            val placeable = measurable.measure(constraints)
                            val collapsedH = (placeable.height - collapseState.collapseOffsetPx)
                                .roundToInt()
                                .coerceIn(0, placeable.height)
                            layout(placeable.width, collapsedH) {
                                if (collapsedH > 0) {
                                    placeable.placeRelativeWithLayer(0, 0) {
                                        val frac = if (placeable.height > 0) {
                                            collapsedH.toFloat() / placeable.height.toFloat()
                                        } else {
                                            1f
                                        }
                                        alpha = frac
                                        translationY = -(placeable.height - collapsedH) * 0.35f
                                    }
                                }
                            }
                        }
                        .height(52.dp)
                        .padding(start = 20.dp, end = 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = stringResource(R.string.destination_library),
                        style = MaterialTheme.typography.headlineSmall,
                        fontWeight = FontWeight.Bold,
                        color = MaterialTheme.colorScheme.onSurface,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    if (syncState != null) {
                        SyncTopBarPill(
                            syncState = syncState,
                            onRunNow = onRunSync,
                            onOpenSyncSettings = onOpenSyncSettings,
                        )
                    }
                }

                // Permanently visible Search Pill
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 20.dp)
                        .padding(top = 6.dp, bottom = 6.dp),
                ) {
                    LibrarySearchPill(
                        query = query,
                        onQueryChange = onSearchChanged,
                        activeFilterCount = activeFilterCount,
                        onOpenFilters = onOpenFilters,
                        enabled = !isSelecting,
                    )
                }
            }

            if (isSelecting) {
                Box(
                    modifier = Modifier
                        .matchParentSize()
                        .pointerInput(Unit) {
                            awaitPointerEventScope {
                                while (true) {
                                    awaitPointerEvent().changes.forEach { it.consume() }
                                }
                            }
                        },
                )
            }

            androidx.compose.animation.AnimatedVisibility(
                visible = isSelecting,
                enter = fadeIn(animationSpec = SonaLiquidMotion.effectsFast()) +
                    slideInVertically(
                        initialOffsetY = { -it / 4 },
                        animationSpec = SonaLiquidMotion.spatialSnappy(),
                    ),
                exit = fadeOut(animationSpec = SonaLiquidMotion.effectsFast()) +
                    slideOutVertically(
                        targetOffsetY = { -it / 4 },
                        animationSpec = SonaLiquidMotion.spatialSnappy(),
                    ),
                modifier = Modifier.align(Alignment.TopCenter),
            ) {
                Surface(
                    color = MaterialTheme.colorScheme.secondaryContainer,
                    contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
                    shape = RoundedCornerShape(24.dp),
                    tonalElevation = 3.dp,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 16.dp, vertical = 8.dp)
                        .graphicsLayer {
                            val p = selectionBackProgress.value.coerceIn(0f, 1f)
                            if (p > 0.005f) {
                                val scale = 1f - (p * 0.08f)
                                val edgeSign = if (selectionBackEdge == BackEventCompat.EDGE_RIGHT) -1f else 1f
                                scaleX = scale
                                scaleY = scale
                                alpha = 1f - (p * 0.65f)
                                translationX = p * selectionShiftMaxPx * edgeSign
                                translationY = -p * selectionLiftMaxPx
                            }
                        },
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 12.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        IconButton(onClick = onClearSelection) {
                            Icon(Icons.Rounded.Close, stringResource(R.string.history_clear_selection))
                        }
                        Text(
                            text = pluralStringResource(
                                R.plurals.history_selected_count,
                                selectedIds.size,
                                selectedIds.size,
                            ),
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.Bold,
                            modifier = Modifier.weight(1f),
                        )
                        if (scope == HistoryScope.Trash) {
                            IconButton(onClick = onRestoreSelected) {
                                Icon(Icons.Rounded.Restore, stringResource(R.string.history_restore))
                            }
                            IconButton(onClick = onOpenPurgeConfirmation) {
                                Icon(
                                    Icons.Rounded.DeleteForever,
                                    stringResource(R.string.history_delete_forever),
                                    tint = MaterialTheme.colorScheme.error,
                                )
                            }
                        } else {
                            IconButton(onClick = onOpenProjectMoveSheet) {
                                Icon(
                                    Icons.Rounded.FolderOpen,
                                    stringResource(R.string.history_manage_selected_project),
                                )
                            }
                            IconButton(onClick = onTrashSelected) {
                                Icon(Icons.Rounded.Delete, stringResource(R.string.history_move_to_trash))
                            }
                        }
                    }
                }
            }
        }

        // Single Clean Scope & Project Strip
        LazyRow(
            modifier = Modifier.fillMaxWidth(),
            contentPadding = PaddingValues(horizontal = 20.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            item(key = "scope-all") {
                val selected = scope == HistoryScope.All
                LiquidChip(
                    label = stringResource(R.string.history_scope_all),
                    count = if (selected && hasActiveFilter) workspaceCount else allCount,
                    selected = selected,
                    onClick = { onScopeChanged(HistoryScope.All) },
                )
            }
            item(key = "scope-inbox") {
                val selected = scope == HistoryScope.Inbox
                LiquidChip(
                    label = stringResource(R.string.history_scope_inbox),
                    count = if (selected && hasActiveFilter) workspaceCount else inboxCount,
                    selected = selected,
                    onClick = { onScopeChanged(HistoryScope.Inbox) },
                )
            }
            items(projects, key = ProjectRecord::id) { project ->
                val selected = scope == HistoryScope.Project(project.id)
                LiquidChip(
                    label = project.name,
                    count = if (selected && hasActiveFilter) {
                        workspaceCount
                    } else {
                        projectCounts[project.id]
                    },
                    selected = selected,
                    onClick = { onScopeChanged(HistoryScope.Project(project.id)) },
                    onLongClick = { onManageProject(project) },
                )
            }
            item(key = "scope-trash") {
                val selected = scope == HistoryScope.Trash
                LiquidChip(
                    label = stringResource(R.string.history_scope_trash),
                    count = if (selected && hasActiveFilter) workspaceCount else trashCount,
                    selected = selected,
                    onClick = { onScopeChanged(HistoryScope.Trash) },
                )
            }
            item(key = "scope-add-project") {
                LiquidChip(
                    label = stringResource(R.string.history_create_project),
                    selected = false,
                    onClick = onOpenCreateProject,
                    leadingIcon = {
                        Icon(
                            imageVector = Icons.Rounded.Add,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.size(16.dp),
                        )
                    },
                )
            }
        }
    }
}

@Composable
internal fun LibrarySearchPill(
    query: String,
    onQueryChange: (String) -> Unit,
    activeFilterCount: Int,
    onOpenFilters: () -> Unit,
    enabled: Boolean = true,
) {
    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current
    var isFocused by remember { mutableStateOf(false) }

    val borderColor by animateColorAsState(
        targetValue = if (isFocused) {
            MaterialTheme.colorScheme.primary.copy(alpha = 0.48f)
        } else {
            MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.30f)
        },
        animationSpec = SonaLiquidMotion.effectsFast(),
        label = "searchPillBorderColor",
    )
    val tonalElevation by animateDpAsState(
        targetValue = if (isFocused) 4.dp else 2.dp,
        animationSpec = SonaLiquidMotion.spatialSnappy(),
        label = "searchPillElevation",
    )

    Surface(
        shape = RoundedCornerShape(26.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        tonalElevation = tonalElevation,
        border = BorderStroke(width = 0.9.dp, color = borderColor),
        modifier = Modifier
            .fillMaxWidth()
            .height(50.dp),
    ) {
        Row(
            modifier = Modifier
                .fillMaxSize()
                .padding(start = 16.dp, end = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(
                imageVector = Icons.Rounded.Search,
                contentDescription = null,
                tint = if (isFocused) {
                    MaterialTheme.colorScheme.primary
                } else {
                    MaterialTheme.colorScheme.onSurfaceVariant
                },
                modifier = Modifier.size(20.dp),
            )
            Box(
                modifier = Modifier.weight(1f),
                contentAlignment = Alignment.CenterStart,
            ) {
                if (query.isEmpty()) {
                    Text(
                        text = stringResource(R.string.history_search),
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                BasicTextField(
                    value = query,
                    onValueChange = onQueryChange,
                    enabled = enabled,
                    singleLine = true,
                    textStyle = MaterialTheme.typography.bodyLarge.copy(
                        color = MaterialTheme.colorScheme.onSurface,
                    ),
                    cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                    keyboardActions = KeyboardActions(
                        onSearch = {
                            keyboardController?.hide()
                            focusManager.clearFocus()
                        },
                    ),
                    modifier = Modifier
                        .fillMaxWidth()
                        .onFocusChanged { isFocused = it.isFocused },
                )
            }
            AnimatedVisibility(
                visible = query.isNotEmpty(),
                enter = fadeIn(SonaLiquidMotion.effectsFast()) + scaleIn(
                    initialScale = 0.8f,
                    animationSpec = SonaLiquidMotion.spatialSnappy(),
                ),
                exit = fadeOut(SonaLiquidMotion.effectsFast()) + scaleOut(
                    targetScale = 0.8f,
                    animationSpec = SonaLiquidMotion.spatialSnappy(),
                ),
            ) {
                IconButton(
                    onClick = { onQueryChange("") },
                    enabled = enabled,
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Close,
                        contentDescription = stringResource(R.string.action_clear_search),
                        modifier = Modifier.size(20.dp),
                    )
                }
            }
            IconButton(
                onClick = onOpenFilters,
                enabled = enabled,
            ) {
                BadgedBox(
                    badge = {
                        if (activeFilterCount > 0) {
                            Badge(
                                containerColor = MaterialTheme.colorScheme.primary,
                                contentColor = MaterialTheme.colorScheme.onPrimary,
                            ) {
                                Text("$activeFilterCount")
                            }
                        }
                    },
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Tune,
                        contentDescription = stringResource(R.string.library_filter_and_sort),
                        tint = if (activeFilterCount > 0) {
                            MaterialTheme.colorScheme.primary
                        } else {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        },
                    )
                }
            }
        }
    }
}
