package com.sona.android.app.ui.liquid

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt

/**
 * Shared nested-scroll collapse state for compact single-row screen headers (Library & Settings).
 */
@Stable
internal class SonaCollapsibleHeaderState(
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
internal fun rememberSonaCollapsibleHeaderState(
    maxHeight: Dp = 52.dp,
): SonaCollapsibleHeaderState {
    val maxCollapsePx = with(LocalDensity.current) { maxHeight.toPx() }
    return remember(maxCollapsePx) { SonaCollapsibleHeaderState(maxCollapsePx) }
}

/**
 * Collapses the composable height smoothly with [state.collapseOffsetPx] while fading and shifting
 * its content in the draw layer without recomposing children.
 */
internal fun Modifier.sonaCollapsibleHeader(
    state: SonaCollapsibleHeaderState,
): Modifier = clipToBounds().layout { measurable, constraints ->
    val placeable = measurable.measure(constraints)
    val collapsedH = (placeable.height - state.collapseOffsetPx)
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
