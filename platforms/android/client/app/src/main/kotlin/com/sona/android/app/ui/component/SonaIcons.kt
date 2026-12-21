package com.sona.android.app.ui.component

import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.VectorGroup
import androidx.compose.ui.graphics.vector.VectorPath
import com.composables.icons.lucide.ArrowLeft
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.GitMerge
import com.composables.icons.lucide.ListChecks
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Redo2
import com.composables.icons.lucide.Split
import com.composables.icons.lucide.Undo2

/**
 * RTL-aware auto-mirrored directional Lucide line icons for Sona Android.
 */
object SonaIcons {
    val ArrowBack: ImageVector by lazy { Lucide.ArrowLeft.withAutoMirror() }
    val ChevronRight: ImageVector by lazy { Lucide.ChevronRight.withAutoMirror() }
    val OpenInNew: ImageVector by lazy { Lucide.ExternalLink.withAutoMirror() }
    val Undo: ImageVector by lazy { Lucide.Undo2.withAutoMirror() }
    val Redo: ImageVector by lazy { Lucide.Redo2.withAutoMirror() }
    val FactCheck: ImageVector by lazy { Lucide.ListChecks.withAutoMirror() }
    val CallMerge: ImageVector by lazy { Lucide.GitMerge.withAutoMirror() }
    val CallSplit: ImageVector by lazy { Lucide.Split.withAutoMirror() }
}

private fun ImageVector.withAutoMirror(): ImageVector {
    val builder = ImageVector.Builder(
        name = name,
        defaultWidth = defaultWidth,
        defaultHeight = defaultHeight,
        viewportWidth = viewportWidth,
        viewportHeight = viewportHeight,
        tintColor = tintColor,
        tintBlendMode = tintBlendMode,
        autoMirror = true,
    )
    copyGroupChildren(root, builder)
    return builder.build()
}

private fun copyGroupChildren(
    group: VectorGroup,
    builder: ImageVector.Builder,
) {
    for (i in 0 until group.size) {
        when (val node = group[i]) {
            is VectorPath -> builder.addPath(
                pathData = node.pathData,
                pathFillType = node.pathFillType,
                name = node.name,
                fill = node.fill,
                fillAlpha = node.fillAlpha,
                stroke = node.stroke,
                strokeAlpha = node.strokeAlpha,
                strokeLineWidth = node.strokeLineWidth,
                strokeLineCap = node.strokeLineCap,
                strokeLineJoin = node.strokeLineJoin,
                strokeLineMiter = node.strokeLineMiter,
                trimPathStart = node.trimPathStart,
                trimPathEnd = node.trimPathEnd,
                trimPathOffset = node.trimPathOffset,
            )

            is VectorGroup -> {
                builder.addGroup(
                    name = node.name,
                    rotate = node.rotation,
                    pivotX = node.pivotX,
                    pivotY = node.pivotY,
                    scaleX = node.scaleX,
                    scaleY = node.scaleY,
                    translationX = node.translationX,
                    translationY = node.translationY,
                    clipPathData = node.clipPathData,
                )
                copyGroupChildren(node, builder)
                builder.clearGroup()
            }
        }
    }
}
