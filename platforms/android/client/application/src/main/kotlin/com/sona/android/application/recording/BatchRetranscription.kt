package com.sona.android.application.recording

import com.sona.android.application.library.HistoryItem
import com.sona.android.application.library.HistoryItemStatus
import kotlinx.coroutines.CancellationException

data class RetranscriptionTarget(val historyId: String, val audioPath: String, val projectId: String?)

data class RetranscriptionPlan(
    val engine: AudioImportEngine?,
    val targets: List<RetranscriptionTarget>,
    val skipped: Int,
)

data class RetranscriptionResult(val queued: Int, val skipped: Int, val failed: Int)

class ScheduleAudioRetranscription(private val scheduler: ScheduleAudioImport) {
    /** Freeze both the records and the local/online engine shown in the confirmation. */
    suspend fun preview(
        loadItem: suspend (String) -> HistoryItem?,
        ids: Set<String>,
        excluded: Set<String>,
    ): RetranscriptionPlan {
        val engine = scheduler.resolveEngine()
        val targets = ids.mapNotNull { id ->
            if (id in excluded) return@mapNotNull null
            val item = loadItem(id)?.takeIf { it.eligible(id) } ?: return@mapNotNull null
            RetranscriptionTarget(id, item.audioPath, item.projectId)
        }
        return RetranscriptionPlan(engine, targets, ids.size - targets.size)
    }

    suspend fun isLocalModelReady(modelId: String): Boolean =
        scheduler.isLocalBatchModelReady(modelId)

    suspend fun readyLocalBatchModelIds(settings: RecognitionSettings): Set<String> {
        val companionSnapshot = try {
            scheduler.loadCompanionReadinessSnapshot()
        } catch (error: CancellationException) {
            throw error
        } catch (_: Exception) {
            // Isolate companion storage failures to local model readiness so online options stay visible.
            return emptySet()
        }
        return settings.installedModels
            .filter {
                it.supports(AsrMode.BATCH) &&
                    scheduler.isLocalBatchModelReady(it.id, settings, companionSnapshot)
            }
            .mapTo(mutableSetOf()) { it.id }
    }

    suspend fun submit(
        plan: RetranscriptionPlan,
        loadItem: suspend (String) -> HistoryItem?,
        excluded: Set<String>,
        projectNames: Map<String, String>,
        selectedEngine: AudioImportEngine? = plan.engine,
        options: AudioTranscriptionOptions = AudioTranscriptionOptions(),
    ): RetranscriptionResult {
        val engine = checkNotNull(selectedEngine) { "No transcription engine selected." }
        if (engine is AudioImportEngine.Local && !scheduler.isLocalBatchModelReady(engine.modelId)) {
            return RetranscriptionResult(
                queued = 0,
                skipped = plan.skipped,
                failed = plan.targets.count { it.historyId !in excluded },
            )
        }
        var queued = 0
        var skipped = plan.skipped
        var failed = 0
        for (target in plan.targets) {
            val id = target.historyId
            if (id in excluded) {
                skipped++
                continue
            }
            val item = try {
                loadItem(id)
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                failed++
                continue
            }
            if (item == null || !item.eligible(id) || item.projectId != target.projectId || item.audioPath != target.audioPath) {
                skipped++
                continue
            }
            val result = scheduler.enqueue(
                AudioImportTarget.ExistingRecording(id, item.audioPath, item.title, item.durationMillis),
                engine, item.projectId, item.projectId?.let(projectNames::get), options,
            )
            if (result is ScheduleAudioImportOutcome.Scheduled) queued++ else failed++
        }
        return RetranscriptionResult(queued, skipped, failed)
    }

    private fun HistoryItem.eligible(expectedId: String) = historyId == expectedId && historyId.isNotBlank() &&
        status == HistoryItemStatus.COMPLETE && deletedAtEpochMillis == null && audioAvailable && audioPath.isNotBlank()
}
