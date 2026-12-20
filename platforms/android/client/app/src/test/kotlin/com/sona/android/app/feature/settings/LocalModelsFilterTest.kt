package com.sona.android.app.feature.settings

import com.sona.android.app.feature.bootstrap.SonaBootstrapUiState
import com.sona.android.app.feature.settings.localmodels.LocalModelFilterCriteria
import com.sona.android.app.feature.settings.localmodels.LocalModelTagFilter
import com.sona.android.app.feature.settings.localmodels.filterLocalCatalogModels
import com.sona.android.application.bootstrap.SonaBootstrapSnapshot
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrModelLabel
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LocalModelsFilterTest {
    private val streamingOnly = LocalAsrCatalogModel(
        id = "paraformer-live",
        displayName = "Paraformer Live",
        modelType = "paraformer",
        languages = listOf("zh", "yue", "en"),
        sizeLabel = "220 MB",
        estimatedSizeBytes = 220_000_000L,
        isRecommended = true,
        supportedModes = setOf(AsrMode.STREAMING),
        labels = setOf(LocalAsrModelLabel.ACCURATE),
    )

    private val batchOnly = LocalAsrCatalogModel(
        id = "whisper-small",
        displayName = "Whisper Small",
        modelType = "whisper",
        languages = listOf("en", "fr"),
        sizeLabel = "480 MB",
        estimatedSizeBytes = 480_000_000L,
        isRecommended = false,
        supportedModes = setOf(AsrMode.BATCH),
        labels = setOf(LocalAsrModelLabel.LITE),
    )

    private val dualMode = LocalAsrCatalogModel(
        id = "sense-voice",
        displayName = "SenseVoice",
        modelType = "sense_voice",
        languages = listOf("zh", "en", "ja", "ko"),
        sizeLabel = "310 MB",
        estimatedSizeBytes = 310_000_000L,
        isRecommended = false,
        supportedModes = setOf(AsrMode.STREAMING, AsrMode.BATCH),
        labels = setOf(LocalAsrModelLabel.ACCURATE, LocalAsrModelLabel.LITE),
    )

    @Test
    fun `filterLocalCatalogModels filters accurately by mode`() {
        val all = listOf(streamingOnly, batchOnly, dualMode)

        assertEquals(all, filterLocalCatalogModels(all, LocalModelModeFilter.ALL))
        assertEquals(
            listOf(streamingOnly, dualMode),
            filterLocalCatalogModels(all, LocalModelModeFilter.STREAMING),
        )
        assertEquals(
            listOf(batchOnly, dualMode),
            filterLocalCatalogModels(all, LocalModelModeFilter.BATCH),
        )
    }

    @Test
    fun `filterLocalCatalogModels supports tag and language query filtering`() {
        val all = listOf(streamingOnly, batchOnly, dualMode)

        assertEquals(
            listOf(streamingOnly, dualMode),
            filterLocalCatalogModels(all, LocalModelFilterCriteria(tag = LocalModelTagFilter.ACCURATE)),
        )
        assertEquals(
            listOf(batchOnly, dualMode),
            filterLocalCatalogModels(all, LocalModelFilterCriteria(tag = LocalModelTagFilter.LITE)),
        )
        assertEquals(
            listOf(streamingOnly),
            filterLocalCatalogModels(all, LocalModelFilterCriteria(query = "yue"), Locale.ENGLISH),
        )
        assertEquals(
            listOf(dualMode),
            filterLocalCatalogModels(all, LocalModelFilterCriteria(query = "japanese"), Locale.ENGLISH),
        )
        assertEquals(
            listOf(dualMode),
            filterLocalCatalogModels(
                all,
                LocalModelFilterCriteria(
                    query = "sense",
                    mode = LocalModelModeFilter.BATCH,
                    tag = LocalModelTagFilter.ACCURATE,
                ),
                Locale.ENGLISH,
            ),
        )
    }

    @Test
    fun `shouldShowRuntimeStatus shows banner unless runtime is ready and packaged`() {
        assertTrue(shouldShowRuntimeStatus(SonaBootstrapUiState.Loading))
        assertTrue(shouldShowRuntimeStatus(SonaBootstrapUiState.Error("boom")))
        assertTrue(
            shouldShowRuntimeStatus(
                SonaBootstrapUiState.Ready(
                    SonaBootstrapSnapshot(
                        defaultConfigJson = "{}",
                        onlineStreamingAvailable = true,
                        localRuntimePackaged = false,
                        localStreamingSessionAvailable = false,
                    ),
                ),
            ),
        )
        assertFalse(
            shouldShowRuntimeStatus(
                SonaBootstrapUiState.Ready(
                    SonaBootstrapSnapshot(
                        defaultConfigJson = "{}",
                        onlineStreamingAvailable = true,
                        localRuntimePackaged = true,
                        localStreamingSessionAvailable = true,
                    ),
                ),
            ),
        )
    }
}
