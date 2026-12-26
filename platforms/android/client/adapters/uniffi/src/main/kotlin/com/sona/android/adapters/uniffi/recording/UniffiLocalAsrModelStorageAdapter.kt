package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.InterruptedLocalAsrDownload
import com.sona.android.application.recording.LocalAsrDownloadCancelHandle
import com.sona.android.application.recording.LocalAsrDownloadErrorKind
import com.sona.android.application.recording.LocalAsrDownloadException
import com.sona.android.application.recording.LocalAsrDownloadProgress
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalAsrDownloadStage
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrModelRules
import com.sona.android.application.recording.LocalAsrModelSource
import com.sona.android.application.recording.LocalAsrModelStoragePort
import com.sona.android.application.recording.LocalAsrTimestampHint
import com.sona.android.application.recording.LocalSherpaConfig
import com.sona.android.application.recording.LocalSherpaModelFiles
import com.sona.android.application.settings.DownloadMirror
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MirrorPreferences
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.sona_uniffi_bind.FfiDownloadCancelHandle
import uniffi.sona_uniffi_bind.FfiGitHubMirrorStrategy
import uniffi.sona_uniffi_bind.FfiHuggingFaceMirrorStrategy
import uniffi.sona_uniffi_bind.FfiInstalledLocalAsrModel
import uniffi.sona_uniffi_bind.FfiInterruptedDownloadInfo
import uniffi.sona_uniffi_bind.FfiMirrorPreferences
import uniffi.sona_uniffi_bind.FfiModelDownloadObserver
import uniffi.sona_uniffi_bind.FfiModelDownloadProgress
import uniffi.sona_uniffi_bind.FfiModelDownloadStage
import uniffi.sona_uniffi_bind.FfiTimestampSupportHint
import uniffi.sona_uniffi_bind.SonaCoreBindingException
import uniffi.sona_uniffi_bind.deleteLocalAsrModel
import uniffi.sona_uniffi_bind.discardInterruptedLocalAsrDownload
import uniffi.sona_uniffi_bind.downloadLocalAsrModelWithCancel
import uniffi.sona_uniffi_bind.inspectInterruptedLocalAsrDownloads
import uniffi.sona_uniffi_bind.listInstalledCompanionModelIds
import uniffi.sona_uniffi_bind.listInstalledLocalAsrModels
import uniffi.sona_uniffi_bind.validateLocalAsrModel

internal interface UniffiLocalAsrModelStorageBindings {
    fun list(modelsDir: String, numThreads: UInt): List<FfiInstalledLocalAsrModel>

    fun createCancelHandle(): LocalAsrDownloadCancelHandle = LocalAsrDownloadCancelHandle {}

    suspend fun download(
        modelId: String,
        modelsDir: String,
        numThreads: UInt,
        mirrorPreferences: MirrorPreferences,
        cancelHandle: LocalAsrDownloadCancelHandle?,
        observer: FfiModelDownloadObserver,
    ): FfiInstalledLocalAsrModel

    fun inspectInterrupted(
        modelsDir: String,
        modelIds: List<String>,
    ): List<FfiInterruptedDownloadInfo> = emptyList()

    fun discardInterrupted(modelId: String, modelsDir: String): Boolean = false

    fun listInstalledCompanions(modelsDir: String): List<String> = emptyList()

    suspend fun validate(modelId: String, modelsDir: String): Boolean

    fun delete(modelId: String, modelsDir: String)
}

internal interface NativeDownloadCancelHandle : LocalAsrDownloadCancelHandle {
    val native: FfiDownloadCancelHandle
}

private class UniffiCancelHandleWrapper(
    override val native: FfiDownloadCancelHandle,
) : NativeDownloadCancelHandle {
    override fun cancel() {
        native.cancel()
    }
}

internal object GeneratedUniffiLocalAsrModelStorageBindings : UniffiLocalAsrModelStorageBindings {
    override fun list(modelsDir: String, numThreads: UInt): List<FfiInstalledLocalAsrModel> =
        listInstalledLocalAsrModels(modelsDir, numThreads)

    override fun createCancelHandle(): LocalAsrDownloadCancelHandle =
        UniffiCancelHandleWrapper(FfiDownloadCancelHandle())

    override suspend fun download(
        modelId: String,
        modelsDir: String,
        numThreads: UInt,
        mirrorPreferences: MirrorPreferences,
        cancelHandle: LocalAsrDownloadCancelHandle?,
        observer: FfiModelDownloadObserver,
    ): FfiInstalledLocalAsrModel {
        val nativeHandle = (cancelHandle as? NativeDownloadCancelHandle)?.native
            ?: FfiDownloadCancelHandle()
        return downloadLocalAsrModelWithCancel(
            modelId = modelId,
            modelsDir = modelsDir,
            numThreads = numThreads,
            mirrorPreferences = mirrorPreferences.toFfi(),
            cancelHandle = nativeHandle,
            observer = observer,
        )
    }

    override fun inspectInterrupted(
        modelsDir: String,
        modelIds: List<String>,
    ): List<FfiInterruptedDownloadInfo> =
        inspectInterruptedLocalAsrDownloads(modelsDir, modelIds)

    override fun discardInterrupted(modelId: String, modelsDir: String): Boolean =
        discardInterruptedLocalAsrDownload(modelId, modelsDir)

    override fun listInstalledCompanions(modelsDir: String): List<String> =
        listInstalledCompanionModelIds(modelsDir)

    override suspend fun validate(modelId: String, modelsDir: String): Boolean =
        validateLocalAsrModel(modelId, modelsDir)

    override fun delete(modelId: String, modelsDir: String) {
        deleteLocalAsrModel(modelId, modelsDir)
    }
}

class UniffiLocalAsrModelStorageAdapter internal constructor(
    private val modelsDir: String,
    private val bindings: UniffiLocalAsrModelStorageBindings,
    private val modelSources: AndroidModelSourceRepository = AndroidModelSourceRepository(),
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
) : LocalAsrModelStoragePort {
    constructor(
        modelsDir: String,
        modelSources: AndroidModelSourceRepository = AndroidModelSourceRepository(),
    ) : this(
        modelsDir = modelsDir,
        bindings = GeneratedUniffiLocalAsrModelStorageBindings,
        modelSources = modelSources,
    )

    private val sourceNamesById: Map<String, String> by lazy {
        modelSources.loadSources()
            .mapNotNull { source ->
                source.name.takeIf { it.isNotBlank() }?.let { source.id to it }
            }
            .toMap()
    }

    init {
        require(modelsDir.isNotBlank()) { "Models directory must not be blank." }
    }

    override fun listInstalledModels(numThreads: Int): List<LocalAsrModel> =
        bindings.list(modelsDir, numThreads.toBindingThreads())
            .map { it.toApplication(sourceNamesById) }

    override fun createDownloadCancelHandle(): LocalAsrDownloadCancelHandle =
        bindings.createCancelHandle()

    override suspend fun downloadModel(
        modelId: String,
        numThreads: Int,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = downloadModel(modelId, numThreads, MirrorPreferences(), null, progress)

    override suspend fun downloadModel(
        modelId: String,
        numThreads: Int,
        mirror: DownloadMirror,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = downloadModel(
        modelId = modelId,
        numThreads = numThreads,
        mirrorPreferences = mirror.toMirrorPreferences(),
        cancelHandle = null,
        progress = progress,
    )

    override suspend fun downloadModel(
        modelId: String,
        numThreads: Int,
        mirrorPreferences: MirrorPreferences,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = downloadModel(
        modelId = modelId,
        numThreads = numThreads,
        mirrorPreferences = mirrorPreferences,
        cancelHandle = null,
        progress = progress,
    )

    override suspend fun downloadModel(
        modelId: String,
        numThreads: Int,
        mirrorPreferences: MirrorPreferences,
        cancelHandle: LocalAsrDownloadCancelHandle?,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = withContext(ioDispatcher) {
        try {
            bindings.download(
                modelId = modelId,
                modelsDir = modelsDir,
                numThreads = numThreads.toBindingThreads(),
                mirrorPreferences = mirrorPreferences,
                cancelHandle = cancelHandle,
                observer = object : FfiModelDownloadObserver {
                    override fun onProgress(event: FfiModelDownloadProgress) {
                        progress.onProgress(event.toApplication())
                    }
                },
            ).toApplication(sourceNamesById)
        } catch (error: SonaCoreBindingException.ModelDownload) {
            throw error.toDownloadException()
        }
    }

    override suspend fun inspectInterruptedDownloads(
        modelIds: List<String>,
    ): Map<String, InterruptedLocalAsrDownload> = withContext(ioDispatcher) {
        if (modelIds.isEmpty()) return@withContext emptyMap()
        bindings.inspectInterrupted(modelsDir, modelIds)
            .associate { info -> info.modelId to info.toApplication() }
    }

    override suspend fun discardInterruptedDownload(modelId: String): Boolean =
        withContext(ioDispatcher) {
            bindings.discardInterrupted(modelId, modelsDir)
        }

    override suspend fun listInstalledCompanionModelIds(): Set<String> =
        withContext(ioDispatcher) {
            bindings.listInstalledCompanions(modelsDir).toSet()
        }

    override suspend fun validateModel(modelId: String): Boolean = withContext(ioDispatcher) {
        bindings.validate(modelId, modelsDir)
    }

    override suspend fun deleteModel(modelId: String) {
        withContext(ioDispatcher) {
            bindings.delete(modelId, modelsDir)
        }
    }
}

internal fun sanitizeLocalModelDisplayName(displayName: String): String = displayName
    .replace(Regex("""\s*\(\s*int8\s*\)\s*""", RegexOption.IGNORE_CASE), " ")
    .replace(Regex("""(?i)(?:^|\s+)int8(?:\s+|$)"""), " ")
    .replace(Regex("""\s{2,}"""), " ")
    .trim()

internal fun FfiInstalledLocalAsrModel.toApplication(
    sourceNamesById: Map<String, String> = emptyMap(),
): LocalAsrModel = LocalAsrModel(
    id = id,
    displayName = sourceNamesById[id] ?: sanitizeLocalModelDisplayName(displayName),
    config = LocalSherpaConfig(
        modelPath = modelPath,
        numThreads = numThreads.toInt(),
        modelType = modelType,
        punctuationModel = punctuationModelPath,
        vadModel = vadModelPath,
        fileConfig = LocalSherpaModelFiles(
            encoder = files.encoder,
            decoder = files.decoder,
            model = files.model,
            joiner = files.joiner,
            tokens = files.tokens,
            convFrontend = files.convFrontend,
            encoderAdaptor = files.encoderAdaptor,
            llm = files.llm,
            embedding = files.embedding,
            tokenizer = files.tokenizer,
            mmproj = files.mmproj,
            preprocessor = files.preprocessor,
            uncachedDecoder = files.uncachedDecoder,
            cachedDecoder = files.cachedDecoder,
            mergedDecoder = files.mergedDecoder,
        ),
    ),
    supportedModes = modes.mapNotNullTo(mutableSetOf()) {
        when (it) {
            "streaming" -> AsrMode.STREAMING
            "batch" -> AsrMode.BATCH
            else -> null
        }
    },
    sizeBytes = sizeBytes.toLongSaturated(),
    source = LocalAsrModelSource.CATALOG,
    rules = LocalAsrModelRules(
        requiresVad = rules.requiresVad,
        requiresPunctuation = rules.requiresPunctuation,
        timestampSupportHint = rules.timestampSupportHint?.let {
            when (it) {
                FfiTimestampSupportHint.TOKEN -> LocalAsrTimestampHint.TOKEN
                FfiTimestampSupportHint.SEGMENT -> LocalAsrTimestampHint.SEGMENT
                FfiTimestampSupportHint.UNKNOWN -> LocalAsrTimestampHint.UNKNOWN
            }
        },
    ),
)

internal fun FfiModelDownloadProgress.toApplication(): LocalAsrDownloadProgress =
    LocalAsrDownloadProgress(
        modelId = modelId,
        stage = when (stage) {
            FfiModelDownloadStage.DOWNLOADING -> LocalAsrDownloadStage.DOWNLOADING
            FfiModelDownloadStage.VERIFYING -> LocalAsrDownloadStage.VERIFYING
            FfiModelDownloadStage.INSTALLING -> LocalAsrDownloadStage.INSTALLING
        },
        downloadedBytes = downloadedBytes.toLongSaturated(),
        totalBytes = totalBytes.toLongSaturated(),
        componentModelId = componentModelId,
    )

internal fun FfiInterruptedDownloadInfo.toApplication(): InterruptedLocalAsrDownload =
    InterruptedLocalAsrDownload(
        modelId = modelId,
        downloadedBytes = downloadedBytes.toLongSaturated(),
        totalBytes = totalBytes?.toLongSaturated(),
        percentage = percentage?.toInt(),
    )

internal fun SonaCoreBindingException.ModelDownload.toDownloadException(): LocalAsrDownloadException {
    val kind = when (code.lowercase()) {
        "cancelled" -> LocalAsrDownloadErrorKind.CANCELLED
        "metered_blocked" -> LocalAsrDownloadErrorKind.METERED_BLOCKED
        "network" -> LocalAsrDownloadErrorKind.NETWORK
        "hash_mismatch" -> LocalAsrDownloadErrorKind.HASH_MISMATCH
        "filesystem" -> LocalAsrDownloadErrorKind.FILESYSTEM
        else -> LocalAsrDownloadErrorKind.UNKNOWN
    }
    return LocalAsrDownloadException(
        kind = kind,
        message = reason.ifBlank { code },
        cause = this,
    )
}

private fun Int.toBindingThreads(): UInt {
    require(this in 1..8) { "Model thread count must be between 1 and 8." }
    return toUInt()
}

private fun ULong.toLongSaturated(): Long =
    coerceAtMost(Long.MAX_VALUE.toULong()).toLong()

internal fun MirrorPreferences.toFfi(): FfiMirrorPreferences = FfiMirrorPreferences(
    githubMirror = when (githubMirror) {
        GitHubMirrorStrategy.AUTO -> FfiGitHubMirrorStrategy.AUTO
        GitHubMirrorStrategy.DIRECT -> FfiGitHubMirrorStrategy.DIRECT
        GitHubMirrorStrategy.GH_NET -> FfiGitHubMirrorStrategy.GHNET
        GitHubMirrorStrategy.GH_PROXY -> FfiGitHubMirrorStrategy.GHPROXY
        GitHubMirrorStrategy.CUSTOM -> FfiGitHubMirrorStrategy.CUSTOM
    },
    githubCustomMirrorUrl = githubCustomMirrorUrl,
    huggingfaceMirror = when (huggingfaceMirror) {
        HuggingFaceMirrorStrategy.AUTO -> FfiHuggingFaceMirrorStrategy.AUTO
        HuggingFaceMirrorStrategy.DIRECT -> FfiHuggingFaceMirrorStrategy.DIRECT
        HuggingFaceMirrorStrategy.HF_MIRROR -> FfiHuggingFaceMirrorStrategy.HF_MIRROR
        HuggingFaceMirrorStrategy.CUSTOM -> FfiHuggingFaceMirrorStrategy.CUSTOM
    },
    huggingfaceCustomMirrorUrl = huggingfaceCustomMirrorUrl,
)
