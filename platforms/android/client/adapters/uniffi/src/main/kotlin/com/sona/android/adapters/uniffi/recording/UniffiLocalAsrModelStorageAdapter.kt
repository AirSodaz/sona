package com.sona.android.adapters.uniffi.recording

import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.LocalAsrDownloadProgress
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalAsrDownloadStage
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrModelSource
import com.sona.android.application.recording.LocalAsrModelStoragePort
import com.sona.android.application.recording.LocalSherpaConfig
import com.sona.android.application.recording.LocalSherpaModelFiles
import com.sona.android.application.settings.DownloadMirror
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MirrorPreferences
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.sona_uniffi_bind.FfiGitHubMirrorStrategy
import uniffi.sona_uniffi_bind.FfiHuggingFaceMirrorStrategy
import uniffi.sona_uniffi_bind.FfiInstalledLocalAsrModel
import uniffi.sona_uniffi_bind.FfiMirrorPreferences
import uniffi.sona_uniffi_bind.FfiModelDownloadObserver
import uniffi.sona_uniffi_bind.FfiModelDownloadProgress
import uniffi.sona_uniffi_bind.FfiModelDownloadStage
import uniffi.sona_uniffi_bind.deleteLocalAsrModel
import uniffi.sona_uniffi_bind.downloadLocalAsrModelWithMirrors
import uniffi.sona_uniffi_bind.listInstalledLocalAsrModels
import uniffi.sona_uniffi_bind.validateLocalAsrModel

internal interface UniffiLocalAsrModelStorageBindings {
    fun list(modelsDir: String, numThreads: UInt): List<FfiInstalledLocalAsrModel>

    suspend fun download(
        modelId: String,
        modelsDir: String,
        numThreads: UInt,
        mirrorPreferences: MirrorPreferences,
        observer: FfiModelDownloadObserver,
    ): FfiInstalledLocalAsrModel

    suspend fun validate(modelId: String, modelsDir: String): Boolean

    fun delete(modelId: String, modelsDir: String)
}

internal object GeneratedUniffiLocalAsrModelStorageBindings : UniffiLocalAsrModelStorageBindings {
    override fun list(modelsDir: String, numThreads: UInt): List<FfiInstalledLocalAsrModel> =
        listInstalledLocalAsrModels(modelsDir, numThreads)

    override suspend fun download(
        modelId: String,
        modelsDir: String,
        numThreads: UInt,
        mirrorPreferences: MirrorPreferences,
        observer: FfiModelDownloadObserver,
    ): FfiInstalledLocalAsrModel = downloadLocalAsrModelWithMirrors(
        modelId = modelId,
        modelsDir = modelsDir,
        numThreads = numThreads,
        mirrorPreferences = mirrorPreferences.toFfi(),
        observer = observer,
    )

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

    override suspend fun downloadModel(
        modelId: String,
        numThreads: Int,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = downloadModel(modelId, numThreads, MirrorPreferences(), progress)

    override suspend fun downloadModel(
        modelId: String,
        numThreads: Int,
        mirror: DownloadMirror,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = downloadModel(
        modelId = modelId,
        numThreads = numThreads,
        mirrorPreferences = mirror.toMirrorPreferences(),
        progress = progress,
    )

    override suspend fun downloadModel(
        modelId: String,
        numThreads: Int,
        mirrorPreferences: MirrorPreferences,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = withContext(ioDispatcher) {
        bindings.download(
            modelId = modelId,
            modelsDir = modelsDir,
            numThreads = numThreads.toBindingThreads(),
            mirrorPreferences = mirrorPreferences,
            observer = object : FfiModelDownloadObserver {
                override fun onProgress(event: FfiModelDownloadProgress) {
                    progress.onProgress(event.toApplication())
                }
            },
        ).toApplication(sourceNamesById)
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
    )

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
