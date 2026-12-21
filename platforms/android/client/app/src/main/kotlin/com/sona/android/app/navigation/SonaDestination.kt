package com.sona.android.app.navigation

import androidx.annotation.StringRes
import androidx.compose.ui.graphics.vector.ImageVector
import com.sona.android.app.R
import com.composables.icons.lucide.FolderOpen
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Settings

enum class SonaDestination(
    val route: String,
    @param:StringRes val labelRes: Int,
    val icon: ImageVector,
    val routePattern: String = route,
) {
    LIBRARY("library", R.string.destination_library, Lucide.FolderOpen),
    SETTINGS(
        route = "settings",
        labelRes = R.string.destination_settings,
        icon = Lucide.Settings,
        routePattern = "settings?section={section}",
    ),
    ;

    fun matches(candidateRoute: String?): Boolean =
        candidateRoute?.substringBefore('?')?.let { candidate ->
            candidate == route || candidate.startsWith("$route/")
        } == true
}

internal const val SETTINGS_SECTION_ARGUMENT = "section"
