package com.sona.android.app.feature.settings

import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ChevronDown
import com.composables.icons.lucide.ChevronRight
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Plus
import com.composables.icons.lucide.Trash2
import com.composables.icons.lucide.Upload
import com.sona.android.app.R
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.app.ui.component.SonaSwitch
import com.sona.android.app.ui.component.TwoLineItemDivider
import com.sona.android.app.ui.liquid.LiquidChip
import com.sona.android.app.ui.liquid.SonaConfirmSheet
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.app.ui.liquid.SonaTagTone
import com.sona.android.app.ui.liquid.SonaTonalTag
import com.sona.android.application.library.ProjectRecord
import com.sona.android.application.speaker.SPEAKER_PROFILE_SAMPLE_MIN_DURATION_SECONDS
import com.sona.android.application.speaker.SpeakerProfileReadiness
import com.sona.android.application.speaker.SpeakerProfileRecord
import java.util.Locale

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun SpeakerProfilesSection(
    profiles: List<SpeakerProfileRecord>,
    projects: List<ProjectRecord>,
    busy: Boolean,
    onCreateProfile: (name: String, scope: String, projectIds: List<String>) -> Unit,
    onToggleProfileEnabled: (profileId: String, enabled: Boolean) -> Unit,
    onUpdateProfileScope: (profileId: String, scope: String, projectIds: List<String>) -> Unit,
    onDeleteProfile: (profileId: String) -> Unit,
    onImportSample: (profileId: String, uri: String, displayName: String?) -> Unit,
    onDeleteSample: (profileId: String, sampleId: String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    var searchQuery by remember { mutableStateOf("") }
    var scopeFilter by remember { mutableStateOf("all") }
    var expandedIds by remember { mutableStateOf<Set<String>>(emptySet()) }
    var createOpen by remember { mutableStateOf(false) }
    var editingScopeProfile by remember { mutableStateOf<SpeakerProfileRecord?>(null) }
    var pendingDeleteProfile by remember { mutableStateOf<SpeakerProfileRecord?>(null) }
    var pendingImportProfileId by rememberSaveable { mutableStateOf<String?>(null) }

    val audioPickerLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri: Uri? ->
        val profileId = pendingImportProfileId
        pendingImportProfileId = null
        if (uri != null && profileId != null) {
            val name = runCatching {
                context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                    ?.use { cursor ->
                        if (cursor.moveToFirst()) cursor.getString(0) else null
                    }
            }.getOrNull()
            onImportSample(profileId, uri.toString(), name)
        }
    }

    val filtered = remember(profiles, scopeFilter, searchQuery) {
        profiles.filter { profile ->
            val scopeOk = when (scopeFilter) {
                "all" -> true
                "global" -> profile.scope != "project"
                else -> profile.scope == "project" && scopeFilter in profile.projectIds
            }
            val queryOk = searchQuery.isBlank() ||
                profile.name.contains(searchQuery.trim(), ignoreCase = true)
            scopeOk && queryOk
        }
    }

    val projectNamesById = remember(projects) { projects.associate { it.id to it.name } }

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedTextField(
                value = searchQuery,
                onValueChange = { searchQuery = it },
                singleLine = true,
                placeholder = { Text(stringResource(R.string.speaker_profiles_search_hint)) },
                modifier = Modifier.weight(1f),
            )
            FilledTonalButton(
                enabled = !busy,
                onClick = { createOpen = true },
            ) {
                Icon(Lucide.Plus, contentDescription = null, modifier = Modifier.size(16.dp))
                Spacer(Modifier.width(4.dp))
                Text(stringResource(R.string.action_add))
            }
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            LiquidChip(
                label = stringResource(R.string.speaker_all),
                selected = scopeFilter == "all",
                onClick = { scopeFilter = "all" },
                role = Role.RadioButton,
            )
            LiquidChip(
                label = stringResource(R.string.speaker_scope_global),
                selected = scopeFilter == "global",
                onClick = { scopeFilter = "global" },
                role = Role.RadioButton,
            )
            projects.forEach { project ->
                LiquidChip(
                    label = project.name,
                    selected = scopeFilter == project.id,
                    onClick = { scopeFilter = project.id },
                    role = Role.RadioButton,
                )
            }
        }

        if (filtered.isEmpty()) {
            InsetGroupedCard {
                Text(
                    text = stringResource(R.string.speaker_profiles_empty),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(16.dp),
                )
            }
        } else {
            filtered.forEach { profile ->
                val expanded = profile.id in expandedIds
                InsetGroupedCard {
                    Column(modifier = Modifier.fillMaxWidth()) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable {
                                    expandedIds = if (expanded) expandedIds - profile.id else expandedIds + profile.id
                                }
                                .padding(horizontal = 16.dp, vertical = 12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(
                                imageVector = if (expanded) Lucide.ChevronDown else Lucide.ChevronRight,
                                contentDescription = null,
                                modifier = Modifier.size(18.dp),
                            )
                            Column(
                                modifier = Modifier.weight(1f),
                                verticalArrangement = Arrangement.spacedBy(4.dp),
                            ) {
                                FlowRow(
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    verticalArrangement = Arrangement.spacedBy(4.dp),
                                ) {
                                    Text(
                                        text = profile.name,
                                        style = MaterialTheme.typography.titleSmall,
                                        fontWeight = FontWeight.Medium,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    val (readinessRes, tone) = when (profile.readiness) {
                                        SpeakerProfileReadiness.READY -> R.string.speaker_readiness_ready to SonaTagTone.Secondary
                                        SpeakerProfileReadiness.LIMITED -> R.string.speaker_readiness_limited to SonaTagTone.Primary
                                        SpeakerProfileReadiness.NOT_READY -> R.string.speaker_readiness_not_ready to SonaTagTone.Neutral
                                    }
                                    SonaTonalTag(
                                        text = stringResource(readinessRes),
                                        tone = tone,
                                        compact = true,
                                    )
                                }
                                val scopeSummary = if (profile.scope == "project" && profile.projectIds.isNotEmpty()) {
                                    profile.projectIds.mapNotNull { projectNamesById[it] }.joinToString(", ")
                                        .ifBlank { stringResource(R.string.speaker_scope_project) }
                                } else {
                                    stringResource(R.string.speaker_scope_global)
                                }
                                Text(
                                    text = "$scopeSummary · ${pluralStringResource(R.plurals.speaker_profiles_samples_summary, profile.samples.size, profile.samples.size, formatDuration(profile.usableDurationSeconds))}",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            SonaSwitch(
                                checked = profile.enabled,
                                onCheckedChange = { onToggleProfileEnabled(profile.id, it) },
                                enabled = !busy,
                            )
                        }

                        if (expanded) {
                            TwoLineItemDivider()
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(horizontal = 16.dp, vertical = 10.dp),
                                verticalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                if (profile.samples.isEmpty()) {
                                    Text(
                                        text = stringResource(R.string.speaker_profiles_no_samples),
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                } else {
                                    profile.samples.forEach { sample ->
                                        val isShort = sample.durationSeconds < SPEAKER_PROFILE_SAMPLE_MIN_DURATION_SECONDS
                                        Surface(
                                            shape = RoundedCornerShape(10.dp),
                                            color = MaterialTheme.colorScheme.surfaceContainerLow,
                                            modifier = Modifier.fillMaxWidth(),
                                        ) {
                                            Row(
                                                modifier = Modifier
                                                    .fillMaxWidth()
                                                    .padding(horizontal = 12.dp, vertical = 8.dp),
                                                verticalAlignment = Alignment.CenterVertically,
                                            ) {
                                                Column(modifier = Modifier.weight(1f)) {
                                                    Text(
                                                        text = sample.sourceName,
                                                        style = MaterialTheme.typography.bodyMedium,
                                                        maxLines = 1,
                                                        overflow = TextOverflow.Ellipsis,
                                                    )
                                                    val durText = formatDuration(sample.durationSeconds)
                                                    Text(
                                                        text = if (isShort) {
                                                            "$durText · ${stringResource(R.string.speaker_sample_too_short)}"
                                                        } else {
                                                            durText
                                                        },
                                                        style = MaterialTheme.typography.labelSmall,
                                                        color = if (isShort) {
                                                            MaterialTheme.colorScheme.error
                                                        } else {
                                                            MaterialTheme.colorScheme.onSurfaceVariant
                                                        },
                                                    )
                                                }
                                                IconButton(
                                                    enabled = !busy,
                                                    onClick = { onDeleteSample(profile.id, sample.id) },
                                                ) {
                                                    Icon(
                                                        Lucide.Trash2,
                                                        contentDescription = stringResource(R.string.action_delete),
                                                        tint = MaterialTheme.colorScheme.error,
                                                        modifier = Modifier.size(18.dp),
                                                    )
                                                }
                                            }
                                        }
                                    }
                                }

                                FlowRow(
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                    verticalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    OutlinedButton(
                                        enabled = !busy,
                                        onClick = {
                                            pendingImportProfileId = profile.id
                                            audioPickerLauncher.launch(arrayOf("audio/*"))
                                        },
                                    ) {
                                        Icon(Lucide.Upload, contentDescription = null, modifier = Modifier.size(16.dp))
                                        Spacer(Modifier.width(6.dp))
                                        Text(stringResource(R.string.speaker_profiles_import_sample))
                                    }
                                    TextButton(
                                        enabled = !busy,
                                        onClick = { editingScopeProfile = profile },
                                    ) {
                                        Text(stringResource(R.string.speaker_scope_edit))
                                    }
                                    TextButton(
                                        enabled = !busy,
                                        onClick = { pendingDeleteProfile = profile },
                                    ) {
                                        Text(
                                            stringResource(R.string.action_delete),
                                            color = MaterialTheme.colorScheme.error,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if (createOpen) {
        SpeakerProfileCreateSheet(
            projects = projects,
            onConfirm = { name, scope, projectIds ->
                createOpen = false
                onCreateProfile(name, scope, projectIds)
            },
            onDismiss = { createOpen = false },
        )
    }

    editingScopeProfile?.let { profile ->
        SpeakerProfileScopeSheet(
            initialScope = profile.scope,
            initialProjectIds = profile.projectIds,
            projects = projects,
            onConfirm = { scope, projectIds ->
                editingScopeProfile = null
                onUpdateProfileScope(profile.id, scope, projectIds)
            },
            onDismiss = { editingScopeProfile = null },
        )
    }

    pendingDeleteProfile?.let { profile ->
        SonaConfirmSheet(
            title = stringResource(R.string.speaker_profile_delete_title),
            message = stringResource(R.string.speaker_profile_delete_body, profile.name),
            confirmText = stringResource(R.string.action_delete),
            destructive = true,
            onConfirm = {
                pendingDeleteProfile = null
                onDeleteProfile(profile.id)
            },
            onDismiss = { pendingDeleteProfile = null },
        )
    }
}

@Composable
private fun SpeakerProfileCreateSheet(
    projects: List<ProjectRecord>,
    onConfirm: (String, String, List<String>) -> Unit,
    onDismiss: () -> Unit,
) {
    var name by remember { mutableStateOf("") }
    var scope by remember { mutableStateOf("global") }
    var selectedProjectIds by remember { mutableStateOf<Set<String>>(emptySet()) }

    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = stringResource(R.string.speaker_profile_create_title),
        footer = {
            Button(
                enabled = name.isNotBlank() && (scope == "global" || selectedProjectIds.isNotEmpty()),
                onClick = {
                    onConfirm(
                        name.trim(),
                        scope,
                        if (scope == "project") selectedProjectIds.toList() else emptyList(),
                    )
                },
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(R.string.action_save))
            }
        },
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            OutlinedTextField(
                value = name,
                onValueChange = { name = it },
                singleLine = true,
                label = { Text(stringResource(R.string.speaker_name)) },
                modifier = Modifier.fillMaxWidth(),
            )
            ScopeSelector(
                scope = scope,
                selectedProjectIds = selectedProjectIds,
                projects = projects,
                onScopeChange = { scope = it },
                onToggleProject = { id ->
                    selectedProjectIds = if (id in selectedProjectIds) selectedProjectIds - id else selectedProjectIds + id
                },
            )
        }
    }
}

@Composable
private fun SpeakerProfileScopeSheet(
    initialScope: String,
    initialProjectIds: List<String>,
    projects: List<ProjectRecord>,
    onConfirm: (String, List<String>) -> Unit,
    onDismiss: () -> Unit,
) {
    var scope by remember { mutableStateOf(if (initialScope == "project") "project" else "global") }
    var selectedProjectIds by remember { mutableStateOf(initialProjectIds.toSet()) }

    SonaSnapSheet(
        onDismissRequest = onDismiss,
        title = stringResource(R.string.speaker_scope_edit),
        footer = {
            Button(
                enabled = scope == "global" || selectedProjectIds.isNotEmpty(),
                onClick = {
                    onConfirm(
                        scope,
                        if (scope == "project") selectedProjectIds.toList() else emptyList(),
                    )
                },
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(R.string.action_save))
            }
        },
    ) {
        ScopeSelector(
            scope = scope,
            selectedProjectIds = selectedProjectIds,
            projects = projects,
            onScopeChange = { scope = it },
            onToggleProject = { id ->
                selectedProjectIds = if (id in selectedProjectIds) selectedProjectIds - id else selectedProjectIds + id
            },
        )
    }
}

@Composable
private fun ScopeSelector(
    scope: String,
    selectedProjectIds: Set<String>,
    projects: List<ProjectRecord>,
    onScopeChange: (String) -> Unit,
    onToggleProject: (String) -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            LiquidChip(
                label = stringResource(R.string.speaker_scope_global),
                selected = scope != "project",
                onClick = { onScopeChange("global") },
                role = Role.RadioButton,
            )
            LiquidChip(
                label = stringResource(R.string.speaker_scope_project),
                selected = scope == "project",
                onClick = { onScopeChange("project") },
                role = Role.RadioButton,
            )
        }
        if (scope == "project") {
            if (projects.isEmpty()) {
                Text(
                    text = stringResource(R.string.speaker_scope_no_projects),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            } else {
                projects.forEach { project ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { onToggleProject(project.id) },
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Checkbox(
                            checked = project.id in selectedProjectIds,
                            onCheckedChange = { onToggleProject(project.id) },
                        )
                        Text(project.name, style = MaterialTheme.typography.bodyMedium)
                    }
                }
            }
        }
    }
}

private fun formatDuration(seconds: Float): String {
    if (!seconds.isFinite() || seconds <= 0f) return "0.0s"
    return if (seconds >= 60f) {
        val minutes = (seconds / 60f).toInt()
        val remain = seconds - minutes * 60f
        String.format(Locale.US, "%dm %.1fs", minutes, remain)
    } else {
        String.format(Locale.US, "%.1fs", seconds)
    }
}
