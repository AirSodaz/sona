package com.sona.android.app.feature.settings.sync

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.sona.android.app.R
import com.sona.android.app.ui.component.InsetGroupedCard
import com.sona.android.application.sync.SyncConflict
import com.sona.android.application.sync.SyncConflictDetail
import com.sona.android.application.sync.SyncConflictResolution

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun SyncConflictCenterSection(
    conflicts: List<SyncConflict>,
    conflictDetail: SyncConflictDetail?,
    busy: Boolean,
    onLoadConflict: (String) -> Unit,
    onResolveConflict: (String, SyncConflictResolution) -> Unit,
) {
    var expanded by remember(conflicts.size) { mutableStateOf(conflicts.isNotEmpty()) }

    InsetGroupedCard(modifier = Modifier.fillMaxWidth()) {
        Column(modifier = Modifier.padding(16.dp)) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable { expanded = !expanded },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    Icon(
                        imageVector = if (conflicts.isEmpty()) Icons.Rounded.CheckCircle else Icons.Rounded.WarningAmber,
                        contentDescription = null,
                        tint = if (conflicts.isEmpty()) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.tertiary,
                        modifier = Modifier.size(20.dp),
                    )
                    Column {
                        Text(
                            text = stringResource(R.string.sync_conflict_center_title, conflicts.size),
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.SemiBold,
                        )
                        Text(
                            text = stringResource(R.string.sync_conflict_center_hint),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Icon(
                    imageVector = if (expanded) Icons.Rounded.KeyboardArrowUp else Icons.Rounded.KeyboardArrowDown,
                    contentDescription = null,
                )
            }

            if (expanded) {
                Spacer(modifier = Modifier.height(12.dp))
                HorizontalDivider()
                Spacer(modifier = Modifier.height(12.dp))

                if (conflicts.isEmpty()) {
                    Text(
                        text = stringResource(R.string.sync_no_conflicts),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                } else {
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        conflicts.forEach { conflict ->
                            Surface(
                                shape = RoundedCornerShape(14.dp),
                                color = MaterialTheme.colorScheme.surfaceContainerHigh,
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                Column(
                                    modifier = Modifier.padding(12.dp),
                                    verticalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text(
                                            text = "${conflict.entityKind} · ${conflict.field ?: conflict.kind}",
                                            style = MaterialTheme.typography.titleSmall,
                                            fontWeight = FontWeight.Medium,
                                            modifier = Modifier.weight(1f),
                                        )
                                        TextButton(
                                            onClick = { onLoadConflict(conflict.id) },
                                            enabled = !busy,
                                        ) {
                                            Text(stringResource(R.string.sync_inspect_conflict))
                                        }
                                    }

                                    conflictDetail?.takeIf { it.summary.id == conflict.id }?.let { detail ->
                                        Text(
                                            text = stringResource(
                                                R.string.sync_conflict_current_detail,
                                                detail.current.kind,
                                                detail.current.sourceDeviceId,
                                            ),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                        Text(
                                            text = stringResource(
                                                R.string.sync_conflict_remote_detail,
                                                detail.conflicting.kind,
                                                detail.conflicting.sourceDeviceId,
                                            ),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }

                                    FlowRow(
                                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                                        verticalArrangement = Arrangement.spacedBy(6.dp),
                                    ) {
                                        OutlinedButton(
                                            onClick = { onResolveConflict(conflict.id, SyncConflictResolution.KEEP_CURRENT) },
                                            enabled = !busy,
                                        ) {
                                            Text(stringResource(R.string.sync_keep_current))
                                        }
                                        OutlinedButton(
                                            onClick = { onResolveConflict(conflict.id, SyncConflictResolution.USE_CONFLICTING) },
                                            enabled = !busy,
                                        ) {
                                            Text(stringResource(R.string.sync_use_remote))
                                        }
                                        if (conflict.entityKind.equals("HISTORY_TRANSCRIPT", ignoreCase = true)) {
                                            OutlinedButton(
                                                onClick = { onResolveConflict(conflict.id, SyncConflictResolution.KEEP_BOTH) },
                                                enabled = !busy,
                                            ) {
                                                Text(stringResource(R.string.sync_keep_both))
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
