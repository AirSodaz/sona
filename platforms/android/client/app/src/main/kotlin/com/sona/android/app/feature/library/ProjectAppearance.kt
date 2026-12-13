package com.sona.android.app.feature.library

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.application.library.ProjectRecord

// Stored identifiers match the desktop project picker. Unknown icons and custom colors
// stay untouched when editing a name or description.
private val projectIcons = mapOf(
    "system:folder" to R.string.project_icon_folder,
    "system:mic" to R.string.project_icon_mic,
    "system:file" to R.string.project_icon_file,
    "system:code" to R.string.project_icon_code,
)
private val projectColors = listOf("#F4F3EF", "#1E1E21", "#78716C", "#5B82E8", "#4EC39D", "#E2A03F", "#C96F6B")
private const val DEFAULT_COLOR = "#78716C"

private fun projectTint(value: String): Color {
    val rgb = value.takeIf { it.length == 7 && it.startsWith('#') }?.drop(1)?.toLongOrNull(16)
    return Color(0xff000000L or (rgb ?: DEFAULT_COLOR.drop(1).toLong(16)))
}

@Composable
internal fun ProjectVisual(project: ProjectRecord) {
    if (project.icon.isNotBlank() && !project.icon.startsWith("system:")) {
        Text(project.icon, maxLines = 1, modifier = Modifier.size(20.dp))
    } else {
        ProjectGlyph(project.icon, projectTint(project.color))
    }
}

@Composable
private fun ProjectGlyph(id: String, color: Color) {
    val image = when (id) {
        "system:mic" -> Icons.Rounded.Mic
        "system:file" -> Icons.Rounded.Description
        "system:code" -> Icons.Rounded.Code
        else -> Icons.Rounded.Folder
    }
    Icon(image, null, tint = color, modifier = Modifier.size(20.dp))
}

@Composable
internal fun ProjectAppearancePicker(icon: String, color: String, onIcon: (String) -> Unit, onColor: (String) -> Unit) {
    val outline = MaterialTheme.colorScheme.primary
    Row(Modifier.fillMaxWidth().selectableGroup(), horizontalArrangement = Arrangement.SpaceEvenly) {
        projectIcons.forEach { (id, label) ->
            val selected = id == icon.ifBlank { "system:folder" }
            val name = stringResource(label)
            Box(
                modifier = Modifier.size(44.dp)
                    .selectable(selected, role = Role.RadioButton) { onIcon(id) }
                    .semantics { contentDescription = name }
                    .then(if (selected) Modifier.border(2.dp, outline, CircleShape) else Modifier),
                contentAlignment = Alignment.Center,
            ) { ProjectGlyph(id, MaterialTheme.colorScheme.onSurface) }
        }
    }
    Row(Modifier.fillMaxWidth().selectableGroup(), horizontalArrangement = Arrangement.SpaceEvenly) {
        projectColors.forEach { hex ->
            val selected = hex.equals(color.ifBlank { DEFAULT_COLOR }, ignoreCase = true)
            Box(
                modifier = Modifier.weight(1f).size(44.dp)
                    .selectable(selected, role = Role.RadioButton) { onColor(hex) }
                    .semantics { contentDescription = hex },
                contentAlignment = Alignment.Center,
            ) {
                if (selected) Box(Modifier.size(34.dp).border(2.dp, outline, CircleShape))
                Box(Modifier.size(24.dp).background(projectTint(hex), CircleShape)
                    .border(1.dp, MaterialTheme.colorScheme.outlineVariant, CircleShape))
            }
        }
    }
}
