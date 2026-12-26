package com.sona.android.app.feature.settings.localmodels

import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalSherpaConfig
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LocalModelCatalogGroupingTest {
    private fun catalogModel(
        id: String,
        displayName: String,
        groupId: String? = null,
        familyName: String? = null,
        versionLabel: String? = null,
        languages: List<String> = listOf("en"),
        isRecommended: Boolean = false,
        modes: Set<AsrMode> = setOf(AsrMode.STREAMING, AsrMode.BATCH),
    ): LocalAsrCatalogModel = LocalAsrCatalogModel(
        id = id,
        displayName = displayName,
        modelType = "moonshine",
        languages = languages,
        sizeLabel = "~100 MB",
        estimatedSizeBytes = 100_000_000L,
        isRecommended = isRecommended,
        supportedModes = modes,
        versionLabel = versionLabel,
        groupId = groupId,
        familyName = familyName,
    )

    @Test
    fun `groups available models by groupId and floats recommended family first`() {
        val m1 = catalogModel("m-a1", "Moonshine Base ZH", groupId = "moonshine-v2", familyName = "Moonshine", versionLabel = "Base Zh Quantized", languages = listOf("en", "zh"))
        val m2 = catalogModel("m-a2", "Moonshine Base EN", groupId = "moonshine-v2", familyName = "Moonshine", versionLabel = "Base En Quantized", languages = listOf("en"))
        val rec = catalogModel("sv", "SenseVoice", groupId = "sensevoice", familyName = "SenseVoice", versionLabel = "Int8", languages = listOf("zh", "en"), isRecommended = true)

        val groups = groupLocalCatalogModels(listOf(m1, m2, rec))
        assertEquals(2, groups.size)
        assertEquals("sensevoice", groups[0].key)
        assertFalse(groups[0].isMultiVariant)
        assertEquals("moonshine-v2", groups[1].key)
        assertTrue(groups[1].isMultiVariant)
        assertEquals("Moonshine", groups[1].familyName)
        assertEquals(listOf("m-a1", "m-a2"), groups[1].models.map { it.id })
        assertTrue(groups[1].hasDistinctVariantLanguages)
    }

    @Test
    fun `collapses families with more than three variants by default`() {
        val variants = (1..5).map { idx ->
            catalogModel(
                id = "moon-$idx",
                displayName = "Moonshine $idx",
                groupId = "moonshine-v2",
                familyName = "Moonshine",
                versionLabel = "Lang $idx Quantized",
            )
        }
        val group = groupLocalCatalogModels(variants).single()
        assertTrue(group.canCollapse)
        assertEquals(DEFAULT_COLLAPSED_VARIANT_LIMIT, group.visibleModels(expanded = false).size)
        assertEquals(5, group.visibleModels(expanded = true).size)
    }

    @Test
    fun `counts installed siblings in the same group`() {
        val available = catalogModel("p-ultra", "Parakeet Ultra", groupId = "parakeet-tdt", familyName = "Parakeet TDT", versionLabel = "0.6B Ultra Int8")
        val installedCatalog = catalogModel("p-v3", "Parakeet V3", groupId = "parakeet-tdt", familyName = "Parakeet TDT", versionLabel = "0.6B V3 Int8")
        val installed = LocalAsrModel(
            id = "p-v3",
            displayName = "Parakeet V3",
            sizeBytes = 670_000_000L,
            supportedModes = setOf(AsrMode.STREAMING, AsrMode.BATCH),
            config = LocalSherpaConfig(modelPath = "/tmp/p-v3", numThreads = 2, modelType = "parakeet-tdt"),
        )

        val group = groupLocalCatalogModels(
            availableModels = listOf(available),
            installedModels = listOf(installed),
            catalogById = mapOf("p-ultra" to available, "p-v3" to installedCatalog),
        ).single()
        assertEquals(1, group.installedSiblingCount)
    }

    @Test
    fun `formats clean mobile variant labels without redundant quantization tokens`() {
        val ultra = catalogModel("p-ultra", "Parakeet TDT 0.6B Ultra", groupId = "parakeet-tdt", familyName = "Parakeet TDT", versionLabel = "0.6B Ultra Int8")
        val moonJa = catalogModel("m-ja", "Moonshine Base JA", groupId = "moonshine-v2", familyName = "Moonshine", versionLabel = "Base Ja Quantized")

        assertEquals("0.6B Ultra", formatVariantRowLabel(ultra, "Parakeet TDT"))
        assertEquals("Base Ja", formatVariantRowLabel(moonJa, "Moonshine"))
    }
}
