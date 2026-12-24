package com.sona.android.app.feature.library

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.liquid.LiquidChip
import com.sona.android.app.ui.liquid.SonaSnapSheet
import com.sona.android.app.ui.liquid.SonaTagTone
import com.sona.android.app.ui.liquid.SonaTonalTag
import com.sona.android.application.library.SpeakerChange
import com.sona.android.application.library.SpeakerFilter
import com.sona.android.application.library.SpeakerGroup
import com.sona.android.application.library.SpeakerReview
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.speaker.SPEAKER_PROFILE_SAMPLE_MIN_DURATION_SECONDS

@Composable
internal fun SpeakerReviewSheet(
    panel: SpeakerReviewUiState,
    busy: Boolean,
    canApply: Boolean,
    failed: Boolean,
    onLoad: (SpeakerFilter) -> Unit,
    onChange: (SpeakerChange) -> Unit,
    onPlay: ((Long) -> Unit)?,
    onPause: () -> Unit,
    onDismiss: () -> Unit,
    onDismissEnrollmentError: () -> Unit = {},
    onEnrollVoiceprint: ((segment: TranscriptSegment, existingProfileId: String?, newProfileName: String?) -> Unit)? = null,
) {
    val target = panel.target
    val review = panel.review
    SonaSnapSheet(
        title = stringResource(if (target == null) R.string.speaker_review else R.string.speaker_set),
        trailingAction = {
            if (onPlay != null) IconButton(onClick = onPause) {
                Icon(Icons.Rounded.Pause, stringResource(R.string.playback_pause))
            }
        },
        dismissible = !busy,
        onDismissRequest = onDismiss,
    ) {
        if (failed || panel.failed) {
            Text(stringResource(R.string.history_operation_failed), color = MaterialTheme.colorScheme.error)
            TextButton(onClick = { onLoad(panel.filter) }, enabled = !busy) { Text(stringResource(R.string.action_retry)) }
        }
        if (panel.enrollmentError) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    stringResource(R.string.speaker_enroll_failed),
                    color = MaterialTheme.colorScheme.error,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = onDismissEnrollmentError) {
                    Text(stringResource(R.string.action_dismiss))
                }
            }
        }
        if (review == null) {
            if (!panel.failed) CircularProgressIndicator()
            return@SonaSnapSheet
        }
        if (target == null) {
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                SpeakerFilter.entries.forEach { filter ->
                    LiquidChip(
                        label = stringResource(filter.labelRes()),
                        selected = panel.filter == filter,
                        count = review.counts[filter]?.toLong(),
                        enabled = canApply,
                        onClick = { onLoad(filter) },
                    )
                }
            }
        }
        LazyColumn(
            modifier = Modifier.fillMaxWidth().weight(1f, fill = false),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (target != null) item {
                SegmentSpeakerActions(target, review, canApply, onChange, onEnrollVoiceprint)
            }
            if (target == null && review.groups.isEmpty()) item {
                val empty = review.counts[SpeakerFilter.ALL] == 0
                Text(stringResource(if (empty) R.string.speaker_empty else R.string.speaker_no_match))
            }
            items(review.groups, key = { it.id }) { group ->
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(group.label, style = MaterialTheme.typography.titleMedium)
                            val status = when {
                                group.reviewed -> R.string.speaker_reviewed
                                group.pending -> R.string.speaker_pending
                                else -> R.string.speaker_auto
                            }
                            Text(
                                stringResource(R.string.speaker_stats, group.count, group.duration, stringResource(status)),
                                style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        if (target != null) {
                            TextButton(enabled = canApply, onClick = { onChange(SpeakerChange.JoinGroup(target.id, group.id)) }) {
                                Text(stringResource(R.string.speaker_join))
                            }
                        }
                    }
                    group.previews.take(if (target == null) 3 else 1).forEach { sample ->
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            if (onPlay != null) {
                                IconButton(onClick = { onPlay((sample.startSeconds * 1000).toLong()) }) {
                                    Icon(Icons.Rounded.PlayArrow, stringResource(R.string.segment_play_from_here))
                                }
                            }
                            SonaTonalTag(
                                text = sample.displayStart,
                                tone = SonaTagTone.Neutral,
                                compact = true,
                                tabularNumbers = true,
                            )
                            Text(sample.text, Modifier.padding(start = 8.dp), maxLines = 2, overflow = TextOverflow.Ellipsis)
                        }
                    }
                    if (target == null) GroupSpeakerActions(group, review, canApply, onChange)
                    HorizontalDivider()
                }
            }
        }
    }
}

@Composable
private fun SegmentSpeakerActions(
    target: TranscriptSegment,
    review: SpeakerReview,
    enabled: Boolean,
    onChange: (SpeakerChange) -> Unit,
    onEnrollVoiceprint: ((segment: TranscriptSegment, existingProfileId: String?, newProfileName: String?) -> Unit)? = null,
) {
    var naming by remember { mutableStateOf(false) }
    var enrolling by remember { mutableStateOf(false) }
    Column {
        Text(listOfNotNull(target.speaker?.label, target.text).joinToString(" · "), maxLines = 3, overflow = TextOverflow.Ellipsis)
        FilledTonalButton(enabled = enabled, onClick = { naming = true }) { Text(stringResource(R.string.speaker_create)) }
        SpeakerProfilePicker(review, enabled) { onChange(SpeakerChange.AssignSegmentProfile(target.id, it)) }
        if (onEnrollVoiceprint != null && target.endSeconds > target.startSeconds) {
            TextButton(enabled = enabled, onClick = { enrolling = true }) {
                Text(stringResource(R.string.speaker_enroll_voiceprint))
            }
        }
        if (target.speaker != null || target.speakerAttribution != null) {
            TextButton(enabled = enabled, onClick = { onChange(SpeakerChange.Clear(target.id)) }) {
                Text(stringResource(R.string.speaker_clear))
            }
        }
    }
    if (naming) SpeakerLabelDialog("", { naming = false }) { onChange(SpeakerChange.NewGroup(target.id, it)) }
    if (enrolling && onEnrollVoiceprint != null) {
        EnrollVoiceprintDialog(
            segment = target,
            review = review,
            onDismiss = { enrolling = false },
            onEnroll = { profileId, newName ->
                enrolling = false
                onEnrollVoiceprint(target, profileId, newName)
            },
        )
    }
}

@Composable
private fun EnrollVoiceprintDialog(
    segment: TranscriptSegment,
    review: SpeakerReview,
    onDismiss: () -> Unit,
    onEnroll: (existingProfileId: String?, newProfileName: String?) -> Unit,
) {
    var newName by remember { mutableStateOf("") }
    val duration = (segment.endSeconds - segment.startSeconds).toFloat().coerceAtLeast(0f)
    val isShort = duration < SPEAKER_PROFILE_SAMPLE_MIN_DURATION_SECONDS
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.speaker_enroll_voiceprint)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (isShort) {
                    Text(
                        text = stringResource(R.string.speaker_enroll_short_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                    )
                }
                if (review.profiles.isNotEmpty()) {
                    LazyColumn(Modifier.heightIn(max = 220.dp)) {
                        items(review.profiles, key = { it.id }) { profile ->
                            TextButton(
                                modifier = Modifier.fillMaxWidth(),
                                onClick = { onEnroll(profile.id, null) },
                            ) {
                                Text(profile.name)
                            }
                        }
                    }
                    HorizontalDivider()
                }
                OutlinedTextField(
                    value = newName,
                    onValueChange = { newName = it },
                    singleLine = true,
                    label = { Text(stringResource(R.string.speaker_enroll_new_profile_name)) },
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            TextButton(
                enabled = newName.isNotBlank(),
                onClick = { onEnroll(null, newName.trim()) },
            ) {
                Text(stringResource(R.string.action_save))
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_cancel))
            }
        },
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun GroupSpeakerActions(group: SpeakerGroup, review: SpeakerReview, enabled: Boolean, onChange: (SpeakerChange) -> Unit) {
    var naming by remember { mutableStateOf(false) }
    if (group.state == "suggested") {
        group.suggestions.forEach { suggestion ->
            val profile = review.profiles.find { it.id == suggestion.profileId }
            TextButton(
                enabled = enabled && profile != null,
                onClick = { onChange(SpeakerChange.AssignProfile(group.id, suggestion.profileId)) },
            ) {
                Text(stringResource(R.string.speaker_suggestion, profile?.name ?: suggestion.name, suggestion.displayScore))
            }
        }
    }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        if (!group.reviewed) {
            FilledTonalButton(enabled = enabled, onClick = { onChange(SpeakerChange.Confirm(group.id)) }) {
                Text(stringResource(R.string.speaker_confirm))
            }
        }
        TextButton(enabled = enabled, onClick = { naming = true }) { Text(stringResource(R.string.speaker_label)) }
        SpeakerProfilePicker(review, enabled) { onChange(SpeakerChange.AssignProfile(group.id, it)) }
        if (group.state != "anonymous" || group.label != group.anonymousLabel) {
            TextButton(enabled = enabled, onClick = { onChange(SpeakerChange.Reset(group.id)) }) {
                Text(stringResource(R.string.speaker_reset))
            }
        }
    }
    if (naming) SpeakerLabelDialog(group.label, { naming = false }) { onChange(SpeakerChange.LabelGroup(group.id, it)) }
}

@Composable
private fun SpeakerProfilePicker(review: SpeakerReview, enabled: Boolean, onAssign: (String) -> Unit) {
    if (review.profiles.isEmpty()) return
    var assigning by remember { mutableStateOf(false) }
    TextButton(enabled = enabled, onClick = { assigning = true }) { Text(stringResource(R.string.speaker_assign)) }
    if (assigning) AlertDialog(
        onDismissRequest = { assigning = false },
        title = { Text(stringResource(R.string.speaker_assign)) },
        text = {
            LazyColumn(Modifier.heightIn(max = 360.dp)) {
                items(review.profiles, key = { it.id }) { profile ->
                    TextButton(modifier = Modifier.fillMaxWidth(), enabled = enabled, onClick = {
                        assigning = false
                        onAssign(profile.id)
                    }) { Text(profile.name) }
                }
            }
        },
        confirmButton = { TextButton(onClick = { assigning = false }) { Text(stringResource(R.string.action_cancel)) } },
    )
}

@Composable
private fun SpeakerLabelDialog(initial: String, onDismiss: () -> Unit, onSave: (String) -> Unit) {
    var label by remember { mutableStateOf(initial) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(if (initial.isEmpty()) R.string.speaker_create else R.string.speaker_label)) },
        text = {
            OutlinedTextField(
                value = label, onValueChange = { label = it }, singleLine = true,
                label = { Text(stringResource(R.string.speaker_name)) },
                supportingText = { Text(stringResource(R.string.speaker_local_only)) },
            )
        },
        confirmButton = {
            TextButton(enabled = label.isNotBlank() && label != initial, onClick = { onDismiss(); onSave(label) }) {
                Text(stringResource(R.string.action_save))
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) } },
    )
}

private fun SpeakerFilter.labelRes(): Int = when (this) {
    SpeakerFilter.ALL -> R.string.speaker_all
    SpeakerFilter.PENDING -> R.string.speaker_pending
    SpeakerFilter.SUGGESTED -> R.string.speaker_suggested
    SpeakerFilter.ANONYMOUS -> R.string.speaker_anonymous
    SpeakerFilter.IDENTIFIED -> R.string.speaker_identified
    SpeakerFilter.REVIEWED -> R.string.speaker_reviewed
}
