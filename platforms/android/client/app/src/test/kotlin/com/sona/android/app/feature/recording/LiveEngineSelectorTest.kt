package com.sona.android.app.feature.recording

import com.sona.android.app.feature.settings.OnlineModelsUiState
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.AsrModelSelection
import com.sona.android.application.recording.OnlineAsrProviderConfig
import com.sona.android.application.recording.OnlineAsrProviderDescriptor
import com.sona.android.application.recording.OnlineAsrSupportedModel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LiveEngineSelectorTest {
    private val deepgram = OnlineAsrProviderDescriptor(
        id = "deepgram",
        profileId = "deepgram-default",
        supportsStreaming = true,
        supportsBatch = true,
        models = listOf(
            OnlineAsrSupportedModel(
                id = "nova-3",
                name = "Nova-3",
                supportedModes = setOf(AsrMode.STREAMING, AsrMode.BATCH),
                isDefault = true,
            ),
            OnlineAsrSupportedModel(
                id = "nova-2",
                name = "Nova-2",
                supportedModes = setOf(AsrMode.STREAMING, AsrMode.BATCH),
                isDefault = false,
            ),
        ),
    )

    @Test
    fun `exposes each added streaming model and marks non-default active model as selected`() {
        val state = OnlineModelsUiState(
            providers = listOf(deepgram),
            catalogLoading = false,
            configuredProviderIds = setOf("deepgram"),
            configsByProvider = mapOf(
                "deepgram" to OnlineAsrProviderConfig(addedModels = listOf("nova-3", "nova-2")),
            ),
        )

        val options = buildLiveOnlineEngineOptions(
            onlineModelsState = state,
            currentSelection = AsrModelSelection.Online("deepgram", "nova-2"),
        )

        assertEquals(2, options.size)
        assertEquals("nova-3", options[0].modelId)
        assertEquals("Nova-3", options[0].modelDisplayName)
        assertFalse(options[0].selected)
        assertEquals("nova-2", options[1].modelId)
        assertEquals("Nova-2", options[1].modelDisplayName)
        assertTrue(options[1].selected)
    }

    @Test
    fun `collapses unconfigured provider to a single setup row and preserves explicit active fallback`() {
        val state = OnlineModelsUiState(
            providers = listOf(deepgram),
            catalogLoading = false,
            configuredProviderIds = emptySet(),
        )

        val options = buildLiveOnlineEngineOptions(
            onlineModelsState = state,
            currentSelection = AsrModelSelection.Online("deepgram", "nova-2"),
        )

        assertEquals(1, options.size)
        assertEquals("nova-2", options.single().modelId)
        assertFalse(options.single().configured)
        assertTrue(options.single().selected)
    }
}
