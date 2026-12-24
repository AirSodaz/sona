package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.SpeakerAttribution
import com.sona.android.application.recording.SpeakerCandidate
import com.sona.android.application.recording.SpeakerTag
import com.sona.android.adapters.uniffi.vocabulary.UniffiVocabularyConfigAdapter
import com.sona.android.application.recording.StreamingEngineConfig
import com.sona.android.application.recording.StreamingTranscriptionRequest
import com.sona.android.application.recording.TranscriptSegment
import com.sona.android.application.recording.TranscriptTiming
import com.sona.android.application.recording.TranscriptTimingUnit
import com.sona.android.application.speaker.SpeakerProcessingRequest
import com.sona.android.application.speaker.SpeakerProfileRecord
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

internal val recordingJson = Json {
    ignoreUnknownKeys = true
}

internal fun buildStreamingConfigJson(engine: StreamingEngineConfig.Online): String =
    buildJsonObject {
        put("apiKey", engine.credential.apiKey)
        if (engine.profile.streamingEndpoint.isNotBlank()) {
            put("streamingEndpoint", engine.profile.streamingEndpoint)
        }
        if (engine.profile.streamingResourceId.isNotBlank()) {
            put("streamingResourceId", engine.profile.streamingResourceId)
        }
        engine.profile.modelId?.takeIf { it.isNotBlank() }?.let {
            put("model", it)
        }
        engine.profile.extraFields.forEach { (key, value) ->
            if (key != "apiKey" && value.isNotBlank()) {
                put(key, value)
            }
        }
    }.toString()

internal fun buildOnlineStreamingRequestJson(
    request: StreamingTranscriptionRequest,
    provider: UniffiOnlineProviderRequest,
): String = buildJsonObject {
    putCommonStreamingOptions(request, localHotwords = null)
    put("engine", "online")
    put("onlineProvider", buildJsonObject {
        put("providerId", provider.providerId)
        put("profileId", provider.profileId)
        put("config", recordingJson.parseToJsonElement(provider.configJson))
    })
}.toString()

internal fun buildLocalStreamingRequestJson(
    request: StreamingTranscriptionRequest,
    engine: StreamingEngineConfig.LocalSherpa,
    speakerProfiles: List<SpeakerProfileRecord> = emptyList(),
): String = buildJsonObject {
    val config = engine.config
    putCommonStreamingOptions(
        request = request,
        localHotwords = config.hotwords,
        speakerProcessing = request.speakerProcessing,
        speakerProfiles = speakerProfiles,
    )
    put("engine", "local-sherpa")
    put("modelId", JsonNull)
    put("modelPath", config.modelPath)
    put("numThreads", config.numThreads)
    if (config.punctuationModel == null) {
        put("punctuationModel", JsonNull)
    } else {
        put("punctuationModel", config.punctuationModel)
    }
    if (config.vadModel == null) {
        put("vadModel", JsonNull)
    } else {
        put("vadModel", config.vadModel)
    }
    put("vadBuffer", config.vadBuffer)
    put("modelType", config.modelType)
    val files = config.fileConfig
    if (files == null) {
        put("fileConfig", JsonNull)
    } else {
        put("fileConfig", buildJsonObject {
            mapOf(
                "encoder" to files.encoder,
                "decoder" to files.decoder,
                "model" to files.model,
                "joiner" to files.joiner,
                "tokens" to files.tokens,
                "convFrontend" to files.convFrontend,
                "encoderAdaptor" to files.encoderAdaptor,
                "llm" to files.llm,
                "embedding" to files.embedding,
                "tokenizer" to files.tokenizer,
            ).forEach { (key, value) ->
                if (value == null) {
                    put(key, JsonNull)
                } else {
                    put(key, value)
                }
            }
        })
    }
    if (config.gpuAcceleration == null) {
        put("gpuAcceleration", JsonNull)
    } else {
        put("gpuAcceleration", config.gpuAcceleration)
    }
}.toString()

internal fun transcriptSegmentsJson(segments: List<TranscriptSegment>): JsonArray =
    JsonArray(segments.map(::transcriptSegmentJson))

internal fun parseJsonObject(value: String, label: String): JsonObject = try {
    recordingJson.parseToJsonElement(value) as JsonObject
} catch (_: Exception) {
    throw IllegalStateException("$label response is invalid.")
}

private fun transcriptSegmentJson(segment: TranscriptSegment): JsonObject = buildJsonObject {
    put("id", segment.id)
    put("text", segment.text)
    put("start", segment.startSeconds)
    put("end", segment.endSeconds)
    put("isFinal", segment.isFinal)
    segment.timing?.let { put("timing", transcriptTimingJson(it)) }
    segment.tokens?.let { values -> put("tokens", stringArray(values)) }
    segment.timestamps?.let { values -> put("timestamps", floatArray(values)) }
    segment.durations?.let { values -> put("durations", floatArray(values)) }
    segment.translation?.let { put("translation", it) }
    segment.draftTranslation?.let { put("draftTranslation", it) }
    segment.speaker?.let { put("speaker", speakerJson(it)) }
    segment.speakerAttribution?.let { put("speakerAttribution", speakerAttributionJson(it)) }
}

private fun transcriptTimingJson(timing: TranscriptTiming): JsonObject = buildJsonObject {
    put("level", timing.level.name.lowercase())
    put("source", timing.source.name.lowercase())
    put("units", JsonArray(timing.units.map(::transcriptTimingUnitJson)))
}

private fun transcriptTimingUnitJson(unit: TranscriptTimingUnit): JsonObject = buildJsonObject {
    put("text", unit.text)
    put("start", unit.startSeconds)
    put("end", unit.endSeconds)
}

private fun speakerJson(speaker: SpeakerTag): JsonObject = buildJsonObject {
    put("id", speaker.id)
    put("label", speaker.label)
    put("kind", speaker.kind)
    speaker.score?.let { put("score", it) }
}

private fun speakerAttributionJson(attribution: SpeakerAttribution): JsonObject = buildJsonObject {
    put("groupId", attribution.groupId)
    put("anonymousLabel", attribution.anonymousLabel)
    put("state", attribution.state)
    put("source", attribution.source)
    put("confidence", attribution.confidence)
    put("candidates", JsonArray(attribution.candidates.map(::speakerCandidateJson)))
}

private fun speakerCandidateJson(candidate: SpeakerCandidate): JsonObject = buildJsonObject {
    put("profileId", candidate.profileId)
    put("profileName", candidate.profileName)
    put("score", candidate.score)
    put("rank", unsignedJsonNumber(candidate.rank))
}

private fun stringArray(values: List<String>): JsonArray =
    JsonArray(values.map(::JsonPrimitive))

private fun floatArray(values: List<Float>): JsonArray =
    JsonArray(values.map(::JsonPrimitive))

private fun JsonObjectBuilder.putCommonStreamingOptions(
    request: StreamingTranscriptionRequest,
    localHotwords: String?,
    speakerProcessing: SpeakerProcessingRequest? = null,
    speakerProfiles: List<SpeakerProfileRecord> = emptyList(),
) {
    put("mode", "streaming")
    put("language", request.language)
    put("enableItn", request.enableItn)
    put("normalizationOptions", buildJsonObject {
        put("enableTimeline", false)
    })
    put("postprocessOptions", buildJsonObject {
        put(
            "textReplacementSets",
            UniffiVocabularyConfigAdapter.serializeReplacementSets(request.textReplacementSets),
        )
        put("dropFinalDotSegments", true)
    })
    val mergedHotwords = listOfNotNull(localHotwords, request.hotwords)
        .flatMap { it.replace("\r\n", "\n").replace("\r", "\n").split("\n") }
        .mapNotNull { it.trim().takeIf(String::isNotEmpty) }
        .distinct()
        .joinToString("\n")
        .takeIf { it.isNotEmpty() }
    if (mergedHotwords == null) {
        put("hotwords", JsonNull)
    } else {
        put("hotwords", mergedHotwords)
    }
    if (speakerProcessing != null && !speakerProcessing.embeddingModelPath.isNullOrBlank()) {
        val scopedProfiles = speakerProfiles.filter { profile ->
            profile.enabled && when (profile.scope) {
                "global" -> true
                "project" -> speakerProcessing.projectId != null &&
                    speakerProcessing.projectId in profile.projectIds
                else -> false
            }
        }
        put("speakerProcessing", buildJsonObject {
            put(
                "speakerSegmentationModelPath",
                speakerProcessing.segmentationModelPath?.takeIf { it.isNotBlank() }?.let(::JsonPrimitive)
                    ?: JsonNull,
            )
            put("speakerEmbeddingModelPath", speakerProcessing.embeddingModelPath)
            put(
                "speakerProfiles",
                buildJsonArray {
                    scopedProfiles.forEach { profile ->
                        add(buildJsonObject {
                            put("id", profile.id)
                            put("name", profile.name)
                            put("enabled", profile.enabled)
                            put("scope", profile.scope)
                            put("projectIds", stringArray(profile.projectIds))
                            put("samples", buildJsonArray {
                                profile.samples.forEach { sample ->
                                    add(buildJsonObject {
                                        put("id", sample.id)
                                        put("filePath", sample.filePath)
                                        put("sourceName", sample.sourceName)
                                        put("durationSeconds", sample.durationSeconds)
                                    })
                                }
                            })
                        })
                    }
                },
            )
            put("sensitivity", speakerProcessing.sensitivity.configValue)
        })
    } else {
        put("speakerProcessing", JsonNull)
    }
}

private fun unsignedJsonNumber(value: ULong): JsonElement =
    recordingJson.parseToJsonElement(value.toString())
