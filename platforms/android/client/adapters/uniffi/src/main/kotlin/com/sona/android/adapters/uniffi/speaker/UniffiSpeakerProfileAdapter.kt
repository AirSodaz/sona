package com.sona.android.adapters.uniffi.speaker

import com.sona.android.application.recording.AudioImportProgressListener
import com.sona.android.application.recording.AudioImportSource
import com.sona.android.application.recording.AudioTranscoderPort
import com.sona.android.application.speaker.SpeakerProfilePort
import com.sona.android.application.speaker.SpeakerProfileRecord
import com.sona.android.application.speaker.SpeakerProfileSample
import java.util.UUID
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import uniffi.sona_uniffi_bind.FfiSpeakerProfileSampleV1
import uniffi.sona_uniffi_bind.FfiSpeakerProfileV1
import uniffi.sona_uniffi_bind.deleteSpeakerProfileSampleFileV1
import uniffi.sona_uniffi_bind.enrollSpeakerProfileSampleFromAudioV1
import uniffi.sona_uniffi_bind.importSpeakerProfileSampleV1
import uniffi.sona_uniffi_bind.listSpeakerProfilesV1
import uniffi.sona_uniffi_bind.saveSpeakerProfilesV1

internal interface UniffiSpeakerProfileBindings {
    suspend fun list(appDataDir: String): List<FfiSpeakerProfileV1>
    suspend fun save(appDataDir: String, profiles: List<FfiSpeakerProfileV1>)
    suspend fun importSample(
        appDataDir: String,
        profileId: String,
        sourcePath: String,
        sourceName: String?,
    ): FfiSpeakerProfileSampleV1
    suspend fun enrollFromAudio(
        appDataDir: String,
        profileId: String,
        sourceAudioPath: String,
        startSeconds: Double,
        endSeconds: Double,
        sourceName: String?,
    ): FfiSpeakerProfileSampleV1
    suspend fun deleteSampleFile(appDataDir: String, profileId: String, sampleId: String)
}

internal object GeneratedUniffiSpeakerProfileBindings : UniffiSpeakerProfileBindings {
    override suspend fun list(appDataDir: String): List<FfiSpeakerProfileV1> =
        listSpeakerProfilesV1(appDataDir)

    override suspend fun save(appDataDir: String, profiles: List<FfiSpeakerProfileV1>) {
        saveSpeakerProfilesV1(appDataDir, profiles)
    }

    override suspend fun importSample(
        appDataDir: String,
        profileId: String,
        sourcePath: String,
        sourceName: String?,
    ): FfiSpeakerProfileSampleV1 =
        importSpeakerProfileSampleV1(appDataDir, profileId, sourcePath, sourceName)

    override suspend fun enrollFromAudio(
        appDataDir: String,
        profileId: String,
        sourceAudioPath: String,
        startSeconds: Double,
        endSeconds: Double,
        sourceName: String?,
    ): FfiSpeakerProfileSampleV1 = enrollSpeakerProfileSampleFromAudioV1(
        appDataDir,
        profileId,
        sourceAudioPath,
        startSeconds,
        endSeconds,
        sourceName,
    )

    override suspend fun deleteSampleFile(appDataDir: String, profileId: String, sampleId: String) {
        deleteSpeakerProfileSampleFileV1(appDataDir, profileId, sampleId)
    }
}

class UniffiSpeakerProfileAdapter internal constructor(
    private val appDataDir: String,
    private val transcoder: AudioTranscoderPort,
    private val bindings: UniffiSpeakerProfileBindings,
    private val onLocalChange: () -> Unit = {},
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
) : SpeakerProfilePort {
    constructor(
        appDataDir: String,
        transcoder: AudioTranscoderPort,
        onLocalChange: () -> Unit = {},
    ) : this(
        appDataDir = appDataDir,
        transcoder = transcoder,
        bindings = GeneratedUniffiSpeakerProfileBindings,
        onLocalChange = onLocalChange,
    )

    private val mutex = Mutex()
    private val mutableProfiles = MutableStateFlow<List<SpeakerProfileRecord>>(emptyList())
    override val profiles: Flow<List<SpeakerProfileRecord>> = mutableProfiles.asStateFlow()

    override suspend fun load(): List<SpeakerProfileRecord> = withContext(ioDispatcher) {
        mutex.withLock {
            bindings.list(appDataDir)
                .map { it.toDomain() }
                .also { mutableProfiles.value = it }
        }
    }

    override suspend fun refreshFromStore() {
        load()
    }

    override suspend fun save(profiles: List<SpeakerProfileRecord>) = withContext(ioDispatcher) {
        mutex.withLock {
            bindings.save(appDataDir, profiles.map { it.toFfi() })
            mutableProfiles.value = profiles
        }
        onLocalChange()
    }

    override suspend fun update(
        transform: suspend (List<SpeakerProfileRecord>) -> List<SpeakerProfileRecord>,
    ): List<SpeakerProfileRecord> = withContext(ioDispatcher) {
        var changed = false
        val updated = mutex.withLock {
            val current = bindings.list(appDataDir).map { it.toDomain() }
            val next = transform(current)
            if (next != current) {
                bindings.save(appDataDir, next.map { it.toFfi() })
                changed = true
            }
            mutableProfiles.value = next
            next
        }
        if (changed) {
            onLocalChange()
        }
        updated
    }

    override suspend fun importSample(
        profileId: String,
        sourceLocator: String,
        sourceName: String?,
    ): SpeakerProfileSample = withContext(ioDispatcher) {
        val tempJobId = "speaker-sample-${UUID.randomUUID()}"
        try {
            val prepared = transcoder.prepare(
                jobId = tempJobId,
                source = AudioImportSource(sourceLocator),
                progress = AudioImportProgressListener { _, _ -> },
            )
            bindings.importSample(
                appDataDir = appDataDir,
                profileId = profileId,
                sourcePath = prepared.normalizedWavPath,
                sourceName = sourceName?.takeIf { it.isNotBlank() } ?: prepared.displayName,
            ).toDomain()
        } finally {
            withContext(NonCancellable) {
                runCatching { transcoder.cleanup(tempJobId) }
            }
        }
    }

    override suspend fun enrollSampleFromRecording(
        profileId: String,
        sourceAudioPath: String,
        startSeconds: Double,
        endSeconds: Double,
        sourceName: String?,
    ): SpeakerProfileSample = withContext(ioDispatcher) {
        bindings.enrollFromAudio(
            appDataDir = appDataDir,
            profileId = profileId,
            sourceAudioPath = sourceAudioPath,
            startSeconds = startSeconds,
            endSeconds = endSeconds,
            sourceName = sourceName,
        ).toDomain()
    }

    override suspend fun deleteSampleFile(
        profileId: String,
        sampleId: String,
    ) = withContext(ioDispatcher) {
        bindings.deleteSampleFile(appDataDir, profileId, sampleId)
    }
}

private fun FfiSpeakerProfileV1.toDomain(): SpeakerProfileRecord = SpeakerProfileRecord(
    id = id,
    name = name,
    enabled = enabled,
    scope = scope.ifBlank { "global" },
    projectIds = projectIds,
    samples = samples.map { it.toDomain() },
)

private fun FfiSpeakerProfileSampleV1.toDomain(): SpeakerProfileSample = SpeakerProfileSample(
    id = id,
    filePath = filePath,
    sourceName = sourceName,
    durationSeconds = durationSeconds,
)

private fun SpeakerProfileRecord.toFfi(): FfiSpeakerProfileV1 = FfiSpeakerProfileV1(
    id = id,
    name = name,
    enabled = enabled,
    scope = scope.ifBlank { "global" },
    projectIds = projectIds,
    samples = samples.map {
        FfiSpeakerProfileSampleV1(
            id = it.id,
            filePath = it.filePath,
            sourceName = it.sourceName,
            durationSeconds = it.durationSeconds,
        )
    },
)
