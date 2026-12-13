package com.sona.android.adapters.uniffi.library

import com.sona.android.adapters.uniffi.recording.toApplication
import com.sona.android.adapters.uniffi.recording.toFfi
import com.sona.android.application.library.SpeakerChange
import com.sona.android.application.library.SpeakerFilter
import com.sona.android.application.library.SpeakerGroup
import com.sona.android.application.library.SpeakerPreview
import com.sona.android.application.library.SpeakerProfileChoice
import com.sona.android.application.library.SpeakerReview
import com.sona.android.application.library.SpeakerReviewPort
import com.sona.android.application.library.SpeakerSuggestion
import com.sona.android.application.recording.TranscriptSegment
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.sona_uniffi_bind.FfiSpeakerChangeV1
import uniffi.sona_uniffi_bind.FfiSpeakerFilterV1
import uniffi.sona_uniffi_bind.applySpeakerChangeV1
import uniffi.sona_uniffi_bind.buildSpeakerReviewV1
import uniffi.sona_uniffi_bind.listSpeakerChoicesV1

class UniffiSpeakerReviewAdapter(
    private val appDataDir: String,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
) : SpeakerReviewPort {
    override suspend fun review(
        segments: List<TranscriptSegment>,
        projectId: String?,
        filter: SpeakerFilter,
    ): SpeakerReview = withContext(ioDispatcher) {
        val review = buildSpeakerReviewV1(segments.map(TranscriptSegment::toFfi), FfiSpeakerFilterV1.valueOf(filter.name))
        SpeakerReview(
            groups = review.groups.map { group ->
                SpeakerGroup(
                    id = group.id,
                    label = group.label,
                    anonymousLabel = group.anonymousLabel,
                    state = group.state,
                    reviewed = group.reviewed,
                    pending = group.pending,
                    count = group.count.toInt(),
                    duration = group.duration,
                    previews = group.previews.map { SpeakerPreview(it.id, it.text, it.start, it.displayStart) },
                    suggestions = group.suggestions.map { SpeakerSuggestion(it.profileId, it.name, it.displayScore) },
                )
            },
            counts = mapOf(
                SpeakerFilter.ALL to review.total.toInt(),
                SpeakerFilter.PENDING to review.pending.toInt(),
                SpeakerFilter.SUGGESTED to review.suggested.toInt(),
                SpeakerFilter.ANONYMOUS to review.anonymous.toInt(),
                SpeakerFilter.IDENTIFIED to review.identified.toInt(),
                SpeakerFilter.REVIEWED to review.reviewed.toInt(),
            ),
            profiles = listSpeakerChoicesV1(appDataDir, projectId).map { SpeakerProfileChoice(it.id, it.name) },
        )
    }

    override suspend fun correct(
        segments: List<TranscriptSegment>,
        projectId: String?,
        change: SpeakerChange,
    ): List<TranscriptSegment> = withContext(ioDispatcher) {
        applySpeakerChangeV1(appDataDir, projectId, segments.map(TranscriptSegment::toFfi), change.toFfi()).map { it.toApplication() }
    }
}

internal fun SpeakerChange.toFfi(): FfiSpeakerChangeV1 = when (this) {
    is SpeakerChange.Confirm -> FfiSpeakerChangeV1.Confirm(groupId)
    is SpeakerChange.Reset -> FfiSpeakerChangeV1.Reset(groupId)
    is SpeakerChange.AssignProfile -> FfiSpeakerChangeV1.AssignProfile(groupId, profileId)
    is SpeakerChange.LabelGroup -> FfiSpeakerChangeV1.LabelGroup(groupId, label)
    is SpeakerChange.AssignSegmentProfile -> FfiSpeakerChangeV1.AssignSegmentProfile(segmentId, profileId)
    is SpeakerChange.NewGroup -> FfiSpeakerChangeV1.NewGroup(segmentId, label)
    is SpeakerChange.JoinGroup -> FfiSpeakerChangeV1.JoinGroup(segmentId, groupId)
    is SpeakerChange.Clear -> FfiSpeakerChangeV1.Clear(segmentId)
}
