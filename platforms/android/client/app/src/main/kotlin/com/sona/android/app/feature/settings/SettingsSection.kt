package com.sona.android.app.feature.settings

import androidx.annotation.StringRes
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.AutoStories
import androidx.compose.material.icons.rounded.Cloud
import androidx.compose.material.icons.rounded.CloudSync
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Language
import androidx.compose.material.icons.rounded.Memory
import androidx.compose.material.icons.rounded.MonitorHeart
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.Public
import androidx.compose.material.icons.rounded.Storage
import androidx.compose.ui.graphics.vector.ImageVector
import com.sona.android.app.R

internal enum class SettingsCategory(
    @param:StringRes val labelRes: Int,
) {
    APPEARANCE_AND_LANGUAGE(R.string.settings_category_appearance_language),
    SPEECH_AND_AI(R.string.settings_category_speech_ai),
    DATA_AND_SYNC(R.string.settings_category_data_sync),
    APP_AND_SUPPORT(R.string.settings_category_app_support),
}

internal enum class SettingsSection(
    val route: String,
    @param:StringRes val labelRes: Int,
    val icon: ImageVector,
    val category: SettingsCategory,
) {
    APPEARANCE(
        route = "appearance",
        labelRes = R.string.appearance_heading,
        icon = Icons.Rounded.Palette,
        category = SettingsCategory.APPEARANCE_AND_LANGUAGE,
    ),
    LOCAL_MODELS(
        route = "local-models",
        labelRes = R.string.settings_local_models_heading,
        icon = Icons.Rounded.Memory,
        category = SettingsCategory.SPEECH_AND_AI,
    ),
    ONLINE_MODELS(
        route = "online-models",
        labelRes = R.string.settings_online_models_heading,
        icon = Icons.Rounded.Cloud,
        category = SettingsCategory.SPEECH_AND_AI,
    ),
    LLM(
        route = "llm",
        labelRes = R.string.settings_llm_heading,
        icon = Icons.Rounded.AutoAwesome,
        category = SettingsCategory.SPEECH_AND_AI,
    ),
    VOCABULARY(
        route = "vocabulary",
        labelRes = R.string.settings_vocabulary_heading,
        icon = Icons.Rounded.AutoStories,
        category = SettingsCategory.SPEECH_AND_AI,
    ),
    SYNC(
        route = "sync",
        labelRes = R.string.settings_sync_heading,
        icon = Icons.Rounded.CloudSync,
        category = SettingsCategory.DATA_AND_SYNC,
    ),
    STORAGE(
        route = "storage",
        labelRes = R.string.settings_storage_heading,
        icon = Icons.Rounded.Storage,
        category = SettingsCategory.DATA_AND_SYNC,
    ),
    NETWORK(
        route = "network",
        labelRes = R.string.settings_network_heading,
        icon = Icons.Rounded.Public,
        category = SettingsCategory.APP_AND_SUPPORT,
    ),
    DIAGNOSTICS_LOGS(
        route = "diagnostics-logs",
        labelRes = R.string.settings_diagnostics_heading,
        icon = Icons.Rounded.MonitorHeart,
        category = SettingsCategory.APP_AND_SUPPORT,
    ),
    ABOUT(
        route = "about",
        labelRes = R.string.about_heading,
        icon = Icons.Rounded.Info,
        category = SettingsCategory.APP_AND_SUPPORT,
    ),
    ;

    companion object {
        fun fromRoute(route: String?): SettingsSection? = when (route) {
            "recognition" -> ONLINE_MODELS
            "general-diagnostics" -> DIAGNOSTICS_LOGS
            "updates-downloads" -> NETWORK
            else -> entries.firstOrNull { it.route == route }
        }
    }
}
