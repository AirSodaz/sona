package com.sona.android.application.library

import com.sona.android.application.recording.TranscriptSegment

enum class SpeakerFilter { ALL, PENDING, SUGGESTED, ANONYMOUS, IDENTIFIED, REVIEWED }

data class SpeakerProfileChoice(val id: String, val name: String)
data class SpeakerSuggestion(val profileId: String, val name: String, val displayScore: String)
data class SpeakerPreview(val id: String, val text: String, val startSeconds: Double, val displayStart: String)

data class SpeakerGroup(
    val id: String,
    val label: String,
    val anonymousLabel: String,
    val state: String,
    val reviewed: Boolean,
    val pending: Boolean,
    val count: Int,
    val duration: String,
    val previews: List<SpeakerPreview>,
    val suggestions: List<SpeakerSuggestion>,
)

data class SpeakerReview(
    val groups: List<SpeakerGroup>,
    val counts: Map<SpeakerFilter, Int>,
    val profiles: List<SpeakerProfileChoice>,
)

sealed interface SpeakerChange {
    sealed interface Group : SpeakerChange { val groupId: String }
    sealed interface Segment : SpeakerChange { val segmentId: String }

    data class Confirm(override val groupId: String) : Group
    data class Reset(override val groupId: String) : Group
    data class AssignProfile(override val groupId: String, val profileId: String) : Group
    data class LabelGroup(override val groupId: String, val label: String) : Group
    data class AssignSegmentProfile(override val segmentId: String, val profileId: String) : Segment
    data class NewGroup(override val segmentId: String, val label: String) : Segment
    data class JoinGroup(override val segmentId: String, val groupId: String) : Segment
    data class Clear(override val segmentId: String) : Segment
}

interface SpeakerReviewPort {
    suspend fun review(segments: List<TranscriptSegment>, projectId: String?, filter: SpeakerFilter): SpeakerReview
    suspend fun correct(segments: List<TranscriptSegment>, projectId: String?, change: SpeakerChange): List<TranscriptSegment>
}
