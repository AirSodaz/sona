package com.sona.android.app.feature.settings.localmodels

import com.sona.android.app.R
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrModelLabel
import com.sona.android.application.recording.LocalAsrModelRatings
import com.sona.android.application.recording.LocalSherpaConfig
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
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
        labels: Set<LocalAsrModelLabel> = emptySet(),
        ratings: LocalAsrModelRatings? = null,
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
        labels = labels,
        ratings = ratings,
    )

    @Test
    fun `groups available models by groupId and floats recommended family first`() {
        val m1 = catalogModel("m-a1", "Moonshine Base ZH", groupId = "moonshine-v2", familyName = "Moonshine", versionLabel = "Base ZH Quantized", languages = listOf("en", "zh"))
        val m2 = catalogModel("m-a2", "Moonshine Base EN", groupId = "moonshine-v2", familyName = "Moonshine", versionLabel = "Base EN Quantized", languages = listOf("en"))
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
    fun `counts installed siblings even when only one variant remains available`() {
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
        assertFalse(group.isMultiVariant)
        assertEquals(1, group.installedSiblingCount)
    }

    @Test
    fun `aggregates all distinct labels across family variants`() {
        val accurate = catalogModel("w-1", "Model A", groupId = "mixed", familyName = "Mixed", labels = setOf(LocalAsrModelLabel.ACCURATE))
        val lite = catalogModel("w-2", "Model B", groupId = "mixed", familyName = "Mixed", labels = setOf(LocalAsrModelLabel.LITE))

        val group = groupLocalCatalogModels(listOf(accurate, lite)).single()
        assertEquals(setOf(LocalAsrModelLabel.ACCURATE, LocalAsrModelLabel.LITE), group.labels)
    }

    @Test
    fun `resolves dedicated family description for whisper group`() {
        assertEquals(R.string.local_model_desc_whisper, familyDescriptionStringResForKey("whisper"))
        assertNull(familyDescriptionStringResForKey("moonshine-v2"))
    }

    @Test
    fun `formats clean mobile variant labels without redundant quantization tokens`() {
        val ultra = catalogModel("p-ultra", "Parakeet TDT 0.6B Ultra", groupId = "parakeet-tdt", familyName = "Parakeet TDT", versionLabel = "0.6B Ultra Int8")
        val moonJa = catalogModel("m-ja", "Moonshine Base JA", groupId = "moonshine-v2", familyName = "Moonshine", versionLabel = "Base JA Quantized")

        assertEquals("0.6B Ultra", formatVariantRowLabel(ultra, "Parakeet TDT"))
        assertEquals("Base JA", formatVariantRowLabel(moonJa, "Moonshine"))
    }

    @Test
    fun `detects distinct ratings, compares languages as sets, sorts recommended lead, and keeps pinned collapsed variants`() {
        val fast = catalogModel(
            id = "u-240",
            displayName = "Unified 240ms",
            groupId = "unified",
            familyName = "Unified",
            languages = listOf("en", "zh"),
            ratings = LocalAsrModelRatings(accuracy = 4, speed = 5),
        )
        val accurate = catalogModel(
            id = "u-1120",
            displayName = "Unified 1120ms",
            groupId = "unified",
            familyName = "Unified",
            languages = listOf("zh", "en"),
            isRecommended = true,
            ratings = LocalAsrModelRatings(accuracy = 5, speed = 4),
        )

        val group = groupLocalCatalogModels(listOf(fast, accurate)).single()
        assertEquals("u-1120", group.leadModel.id)
        assertFalse(group.hasDistinctVariantLanguages)
        assertTrue(group.hasDistinctVariantRatings)

        val variants = (1..5).map { idx ->
            catalogModel(
                id = "m-$idx",
                displayName = "M $idx",
                groupId = "m",
                familyName = "M",
            )
        }
        val collapsible = groupLocalCatalogModels(variants).single()
        val visible = collapsible.visibleModels(expanded = false, pinnedIds = setOf("m-5"))
        assertEquals(listOf("m-1", "m-2", "m-3", "m-5"), visible.map { it.id })
    }

    @Test
    fun `language search avoids substring false positives and non-asr models return no brand icon`() {
        val french = catalogModel(
            id = "m-fr",
            displayName = "Model FR",
            languages = listOf("fr"),
        )
        val english = catalogModel(
            id = "m-en",
            displayName = "Model EN",
            languages = listOf("en"),
        )
        val matches = filterLocalCatalogModels(
            models = listOf(french, english),
            criteria = LocalModelFilterCriteria(query = "en"),
            locale = java.util.Locale.ENGLISH,
        )
        assertEquals(listOf("m-en"), matches.map { it.id })

        assertEquals(null, resolveModelBrandDrawable("firered-vad", "vad"))
        assertEquals(null, resolveModelBrandDrawable("firered-punc-q8w", "punctuation"))
        assertEquals("ONNX Runtime", engineDisplayLabel("ort"))
    }
}
