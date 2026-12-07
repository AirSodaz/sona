package com.sona.android.app.feature.settings

import com.sona.android.app.feature.bootstrap.SonaBootstrapUiState
import com.sona.android.application.bootstrap.SonaBootstrapSnapshot
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.LocalAsrCatalogModel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LocalModelsFilterTest {
    private val streamingOnly = LocalAsrCatalogModel(
        id = "paraformer-live",
        displayName = "Paraformer Live",
        modelType = "paraformer",
        sizeLabel = "220 MB",
        estimatedSizeBytes = 220_000_000L,
        isRecommended = true,
        supportedModes = setOf(AsrMode.STREAMING),
    )

    private val batchOnly = LocalAsrCatalogModel(
        id = "whisper-small",
        displayName = "Whisper Small",
        modelType = "whisper",
        sizeLabel = "480 MB",
        estimatedSizeBytes = 480_000_000L,
        isRecommended = false,
        supportedModes = setOf(AsrMode.BATCH),
    )

    private val dualMode = LocalAsrCatalogModel(
        id = "sense-voice",
        displayName = "SenseVoice",
        modelType = "sense_voice",
        sizeLabel = "310 MB",
        estimatedSizeBytes = 310_000_000L,
        isRecommended = false,
        supportedModes = setOf(AsrMode.STREAMING, AsrMode.BATCH),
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
