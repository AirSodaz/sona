package com.sona.android.app.feature.settings.localmodels

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.feature.settings.LocalModelModeFilter
import com.sona.android.app.ui.liquid.LiquidChip
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrModelLabel
import java.util.Locale

internal enum class LocalModelTagFilter {
    ALL,
    ACCURATE,
    LITE,
}

internal data class LocalModelFilterCriteria(
    val query: String = "",
    val mode: LocalModelModeFilter = LocalModelModeFilter.ALL,
    val tag: LocalModelTagFilter = LocalModelTagFilter.ALL,
) {
    val isActive: Boolean
        get() = query.isNotBlank() ||
            mode != LocalModelModeFilter.ALL ||
            tag != LocalModelTagFilter.ALL
}

internal fun filterLocalCatalogModels(
    models: List<LocalAsrCatalogModel>,
    criteria: LocalModelFilterCriteria,
    locale: Locale = Locale.getDefault(),
): List<LocalAsrCatalogModel> {
    val normalizedQuery = criteria.query.trim().lowercase(locale)
    return models.filter { model ->
        val matchesMode = when (criteria.mode) {
            LocalModelModeFilter.ALL -> true
            LocalModelModeFilter.STREAMING -> AsrMode.STREAMING in model.supportedModes
            LocalModelModeFilter.BATCH -> AsrMode.BATCH in model.supportedModes
        }
        if (!matchesMode) return@filter false

        val matchesTag = when (criteria.tag) {
            LocalModelTagFilter.ALL -> true
            LocalModelTagFilter.ACCURATE -> LocalAsrModelLabel.ACCURATE in model.labels
            LocalModelTagFilter.LITE -> LocalAsrModelLabel.LITE in model.labels
        }
        if (!matchesTag) return@filter false

        if (normalizedQuery.isEmpty()) return@filter true

        model.displayName.lowercase(locale).contains(normalizedQuery) ||
            model.modelType.lowercase(locale).contains(normalizedQuery) ||
            model.versionLabel.orEmpty().lowercase(locale).contains(normalizedQuery) ||
            model.languages.any { code ->
                code.lowercase(Locale.ROOT).contains(normalizedQuery) ||
                    Locale.forLanguageTag(code).getDisplayLanguage(locale)
                        .lowercase(locale)
                        .contains(normalizedQuery)
            }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun LocalModelFilterSheet(
    criteria: LocalModelFilterCriteria,
    onCriteriaChanged: (LocalModelFilterCriteria) -> Unit,
    onDismiss: () -> Unit,
) {
    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = stringResource(R.string.local_model_filter_title),
        skipPartiallyExpanded = true,
    ) { dismissWithAnimation ->
        Column(
            modifier = Modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            OutlinedTextField(
                value = criteria.query,
                onValueChange = { onCriteriaChanged(criteria.copy(query = it)) },
                placeholder = { Text(stringResource(R.string.local_model_filter_search_placeholder)) },
                leadingIcon = {
                    Icon(
                        imageVector = Icons.Rounded.Search,
                        contentDescription = null,
                    )
                },
                trailingIcon = if (criteria.query.isNotEmpty()) {
                    {
                        IconButton(onClick = { onCriteriaChanged(criteria.copy(query = "")) }) {
                            Icon(
                                imageVector = Icons.Rounded.Close,
                                contentDescription = stringResource(R.string.action_cancel),
                            )
                        }
                    }
                } else {
                    null
                },
                singleLine = true,
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier.fillMaxWidth(),
            )

            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = stringResource(R.string.local_model_filter_mode_label),
                    style = MaterialTheme.typography.labelLarge,
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    LocalModelModeFilter.entries.forEach { mode ->
                        LiquidChip(
                            label = stringResource(
                                when (mode) {
                                    LocalModelModeFilter.ALL -> R.string.local_model_mode_all
                                    LocalModelModeFilter.STREAMING -> R.string.local_model_mode_streaming
                                    LocalModelModeFilter.BATCH -> R.string.local_model_mode_batch
                                },
                            ),
                            selected = criteria.mode == mode,
                            onClick = { onCriteriaChanged(criteria.copy(mode = mode)) },
                        )
                    }
                }
            }

            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = stringResource(R.string.local_model_filter_tag_label),
                    style = MaterialTheme.typography.labelLarge,
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    LocalModelTagFilter.entries.forEach { tag ->
                        LiquidChip(
                            label = stringResource(
                                when (tag) {
                                    LocalModelTagFilter.ALL -> R.string.local_model_tag_all
                                    LocalModelTagFilter.ACCURATE -> R.string.local_model_tag_accurate
                                    LocalModelTagFilter.LITE -> R.string.local_model_tag_lite
                                },
                            ),
                            selected = criteria.tag == tag,
                            onClick = { onCriteriaChanged(criteria.copy(tag = tag)) },
                        )
                    }
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                OutlinedButton(
                    onClick = { onCriteriaChanged(LocalModelFilterCriteria()) },
                    enabled = criteria.isActive,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(R.string.local_model_filter_reset))
                }
                Button(
                    onClick = dismissWithAnimation,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(R.string.local_model_filter_apply))
                }
            }
        }
    }
}
