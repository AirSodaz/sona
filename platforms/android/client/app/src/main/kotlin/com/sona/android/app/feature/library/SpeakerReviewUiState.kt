package com.sona.android.app.feature.library

import com.sona.android.application.library.SpeakerChange
import com.sona.android.application.library.SpeakerFilter
import com.sona.android.application.library.SpeakerReview
import com.sona.android.application.recording.TranscriptSegment

data class SpeakerReviewUiState(
    val detail: LibraryDetailUiState.Ready,
    val target: TranscriptSegment?,
    val filter: SpeakerFilter,
    val review: SpeakerReview? = null,
    val failed: Boolean = false,
    val enrollmentError: Boolean = false,
) {
    fun accepts(change: SpeakerChange): Boolean {
        val snapshot = review ?: return false
        return when (change) {
            is SpeakerChange.Segment -> target?.id == change.segmentId &&
                (change !is SpeakerChange.AssignSegmentProfile || snapshot.profiles.any { it.id == change.profileId }) &&
                (change !is SpeakerChange.JoinGroup || snapshot.groups.any { it.id == change.groupId })
            is SpeakerChange.Group -> target == null && snapshot.groups.any { it.id == change.groupId } &&
                (change !is SpeakerChange.AssignProfile || snapshot.profiles.any { it.id == change.profileId })
        }
    }
}
