package com.sona.android.app.feature.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.liquid.SonaFloatingSearchBar
import com.sona.android.app.ui.liquid.SonaLiquidSheetDefaults
import com.sona.android.app.ui.liquid.SonaSearchFieldDefaults
import com.sona.android.app.ui.liquid.SonaSheetOptionCard
import com.sona.android.app.ui.liquid.SonaSheetOptionDefaults
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.application.vocabulary.TRANSLATION_LANGUAGES
import com.sona.android.application.vocabulary.TranslationLanguageOption

@Composable
internal fun TranslationLanguagePickerSheet(
    title: String,
    selectedCode: String?,
    includeAutoOption: Boolean = false,
    onSelect: (TranslationLanguageOption?) -> Unit,
    onDismiss: () -> Unit,
) {
    var searchQuery by remember { mutableStateOf("") }
    var selectionLocked by remember { mutableStateOf(false) }
    val filtered = remember(searchQuery) {
        val q = searchQuery.trim().lowercase()
        if (q.isEmpty()) {
            TRANSLATION_LANGUAGES
        } else {
            TRANSLATION_LANGUAGES.filter {
                it.englishName.lowercase().contains(q) || it.code.lowercase().contains(q)
            }
        }
    }

    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = title,
        bodyHorizontalPadding = 0.dp,
        floatingFooter = {
            SonaFloatingSearchBar(
                value = searchQuery,
                onValueChange = { searchQuery = it },
                placeholder = stringResource(R.string.vocabulary_search_language),
            )
        },
    ) { dismissWithAnimation ->
        LazyColumn(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f, fill = false)
                .selectableGroup(),
            contentPadding = PaddingValues(
                start = SonaLiquidSheetDefaults.ContentHorizontalPadding,
                end = SonaLiquidSheetDefaults.ContentHorizontalPadding,
                top = 4.dp,
                bottom = SonaSearchFieldDefaults.FloatingBottomContentInset,
            ),
            verticalArrangement = Arrangement.spacedBy(SonaSheetOptionDefaults.ItemSpacing),
        ) {
            if (includeAutoOption && searchQuery.isBlank()) {
                item(key = "__auto__") {
                    val isSelected = selectedCode.isNullOrBlank()
                    SonaSheetOptionCard(
                        title = stringResource(R.string.llm_translate_source_auto),
                        subtitle = "auto",
                        selected = isSelected,
                        enabled = !selectionLocked,
                        onClick = {
                            if (!selectionLocked) {
                                selectionLocked = true
                                onSelect(null)
                                dismissWithAnimation()
                            }
                        },
                    )
                }
            }
            items(filtered, key = { it.code }) { option ->
                val isSelected = option.code.equals(selectedCode, ignoreCase = true)
                SonaSheetOptionCard(
                    title = option.englishName,
                    subtitle = option.code,
                    selected = isSelected,
                    enabled = !selectionLocked,
                    onClick = {
                        if (!selectionLocked) {
                            selectionLocked = true
                            onSelect(option)
                            dismissWithAnimation()
                        }
                    },
                )
            }
        }
    }
}
