package com.sona.android.app.feature.settings

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ChevronDown
import com.composables.icons.lucide.GitCommitHorizontal
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Sparkles
import com.composables.icons.lucide.TriangleAlert
import com.composables.icons.lucide.Wrench
import com.composables.icons.lucide.Zap
import com.sona.android.app.R
import com.sona.android.app.ui.liquid.LocalInSonaSheet
import com.sona.android.app.ui.liquid.LocalSonaSurfaceLevel
import com.sona.android.app.ui.liquid.SonaTonalTag
import com.sona.android.app.ui.liquid.resolveColor
import com.sona.android.app.ui.theme.LocalSonaSemanticColors
import com.sona.android.application.settings.ReleaseNotesBlock
import com.sona.android.application.settings.ReleaseNotesInline
import com.sona.android.application.settings.ReleaseNotesParser
import com.sona.android.application.settings.ReleaseNotesSection
import com.sona.android.application.settings.ReleaseNotesSectionKind

@Composable
internal fun ReleaseNotesContent(
    body: String?,
    emptyText: String,
    modifier: Modifier = Modifier,
) {
    val uriHandler = LocalUriHandler.current
    val clean = remember(body) { ReleaseNotesParser.sanitizeReleaseNotes(body) }
    val sections = remember(clean) {
        if (clean == null) emptyList() else ReleaseNotesParser.parseMarkdownSections(clean)
    }

    if (clean == null || sections.isEmpty()) {
        Text(
            text = emptyText,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = modifier,
        )
        return
    }

    val hasPrimarySection = remember(sections) {
        sections.any {
            it.kind != ReleaseNotesSectionKind.OTHER && it.kind != ReleaseNotesSectionKind.DEFAULT
        }
    }
    val expandedOtherSections = remember(body) { mutableStateMapOf<Int, Boolean>() }

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        sections.forEachIndexed { index, section ->
            val isCollapsibleOther = section.kind == ReleaseNotesSectionKind.OTHER &&
                hasPrimarySection &&
                section.blocks.isNotEmpty()
            val isExpanded = !isCollapsibleOther || (expandedOtherSections[index] == true)

            ReleaseNotesSectionView(
                section = section,
                isCollapsibleOther = isCollapsibleOther,
                isExpanded = isExpanded,
                onToggleOther = { expandedOtherSections[index] = !isExpanded },
                onOpenUrl = { url ->
                    if (ReleaseNotesParser.isSafeHttpsUrl(url)) {
                        runCatching { uriHandler.openUri(url) }
                    }
                },
            )
        }
    }
}

@Composable
private fun localizedCanonicalSectionHeading(
    heading: String,
    kind: ReleaseNotesSectionKind,
): String? {
    if (!ReleaseNotesParser.isCanonicalSectionHeading(heading, kind)) return null
    return when (kind) {
        ReleaseNotesSectionKind.BREAKING -> stringResource(R.string.about_update_section_breaking)
        ReleaseNotesSectionKind.FEATURES -> stringResource(R.string.about_update_section_features)
        ReleaseNotesSectionKind.FIXES -> stringResource(R.string.about_update_section_fixes)
        ReleaseNotesSectionKind.PERFORMANCE -> stringResource(R.string.about_update_section_performance)
        ReleaseNotesSectionKind.OTHER -> stringResource(R.string.about_update_section_other)
        ReleaseNotesSectionKind.DEFAULT -> null
    }
}

@Composable
private fun ReleaseNotesSectionView(
    section: ReleaseNotesSection,
    isCollapsibleOther: Boolean,
    isExpanded: Boolean,
    onToggleOther: () -> Unit,
    onOpenUrl: (String) -> Unit,
) {
    val sectionStyle = sectionVisualStyle(section.kind)
    val baseCardColor = if (LocalInSonaSheet.current) {
        LocalSonaSurfaceLevel.current.next.resolveColor()
    } else {
        MaterialTheme.colorScheme.surfaceContainer
    }
    val cardColor = if (section.kind == ReleaseNotesSectionKind.BREAKING) {
        MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.28f)
    } else {
        baseCardColor
    }
    val cardBorder = if (section.kind == ReleaseNotesSectionKind.BREAKING) {
        BorderStroke(1.dp, MaterialTheme.colorScheme.error.copy(alpha = 0.28f))
    } else {
        null
    }

    Surface(
        shape = RoundedCornerShape(18.dp),
        color = cardColor,
        border = cardBorder,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(
                    horizontal = 14.dp,
                    vertical = if (isCollapsibleOther && !isExpanded) 8.dp else 12.dp,
                ),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            section.heading?.let { heading ->
                val localizedTitle = localizedCanonicalSectionHeading(heading, section.kind)
                if (isCollapsibleOther) {
                    val chevronRotation by animateFloatAsState(
                        targetValue = if (isExpanded) 180f else 0f,
                        label = "otherChangesChevron",
                    )
                    val toggleLabel = if (heading.trim().equals("other changes", ignoreCase = true)) {
                        stringResource(R.string.about_update_other_changes_toggle, section.itemCount)
                    } else {
                        "${localizedTitle ?: heading} (${section.itemCount})"
                    }
                    Surface(
                        onClick = onToggleOther,
                        shape = RoundedCornerShape(12.dp),
                        color = Color.Transparent,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                modifier = Modifier.weight(1f),
                            ) {
                                sectionStyle.icon?.let { icon ->
                                    SectionHeadingIcon(icon = icon, tint = sectionStyle.tint)
                                }
                                Text(
                                    text = toggleLabel,
                                    style = MaterialTheme.typography.titleSmall,
                                    fontWeight = FontWeight.SemiBold,
                                    color = MaterialTheme.colorScheme.onSurface,
                                )
                            }
                            Icon(
                                imageVector = Lucide.ChevronDown,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier
                                    .size(16.dp)
                                    .rotate(chevronRotation),
                            )
                        }
                    }
                } else {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            modifier = Modifier.weight(1f),
                        ) {
                            sectionStyle.icon?.let { icon ->
                                SectionHeadingIcon(icon = icon, tint = sectionStyle.tint)
                            }
                            if (localizedTitle != null) {
                                Text(
                                    text = localizedTitle,
                                    style = MaterialTheme.typography.titleSmall,
                                    fontWeight = FontWeight.SemiBold,
                                    color = MaterialTheme.colorScheme.onSurface,
                                )
                            } else {
                                Text(
                                    text = buildInlineAnnotatedString(heading, onOpenUrl),
                                    style = MaterialTheme.typography.titleSmall,
                                    fontWeight = FontWeight.SemiBold,
                                    color = MaterialTheme.colorScheme.onSurface,
                                )
                            }
                        }
                        if (section.itemCount > 0) {
                            SonaTonalTag(
                                text = section.itemCount.toString(),
                                compact = true,
                                tabularNumbers = true,
                            )
                        }
                    }
                }
            }

            AnimatedVisibility(visible = isExpanded) {
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    section.blocks.forEach { block ->
                        when (block) {
                            is ReleaseNotesBlock.ListBlock -> {
                                Column(verticalArrangement = Arrangement.spacedBy(9.dp)) {
                                    block.items.forEach { item ->
                                        val (scope, remainder) = remember(item) {
                                            ReleaseNotesParser.splitLeadingScope(item)
                                        }
                                        Row(
                                            modifier = Modifier.fillMaxWidth(),
                                            verticalAlignment = Alignment.Top,
                                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                                        ) {
                                            Box(
                                                modifier = Modifier
                                                    .padding(top = 9.dp)
                                                    .size(4.dp)
                                                    .background(
                                                        color = if (section.kind == ReleaseNotesSectionKind.BREAKING) {
                                                            sectionStyle.tint.copy(alpha = 0.85f)
                                                        } else {
                                                            MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.45f)
                                                        },
                                                        shape = CircleShape,
                                                    ),
                                            )
                                            Column(
                                                modifier = Modifier.weight(1f),
                                                verticalArrangement = Arrangement.spacedBy(3.dp),
                                            ) {
                                                if (!scope.isNullOrBlank()) {
                                                    SonaTonalTag(
                                                        text = scope,
                                                        compact = true,
                                                    )
                                                }
                                                Text(
                                                    text = buildInlineAnnotatedString(remainder, onOpenUrl),
                                                    style = MaterialTheme.typography.bodyMedium,
                                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                                )
                                            }
                                        }
                                    }
                                }
                            }

                            is ReleaseNotesBlock.ParagraphBlock -> {
                                Text(
                                    text = buildInlineAnnotatedString(block.text, onOpenUrl),
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }

                            is ReleaseNotesBlock.CodeBlock -> {
                                Surface(
                                    shape = RoundedCornerShape(10.dp),
                                    color = MaterialTheme.colorScheme.surfaceContainerHighest,
                                    modifier = Modifier.fillMaxWidth(),
                                ) {
                                    Box(
                                        modifier = Modifier
                                            .horizontalScroll(rememberScrollState())
                                            .padding(12.dp),
                                    ) {
                                        Text(
                                            text = block.code,
                                            style = MaterialTheme.typography.bodySmall.copy(
                                                fontFamily = FontFamily.Monospace,
                                            ),
                                            color = MaterialTheme.colorScheme.onSurface,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

private data class SectionVisualStyle(
    val icon: ImageVector?,
    val tint: Color,
)

@Composable
private fun sectionVisualStyle(kind: ReleaseNotesSectionKind): SectionVisualStyle {
    val semantic = LocalSonaSemanticColors.current
    val colorScheme = MaterialTheme.colorScheme
    return when (kind) {
        ReleaseNotesSectionKind.BREAKING -> SectionVisualStyle(
            icon = Lucide.TriangleAlert,
            tint = colorScheme.error,
        )
        ReleaseNotesSectionKind.FEATURES -> SectionVisualStyle(
            icon = Lucide.Sparkles,
            tint = colorScheme.primary,
        )
        ReleaseNotesSectionKind.FIXES -> SectionVisualStyle(
            icon = Lucide.Wrench,
            tint = semantic.statusIdle,
        )
        ReleaseNotesSectionKind.PERFORMANCE -> SectionVisualStyle(
            icon = Lucide.Zap,
            tint = colorScheme.onSurfaceVariant,
        )
        ReleaseNotesSectionKind.OTHER -> SectionVisualStyle(
            icon = Lucide.GitCommitHorizontal,
            tint = colorScheme.onSurfaceVariant,
        )
        ReleaseNotesSectionKind.DEFAULT -> SectionVisualStyle(
            icon = null,
            tint = colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun SectionHeadingIcon(
    icon: ImageVector,
    tint: Color,
) {
    Icon(
        imageVector = icon,
        contentDescription = null,
        tint = tint,
        modifier = Modifier.size(16.dp),
    )
}

@Composable
private fun buildInlineAnnotatedString(
    raw: String,
    onOpenUrl: (String) -> Unit,
): AnnotatedString {
    val tokens = remember(raw) { ReleaseNotesParser.parseInlineTokens(raw) }
    val primaryColor = MaterialTheme.colorScheme.primary
    val codeBackground = MaterialTheme.colorScheme.surfaceContainerHighest
    val onSurface = MaterialTheme.colorScheme.onSurface

    return buildAnnotatedString {
        for (token in tokens) {
            when (token) {
                is ReleaseNotesInline.Text -> append(token.text)
                is ReleaseNotesInline.Bold -> withStyle(
                    SpanStyle(
                        fontWeight = FontWeight.SemiBold,
                        color = onSurface,
                    ),
                ) {
                    append(token.text)
                }
                is ReleaseNotesInline.Code -> withStyle(
                    SpanStyle(
                        fontFamily = FontFamily.Monospace,
                        background = codeBackground,
                        color = onSurface,
                    ),
                ) {
                    append(" ${token.text} ")
                }
                is ReleaseNotesInline.Link -> {
                    val link = LinkAnnotation.Clickable(
                        tag = token.url,
                        styles = TextLinkStyles(
                            style = SpanStyle(
                                color = primaryColor,
                                textDecoration = TextDecoration.Underline,
                            ),
                        ),
                        linkInteractionListener = { onOpenUrl(token.url) },
                    )
                    withLink(link) {
                        append(token.label)
                    }
                }
                is ReleaseNotesInline.PrLink -> {
                    val link = LinkAnnotation.Clickable(
                        tag = token.url,
                        styles = TextLinkStyles(
                            style = SpanStyle(
                                color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.78f),
                                fontFamily = FontFamily.Monospace,
                                fontFeatureSettings = "tnum",
                            ),
                        ),
                        linkInteractionListener = { onOpenUrl(token.url) },
                    )
                    withLink(link) {
                        append("(#${token.number})")
                    }
                }
            }
        }
    }
}
