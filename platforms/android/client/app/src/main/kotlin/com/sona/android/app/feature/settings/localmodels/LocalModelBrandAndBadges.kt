package com.sona.android.app.feature.settings.localmodels

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.liquid.SonaTonalTag
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.LocalAsrCatalogModel
import com.sona.android.application.recording.LocalAsrDownloadErrorKind
import com.sona.android.application.recording.LocalAsrDownloadStage
import com.sona.android.application.recording.LocalAsrModelLabel
import com.sona.android.application.recording.LocalAsrModelRatings
import java.util.Locale
import com.composables.icons.lucide.AudioLines
import com.composables.icons.lucide.Lucide

internal const val DEFAULT_VAD_COMPANION_ID = "firered-vad"
internal const val DEFAULT_PUNCTUATION_COMPANION_ID = "firered-punc-q8w"

@DrawableRes
internal fun resolveModelBrandDrawable(
    id: String,
    modelType: String,
    groupId: String? = null,
    displayName: String = "",
): Int? {
    val normalizedType = modelType.lowercase(Locale.ROOT)
    if (
        normalizedType in setOf(
            "punctuation",
            "vad",
            "itn",
            "speaker-segmentation",
            "speaker-embedding",
            "onnx-nmt",
            "alignment",
        )
    ) {
        return null
    }
    val token = "${groupId.orEmpty()} $id $modelType $displayName".lowercase(Locale.ROOT)
    if (
        normalizedType.isBlank() &&
        !token.contains("asr") &&
        !token.contains("zipformer") &&
        (token.contains("vad") || token.contains("punc"))
    ) {
        return null
    }
    return when {
        token.contains("rumble") -> R.drawable.ic_model_rumble
        token.contains("haas") -> R.drawable.ic_model_haas
        token.contains("qwen") || token.contains("sense-voice") || token.contains("sensevoice") ->
            R.drawable.ic_model_sensevoice
        token.contains("fire-red") || token.contains("firered") -> R.drawable.ic_model_firered
        token.contains("whisper") -> R.drawable.ic_model_whisper
        token.contains("moonshine") -> R.drawable.ic_model_moonshine
        token.contains("paraformer") || token.contains("funasr") -> R.drawable.ic_model_funasr
        token.contains("dolphin") -> R.drawable.ic_model_dolphin
        token.contains("parakeet") || token.contains("nemo") || token.contains("canary") ->
            R.drawable.ic_model_nvidia
        token.contains("zipformer") || token.contains("x-asr") -> R.drawable.ic_model_zipformer
        token.contains("omnilingual") -> R.drawable.ic_model_meta
        else -> null
    }
}

@Composable
internal fun ModelBrandLogo(
    id: String,
    modelType: String,
    modifier: Modifier = Modifier,
    groupId: String? = null,
    displayName: String = "",
    size: Dp = 38.dp,
) {
    val resId = resolveModelBrandDrawable(id, modelType, groupId, displayName)
    Surface(
        modifier = modifier.size(size),
        shape = RoundedCornerShape(12.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
    ) {
        if (resId != null) {
            Image(
                painter = painterResource(resId),
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier
                    .size(size)
                    .clip(RoundedCornerShape(12.dp)),
            )
        } else {
            Box(contentAlignment = Alignment.Center) {
                Icon(
                    imageVector = Lucide.AudioLines,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(size * 0.52f),
                )
            }
        }
    }
}

@Composable
internal fun ModelRatingMeters(
    ratings: LocalAsrModelRatings?,
    modifier: Modifier = Modifier,
    compact: Boolean = false,
) {
    val accuracy = ratings?.accuracy?.takeIf { it in 1..5 }
    val speed = ratings?.speed?.takeIf { it in 1..5 }
    if (accuracy == null && speed == null) return

    Row(
        modifier = modifier,
        horizontalArrangement = Arrangement.spacedBy(if (compact) 8.dp else 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (accuracy != null) {
            RatingDotsItem(
                label = stringResource(R.string.local_model_rating_accuracy),
                value = accuracy,
                dotSize = if (compact) 5.dp else 6.dp,
            )
        }
        if (speed != null) {
            RatingDotsItem(
                label = stringResource(R.string.local_model_rating_speed),
                value = speed,
                dotSize = if (compact) 5.dp else 6.dp,
            )
        }
    }
}

@Composable
private fun RatingDotsItem(
    label: String,
    value: Int,
    dotSize: Dp,
) {
    val a11y = stringResource(R.string.local_model_rating_a11y, label, value)
    val filledColor = MaterialTheme.colorScheme.primary
    val emptyColor = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.55f)
    Row(
        modifier = Modifier.semantics(mergeDescendants = true) {
            contentDescription = a11y
        },
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Row(
            horizontalArrangement = Arrangement.spacedBy(2.5.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            for (level in 1..5) {
                Box(
                    modifier = Modifier
                        .size(dotSize)
                        .clip(CircleShape)
                        .background(if (level <= value) filledColor else emptyColor),
                )
            }
        }
    }
}

@Composable
internal fun LanguageIsoBadges(
    languages: List<String>,
    modifier: Modifier = Modifier,
    maxVisible: Int = 3,
) {
    if (languages.isEmpty()) return
    val visible = languages.take(maxVisible)
    val overflow = languages.size - visible.size
    Row(
        modifier = modifier,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        visible.forEach { code ->
            CompactMetaTag(
                text = code.uppercase(Locale.ROOT),
                containerColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (overflow > 0) {
            CompactMetaTag(
                text = "+$overflow",
                containerColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
internal fun ModelCapabilityTags(
    supportedModes: Set<AsrMode>,
    modifier: Modifier = Modifier,
) {
    if (supportedModes.isEmpty()) return
    Row(
        modifier = modifier,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (AsrMode.STREAMING in supportedModes) {
            CompactMetaTag(
                text = stringResource(R.string.local_model_mode_streaming),
                containerColor = MaterialTheme.colorScheme.secondaryContainer,
                contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
            )
        }
        if (AsrMode.BATCH in supportedModes) {
            CompactMetaTag(
                text = stringResource(R.string.local_model_mode_batch),
                containerColor = MaterialTheme.colorScheme.tertiaryContainer,
                contentColor = MaterialTheme.colorScheme.onTertiaryContainer,
            )
        }
    }
}

@Composable
internal fun CompactMetaTag(
    text: String,
    containerColor: Color,
    contentColor: Color,
    modifier: Modifier = Modifier,
) {
    SonaTonalTag(
        text = text,
        containerColor = containerColor,
        contentColor = contentColor,
        compact = true,
        modifier = modifier,
    )
}

internal fun engineDisplayLabel(engine: String): String = when (engine.lowercase(Locale.ROOT)) {
    "sherpa-onnx" -> "ONNX"
    "llama-cpp" -> "GGUF"
    "onnx-nmt" -> "NMT"
    "ort" -> "ONNX Runtime"
    else -> engine.uppercase(Locale.ROOT)
}

@StringRes
internal fun modelLabelStringRes(label: LocalAsrModelLabel): Int = when (label) {
    LocalAsrModelLabel.ACCURATE -> R.string.local_model_tag_accurate
    LocalAsrModelLabel.LITE -> R.string.local_model_tag_lite
}

@StringRes
internal fun descriptionStringResForKey(descriptionKey: String): Int? = when (descriptionKey.trim()) {
    "settings.descriptions.sensevoice" -> R.string.local_model_desc_sensevoice
    "settings.descriptions.moonshine" -> R.string.local_model_desc_moonshine
    "settings.descriptions.paraformer" -> R.string.local_model_desc_paraformer
    "settings.descriptions.dolphin" -> R.string.local_model_desc_dolphin
    "settings.descriptions.parakeet_tdt" -> R.string.local_model_desc_parakeet_tdt
    "settings.descriptions.parakeet_unified" -> R.string.local_model_desc_parakeet_unified
    "settings.descriptions.qwen3_asr" -> R.string.local_model_desc_qwen3_asr
    "settings.descriptions.funasr_nano" -> R.string.local_model_desc_funasr_nano
    "settings.descriptions.x_asr" -> R.string.local_model_desc_x_asr
    "settings.descriptions.omnilingual_asr" -> R.string.local_model_desc_omnilingual_asr
    "settings.descriptions.canary" -> R.string.local_model_desc_canary
    "settings.descriptions.firered_asr" -> R.string.local_model_desc_firered_asr
    "settings.descriptions.rumble_2_flash" -> R.string.local_model_desc_rumble_2_flash
    "settings.descriptions.haas_ja" -> R.string.local_model_desc_haas_ja
    "settings.descriptions.whisper_turbo" -> R.string.local_model_desc_whisper_turbo
    "settings.descriptions.whisper_medium_aishell" -> R.string.local_model_desc_whisper_medium_aishell
    else -> null
}

@StringRes
internal fun familyDescriptionStringResForKey(groupKey: String): Int? = when (groupKey.trim()) {
    "whisper" -> R.string.local_model_desc_whisper
    else -> null
}

@Composable
internal fun resolveLocalizedModelDescription(model: LocalAsrCatalogModel?): String? {
    if (model == null) return null
    val resId = descriptionStringResForKey(model.descriptionKey)
    return if (resId != null) {
        stringResource(resId)
    } else {
        model.fallbackDescription?.takeIf { it.isNotBlank() }
    }
}

@Composable
internal fun resolveLocalizedFamilyDescription(group: LocalModelFamilyGroup): String? {
    if (group.isMultiVariant) {
        familyDescriptionStringResForKey(group.key)?.let { return stringResource(it) }
    }
    return resolveLocalizedModelDescription(group.leadModel)
}

@Composable
internal fun resolveDownloadErrorText(failure: ModelDownloadFailure): String = when (failure.kind) {
    LocalAsrDownloadErrorKind.NETWORK -> stringResource(R.string.local_model_error_network)
    LocalAsrDownloadErrorKind.INSUFFICIENT_STORAGE -> stringResource(R.string.local_model_error_storage)
    LocalAsrDownloadErrorKind.HASH_MISMATCH -> stringResource(R.string.local_model_error_hash)
    LocalAsrDownloadErrorKind.METERED_BLOCKED -> stringResource(R.string.local_model_error_metered)
    LocalAsrDownloadErrorKind.DEVICE_UNSUPPORTED -> stringResource(R.string.local_model_error_unsupported)
    LocalAsrDownloadErrorKind.FILESYSTEM -> stringResource(R.string.local_model_error_filesystem)
    LocalAsrDownloadErrorKind.CANCELLED -> stringResource(R.string.local_model_status_paused)
    LocalAsrDownloadErrorKind.UNKNOWN -> failure.message.ifBlank {
        stringResource(R.string.local_model_operation_failed)
    }
}

@Composable
internal fun resolveDownloadStageText(
    componentKind: DownloadComponentKind,
    stage: LocalAsrDownloadStage?,
): String = when {
    componentKind == DownloadComponentKind.VAD && stage == LocalAsrDownloadStage.DOWNLOADING ->
        stringResource(R.string.local_model_stage_companion_vad)
    componentKind == DownloadComponentKind.PUNCTUATION && stage == LocalAsrDownloadStage.DOWNLOADING ->
        stringResource(R.string.local_model_stage_companion_punct)
    stage == LocalAsrDownloadStage.VERIFYING -> stringResource(R.string.local_model_verifying)
    stage == LocalAsrDownloadStage.INSTALLING -> stringResource(R.string.local_model_installing)
    else -> stringResource(R.string.local_model_downloading)
}

@Composable
internal fun formatEtaLabel(etaSeconds: Long): String {
    if (etaSeconds <= 0L) return ""
    return when {
        etaSeconds < 60L -> stringResource(R.string.local_model_eta_seconds, etaSeconds.toInt())
        etaSeconds < 3600L -> {
            val mins = (etaSeconds / 60L).toInt()
            val secs = (etaSeconds % 60L).toInt()
            if (secs == 0) {
                stringResource(R.string.local_model_eta_minutes, mins)
            } else {
                stringResource(R.string.local_model_eta_minutes_seconds, mins, secs)
            }
        }
        else -> {
            val hours = (etaSeconds / 3600L).toInt()
            val mins = ((etaSeconds % 3600L) / 60L).toInt()
            stringResource(R.string.local_model_eta_hours_minutes, hours, mins)
        }
    }
}

internal fun formatLocalModelBytes(bytes: Long): String {
    if (bytes <= 0L) return "--"
    val gib = bytes.toDouble() / (1_024.0 * 1_024.0 * 1_024.0)
    return if (gib >= 1.0) {
        String.format(Locale.getDefault(), "%.2f GB", gib)
    } else {
        String.format(Locale.getDefault(), "%.0f MB", bytes.toDouble() / (1_024.0 * 1_024.0))
    }
}
