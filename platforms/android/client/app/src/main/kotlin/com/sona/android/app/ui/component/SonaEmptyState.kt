package com.sona.android.app.ui.component

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.BiasAlignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.pow
import kotlin.math.sign
import kotlin.math.sin

/**
 * Geometric backdrop silhouettes modeled after `prism_ui` `EmptyIllustration` (`null_status.dart`),
 * rendered statically without decorative floating marks or entrance choreography.
 */
enum class SonaEmptyBackdropShape {
    COOKIE_9,
    SQUIRCLE,
    CIRCLE,
}

object SonaEmptyStateDefaults {
    val RegularIllustrationSize: Dp = 148.dp
    val CompactIllustrationSize: Dp = 112.dp
    const val COMPACT_HEIGHT_BREAKPOINT_DP: Int = 560
    const val BACKDROP_EXTENT_FRACTION: Float = 0.72f
    const val ICON_EXTENT_FRACTION: Float = 0.36f
    const val BACKDROP_ALPHA: Float = 0.14f
    const val VERTICAL_BIAS: Float = -0.18f
}

/**
 * Restrained, static empty/error status block modeled after `prism_ui` `NullStatus`:
 * soft geometric tinted silhouette, centered icon, crisp title, optional subtitle, and optional
 * action slot positioned slightly above vertical center.
 */
@Composable
fun SonaEmptyState(
    icon: ImageVector,
    title: String,
    modifier: Modifier = Modifier,
    description: String? = null,
    isError: Boolean = false,
    backdropShape: SonaEmptyBackdropShape = SonaEmptyBackdropShape.COOKIE_9,
    compact: Boolean? = null,
    action: (@Composable () -> Unit)? = null,
) {
    val containerHeightPx = LocalWindowInfo.current.containerSize.height
    val heightDp = with(LocalDensity.current) { containerHeightPx.toDp().value.toInt() }
    val isCompact = compact ?: (heightDp in 1 until SonaEmptyStateDefaults.COMPACT_HEIGHT_BREAKPOINT_DP)
    val illustrationSize = if (isCompact) {
        SonaEmptyStateDefaults.CompactIllustrationSize
    } else {
        SonaEmptyStateDefaults.RegularIllustrationSize
    }
    val accentColor = if (isError) {
        MaterialTheme.colorScheme.error
    } else {
        MaterialTheme.colorScheme.primary
    }

    Box(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 32.dp, vertical = 24.dp),
        contentAlignment = BiasAlignment(0f, SonaEmptyStateDefaults.VERTICAL_BIAS),
    ) {
        Column(
            modifier = Modifier.widthIn(max = 320.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            SonaEmptyIllustration(
                icon = icon,
                accentColor = accentColor,
                shape = backdropShape,
                size = illustrationSize,
            )
            Spacer(modifier = Modifier.height(if (isCompact) 12.dp else 16.dp))
            Text(
                text = title,
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.onSurface,
                textAlign = TextAlign.Center,
            )
            if (!description.isNullOrBlank()) {
                Spacer(modifier = Modifier.height(8.dp))
                Text(
                    text = description,
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                )
            }
            if (action != null) {
                Spacer(modifier = Modifier.height(20.dp))
                action()
            }
        }
    }
}

@Composable
private fun SonaEmptyIllustration(
    icon: ImageVector,
    accentColor: Color,
    shape: SonaEmptyBackdropShape,
    size: Dp,
) {
    val backdropColor = accentColor.copy(alpha = SonaEmptyStateDefaults.BACKDROP_ALPHA)
    val iconSize = size * SonaEmptyStateDefaults.ICON_EXTENT_FRACTION
    val path = remember(shape) { Path() }

    Box(
        modifier = Modifier.size(size),
        contentAlignment = Alignment.Center,
    ) {
        Canvas(modifier = Modifier.matchParentSize()) {
            val side = this.size.minDimension
            val radius = (side * SonaEmptyStateDefaults.BACKDROP_EXTENT_FRACTION) * 0.5f
            val center = Offset(this.size.width * 0.5f, this.size.height * 0.5f)
            when (shape) {
                SonaEmptyBackdropShape.CIRCLE -> {
                    drawCircle(
                        color = backdropColor,
                        radius = radius,
                        center = center,
                    )
                }

                SonaEmptyBackdropShape.COOKIE_9 -> {
                    buildCookie9Path(path, center, radius)
                    drawPath(path = path, color = backdropColor)
                }

                SonaEmptyBackdropShape.SQUIRCLE -> {
                    buildSquirclePath(path, center, radius * 0.92f)
                    drawPath(path = path, color = backdropColor)
                }
            }
        }
        Icon(
            imageVector = icon,
            contentDescription = null,
            tint = accentColor,
            modifier = Modifier.size(iconSize),
        )
    }
}

private fun buildCookie9Path(
    path: Path,
    center: Offset,
    radius: Float,
) {
    path.reset()
    val steps = 90
    val baseFraction = 0.915f
    val lobeAmplitude = 0.085f
    for (i in 0 until steps) {
        val theta = (2.0 * PI * i / steps) - (PI * 0.5)
        val r = radius * (baseFraction + lobeAmplitude * cos(9.0 * theta)).toFloat()
        val x = center.x + r * cos(theta).toFloat()
        val y = center.y + r * sin(theta).toFloat()
        if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
    }
    path.close()
}

private fun buildSquirclePath(
    path: Path,
    center: Offset,
    halfExtent: Float,
) {
    path.reset()
    val steps = 72
    val exponent = 2.0 / 3.6
    for (i in 0 until steps) {
        val theta = 2.0 * PI * i / steps
        val cosT = cos(theta)
        val sinT = sin(theta)
        val x = center.x + halfExtent * (sign(cosT) * abs(cosT).pow(exponent)).toFloat()
        val y = center.y + halfExtent * (sign(sinT) * abs(sinT).pow(exponent)).toFloat()
        if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
    }
    path.close()
}
