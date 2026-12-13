package com.sona.android.application.library

import com.sona.android.application.llm.LlmFailureCategory
import com.sona.android.application.llm.LlmHistorySummaryPort
import com.sona.android.application.llm.LlmSummary
import com.sona.android.application.llm.LlmSummaryTemplate
import com.sona.android.application.llm.LlmTaskException
import com.sona.android.application.llm.LlmTaskObserver
import com.sona.android.application.llm.LlmTaskPort
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

data class BatchSummaryProgress(
    val total: Int,
    val saved: Int = 0,
    val skipped: Int = 0,
    val failed: Int = 0,
) {
    val done: Int get() = saved + skipped + failed
}

fun LlmSummary.validated(): LlmSummary {
    if (templateId.isBlank() || content.isBlank() || generatedAt.isBlank() || sourceFingerprint.isBlank()) {
        throw LlmTaskException(LlmFailureCategory.INVALID_RESPONSE)
    }
    return this
}

/** Process one transcript at a time. Never keep a batch of transcript bodies in memory. */
class BatchSummary(
    private val library: HistoryWorkspacePort,
    private val history: LlmHistorySummaryPort,
    private val tasks: LlmTaskPort,
) {
    suspend fun run(
        ids: Set<String>,
        template: LlmSummaryTemplate,
        isBusy: (String) -> Boolean,
        onSaved: (String, LlmSummary) -> Unit,
        onProgress: (BatchSummaryProgress) -> Unit,
    ) {
        var progress = BatchSummaryProgress(ids.size)
        for (id in ids) {
            currentCoroutineContext().ensureActive()
            progress = try {
                val summary = generateMissing(id, template, isBusy)
                if (summary == null) progress.copy(skipped = progress.skipped + 1) else {
                    onSaved(id, summary)
                    progress.copy(saved = progress.saved + 1)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                progress.copy(failed = progress.failed + 1)
            }
            onProgress(progress)
        }
    }

    private suspend fun generateMissing(
        id: String,
        template: LlmSummaryTemplate,
        isBusy: (String) -> Boolean,
    ): LlmSummary? {
        if (isBusy(id)) return null
        val item = library.loadItem(id) ?: return null
        if (item.historyId != id || item.status != HistoryItemStatus.COMPLETE || item.deletedAtEpochMillis != null) return null
        if (history.loadSummary(id) != null) return null
        val segments = library.loadTranscript(id)
        if (segments.none { it.text.isNotBlank() } || isBusy(id)) return null
        currentCoroutineContext().ensureActive()
        val summary = tasks.summarize(id, segments, template, LlmTaskObserver {}).validated()
        currentCoroutineContext().ensureActive()
        return if (!isBusy(id) && history.saveMissingSummary(id, summary)) summary else null
    }
}
